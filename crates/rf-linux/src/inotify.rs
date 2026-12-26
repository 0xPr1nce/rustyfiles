//! Folder watching on Linux with inotify (issue 2: a deleted, added or renamed file stayed in the list, and a second delete
//! said the file was not there; the watch was a stub, so the view never heard of any change).
//!
//! One thread per watched folder, asleep in `poll` until the kernel has events or the watch is dropped (an eventfd wakes it).
//! Events are gathered until they pause for `debounce` (and at least every `debounce` x 5 during a burst that never pauses),
//! then reported once, as the Windows side does.

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// More names than this in one burst: listing the folder again is cheaper.
const MAX_NAMES: usize = 256;

pub struct Watch {
    stop: Arc<OwnedFd>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let one: u64 = 1;
        unsafe {
            libc::write(self.stop.as_raw_fd(), &one as *const u64 as *const libc::c_void, 8);
        }
    }
}

pub struct Burst {
    pub names: Vec<String>,
    pub rescan: bool,
}

/// Why a folder could not be watched, for the window to say (issue 6346).
#[derive(Debug)]
struct Failed {
    call: String,
    error: std::io::Error,
    /// The system setting whose limit is reached. It counts every program of the user together, so rustyfiles need not be at fault.
    limit: Option<&'static str>,
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.call, self.error)
    }
}

impl std::error::Error for Failed {}

/// Why [`watch`] failed.
pub struct Why {
    /// The system setting whose limit is reached, if that is it.
    pub limit: Option<&'static str>,
    /// The system's own words, without the call.
    pub error: String,
    /// The system or the file system has no such thing as watching: trying again cannot help.
    pub never: bool,
}

pub fn why(e: &anyhow::Error) -> Why {
    match e.downcast_ref::<Failed>() {
        Some(f) => {
            let never = matches!(f.error.raw_os_error(), Some(libc::ENOSYS | libc::EOPNOTSUPP));
            Why { limit: f.limit, error: f.error.to_string(), never }
        }
        None => Why { limit: None, error: e.to_string(), never: false },
    }
}

/// The setting behind an errno of inotify. EMFILE is also what a program gets that has too many files open itself, which that
/// setting has nothing to do with: `files_left` tells the two apart. Pure.
fn limit_setting(errno: Option<i32>, files_left: bool) -> Option<&'static str> {
    match errno {
        Some(libc::EMFILE) if files_left => Some("fs.inotify.max_user_instances"),
        Some(libc::ENOSPC) => Some("fs.inotify.max_user_watches"),
        _ => None,
    }
}

/// The error of an inotify call that just failed.
fn failed(call: String, error: std::io::Error) -> anyhow::Error {
    let spare = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC) };
    if spare >= 0 {
        unsafe { libc::close(spare) };
    }
    let limit = limit_setting(error.raw_os_error(), spare >= 0);
    anyhow::Error::new(Failed { call, error, limit })
}

pub fn watch(dir: &Path, debounce: Duration, on_change: impl Fn(Burst) + Send + 'static) -> anyhow::Result<Watch> {
    use std::os::unix::ffi::OsStrExt;
    let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
    if fd < 0 {
        return Err(failed("inotify_init1".into(), std::io::Error::last_os_error()));
    }
    let ino = unsafe { OwnedFd::from_raw_fd(fd) };
    let c = std::ffi::CString::new(dir.as_os_str().as_bytes())?;
    let mask = libc::IN_CREATE
        | libc::IN_DELETE
        | libc::IN_MOVED_FROM
        | libc::IN_MOVED_TO
        | libc::IN_CLOSE_WRITE
        | libc::IN_MODIFY
        | libc::IN_ATTRIB
        | libc::IN_DELETE_SELF
        | libc::IN_MOVE_SELF
        | libc::IN_ONLYDIR;
    let wd = unsafe { libc::inotify_add_watch(fd, c.as_ptr(), mask) };
    if wd < 0 {
        let error = std::io::Error::last_os_error();
        return Err(failed(format!("inotify_add_watch {}", dir.display()), error));
    }
    let ev = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
    anyhow::ensure!(ev >= 0, "eventfd: {}", std::io::Error::last_os_error());
    let stop = Arc::new(unsafe { OwnedFd::from_raw_fd(ev) });
    let stop_thread = stop.clone();
    std::thread::Builder::new().name("rf-inotify".into()).spawn(move || run(ino, stop_thread, debounce, on_change))?;
    Ok(Watch { stop })
}

fn run(ino: OwnedFd, stop: Arc<OwnedFd>, debounce: Duration, on_change: impl Fn(Burst)) {
    let mut buf = vec![0u8; 64 * 1024];
    let mut names: Vec<String> = Vec::new();
    let mut rescan = false;
    let mut first: Option<Instant> = None;
    let mut last = Instant::now();
    let debounce = debounce.max(Duration::from_millis(10));
    loop {
        // waiting: for ever when nothing is gathered, else until the burst pauses or is due
        let timeout_ms: i32 = match first {
            None => -1,
            Some(f) => {
                let quiet = debounce.saturating_sub(last.elapsed());
                let due = (debounce * 5).saturating_sub(f.elapsed());
                quiet.min(due).as_millis().min(i32::MAX as u128) as i32
            }
        };
        let mut fds = [
            libc::pollfd { fd: ino.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: stop.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        ];
        let r = unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout_ms) };
        if r < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return;
        }
        if fds[1].revents != 0 {
            return;
        }
        if fds[0].revents & libc::POLLIN != 0 {
            let n = unsafe { libc::read(ino.as_raw_fd(), buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
            if n > 0 {
                let mut off = 0usize;
                let header = std::mem::size_of::<libc::inotify_event>();
                while off + header <= n as usize {
                    let e: libc::inotify_event = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(off) as *const libc::inotify_event) };
                    let name_bytes = &buf[off + header..off + header + e.len as usize];
                    off += header + e.len as usize;
                    if e.mask & (libc::IN_Q_OVERFLOW | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF | libc::IN_IGNORED) != 0 {
                        rescan = true;
                        continue;
                    }
                    let end = name_bytes.iter().position(|&b| b == 0).unwrap_or(name_bytes.len());
                    if end == 0 {
                        continue;
                    }
                    let name = String::from_utf8_lossy(&name_bytes[..end]).into_owned();
                    // the part file of a copy in progress is not a change to show (its rename at the end is)
                    if name.ends_with(".rf-part") {
                        continue;
                    }
                    if names.len() < MAX_NAMES {
                        if !names.contains(&name) {
                            names.push(name);
                        }
                    } else {
                        rescan = true;
                    }
                }
                last = Instant::now();
                first.get_or_insert(last);
            }
        }
        if let Some(f) = first {
            if last.elapsed() >= debounce || f.elapsed() >= debounce * 5 {
                on_change(Burst { names: std::mem::take(&mut names), rescan: std::mem::take(&mut rescan) });
                first = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rf-inotify-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Every burst until `done` says enough was seen (a slow machine may split one change in two bursts), or 5 s.
    fn gather(rx: &Receiver<Burst>, done: impl Fn(&[String], bool) -> bool) -> (Vec<String>, bool) {
        let (mut names, mut rescan) = (Vec::new(), false);
        let end = Instant::now() + Duration::from_secs(5);
        while !done(&names, rescan) {
            let Ok(b) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) else { break };
            names.extend(b.names);
            rescan |= b.rescan;
        }
        names.sort();
        names.dedup();
        (names, rescan)
    }

    /// Issue 6346: the window names the setting, and only when it is that setting.
    #[test]
    fn the_limit_behind_a_failed_watch_is_named() {
        assert_eq!(limit_setting(Some(libc::EMFILE), true), Some("fs.inotify.max_user_instances"));
        assert_eq!(limit_setting(Some(libc::EMFILE), false), None, "the program's own open files ran out");
        assert_eq!(limit_setting(Some(libc::ENOSPC), true), Some("fs.inotify.max_user_watches"));
        assert_eq!(limit_setting(Some(libc::EACCES), true), None);
        let e = failed("inotify_init1".into(), std::io::Error::from_raw_os_error(libc::ENOSPC));
        assert_eq!(why(&e).limit, Some("fs.inotify.max_user_watches"));
        assert!(!why(&e).never);
        assert!(why(&failed("inotify_init1".into(), std::io::Error::from_raw_os_error(libc::ENOSYS))).never);
        assert!(e.to_string().starts_with("inotify_init1: "), "the log says which call: {e}");
        assert!(!why(&e).error.contains("inotify"), "the window does not");
        let gone = scratch("no-limit");
        std::fs::remove_dir(&gone).unwrap();
        let e = watch(&gone, Duration::from_millis(50), |_| {}).err().unwrap();
        assert_eq!(why(&e).limit, None);
    }

    #[test]
    fn a_delete_and_a_create_are_reported_by_name() {
        let d = scratch("names");
        std::fs::write(d.join("old"), b"x").unwrap();
        let (tx, rx) = channel();
        let w = watch(&d, Duration::from_millis(50), move |b| {
            let _ = tx.send(b);
        })
        .unwrap();
        std::fs::remove_file(d.join("old")).unwrap();
        std::fs::write(d.join("new"), b"y").unwrap();
        std::fs::write(d.join("a.rf-part"), b"z").unwrap();
        let (names, _) = gather(&rx, |n, _| n.len() >= 2);
        assert_eq!(names, vec!["new".to_string(), "old".to_string()]);
        drop(w);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_folder_itself_going_asks_for_a_rescan() {
        let d = scratch("gone");
        let (tx, rx) = channel();
        let _w = watch(&d, Duration::from_millis(50), move |b| {
            let _ = tx.send(b);
        })
        .unwrap();
        std::fs::remove_dir(&d).unwrap();
        let (_, rescan) = gather(&rx, |_, r| r);
        assert!(rescan);
    }

    #[test]
    fn nothing_is_reported_after_the_watch_is_dropped() {
        let d = scratch("drop");
        let (tx, rx) = channel();
        let w = watch(&d, Duration::from_millis(20), move |b| {
            let _ = tx.send(b);
        })
        .unwrap();
        drop(w);
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(d.join("late"), b"x").unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
