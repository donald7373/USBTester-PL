//! Offline ID and part-number matching. No device commands.
use std::{collections::{BTreeSet,HashMap}, sync::OnceLock};
pub const NOTICE: &str = concat!(include_str!("../LICENSE"), "\n\n", include_str!("flash-data/NOTICE.txt"));
type Row = [&'static str; 5];
fn index() -> &'static HashMap<String,Vec<Row>> {
    static DB: OnceLock<HashMap<String, Vec<Row>>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut map = HashMap::<String,Vec<Row>>::new();
        for line in include_str!("flash-data/catalog.tsv").lines() {
            let row: Row = line.split('\t').collect::<Vec<_>>().try_into().unwrap();
            if !row[0].is_empty() { map.entry(row[0].into()).or_default().push(row); }
            map.entry(format!("model:{}",row[2].to_ascii_uppercase())).or_default().push(row);
        }
        map
    })
}
pub fn model(s:&str, english: bool) -> Option<String> {
    if s.len()<5 { return None; }
    index().get(&format!("model:{}",s.to_ascii_uppercase())).map(|v| summary(v, english))
}
fn summary(rows:&[Row], english: bool)->String {
    let mut families=BTreeSet::new();
    let mut cells=BTreeSet::new();
    for r in rows { families.insert(r[3]); cells.insert(r[4]); }
    let family=families.into_iter().collect::<Vec<_>>().join(" / ");
    let unknown=cells.remove("?");
    let cells=cells.into_iter().collect::<Vec<_>>().join(" / ");
    if cells.is_empty() { format!("{family} • {}", if english { "cell type unknown" } else { "komórki: brak danych" }) }
    else if unknown { format!("{family} • {cells} ({})", if english { "some records lack cell type" } else { "część wpisów bez typu" }) }
    else { format!("{family} • {cells}") }
}
pub fn search(s:&str) -> (String,String) { lookup(s, false).unwrap_or_else(|| not_found(false)) }

pub fn not_found(english: bool) -> (String,String) {
    if english { ("unknown — no match".into(),"Check the full chip model or ID. Do not enter a USB VID/PID.".into()) }
    else { ("nieustalony — brak zgodności".into(),"Sprawdź pełny numer układu lub ID. Nie wpisuj VID/PID USB.".into()) }
}

pub fn lookup(s:&str, english: bool) -> Option<(String,String)> {
    let q=s.trim().to_ascii_uppercase();
    let hex:String=q.chars().filter(|c| !c.is_ascii_whitespace() && !matches!(c,':'|'-')).collect();
    let mut rows=index().get(&format!("model:{q}")).cloned().unwrap_or_default();
    if hex.len()>=4 && hex.len()%2==0 && hex.bytes().all(|b|b.is_ascii_hexdigit()) {
        rows.extend(index().get(&hex).into_iter().flatten().copied());
    }
    if rows.is_empty() { return None; }
    let head = if english { "Candidates" } else { "Kandydaci" };
    let note = if english { "catalog match, not hardware confirmation" } else { "zgodność z wpisem, nie potwierdzenie sprzętu" };
    let mut lines=vec![format!("{head}: {} • {note}",rows.len())];
    for [id,v,m,f,c] in &rows {
        lines.push(format!("{v} {m} • {f} • {c}  {id}"));
    }
    Some((summary(&rows, english),lines.join("\n")))
}
