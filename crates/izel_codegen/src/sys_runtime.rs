//! OS-backed C-ABI runtime intrinsics for `std/fs` expansion, `std/net`, `std/sync`, and `std/thread`.
//!
//! Safety invariants:
//! - None of these `extern "C"` functions unwind or panic across the FFI boundary.
//! - Global registries are NEVER held across blocking I/O, channel waits, or `JoinHandle::join`.
//! - All handles are positive `i32` IDs (`>= 1`); invalid or closed handles return `-1` / `0` with
//!   `io_last_status` updated appropriately.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::os::raw::c_char;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, UNIX_EPOCH};

use crate::{alloc_runtime_string, c_ptr_to_string, io_status_from_error, set_io_last_status};

const MAX_IO_BYTES: usize = 4 * 1024 * 1024;
const MAX_TIMEOUT_MS: u64 = 60_000;
const MAX_THREAD_ITERS: i32 = 1_000_000;

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_str_slice(s: *const c_char, start: i32, end: i32) -> *mut c_char {
    let Some(st) = c_ptr_to_string(s) else {
        return alloc_runtime_string("");
    };
    let bytes = st.as_bytes();
    let len = bytes.len();
    let lo = (start.max(0) as usize).min(len);
    let hi = (end.max(0) as usize).min(len);
    if lo >= hi {
        return alloc_runtime_string("");
    }
    let slice = String::from_utf8_lossy(&bytes[lo..hi]);
    alloc_runtime_string(&slice)
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_str_concat(a: *const c_char, b: *const c_char) -> *mut c_char {
    let sa = c_ptr_to_string(a).unwrap_or_default();
    let sb = c_ptr_to_string(b).unwrap_or_default();
    let mut out = String::with_capacity(sa.len() + sb.len());
    out.push_str(&sa);
    out.push_str(&sb);
    alloc_runtime_string(&out)
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_str_trim(s: *const c_char) -> *mut c_char {
    let st = c_ptr_to_string(s).unwrap_or_default();
    alloc_runtime_string(st.trim())
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_str_replace(
    s: *const c_char,
    from: *const c_char,
    to: *const c_char,
) -> *mut c_char {
    let st = c_ptr_to_string(s).unwrap_or_default();
    let f = c_ptr_to_string(from).unwrap_or_default();
    let t = c_ptr_to_string(to).unwrap_or_default();
    if f.is_empty() {
        return alloc_runtime_string(&st);
    }
    alloc_runtime_string(&st.replace(&f, &t))
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_str_to_lower(s: *const c_char) -> *mut c_char {
    let st = c_ptr_to_string(s).unwrap_or_default();
    alloc_runtime_string(&st.to_lowercase())
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_str_to_upper(s: *const c_char) -> *mut c_char {
    let st = c_ptr_to_string(s).unwrap_or_default();
    alloc_runtime_string(&st.to_uppercase())
}

#[cfg(test)]
thread_local! {
    static FORCE_SYS_RT_FAIL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn maybe_forced_sys_err(code: u8) -> Option<std::io::Error> {
    let cur = FORCE_SYS_RT_FAIL.with(|c| c.get());
    if cur == code {
        FORCE_SYS_RT_FAIL.with(|c| c.set(0));
        Some(std::io::Error::other("forced sys_runtime test error"))
    } else if (code == 5 || code == 6 || code == 7) && cur == 4 {
        FORCE_SYS_RT_FAIL.with(|c| c.set(0));
        Some(std::io::Error::new(
            std::io::ErrorKind::Interrupted,
            "forced eintr",
        ))
    } else if (code == 5 || code == 7) && cur == 8 {
        FORCE_SYS_RT_FAIL.with(|c| c.set(0));
        std::thread::sleep(Duration::from_millis(5));
        Some(std::io::Error::new(
            std::io::ErrorKind::Interrupted,
            "forced expired eintr",
        ))
    } else if code == 5 && cur == 17 {
        Some(std::io::Error::new(
            std::io::ErrorKind::Interrupted,
            "forced eintr before timeout reset error",
        ))
    } else if code == 2 && cur == 9 {
        FORCE_SYS_RT_FAIL.with(|c| c.set(0));
        Some(std::io::Error::new(
            std::io::ErrorKind::WouldBlock,
            "forced accept wouldblock",
        ))
    } else if code == 2 && cur == 10 {
        FORCE_SYS_RT_FAIL.with(|c| c.set(0));
        Some(std::io::Error::new(
            std::io::ErrorKind::Interrupted,
            "forced accept eintr",
        ))
    } else if code == 2 && cur == 11 {
        FORCE_SYS_RT_FAIL.with(|c| c.set(0));
        std::thread::sleep(Duration::from_millis(5));
        Some(std::io::Error::new(
            std::io::ErrorKind::WouldBlock,
            "forced expired accept wouldblock",
        ))
    } else {
        None
    }
}

#[cfg(not(test))]
#[inline(always)]
fn maybe_forced_sys_err(_code: u8) -> Option<std::io::Error> {
    None
}

fn clamp_timeout_ms(ms: i32) -> u64 {
    if ms <= 0 {
        0
    } else {
        (ms as u64).min(MAX_TIMEOUT_MS)
    }
}

fn next_handle_id(next_id: &mut i32, free_ids: &mut Vec<i32>) -> Option<i32> {
    if let Some(reused) = free_ids.pop() {
        return Some(reused);
    }
    let cur = *next_id;
    let next = cur.checked_add(1)?;
    *next_id = next;
    Some(cur)
}

fn alloc_handle_with_pool<V>(
    next_id: &mut i32,
    free_ids: &mut Vec<i32>,
    map: &mut HashMap<i32, V>,
    val: V,
) -> i32 {
    let Some(id) = next_handle_id(next_id, free_ids) else {
        set_io_last_status(-1);
        return -1;
    };
    map.insert(id, val);
    set_io_last_status(0);
    id
}

#[cfg(test)]
fn alloc_handle_in<V>(next_id: &mut i32, map: &mut HashMap<i32, V>, val: V) -> i32 {
    let mut empty = Vec::new();
    alloc_handle_with_pool(next_id, &mut empty, map, val)
}

struct NetRegistry {
    next_id: i32,
    free_listener_ids: Vec<i32>,
    free_stream_ids: Vec<i32>,
    free_udp_ids: Vec<i32>,
    tcp_listeners: HashMap<i32, Arc<Mutex<TcpListener>>>,
    tcp_streams: HashMap<i32, TcpStream>,
    tcp_write_locks: HashMap<i32, Arc<Mutex<()>>>,
    udp_sockets: HashMap<i32, UdpSocket>,
}

impl NetRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            free_listener_ids: Vec::new(),
            free_stream_ids: Vec::new(),
            free_udp_ids: Vec::new(),
            tcp_listeners: HashMap::new(),
            tcp_streams: HashMap::new(),
            tcp_write_locks: HashMap::new(),
            udp_sockets: HashMap::new(),
        }
    }
}

fn net_registry() -> &'static Mutex<NetRegistry> {
    static REG: OnceLock<Mutex<NetRegistry>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(NetRegistry::new()))
}

fn lock_net() -> std::sync::MutexGuard<'static, NetRegistry> {
    net_registry()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

type SyncChanEntry = (mpsc::Sender<i64>, Arc<Mutex<mpsc::Receiver<i64>>>);

struct SyncRegistry {
    next_id: i32,
    free_atomic_ids: Vec<i32>,
    free_mutex_ids: Vec<i32>,
    free_channel_ids: Vec<i32>,
    free_thread_ids: Vec<i32>,
    atomics: HashMap<i32, Arc<AtomicI64>>,
    mutexes: HashMap<i32, Arc<Mutex<i64>>>,
    channels: HashMap<i32, SyncChanEntry>,
    threads: HashMap<i32, std::thread::JoinHandle<i64>>,
}

impl SyncRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            free_atomic_ids: Vec::new(),
            free_mutex_ids: Vec::new(),
            free_channel_ids: Vec::new(),
            free_thread_ids: Vec::new(),
            atomics: HashMap::new(),
            mutexes: HashMap::new(),
            channels: HashMap::new(),
            threads: HashMap::new(),
        }
    }

    fn alloc_id(&mut self) -> Option<i32> {
        next_handle_id(&mut self.next_id, &mut self.free_thread_ids)
    }
}

fn sync_registry() -> &'static std::sync::RwLock<SyncRegistry> {
    static REG: OnceLock<std::sync::RwLock<SyncRegistry>> = OnceLock::new();
    REG.get_or_init(|| std::sync::RwLock::new(SyncRegistry::new()))
}

fn lock_sync() -> std::sync::RwLockWriteGuard<'static, SyncRegistry> {
    sync_registry()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn read_sync() -> std::sync::RwLockReadGuard<'static, SyncRegistry> {
    sync_registry()
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ============================================================================
// Filesystem expansion intrinsics (`std/fs`)
// ============================================================================

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_fs_mkdir_all(path: *const c_char) -> i32 {
    let Some(p) = c_ptr_to_string(path) else {
        set_io_last_status(-1);
        return -1;
    };
    if p.is_empty() {
        set_io_last_status(-1);
        return -1;
    }
    match std::fs::create_dir_all(&p) {
        Ok(()) => {
            set_io_last_status(0);
            0
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

fn is_safe_remove_dir_target(p: &str) -> bool {
    let trimmed = p.trim();
    if trimmed.is_empty() {
        return false;
    }
    // Reject bare Windows drive roots (e.g., "C:", "C:\\", "C:/") even on Unix hosts
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let rest = &trimmed[2..];
        if rest.is_empty() || rest.chars().all(|c| c == '/' || c == '\\') {
            return false;
        }
    }
    if trimmed.chars().all(|c| c == '/' || c == '\\' || c == '.') {
        return false;
    }
    let path = Path::new(trimmed);
    if path
        .components()
        .any(|comp| matches!(comp, std::path::Component::ParentDir))
    {
        return false;
    }
    // Walk prefix components beyond OS temp/cwd roots to reject symlinked parents and leaves
    let no_trail = trimmed.trim_end_matches(['/', '\\']);
    let temp_dir = std::env::temp_dir();
    let temp_dir_canon = temp_dir.canonicalize().ok();
    let cwd = std::env::current_dir().ok();
    let cwd_canon = cwd.as_ref().and_then(|c| c.canonicalize().ok());
    let mut prefix = std::path::PathBuf::new();
    for comp in Path::new(no_trail).components() {
        prefix.push(comp);
        let is_os_prefix =
            temp_dir.starts_with(&prefix) || cwd.as_ref().is_some_and(|c| c.starts_with(&prefix));
        if !is_os_prefix {
            if let Ok(meta) = std::fs::symlink_metadata(&prefix) {
                if meta.file_type().is_symlink() {
                    return false;
                }
            }
        }
    }
    if let Ok(canon) = std::fs::canonicalize(no_trail) {
        if cwd_canon.as_ref().is_some_and(|c| c.starts_with(&canon))
            || temp_dir_canon
                .as_ref()
                .is_some_and(|td| td.starts_with(&canon))
        {
            return false;
        }
    }
    true
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_fs_remove_dir_all(path: *const c_char) -> i32 {
    let Some(p) = c_ptr_to_string(path) else {
        set_io_last_status(-1);
        return -1;
    };
    let trimmed = p.trim();
    if !is_safe_remove_dir_target(trimmed) {
        set_io_last_status(-1);
        return -1;
    }
    match std::fs::remove_dir_all(trimmed) {
        Ok(()) => {
            set_io_last_status(0);
            0
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_fs_rename(from: *const c_char, to: *const c_char) -> i32 {
    let (Some(src), Some(dst)) = (c_ptr_to_string(from), c_ptr_to_string(to)) else {
        set_io_last_status(-1);
        return -1;
    };
    if src.is_empty() || dst.is_empty() {
        set_io_last_status(-1);
        return -1;
    }
    match std::fs::rename(&src, &dst) {
        Ok(()) => {
            set_io_last_status(0);
            0
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_fs_copy(from: *const c_char, to: *const c_char) -> i64 {
    let (Some(src), Some(dst)) = (c_ptr_to_string(from), c_ptr_to_string(to)) else {
        set_io_last_status(-1);
        return -1;
    };
    if src.is_empty() || dst.is_empty() {
        set_io_last_status(-1);
        return -1;
    }
    match std::fs::copy(&src, &dst) {
        Ok(bytes) => {
            set_io_last_status(0);
            bytes.min(i64::MAX as u64) as i64
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_fs_file_size(path: *const c_char) -> i64 {
    let Some(p) = c_ptr_to_string(path) else {
        set_io_last_status(-1);
        return -1;
    };
    if p.is_empty() {
        set_io_last_status(-1);
        return -1;
    }
    match std::fs::metadata(&p) {
        Ok(meta) => {
            set_io_last_status(0);
            meta.len().min(i64::MAX as u64) as i64
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_fs_is_dir(path: *const c_char) -> i32 {
    let Some(p) = c_ptr_to_string(path) else {
        set_io_last_status(-1);
        return 0;
    };
    if p.is_empty() {
        set_io_last_status(-1);
        return 0;
    }
    set_io_last_status(0);
    if Path::new(&p).is_dir() {
        1
    } else {
        0
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_fs_is_file(path: *const c_char) -> i32 {
    let Some(p) = c_ptr_to_string(path) else {
        set_io_last_status(-1);
        return 0;
    };
    if p.is_empty() {
        set_io_last_status(-1);
        return 0;
    }
    set_io_last_status(0);
    if Path::new(&p).is_file() {
        1
    } else {
        0
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_fs_mtime_secs(path: *const c_char) -> i64 {
    let Some(p) = c_ptr_to_string(path) else {
        set_io_last_status(-1);
        return -1;
    };
    if p.is_empty() {
        set_io_last_status(-1);
        return -1;
    }
    match std::fs::metadata(&p).and_then(|m| m.modified()) {
        Ok(st) => match st.duration_since(UNIX_EPOCH) {
            Ok(d) => {
                set_io_last_status(0);
                d.as_secs().min(i64::MAX as u64) as i64
            }
            Err(_) => {
                set_io_last_status(0);
                0
            }
        },
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_fs_temp_dir() -> *mut c_char {
    set_io_last_status(0);
    let dir = std::env::temp_dir();
    let lossy = dir.to_string_lossy();
    alloc_runtime_string(&lossy)
}

// ============================================================================
// Networking intrinsics (`std/net`: TCP & UDP)
// ============================================================================

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_tcp_listen(addr: *const c_char) -> i32 {
    let Some(addr_str) = c_ptr_to_string(addr) else {
        set_io_last_status(-1);
        return -1;
    };
    if is_invalid_net_target(&addr_str) {
        set_io_last_status(-1);
        return -1;
    }
    match TcpListener::bind(&addr_str) {
        Ok(listener) => {
            #[cfg(unix)]
            {
                let nb_res = match maybe_forced_sys_err(9) {
                    Some(err) => Err(err),
                    None => listener.set_nonblocking(true),
                };
                if let Err(err) = nb_res {
                    set_io_last_status(io_status_from_error(&err));
                    return -1;
                }
            }
            let mut reg = lock_net();
            {
                let r = &mut *reg;
                alloc_handle_with_pool(
                    &mut r.next_id,
                    &mut r.free_listener_ids,
                    &mut r.tcp_listeners,
                    Arc::new(Mutex::new(listener)),
                )
            }
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_tcp_local_port(handle: i32) -> i32 {
    if handle <= 0 {
        set_io_last_status(-1);
        return -1;
    }
    let listener_arc = {
        let reg = lock_net();
        match reg.tcp_listeners.get(&handle).cloned() {
            Some(l) => l,
            None => {
                set_io_last_status(-1);
                return -1;
            }
        }
    };
    let listener = listener_arc
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let addr_res = match maybe_forced_sys_err(1) {
        Some(err) => Err(err),
        None => listener.local_addr(),
    };
    match addr_res {
        Ok(addr) => {
            set_io_last_status(0);
            addr.port() as i32
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

#[cfg(unix)]
fn poll_rc_to_result(rc: libc::c_int, revents: libc::c_short) -> std::io::Result<bool> {
    if rc < 0 {
        Err(std::io::Error::last_os_error())
    } else if rc == 0 {
        Ok(false)
    } else if (revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL)) != 0
        && (revents & libc::POLLIN) == 0
    {
        Err(std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            "poll error on socket fd",
        ))
    } else {
        Ok(true)
    }
}

#[cfg(unix)]
fn remaining_poll_ms(remaining: Duration) -> Option<libc::c_int> {
    if remaining.is_zero() {
        None
    } else {
        Some(remaining.as_millis().max(1).min(i32::MAX as u128) as libc::c_int)
    }
}

#[cfg(unix)]
fn poll_fd_ready(fd: libc::c_int, poll_ms: libc::c_int) -> std::io::Result<bool> {
    if let Some(err) = maybe_forced_sys_err(7) {
        return Err(err);
    }
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `pfd` is a valid stack-allocated pollfd for a single file descriptor.
    let rc = unsafe { libc::poll(&mut pfd, 1, poll_ms) };
    poll_rc_to_result(rc, pfd.revents)
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_tcp_accept(handle: i32, timeout_ms: i32) -> i32 {
    if handle <= 0 {
        set_io_last_status(-1);
        return -1;
    }
    let listener_arc = {
        let reg = lock_net();
        match reg.tcp_listeners.get(&handle).cloned() {
            Some(l) => l,
            None => {
                set_io_last_status(-1);
                return -1;
            }
        }
    };
    let listener = listener_arc
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);

    let ms = clamp_timeout_ms(timeout_ms);
    let cloned = listener.try_clone();
    drop(listener);
    #[cfg(unix)]
    let accepted = {
        use std::os::unix::io::AsRawFd;
        let deadline = (ms > 0).then(|| Instant::now() + Duration::from_millis(ms));
        cloned.and_then(|l| loop {
            let poll_ms = match deadline {
                Some(dl) => match remaining_poll_ms(dl.saturating_duration_since(Instant::now())) {
                    Some(t) => t,
                    None => {
                        break Err(std::io::Error::new(
                            std::io::ErrorKind::TimedOut,
                            "tcp accept timed out",
                        ));
                    }
                },
                None => -1,
            };
            match poll_fd_ready(l.as_raw_fd(), poll_ms) {
                Ok(false) => {
                    break Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "tcp accept timed out",
                    ));
                }
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(err) => break Err(err),
                Ok(true) => {}
            }
            let accept_res = match maybe_forced_sys_err(if deadline.is_some() { 2 } else { 6 }) {
                Some(err) => Err(err),
                None => l.accept(),
            };
            match accept_res {
                Ok((stream, _)) => break Ok(stream),
                Err(err)
                    if err.kind() == std::io::ErrorKind::WouldBlock
                        || err.kind() == std::io::ErrorKind::Interrupted =>
                {
                    continue;
                }
                Err(err) => break Err(err),
            }
        })
    };
    #[cfg(not(unix))]
    let accepted = if ms > 0 {
        let _guard = listener_arc
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cloned.and_then(|l| {
            l.set_nonblocking(true)?;
            let deadline = Instant::now() + Duration::from_millis(ms);
            let res = loop {
                let accept_res = match maybe_forced_sys_err(2) {
                    Some(err) => Err(err),
                    None => l.accept(),
                };
                match accept_res {
                    Ok((stream, _)) => break Ok(stream),
                    Err(err)
                        if err.kind() == std::io::ErrorKind::WouldBlock
                            || err.kind() == std::io::ErrorKind::Interrupted =>
                    {
                        if Instant::now() >= deadline {
                            break Err(std::io::Error::new(
                                std::io::ErrorKind::TimedOut,
                                "tcp accept timed out",
                            ));
                        }
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Err(err) => break Err(err),
                }
            };
            let restore_res = l.set_nonblocking(false);
            res.and_then(|stream| restore_res.map(|()| stream))
        })
    } else {
        cloned.and_then(|l| loop {
            let accept_res = match maybe_forced_sys_err(6) {
                Some(err) => Err(err),
                None => l.accept(),
            };
            match accept_res {
                Ok((stream, _)) => break Ok(stream),
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(err) => break Err(err),
            }
        })
    };
    match accepted {
        Ok(stream) => {
            let nb_res = match maybe_forced_sys_err(13) {
                Some(err) => Err(err),
                None => stream.set_nonblocking(false),
            };
            if let Err(err) = nb_res {
                set_io_last_status(io_status_from_error(&err));
                return -1;
            }
            set_io_last_status(0);
            let mut reg = lock_net();
            {
                let r = &mut *reg;
                alloc_handle_with_pool(
                    &mut r.next_id,
                    &mut r.free_stream_ids,
                    &mut r.tcp_streams,
                    stream,
                )
            }
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

fn tcp_connect_addrs_with_deadline(
    addrs: &[std::net::SocketAddr],
    deadline: std::time::Instant,
) -> i32 {
    if addrs.is_empty() {
        set_io_last_status(-1);
        return -1;
    }
    let mut last_status = -1;
    for sock_addr in addrs {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            last_status = io_status_from_error(&std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "connect deadline exceeded",
            ));
            break;
        }
        match TcpStream::connect_timeout(sock_addr, left) {
            Ok(stream) => {
                let mut reg = lock_net();
                let r = &mut *reg;
                set_io_last_status(0);
                return alloc_handle_with_pool(
                    &mut r.next_id,
                    &mut r.free_stream_ids,
                    &mut r.tcp_streams,
                    stream,
                );
            }
            Err(err) => {
                last_status = io_status_from_error(&err);
            }
        }
    }
    set_io_last_status(last_status);
    -1
}

fn tcp_connect_addrs(addrs: &[std::net::SocketAddr], timeout_ms: i32) -> i32 {
    let ms = if timeout_ms <= 0 {
        5_000
    } else {
        clamp_timeout_ms(timeout_ms)
    };
    tcp_connect_addrs_with_deadline(addrs, std::time::Instant::now() + Duration::from_millis(ms))
}

fn is_invalid_net_target(s: &str) -> bool {
    s.trim().is_empty() || s.bytes().any(|b| b <= 32 || b == 127)
}

fn is_invalid_net_host(s: &str) -> bool {
    if is_invalid_net_target(s) {
        return true;
    }
    if s.starts_with('[') || s.ends_with(']') {
        let Some(inner) = s.strip_prefix('[').and_then(|v| v.strip_suffix(']')) else {
            return true;
        };
        return inner.parse::<std::net::Ipv6Addr>().is_err();
    }
    if s.contains('[') || s.contains(']') {
        return true;
    }
    if s.contains(':') {
        return s.parse::<std::net::Ipv6Addr>().is_err();
    }
    false
}

fn tcp_connect_str(addr_str: &str, timeout_ms: i32) -> i32 {
    if is_invalid_net_target(addr_str) {
        set_io_last_status(-1);
        return -1;
    }
    let addrs: Vec<std::net::SocketAddr> = match addr_str.to_socket_addrs() {
        Ok(it) => it.collect(),
        Err(_) => {
            set_io_last_status(-1);
            return -1;
        }
    };
    tcp_connect_addrs(&addrs, timeout_ms)
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_tcp_connect(addr: *const c_char, timeout_ms: i32) -> i32 {
    let Some(addr_str) = c_ptr_to_string(addr) else {
        set_io_last_status(-1);
        return -1;
    };
    tcp_connect_str(&addr_str, timeout_ms)
}

fn format_host_port(host: &str, port: i32) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_tcp_connect_port(
    host: *const c_char,
    port: i32,
    timeout_ms: i32,
) -> i32 {
    if !(1..=65535).contains(&port) {
        set_io_last_status(-1);
        return -1;
    }
    let Some(host_str) = c_ptr_to_string(host) else {
        set_io_last_status(-1);
        return -1;
    };
    if is_invalid_net_host(&host_str) {
        set_io_last_status(-1);
        return -1;
    }
    let addr_str = format_host_port(&host_str, port);
    tcp_connect_str(&addr_str, timeout_ms)
}

fn validate_tcp_write_len(len: usize) -> Option<i32> {
    i32::try_from(len).ok()
}

fn tcp_write_bytes_with_timeout(handle: i32, bytes: &[u8], timeout_ms: i32) -> i32 {
    tcp_write_checked(
        handle,
        bytes,
        validate_tcp_write_len(bytes.len()),
        timeout_ms,
    )
}

trait DeadlineWrite: Write {
    fn set_write_deadline_timeout(&mut self, timeout: Duration) -> std::io::Result<()>;
}

impl DeadlineWrite for TcpStream {
    fn set_write_deadline_timeout(&mut self, timeout: Duration) -> std::io::Result<()> {
        self.set_write_timeout(Some(timeout))
    }
}

fn tcp_write_loop(
    stream: &mut dyn DeadlineWrite,
    bytes: &[u8],
    deadline: Option<Instant>,
) -> std::io::Result<()> {
    let mut written = 0usize;
    loop {
        if written >= bytes.len() {
            return stream.flush();
        }
        if let Some(dl) = deadline {
            let remaining = dl.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "tcp write deadline exceeded",
                ));
            }
            stream.set_write_deadline_timeout(remaining)?;
        }
        match stream.write(&bytes[written..]) {
            Ok(0) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::WriteZero,
                    "failed to write whole buffer",
                ));
            }
            Ok(n) => written += n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
}

fn tcp_write_checked(handle: i32, bytes: &[u8], byte_len_opt: Option<i32>, timeout_ms: i32) -> i32 {
    if handle <= 0 || timeout_ms < 0 {
        set_io_last_status(-1);
        return -1;
    }
    let Some(byte_len) = byte_len_opt else {
        set_io_last_status(-1);
        return -1;
    };
    let (mut stream, write_lock) = {
        let mut reg = lock_net();
        let Some(s) = reg
            .tcp_streams
            .get(&handle)
            .and_then(|s| s.try_clone().ok())
        else {
            set_io_last_status(-1);
            return -1;
        };
        let lock = reg
            .tcp_write_locks
            .entry(handle)
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone();
        (s, lock)
    };
    let _write_guard = write_lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let prev_timeout = stream.write_timeout().ok().flatten();
    let timeout = if timeout_ms > 0 {
        Some(Duration::from_millis(
            (timeout_ms as u64).min(MAX_TIMEOUT_MS),
        ))
    } else {
        None
    };
    let wt_res = match maybe_forced_sys_err(14) {
        Some(err) => Err(err),
        None => stream.set_write_timeout(timeout),
    };
    if let Err(err) = wt_res {
        set_io_last_status(io_status_from_error(&err));
        return -1;
    }
    let deadline = timeout.map(|d| Instant::now() + d);
    let write_res = tcp_write_loop(&mut stream, bytes, deadline);
    let _ = stream.set_write_timeout(prev_timeout);
    match write_res {
        Ok(()) => {
            set_io_last_status(0);
            byte_len
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_tcp_write(handle: i32, data: *const c_char) -> i32 {
    let Some(payload) = c_ptr_to_string(data) else {
        set_io_last_status(-1);
        return -1;
    };
    tcp_write_bytes_with_timeout(handle, payload.as_bytes(), 30_000)
}

fn raw_bytes_from_ptr<'a>(data: *const u8, len: i32) -> Option<&'a [u8]> {
    if data.is_null() || len < 0 {
        return None;
    }
    Some(unsafe { std::slice::from_raw_parts(data, len as usize) })
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_tcp_write_bytes(
    handle: i32,
    data: *const u8,
    len: i32,
    timeout_ms: i32,
) -> i32 {
    let Some(slice) = raw_bytes_from_ptr(data, len) else {
        set_io_last_status(-1);
        return -1;
    };
    tcp_write_bytes_with_timeout(handle, slice, timeout_ms)
}

trait DeadlineRead: Read {
    fn set_read_deadline_timeout(&mut self, timeout: Option<Duration>) -> std::io::Result<()>;
}

impl DeadlineRead for TcpStream {
    fn set_read_deadline_timeout(&mut self, timeout: Option<Duration>) -> std::io::Result<()> {
        if let Some(err) = maybe_forced_sys_err(16) {
            return Err(err);
        }
        self.set_read_timeout(timeout)
    }
}

fn read_tcp_stream_with_deadline(
    reader: &mut dyn DeadlineRead,
    cap: usize,
    deadline: Option<std::time::Instant>,
) -> Result<(Vec<u8>, bool), std::io::Error> {
    if deadline.is_none() {
        reader.set_read_deadline_timeout(None)?;
    }
    let mut out = Vec::new();
    let mut timed_out = false;
    let mut chunk = vec![0u8; cap.min(8192)];
    loop {
        let remaining = cap - out.len();
        if remaining == 0 {
            break;
        }
        if let Some(dl) = deadline {
            let left = dl.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                if !out.is_empty() {
                    timed_out = true;
                    break;
                }
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "read deadline exceeded",
                ));
            }
            reader.set_read_deadline_timeout(Some(left))?;
        }
        let to_read = remaining.min(chunk.len());
        match reader.read(&mut chunk[..to_read]) {
            Ok(0) => break,
            Ok(n) => out.extend_from_slice(&chunk[..n]),
            Err(err) => {
                if err.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                let is_timeout = matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                );
                if is_timeout && !out.is_empty() {
                    timed_out = true;
                    break;
                }
                return Err(err);
            }
        }
    }
    Ok((out, timed_out))
}

fn read_tcp_raw_bytes(handle: i32, max_bytes: i32, timeout_ms: i32) -> Option<Vec<u8>> {
    if handle <= 0 || max_bytes <= 0 {
        set_io_last_status(-1);
        return None;
    }
    let mut stream = {
        let reg = lock_net();
        match reg
            .tcp_streams
            .get(&handle)
            .and_then(|s| s.try_clone().ok())
        {
            Some(s) => s,
            None => {
                set_io_last_status(-1);
                return None;
            }
        }
    };
    let ms = clamp_timeout_ms(timeout_ms);
    let deadline = if ms > 0 {
        Some(std::time::Instant::now() + Duration::from_millis(ms))
    } else {
        None
    };
    let cap = (max_bytes as usize).min(MAX_IO_BYTES);
    match read_tcp_stream_with_deadline(&mut stream, cap, deadline) {
        Ok((out, timed_out)) => {
            if timed_out {
                set_io_last_status(io_status_from_error(&std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "partial read timed out",
                )));
            } else {
                set_io_last_status(0);
            }
            Some(out)
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            None
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_tcp_read(handle: i32, max_bytes: i32, timeout_ms: i32) -> *mut c_char {
    match read_tcp_raw_bytes(handle, max_bytes, timeout_ms) {
        Some(bytes) => alloc_runtime_string(&String::from_utf8_lossy(&bytes)),
        None => alloc_runtime_string(""),
    }
}

/// Binary-safe TCP read returning exact lowercase hex bytes without UTF-8 lossy replacement.
#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_tcp_read_hex(
    handle: i32,
    max_bytes: i32,
    timeout_ms: i32,
) -> *mut c_char {
    match read_tcp_raw_bytes(handle, max_bytes, timeout_ms) {
        Some(bytes) => {
            let mut hex = String::with_capacity(bytes.len() * 2);
            for b in bytes {
                use std::fmt::Write as _;
                let _ = write!(&mut hex, "{:02x}", b);
            }
            alloc_runtime_string(&hex)
        }
        None => alloc_runtime_string(""),
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_tcp_close(handle: i32) -> i32 {
    if handle <= 0 {
        set_io_last_status(-1);
        return -1;
    }
    let mut reg = lock_net();
    reg.tcp_write_locks.remove(&handle);
    let removed = if reg.tcp_streams.remove(&handle).is_some() {
        reg.free_stream_ids.push(handle);
        true
    } else if reg.tcp_listeners.remove(&handle).is_some() {
        reg.free_listener_ids.push(handle);
        true
    } else {
        false
    };
    if removed {
        set_io_last_status(0);
        0
    } else {
        set_io_last_status(-1);
        -1
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_udp_bind(addr: *const c_char) -> i32 {
    let Some(addr_str) = c_ptr_to_string(addr) else {
        set_io_last_status(-1);
        return -1;
    };
    if is_invalid_net_target(&addr_str) {
        set_io_last_status(-1);
        return -1;
    }
    match UdpSocket::bind(&addr_str) {
        Ok(sock) => {
            let mut reg = lock_net();
            {
                let r = &mut *reg;
                alloc_handle_with_pool(
                    &mut r.next_id,
                    &mut r.free_udp_ids,
                    &mut r.udp_sockets,
                    sock,
                )
            }
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_udp_local_port(handle: i32) -> i32 {
    if handle <= 0 {
        set_io_last_status(-1);
        return -1;
    }
    let sock = {
        let reg = lock_net();
        match reg
            .udp_sockets
            .get(&handle)
            .and_then(|s| s.try_clone().ok())
        {
            Some(s) => s,
            None => {
                set_io_last_status(-1);
                return -1;
            }
        }
    };
    let addr_res = match maybe_forced_sys_err(3) {
        Some(err) => Err(err),
        None => sock.local_addr(),
    };
    match addr_res {
        Ok(addr) => {
            set_io_last_status(0);
            addr.port() as i32
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

fn udp_send_to_str(handle: i32, addr_str: &str, payload: &str) -> i32 {
    if is_invalid_net_target(addr_str) {
        set_io_last_status(-1);
        return -1;
    }
    let sock = {
        let reg = lock_net();
        match reg
            .udp_sockets
            .get(&handle)
            .and_then(|s| s.try_clone().ok())
        {
            Some(s) => s,
            None => {
                set_io_last_status(-1);
                return -1;
            }
        }
    };
    match sock.send_to(payload.as_bytes(), addr_str) {
        Ok(n) => {
            set_io_last_status(0);
            n.min(i32::MAX as usize) as i32
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_udp_send_to(
    handle: i32,
    addr: *const c_char,
    data: *const c_char,
) -> i32 {
    if handle <= 0 {
        set_io_last_status(-1);
        return -1;
    }
    let (Some(addr_str), Some(payload)) = (c_ptr_to_string(addr), c_ptr_to_string(data)) else {
        set_io_last_status(-1);
        return -1;
    };
    udp_send_to_str(handle, &addr_str, &payload)
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_udp_send_to_port(
    handle: i32,
    host: *const c_char,
    port: i32,
    data: *const c_char,
) -> i32 {
    if handle <= 0 || !(1..=65535).contains(&port) {
        set_io_last_status(-1);
        return -1;
    }
    let (Some(host_str), Some(payload)) = (c_ptr_to_string(host), c_ptr_to_string(data)) else {
        set_io_last_status(-1);
        return -1;
    };
    if is_invalid_net_host(&host_str) {
        set_io_last_status(-1);
        return -1;
    }
    let addr_str = format_host_port(&host_str, port);
    udp_send_to_str(handle, &addr_str, &payload)
}

fn net_udp_recv_bytes(handle: i32, max_bytes: i32, timeout_ms: i32) -> Option<Vec<u8>> {
    if handle <= 0 || max_bytes <= 0 {
        set_io_last_status(-1);
        return None;
    }
    let sock = {
        let reg = lock_net();
        match reg
            .udp_sockets
            .get(&handle)
            .and_then(|s| s.try_clone().ok())
        {
            Some(s) => s,
            None => {
                set_io_last_status(-1);
                return None;
            }
        }
    };
    let ms = clamp_timeout_ms(timeout_ms);
    let deadline = if ms > 0 {
        Some(Instant::now() + Duration::from_millis(ms))
    } else {
        None
    };
    let rt_res = match maybe_forced_sys_err(15) {
        Some(err) => Err(err),
        None => sock.set_read_timeout(if ms > 0 {
            Some(Duration::from_millis(ms))
        } else {
            None
        }),
    };
    if let Err(err) = rt_res {
        set_io_last_status(io_status_from_error(&err));
        return None;
    }
    let cap = (max_bytes as usize).min(MAX_IO_BYTES);
    let mut buf = vec![0u8; cap];
    let recv_res = loop {
        let r = match maybe_forced_sys_err(5) {
            Some(err) => Err(err),
            None => sock.recv(&mut buf),
        };
        match r {
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {
                if let Some(dl) = deadline {
                    let left = dl.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        break Err(std::io::Error::new(
                            std::io::ErrorKind::TimedOut,
                            "udp recv timed out",
                        ));
                    }
                    let rt_res = match maybe_forced_sys_err(17) {
                        Some(err) => Err(err),
                        None => sock.set_read_timeout(Some(left)),
                    };
                    if let Err(err) = rt_res {
                        break Err(err);
                    }
                }
                continue;
            }
            other => break other,
        }
    };
    match recv_res {
        Ok(n) => {
            set_io_last_status(0);
            buf.truncate(n);
            Some(buf)
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            None
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_udp_recv(handle: i32, max_bytes: i32, timeout_ms: i32) -> *mut c_char {
    match net_udp_recv_bytes(handle, max_bytes, timeout_ms) {
        Some(bytes) => {
            let s = String::from_utf8_lossy(&bytes);
            alloc_runtime_string(&s)
        }
        None => alloc_runtime_string(""),
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_udp_recv_hex(
    handle: i32,
    max_bytes: i32,
    timeout_ms: i32,
) -> *mut c_char {
    match net_udp_recv_bytes(handle, max_bytes, timeout_ms) {
        Some(bytes) => {
            let mut hex = String::with_capacity(bytes.len() * 2);
            for b in bytes {
                use std::fmt::Write as _;
                let _ = write!(&mut hex, "{:02x}", b);
            }
            alloc_runtime_string(&hex)
        }
        None => alloc_runtime_string(""),
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_udp_close(handle: i32) -> i32 {
    if handle <= 0 {
        set_io_last_status(-1);
        return -1;
    }
    let mut reg = lock_net();
    if reg.udp_sockets.remove(&handle).is_some() {
        reg.free_udp_ids.push(handle);
        set_io_last_status(0);
        0
    } else {
        set_io_last_status(-1);
        -1
    }
}

// ============================================================================
// Sync intrinsics (`std/sync`: Atomics, Mutex, Channels)
// ============================================================================

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_sync_atomic_new(initial: i64) -> i32 {
    let mut reg = lock_sync();
    {
        let r = &mut *reg;
        alloc_handle_with_pool(
            &mut r.next_id,
            &mut r.free_atomic_ids,
            &mut r.atomics,
            Arc::new(AtomicI64::new(initial)),
        )
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_sync_atomic_load(handle: i32) -> i64 {
    if handle <= 0 {
        set_io_last_status(-1);
        return 0;
    }
    let atom = {
        let reg = read_sync();
        reg.atomics.get(&handle).cloned()
    };
    match atom {
        Some(a) => {
            set_io_last_status(0);
            a.load(Ordering::SeqCst)
        }
        None => {
            set_io_last_status(-1);
            0
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_sync_atomic_store(handle: i32, val: i64) -> i32 {
    if handle <= 0 {
        set_io_last_status(-1);
        return -1;
    }
    let atom = {
        let reg = read_sync();
        reg.atomics.get(&handle).cloned()
    };
    match atom {
        Some(a) => {
            a.store(val, Ordering::SeqCst);
            set_io_last_status(0);
            0
        }
        None => {
            set_io_last_status(-1);
            -1
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_sync_atomic_fetch_add(handle: i32, delta: i64) -> i64 {
    if handle <= 0 {
        set_io_last_status(-1);
        return 0;
    }
    let atom = {
        let reg = read_sync();
        reg.atomics.get(&handle).cloned()
    };
    match atom {
        Some(a) => {
            set_io_last_status(0);
            a.fetch_add(delta, Ordering::SeqCst)
        }
        None => {
            set_io_last_status(-1);
            0
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_sync_atomic_cas(handle: i32, expected: i64, desired: i64) -> i32 {
    if handle <= 0 {
        set_io_last_status(-1);
        return -1;
    }
    let atom = {
        let reg = read_sync();
        reg.atomics.get(&handle).cloned()
    };
    match atom {
        Some(a) => {
            set_io_last_status(0);
            if a.compare_exchange(expected, desired, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                1
            } else {
                0
            }
        }
        None => {
            set_io_last_status(-1);
            -1
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_sync_atomic_free(handle: i32) -> i32 {
    if handle <= 0 {
        set_io_last_status(-1);
        return -1;
    }
    let mut reg = lock_sync();
    if reg.atomics.remove(&handle).is_some() {
        reg.free_atomic_ids.push(handle);
        set_io_last_status(0);
        0
    } else {
        set_io_last_status(-1);
        -1
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_sync_mutex_new(initial: i64) -> i32 {
    let mut reg = lock_sync();
    {
        let r = &mut *reg;
        alloc_handle_with_pool(
            &mut r.next_id,
            &mut r.free_mutex_ids,
            &mut r.mutexes,
            Arc::new(Mutex::new(initial)),
        )
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_sync_mutex_get(handle: i32) -> i64 {
    if handle <= 0 {
        set_io_last_status(-1);
        return 0;
    }
    let cell = {
        let reg = lock_sync();
        reg.mutexes.get(&handle).cloned()
    };
    match cell {
        Some(m) => {
            let guard = m.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            set_io_last_status(0);
            *guard
        }
        None => {
            set_io_last_status(-1);
            0
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_sync_mutex_set(handle: i32, val: i64) -> i32 {
    if handle <= 0 {
        set_io_last_status(-1);
        return -1;
    }
    let cell = {
        let reg = lock_sync();
        reg.mutexes.get(&handle).cloned()
    };
    match cell {
        Some(m) => {
            let mut guard = m.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            *guard = val;
            set_io_last_status(0);
            0
        }
        None => {
            set_io_last_status(-1);
            -1
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_sync_mutex_add(handle: i32, delta: i64) -> i64 {
    if handle <= 0 {
        set_io_last_status(-1);
        return 0;
    }
    let cell = {
        let reg = lock_sync();
        reg.mutexes.get(&handle).cloned()
    };
    match cell {
        Some(m) => {
            let mut guard = m.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            *guard = guard.wrapping_add(delta);
            set_io_last_status(0);
            *guard
        }
        None => {
            set_io_last_status(-1);
            0
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_sync_mutex_free(handle: i32) -> i32 {
    if handle <= 0 {
        set_io_last_status(-1);
        return -1;
    }
    let mut reg = lock_sync();
    if reg.mutexes.remove(&handle).is_some() {
        reg.free_mutex_ids.push(handle);
        set_io_last_status(0);
        0
    } else {
        set_io_last_status(-1);
        -1
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_sync_chan_new() -> i32 {
    let (tx, rx) = mpsc::channel();
    let mut reg = lock_sync();
    {
        let r = &mut *reg;
        alloc_handle_with_pool(
            &mut r.next_id,
            &mut r.free_channel_ids,
            &mut r.channels,
            (tx, Arc::new(Mutex::new(rx))),
        )
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_sync_chan_send(handle: i32, val: i64) -> i32 {
    if handle <= 0 {
        set_io_last_status(-1);
        return -1;
    }
    let tx = {
        let reg = lock_sync();
        reg.channels.get(&handle).map(|(tx, _)| tx.clone())
    };
    match tx {
        Some(sender) => match sender.send(val) {
            Ok(()) => {
                set_io_last_status(0);
                0
            }
            Err(_) => {
                set_io_last_status(-1);
                -1
            }
        },
        None => {
            set_io_last_status(-1);
            -1
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_sync_chan_recv(handle: i32, timeout_ms: i32) -> i64 {
    if handle <= 0 {
        set_io_last_status(-1);
        return 0;
    }
    let rx = {
        let reg = lock_sync();
        reg.channels.get(&handle).map(|(_, rx)| rx.clone())
    };
    let Some(rx_arc) = rx else {
        set_io_last_status(-1);
        return 0;
    };
    let guard = rx_arc
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let ms = clamp_timeout_ms(timeout_ms);
    let res = if ms == 0 {
        guard.try_recv().ok()
    } else {
        guard.recv_timeout(Duration::from_millis(ms)).ok()
    };
    match res {
        Some(val) => {
            set_io_last_status(0);
            val
        }
        None => {
            set_io_last_status(-1);
            0
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_sync_chan_free(handle: i32) -> i32 {
    if handle <= 0 {
        set_io_last_status(-1);
        return -1;
    }
    let mut reg = lock_sync();
    if reg.channels.remove(&handle).is_some() {
        reg.free_channel_ids.push(handle);
        set_io_last_status(0);
        0
    } else {
        set_io_last_status(-1);
        -1
    }
}

// ============================================================================
// Thread intrinsics (`std/thread`)
// ============================================================================

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_thread_available_parallelism() -> i32 {
    set_io_last_status(0);
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(i32::MAX as usize) as i32
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_thread_current_id() -> i64 {
    static NEXT_TID: AtomicI64 = AtomicI64::new(1);
    thread_local! {
        static THIS_TID: i64 = NEXT_TID.fetch_add(1, Ordering::Relaxed);
    }
    set_io_last_status(0);
    THIS_TID.with(|id| *id)
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_thread_yield() {
    set_io_last_status(0);
    std::thread::yield_now();
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_thread_sleep_ms(ms: i32) -> i32 {
    if ms < 0 {
        set_io_last_status(-1);
        return -1;
    }
    let clamped = (ms as u64).min(MAX_TIMEOUT_MS);
    std::thread::sleep(Duration::from_millis(clamped));
    set_io_last_status(0);
    0
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_thread_spawn_add(atomic_handle: i32, delta: i64, iterations: i32) -> i32 {
    if atomic_handle <= 0 || !(0..=MAX_THREAD_ITERS).contains(&iterations) {
        set_io_last_status(-1);
        return -1;
    }
    let reserved = {
        let mut reg = lock_sync();
        let Some(atom_arc) = reg.atomics.get(&atomic_handle).cloned() else {
            set_io_last_status(-1);
            return -1;
        };
        let Some(id) = reg.alloc_id() else {
            set_io_last_status(-1);
            return -1;
        };
        (atom_arc, id)
    };
    let (atom_arc, id) = reserved;
    let work = move || {
        for _ in 0..iterations {
            atom_arc.fetch_add(delta, Ordering::SeqCst);
        }
        atom_arc.load(Ordering::SeqCst)
    };
    let forced_err = maybe_forced_sys_err(4);
    let spawn_res = match forced_err {
        Some(err) => Err(err),
        None => std::thread::Builder::new().spawn(work),
    };
    let join_handle = match spawn_res {
        Ok(jh) => jh,
        Err(err) => {
            lock_sync().free_thread_ids.push(id);
            set_io_last_status(io_status_from_error(&err));
            return -1;
        }
    };
    let mut reg = lock_sync();
    reg.threads.insert(id, join_handle);
    set_io_last_status(0);
    id
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_thread_join(handle: i32) -> i64 {
    if handle <= 0 {
        set_io_last_status(-1);
        return 0;
    }
    let join_handle = {
        let mut reg = lock_sync();
        let jh = reg.threads.remove(&handle);
        if jh.is_some() {
            reg.free_thread_ids.push(handle);
        }
        jh
    };
    let Some(jh) = join_handle else {
        set_io_last_status(-1);
        return 0;
    };
    match jh.join() {
        Ok(val) => {
            set_io_last_status(0);
            val
        }
        Err(_) => {
            set_io_last_status(-1);
            0
        }
    }
}

// =============================================================================
// Pillar 3 (v1.0.0): OS-Native HTTPS/TLS Transport & Native 2D UI Window/Canvas
// =============================================================================

const MAX_HTTP_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

fn has_http_ctl_or_nul(s: &str) -> bool {
    s.bytes().any(|b| b < 0x20 || b == 0x7F)
}

fn is_valid_http_method(method: &str) -> bool {
    if method.is_empty() || method.starts_with('-') {
        return false;
    }
    method.bytes().all(|b| {
        b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'!' | b'#'
                    | b'$'
                    | b'%'
                    | b'&'
                    | b'\''
                    | b'*'
                    | b'+'
                    | b'-'
                    | b'.'
                    | b'^'
                    | b'_'
                    | b'`'
                    | b'|'
                    | b'~'
            )
    })
}

fn parse_http_url(url: &str) -> Option<(String, u16, String)> {
    if has_http_ctl_or_nul(url)
        || url
            .as_bytes()
            .get(..7)
            .is_none_or(|prefix| !prefix.eq_ignore_ascii_case(b"http://"))
    {
        return None;
    }
    let rest = &url[7..];
    let split_idx = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..split_idx];
    let after = &rest[split_idx..];
    if authority.is_empty()
        || !authority.is_ascii()
        || authority.contains(' ')
        || authority.contains('@')
        || authority.contains('\\')
    {
        return None;
    }
    let without_frag = after.split('#').next().unwrap_or("");
    let path = if without_frag.is_empty() {
        "/".to_string()
    } else if without_frag.starts_with('?') {
        format!("/{without_frag}")
    } else {
        without_frag.to_string()
    };
    let (host, port) = if let Some(after_open) = authority.strip_prefix('[') {
        let close_idx = after_open.find(']')?;
        let ipv6_inner = &after_open[..close_idx];
        if ipv6_inner.parse::<std::net::Ipv6Addr>().is_err() {
            return None;
        }
        let tail = &after_open[close_idx + 1..];
        let port = if tail.is_empty() {
            80u16
        } else {
            let p_str = tail.strip_prefix(':')?;
            if !p_str.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            p_str.parse::<u16>().ok()?
        };
        (format!("[{ipv6_inner}]"), port)
    } else {
        if authority.contains(']') {
            return None;
        }
        match authority.rfind(':') {
            Some(idx) => {
                let p_str = &authority[idx + 1..];
                if !p_str.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let p = p_str.parse::<u16>().ok()?;
                (authority[..idx].to_string(), p)
            }
            None => (authority.to_string(), 80u16),
        }
    };
    if host.is_empty() || port == 0 {
        return None;
    }
    Some((host, port, path))
}

fn format_http_host_header(host: &str, port: u16) -> String {
    if port == 80 {
        host.to_string()
    } else {
        format!("{host}:{port}")
    }
}

fn http_plaintext_request(
    method: &str,
    url: &str,
    body: &str,
    content_type: &str,
    timeout_ms: u64,
) -> Option<String> {
    if !is_valid_http_method(method)
        || has_http_ctl_or_nul(content_type)
        || has_http_ctl_or_nul(url)
    {
        return None;
    }
    let (host, port, path) = parse_http_url(url)?;
    let addr = format!("{host}:{port}");
    let sock_addr = std::net::ToSocketAddrs::to_socket_addrs(&addr)
        .ok()
        .and_then(|mut it| it.next())?;
    let timeout = Duration::from_millis(timeout_ms);
    let mut stream = TcpStream::connect_timeout(&sock_addr, timeout).ok()?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let host_header = format_http_host_header(&host, port);
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host_header}\r\nUser-Agent: izel/1.0\r\nConnection: close\r\n"
    );
    if !content_type.is_empty() {
        req.push_str(&format!("Content-Type: {content_type}\r\n"));
    }
    if !body.is_empty() {
        req.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    req.push_str("\r\n");
    req.push_str(body);
    let mut buf = Vec::new();
    stream
        .write_all(req.as_bytes())
        .and_then(|()| {
            stream
                .take((MAX_HTTP_RESPONSE_BYTES + 1) as u64)
                .read_to_end(&mut buf)
        })
        .ok()?;
    if buf.len() > MAX_HTTP_RESPONSE_BYTES {
        return None;
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

fn https_os_tls_request(
    method: &str,
    url: &str,
    body: &str,
    content_type: &str,
    timeout_ms: u64,
) -> Option<String> {
    if !is_valid_http_method(method)
        || has_http_ctl_or_nul(url)
        || has_http_ctl_or_nul(content_type)
    {
        return None;
    }
    #[cfg(test)]
    let tool = std::env::var("IZEL_HTTPS_TOOL").unwrap_or_else(|_| "curl".to_string());
    #[cfg(not(test))]
    let tool = "curl".to_string();
    let max_time = format!("{:.3}", (timeout_ms.max(1)) as f64 / 1000.0);
    let mut cmd = std::process::Command::new(tool);
    cmd.arg("--silent")
        .arg("--show-error")
        .arg("--include")
        .arg("--proto")
        .arg("=https")
        .arg("--proto-redir")
        .arg("=https")
        .arg("--tlsv1.2")
        .arg("--max-time")
        .arg(&max_time)
        .arg("-X")
        .arg(method);
    if !content_type.is_empty() {
        cmd.arg("-H").arg(format!("Content-Type: {content_type}"));
    }
    if !body.is_empty() {
        cmd.arg("--data-binary").arg("@-");
        cmd.stdin(std::process::Stdio::piped());
    } else {
        cmd.stdin(std::process::Stdio::null());
    }
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    cmd.arg("--").arg(url);
    let mut child = cmd.spawn().ok()?;
    let writer = if !body.is_empty() {
        let mut stdin = child.stdin.take().expect("piped stdin");
        let payload = body.as_bytes().to_vec();
        Some(std::thread::spawn(move || {
            let _ = stdin.write_all(&payload);
        }))
    } else {
        None
    };
    let mut buf = Vec::new();
    let stdout = child.stdout.take().expect("piped stdout");
    let _ = stdout
        .take((MAX_HTTP_RESPONSE_BYTES + 1) as u64)
        .read_to_end(&mut buf);
    if buf.len() > MAX_HTTP_RESPONSE_BYTES {
        let _ = child.kill();
        let _ = child.wait();
        if let Some(h) = writer {
            let _ = h.join();
        }
        return None;
    }
    if let Some(h) = writer {
        let _ = h.join();
    }
    if !child.wait().is_ok_and(|s| s.success()) {
        return None;
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// Executes an HTTP or OS-native TLS HTTPS request and returns the raw HTTP response
/// (status line + headers + `\r\n\r\n` + body) as a heap-allocated C string.
/// Returns `""` and sets `io_last_status(-1)` on invalid input or transport failure.
#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_net_https_request(
    method: *const c_char,
    url: *const c_char,
    body: *const c_char,
    content_type: *const c_char,
    timeout_ms: i32,
) -> *mut c_char {
    let Some(method_s) = c_ptr_to_string(method) else {
        set_io_last_status(-1);
        return alloc_runtime_string("");
    };
    let Some(url_s) = c_ptr_to_string(url) else {
        set_io_last_status(-1);
        return alloc_runtime_string("");
    };
    let body_s = c_ptr_to_string(body).unwrap_or_default();
    let ct_s = c_ptr_to_string(content_type).unwrap_or_default();
    if !is_valid_http_method(&method_s)
        || url_s.is_empty()
        || has_http_ctl_or_nul(&url_s)
        || has_http_ctl_or_nul(&ct_s)
    {
        set_io_last_status(-1);
        return alloc_runtime_string("");
    }
    let clamped_ms = if timeout_ms <= 0 {
        5000u64
    } else {
        (timeout_ms as u64).min(MAX_TIMEOUT_MS)
    };
    let resp = if url_s
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
    {
        http_plaintext_request(&method_s, &url_s, &body_s, &ct_s, clamped_ms)
    } else if url_s
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
    {
        https_os_tls_request(&method_s, &url_s, &body_s, &ct_s, clamped_ms)
    } else {
        None
    };
    match resp {
        Some(text) => {
            set_io_last_status(0);
            alloc_runtime_string(&text)
        }
        None => {
            set_io_last_status(-1);
            alloc_runtime_string("")
        }
    }
}

const MAX_UI_WINDOWS: usize = 64;
const MAX_UI_DIM: i32 = 4096;
const MAX_UI_TOTAL_BYTES: usize = 256 * 1024 * 1024;
const MAX_UI_EVENTS: usize = 4096;

struct UiWindowState {
    width: usize,
    height: usize,
    pixels: Vec<u32>,
    events: std::collections::VecDeque<(i32, i32, i32)>,
    frames: u64,
}

#[derive(Default)]
struct UiRegistry {
    next_id: i32,
    windows: HashMap<i32, UiWindowState>,
}

fn ui_registry() -> &'static Mutex<UiRegistry> {
    static REG: OnceLock<Mutex<UiRegistry>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(UiRegistry::default()))
}

fn lock_ui() -> std::sync::MutexGuard<'static, UiRegistry> {
    ui_registry()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn glyph_5x7(ch: u8) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        b' ' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        b'!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        b'"' => [0x0A, 0x0A, 0x0A, 0x00, 0x00, 0x00, 0x00],
        b'#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        b'$' => [0x04, 0x0F, 0x14, 0x0E, 0x05, 0x1E, 0x04],
        b'%' => [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
        b'&' => [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D],
        b'\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        b'(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        b')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        b'*' => [0x00, 0x15, 0x0E, 0x1F, 0x0E, 0x15, 0x00],
        b'+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        b',' => [0x00, 0x00, 0x00, 0x00, 0x0C, 0x04, 0x08],
        b'-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        b'.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        b'/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        b'0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        b'1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        b'2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        b'3' => [0x1F, 0x02, 0x04, 0x06, 0x01, 0x11, 0x0E],
        b'4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        b'5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        b'6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        b'7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        b'8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        b'9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        b':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        b';' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x04, 0x08],
        b'<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        b'=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        b'>' => [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08],
        b'?' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
        b'@' => [0x0E, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0E],
        b'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        b'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        b'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        b'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        b'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        b'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        b'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        b'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        b'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        b'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        b'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        b'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        b'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        b'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        b'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        b'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        b'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        b'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        b'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        b'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        b'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        b'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        b'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        b'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        b'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        b'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        b'[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        b'\\' => [0x10, 0x08, 0x08, 0x04, 0x02, 0x02, 0x01],
        b']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        b'^' => [0x04, 0x0A, 0x11, 0x00, 0x00, 0x00, 0x00],
        b'_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        b'`' => [0x08, 0x04, 0x02, 0x00, 0x00, 0x00, 0x00],
        b'{' => [0x02, 0x04, 0x04, 0x08, 0x04, 0x04, 0x02],
        b'|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        b'}' => [0x08, 0x04, 0x04, 0x02, 0x04, 0x04, 0x08],
        b'~' => [0x00, 0x00, 0x08, 0x15, 0x02, 0x00, 0x00],
        _ => [0x1F, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x1F],
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_ui_window_open(title: *const c_char, width: i32, height: i32) -> i32 {
    if c_ptr_to_string(title).is_none()
        || width <= 0
        || height <= 0
        || width > MAX_UI_DIM
        || height > MAX_UI_DIM
    {
        set_io_last_status(-1);
        return -1;
    }
    let w = width as usize;
    let h = height as usize;
    let new_bytes = w
        .saturating_mul(h)
        .saturating_mul(std::mem::size_of::<u32>());
    let mut reg = lock_ui();
    if reg.windows.len() >= MAX_UI_WINDOWS {
        set_io_last_status(-1);
        return -1;
    }
    let current_bytes: usize = reg
        .windows
        .values()
        .map(|win| win.pixels.len().saturating_mul(std::mem::size_of::<u32>()))
        .sum();
    if current_bytes.saturating_add(new_bytes) > MAX_UI_TOTAL_BYTES {
        set_io_last_status(-1);
        return -1;
    }
    reg.next_id = reg.next_id.wrapping_add(1);
    while reg.next_id <= 0 || reg.windows.contains_key(&reg.next_id) {
        reg.next_id = if reg.next_id <= 0 {
            1
        } else {
            reg.next_id.wrapping_add(1)
        };
    }
    let id = reg.next_id;
    reg.windows.insert(
        id,
        UiWindowState {
            width: w,
            height: h,
            pixels: vec![0u32; w * h],
            events: std::collections::VecDeque::new(),
            frames: 0,
        },
    );
    set_io_last_status(0);
    id
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_ui_window_clear(win: i32, color_xrgb: i32) -> i32 {
    let mut reg = lock_ui();
    let Some(w) = reg.windows.get_mut(&win) else {
        set_io_last_status(-1);
        return -1;
    };
    let c = (color_xrgb as u32) & 0x00FF_FFFF;
    w.pixels.fill(c);
    set_io_last_status(0);
    0
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_ui_window_fill_rect(
    win: i32,
    x: i32,
    y: i32,
    rw: i32,
    rh: i32,
    color_xrgb: i32,
) -> i32 {
    let mut reg = lock_ui();
    let Some(w) = reg.windows.get_mut(&win) else {
        set_io_last_status(-1);
        return -1;
    };
    if rw <= 0 || rh <= 0 {
        set_io_last_status(0);
        return 0;
    }
    let x0 = x.max(0) as usize;
    let y0 = y.max(0) as usize;
    let x1 = (x.saturating_add(rw)).max(0).min(w.width as i32) as usize;
    let y1 = (y.saturating_add(rh)).max(0).min(w.height as i32) as usize;
    let c = (color_xrgb as u32) & 0x00FF_FFFF;
    for py in y0..y1 {
        let row = py * w.width;
        for px in x0..x1 {
            w.pixels[row + px] = c;
        }
    }
    set_io_last_status(0);
    0
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_ui_window_draw_text(
    win: i32,
    x: i32,
    y: i32,
    text: *const c_char,
    color_xrgb: i32,
) -> i32 {
    let Some(s) = c_ptr_to_string(text) else {
        set_io_last_status(-1);
        return -1;
    };
    let mut reg = lock_ui();
    let Some(w) = reg.windows.get_mut(&win) else {
        set_io_last_status(-1);
        return -1;
    };
    let c = (color_xrgb as u32) & 0x00FF_FFFF;
    let mut cx = x;
    for b in s.bytes() {
        let glyph = glyph_5x7(b);
        for (gy, bits) in glyph.iter().enumerate() {
            if let Some(py) = y.checked_add(gy as i32) {
                if py >= 0 && (py as usize) < w.height {
                    for gx in 0..5 {
                        if (bits & (1 << (4 - gx))) != 0 {
                            if let Some(px) = cx.checked_add(gx) {
                                if px >= 0 && (px as usize) < w.width {
                                    w.pixels[(py as usize) * w.width + (px as usize)] = c;
                                }
                            }
                        }
                    }
                }
            }
        }
        cx = cx.saturating_add(6);
    }
    set_io_last_status(0);
    0
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_ui_window_present(win: i32) -> i32 {
    let mut reg = lock_ui();
    let Some(w) = reg.windows.get_mut(&win) else {
        set_io_last_status(-1);
        return -1;
    };
    w.frames = w.frames.saturating_add(1);
    set_io_last_status(0);
    w.frames.min(i32::MAX as u64) as i32
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_ui_window_push_event(win: i32, kind: i32, a: i32, b: i32) -> i32 {
    let mut reg = lock_ui();
    let Some(w) = reg.windows.get_mut(&win) else {
        set_io_last_status(-1);
        return -1;
    };
    if w.events.len() >= MAX_UI_EVENTS {
        set_io_last_status(-1);
        return -1;
    }
    w.events.push_back((kind, a, b));
    set_io_last_status(0);
    0
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_ui_window_poll_event(win: i32) -> i64 {
    let mut reg = lock_ui();
    let Some(w) = reg.windows.get_mut(&win) else {
        set_io_last_status(-1);
        return -1;
    };
    set_io_last_status(0);
    match w.events.pop_front() {
        Some((kind, a, b)) => {
            let k = ((kind as u64) & 0xFFFF) << 48;
            let x = ((a as u64) & 0x00FF_FFFF) << 24;
            let y = (b as u64) & 0x00FF_FFFF;
            (k | x | y) as i64
        }
        None => 0,
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_ui_window_get_pixel(win: i32, x: i32, y: i32) -> i32 {
    let reg = lock_ui();
    let Some(w) = reg.windows.get(&win) else {
        set_io_last_status(-1);
        return -1;
    };
    if x < 0 || y < 0 || (x as usize) >= w.width || (y as usize) >= w.height {
        set_io_last_status(-1);
        return -1;
    }
    set_io_last_status(0);
    w.pixels[(y as usize) * w.width + (x as usize)] as i32
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_ui_window_close(win: i32) -> i32 {
    let mut reg = lock_ui();
    if reg.windows.remove(&win).is_some() {
        set_io_last_status(0);
        0
    } else {
        set_io_last_status(-1);
        -1
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::{CStr, CString};

    unsafe extern "C" {
        fn free(ptr: *mut std::ffi::c_void);
    }

    #[test]
    fn fs_expansion_roundtrip_and_guards() {
        let tmp_ptr = izel_fs_temp_dir();
        assert!(!tmp_ptr.is_null());
        let tmp_str = unsafe { CStr::from_ptr(tmp_ptr).to_string_lossy().into_owned() };
        unsafe { free(tmp_ptr.cast()) };
        assert!(!tmp_str.is_empty());

        let base = std::env::temp_dir().join(format!(
            "izel_sys_rt_fs_{}_{}",
            std::process::id(),
            izel_thread_current_id()
        ));
        let nested = base.join("a/b/c");
        let nested_c = CString::new(nested.to_string_lossy().as_ref()).unwrap();
        let base_c = CString::new(base.to_string_lossy().as_ref()).unwrap();

        assert_eq!(izel_fs_mkdir_all(nested_c.as_ptr()), 0);
        assert_eq!(izel_fs_is_dir(nested_c.as_ptr()), 1);
        assert_eq!(izel_fs_is_file(nested_c.as_ptr()), 0);

        let f1 = nested.join("one.txt");
        let f2 = nested.join("two.txt");
        let f3 = nested.join("three.txt");
        std::fs::write(&f1, b"hello izel v0.25").unwrap();
        let f1_c = CString::new(f1.to_string_lossy().as_ref()).unwrap();
        let f2_c = CString::new(f2.to_string_lossy().as_ref()).unwrap();
        let f3_c = CString::new(f3.to_string_lossy().as_ref()).unwrap();

        assert_eq!(izel_fs_is_file(f1_c.as_ptr()), 1);
        assert_eq!(izel_fs_is_dir(f1_c.as_ptr()), 0);
        assert_eq!(izel_fs_file_size(f1_c.as_ptr()), 16);
        assert!(izel_fs_mtime_secs(f1_c.as_ptr()) > 0);
        assert_eq!(izel_fs_copy(f1_c.as_ptr(), f2_c.as_ptr()), 16);
        assert_eq!(izel_fs_rename(f2_c.as_ptr(), f3_c.as_ptr()), 0);
        assert_eq!(izel_fs_is_file(f2_c.as_ptr()), 0);
        assert_eq!(izel_fs_is_file(f3_c.as_ptr()), 1);

        // Dangerous remove_dir_all guards (normalized root/CWD/parent/drive/symlink)
        for dangerous in [
            "/", "//", "///", "/.", "/..", ".", "./", ".//", "./.", "..", "../", "..//", "./..",
            "/tmp/..", "C:", "C:\\", "C:/", "", "   ",
        ] {
            let d_c = CString::new(dangerous).unwrap();
            assert_eq!(
                izel_fs_remove_dir_all(d_c.as_ptr()),
                -1,
                "expected remove_dir_all to reject {dangerous:?}"
            );
        }
        assert_eq!(izel_fs_remove_dir_all(std::ptr::null()), -1);

        #[cfg(unix)]
        {
            let link_path = base.join("sym_to_nested");
            std::os::unix::fs::symlink(&nested, &link_path).unwrap();
            let link_slash = CString::new(format!("{}/", link_path.to_string_lossy())).unwrap();
            assert_eq!(izel_fs_remove_dir_all(link_slash.as_ptr()), -1);
            // Target directory must remain intact
            assert_eq!(izel_fs_is_dir(nested_c.as_ptr()), 1);
            assert_eq!(izel_fs_is_file(f3_c.as_ptr()), 1);
            let _ = std::fs::remove_file(&link_path);
        }

        assert_eq!(izel_fs_remove_dir_all(base_c.as_ptr()), 0);
        assert_eq!(izel_fs_is_dir(base_c.as_ptr()), 0);
    }

    #[test]
    fn net_tcp_and_udp_loopback_roundtrip_and_guards() {
        let bind_c = CString::new("127.0.0.1:0").unwrap();
        let listener = izel_net_tcp_listen(bind_c.as_ptr());
        assert!(listener >= 1);
        let port = izel_net_tcp_local_port(listener);
        assert!((1..=65535).contains(&port));

        let addr_c = CString::new(format!("127.0.0.1:{port}")).unwrap();
        let client = izel_net_tcp_connect(addr_c.as_ptr(), 1000);
        assert!(client >= 1);
        let server = izel_net_tcp_accept(listener, 1000);
        assert!(server >= 1);

        let payload_c = CString::new("ping-v025").unwrap();
        assert_eq!(izel_net_tcp_write(client, payload_c.as_ptr()), 9);
        let recv_ptr = izel_net_tcp_read(server, 64, 1000);
        assert!(!recv_ptr.is_null());
        let recv_str = unsafe { CStr::from_ptr(recv_ptr).to_string_lossy().into_owned() };
        unsafe { free(recv_ptr.cast()) };
        assert_eq!(recv_str, "ping-v025");

        assert_eq!(izel_net_tcp_close(client), 0);
        assert_eq!(izel_net_tcp_close(server), 0);
        assert_eq!(izel_net_tcp_close(listener), 0);
        assert_eq!(izel_net_tcp_close(listener), -1);
        assert_eq!(izel_net_tcp_local_port(999_999), -1);

        // UDP loopback
        let u1 = izel_net_udp_bind(bind_c.as_ptr());
        let u2 = izel_net_udp_bind(bind_c.as_ptr());
        assert!(u1 >= 1 && u2 >= 1);
        let p2 = izel_net_udp_local_port(u2);
        assert!((1..=65535).contains(&p2));
        let u2_addr = CString::new(format!("127.0.0.1:{p2}")).unwrap();
        let udp_msg = CString::new("udp-ok").unwrap();
        assert_eq!(
            izel_net_udp_send_to(u1, u2_addr.as_ptr(), udp_msg.as_ptr()),
            6
        );
        let u_ptr = izel_net_udp_recv(u2, 64, 1000);
        assert!(!u_ptr.is_null());
        let u_str = unsafe { CStr::from_ptr(u_ptr).to_string_lossy().into_owned() };
        unsafe { free(u_ptr.cast()) };
        assert_eq!(u_str, "udp-ok");
        assert_eq!(izel_net_udp_close(u1), 0);
        assert_eq!(izel_net_udp_close(u2), 0);
        assert_eq!(izel_net_udp_close(u2), -1);
    }

    #[test]
    fn sync_and_thread_concurrency_roundtrip_and_guards() {
        // Atomics + multi-threaded workers
        let a = izel_sync_atomic_new(10);
        assert!(a >= 1);
        assert_eq!(izel_sync_atomic_load(a), 10);
        assert_eq!(izel_sync_atomic_cas(a, 99, 50), 0);
        assert_eq!(izel_sync_atomic_cas(a, 10, 20), 1);
        assert_eq!(izel_sync_atomic_fetch_add(a, 5), 20);
        assert_eq!(izel_sync_atomic_load(a), 25);

        let t1 = izel_thread_spawn_add(a, 2, 100);
        let t2 = izel_thread_spawn_add(a, 3, 100);
        assert!(t1 >= 1 && t2 >= 1);
        let _ = izel_thread_join(t1);
        let _ = izel_thread_join(t2);
        assert_eq!(izel_sync_atomic_load(a), 25 + 200 + 300);
        assert_eq!(izel_sync_atomic_free(a), 0);
        assert_eq!(izel_sync_atomic_free(a), -1);

        // Mutex
        let m = izel_sync_mutex_new(7);
        assert!(m >= 1);
        assert_eq!(izel_sync_mutex_get(m), 7);
        assert_eq!(izel_sync_mutex_set(m, 12), 0);
        assert_eq!(izel_sync_mutex_add(m, 30), 42);
        assert_eq!(izel_sync_mutex_free(m), 0);
        assert_eq!(izel_sync_mutex_free(m), -1);

        // Channel
        let c = izel_sync_chan_new();
        assert!(c >= 1);
        assert_eq!(izel_sync_chan_recv(c, 0), 0);
        assert_ne!(crate::izel_io_last_status(), 0);
        assert_eq!(izel_sync_chan_send(c, 1234), 0);
        assert_eq!(izel_sync_chan_send(c, 5678), 0);
        assert_eq!(izel_sync_chan_recv(c, 100), 1234);
        assert_eq!(izel_sync_chan_recv(c, 100), 5678);
        assert_eq!(izel_sync_chan_free(c), 0);
        assert_eq!(izel_sync_chan_free(c), -1);

        // Thread helpers
        assert!(izel_thread_available_parallelism() >= 1);
        assert!(izel_thread_current_id() >= 1);
        izel_thread_yield();
        assert_eq!(izel_thread_sleep_ms(1), 0);
        assert_eq!(izel_thread_sleep_ms(-5), -1);
        assert_eq!(izel_thread_spawn_add(-1, 1, 10), -1);
        assert_eq!(izel_thread_spawn_add(999_999, 1, 10), -1);
        let a_guard = izel_sync_atomic_new(1);
        assert_eq!(izel_thread_spawn_add(a_guard, 1, -1), -1);
        assert_eq!(izel_thread_spawn_add(a_guard, 1, MAX_THREAD_ITERS + 1), -1);
        let t0 = izel_thread_spawn_add(a_guard, 5, 0);
        assert!(t0 >= 1);
        assert_eq!(izel_thread_join(t0), 1);
        assert_eq!(izel_sync_atomic_free(a_guard), 0);
        assert_eq!(izel_sync_atomic_cas(999_999, 0, 1), -1);
        let c_to = izel_sync_chan_new();
        assert_eq!(izel_sync_chan_recv(c_to, 5), 0);
        assert_ne!(crate::izel_io_last_status(), 0);
        assert_eq!(izel_sync_chan_free(c_to), 0);
        assert_eq!(izel_thread_join(999_999), 0);
        assert_ne!(crate::izel_io_last_status(), 0);
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod v0292_sys_runtime_tests {
    use super::*;
    use std::ffi::{CStr, CString};
    use std::ptr;

    #[test]
    fn test_v0292_fs_net_sync_thread_runtime_shims() {
        // --- FS shims (happy + null + error paths) ---
        let tmp_ptr = izel_fs_temp_dir();
        assert!(!tmp_ptr.is_null());
        let tmp_dir = unsafe { CStr::from_ptr(tmp_ptr).to_string_lossy().into_owned() };
        let base = format!("{}/izel_sysrt_v0292_{}", tmp_dir, std::process::id());
        let sub = format!("{}/a/b", base);
        let f1 = format!("{}/f1.txt", sub);
        let f2 = format!("{}/f2.txt", sub);
        let f3 = format!("{}/f3.txt", sub);

        let c_base = CString::new(base.clone()).unwrap();
        let c_sub = CString::new(sub.clone()).unwrap();
        let c_f1 = CString::new(f1.clone()).unwrap();
        let c_f2 = CString::new(f2.clone()).unwrap();
        let c_f3 = CString::new(f3.clone()).unwrap();
        let c_missing = CString::new(format!("{}/nope", base)).unwrap();

        assert_eq!(izel_fs_mkdir_all(ptr::null()), -1);
        assert_eq!(izel_fs_mkdir_all(c_sub.as_ptr()), 0);
        assert_eq!(izel_fs_is_dir(ptr::null()), 0);
        assert_eq!(izel_fs_is_dir(c_sub.as_ptr()), 1);
        assert_eq!(izel_fs_is_file(ptr::null()), 0);
        assert_eq!(izel_fs_is_file(c_sub.as_ptr()), 0);

        std::fs::write(&f1, "hello-izel").unwrap();
        assert_eq!(izel_fs_is_file(c_f1.as_ptr()), 1);
        assert_eq!(izel_fs_file_size(ptr::null()), -1);
        assert_eq!(izel_fs_file_size(c_missing.as_ptr()), -1);
        assert_eq!(izel_fs_file_size(c_f1.as_ptr()), 10);
        assert_eq!(izel_fs_mtime_secs(ptr::null()), -1);
        assert_eq!(izel_fs_mtime_secs(c_missing.as_ptr()), -1);
        assert!(izel_fs_mtime_secs(c_f1.as_ptr()) > 0);

        assert_eq!(izel_fs_copy(ptr::null(), c_f2.as_ptr()), -1);
        assert_eq!(izel_fs_copy(c_missing.as_ptr(), c_f2.as_ptr()), -1);
        assert_eq!(izel_fs_copy(c_f1.as_ptr(), c_f2.as_ptr()), 10);

        assert_eq!(izel_fs_rename(ptr::null(), c_f3.as_ptr()), -1);
        assert_eq!(izel_fs_rename(c_missing.as_ptr(), c_f3.as_ptr()), -1);
        assert_eq!(izel_fs_rename(c_f2.as_ptr(), c_f3.as_ptr()), 0);

        assert_eq!(izel_fs_remove_dir_all(ptr::null()), -1);
        assert_eq!(izel_fs_remove_dir_all(c_missing.as_ptr()), -1);
        assert_eq!(izel_fs_remove_dir_all(c_base.as_ptr()), 0);

        // --- Sync Atomic shims ---
        assert_eq!(izel_sync_atomic_load(-1), 0);
        assert_eq!(izel_sync_atomic_store(-1, 1), -1);
        assert_eq!(izel_sync_atomic_fetch_add(-1, 1), 0);
        assert_eq!(izel_sync_atomic_cas(-1, 0, 1), -1);
        assert_eq!(izel_sync_atomic_free(-1), -1);
        let ah = izel_sync_atomic_new(10);
        assert!(ah >= 0);
        assert_eq!(izel_sync_atomic_load(ah), 10);
        assert_eq!(izel_sync_atomic_store(ah, 20), 0);
        assert_eq!(izel_sync_atomic_fetch_add(ah, 5), 20);
        assert_eq!(izel_sync_atomic_cas(ah, 99, 100), 0);
        assert_eq!(izel_sync_atomic_cas(ah, 25, 30), 1);
        assert_eq!(izel_sync_atomic_load(ah), 30);

        // --- Thread shims ---
        assert!(izel_thread_available_parallelism() >= 1);
        assert!(izel_thread_current_id() != 0);
        izel_thread_yield();
        let _ = izel_thread_sleep_ms(-1);
        assert_eq!(izel_thread_sleep_ms(1), 0);
        assert_eq!(izel_thread_spawn_add(-1, 1, 1), -1);
        assert_eq!(izel_thread_join(-1), 0);
        assert_eq!(izel_thread_join(999_999), 0);
        let th = izel_thread_spawn_add(ah, 2, 5);
        assert!(th >= 0);
        let _ = izel_thread_join(th);
        assert_eq!(izel_sync_atomic_free(ah), 0);

        // --- Sync Mutex shims ---
        assert_eq!(izel_sync_mutex_get(-1), 0);
        assert_eq!(izel_sync_mutex_set(-1, 1), -1);
        assert_eq!(izel_sync_mutex_add(-1, 1), 0);
        assert_eq!(izel_sync_mutex_free(-1), -1);
        let mh = izel_sync_mutex_new(7);
        assert!(mh >= 0);
        assert_eq!(izel_sync_mutex_get(mh), 7);
        assert_eq!(izel_sync_mutex_set(mh, 12), 0);
        assert_eq!(izel_sync_mutex_add(mh, 8), 20);
        assert_eq!(izel_sync_mutex_free(mh), 0);

        // --- Sync Channel shims ---
        assert_eq!(izel_sync_chan_send(-1, 1), -1);
        let _ = izel_sync_chan_recv(-1, 1);
        assert_eq!(izel_sync_chan_free(-1), -1);
        let ch = izel_sync_chan_new();
        assert!(ch >= 0);
        let _ = izel_sync_chan_recv(ch, 1);
        assert_eq!(izel_sync_chan_send(ch, 1234), 0);
        assert_eq!(izel_sync_chan_recv(ch, 100), 1234);
        assert_eq!(izel_sync_chan_free(ch), 0);

        // --- Net TCP shims ---
        let c_bind = CString::new("127.0.0.1:0").unwrap();
        let c_host = CString::new("127.0.0.1").unwrap();
        let c_bad = CString::new("invalid:addr:99999").unwrap();
        let c_msg = CString::new("ping").unwrap();
        assert_eq!(izel_net_tcp_listen(ptr::null()), -1);
        assert_eq!(izel_net_tcp_listen(c_bad.as_ptr()), -1);
        assert_eq!(izel_net_tcp_local_port(-1), -1);
        assert_eq!(izel_net_tcp_accept(-1, 10), -1);
        assert_eq!(izel_net_tcp_connect(ptr::null(), 10), -1);
        assert_eq!(izel_net_tcp_connect(c_bad.as_ptr(), 10), -1);
        assert_eq!(izel_net_tcp_connect_port(ptr::null(), 80, 10), -1);
        assert_eq!(izel_net_tcp_write(-1, c_msg.as_ptr()), -1);
        assert_eq!(izel_net_tcp_write(0, ptr::null()), -1);
        assert!(!izel_net_tcp_read(-1, 16, 10).is_null());
        assert_eq!(izel_net_tcp_close(-1), -1);

        let srv = izel_net_tcp_listen(c_bind.as_ptr());
        assert!(srv >= 0);
        let port = izel_net_tcp_local_port(srv);
        assert!(port > 0);
        let cli = izel_net_tcp_connect_port(c_host.as_ptr(), port, 1000);
        assert!(cli >= 0);
        let acc = izel_net_tcp_accept(srv, 1000);
        assert!(acc >= 0);
        assert_eq!(izel_net_tcp_write(cli, c_msg.as_ptr()), 4);
        let got_ptr = izel_net_tcp_read(acc, 16, 1000);
        assert!(!got_ptr.is_null());
        let got = unsafe { CStr::from_ptr(got_ptr).to_string_lossy().into_owned() };
        assert_eq!(got, "ping");
        assert_eq!(izel_net_tcp_close(acc), 0);
        assert_eq!(izel_net_tcp_close(cli), 0);
        assert_eq!(izel_net_tcp_close(srv), 0);

        // --- Net UDP shims ---
        assert_eq!(izel_net_udp_bind(ptr::null()), -1);
        assert_eq!(izel_net_udp_bind(c_bad.as_ptr()), -1);
        assert_eq!(izel_net_udp_local_port(-1), -1);
        assert_eq!(
            izel_net_udp_send_to(-1, c_bind.as_ptr(), c_msg.as_ptr()),
            -1
        );
        assert_eq!(
            izel_net_udp_send_to_port(-1, ptr::null(), 80, c_msg.as_ptr()),
            -1
        );
        assert!(!izel_net_udp_recv(-1, 16, 10).is_null());
        assert_eq!(izel_net_udp_close(-1), -1);

        let u1 = izel_net_udp_bind(c_bind.as_ptr());
        let u2 = izel_net_udp_bind(c_bind.as_ptr());
        assert!(u1 >= 0 && u2 >= 0);
        let p2 = izel_net_udp_local_port(u2);
        assert!(p2 > 0);
        assert_eq!(
            izel_net_udp_send_to_port(u1, c_host.as_ptr(), p2, c_msg.as_ptr()),
            4
        );
        let ugot_ptr = izel_net_udp_recv(u2, 16, 1000);
        assert!(!ugot_ptr.is_null());
        let ugot = unsafe { CStr::from_ptr(ugot_ptr).to_string_lossy().into_owned() };
        assert_eq!(ugot, "ping");
        assert_eq!(izel_net_udp_close(u1), 0);
        assert_eq!(izel_net_udp_close(u2), 0);
    }

    #[test]
    fn test_v0292_sys_runtime_null_ptrs_missing_handles_and_timeouts() {
        use std::ffi::CString;
        let null = std::ptr::null();
        let bad = CString::new("/nonexistent_izel_v0292_dir/does/not/exist").unwrap();
        let bad_addr = CString::new("not_a_valid_addr:999999").unwrap();
        let empty = CString::new("").unwrap();
        let valid_host = CString::new("127.0.0.1").unwrap();
        let payload = CString::new("hi").unwrap();
        let bogus_handle = 999_999;

        // Null pointer guards across FS shims
        assert_eq!(izel_fs_mkdir_all(null), -1);
        assert_eq!(izel_fs_mkdir_all(empty.as_ptr()), -1);
        assert_eq!(izel_fs_remove_dir_all(null), -1);
        assert_eq!(izel_fs_remove_dir_all(bad.as_ptr()), -1);
        assert_eq!(izel_fs_rename(null, bad.as_ptr()), -1);
        assert_eq!(izel_fs_rename(bad.as_ptr(), null), -1);
        assert_eq!(izel_fs_rename(bad.as_ptr(), empty.as_ptr()), -1);
        assert_eq!(izel_fs_copy(null, bad.as_ptr()), -1);
        assert_eq!(izel_fs_copy(bad.as_ptr(), null), -1);
        assert_eq!(izel_fs_copy(bad.as_ptr(), empty.as_ptr()), -1);
        assert_eq!(izel_fs_file_size(null), -1);
        assert_eq!(izel_fs_file_size(bad.as_ptr()), -1);
        assert_eq!(izel_fs_is_dir(null), 0);
        assert_eq!(izel_fs_is_file(null), 0);
        assert_eq!(izel_fs_mtime_secs(null), -1);
        assert_eq!(izel_fs_mtime_secs(bad.as_ptr()), -1);

        // Null / invalid address / missing handle guards across Net TCP & UDP shims
        assert_eq!(izel_net_tcp_listen(null), -1);
        assert_eq!(izel_net_tcp_listen(bad_addr.as_ptr()), -1);
        assert_eq!(izel_net_tcp_local_port(bogus_handle), -1);
        assert_eq!(izel_net_tcp_accept(bogus_handle, 1), -1);
        assert_eq!(izel_net_tcp_connect(null, 5), -1);
        assert_eq!(izel_net_tcp_connect(bad_addr.as_ptr(), 5), -1);
        assert_eq!(izel_net_tcp_connect_port(null, 80, 5), -1);
        assert_eq!(izel_net_tcp_connect_port(bad_addr.as_ptr(), 80, 5), -1);
        assert_eq!(izel_net_tcp_write(bogus_handle, payload.as_ptr()), -1);
        assert_eq!(izel_net_tcp_write(bogus_handle, null), -1);
        let _ = izel_net_tcp_read(bogus_handle, 16, 1);
        assert_eq!(izel_net_tcp_close(bogus_handle), -1);

        assert_eq!(izel_net_udp_bind(null), -1);
        assert_eq!(izel_net_udp_bind(bad_addr.as_ptr()), -1);
        assert_eq!(izel_net_udp_local_port(bogus_handle), -1);
        assert_eq!(
            izel_net_udp_send_to(bogus_handle, null, payload.as_ptr()),
            -1
        );
        assert_eq!(
            izel_net_udp_send_to(bogus_handle, bad_addr.as_ptr(), null),
            -1
        );
        assert_eq!(
            izel_net_udp_send_to(bogus_handle, bad_addr.as_ptr(), payload.as_ptr()),
            -1
        );
        assert_eq!(
            izel_net_udp_send_to_port(bogus_handle, null, 9999, payload.as_ptr()),
            -1
        );
        assert_eq!(
            izel_net_udp_send_to_port(bogus_handle, valid_host.as_ptr(), 9999, null),
            -1
        );
        assert_eq!(
            izel_net_udp_send_to_port(bogus_handle, valid_host.as_ptr(), 9999, payload.as_ptr()),
            -1
        );
        let _ = izel_net_udp_recv(bogus_handle, 16, 1);
        assert_eq!(izel_net_udp_close(bogus_handle), -1);

        // Real TCP listener accept timeout (covers WouldBlock + deadline loop lines 405-412!)
        let bind_addr = CString::new("127.0.0.1:0").unwrap();
        let lh = izel_net_tcp_listen(bind_addr.as_ptr());
        assert!(lh > 0);
        assert_eq!(izel_net_tcp_accept(lh, 10), -1);
        assert_eq!(izel_net_tcp_close(lh), 0);

        // Missing-handle guards across Sync Atomic, Mutex, Channel & Thread shims
        assert_eq!(izel_sync_atomic_load(bogus_handle), 0);
        assert_eq!(izel_sync_atomic_store(bogus_handle, 1), -1);
        assert_eq!(izel_sync_atomic_fetch_add(bogus_handle, 1), 0);
        assert_eq!(izel_sync_atomic_cas(bogus_handle, 0, 1), -1);
        assert_eq!(izel_sync_atomic_free(bogus_handle), -1);
        assert_eq!(izel_sync_mutex_get(bogus_handle), 0);
        assert_eq!(izel_sync_mutex_set(bogus_handle, 1), -1);
        assert_eq!(izel_sync_mutex_add(bogus_handle, 1), 0);
        assert_eq!(izel_sync_mutex_free(bogus_handle), -1);
        assert_eq!(izel_sync_chan_send(bogus_handle, 1), -1);
        let _ = izel_sync_chan_recv(bogus_handle, 1);
        assert_eq!(izel_sync_chan_free(bogus_handle), -1);
        assert_eq!(izel_thread_spawn_add(bogus_handle, 1, 1), -1);
    }

    #[test]
    fn test_v0292_sys_runtime_empty_strings_invalid_ports_and_refused_connect() {
        let empty = std::ffi::CString::new("").unwrap();
        let ep = empty.as_ptr();
        assert_eq!(izel_fs_file_size(ep), -1);
        assert_eq!(izel_fs_is_dir(ep), 0);
        assert_eq!(izel_fs_is_file(ep), 0);
        assert_eq!(izel_fs_mtime_secs(ep), -1);
        assert_eq!(izel_fs_mkdir_all(ep), -1);
        assert_eq!(izel_fs_remove_dir_all(ep), -1);
        assert_eq!(izel_fs_rename(ep, ep), -1);
        assert_eq!(izel_fs_copy(ep, ep), -1);
        assert_eq!(izel_net_tcp_listen(ep), -1);
        assert_eq!(izel_net_tcp_connect(ep, 10), -1);
        assert_eq!(izel_net_udp_bind(ep), -1);

        let host = std::ffi::CString::new("127.0.0.1").unwrap();
        assert_eq!(izel_net_tcp_connect_port(host.as_ptr(), 0, 10), -1);
        assert_eq!(izel_net_tcp_connect_port(host.as_ptr(), 70000, 10), -1);
        assert_eq!(izel_net_udp_send_to_port(1, host.as_ptr(), 0, ep), -1);
        let refused = std::ffi::CString::new("127.0.0.1:1").unwrap();
        assert_eq!(izel_net_tcp_connect(refused.as_ptr(), 50), -1);
        assert_eq!(izel_net_tcp_connect_port(host.as_ptr(), 1, 50), -1);

        let missing = std::ffi::CString::new("/tmp/izel_nonexistent_v0292_xyz").unwrap();
        let mp = missing.as_ptr();
        assert_eq!(izel_fs_rename(mp, mp), -1);
        assert_eq!(izel_fs_copy(mp, mp), -1);
        assert_eq!(izel_fs_remove_dir_all(mp), -1);
        assert_eq!(izel_fs_file_size(mp), -1);
        assert_eq!(izel_fs_mtime_secs(mp), -1);
    }

    #[test]
    fn test_v0292_sys_runtime_blocking_timeouts_and_remove_guards() {
        use std::ffi::CString;

        // is_safe_remove_target guards: no normal components ("/") and cwd canonical match
        let root_c = CString::new("/").unwrap();
        assert_eq!(izel_fs_remove_dir_all(root_c.as_ptr()), -1);
        if let Ok(cwd) = std::env::current_dir() {
            if let Ok(cwd_c) = CString::new(cwd.to_string_lossy().as_ref()) {
                assert_eq!(izel_fs_remove_dir_all(cwd_c.as_ptr()), -1);
            }
        }

        // TCP blocking accept (timeout_ms = 0), default connect timeout (timeout_ms = 0),
        // blocking read (timeout_ms = 0), and timed-out read (Err branch)
        let bind_addr = CString::new("127.0.0.1:0").unwrap();
        let listener_h = izel_net_tcp_listen(bind_addr.as_ptr());
        assert!(listener_h > 0);
        let port = izel_net_tcp_local_port(listener_h);
        assert!(port > 0);

        let connect_addr = CString::new(format!("127.0.0.1:{port}")).unwrap();
        let t = std::thread::spawn(move || {
            let client_h = izel_net_tcp_connect(connect_addr.as_ptr(), 0);
            assert!(client_h > 0);
            let msg = CString::new("hi").unwrap();
            assert_eq!(izel_net_tcp_write(client_h, msg.as_ptr()), 2);
            // Keep open briefly so server can hit read timeout after reading "hi"
            std::thread::sleep(std::time::Duration::from_millis(60));
            izel_net_tcp_close(client_h);
        });

        let srv_h = izel_net_tcp_accept(listener_h, 0);
        assert!(srv_h > 0);
        // Blocking read (timeout_ms = 0 -> None timeout)
        let got_ptr = izel_net_tcp_read(srv_h, 16, 0);
        assert!(!got_ptr.is_null());
        // Short timeout read while peer is sleeping -> hits Err(WouldBlock/TimedOut)
        let timeout_ptr = izel_net_tcp_read(srv_h, 16, 10);
        assert!(!timeout_ptr.is_null());
        t.join().unwrap();
        izel_net_tcp_close(srv_h);
        izel_net_tcp_close(listener_h);

        // UDP empty addr, invalid addr, blocking recv (timeout_ms = 0), and timed-out recv
        let u1 = izel_net_udp_bind(bind_addr.as_ptr());
        assert!(u1 > 0);
        let u1_port = izel_net_udp_local_port(u1);
        let empty_c = CString::new("").unwrap();
        let payload_c = CString::new("ping").unwrap();
        assert_eq!(
            izel_net_udp_send_to(u1, empty_c.as_ptr(), payload_c.as_ptr()),
            -1
        );
        let bad_addr_c = CString::new("not-a-valid-socket-addr").unwrap();
        assert_eq!(
            izel_net_udp_send_to(u1, bad_addr_c.as_ptr(), payload_c.as_ptr()),
            -1
        );

        // Send to self, then blocking recv (timeout_ms = 0)
        let self_addr_c = CString::new(format!("127.0.0.1:{u1_port}")).unwrap();
        assert_eq!(
            izel_net_udp_send_to(u1, self_addr_c.as_ptr(), payload_c.as_ptr()),
            4
        );
        let u_got = izel_net_udp_recv(u1, 16, 0);
        assert!(!u_got.is_null());
        // Now recv with short timeout -> hits Err(WouldBlock/TimedOut)
        let u_to = izel_net_udp_recv(u1, 16, 10);
        assert!(!u_to.is_null());
        izel_net_udp_close(u1);
    }

    #[test]
    fn test_v0301_alloc_handle_in_exhaustion() {
        let mut map: HashMap<i32, i32> = HashMap::new();
        let mut next = i32::MAX;
        assert_eq!(alloc_handle_in(&mut next, &mut map, 42), -1);
        assert!(map.is_empty());
        let mut ok_next = 1;
        assert_eq!(alloc_handle_in(&mut ok_next, &mut map, 99), 1);
        assert_eq!(map.get(&1), Some(&99));
    }

    #[test]
    fn sys_runtime_remove_dir_safety_and_net_edge_guards() {
        assert!(!is_safe_remove_dir_target(""));
        assert!(!is_safe_remove_dir_target("C:"));
        assert!(!is_safe_remove_dir_target("C:/"));
        assert!(!is_safe_remove_dir_target(r"C:\"));
        assert!(is_safe_remove_dir_target("C:/nonexistent_safe_sub"));
        assert!(!is_safe_remove_dir_target("..."));
        assert!(!is_safe_remove_dir_target("/"));
        assert!(!is_safe_remove_dir_target("."));
        assert!(is_safe_remove_dir_target("nonexistent_rel_dir_for_test"));

        // max_bytes <= 0 guards on tcp_read and udp_recv
        let r1 = izel_net_tcp_read(1, 0, 0);
        assert!(!r1.is_null());
        let r2 = izel_net_udp_recv(1, 0, 0);
        assert!(!r2.is_null());

        // Wave 5D-2: cover backslash-only target (L150) and invalid handle / error paths
        assert!(!is_safe_remove_dir_target(r"\"));
        assert!(!is_safe_remove_dir_target(r"\."));
        let bad_c = std::ffi::CString::new("/nonexistent_izel_w5d2_dir/sub/file").unwrap();
        assert_eq!(izel_fs_remove_dir_all(bad_c.as_ptr()), -1);
        assert_eq!(izel_net_tcp_connect(bad_c.as_ptr(), 100), -1);
        assert_eq!(izel_net_tcp_listen(bad_c.as_ptr()), -1);
        assert_eq!(izel_net_udp_bind(bad_c.as_ptr()), -1);
    }

    #[test]
    fn wave7_sys_runtime_error_paths() {
        let base = std::env::temp_dir().join(format!(
            "izel_sysrt_w7_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&base);

        // L131-132: mkdir_all under an existing regular file -> ENOTDIR
        let reg_file = base.join("blocker");
        std::fs::write(&reg_file, b"x").unwrap();
        let bad_dir = reg_file.join("child");
        let bad_dir_c = std::ffi::CString::new(bad_dir.to_string_lossy().as_ref()).unwrap();
        assert_eq!(izel_fs_mkdir_all(bad_dir_c.as_ptr()), -1);

        // L309-310: mtime before UNIX_EPOCH
        if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&reg_file) {
            let pre_epoch = UNIX_EPOCH - Duration::from_secs(60);
            if f.set_modified(pre_epoch).is_ok() {
                let f_c = std::ffi::CString::new(reg_file.to_string_lossy().as_ref()).unwrap();
                assert_eq!(izel_fs_mtime_secs(f_c.as_ptr()), 0);
            }
        }

        // L525-526: tcp_send error on shutdown socket
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let client = std::net::TcpStream::connect(addr).unwrap();
        let _accepted = listener.accept().unwrap();
        let _ = client.shutdown(std::net::Shutdown::Write);
        let tcp_id = {
            let mut reg = lock_net();
            let id = reg.next_id;
            reg.next_id += 1;
            reg.tcp_streams.insert(id, client);
            id
        };
        let msg = std::ffi::CString::new("hello").unwrap();
        assert_eq!(izel_net_tcp_write(tcp_id, msg.as_ptr()), -1);
        assert_eq!(izel_net_tcp_close(tcp_id), 0);

        // L1000-1001: chan_send error when receiver is dropped
        let (tx_dead, rx_drop) = std::sync::mpsc::channel::<i64>();
        drop(rx_drop);
        let (_tx2, rx_dummy) = std::sync::mpsc::channel::<i64>();
        let ch_id = {
            let mut reg = lock_sync();
            let id = reg.alloc_id().unwrap();
            reg.channels
                .insert(id, (tx_dead, Arc::new(Mutex::new(rx_dummy))));
            id
        };
        assert_eq!(izel_sync_chan_send(ch_id, 42), -1);
        assert_eq!(izel_sync_chan_free(ch_id), 0);

        // L1152-1153: thread_join on panicked thread
        let panic_id = {
            let jh = std::thread::spawn(|| -> i64 { panic!("intentional panic for coverage") });
            let mut reg = lock_sync();
            let id = reg.alloc_id().unwrap();
            reg.threads.insert(id, jh);
            id
        };
        assert_eq!(izel_thread_join(panic_id), 0);

        // L96 / L1108-1110: alloc_id overflow when next_id == i32::MAX
        let atom_h = izel_sync_atomic_new(0);
        {
            let mut reg = lock_sync();
            let saved = reg.next_id;
            let saved_free = std::mem::take(&mut reg.free_thread_ids);
            reg.next_id = i32::MAX;
            drop(reg);
            assert_eq!(izel_thread_spawn_add(atom_h, 1, 1), -1);
            let mut reg2 = lock_sync();
            reg2.next_id = saved;
            reg2.free_thread_ids = saved_free;
        }
        assert_eq!(izel_sync_atomic_free(atom_h), 0);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn wave11_sys_runtime_forced_os_errors() {
        let bind_addr = std::ffi::CString::new("127.0.0.1:0").unwrap();
        let tcp_h = izel_net_tcp_listen(bind_addr.as_ptr());
        assert!(tcp_h > 0);
        FORCE_SYS_RT_FAIL.with(|c| c.set(1));
        assert_eq!(izel_net_tcp_local_port(tcp_h), -1);
        FORCE_SYS_RT_FAIL.with(|c| c.set(2));
        assert_eq!(izel_net_tcp_accept(tcp_h, 50), -1);
        assert_eq!(izel_net_tcp_close(tcp_h), 0);

        let udp_h = izel_net_udp_bind(bind_addr.as_ptr());
        assert!(udp_h > 0);
        FORCE_SYS_RT_FAIL.with(|c| c.set(3));
        assert_eq!(izel_net_udp_local_port(udp_h), -1);
        assert_eq!(izel_net_udp_close(udp_h), 0);

        let atom_h = izel_sync_atomic_new(0);
        assert!(atom_h > 0);
        FORCE_SYS_RT_FAIL.with(|c| c.set(4));
        assert_eq!(izel_thread_spawn_add(atom_h, 1, 1), -1);
        assert_eq!(izel_sync_atomic_free(atom_h), 0);
    }

    #[test]
    fn test_v036_net_tcp_read_hex_binary_safe() {
        extern "C" {
            fn free(ptr: *mut std::ffi::c_void);
        }
        // Error branch (invalid handle)
        let err_ptr = izel_net_tcp_read_hex(-1, 16, 50);
        let err_s = unsafe { std::ffi::CStr::from_ptr(err_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        unsafe { free(err_ptr as *mut std::ffi::c_void) };
        assert_eq!(err_s, "");

        // Real loopback binary transfer including non-UTF-8 bytes [0xFF, 0x00, 0xFE]
        let bind_addr = std::ffi::CString::new("127.0.0.1:0").unwrap();
        let listener = izel_net_tcp_listen(bind_addr.as_ptr());
        assert!(listener > 0);
        let port = izel_net_tcp_local_port(listener);
        assert!(port > 0);

        let client = std::thread::spawn(move || {
            let mut s = std::net::TcpStream::connect(("127.0.0.1", port as u16)).unwrap();
            std::io::Write::write_all(&mut s, &[0xFF, 0x00, 0xFE, 0x41]).unwrap();
        });
        let accepted = izel_net_tcp_accept(listener, 1000);
        assert!(accepted > 0);
        let hex_ptr = izel_net_tcp_read_hex(accepted, 16, 1000);
        let hex_s = unsafe { std::ffi::CStr::from_ptr(hex_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        unsafe { free(hex_ptr as *mut std::ffi::c_void) };
        assert_eq!(hex_s, "ff00fe41");
        let _ = izel_net_tcp_close(accepted);
        let _ = izel_net_tcp_close(listener);
        client.join().unwrap();
    }

    #[test]
    fn test_tcp_read_cap_and_partial_timeout() {
        use std::io::Write;
        use std::net::TcpListener;
        // 1. Cap reached (remaining == 0): server sends 4 bytes, client caps at 2
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let _ = s.write_all(b"ABCD");
        });
        let c_addr = std::ffi::CString::new(addr.to_string()).unwrap();
        let h = izel_net_tcp_connect(c_addr.as_ptr(), 1000);
        assert!(h > 0);
        extern "C" {
            fn free(ptr: *mut std::ffi::c_void);
        }
        let ptr = izel_net_tcp_read(h, 2, 1000);
        let got = unsafe { std::ffi::CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { free(ptr.cast()) };
        assert_eq!(got, "AB");
        let _ = izel_net_tcp_close(h);
        let _ = srv.join();

        // 2. Partial read then timeout (WouldBlock/TimedOut with !out.is_empty())
        let listener2 = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr2 = listener2.local_addr().unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let srv2 = std::thread::spawn(move || {
            let (mut s, _) = listener2.accept().unwrap();
            let _ = s.write_all(b"HI");
            let _ = s.flush();
            let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
        });
        let c_addr2 = std::ffi::CString::new(addr2.to_string()).unwrap();
        let h2 = izel_net_tcp_connect(c_addr2.as_ptr(), 1000);
        assert!(h2 > 0);
        let ptr2 = izel_net_tcp_read(h2, 16, 100);
        let got2 = unsafe { std::ffi::CStr::from_ptr(ptr2) }
            .to_string_lossy()
            .into_owned();
        unsafe { free(ptr2.cast()) };
        assert_eq!(got2, "HI");
        let _ = tx.send(());
        let _ = izel_net_tcp_close(h2);
        let _ = srv2.join();

        // 3. Empty timeout (out.is_empty() -> error status & None -> "")
        let listener3 = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr3 = listener3.local_addr().unwrap();
        let (tx3, rx3) = std::sync::mpsc::channel::<()>();
        let srv3 = std::thread::spawn(move || {
            let (_s, _) = listener3.accept().unwrap();
            let _ = rx3.recv_timeout(std::time::Duration::from_secs(2));
        });
        let c_addr3 = std::ffi::CString::new(addr3.to_string()).unwrap();
        let h3 = izel_net_tcp_connect(c_addr3.as_ptr(), 1000);
        assert!(h3 > 0);
        let ptr3 = izel_net_tcp_read(h3, 16, 25);
        let got3 = unsafe { std::ffi::CStr::from_ptr(ptr3) }
            .to_string_lossy()
            .into_owned();
        unsafe { free(ptr3.cast()) };
        assert_eq!(got3, "");
        let _ = tx3.send(());
        let _ = izel_net_tcp_close(h3);
        let _ = srv3.join();
    }

    #[test]
    fn format_host_port_handles_ipv4_bare_ipv6_and_bracketed_ipv6() {
        assert_eq!(format_host_port("127.0.0.1", 8080), "127.0.0.1:8080");
        assert_eq!(format_host_port("::1", 8080), "[::1]:8080");
        assert_eq!(format_host_port("[::1]", 8080), "[::1]:8080");
    }

    #[test]
    fn read_tcp_stream_with_deadline_enforces_deadline_and_propagates_hard_errors() {
        struct ScriptedReader {
            steps: std::collections::VecDeque<Result<Vec<u8>, std::io::Error>>,
            timeouts: Vec<Option<Duration>>,
            sleep_after_first: Option<Duration>,
        }
        impl Read for ScriptedReader {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                match self.steps.pop_front() {
                    Some(Ok(data)) => {
                        let n = data.len().min(buf.len());
                        buf[..n].copy_from_slice(&data[..n]);
                        if let Some(d) = self.sleep_after_first.take() {
                            std::thread::sleep(d);
                        }
                        Ok(n)
                    }
                    Some(Err(e)) => Err(e),
                    None => Ok(0),
                }
            }
        }
        impl DeadlineRead for ScriptedReader {
            fn set_read_deadline_timeout(
                &mut self,
                timeout: Option<Duration>,
            ) -> std::io::Result<()> {
                self.timeouts.push(timeout);
                Ok(())
            }
        }

        // 1. Already-expired deadline with empty buffer -> TimedOut error
        let mut r1 = ScriptedReader {
            steps: std::collections::VecDeque::new(),
            timeouts: Vec::new(),
            sleep_after_first: None,
        };
        let expired = std::time::Instant::now() - Duration::from_secs(1);
        let e1 = read_tcp_stream_with_deadline(&mut r1, 16, Some(expired)).unwrap_err();
        assert_eq!(e1.kind(), std::io::ErrorKind::TimedOut);

        // 2. Deadline expires after partial chunk -> returns partial data
        let mut r2 = ScriptedReader {
            steps: std::collections::VecDeque::from([Ok(b"ab".to_vec()), Ok(b"cd".to_vec())]),
            timeouts: Vec::new(),
            sleep_after_first: Some(Duration::from_millis(25)),
        };
        let soon = std::time::Instant::now() + Duration::from_millis(10);
        let (got2, to2) = read_tcp_stream_with_deadline(&mut r2, 16, Some(soon)).unwrap();
        assert_eq!(got2, b"ab");
        assert!(to2);

        // 3. Hard error (ConnectionReset) after partial data -> propagates Err (not partial Ok)
        let mut r3 = ScriptedReader {
            steps: std::collections::VecDeque::from([
                Ok(b"hi".to_vec()),
                Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionReset,
                    "peer reset",
                )),
            ]),
            timeouts: Vec::new(),
            sleep_after_first: None,
        };
        let e3 = read_tcp_stream_with_deadline(&mut r3, 16, None).unwrap_err();
        assert_eq!(e3.kind(), std::io::ErrorKind::ConnectionReset);

        // 4. TimedOut after partial data -> returns partial Ok
        let mut r4 = ScriptedReader {
            steps: std::collections::VecDeque::from([
                Ok(b"ok".to_vec()),
                Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "timed out",
                )),
            ]),
            timeouts: Vec::new(),
            sleep_after_first: None,
        };
        let (got4, to4) = read_tcp_stream_with_deadline(&mut r4, 16, None).unwrap();
        assert_eq!(got4, b"ok");
        assert!(to4);

        // 5. EINTR retries while deadline remains and returns subsequent bytes
        let mut r5 = ScriptedReader {
            steps: std::collections::VecDeque::from([
                Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "signal",
                )),
                Ok(b"ok".to_vec()),
                Ok(Vec::new()),
            ]),
            timeouts: Vec::new(),
            sleep_after_first: None,
        };
        let (got5, to5) = read_tcp_stream_with_deadline(
            &mut r5,
            16,
            Some(std::time::Instant::now() + Duration::from_millis(500)),
        )
        .unwrap();
        assert_eq!(got5, b"ok");
        assert!(!to5);
    }

    #[test]
    fn tcp_connect_addrs_empty_and_fallback_to_second_address() {
        assert_eq!(tcp_connect_addrs(&[], 100), -1);
        for bad in ["", "   ", "127.0.0.1\n", "127.0.0.1\x7f"] {
            let bad_host = std::ffi::CString::new(bad).unwrap();
            assert_eq!(izel_net_tcp_connect_port(bad_host.as_ptr(), 80, 100), -1);
            assert_eq!(izel_net_tcp_connect(bad_host.as_ptr(), 100), -1);
        }

        let dead_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let dead_addr = dead_listener.local_addr().unwrap();
        drop(dead_listener);

        let live_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let live_addr = live_listener.local_addr().unwrap();

        let expired = std::time::Instant::now() - Duration::from_secs(1);
        assert_eq!(tcp_connect_addrs_with_deadline(&[live_addr], expired), -1);

        set_io_last_status(-1);
        let h = tcp_connect_addrs(&[dead_addr, live_addr], 500);
        assert!(h > 0);
        assert_eq!(crate::izel_io_last_status(), 0);
        assert_eq!(izel_net_tcp_close(h), 0);

        // Also cover partial-read timeout setting non-zero io_last_status on a real TCP socket
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let srv_addr = server.local_addr().unwrap();
        let srv_thread = std::thread::spawn(move || {
            let (mut conn, _) = server.accept().unwrap();
            let _ = conn.write_all(b"partial");
            let _ = conn.flush();
            std::thread::sleep(Duration::from_millis(120));
        });
        let ch = tcp_connect_addrs(&[srv_addr], 500);
        assert!(ch > 0);
        let partial = read_tcp_raw_bytes(ch, 64, 30).unwrap();
        assert_eq!(partial, b"partial");
        assert_ne!(crate::izel_io_last_status(), 0);
        assert_eq!(izel_net_tcp_close(ch), 0);
        let _ = srv_thread.join();

        // Verify izel_net_tcp_accept resets stale io_last_status to 0 on success
        let bind_addr = std::ffi::CString::new("127.0.0.1:0").unwrap();
        let lh = izel_net_tcp_listen(bind_addr.as_ptr());
        assert!(lh > 0);
        let lport = izel_net_tcp_local_port(lh);
        assert!(lport > 0);
        let cli_thread = std::thread::spawn(move || {
            let _ = std::net::TcpStream::connect(("127.0.0.1", lport as u16));
        });
        set_io_last_status(-1);
        let ah = izel_net_tcp_accept(lh, 500);
        assert!(ah > 0);
        assert_eq!(crate::izel_io_last_status(), 0);
        assert_eq!(izel_net_tcp_close(ah), 0);
        assert_eq!(izel_net_tcp_close(lh), 0);
        let _ = cli_thread.join();
    }

    #[test]
    fn net_listen_bind_send_reject_invalid_targets() {
        let bad = std::ffi::CString::new(" 127.0.0.1:0").unwrap();
        let payload = std::ffi::CString::new("hi").unwrap();
        assert_eq!(izel_net_tcp_listen(bad.as_ptr()), -1);
        assert_eq!(izel_net_udp_bind(bad.as_ptr()), -1);
        let good_udp = std::ffi::CString::new("127.0.0.1:0").unwrap();
        let uh = izel_net_udp_bind(good_udp.as_ptr());
        assert!(uh > 0);
        assert_eq!(izel_net_udp_send_to(uh, bad.as_ptr(), payload.as_ptr()), -1);
        assert_eq!(
            izel_net_udp_send_to_port(uh, bad.as_ptr(), 8080, payload.as_ptr()),
            -1
        );
        assert_eq!(izel_net_udp_close(uh), 0);
    }

    #[test]
    fn port_helpers_reject_pre_ported_and_unclosed_bracket_hosts() {
        assert!(!is_invalid_net_host("[::1]"));
        let pre_ported = std::ffi::CString::new("example.com:9999").unwrap();
        let bracket_port = std::ffi::CString::new("[::1]:9999").unwrap();
        let payload = std::ffi::CString::new("hi").unwrap();
        assert_eq!(izel_net_tcp_connect_port(pre_ported.as_ptr(), 80, 100), -1);
        assert_eq!(
            izel_net_tcp_connect_port(bracket_port.as_ptr(), 80, 100),
            -1
        );
        let good_udp = std::ffi::CString::new("127.0.0.1:0").unwrap();
        let uh = izel_net_udp_bind(good_udp.as_ptr());
        assert!(uh > 0);
        assert_eq!(
            izel_net_udp_send_to_port(uh, pre_ported.as_ptr(), 8080, payload.as_ptr()),
            -1
        );
        assert_eq!(
            izel_net_udp_send_to_port(uh, bracket_port.as_ptr(), 8080, payload.as_ptr()),
            -1
        );
        assert_eq!(izel_net_udp_close(uh), 0);
    }

    #[test]
    fn is_invalid_net_host_validates_ipv6_and_brackets() {
        assert!(!is_invalid_net_host("example.com"));
        assert!(!is_invalid_net_host("::1"));
        assert!(!is_invalid_net_host("[::1]"));
        assert!(is_invalid_net_host("[::1"));
        assert!(is_invalid_net_host("::1]"));
        assert!(is_invalid_net_host("[not-an-ipv6]"));
        assert!(is_invalid_net_host("foo[bar"));
        assert!(is_invalid_net_host("foo]bar"));
        assert!(is_invalid_net_host("1:2:3"));
    }

    #[cfg(unix)]
    #[test]
    fn remove_dir_target_rejects_symlink_parent_and_cwd_ancestor() {
        let cwd = std::env::current_dir().unwrap();
        if let Some(parent) = cwd.parent() {
            assert!(!is_safe_remove_dir_target(&parent.to_string_lossy()));
        }
        let base = std::env::temp_dir().join(format!("izel_sym_parent_{}", std::process::id()));
        let real_dir = base.join("real");
        let sub_dir = real_dir.join("sub");
        let link_dir = base.join("link");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&sub_dir).unwrap();
        std::os::unix::fs::symlink(&real_dir, &link_dir).unwrap();
        let through_symlink = link_dir.join("sub");
        assert!(!is_safe_remove_dir_target(
            &through_symlink.to_string_lossy()
        ));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn tcp_blocking_accept_does_not_deadlock_local_port_and_retries_eintr() {
        let addr = std::ffi::CString::new("127.0.0.1:0").unwrap();
        let listener = izel_net_tcp_listen(addr.as_ptr());
        assert!(listener > 0);

        // 1. Timed accept retries ErrorKind::Interrupted (EINTR) before timing out
        FORCE_SYS_RT_FAIL.with(|c| c.set(4));
        assert_eq!(izel_net_tcp_accept(listener, 15), -1);

        // 2. Blocking accept (timeout_ms == 0) releases mutex so local_port does not deadlock
        let accept_thread = std::thread::spawn(move || izel_net_tcp_accept(listener, 0));
        std::thread::sleep(std::time::Duration::from_millis(15));
        let port = izel_net_tcp_local_port(listener);
        assert!(port > 0);
        let client = std::net::TcpStream::connect(("127.0.0.1", port as u16)).unwrap();
        let accepted = accept_thread.join().unwrap();
        assert!(accepted > 0);
        drop(client);
        assert_eq!(izel_net_tcp_close(accepted), 0);
        assert_eq!(izel_net_tcp_close(listener), 0);

        // 3. UDP recv retries ErrorKind::Interrupted cleanly
        let udp_addr = std::ffi::CString::new("127.0.0.1:0").unwrap();
        let udp_h = izel_net_udp_bind(udp_addr.as_ptr());
        assert!(udp_h > 0);
        let udp_port = izel_net_udp_local_port(udp_h);
        assert!(udp_port > 0);
        let sender = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        sender
            .send_to(b"hi", ("127.0.0.1", udp_port as u16))
            .unwrap();
        FORCE_SYS_RT_FAIL.with(|c| c.set(4));
        let got_ptr = izel_net_udp_recv(udp_h, 64, 500);
        let got = unsafe {
            std::ffi::CStr::from_ptr(got_ptr)
                .to_string_lossy()
                .into_owned()
        };
        unsafe { drop(std::ffi::CString::from_raw(got_ptr)) };
        assert_eq!(got, "hi");
        assert_eq!(izel_net_udp_close(udp_h), 0);
    }

    #[test]
    fn test_v0510_poll_accept_and_udp_deadline_eintr() {
        #[cfg(unix)]
        {
            assert!(poll_rc_to_result(-1, 0).is_err());
            assert!(!poll_rc_to_result(0, 0).unwrap());
            assert!(poll_rc_to_result(1, libc::POLLIN).unwrap());
        }

        let host = std::ffi::CString::new("127.0.0.1:0").unwrap();
        let listener = izel_net_tcp_listen(host.as_ptr());
        assert!(listener > 0);
        let port = izel_net_tcp_local_port(listener);
        assert!(port > 0);

        // Timed accept: poll EINTR retry -> timeout
        FORCE_SYS_RT_FAIL.with(|c| c.set(4));
        assert_eq!(izel_net_tcp_accept(listener, 5), -1);
        // Timed accept: poll EINTR after deadline expires
        FORCE_SYS_RT_FAIL.with(|c| c.set(8));
        assert_eq!(izel_net_tcp_accept(listener, 1), -1);
        // Timed accept: fatal poll error
        FORCE_SYS_RT_FAIL.with(|c| c.set(7));
        assert_eq!(izel_net_tcp_accept(listener, 50), -1);

        // Timed accept with ready client: WouldBlock (9) then succeeds
        let c1 = std::net::TcpStream::connect(("127.0.0.1", port as u16)).unwrap();
        FORCE_SYS_RT_FAIL.with(|c| c.set(9));
        let s1 = izel_net_tcp_accept(listener, 200);
        assert!(s1 > 0);
        assert_eq!(izel_net_tcp_close(s1), 0);
        drop(c1);

        // Timed accept with ready client: Interrupted (10) then succeeds
        let c1b = std::net::TcpStream::connect(("127.0.0.1", port as u16)).unwrap();
        FORCE_SYS_RT_FAIL.with(|c| c.set(10));
        let s1b = izel_net_tcp_accept(listener, 200);
        assert!(s1b > 0);
        assert_eq!(izel_net_tcp_close(s1b), 0);
        drop(c1b);

        // Timed accept with ready client: expired WouldBlock (11) -> TimedOut
        let c1c = std::net::TcpStream::connect(("127.0.0.1", port as u16)).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        FORCE_SYS_RT_FAIL.with(|c| c.set(11));
        assert_eq!(izel_net_tcp_accept(listener, 1), -1);
        let s1c = izel_net_tcp_accept(listener, 200);
        assert!(s1c > 0);
        assert_eq!(izel_net_tcp_close(s1c), 0);
        drop(c1c);

        // Timed accept: ready client + forced fatal accept error (code 2)
        let c2 = std::net::TcpStream::connect(("127.0.0.1", port as u16)).unwrap();
        FORCE_SYS_RT_FAIL.with(|c| c.set(2));
        assert_eq!(izel_net_tcp_accept(listener, 200), -1);
        // Drain c2 via blocking accept with forced EINTR (code 6 via cur==4)
        FORCE_SYS_RT_FAIL.with(|c| c.set(4));
        let s2 = izel_net_tcp_accept(listener, 0);
        assert!(s2 > 0);
        assert_eq!(izel_net_tcp_close(s2), 0);
        drop(c2);

        // Blocking accept: ready client + forced fatal error (code 6)
        let c2b = std::net::TcpStream::connect(("127.0.0.1", port as u16)).unwrap();
        FORCE_SYS_RT_FAIL.with(|c| c.set(6));
        assert_eq!(izel_net_tcp_accept(listener, 0), -1);
        let s2b = izel_net_tcp_accept(listener, 200);
        assert!(s2b > 0);
        assert_eq!(izel_net_tcp_close(s2b), 0);
        drop(c2b);

        // Timed accept: ready client + expired accept EINTR (code 2 via cur==8)
        let c3 = std::net::TcpStream::connect(("127.0.0.1", port as u16)).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        FORCE_SYS_RT_FAIL.with(|c| c.set(8));
        assert_eq!(izel_net_tcp_accept(listener, 1), -1);
        // Drain c3
        let s3 = izel_net_tcp_accept(listener, 200);
        assert!(s3 > 0);
        assert_eq!(izel_net_tcp_close(s3), 0);
        drop(c3);
        assert_eq!(izel_net_tcp_close(listener), 0);

        // UDP recv: expired deadline on EINTR (cur==8) and no-timeout EINTR (ms==0)
        let udp_h = izel_net_udp_bind(host.as_ptr());
        assert!(udp_h > 0);
        let udp_port = izel_net_udp_local_port(udp_h);
        FORCE_SYS_RT_FAIL.with(|c| c.set(8));
        let p_exp = izel_net_udp_recv(udp_h, 64, 1);
        let s_exp = unsafe {
            std::ffi::CStr::from_ptr(p_exp)
                .to_string_lossy()
                .into_owned()
        };
        unsafe { drop(std::ffi::CString::from_raw(p_exp)) };
        assert_eq!(s_exp, "");
        assert_ne!(crate::izel_io_last_status(), 0);

        let sender = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        sender
            .send_to(b"ok", ("127.0.0.1", udp_port as u16))
            .unwrap();
        FORCE_SYS_RT_FAIL.with(|c| c.set(4));
        let p_ok = izel_net_udp_recv(udp_h, 64, 0);
        let s_ok = unsafe {
            std::ffi::CStr::from_ptr(p_ok)
                .to_string_lossy()
                .into_owned()
        };
        unsafe { drop(std::ffi::CString::from_raw(p_ok)) };
        assert_eq!(s_ok, "ok");
        assert_eq!(izel_net_udp_close(udp_h), 0);
    }

    #[cfg(unix)]
    #[test]
    fn test_v0520_poll_revents_and_remaining_poll_ms() {
        assert!(!poll_rc_to_result(0, 0).unwrap());
        assert!(poll_rc_to_result(1, libc::POLLIN).unwrap());
        assert!(poll_rc_to_result(1, libc::POLLIN | libc::POLLHUP).unwrap());
        assert_eq!(
            poll_rc_to_result(1, libc::POLLERR).unwrap_err().kind(),
            std::io::ErrorKind::BrokenPipe
        );
        assert_eq!(
            poll_rc_to_result(1, libc::POLLNVAL).unwrap_err().kind(),
            std::io::ErrorKind::BrokenPipe
        );
        assert_eq!(remaining_poll_ms(Duration::ZERO), None);
        assert_eq!(remaining_poll_ms(Duration::from_micros(100)), Some(1));
        assert_eq!(remaining_poll_ms(Duration::from_millis(25)), Some(25));
    }

    #[test]
    fn test_v0570_socket_config_error_propagation() {
        let bind_addr = CString::new("127.0.0.1:0").unwrap();
        let host = CString::new("127.0.0.1").unwrap();
        let payload = CString::new("hi").unwrap();

        let listener = izel_net_tcp_listen(bind_addr.as_ptr());
        assert!(listener > 0);
        let port = izel_net_tcp_local_port(listener);
        let client = izel_net_tcp_connect_port(host.as_ptr(), port, 2000);
        assert!(client > 0);

        FORCE_SYS_RT_FAIL.with(|c| c.set(13));
        let acc = izel_net_tcp_accept(listener, 2000);
        assert_eq!(acc, -1);
        assert_eq!(crate::izel_io_last_status(), -1);

        FORCE_SYS_RT_FAIL.with(|c| c.set(14));
        let wr = izel_net_tcp_write(client, payload.as_ptr());
        assert_eq!(wr, -1);
        assert_eq!(crate::izel_io_last_status(), -1);

        let _ = izel_net_tcp_close(client);
        let _ = izel_net_tcp_close(listener);

        let udp = izel_net_udp_bind(bind_addr.as_ptr());
        assert!(udp > 0);
        FORCE_SYS_RT_FAIL.with(|c| c.set(15));
        let ptr = izel_net_udp_recv(udp, 64, 50);
        let s = unsafe { std::ffi::CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { drop(std::ffi::CString::from_raw(ptr)) };
        assert_eq!(s, "");
        assert_eq!(crate::izel_io_last_status(), -1);
        let _ = izel_net_udp_close(udp);
    }

    #[test]
    fn test_v0580_read_deadline_and_udp_eintr_timeout_error_propagation() {
        let bind_addr = CString::new("127.0.0.1:0").unwrap();
        let host = CString::new("127.0.0.1").unwrap();

        let listener = izel_net_tcp_listen(bind_addr.as_ptr());
        assert!(listener > 0);
        let port = izel_net_tcp_local_port(listener);
        let client = izel_net_tcp_connect_port(host.as_ptr(), port, 2000);
        assert!(client > 0);

        // Prior error status must be cleared to 0 by successful accept
        set_io_last_status(-1);
        let server = izel_net_tcp_accept(listener, 2000);
        assert!(server > 0);
        assert_eq!(crate::izel_io_last_status(), 0);

        // Forced set_read_timeout error on deadline == None (timeout_ms == 0)
        FORCE_SYS_RT_FAIL.with(|c| c.set(16));
        let p0 = izel_net_tcp_read(server, 64, 0);
        unsafe { drop(CString::from_raw(p0)) };
        assert_eq!(crate::izel_io_last_status(), -1);

        // Forced set_read_timeout error on deadline == Some (timeout_ms > 0)
        FORCE_SYS_RT_FAIL.with(|c| c.set(16));
        let p1 = izel_net_tcp_read(server, 64, 50);
        unsafe { drop(CString::from_raw(p1)) };
        assert_eq!(crate::izel_io_last_status(), -1);

        let _ = izel_net_tcp_close(server);
        let _ = izel_net_tcp_close(client);
        let _ = izel_net_tcp_close(listener);

        // Forced EINTR followed by set_read_timeout error (code 17) in izel_net_udp_recv
        let udp = izel_net_udp_bind(bind_addr.as_ptr());
        assert!(udp > 0);
        FORCE_SYS_RT_FAIL.with(|c| c.set(17));
        let pu = izel_net_udp_recv(udp, 64, 50);
        unsafe { drop(CString::from_raw(pu)) };
        assert_eq!(crate::izel_io_last_status(), -1);
        let _ = izel_net_udp_close(udp);
    }

    #[test]
    fn test_v0540_temp_dir_blocked_and_listen_nonblocking_err() {
        let td = std::env::temp_dir();
        assert!(!is_safe_remove_dir_target(&td.to_string_lossy()));

        #[cfg(unix)]
        {
            let host = CString::new("127.0.0.1:0").unwrap();
            FORCE_SYS_RT_FAIL.with(|c| c.set(9));
            let h = izel_net_tcp_listen(host.as_ptr());
            assert_eq!(h, -1);
            assert_eq!(crate::izel_io_last_status(), -1);
        }
    }

    #[test]
    fn v0740_net_handle_recycling() {
        let addr = std::ffi::CString::new("127.0.0.1:0").unwrap();
        let h1 = izel_net_tcp_listen(addr.as_ptr());
        assert!(h1 > 0);
        assert_eq!(izel_net_tcp_close(h1), 0);
        let h2 = izel_net_tcp_listen(addr.as_ptr());
        assert!(h2 > 0);
        assert_eq!(izel_net_tcp_close(h2), 0);
    }
    #[test]
    fn test_v0930_tcp_write_bytes_binary_and_guards() {
        assert_eq!(validate_tcp_write_len(16), Some(16));
        assert_eq!(validate_tcp_write_len(usize::MAX), None);
        assert_eq!(tcp_write_checked(1, b"", None, 100), -1);
        assert_eq!(izel_net_tcp_write_bytes(1, std::ptr::null(), 4, 100), -1);
        let payload = [b'a', 0u8, b'b', b'c'];
        assert_eq!(izel_net_tcp_write_bytes(1, payload.as_ptr(), -1, 100), -1);
        assert_eq!(izel_net_tcp_write_bytes(0, payload.as_ptr(), 4, 100), -1);
        assert_eq!(izel_net_tcp_write_bytes(1, payload.as_ptr(), 4, -5), -1);
        assert_eq!(
            izel_net_tcp_write_bytes(999_999, payload.as_ptr(), 4, 0),
            -1
        );

        // Roundtrip binary payload with embedded NUL over loopback with timeout_ms=0
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port() as i32;
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4];
            std::io::Read::read_exact(&mut s, &mut buf).unwrap();
            buf
        });
        let addr = std::ffi::CString::new(format!("127.0.0.1:{port}")).unwrap();
        let h = izel_net_tcp_connect(addr.as_ptr(), 2000);
        assert!(h > 0);
        let written = izel_net_tcp_write_bytes(h, payload.as_ptr(), payload.len() as i32, 0);
        assert_eq!(written, 4);
        izel_net_tcp_close(h);
        assert_eq!(server.join().unwrap(), payload);
    }

    #[test]
    fn test_v0940_tcp_write_loop_edge_cases() {
        struct MockWriter {
            mode: u8,
            fail_timeout: bool,
            calls: usize,
            buf: Vec<u8>,
        }
        impl std::io::Write for MockWriter {
            fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
                self.calls += 1;
                match self.mode {
                    0 => {
                        if self.calls == 1 {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::Interrupted,
                                "eintr",
                            ));
                        }
                        self.buf.push(data[0]);
                        Ok(1)
                    }
                    1 => Ok(0),
                    _ => Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "pipe")),
                }
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        impl DeadlineWrite for MockWriter {
            fn set_write_deadline_timeout(&mut self, _timeout: Duration) -> std::io::Result<()> {
                if self.fail_timeout {
                    Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad"))
                } else {
                    Ok(())
                }
            }
        }

        let mut w0 = MockWriter {
            mode: 0,
            fail_timeout: false,
            calls: 0,
            buf: Vec::new(),
        };
        tcp_write_loop(
            &mut w0,
            b"ab",
            Some(Instant::now() + Duration::from_secs(5)),
        )
        .unwrap();
        assert_eq!(w0.buf, b"ab");

        let mut w_dl = MockWriter {
            mode: 0,
            fail_timeout: false,
            calls: 0,
            buf: Vec::new(),
        };
        let err = tcp_write_loop(&mut w_dl, b"x", Some(Instant::now())).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);

        let mut w_st = MockWriter {
            mode: 0,
            fail_timeout: true,
            calls: 0,
            buf: Vec::new(),
        };
        let err = tcp_write_loop(
            &mut w_st,
            b"x",
            Some(Instant::now() + Duration::from_secs(5)),
        )
        .unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);

        let mut w1 = MockWriter {
            mode: 1,
            fail_timeout: false,
            calls: 0,
            buf: Vec::new(),
        };
        let err = tcp_write_loop(&mut w1, b"x", None).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::WriteZero);

        let mut w2 = MockWriter {
            mode: 2,
            fail_timeout: false,
            calls: 0,
            buf: Vec::new(),
        };
        let err = tcp_write_loop(&mut w2, b"x", None).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn test_v01130_udp_recv_hex_valid_and_invalid() {
        let empty_ptr = izel_net_udp_recv_hex(-1, 64, 1);
        let empty_s = unsafe { std::ffi::CStr::from_ptr(empty_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        unsafe { libc::free(empty_ptr as *mut libc::c_void) };
        assert_eq!(empty_s, "");

        let bind_addr = std::ffi::CString::new("127.0.0.1:0").unwrap();
        let recv_h = izel_net_udp_bind(bind_addr.as_ptr());
        assert!(recv_h > 0);
        let port = izel_net_udp_local_port(recv_h);
        assert!(port > 0);

        let send_h = izel_net_udp_bind(bind_addr.as_ptr());
        assert!(send_h > 0);
        let host = std::ffi::CString::new("127.0.0.1").unwrap();
        let payload = std::ffi::CString::new("Hi").unwrap();
        let sent = izel_net_udp_send_to_port(send_h, host.as_ptr(), port, payload.as_ptr());
        assert_eq!(sent, 2);

        let hex_ptr = izel_net_udp_recv_hex(recv_h, 64, 1000);
        let hex_s = unsafe { std::ffi::CStr::from_ptr(hex_ptr) }
            .to_str()
            .unwrap()
            .to_string();
        unsafe { libc::free(hex_ptr as *mut libc::c_void) };
        assert_eq!(hex_s, "4869");

        assert_eq!(izel_net_udp_close(send_h), 0);
        assert_eq!(izel_net_udp_close(recv_h), 0);
    }

    #[test]
    fn test_v01140_str_intrinsics_and_trimmed_remove_dir() {
        let take = |ptr: *mut c_char| -> String {
            let s = unsafe { std::ffi::CStr::from_ptr(ptr) }
                .to_str()
                .unwrap()
                .to_string();
            unsafe { libc::free(ptr as *mut libc::c_void) };
            s
        };
        let hello = std::ffi::CString::new("  Hello, Izel!  ").unwrap();
        let a = std::ffi::CString::new("Hello, ").unwrap();
        let b = std::ffi::CString::new("Izel").unwrap();
        let from = std::ffi::CString::new("Izel").unwrap();
        let to = std::ffi::CString::new("World").unwrap();
        let empty = std::ffi::CString::new("").unwrap();

        assert_eq!(take(izel_str_slice(std::ptr::null(), 0, 5)), "");
        assert_eq!(take(izel_str_slice(b.as_ptr(), 3, 1)), "");
        assert_eq!(take(izel_str_slice(b.as_ptr(), -2, 2)), "Iz");
        assert_eq!(take(izel_str_slice(b.as_ptr(), 1, 99)), "zel");

        assert_eq!(take(izel_str_concat(a.as_ptr(), b.as_ptr())), "Hello, Izel");
        assert_eq!(
            take(izel_str_concat(std::ptr::null(), std::ptr::null())),
            ""
        );

        assert_eq!(take(izel_str_trim(hello.as_ptr())), "Hello, Izel!");
        assert_eq!(take(izel_str_trim(std::ptr::null())), "");

        assert_eq!(
            take(izel_str_replace(hello.as_ptr(), from.as_ptr(), to.as_ptr())),
            "  Hello, World!  "
        );
        assert_eq!(
            take(izel_str_replace(b.as_ptr(), empty.as_ptr(), to.as_ptr())),
            "Izel"
        );
        assert_eq!(
            take(izel_str_replace(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null()
            )),
            ""
        );

        assert_eq!(take(izel_str_to_lower(b.as_ptr())), "izel");
        assert_eq!(take(izel_str_to_lower(std::ptr::null())), "");

        assert_eq!(take(izel_str_to_upper(b.as_ptr())), "IZEL");
        assert_eq!(take(izel_str_to_upper(std::ptr::null())), "");

        // Trimmed path removal
        let tmp = std::env::temp_dir().join(format!("izel_trim_rm_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let padded = std::ffi::CString::new(format!("  {}  ", tmp.display())).unwrap();
        assert_eq!(izel_fs_remove_dir_all(padded.as_ptr()), 0);
        assert!(!tmp.exists());
    }
    #[test]
    fn test_v100_pillar3_https_and_ui_runtime_full_coverage() {
        use std::ffi::c_void;
        use std::ptr;
        unsafe extern "C" {
            fn free(ptr: *mut c_void);
        }
        use std::io::{Read, Write};
        use std::net::TcpListener;

        // 1. parse_http_url edge cases
        assert!(parse_http_url("ftp://x").is_none());
        assert!(parse_http_url("http://").is_none());
        assert!(parse_http_url("http://:80/a").is_none());
        assert!(parse_http_url("http://host:notaport/a").is_none());
        assert_eq!(
            parse_http_url("http://example.com"),
            Some(("example.com".to_string(), 80, "/".to_string()))
        );
        assert_eq!(
            parse_http_url("http://127.0.0.1:8080/api"),
            Some(("127.0.0.1".to_string(), 8080, "/api".to_string()))
        );

        // 2. izel_net_https_request invalid args & schemes
        let c_empty = CString::new("").unwrap();
        let c_get = CString::new("GET").unwrap();
        let c_post = CString::new("POST").unwrap();
        let c_bad_scheme = CString::new("ftp://example.com").unwrap();
        let c_ct = CString::new("application/json").unwrap();
        let c_body = CString::new("{\"ok\":true}").unwrap();
        for p in [
            izel_net_https_request(
                ptr::null(),
                c_bad_scheme.as_ptr(),
                ptr::null(),
                ptr::null(),
                0,
            ),
            izel_net_https_request(c_get.as_ptr(), ptr::null(), ptr::null(), ptr::null(), 0),
            izel_net_https_request(
                c_empty.as_ptr(),
                c_bad_scheme.as_ptr(),
                ptr::null(),
                ptr::null(),
                0,
            ),
            izel_net_https_request(
                c_get.as_ptr(),
                c_empty.as_ptr(),
                ptr::null(),
                ptr::null(),
                0,
            ),
            izel_net_https_request(
                c_get.as_ptr(),
                c_bad_scheme.as_ptr(),
                ptr::null(),
                ptr::null(),
                1000,
            ),
        ] {
            let s = unsafe { CStr::from_ptr(p).to_string_lossy().into_owned() };
            unsafe { free(p as *mut c_void) };
            assert_eq!(s, "");
        }

        // 3. Real local HTTP/1.1 loopback round-trip (POST with body + content-type)
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = std::thread::spawn(move || {
            if let Ok((mut sock, _)) = listener.accept() {
                let mut req_buf = [0u8; 512];
                let _ = sock.read(&mut req_buf);
                let _ = sock.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"pong\":1}",
                );
            }
        });
        let url_http = CString::new(format!("http://127.0.0.1:{port}/ping")).unwrap();
        let resp_ptr = izel_net_https_request(
            c_post.as_ptr(),
            url_http.as_ptr(),
            c_body.as_ptr(),
            c_ct.as_ptr(),
            2000,
        );
        let resp_s = unsafe { CStr::from_ptr(resp_ptr).to_string_lossy().into_owned() };
        unsafe { free(resp_ptr as *mut c_void) };
        srv.join().unwrap();
        assert!(resp_s.contains("200 OK") && resp_s.contains("{\"pong\":1}"));

        // Plaintext HTTP GET with empty body & content-type + parse/resolve/connect failure paths
        let listener2 = TcpListener::bind("127.0.0.1:0").unwrap();
        let port2 = listener2.local_addr().unwrap().port();
        let srv2 = std::thread::spawn(move || {
            if let Ok((mut sock, _)) = listener2.accept() {
                let mut req_buf = [0u8; 256];
                let _ = sock.read(&mut req_buf);
                let _ = sock.write_all(b"HTTP/1.1 200 OK\r\n\r\nok");
            }
        });
        let url_get = CString::new(format!("http://127.0.0.1:{port2}/empty")).unwrap();
        let p_get = izel_net_https_request(
            c_get.as_ptr(),
            url_get.as_ptr(),
            c_empty.as_ptr(),
            c_empty.as_ptr(),
            2000,
        );
        unsafe { free(p_get as *mut c_void) };
        srv2.join().unwrap();

        for bad_url in ["http://", "http://bad host:80/", "http://127.0.0.1:1/fail"] {
            let c_u = CString::new(bad_url).unwrap();
            let p_fail =
                izel_net_https_request(c_get.as_ptr(), c_u.as_ptr(), ptr::null(), ptr::null(), 200);
            unsafe { free(p_fail as *mut c_void) };
        }

        // 4. HTTPS OS-TLS path via IZEL_HTTPS_TOOL mock (success + non-zero exit + missing binary)
        let url_https = CString::new("https://example.com/v1").unwrap();
        std::env::set_var("IZEL_HTTPS_TOOL", "echo");
        let p_https_ok = izel_net_https_request(
            c_post.as_ptr(),
            url_https.as_ptr(),
            c_body.as_ptr(),
            c_ct.as_ptr(),
            0,
        );
        let s_https_ok = unsafe { CStr::from_ptr(p_https_ok).to_string_lossy().into_owned() };
        unsafe { free(p_https_ok as *mut c_void) };
        assert!(s_https_ok.contains("https://example.com/v1"));

        std::env::set_var("IZEL_HTTPS_TOOL", "false");
        let p_https_err = izel_net_https_request(
            c_get.as_ptr(),
            url_https.as_ptr(),
            ptr::null(),
            ptr::null(),
            1000,
        );
        unsafe { free(p_https_err as *mut c_void) };

        std::env::set_var("IZEL_HTTPS_TOOL", "/nonexistent-izel-tls-tool");
        let p_https_missing = izel_net_https_request(
            c_get.as_ptr(),
            url_https.as_ptr(),
            ptr::null(),
            ptr::null(),
            1000,
        );
        unsafe { free(p_https_missing as *mut c_void) };
        std::env::remove_var("IZEL_HTTPS_TOOL");
        let url_https_dead = CString::new("https://127.0.0.1:1/").unwrap();
        let p_https_default = izel_net_https_request(
            c_get.as_ptr(),
            url_https_dead.as_ptr(),
            ptr::null(),
            ptr::null(),
            50,
        );
        unsafe { free(p_https_default as *mut c_void) };

        // 5. Native 2D UI window/canvas/event-loop full branch coverage
        let c_title = CString::new("Izel Calc").unwrap();
        assert_eq!(izel_ui_window_open(ptr::null(), 100, 100), -1);
        assert_eq!(izel_ui_window_open(c_title.as_ptr(), 0, 100), -1);
        assert_eq!(izel_ui_window_open(c_title.as_ptr(), 100, 0), -1);
        assert_eq!(izel_ui_window_open(c_title.as_ptr(), 5000, 100), -1);
        assert_eq!(izel_ui_window_open(c_title.as_ptr(), 100, 5000), -1);

        assert_eq!(izel_ui_window_clear(99999, 0), -1);
        assert_eq!(izel_ui_window_fill_rect(99999, 0, 0, 10, 10, 0), -1);
        assert_eq!(
            izel_ui_window_draw_text(99999, 0, 0, c_title.as_ptr(), 0),
            -1
        );
        assert_eq!(izel_ui_window_present(99999), -1);
        assert_eq!(izel_ui_window_push_event(99999, 1, 2, 3), -1);
        assert_eq!(izel_ui_window_poll_event(99999), -1);
        assert_eq!(izel_ui_window_get_pixel(99999, 0, 0), -1);
        assert_eq!(izel_ui_window_close(99999), -1);

        // CRLF, control char, and invalid method rejection
        for bad_method in ["-GET", "GET HTTP/1.1", "GET\r\n", "GET\x7f"] {
            assert!(
                http_plaintext_request(bad_method, "http://127.0.0.1:80/", "", "", 100).is_none()
            );
            assert!(
                https_os_tls_request(bad_method, "https://example.com/", "", "", 100).is_none()
            );
        }
        assert!(
            http_plaintext_request("GET", "http://127.0.0.1:80/\r\nX: 1", "", "", 100).is_none()
        );
        assert!(http_plaintext_request(
            "GET",
            "http://127.0.0.1:80/",
            "",
            "text/plain\r\nX: 1",
            100
        )
        .is_none());
        assert!(https_os_tls_request("GET", "https://example.com/\nfoo", "", "", 100).is_none());
        assert!(
            https_os_tls_request("GET", "https://example.com/", "", "text/plain\x00", 100)
                .is_none()
        );

        // URL parsing: IPv6, query-without-slash, fragment stripping, case-insensitive scheme
        assert_eq!(
            parse_http_url("http://[::1]:8080/api"),
            Some(("[::1]".to_string(), 8080, "/api".to_string()))
        );
        assert_eq!(
            parse_http_url("http://[::1]/api"),
            Some(("[::1]".to_string(), 80, "/api".to_string()))
        );
        assert_eq!(
            parse_http_url("http://example.com?foo=bar"),
            Some(("example.com".to_string(), 80, "/?foo=bar".to_string()))
        );
        assert_eq!(
            parse_http_url("HTTP://example.com/a?b=1#frag"),
            Some(("example.com".to_string(), 80, "/a?b=1".to_string()))
        );
        assert_eq!(
            parse_http_url("http://example.com#frag"),
            Some(("example.com".to_string(), 80, "/".to_string()))
        );
        assert_eq!(parse_http_url("http://[]/"), None);

        // Full printable ASCII glyph coverage (no fallback hollow box)
        let fallback_box = [0x1F, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x1F];
        for ch in b' '..=b'~' {
            assert_ne!(glyph_5x7(ch), fallback_box, "missing glyph for {ch:?}");
        }

        let win = izel_ui_window_open(c_title.as_ptr(), 64, 48);
        assert!(win > 0);
        assert_eq!(izel_ui_window_clear(win, 0x112233), 0);
        assert_eq!(izel_ui_window_get_pixel(win, 0, 0), 0x112233);
        assert_eq!(izel_ui_window_get_pixel(win, -1, 0), -1);
        assert_eq!(izel_ui_window_get_pixel(win, 0, -1), -1);
        assert_eq!(izel_ui_window_get_pixel(win, 64, 0), -1);
        assert_eq!(izel_ui_window_get_pixel(win, 0, 48), -1);

        assert_eq!(izel_ui_window_fill_rect(win, 0, 0, 0, 5, 0xFFFFFF), 0);
        assert_eq!(izel_ui_window_fill_rect(win, 0, 0, 5, 0, 0xFFFFFF), 0);
        assert_eq!(izel_ui_window_fill_rect(win, 4, 4, 10, 10, 0xAABBCC), 0);
        assert_eq!(izel_ui_window_get_pixel(win, 5, 5), 0xAABBCC);

        assert_eq!(
            izel_ui_window_draw_text(win, 0, 0, ptr::null(), 0xFFFFFF),
            -1
        );
        let c_all = CString::new("0123456789+-*/=. Az").unwrap();
        assert_eq!(
            izel_ui_window_draw_text(win, 2, 2, c_all.as_ptr(), 0xFFFFFF),
            0
        );
        assert_eq!(
            izel_ui_window_draw_text(win, -10, -10, c_all.as_ptr(), 0xFFFFFF),
            0
        );
        assert_eq!(
            izel_ui_window_draw_text(win, -2, 46, c_all.as_ptr(), 0xFFFFFF),
            0
        );
        assert_eq!(izel_ui_window_present(win), 1);

        assert_eq!(izel_ui_window_poll_event(win), 0);
        assert_eq!(izel_ui_window_push_event(win, 1, 120, 240), 0);
        let ev = izel_ui_window_poll_event(win);
        assert_eq!((ev >> 48) & 0xFFFF, 1);
        assert_eq!((ev >> 24) & 0x00FF_FFFF, 120);
        assert_eq!(ev & 0x00FF_FFFF, 240);

        // Negative coordinate packing + 24-bit sign-extension round-trip
        assert_eq!(izel_ui_window_push_event(win, 2, -15, -42), 0);
        let neg_ev = izel_ui_window_poll_event(win);
        let raw_x = (neg_ev >> 24) & 0x00FF_FFFF;
        let raw_y = neg_ev & 0x00FF_FFFF;
        assert_eq!(
            if raw_x >= 8_388_608 {
                raw_x - 16_777_216
            } else {
                raw_x
            },
            -15
        );
        assert_eq!(
            if raw_y >= 8_388_608 {
                raw_y - 16_777_216
            } else {
                raw_y
            },
            -42
        );

        // Event queue cap branch
        for _ in 0..MAX_UI_EVENTS {
            assert_eq!(izel_ui_window_push_event(win, 1, 0, 0), 0);
        }
        assert_eq!(izel_ui_window_push_event(win, 1, 0, 0), -1);
        assert_eq!(izel_ui_window_close(win), 0);

        // Window cap branch
        let mut wins = Vec::new();
        for _ in 0..MAX_UI_WINDOWS {
            wins.push(izel_ui_window_open(c_title.as_ptr(), 8, 8));
        }
        assert_eq!(izel_ui_window_open(c_title.as_ptr(), 8, 8), -1);
        for w in wins {
            assert_eq!(izel_ui_window_close(w), 0);
        }

        // Cover parse_http_url IPv6 error branches, port 80 host header, fallback glyph,
        // read timeout error propagation, MAX_UI_TOTAL_BYTES cap, and next_id wrap/collision.
        assert!(parse_http_url("http://[::1/path").is_none());
        assert!(parse_http_url("http://[::1]abc/path").is_none());
        assert!(parse_http_url("http://[::1]:notaport/path").is_none());
        assert!(parse_http_url("http://[]/path").is_none());
        assert!(parse_http_url("http://host\r\n/").is_none());
        assert!(parse_http_url("http").is_none());
        let bad_u_ctl = CString::new("http://127.0.0.1/\r\n").unwrap();
        let bad_ct_ctl = CString::new("text/plain\r\n").unwrap();
        let ok_u = CString::new("http://127.0.0.1/").unwrap();
        let ok_m = CString::new("GET").unwrap();
        let empty_c = CString::new("").unwrap();
        let p_bad_u = izel_net_https_request(
            ok_m.as_ptr(),
            bad_u_ctl.as_ptr(),
            empty_c.as_ptr(),
            empty_c.as_ptr(),
            500,
        );
        assert_eq!(c_ptr_to_string(p_bad_u).as_deref(), Some(""));
        let p_bad_ct = izel_net_https_request(
            ok_m.as_ptr(),
            ok_u.as_ptr(),
            empty_c.as_ptr(),
            bad_ct_ctl.as_ptr(),
            500,
        );
        assert_eq!(c_ptr_to_string(p_bad_ct).as_deref(), Some(""));
        assert_eq!(format_http_host_header("example.com", 80), "example.com");
        assert_eq!(
            format_http_host_header("example.com", 8080),
            "example.com:8080"
        );
        assert_eq!(glyph_5x7(0x01), [0x1F, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x1F]);
        if let Ok(stall_listener) = std::net::TcpListener::bind("127.0.0.1:0") {
            let stall_port = stall_listener.local_addr().unwrap().port();
            let stall_t = std::thread::spawn(move || {
                if let Ok((_sock, _)) = stall_listener.accept() {
                    std::thread::sleep(std::time::Duration::from_millis(80));
                }
            });
            assert!(http_plaintext_request(
                "GET",
                &format!("http://127.0.0.1:{stall_port}/stall"),
                "",
                "",
                15
            )
            .is_none());
            let _ = stall_t.join();
        }
        let mut big_wins = Vec::new();
        for _ in 0..4 {
            let bw = izel_ui_window_open(c_title.as_ptr(), 4096, 4096);
            assert!(bw > 0);
            big_wins.push(bw);
        }
        assert_eq!(izel_ui_window_open(c_title.as_ptr(), 4096, 4096), -1);
        {
            let mut reg = lock_ui();
            reg.next_id = i32::MAX;
        }
        assert_eq!(izel_ui_window_close(big_wins.pop().unwrap()), 0);
        let w_wrap = izel_ui_window_open(c_title.as_ptr(), 8, 8);
        assert!(w_wrap > 0);
        {
            let mut reg = lock_ui();
            reg.next_id = w_wrap - 1;
        }
        let w_collide = izel_ui_window_open(c_title.as_ptr(), 8, 8);
        assert!(w_collide > 0 && w_collide != w_wrap);
        assert_eq!(izel_ui_window_close(w_collide), 0);
        assert_eq!(izel_ui_window_close(w_wrap), 0);
        // Exercise parse_http_url '@', '\', and port 0 guards
        assert!(parse_http_url("http://user@127.0.0.1/").is_none());
        assert!(parse_http_url("http://127.0.0.1\\evil/").is_none());
        assert!(parse_http_url("http://127.0.0.1:0/").is_none());
        assert!(http_plaintext_request("GET", "http://999.999.999.999:80/", "", "", 50).is_none());
        // Exercise draw_text i32::MAX overflow guard
        let w_ovf = izel_ui_window_open(c_title.as_ptr(), 8, 8);
        assert!(w_ovf > 0);
        let c_hi = CString::new("A").unwrap();
        assert_eq!(
            izel_ui_window_draw_text(w_ovf, i32::MAX, i32::MAX, c_hi.as_ptr(), 0xFFFFFF),
            0
        );
        assert_eq!(
            izel_ui_window_draw_text(w_ovf, i32::MAX, 0, c_hi.as_ptr(), 0xFFFFFF),
            0
        );
        assert_eq!(izel_ui_window_close(w_ovf), 0);
        // Exercise plaintext HTTP MAX_HTTP_RESPONSE_BYTES overflow rejection
        {
            let big_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let big_port = big_listener.local_addr().unwrap().port();
            let big_t = std::thread::spawn(move || {
                if let Ok((mut s, _)) = big_listener.accept() {
                    let mut req = [0u8; 512];
                    let _ = s.read(&mut req);
                    let chunk = vec![b'a'; 65536];
                    for _ in 0..((MAX_HTTP_RESPONSE_BYTES / 65536) + 2) {
                        let _ = s.write_all(&chunk);
                    }
                }
            });
            assert!(http_plaintext_request(
                "GET",
                &format!("http://127.0.0.1:{big_port}/big"),
                "",
                "",
                2000
            )
            .is_none());
            let _ = big_t.join();
        }
        // Exercise HTTPS curl MAX_HTTP_RESPONSE_BYTES overflow kill path
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let ovf_script =
                std::env::temp_dir().join(format!("izel_fake_curl_ovf_{}.sh", std::process::id()));
            std::fs::write(
                &ovf_script,
                format!(
                    "#!/bin/sh\ndd if=/dev/zero bs=65536 count={} 2>/dev/null | tr '\\0' 'a'\n",
                    (MAX_HTTP_RESPONSE_BYTES / 65536) + 2
                ),
            )
            .unwrap();
            std::fs::set_permissions(&ovf_script, std::fs::Permissions::from_mode(0o755)).unwrap();
            std::env::set_var("IZEL_HTTPS_TOOL", &ovf_script);
            assert!(https_os_tls_request("GET", "https://127.0.0.1/big", "", "", 2000).is_none());
            assert!(https_os_tls_request(
                "POST",
                "https://127.0.0.1/big",
                "payload-body",
                "text/plain",
                2000
            )
            .is_none());
            std::env::remove_var("IZEL_HTTPS_TOOL");
            let _ = std::fs::remove_file(&ovf_script);
        }
        // Fix Wave #3: invalid handle with empty rect must return -1 before short-circuit
        assert_eq!(izel_ui_window_fill_rect(999999, 0, 0, 0, 0, 0), -1);
        assert_eq!(izel_ui_window_fill_rect(999999, 0, 0, -5, 10, 0), -1);
        // Fix Wave #3: hardened parse_http_url checks (IPv6, stray ']', non-digit port, non-ASCII)
        assert!(parse_http_url("http://[not-ipv6]/").is_none());
        assert!(parse_http_url("http://[::1]:+80/").is_none());
        assert!(parse_http_url("http://foo]bar/").is_none());
        assert!(parse_http_url("http://example.com:+80/").is_none());
        assert!(parse_http_url("http://h\u{00e9}llo.com/").is_none());
        assert!(parse_http_url("http://[::1]:99999/").is_none());
        assert!(parse_http_url("http://example.com:99999/").is_none());
        for bw in big_wins {
            assert_eq!(izel_ui_window_close(bw), 0);
        }
    }
}
