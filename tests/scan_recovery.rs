use flashtester::{ctx::Ctx, dev::Dev, engine::Stop, scan::run_scan};
use std::io;

const UNIT: usize = 4096;
const BLOCK: usize = 128 * UNIT;

struct RecoveringDisk {
    bad_units: u64,
    small_reads: u64,
    cancel_after: Option<(u64, Ctx)>,
}

impl Dev for RecoveringDisk {
    fn len(&self) -> u64 { BLOCK as u64 }
    fn write_at(&mut self, _: u64, _: &[u8]) -> io::Result<()> { panic!("scan must never write") }
    fn flush(&mut self) -> io::Result<()> { panic!("scan must never flush") }
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> io::Result<usize> {
        if buf.len() > UNIT {
            return Err(io::Error::other("large read failed"));
        }
        self.small_reads += 1;
        if let Some((after, ctx)) = &self.cancel_after {
            if self.small_reads == *after { ctx.cancel(); }
        }
        if off < self.bad_units * UNIT as u64 {
            return Err(io::Error::other("unreadable block"));
        }
        buf.fill(0);
        Ok(buf.len())
    }
}

#[test]
fn recovered_reads_count_as_read_without_erasing_initial_error() {
    let mut dev = RecoveringDisk { bad_units: 0, small_reads: 0, cancel_after: None };
    let result = run_scan(&mut dev, None, BLOCK, &Ctx::new());
    assert_eq!(result.stop, Stop::Done);
    assert_eq!(result.stats.bytes, BLOCK as u64);
    assert_eq!(result.scanned, BLOCK as u64);
    assert_eq!(result.bad_bytes, 0);
    assert!(result.stats.seconds > 0.0 && result.stats.mb_s > 0.0);
    assert_eq!(result.events.len(), 1);
    assert_eq!(result.events[0].kind, "io-error");
    assert!(result.summary_lines().iter().any(|s| s.contains("original errors remain")));
}

#[test]
fn scan_continues_after_64_bad_blocks() {
    let mut dev = RecoveringDisk { bad_units: 64, small_reads: 0, cancel_after: None };
    let result = run_scan(&mut dev, None, BLOCK, &Ctx::new());
    assert_eq!(dev.small_reads, 128);
    assert_eq!(result.bad_bytes, 64 * UNIT as u64);
    assert_eq!(result.stats.bytes, 64 * UNIT as u64);
    assert_eq!(result.scanned, BLOCK as u64);
    assert_eq!(result.bad_ranges.len(), 1);
    assert_eq!(result.bad_ranges[0].end, 64 * UNIT as u64);
}

#[test]
fn cancellation_keeps_partial_fallback_coverage() {
    let ctx = Ctx::new();
    let mut dev = RecoveringDisk { bad_units: 0, small_reads: 0, cancel_after: Some((10, ctx.clone())) };
    let result = run_scan(&mut dev, None, BLOCK, &ctx);
    assert_eq!(result.stop, Stop::Cancelled);
    assert_eq!(result.scanned, 10 * UNIT as u64);
    assert_eq!(result.stats.bytes, 10 * UNIT as u64);
    assert_eq!(result.bad_bytes, 0);
    assert!(result.summary_lines().join(" ").contains("untested areas remain"));
}

#[test]
fn sub_block_scan_is_rejected_without_reads() {
    let mut dev = RecoveringDisk { bad_units: 0, small_reads: 0, cancel_after: None };
    let result = run_scan(&mut dev, Some(1), BLOCK, &Ctx::new());
    assert!(matches!(result.stop, Stop::Error(_)));
    assert_eq!(result.stats.bytes, 0);
    assert_eq!(result.scanned, 0);
    assert_eq!(dev.small_reads, 0);
}
struct ShortDisk;
impl Dev for ShortDisk {
    fn len(&self) -> u64 { BLOCK as u64 }
    fn write_at(&mut self, _: u64, _: &[u8]) -> io::Result<()> { panic!() }
    fn flush(&mut self) -> io::Result<()> { panic!() }
    fn read_at(&mut self, _: u64, buf: &mut [u8]) -> io::Result<usize> { Ok(buf.len().min(UNIT)) }
}
#[test]
fn short_read_recovered() {
    let r = run_scan(&mut ShortDisk,None,BLOCK,&Ctx::new());
    assert_eq!(r.bad_bytes,0);
    assert_eq!(r.stats.bytes,BLOCK as u64);
    assert_eq!(r.events[0].kind,"io-error");
}
#[test]
fn cancelled_not_clean() {
    let ctx=Ctx::new(); ctx.cancel();
    let r=run_scan(&mut ShortDisk,None,BLOCK,&ctx);
    assert!(!r.summary_lines().join(" ").contains("No unreadable sectors"));
}
struct SlowDisk<F> {
    reads: usize,
    on_read: F,
}

impl<F: FnMut(usize) -> io::Result<()> + Send> Dev for SlowDisk<F> {
    fn len(&self) -> u64 { BLOCK as u64 }
    fn write_at(&mut self, _: u64, _: &[u8]) -> io::Result<()> { panic!() }
    fn flush(&mut self) -> io::Result<()> { panic!() }
    fn read_at(&mut self, _: u64, buf: &mut [u8]) -> io::Result<usize> {
        self.reads += 1;
        if self.reads == 1 {
            std::thread::sleep(std::time::Duration::from_millis(260));
        }
        (self.on_read)(self.reads)?;
        buf.fill(0);
        Ok(buf.len())
    }
}

fn assert_interrupted_after_coverage(r: &flashtester::scan::ScanResult) {
    let summary = r.summary_lines().join(" ");
    assert!(!summary.contains("untested areas remain"), "{summary}");
    assert!(!summary.contains("No unreadable sectors"), "{summary}");
    assert!(summary.contains("interrupted") && summary.contains("primary coverage"), "{summary}");
}

fn cancel_final_read(read: usize) {
    let ctx = Ctx::new();
    let mut dev = SlowDisk {
        reads: 0,
        on_read: |i| {
            if i == read { ctx.cancel(); }
            Ok(())
        },
    };
    let r = run_scan(&mut dev, None, BLOCK, &ctx);
    assert_eq!(r.stop, Stop::Cancelled);
    assert_eq!(dev.reads, read);
    assert_eq!(r.stats.bytes, BLOCK as u64);
    assert_eq!(r.scanned, BLOCK as u64);
    assert_interrupted_after_coverage(&r);
}

#[test]
fn cancellation_during_final_slow_primary() { cancel_final_read(1); }

#[test]
fn cancellation_during_final_confirmation() { cancel_final_read(2); }

#[test]
fn confirmation_disconnect_keeps_primary_coverage() {
    let mut dev = SlowDisk {
        reads: 0,
        on_read: |i| {
            if i == 2 {
                // ENOENT on Unix, ERROR_FILE_NOT_FOUND on Windows.
                return Err(io::Error::from_raw_os_error(2));
            }
            Ok(())
        },
    };
    let r = run_scan(&mut dev, None, BLOCK, &Ctx::new());
    assert_eq!(r.stop, Stop::Disconnected);
    assert_eq!((r.stats.bytes, r.scanned), (BLOCK as u64, BLOCK as u64));
    assert_eq!(r.confirmed, 0);
    assert_eq!(r.events[0].kind, "disconnect");
    assert_interrupted_after_coverage(&r);
}

struct Changing(u8);
impl Dev for Changing {
    fn len(&self) -> u64 { BLOCK as u64 }
    fn write_at(&mut self, _: u64, _: &[u8]) -> io::Result<()> { panic!() }
    fn flush(&mut self) -> io::Result<()> { panic!() }
    fn read_at(&mut self, _: u64, buf: &mut [u8]) -> io::Result<usize> {
        std::thread::sleep(std::time::Duration::from_millis(260));
        buf[19]=self.0; self.0+=1; Ok(buf.len())
    }
}
#[test]
fn unstable_slow_read_is_reported() {
    let r=run_scan(&mut Changing(0),None,BLOCK,&Ctx::new());
    assert!(r.events.iter().any(|e| e.kind=="changed"));
    assert_eq!(r.stats.bytes,BLOCK as u64);
    assert!(r.summary_lines().join(" ").contains("250 ms"));
}
#[test]
fn reject_misaligned_block() {
    let r=run_scan(&mut ShortDisk,None,UNIT+1,&Ctx::new());
    assert!(matches!(r.stop, Stop::Error(_)));
}
