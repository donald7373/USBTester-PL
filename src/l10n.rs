//! Locale is scoped to GUI rendering; background jobs and report formats stay unchanged.
use std::{borrow::Cow,cell::Cell,collections::HashMap,path::{Path,PathBuf},sync::OnceLock};

#[derive(Clone,Copy,Debug,Eq,PartialEq,clap::ValueEnum)]
pub enum Locale { Pl, En }
impl Locale {
    pub fn parse(s:&str)->Self { if s.trim()=="pl" { Self::Pl } else { Self::En } }
    pub(crate) fn code(self)->&'static str { match self { Self::Pl=>"pl",Self::En=>"en" } }
    pub fn load()->Self { config().and_then(|p| read(&p).ok()).unwrap_or(Self::Pl) }
    pub fn save(self)->std::io::Result<()> {
        let path=config().ok_or_else(|| std::io::Error::other("No settings directory"))?;
        write(&path,self)
    }
}
fn config()->Option<PathBuf> {
    let base=if cfg!(windows) { std::env::var_os("LOCALAPPDATA").map(PathBuf::from) }
        else { std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h|PathBuf::from(h).join(".config"))) };
    base.map(|p|p.join("USBTesterPL").join("language.txt"))
}
fn read(p:&Path)->std::io::Result<Locale> { Ok(Locale::parse(&std::fs::read_to_string(p)?)) }
fn write(p:&Path,l:Locale)->std::io::Result<()> {
    let parent=p.parent().ok_or_else(||std::io::Error::other("Missing parent"))?;
    crate::dev::no_link(parent)?;
    std::fs::create_dir_all(parent)?;
    crate::dev::no_link(p)?;
    std::fs::write(p,l.code())
}
thread_local! { static LOCALE: Cell<Locale> = const { Cell::new(Locale::En) }; }
pub struct Scope(Locale);
impl Drop for Scope { fn drop(&mut self) { LOCALE.set(self.0); } }
pub fn activate(l:Locale)->Scope { Scope(LOCALE.replace(l)) }
fn dictionary(l:Locale)->&'static HashMap<&'static str,&'static str> {
    static PL:OnceLock<HashMap<&str,&str>>=OnceLock::new();
    static EN:OnceLock<HashMap<&str,&str>>=OnceLock::new();
    let (slot,source)=match l { Locale::Pl=>(&PL,include_str!("locales/pl.tsv")), Locale::En=>(&EN,include_str!("locales/en.tsv")) };
    slot.get_or_init(||source.lines().map(|line|line.split_once('\t').expect("locale row")).collect())
}
pub fn tr(key:&str)->&str { dictionary(LOCALE.get()).get(key).copied().unwrap_or(key) }

pub(crate) fn current() -> Locale { LOCALE.get() }

/// Interpolate an app-owned GUI template. Arguments are inserted verbatim, not translated
/// or scanned again (they may be filenames, device IDs or system error messages).
pub(crate) fn trf(key: &str, values: &[&str]) -> String {
    interpolate(tr(key), values)
}

fn interpolate(template: &str, values: &[&str]) -> String {
    let mut parts = template.split('{');
    let mut out = String::from(parts.next().unwrap_or_default());
    for part in parts {
        if let Some((index, rest)) = part.split_once('}')
            && let Some(value) = index.parse::<usize>().ok().and_then(|i| values.get(i))
        {
            out.push_str(value);
            out.push_str(rest);
        } else {
            out.push('{');
            out.push_str(part);
        }
    }
    out
}

/// A producer with an English text interface (report, engine, SMART) has already
/// formatted its arguments. The opt-in `@` entries match whole messages, never
/// replace words inside arbitrary error text. Leave unmatched messages as received.
pub(crate) fn message(text: &str) -> Cow<'_, str> {
    if current() == Locale::En {
        return Cow::Borrowed(text);
    }
    if let Some(value) = dictionary(Locale::Pl).get(text) {
        return Cow::Borrowed(value);
    }
    static MESSAGES: OnceLock<Vec<(Vec<&str>, &str)>> = OnceLock::new();
    let patterns = MESSAGES.get_or_init(|| {
        let mut patterns: Vec<_> = dictionary(Locale::Pl).iter().filter_map(|(key, value)| {
            let mut rest = key.strip_prefix('@')?;
            let mut chunks = Vec::new();
            while let Some((fixed, following)) = rest.split_once(&format!("{{{}}}", chunks.len())) {
                chunks.push(fixed);
                rest = following;
            }
            chunks.push(rest);
            assert!(chunks.len() > 1, "missing message slots in {key}");
            Some((chunks, *value))
        }).collect();
        // Prefer a more specific pattern when it and a generic wrapper can match.
        patterns.sort_unstable_by(|(a, _), (b, _)| {
            let literal_len = |parts: &[&str]| parts.iter().map(|part| part.len()).sum::<usize>();
            literal_len(b).cmp(&literal_len(a)).then_with(|| a.cmp(b))
        });
        patterns
    });
    for (chunks, translated) in patterns {
        let Some(mut middle) = text.strip_prefix(chunks[0]).and_then(|s| s.strip_suffix(chunks[chunks.len() - 1])) else { continue };
        let mut values = Vec::new();
        for delimiter in &chunks[1..chunks.len() - 1] {
            let Some((value, rest)) = middle.split_once(delimiter) else { break };
            values.push(value);
            middle = rest;
        }
        values.push(middle);
        if values.len() + 1 == chunks.len() {
            return Cow::Owned(interpolate(translated, &values));
        }
    }
    Cow::Borrowed(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dictionaries_have_the_same_keys() {
        let pl=dictionary(Locale::Pl); let en=dictionary(Locale::En);
        assert_eq!(pl.len(),en.len());
        assert!(en.keys().all(|k| pl.get(k).is_some_and(|v| !v.is_empty())));
    }

    #[test]
    fn localization_templates_keep_every_value_and_gui_literals_have_keys() {
        let pl = dictionary(Locale::Pl);
        let en = dictionary(Locale::En);
        assert_eq!(pl.len(), include_str!("locales/pl.tsv").lines().count(), "duplicate PL key");
        assert_eq!(en.len(), include_str!("locales/en.tsv").lines().count(), "duplicate EN key");
        let slots = |s: &str| {
            let mut ids: Vec<_> = s.split('{').skip(1).filter_map(|s| s.split_once('}')?.0.parse::<usize>().ok()).collect();
            ids.sort_unstable();
            ids
        };
        for (&key, &value) in pl {
            let expected = slots(key);
            assert_eq!(slots(value), expected, "PL template lost or added a value: {key}");
            assert_eq!(slots(en[key]), expected, "EN template lost or added a value: {key}");
            if key.starts_with('@') {
                assert_eq!(expected, (0..expected.len()).collect::<Vec<_>>(), "message slots must be numbered consecutively: {key}");
            }
        }
        for source in [include_str!("gui.rs"), include_str!("gui_map.rs")] {
            for marker in ["tr(\"", "trf(\""] {
                for (offset, _) in source.match_indices(marker) {
                    // Do not mistake push_str("…") or another identifier for tr("…").
                    if source[..offset].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let tail = &source[offset + marker.len()..];
                    let key = tail.split_once('"').unwrap().0;
                    assert!(pl.contains_key(key) && en.contains_key(key), "missing GUI key: {key}");
                }
            }
        }
    }

    #[test]
    fn localization_only_matches_known_whole_messages_and_does_not_interpolate_values() {
        let observed = "Data written earlier at 4 MB changed or was lost after writing 8 MB. The drive is likely fake or failing; real capacity is probably below 8 MB.";
        let path = "C:\\Read only\\{0}\\disk.img";
        let unknown = format!("Unrecognized system log: {observed}");
        for (locale, expected, path_prefix) in [
            (Locale::Pl, "Po zapisaniu 8 MB wcześniejsze dane przy 4 MB zmieniły się lub zniknęły. Nośnik jest prawdopodobnie podrobiony lub uszkodzony; prawdziwa pojemność może być mniejsza niż 8 MB.", "Kopia zapasowa: "),
            (Locale::En, observed, "Backup: "),
        ] {
            let _scope = activate(locale);
            assert_eq!(message(observed), expected);
            assert_eq!(message(&unknown), unknown);
            assert_eq!(message(&format!("Backup: {path}")), format!("{path_prefix}{path}"));
        }
    }
    #[test]
    fn locale_round_trip_in_an_isolated_store() {
        let p=std::env::temp_dir().join(format!("usbtester-locale-{}",crate::pattern::new_tag())).join("language.txt");
        assert!(read(&p).is_err());
        for l in [Locale::En,Locale::Pl] { write(&p,l).unwrap(); assert_eq!(read(&p).unwrap(),l); }
        assert_eq!(Locale::parse("de"),Locale::En);
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
}
