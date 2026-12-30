//! Block I/O targets: a set of test files (file mode), a raw disk (see
//! `platform::RawDisk`) and an in-memory simulated drive for tests.
//!
//! Everything addresses one linear "test stream": in file mode stream offset
//! `n` lives in file `n / FILE_SIZE + 1` at `n % FILE_SIZE`; on a raw disk it is
//! the disk byte offset.

use std::alloc::{Layout, alloc_zeroed, dealloc};
use std::fs::{File, OpenOptions};
use std::io;
#[cfg(unix)]
use std::os::unix::fs::{FileExt, OpenOptionsExt};
#[cfg(windows)]
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

pub const ALIGN: usize = 4096;
pub const MIB: u64 = 1 << 20;
pub const GIB: u64 = 1 << 30;
pub const FILE_SIZE: u64 = GIB;

/// Haiku's O_DIRECT (fcntl.h), which the libc crate does not define.
#[cfg(target_os = "haiku")]
const O_DIRECT: i32 = 0x0010_0000;
#[cfg(all(unix, not(target_os = "haiku")))]
use libc::O_DIRECT;

pub const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
pub const FILE_FLAG_WRITE_THROUGH: u32 = 0x8000_0000;

/// Open bypassing the OS cache (unbuffered / O_DIRECT), shared with other
/// openers; `write_through` also makes each write durable before it returns.
pub fn direct(o: &mut OpenOptions, write_through: bool) -> &mut OpenOptions {
    #[cfg(windows)]
    {
        o.share_mode(3).custom_flags(FILE_FLAG_NO_BUFFERING | if write_through { FILE_FLAG_WRITE_THROUGH } else { 0 })
    }
    #[cfg(unix)]
    {
        o.custom_flags(O_DIRECT | libc::O_NOFOLLOW | if write_through { libc::O_DSYNC } else { 0 })
    }
}

/// Independent I/O handle for the already-open object; never resolve its path again.
pub fn io_handle(file: &File, write: bool) -> io::Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::io::{AsRawHandle, FromRawHandle};
        use windows_sys::Win32::{Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE}, Storage::FileSystem::{ReOpenFile, FILE_SHARE_READ, FILE_SHARE_WRITE}};
        // Duplicating a synchronous Windows handle would serialize QD32 workers.
        let access = GENERIC_READ | if write { GENERIC_WRITE } else { 0 };
        let h = unsafe { ReOpenFile(file.as_raw_handle(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH) };
        if h == INVALID_HANDLE_VALUE { return Err(io::Error::last_os_error()); }
        Ok(unsafe { File::from_raw_handle(h) })
    }
    #[cfg(unix)]
    {
        let _ = write;
        file.try_clone()
    }
}

/// Refuse a path that is a link (symlink, junction or other reparse point). Test files
/// live on the drive under test; a crafted drive could otherwise point one at the
/// system disk, and writing or cleaning would follow it.
pub fn no_link(p: &Path) -> io::Result<()> {
    let m = match std::fs::symlink_metadata(p) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    #[cfg(windows)]
    let link = m.file_type().is_symlink() || std::os::windows::fs::MetadataExt::file_attributes(&m) & 0x400 != 0;
    #[cfg(unix)]
    let link = m.file_type().is_symlink();
    if link {
        return Err(io::Error::other(format!("{} is a link; refusing to follow it", p.display())));
    }
    Ok(())
}

/// Positioned read (does not use or move a shared file position).
pub fn pread(f: &File, buf: &mut [u8], off: u64) -> io::Result<usize> {
    #[cfg(windows)]
    {
        f.seek_read(buf, off)
    }
    #[cfg(unix)]
    {
        f.read_at(buf, off)
    }
}

pub fn pwrite(f: &File, buf: &[u8], off: u64) -> io::Result<usize> {
    #[cfg(windows)]
    {
        f.seek_write(buf, off)
    }
    #[cfg(unix)]
    {
        f.write_at(buf, off)
    }
}

/// Writes all of `buf` at `off`; a write of zero bytes is an error.
pub fn pwrite_all(f: &File, buf: &[u8], off: u64) -> io::Result<()> {
    let mut done = 0;
    while done < buf.len() {
        let n = pwrite(f, &buf[done..], off + done as u64)?;
        if n == 0 { return Err(io::Error::new(io::ErrorKind::WriteZero, "disk stopped accepting writes")); }
        done += n;
    }
    Ok(())
}

/// Reads into `buf` at `off` until it is full or the data ends; returns bytes read.
pub fn pread_full(f: &File, buf: &mut [u8], off: u64) -> io::Result<usize> {
    let mut done = 0;
    while done < buf.len() {
        let n = pread(f, &mut buf[done..], off + done as u64)?;
        if n == 0 {
            break;
        }
        done += n;
    }
    Ok(done)
}

/// Page-aligned heap buffer, as unbuffered I/O requires.
pub struct AlignedBuf {
    ptr: *mut u8,
    len: usize,
}

unsafe impl Send for AlignedBuf {}
unsafe impl Sync for AlignedBuf {}

impl AlignedBuf {
    pub fn new(len: usize) -> Self {
        let len = len.max(ALIGN);
        let ptr = unsafe { alloc_zeroed(Layout::from_size_align(len, ALIGN).unwrap()) };
        assert!(!ptr.is_null(), "out of memory");
        AlignedBuf { ptr, len }
    }
}

impl Drop for AlignedBuf {
    fn drop(&mut self) {
        unsafe { dealloc(self.ptr, Layout::from_size_align(self.len, ALIGN).unwrap()) }
    }
}

impl std::ops::Deref for AlignedBuf {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl std::ops::DerefMut for AlignedBuf {
    fn deref_mut(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

pub fn is_disk_full(e: &io::Error) -> bool {
    #[cfg(windows)]
    let codes: &[i32] = &[112, 39]; // DISK_FULL, HANDLE_DISK_FULL
    #[cfg(unix)]
    let codes: &[i32] = &[libc::ENOSPC, libc::EDQUOT];
    e.raw_os_error().is_some_and(|c| codes.contains(&c))
}

/// The device went away (unplugged, reset, reader lost the card).
pub fn is_disconnect(e: &io::Error) -> bool {
    // ERROR_FILE_NOT_FOUND, PATH_NOT_FOUND, INVALID_HANDLE, NOT_READY, DEV_NOT_EXIST,
    // NO_SUCH_DEVICE, FILE_INVALID, DEVICE_NOT_CONNECTED, DEVICE_REMOVED
    #[cfg(windows)]
    let codes: &[i32] = &[2, 3, 6, 21, 55, 433, 1006, 1167, 1617];
    // A pulled USB disk gives ENODEV/ENXIO; ENOENT once its mount is gone.
    #[cfg(unix)]
    let codes: &[i32] = &[libc::ENODEV, libc::ENXIO, libc::ENOENT, libc::ESHUTDOWN];
    e.raw_os_error().is_some_and(|c| codes.contains(&c))
}

pub trait Dev: Send {
    /// Bytes available for the test stream.
    fn len(&self) -> u64;
    fn write_at(&mut self, off: u64, buf: &[u8]) -> io::Result<()>;
    /// Reads up to `buf.len()`; returns bytes read (short only at the end of data).
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> io::Result<usize>;
    fn flush(&mut self) -> io::Result<()>;
    /// Independent handle to the same opened device, never a fresh path lookup.
    fn fork(&mut self) -> io::Result<Box<dyn Dev>> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "independent handles unavailable"))
    }
    /// Maximum discard request accepted by the OS, when known.
    fn discard_max_bytes(&self) -> Option<u64> { None }
    fn discard(&mut self, _off: u64, _len: u64) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "discard unavailable"))
    }
    /// Smallest addressable sector (buffers may require stricter alignment).
    fn sector_size(&self) -> usize { self.align() }
    /// Granularity reads and writes must be aligned to.
    fn align(&self) -> usize {
        ALIGN
    }
    /// Whether `[off, off + len)` may be written at all (free-space mode can only
    /// reach the clusters it allocated).
    fn usable(&self, _off: u64, _len: u64) -> bool {
        true
    }
}

/// Worker handle; the owner keeps the raw disk's locks alive until workers join.
pub struct IoHandle {
    pub file: File,
    pub size: u64,
    pub alignment: usize,
    pub writable: bool,
}

impl Dev for IoHandle {
    fn len(&self) -> u64 { self.size }
    fn align(&self) -> usize { self.alignment }
    fn write_at(&mut self, off: u64, buf: &[u8]) -> io::Result<()> {
        if !self.writable { return Err(io::Error::new(io::ErrorKind::PermissionDenied, "read-only handle")); }
        if off > self.size || buf.len() as u64 > self.size - off { return Err(io::Error::other("write outside device")); }
        if pwrite(&self.file, buf, off)? != buf.len() { return Err(io::Error::new(io::ErrorKind::WriteZero, "short write")); }
        Ok(())
    }
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> io::Result<usize> { pread(&self.file, buf, off) }
    fn flush(&mut self) -> io::Result<()> { if self.writable { self.file.sync_all() } else { Ok(()) } }
}

/// Delete through the validated handle, never by reopening the public name.
#[cfg(windows)]
pub(crate) fn remove_owned(_path: &Path, f: &File, check: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{FILE_DISPOSITION_INFO, FileDispositionInfo, SetFileInformationByHandle};
    check()?;
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    let ok = unsafe { SetFileInformationByHandle(f.as_raw_handle(), FileDispositionInfo,
        (&raw const info).cast(), size_of::<FILE_DISPOSITION_INFO>() as u32) };
    if ok == 0 { return Err(io::Error::last_os_error()); }
    Ok(())
}

#[cfg(unix)]
pub(crate) fn check_identity(path: &Path, f: &File) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let owned = f.metadata()?;
    let current = std::fs::symlink_metadata(path)?;
    if (owned.dev(), owned.ino()) != (current.dev(), current.ino()) {
        return Err(io::Error::other("test file was replaced; refusing removal"));
    }
    Ok(())
}

/// Unix has no unlink-by-handle. Claim the name first, then compare against
/// the still-open inode. Never unlink the public path, even on rollback.
#[cfg(unix)]
pub(crate) fn remove_owned(path: &Path, f: &File, check: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    let private = path.with_file_name(format!(".ft-{:016x}", crate::pattern::new_tag()));
    std::fs::DirBuilder::new().mode(0o700).create(&private)?;
    use std::os::{fd::AsRawFd, unix::fs::{MetadataExt, OpenOptionsExt}};
    // Pin the quarantine directory even when its public name changes.
    let dir = std::fs::OpenOptions::new().read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(&private)?;
    let meta = dir.metadata()?;
    if meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0 {
        return Err(io::Error::other("unsafe cleanup directory permissions"));
    }
    let fd = dir.as_raw_fd();
    let source = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())?;
    let name = c"data".as_ptr();
    let moved = private.join("data");
    let checked = |rc: i32| if rc == 0 { Ok(()) } else { Err(io::Error::last_os_error()) };
    let unlink = || checked(unsafe { libc::unlinkat(fd, name, 0) });
    let result = checked(unsafe { libc::renameat(libc::AT_FDCWD, source.as_ptr(), fd, name) }).and_then(|_| {
        let removal = check().and_then(|_| {
            let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
            checked(unsafe { libc::fstatat(fd, name, stat.as_mut_ptr(), libc::AT_SYMLINK_NOFOLLOW) })?;
            let current = unsafe { stat.assume_init() };
            let owned = f.metadata()?;
            if (owned.dev(), owned.ino()) != (current.st_dev as u64, current.st_ino as u64) {
                return Err(io::Error::other("test file was replaced; refusing removal"));
            }
            unlink()
        });
        removal.map_err(|e| {
            // A hard link restores the original name only if still vacant.
            // If unavailable (e.g. FAT), leave the object and report its path.
            if unsafe { libc::linkat(fd, name, libc::AT_FDCWD, source.as_ptr(), 0) } == 0 && unlink().is_ok() {
                e
            } else {
                io::Error::other(format!("{e}; preserved at {}", moved.display()))
            }
        })
    });
    if check_identity(&private, &dir).is_ok() { let _ = std::fs::remove_dir(private); }
    result
}

/// Test files `00001.ftd`, `00002.ftd`, ... of `FILE_SIZE` bytes each, opened unbuffered.
pub struct FileSet {
    pub dir: PathBuf,
    pub ext: &'static str,
    pub file_size: u64,
    pub len: u64,
    // Spot checks of earlier files must not evict the exclusively created writer.
    reader: Option<(u64, File)>,
    writer: Option<(u64, File, u64)>, // index, handle, completed bytes
    #[cfg(test)]
    write_fn: fn(&File, &[u8], u64) -> io::Result<usize>,
    /// File system the folder is on; every file opened must be on it too.
    fs: Option<u64>,
}

impl FileSet {
    pub fn new(dir: &Path, len: u64) -> Self {
        FileSet {
            dir: dir.to_path_buf(), ext: "ftd", file_size: FILE_SIZE, len,
            reader: None, writer: None, fs: crate::platform::fs_id_path(dir).ok(),
            #[cfg(test)]
            write_fn: pwrite,
        }
    }

    /// h2testw's `1.h2w`, `2.h2w`, ... in `dir`.
    pub fn h2testw(dir: &Path, len: u64) -> Self {
        FileSet { ext: "h2w", ..Self::new(dir, len) }
    }

    pub fn path(&self, idx: u64) -> PathBuf {
        if self.ext == "h2w" {
            self.dir.join(format!("{}.h2w", idx + 1))
        } else {
            self.dir.join(format!("{:05}.{}", idx + 1, self.ext))
        }
    }

    fn file(&mut self, idx: u64, create: bool) -> io::Result<&File> {
        if matches!(&self.writer, Some((i, _, _)) if *i == idx) {
            return Ok(&self.writer.as_ref().unwrap().1);
        }
        if create || !matches!(&self.reader, Some((i, _)) if *i == idx) {
            if create { self.close()?; }
            no_link(&self.path(idx))?;
            let mut o = OpenOptions::new();
            o.read(true);
            direct(&mut o, false);
            if create {
                o.write(true).create_new(true);
                #[cfg(windows)]
                {
                    use windows_sys::Win32::{Foundation::{GENERIC_READ, GENERIC_WRITE}, Storage::FileSystem::DELETE};
                    o.access_mode(GENERIC_READ | GENERIC_WRITE | DELETE);
                }
            }
            let f = o.open(self.path(idx))?;
            // A swapped folder or an unmounted drive must not send writes elsewhere.
            if let Some(id) = self.fs {
                if crate::platform::fs_id(&f)? != id {
                    return Err(io::Error::other(format!("{} is not on the drive under test; stopping", self.path(idx).display())));
                }
            }
            if create { self.writer = Some((idx, f, 0)); } else { self.reader = Some((idx, f)); }
        }
        Ok(if create { &self.writer.as_ref().unwrap().1 } else { &self.reader.as_ref().unwrap().1 })
    }

    fn discard_failed_first_write(&mut self) -> io::Result<()> {
        self.discard_with(|| {})
    }

    fn discard_with(&mut self, before_remove: impl FnOnce()) -> io::Result<()> {
        let (idx, f, _) = self.writer.take().unwrap();
        #[cfg(unix)]
        check_identity(&self.path(idx), &f)?;
        before_remove();
        remove_owned(&self.path(idx), &f, || Ok(()))
    }

    /// Total bytes in existing data files (stops at the first missing file).
    pub fn existing_len(dir: &Path, ext: &str) -> (u64, u64) {
        let fs = if ext == "h2w" { Self::h2testw(dir, 0) } else { Self::new(dir, 0) };
        let (mut total, mut n) = (0, 0);
        while let Ok(m) = std::fs::metadata(fs.path(n)) {
            total += m.len();
            n += 1;
        }
        (total, n)
    }

    pub fn close(&mut self) -> io::Result<()> {
        self.reader = None;
        if let Some((_, f, _)) = self.writer.take() {
            f.sync_all()?;
        }
        Ok(())
    }
}

impl Dev for FileSet {
    fn len(&self) -> u64 {
        self.len
    }
    fn write_at(&mut self, off: u64, buf: &[u8]) -> io::Result<()> {
        let fsz = self.file_size;
        let (idx, pos) = (off / fsz, off % fsz);
        debug_assert!(pos + buf.len() as u64 <= fsz);
        if buf.is_empty() { return Ok(()); }
        let completed = self.writer.as_ref().filter(|w| w.0 == idx).map_or(0, |w| w.2);
        if pos != completed {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "test files are append-only"));
        }
        #[cfg(test)]
        let pwrite = self.write_fn;
        let f = self.file(idx, true)?;
        let error = match pwrite(f, buf, pos) {
            Ok(n) if n == buf.len() => {
                self.writer.as_mut().unwrap().2 += n as u64;
                return Ok(());
            }
            Ok(_) => {
                #[cfg(unix)]
                let code = libc::ENOSPC;
                #[cfg(windows)]
                let code = 112;
                io::Error::from_raw_os_error(code)
            }
            Err(e) => e,
        };
        // write_pass may retry at this same offset with a smaller block.
        let rollback = if pos == 0 { self.discard_failed_first_write() } else { f.set_len(pos) };
        if let Err(e) = rollback {
            return Err(io::Error::other(format!("{error}; test file rollback failed: {e}")));
        }
        Err(error)
    }
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> io::Result<usize> {
        let fsz = self.file_size;
        let (idx, pos) = (off / fsz, off % fsz);
        let dir_ok = self.dir.is_dir();
        let f = match self.file(idx, false) {
            Ok(f) => f,
            // A missing file is missing data (reported as such), not a lost device.
            Err(e) if e.kind() == io::ErrorKind::NotFound && dir_ok => return Ok(0),
            Err(e) => return Err(e),
        };
        pread_full(f, buf, pos)
    }
    fn flush(&mut self) -> io::Result<()> {
        if let Some((_, f, _)) = &self.writer {
            f.sync_all()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod file_set_tests {
    use super::*;
    use crate::{ctx::Ctx, engine::{Stop, write_pass}, fulltest::{MANIFEST, Manifest, clean}, pattern::Pattern};

    fn fixture() -> FileSet {
        let root = std::env::temp_dir().join(format!("ft-{:016x}", crate::pattern::new_tag()));
        let dir = crate::fulltest::data_dir(&root);
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(&dir).unwrap();
        FileSet::new(&dir, 4 * MIB)
    }

    fn full() -> io::Error {
        #[cfg(unix)]
        let code = libc::ENOSPC;
        #[cfg(windows)]
        let code = 112;
        io::Error::from_raw_os_error(code)
    }

    #[test]
    #[cfg(unix)]
    fn rollback_protects_replacement_after_identity_check() {
        let mut files = fixture();
        let path = files.path(0);
        files.file(0, true).unwrap();
        let result = files.discard_with(|| {
            std::fs::rename(&path, path.with_extension("old")).unwrap();
            std::fs::write(&path, b"other").unwrap();
        });
        let contents = std::fs::read(path);
        std::fs::remove_dir_all(files.dir.parent().unwrap()).unwrap();
        assert!(result.is_err());
        assert_eq!(contents.unwrap(), b"other");
    }

    #[test]
    fn disk_full_empty_first_write() {
        check_disk_full(0, |_, _, _| Err(full()));
    }

    #[test]
    fn disk_full_short_first_write() {
        check_disk_full(0, |f, b, pos| pwrite(f, &b[..ALIGN], pos));
    }

    #[test]
    fn disk_full_partial_final_retry() {
        check_disk_full(3 * MIB, |f, b, pos| {
            // Fail the large append, succeed on one smaller retry, then
            // write a prefix before reporting ENOSPC on the last retry.
            if pos == 2 * MIB && b.len() as u64 > MIB { return Err(full()); }
            if pos == 3 * MIB {
                pwrite(f, &b[..ALIGN], pos)?;
                return Err(full());
            }
            pwrite(f, b, pos)
        });
    }

    fn check_disk_full(expected: u64, write: fn(&File, &[u8], u64) -> io::Result<usize>) {
        let mut files = fixture();
        files.write_fn = write;
        let pattern = Pattern::Seeded { tag: 42 };
        let wr = write_pass(&mut files, pattern, 0, 4 * MIB, (2 * MIB) as usize, &Ctx::new(), None);
        files.close().unwrap();
        let root = files.dir.parent().unwrap();
        let m = Manifest {
            tool: crate::report::tool_name(), created: crate::engine::now(), mode: "file".into(),
            pattern, bytes: wr.end, complete: true, file_size: FILE_SIZE, volume_guid: None,
            disk_instance: None, disk_id: None, claimed: files.len,
        };
        std::fs::write(files.dir.join(MANIFEST), serde_json::to_vec(&m).unwrap()).unwrap();
        let actual = FileSet::existing_len(&files.dir, "ftd");
        let cleaned = clean(root);
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(wr.stop, Stop::DiskFull);
        assert_eq!(wr.end, expected);
        let count = u64::from(wr.end > 0);
        assert_eq!(actual, (wr.end, count));
        assert_eq!(cleaned.unwrap().0, count + 1);
    }

    #[test]
    fn failed_rewrite_cannot_remove_completed_data() {
        let mut files = fixture();
        let buf = AlignedBuf::new(ALIGN);
        files.write_at(0, &buf).unwrap();
        files.write_fn = |_, _, _| panic!("must reject non-append before writing");
        let result = files.write_at(0, &buf);
        files.close().unwrap();
        let len = files.path(0).metadata().unwrap().len();
        std::fs::remove_dir_all(files.dir.parent().unwrap()).unwrap();
        assert!(result.is_err());
        assert_eq!(len, ALIGN as u64);
    }

    #[test]
    fn spot_read_keeps_current_append_handle() {
        let mut files = fixture();
        files.file_size = 2 * ALIGN as u64;
        let mut buf = AlignedBuf::new(ALIGN);
        files.write_at(0, &buf).unwrap();
        files.write_at(files.file_size, &buf).unwrap();
        files.read_at(0, &mut buf).unwrap();
        let result = files.write_at(files.file_size + ALIGN as u64, &buf);
        files.close().unwrap();
        std::fs::remove_dir_all(files.dir.parent().unwrap()).unwrap();
        result.unwrap();
    }

    #[test]
    fn first_write_refuses_collision_even_after_preread() {
        let mut files = fixture();
        let mut buf = AlignedBuf::new(ALIGN);
        std::fs::write(files.path(0), [7; ALIGN]).unwrap();
        files.read_at(0, &mut buf).unwrap();
        buf.fill(9);
        let result = files.write_at(0, &buf);
        files.close().unwrap();
        let contents = std::fs::read(files.path(0)).unwrap();
        std::fs::remove_dir_all(files.dir.parent().unwrap()).unwrap();
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(contents, [7; ALIGN]);
    }
}

/// Simulated drive for tests: a real region of `real` bytes; what happens beyond
/// it depends on `mode`.
pub struct MemDev {
    pub data: Vec<u8>,
    pub claimed: u64,
    pub mode: SimMode,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SimMode {
    Genuine,
    /// Addresses wrap modulo the real size (address bits ignored).
    Wrap,
    /// A prefix is real; later addresses wrap through the remaining storage.
    Ring { prefix: u64 },
    /// Writes beyond the real size are dropped; reads return zeros.
    Drop,
    /// Every write is silently ignored.
    ReadOnly,
}

impl MemDev {
    pub fn new(real: u64, claimed: u64, mode: SimMode) -> Self {
        MemDev { data: vec![0; real as usize], claimed, mode }
    }
    fn map(&self, off: u64) -> Option<usize> {
        let real = self.data.len() as u64;
        match self.mode {
            SimMode::Wrap => Some((off % real) as usize),
            SimMode::Ring { prefix } if off >= prefix => Some((prefix + (off - prefix) % (real - prefix)) as usize),
            _ if off < real => Some(off as usize),
            _ => None,
        }
    }
}

impl Dev for MemDev {
    fn sector_size(&self) -> usize { 512 }
    fn len(&self) -> u64 {
        self.claimed
    }
    fn write_at(&mut self, off: u64, buf: &[u8]) -> io::Result<()> {
        if self.mode == SimMode::ReadOnly {
            return Ok(());
        }
        for (i, chunk) in buf.chunks(512).enumerate() {
            if let Some(p) = self.map(off + i as u64 * 512) {
                self.data[p..p + chunk.len()].copy_from_slice(chunk);
            }
        }
        Ok(())
    }
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> io::Result<usize> {
        for (i, chunk) in buf.chunks_mut(512).enumerate() {
            match self.map(off + i as u64 * 512) {
                Some(p) => chunk.copy_from_slice(&self.data[p..p + chunk.len()]),
                None => chunk.fill(0),
            }
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
#[derive(Clone)]
pub struct CacheDev {
    pub state: std::sync::Arc<std::sync::Mutex<CacheState>>,
    pub clock: crate::engine::Clock,
}

#[cfg(test)]
pub struct CacheState {
    pub disk: MemDev,
    pub cache: u64,
    pub available: f64,
    pub fast: f64,
    pub slow: f64,
    pub refill: f64,
    pub last: f64,
    pub written: u64,
    pub trim: bool,
}

#[cfg(test)]
impl CacheDev {
    pub fn new(real: u64, claimed: u64, mode: SimMode, cache: u64, fast: f64, slow: f64) -> Self {
        Self { clock: crate::engine::Clock::simulated(), state: std::sync::Arc::new(std::sync::Mutex::new(CacheState {
            disk: MemDev::new(real, claimed, mode), cache, available: cache as f64, fast, slow, refill: cache as f64 / 3.0, last: 0.0, written: 0, trim: true,
        })) }
    }
}

#[cfg(test)]
impl Dev for CacheDev {
    fn sector_size(&self) -> usize { 512 }
    fn len(&self) -> u64 { self.state.lock().unwrap().disk.len() }
    fn fork(&mut self) -> io::Result<Box<dyn Dev>> { Ok(Box::new(self.clone())) }
    fn write_at(&mut self, off: u64, buf: &[u8]) -> io::Result<()> {
        let mut s = self.state.lock().unwrap();
        let idle = (self.clock.now() - s.last).max(0.0);
        s.available = (s.available + idle * s.refill).min(s.cache as f64);
        let fast = s.available.min(buf.len() as f64);
        self.clock.sleep((fast / s.fast + (buf.len() as f64 - fast) / s.slow).max(0.000001));
        s.available -= fast;
        s.last = self.clock.now();
        s.written += buf.len() as u64;
        s.disk.write_at(off, buf)
    }
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> io::Result<usize> {
        let mut s = self.state.lock().unwrap();
        self.clock.sleep((buf.len() as f64 / (4 * MIB) as f64).max(0.000001));
        s.disk.read_at(off, buf)
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
    fn discard(&mut self, off: u64, len: u64) -> io::Result<()> {
        let mut s = self.state.lock().unwrap();
        if !s.trim { return Err(io::Error::new(io::ErrorKind::Unsupported, "no trim")); }
        let end = (off + len).min(s.disk.data.len() as u64) as usize;
        if (off as usize) < end { s.disk.data[off as usize..end].fill(0); }
        s.available = s.cache as f64;
        Ok(())
    }
}
