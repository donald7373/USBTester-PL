//! Read-only surface scan: read every sector, time it, and map bad and slow regions.

use crate::ctx::Ctx;
use crate::dev::{AlignedBuf, Dev, is_disconnect};
use crate::engine::{BadRange, Event, IoStats, MapPoint, Stop, push_range};
use crate::report::size;
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ScanResult {
    pub stats: IoStats,
    pub size: u64,
    /// End of the fully scanned region, including unreadable areas.
    #[serde(default)]
    pub scanned: u64,
    /// Successful primary reads, grouped by duration (not recovery or confirmation reads).
    #[serde(default)]
    pub latency: [u64; 4],
    #[serde(default)]
    pub confirmed: u64,
    /// Bytes in blocks that could not be read.
    pub bad_bytes: u64,
    pub unit: u64,
    pub bad_ranges: Vec<BadRange>,
    pub slow: Vec<MapPoint>,
    pub stop: Stop,
    pub events: Vec<Event>,
}

impl ScanResult {
    pub fn summary_lines(&self) -> Vec<String> {
        let mut v = vec![format!(
            "Surface scan: read {} of {} at {:.1} MB/s; slowest read {:.0} ms at {}; {} reads over 1 s.",
            size(self.stats.bytes),
            size(self.size),
            self.stats.mb_s,
            self.stats.worst_ms,
            size(self.stats.worst_at),
            self.stats.stalls_over_1s
        )];
        if self.latency != [0; 4] {
            let [a,b,c,d] = self.latency;
            v.push(format!("Primary reads: <10 ms: {a}, 10–49 ms: {b}, 50–249 ms: {c}, >=250 ms: {d}. Identical slow re-reads: {}.", self.confirmed));
        }
        for e in self.events.iter().filter(|e| e.kind == "changed").take(10) {
            v.push(format!("Data changed at byte {}. Check for concurrent writes.", e.offset));
        }
        if self.scanned < self.size {
            v.push("Incomplete scan: untested areas remain.".into());
        } else if self.stop != Stop::Done {
            v.push("Scan interrupted despite full primary coverage.".into());
        } else if self.bad_bytes == 0 {
            v.push("No unreadable sectors.".into());
        }
        if self.bad_bytes > 0 {
            v.push(format!("{} unreadable in {} region(s):", size(self.bad_bytes), self.bad_ranges.len()));
            for r in self.bad_ranges.iter().take(10) {
                v.push(format!("  {} - {} (0x{:x})", size(r.start), size(r.end), r.start));
            }
        }
        for s in self.slow.iter().take(10) {
            v.push(format!("Slow region at {}: {:.1} MB/s (slowest read {:.0} ms)", size(s.pos), s.mb_s, s.worst_ms));
        }
        if self.stop == Stop::Disconnected {
            v.push("The drive disconnected during the scan.".into());
        }
        if self.events.iter().any(|e| e.kind == "io-error") {
            v.push("Read or confirmation failed. The original errors remain part of this result.".into());
        }
        v
    }
}

pub fn run_scan(dev: &mut dyn Dev, limit: Option<u64>, block: usize, ctx: &Ctx) -> ScanResult {
    let len = limit.unwrap_or(u64::MAX).min(dev.len()) / 4096 * 4096;
    let unit = dev.align() as u64;
    let mut r = ScanResult { stats: IoStats::default(), size: len, scanned: 0, latency: [0; 4], confirmed: 0, bad_bytes: 0, unit, bad_ranges: vec![], slow: vec![], stop: Stop::Done, events: vec![] };
    if unit == 0 || block == 0 || !(block as u64).is_multiple_of(unit) || !len.is_multiple_of(unit) {
        r.stop = Stop::Error("Invalid scan block or alignment.".into());
        return r;
    }
    if len == 0 {
        r.stop = Stop::Error("The scan size is smaller than one 4096-byte block.".into());
        return r;
    }
    let mut buf = AlignedBuf::new(block);
    let mut check = AlignedBuf::new(block);
    let mut small = AlignedBuf::new(unit as usize);
    let mut off = 0u64;
    ctx.phase("Scanning (read-only)", len);
    let bad = |r: &mut ScanResult, o: u64, n: u64| {
        r.bad_bytes += n;
        ctx.mark(o, o + n, "unreadable");
        push_range(&mut r.bad_ranges, o, n, "unreadable");
    };
    while off < len {
        if ctx.cancelled() {
            r.stop = Stop::Cancelled;
            break;
        }
        let n = (block as u64).min(len - off) as usize;
        let t = Instant::now();
        match dev.read_at(off, &mut buf[..n]).and_then(|got| {
            if got == n { Ok(got) } else { Err(std::io::Error::other(format!("Short read: {got}/{n}"))) }
        }) {
            Ok(got) => {
                let secs = t.elapsed().as_secs_f64();

                let bucket = [0.010,0.050,0.250].partition_point(|&limit| secs >= limit);
                r.latency[bucket] += 1;
                if bucket == 3 && !ctx.cancelled() {
                    match dev.read_at(off, &mut check[..n]) {
                        Ok(k) if k == n => {
                            if let Some(i) = buf[..n].iter().zip(&check[..n]).position(|(a,b)| a != b) {
                                r.events.push(Event::new(off + i as u64, 1, "changed", "First mismatch on slow re-read"));
                            } else { r.confirmed += 1; }
                        }
                        Ok(k) => r.events.push(Event::new(off, n as u64, "io-error", format!("Short confirmation: {k}/{n}"))),
                        Err(e) if is_disconnect(&e) => {
                            r.events.push(Event::new(off,n as u64,"disconnect",e.to_string()));
                            r.stop = Stop::Disconnected;
                        }
                        Err(e) => r.events.push(Event::new(off,n as u64,"io-error",e.to_string())),
                    }
                }
                r.stats.record(off, got, secs);
                ctx.sample(off, got as f64 / 1e6 / secs.max(1e-9));
            }
            Err(e) if is_disconnect(&e) => {
                r.stats.record(off, 0, t.elapsed().as_secs_f64());
                r.events.push(Event::new(off, n as u64, "disconnect", e.to_string()));
                r.stop = Stop::Disconnected;
                break;
            }
            Err(e) => {
                // Find the bad blocks inside this chunk.
                r.stats.record(off, 0, t.elapsed().as_secs_f64());
                r.events.push(Event::new(off, n as u64, "io-error", e.to_string()));
                ctx.log(format!("Read error at {}: {e}; locating bad blocks", size(off)));
                let mut o = off;
                while o < off + n as u64 {
                    if ctx.cancelled() {
                        r.stop = Stop::Cancelled;
                        break;
                    }
                    let count = unit.min(off + n as u64 - o) as usize;
                    let t = Instant::now();
                    match dev.read_at(o, &mut small[..count]) {
                        Ok(got) => {
                            let secs = t.elapsed().as_secs_f64();
                            r.stats.record(o, got, secs);
                            ctx.sample(o, got as f64 / 1e6 / secs.max(1e-9));
                            if got < count {
                                bad(&mut r, o + got as u64, (count - got) as u64);
                            }
                        }
                        Err(e) if is_disconnect(&e) => {
                            r.stats.record(o, 0, t.elapsed().as_secs_f64());
                            r.events.push(Event::new(o, count as u64, "disconnect", e.to_string()));
                            r.stop = Stop::Disconnected;
                            break;
                        }
                        Err(_) => {
                            r.stats.record(o, 0, t.elapsed().as_secs_f64());
                            bad(&mut r, o, count as u64);
                        }
                    }
                    o += count as u64;
                    r.scanned = o;
                    ctx.progress(o);
                }
                if matches!(r.stop, Stop::Disconnected | Stop::Cancelled) {
                    break;
                }
            }
        }
        off += n as u64;
        r.scanned = off;
        ctx.progress(off);
        // A confirmation disconnect still leaves the primary read complete.
        if r.stop == Stop::Disconnected {
            break;
        }
    }
    if r.stop == Stop::Done && ctx.cancelled() {
        r.stop = Stop::Cancelled;
    }
    r.stats.finish(200);
    r.slow = r.stats.slow_regions().into_iter().cloned().collect();
    r
}
