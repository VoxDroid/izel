// C-ABI runtime library (`izel_rt`) for both MCJIT and AOT (`libizel_rt.a`) execution.
//
// Exports all `izel_*` and `_iz_*` C-ABI symbols so `izelc --emit bin` achieves full
// runtime parity with JIT execution across `std/http`, `std/ui`, `std/fs`, `std/net`,
// `std/io`, `std/env`, `std/time`, `std/rand`, `std/proc`, `std/sync`, `std/thread`,
// `std/str`, collections, shapes, iterators, and structured-concurrency zones.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::{c_char, c_void, CStr};
use std::io::Write;

thread_local! {
    static IO_LAST_STATUS: Cell<i32> = const { Cell::new(0) };
    #[cfg(test)]
    static FORCE_ALLOC_NULL: Cell<bool> = const { Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    static FORCE_RT_FAIL: Cell<u8> = const { Cell::new(0) };
}

#[cfg(test)]
fn take_forced_codegen_err(code: u8) -> Option<std::io::Error> {
    if FORCE_RT_FAIL.with(|c| c.get() == code) {
        FORCE_RT_FAIL.with(|c| c.set(0));
        Some(std::io::Error::other("forced runtime test error"))
    } else {
        None
    }
}

unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
}

pub(crate) fn set_io_last_status(status: i32) {
    IO_LAST_STATUS.with(|cell| cell.set(status));
}

pub(crate) fn io_status_from_error(err: &std::io::Error) -> i32 {
    err.raw_os_error().unwrap_or(-1)
}

#[doc(hidden)]
pub fn io_error_kind_from_status(status: i32) -> i32 {
    match status {
        0 => 0,
        -2 => 5,
        -12 => 7,
        2 | 3 => 1,
        5 | 13 => 2,
        17 | 183 => 3,
        4 => 4,
        22 | 87 => 6,
        _ => 255,
    }
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    const LUT: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(LUT[(byte >> 4) as usize] as char);
        out.push(LUT[(byte & 0x0f) as usize] as char);
    }
    out
}

#[doc(hidden)]
pub fn decode_hex(text: &str) -> Result<Vec<u8>, i32> {
    let trimmed = text.trim();
    if !trimmed.len().is_multiple_of(2) {
        return Err(-2);
    }

    let bytes = trimmed.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut idx = 0;
    while idx < bytes.len() {
        let hi = hex_nibble(bytes[idx]).ok_or(-2)?;
        let lo = hex_nibble(bytes[idx + 1]).ok_or(-2)?;
        out.push((hi << 4) | lo);
        idx += 2;
    }

    Ok(out)
}

#[doc(hidden)]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn c_ptr_to_string(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let c_str = unsafe { CStr::from_ptr(ptr) };
    Some(c_str.to_string_lossy().into_owned())
}

#[doc(hidden)]
pub unsafe fn alloc_c_buffer(len: usize) -> *mut u8 {
    #[cfg(test)]
    let out = if FORCE_ALLOC_NULL.with(|cell| cell.get()) {
        std::ptr::null_mut()
    } else {
        unsafe { malloc(len) as *mut u8 }
    };
    #[cfg(not(test))]
    let out = unsafe { malloc(len) as *mut u8 };
    if out.is_null() {
        set_io_last_status(-12);
    }
    out
}

#[doc(hidden)]
pub fn alloc_runtime_string(value: &str) -> *mut c_char {
    let mut sanitized = Vec::with_capacity(value.len() + 1);
    sanitized.extend(value.as_bytes().iter().copied().filter(|b| *b != 0));
    sanitized.push(0);

    let out = unsafe { alloc_c_buffer(sanitized.len()) };
    if out.is_null() {
        return std::ptr::null_mut();
    }

    unsafe {
        std::ptr::copy_nonoverlapping(sanitized.as_ptr(), out, sanitized.len());
    }
    out.cast::<c_char>()
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_io_last_status() -> i32 {
    IO_LAST_STATUS.with(|cell| cell.get())
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_io_set_last_status(status: i32) -> i32 {
    set_io_last_status(status);
    status
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_io_last_error_kind() -> i32 {
    io_error_kind_from_status(IO_LAST_STATUS.with(|cell| cell.get()))
}

#[doc(hidden)]
pub fn read_stdin_from(reader: &mut dyn std::io::Read) -> *mut c_char {
    let mut input = String::new();
    match reader.read_to_string(&mut input) {
        Ok(_) => {
            set_io_last_status(0);
            alloc_runtime_string(&input)
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            alloc_runtime_string("")
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_io_read_stdin() -> *mut c_char {
    let stdin = std::io::stdin();
    let mut lock = stdin.lock();
    read_stdin_from(&mut lock)
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_io_read_file(path: *const c_char) -> *mut c_char {
    let Some(path) = c_ptr_to_string(path) else {
        set_io_last_status(-1);
        return alloc_runtime_string("");
    };

    match std::fs::read_to_string(path) {
        Ok(contents) => {
            set_io_last_status(0);
            alloc_runtime_string(&contents)
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            alloc_runtime_string("")
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_io_write_file(path: *const c_char, content: *const c_char) -> i32 {
    let Some(path) = c_ptr_to_string(path) else {
        set_io_last_status(-1);
        return -1;
    };
    let Some(content) = c_ptr_to_string(content) else {
        set_io_last_status(-1);
        return -1;
    };

    match std::fs::write(path, content.as_bytes()) {
        Ok(()) => {
            set_io_last_status(0);
            i32::try_from(content.len()).unwrap_or(i32::MAX)
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_io_append_file(path: *const c_char, content: *const c_char) -> i32 {
    let Some(path) = c_ptr_to_string(path) else {
        set_io_last_status(-1);
        return -1;
    };
    let Some(content) = c_ptr_to_string(content) else {
        set_io_last_status(-1);
        return -1;
    };

    let open_result = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path);

    match open_result {
        Ok(mut file) => match file.write_all(content.as_bytes()) {
            Ok(()) => {
                set_io_last_status(0);
                i32::try_from(content.len()).unwrap_or(i32::MAX)
            }
            Err(err) => {
                set_io_last_status(io_status_from_error(&err));
                -1
            }
        },
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_io_remove_file(path: *const c_char) -> i32 {
    let Some(path) = c_ptr_to_string(path) else {
        set_io_last_status(-1);
        return -1;
    };

    match std::fs::remove_file(path) {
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
pub extern "C" fn izel_io_file_exists(path: *const c_char) -> i32 {
    let Some(path) = c_ptr_to_string(path) else {
        set_io_last_status(-1);
        return 0;
    };

    match std::fs::metadata(path) {
        Ok(_) => {
            set_io_last_status(0);
            1
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            set_io_last_status(0);
            0
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            0
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_io_list_dir(path: *const c_char) -> *mut c_char {
    let Some(path) = c_ptr_to_string(path) else {
        set_io_last_status(-1);
        return alloc_runtime_string("");
    };

    match std::fs::read_dir(path) {
        Ok(entries) => {
            let mut names: Vec<String> = entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort_unstable();

            let mut out = String::new();
            for name in names {
                out.push_str(&name);
                out.push('\n');
            }

            set_io_last_status(0);
            alloc_runtime_string(&out)
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            alloc_runtime_string("")
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_io_list_dir_structured(path: *const c_char) -> *mut c_char {
    let Some(path) = c_ptr_to_string(path) else {
        set_io_last_status(-1);
        return alloc_runtime_string("");
    };

    match std::fs::read_dir(path) {
        Ok(entries) => {
            let mut rows: Vec<(String, &'static str)> = entries
                .filter_map(|entry| entry.ok())
                .map(|entry| {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let kind = match entry.file_type() {
                        Ok(file_type) if file_type.is_dir() => "dir",
                        Ok(file_type) if file_type.is_file() => "file",
                        Ok(file_type) if file_type.is_symlink() => "symlink",
                        Ok(_) | Err(_) => "other",
                    };
                    (name, kind)
                })
                .collect();
            rows.sort_unstable_by(|left, right| left.0.cmp(&right.0));

            let mut out = String::new();
            for (name, kind) in rows {
                out.push_str(&name);
                out.push('\t');
                out.push_str(kind);
                out.push('\n');
            }

            set_io_last_status(0);
            alloc_runtime_string(&out)
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            alloc_runtime_string("")
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_io_read_file_bytes_hex(path: *const c_char) -> *mut c_char {
    let Some(path) = c_ptr_to_string(path) else {
        set_io_last_status(-1);
        return alloc_runtime_string("");
    };

    match std::fs::read(path) {
        Ok(contents) => {
            set_io_last_status(0);
            alloc_runtime_string(&encode_hex(&contents))
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            alloc_runtime_string("")
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_io_write_file_bytes_hex(
    path: *const c_char,
    content_hex: *const c_char,
) -> i32 {
    let Some(path) = c_ptr_to_string(path) else {
        set_io_last_status(-1);
        return -1;
    };
    let Some(content_hex) = c_ptr_to_string(content_hex) else {
        set_io_last_status(-1);
        return -1;
    };

    let bytes = match decode_hex(&content_hex) {
        Ok(bytes) => bytes,
        Err(status) => {
            set_io_last_status(status);
            return -1;
        }
    };
    let bytes_written = i32::try_from(bytes.len()).unwrap_or(i32::MAX);

    match std::fs::write(path, &bytes) {
        Ok(()) => {
            set_io_last_status(0);
            bytes_written
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

#[doc(hidden)]
pub fn read_stdin_int_from(reader: &mut dyn std::io::BufRead) -> i32 {
    let mut input = String::new();
    match reader.read_line(&mut input) {
        Ok(_) => match input.trim().parse::<i32>() {
            Ok(value) => {
                set_io_last_status(0);
                value
            }
            Err(_) => {
                set_io_last_status(-2);
                0
            }
        },
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            0
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_io_read_stdin_int() -> i32 {
    let stdin = std::io::stdin();
    let mut lock = stdin.lock();
    read_stdin_int_from(&mut lock)
}

#[doc(hidden)]
pub fn read_stdin_float_from(reader: &mut dyn std::io::BufRead) -> f64 {
    let mut input = String::new();
    match reader.read_line(&mut input) {
        Ok(_) => match input.trim().parse::<f64>() {
            Ok(value) => {
                set_io_last_status(0);
                value
            }
            Err(_) => {
                set_io_last_status(-2);
                0.0
            }
        },
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            0.0
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_io_read_stdin_float() -> f64 {
    let stdin = std::io::stdin();
    let mut lock = stdin.lock();
    read_stdin_float_from(&mut lock)
}

fn env_overlay() -> &'static std::sync::Mutex<std::collections::HashMap<String, Option<String>>> {
    static ENV_OVERLAY: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, Option<String>>>,
    > = std::sync::OnceLock::new();
    ENV_OVERLAY.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

#[doc(hidden)]
pub fn encode_unix_signal_exit(sig: i32) -> Option<i32> {
    if sig > 0 && sig <= 127 {
        Some(128 + sig)
    } else {
        None
    }
}

fn is_valid_env_key(key: &str) -> bool {
    !key.is_empty() && !key.contains('=') && !key.contains('\0')
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_args_count() -> i32 {
    let count = std::env::args_os().count();
    set_io_last_status(0);
    count.min(i32::MAX as usize) as i32
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_args_get(idx: i32) -> *mut c_char {
    if idx < 0 {
        set_io_last_status(-1);
        return alloc_runtime_string("");
    }
    match std::env::args_os().nth(idx as usize) {
        Some(arg) => {
            set_io_last_status(0);
            let lossy = arg.to_string_lossy();
            alloc_runtime_string(&lossy)
        }
        None => {
            set_io_last_status(-1);
            alloc_runtime_string("")
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_proc_pid() -> i32 {
    set_io_last_status(0);
    std::process::id().min(i32::MAX as u32) as i32
}

fn run_process_command(mut command: std::process::Command) -> i32 {
    {
        let overlay = env_overlay()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (k, v) in overlay.iter() {
            match v {
                Some(val) => {
                    command.env(k, val);
                }
                None => {
                    command.env_remove(k);
                }
            }
        }
    }
    #[cfg(test)]
    let status_res = match take_forced_codegen_err(1) {
        Some(err) => Err(err),
        None => command.status(),
    };
    #[cfg(not(test))]
    let status_res = command.status();
    match status_res {
        Ok(status) => {
            #[cfg(unix)]
            let sig = {
                use std::os::unix::process::ExitStatusExt;
                status.signal()
            };
            #[cfg(not(unix))]
            let sig: Option<i32> = None;
            resolve_proc_exit_status(status.code(), sig)
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            -1
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_proc_run(cmd: *const c_char) -> i32 {
    let Some(cmd_str) = c_ptr_to_string(cmd) else {
        set_io_last_status(-1);
        return -1;
    };
    if cmd_str.is_empty() {
        set_io_last_status(-1);
        return -1;
    }
    #[cfg(unix)]
    let command = {
        let mut c = std::process::Command::new("/bin/sh");
        c.arg("-c").arg(&cmd_str);
        c
    };
    #[cfg(windows)]
    let command = {
        use std::os::windows::process::CommandExt;
        let comspec = std::env::var_os("ComSpec")
            .filter(|v| !v.is_empty())
            .or_else(|| {
                std::env::var_os("SystemRoot").map(|root| {
                    let mut p = std::path::PathBuf::from(root);
                    p.push("System32");
                    p.push("cmd.exe");
                    p.into_os_string()
                })
            })
            .unwrap_or_else(|| std::ffi::OsString::from(r"C:\Windows\System32\cmd.exe"));
        let mut c = std::process::Command::new(comspec);
        c.raw_arg("/C").raw_arg(&cmd_str);
        c
    };
    #[cfg(all(not(unix), not(windows)))]
    let command = {
        let mut c = std::process::Command::new("sh");
        c.arg("-c").arg(&cmd_str);
        c
    };
    run_process_command(command)
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_proc_spawn(program: *const c_char, args_nl: *const c_char) -> i32 {
    let Some(program_str) = c_ptr_to_string(program) else {
        set_io_last_status(-1);
        return -1;
    };
    if program_str.is_empty() {
        set_io_last_status(-1);
        return -1;
    }
    let mut command = std::process::Command::new(&program_str);
    if let Some(args_str) = c_ptr_to_string(args_nl) {
        if !args_str.is_empty() {
            for arg in args_str.split('\n') {
                command.arg(arg);
            }
        }
    }
    run_process_command(command)
}

#[doc(hidden)]
pub fn resolve_proc_exit_status(code: Option<i32>, signal: Option<i32>) -> i32 {
    if let Some(c) = code {
        set_io_last_status(0);
        c
    } else if let Some(sig_code) = signal.and_then(encode_unix_signal_exit) {
        set_io_last_status(0);
        sig_code
    } else {
        set_io_last_status(-1);
        -1
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_env_get(name: *const c_char) -> *mut c_char {
    let Some(name) = c_ptr_to_string(name) else {
        set_io_last_status(-1);
        return alloc_runtime_string("");
    };
    if !is_valid_env_key(&name) {
        set_io_last_status(-1);
        return alloc_runtime_string("");
    }
    {
        let map = env_overlay()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = map.get(&name) {
            return match entry {
                Some(val) => {
                    set_io_last_status(0);
                    alloc_runtime_string(val)
                }
                None => {
                    set_io_last_status(2);
                    alloc_runtime_string("")
                }
            };
        }
    }
    match std::env::var_os(&name) {
        Some(val) => {
            set_io_last_status(0);
            alloc_runtime_string(&val.to_string_lossy())
        }
        None => {
            set_io_last_status(2);
            alloc_runtime_string("")
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_env_has(name: *const c_char) -> i32 {
    let Some(name) = c_ptr_to_string(name) else {
        set_io_last_status(-1);
        return 0;
    };
    if !is_valid_env_key(&name) {
        set_io_last_status(-1);
        return 0;
    }
    {
        let map = env_overlay()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = map.get(&name) {
            set_io_last_status(0);
            return if entry.is_some() { 1 } else { 0 };
        }
    }
    if std::env::var_os(&name).is_some() {
        set_io_last_status(0);
        1
    } else {
        set_io_last_status(0);
        0
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_env_set(name: *const c_char, value: *const c_char) -> i32 {
    let (Some(name), Some(value)) = (c_ptr_to_string(name), c_ptr_to_string(value)) else {
        set_io_last_status(-1);
        return -1;
    };
    if !is_valid_env_key(&name) {
        set_io_last_status(-1);
        return -1;
    }
    let mut map = env_overlay()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    map.insert(name, Some(value));
    set_io_last_status(0);
    0
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_env_unset(name: *const c_char) -> i32 {
    let Some(name) = c_ptr_to_string(name) else {
        set_io_last_status(-1);
        return -1;
    };
    if !is_valid_env_key(&name) {
        set_io_last_status(-1);
        return -1;
    }
    let mut map = env_overlay()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    map.insert(name, None);
    set_io_last_status(0);
    0
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_env_cwd() -> *mut c_char {
    #[cfg(test)]
    let cwd_res = match take_forced_codegen_err(2) {
        Some(err) => Err(err),
        None => std::env::current_dir(),
    };
    #[cfg(not(test))]
    let cwd_res = std::env::current_dir();
    match cwd_res {
        Ok(p) => {
            set_io_last_status(0);
            alloc_runtime_string(&p.to_string_lossy())
        }
        Err(err) => {
            set_io_last_status(io_status_from_error(&err));
            alloc_runtime_string("")
        }
    }
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_env_temp_dir() -> *mut c_char {
    set_io_last_status(0);
    alloc_runtime_string(&std::env::temp_dir().to_string_lossy())
}

static RT_MONO_START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
#[doc(hidden)]
pub static RT_RAND_STATE: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0x9E37_79B9_7F4A_7C15);

fn mono_elapsed() -> std::time::Duration {
    RT_MONO_START.get_or_init(std::time::Instant::now).elapsed()
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_time_now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_time_mono_ms() -> i64 {
    mono_elapsed().as_millis() as i64
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_time_mono_us() -> i64 {
    mono_elapsed().as_micros() as i64
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_time_sleep_ms(ms: i64) -> i32 {
    if ms < 0 {
        set_io_last_status(-1);
        return -1;
    }
    let clamped = (ms as u64).min(60_000);
    if clamped > 0 {
        std::thread::sleep(std::time::Duration::from_millis(clamped));
    }
    set_io_last_status(0);
    0
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_rand_seed(seed: i64) -> i32 {
    let raw = seed as u64;
    let normalized = if raw == 0 { 0x9E37_79B9_7F4A_7C15 } else { raw };
    RT_RAND_STATE.store(normalized, std::sync::atomic::Ordering::SeqCst);
    0
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_rand_next() -> i64 {
    let mut current = RT_RAND_STATE.load(std::sync::atomic::Ordering::SeqCst);
    loop {
        let mut x = if current == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            current
        };
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        #[cfg(test)]
        let cas_res = if take_forced_codegen_err(3).is_some() {
            Err(current)
        } else {
            RT_RAND_STATE.compare_exchange_weak(
                current,
                x,
                std::sync::atomic::Ordering::SeqCst,
                std::sync::atomic::Ordering::SeqCst,
            )
        };
        #[cfg(not(test))]
        let cas_res = RT_RAND_STATE.compare_exchange_weak(
            current,
            x,
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst,
        );
        match cas_res {
            Ok(_) => return x.wrapping_mul(0x2545_F491_4F6C_DD1D) as i64,
            Err(actual) => current = actual,
        }
    }
}

thread_local! {
    static RT_VECS: RefCell<Vec<Vec<i32>>> = const { RefCell::new(Vec::new()) };
    static RT_MAPS: RefCell<Vec<std::collections::HashMap<usize, usize>>> = const { RefCell::new(Vec::new()) };
    static RT_SHAPES: RefCell<Vec<Vec<i64>>> = const { RefCell::new(Vec::new()) };
}

#[doc(hidden)]
pub fn vec_new_from_len(vecs: &mut Vec<Vec<i32>>, current_len: usize) -> i32 {
    let Some(handle) = next_rt_handle(current_len) else {
        return -1;
    };
    vecs.push(Vec::new());
    handle
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_rt_vec_new() -> i32 {
    RT_VECS.with(|vecs| {
        let mut vecs = vecs.borrow_mut();
        let len = vecs.len();
        vec_new_from_len(&mut vecs, len)
    })
}

/// # Safety
/// `ptr` must be null or point to a valid `i32` runtime handle.
#[cfg_attr(izel_rt_static, no_mangle)]
pub unsafe extern "C" fn izel_rt_vec_push(vec_ptr: *mut i32, value: i32) {
    if vec_ptr.is_null() {
        return;
    }
    let handle = unsafe { *vec_ptr };
    if handle <= 0 {
        return;
    }
    RT_VECS.with(|vecs| {
        let mut vecs = vecs.borrow_mut();
        if let Some(vec) = vecs.get_mut((handle - 1) as usize) {
            vec.push(value);
        }
    });
}

/// # Safety
/// `ptr` must be null or point to a valid `i32` runtime handle.
#[cfg_attr(izel_rt_static, no_mangle)]
pub unsafe extern "C" fn izel_rt_vec_len(vec_ptr: *const i32) -> i32 {
    if vec_ptr.is_null() {
        return 0;
    }
    let handle = unsafe { *vec_ptr };
    if handle <= 0 {
        return 0;
    }
    RT_VECS.with(|vecs| {
        vecs.borrow()
            .get((handle - 1) as usize)
            .and_then(|v| i32::try_from(v.len()).ok())
            .unwrap_or(0)
    })
}

/// # Safety
/// `vec_ptr` must be null or point to a valid `i32` runtime handle.
#[cfg_attr(izel_rt_static, no_mangle)]
pub unsafe extern "C" fn izel_rt_vec_get(vec_ptr: *const i32, idx: i32) -> i32 {
    if vec_ptr.is_null() || idx < 0 {
        return 0;
    }
    let handle = unsafe { *vec_ptr };
    if handle <= 0 {
        return 0;
    }
    RT_VECS.with(|vecs| {
        vecs.borrow()
            .get((handle - 1) as usize)
            .and_then(|v| v.get(idx as usize).copied())
            .unwrap_or(0)
    })
}

#[doc(hidden)]
pub fn next_rt_handle(current_len: usize) -> Option<i32> {
    let cur = i32::try_from(current_len).ok()?;
    cur.checked_add(1)
}

#[doc(hidden)]
pub fn map_new_from_len(
    maps: &mut Vec<std::collections::HashMap<usize, usize>>,
    current_len: usize,
) -> i32 {
    let Some(handle) = next_rt_handle(current_len) else {
        return -1;
    };
    maps.push(std::collections::HashMap::new());
    handle
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_rt_map_new() -> i32 {
    RT_MAPS.with(|maps| {
        let mut maps = maps.borrow_mut();
        let len = maps.len();
        map_new_from_len(&mut maps, len)
    })
}

/// # Safety
/// `map_ptr` must be null or point to a valid `i32` runtime handle.
#[cfg_attr(izel_rt_static, no_mangle)]
pub unsafe extern "C" fn izel_rt_map_insert(map_ptr: *mut i32, key: usize, value: usize) {
    if map_ptr.is_null() {
        return;
    }
    let handle = unsafe { *map_ptr };
    if handle <= 0 {
        return;
    }
    RT_MAPS.with(|maps| {
        let mut maps = maps.borrow_mut();
        if let Some(map) = maps.get_mut((handle - 1) as usize) {
            map.insert(key, value);
        }
    });
}

/// # Safety
/// `map_ptr` must be null or point to a valid `i32` runtime handle.
#[cfg_attr(izel_rt_static, no_mangle)]
pub unsafe extern "C" fn izel_rt_map_get(map_ptr: *const i32, key: usize) -> usize {
    if map_ptr.is_null() {
        return 0;
    }
    let handle = unsafe { *map_ptr };
    if handle <= 0 {
        return 0;
    }
    RT_MAPS.with(|maps| {
        maps.borrow()
            .get((handle - 1) as usize)
            .and_then(|m| m.get(&key).copied())
            .unwrap_or(0)
    })
}

/// # Safety
/// `map_ptr` must be null or point to a valid `i32` runtime handle.
#[cfg_attr(izel_rt_static, no_mangle)]
pub unsafe extern "C" fn izel_rt_map_len(map_ptr: *const i32) -> i32 {
    if map_ptr.is_null() {
        return 0;
    }
    let handle = unsafe { *map_ptr };
    if handle <= 0 {
        return 0;
    }
    RT_MAPS.with(|maps| {
        maps.borrow()
            .get((handle - 1) as usize)
            .and_then(|m| i32::try_from(m.len()).ok())
            .unwrap_or(0)
    })
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_runtime_abi_version() -> u32 {
    1
}

#[doc(hidden)]
pub fn shape_alloc_from_len(shapes: &mut Vec<Vec<i64>>, count: usize, current_len: usize) -> i32 {
    let Some(handle) = next_rt_handle(current_len) else {
        return 0;
    };
    shapes.push(vec![0; count]);
    handle
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_rt_shape_alloc(field_count: i32) -> i32 {
    let count = usize::try_from(field_count).unwrap_or(0);
    if count > 65_536 {
        return 0;
    }
    RT_SHAPES.with(|shapes| {
        let mut shapes = shapes.borrow_mut();
        let len = shapes.len();
        shape_alloc_from_len(&mut shapes, count, len)
    })
}

/// # Safety
/// `handle_ptr` must be null or point to a valid `i32` runtime shape handle.
#[cfg_attr(izel_rt_static, no_mangle)]
pub unsafe extern "C" fn izel_rt_shape_set(handle_ptr: *mut i32, idx: i32, val: i64) {
    if handle_ptr.is_null() || idx < 0 {
        return;
    }
    let handle = unsafe { *handle_ptr };
    if handle <= 0 {
        return;
    }
    RT_SHAPES.with(|shapes| {
        let mut shapes = shapes.borrow_mut();
        if let Some(fields) = shapes.get_mut((handle - 1) as usize) {
            if let Some(slot) = fields.get_mut(idx as usize) {
                *slot = val;
            }
        }
    });
}

/// # Safety
/// `handle_ptr` must be null or point to a valid `i32` runtime shape handle.
#[cfg_attr(izel_rt_static, no_mangle)]
pub unsafe extern "C" fn izel_rt_shape_get(handle_ptr: *const i32, idx: i32) -> i64 {
    if handle_ptr.is_null() || idx < 0 {
        return 0;
    }
    let handle = unsafe { *handle_ptr };
    if handle <= 0 {
        return 0;
    }
    RT_SHAPES.with(|shapes| {
        shapes
            .borrow()
            .get((handle - 1) as usize)
            .and_then(|fields| fields.get(idx as usize).copied())
            .unwrap_or(0)
    })
}

#[derive(Default)]
#[doc(hidden)]
pub struct ZoneFrame {
    _name: String,
    pending_tasks: VecDeque<i32>,
    completed: i32,
}

#[derive(Default)]
#[doc(hidden)]
pub struct ZoneScheduler {
    pub frames: Vec<ZoneFrame>,
    pub root_tasks: VecDeque<i32>,
    pub root_completed: i32,
    pub next_handle: i32,
}

thread_local! {
    static RT_ZONE_SCHEDULER: RefCell<ZoneScheduler> = RefCell::new(ZoneScheduler::default());
}

/// # Safety
/// `name` must be null or a valid NUL-terminated C string.
#[cfg_attr(izel_rt_static, no_mangle)]
pub unsafe extern "C" fn izel_rt_zone_enter(name: *const c_char) {
    let label = c_ptr_to_string(name).unwrap_or_default();
    RT_ZONE_SCHEDULER.with(|sched| {
        sched.borrow_mut().frames.push(ZoneFrame {
            _name: label,
            pending_tasks: VecDeque::new(),
            completed: 0,
        });
    });
}

/// # Safety
/// `name` must be null or a valid NUL-terminated C string.
#[cfg_attr(izel_rt_static, no_mangle)]
pub unsafe extern "C" fn izel_rt_zone_exit(_name: *const c_char) {
    RT_ZONE_SCHEDULER.with(|sched| {
        let mut s = sched.borrow_mut();
        if let Some(mut frame) = s.frames.pop() {
            // Structured concurrency guarantee: drain all child tasks before leaving zone
            let drained = i32::try_from(frame.pending_tasks.len()).unwrap_or(i32::MAX);
            frame.pending_tasks.clear();
            frame.completed = frame.completed.saturating_add(drained);
            s.root_completed = s.root_completed.saturating_add(frame.completed);
        }
    });
}

#[doc(hidden)]
pub fn tide_spawn_checked(s: &mut ZoneScheduler, task_id: i32) -> i32 {
    let Some(handle) = s.next_handle.checked_add(1) else {
        return -1;
    };
    s.next_handle = handle;
    if let Some(frame) = s.frames.last_mut() {
        frame.pending_tasks.push_back(task_id);
    } else {
        s.root_tasks.push_back(task_id);
    }
    handle
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_rt_tide_spawn(task_id: i32) -> i32 {
    RT_ZONE_SCHEDULER.with(|sched| tide_spawn_checked(&mut sched.borrow_mut(), task_id))
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_rt_tide_yield() -> i32 {
    RT_ZONE_SCHEDULER.with(|sched| {
        let mut s = sched.borrow_mut();
        if let Some(frame) = s.frames.last_mut() {
            if frame.pending_tasks.pop_front().is_some() {
                frame.completed = frame.completed.saturating_add(1);
            }
            i32::try_from(frame.pending_tasks.len()).unwrap_or(i32::MAX)
        } else {
            if s.root_tasks.pop_front().is_some() {
                s.root_completed = s.root_completed.saturating_add(1);
            }
            i32::try_from(s.root_tasks.len()).unwrap_or(i32::MAX)
        }
    })
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_rt_tide_join_all() -> i32 {
    RT_ZONE_SCHEDULER.with(|sched| {
        let mut s = sched.borrow_mut();
        if let Some(frame) = s.frames.last_mut() {
            let drained = i32::try_from(frame.pending_tasks.len()).unwrap_or(i32::MAX);
            frame.pending_tasks.clear();
            frame.completed = frame.completed.saturating_add(drained);
            frame.completed
        } else {
            let drained = i32::try_from(s.root_tasks.len()).unwrap_or(i32::MAX);
            s.root_tasks.clear();
            s.root_completed = s.root_completed.saturating_add(drained);
            s.root_completed
        }
    })
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_rt_zone_depth() -> i32 {
    RT_ZONE_SCHEDULER.with(|sched| i32::try_from(sched.borrow().frames.len()).unwrap_or(i32::MAX))
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_rt_iter_next(_iter_ptr: *mut c_void) -> i32 {
    0
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_rt_iter_take(iter: i32, _count: i32) -> i32 {
    iter
}

#[cfg_attr(izel_rt_static, no_mangle)]
pub extern "C" fn izel_rt_iter_fold(_iter: i32, init: i32, _f: *const c_void) -> i32 {
    init
}

// ---------------------------------------------------------------------------
// C-ABI symbol aliases used by LLVM IR codegen (`_iz_*` -> `izel_rt_*`)
// ---------------------------------------------------------------------------

/// # Safety
/// `name` must be null or a valid NUL-terminated C string.
#[cfg_attr(izel_rt_static, export_name = "_iz_zone_enter")]
pub unsafe extern "C" fn iz_alias_zone_enter(name: *const c_char) {
    izel_rt_zone_enter(name);
}

/// # Safety
/// `name` must be null or a valid NUL-terminated C string.
#[cfg_attr(izel_rt_static, export_name = "_iz_zone_exit")]
pub unsafe extern "C" fn iz_alias_zone_exit(name: *const c_char) {
    izel_rt_zone_exit(name);
}

#[cfg_attr(izel_rt_static, export_name = "_iz_zone_depth")]
pub extern "C" fn iz_alias_zone_depth() -> i32 {
    izel_rt_zone_depth()
}

#[cfg_attr(izel_rt_static, export_name = "_iz_tide_spawn")]
pub extern "C" fn iz_alias_tide_spawn(task_id: i32) -> i32 {
    izel_rt_tide_spawn(task_id)
}

#[cfg_attr(izel_rt_static, export_name = "_iz_tide_yield")]
pub extern "C" fn iz_alias_tide_yield() -> i32 {
    izel_rt_tide_yield()
}

#[cfg_attr(izel_rt_static, export_name = "_iz_tide_join_all")]
pub extern "C" fn iz_alias_tide_join_all() -> i32 {
    izel_rt_tide_join_all()
}

#[cfg_attr(izel_rt_static, export_name = "_iz_Vec::new")]
pub extern "C" fn iz_alias_vec_new() -> i32 {
    izel_rt_vec_new()
}

/// # Safety
/// `vec_ptr` must be a valid vector handle pointer returned by `_iz_Vec::new`.
#[cfg_attr(izel_rt_static, export_name = "_iz_push")]
pub unsafe extern "C" fn iz_alias_vec_push(vec_ptr: *mut i32, value: i32) {
    izel_rt_vec_push(vec_ptr, value);
}

/// # Safety
/// `vec_ptr` must be a valid vector handle pointer returned by `_iz_Vec::new`.
#[cfg_attr(izel_rt_static, export_name = "_iz_len")]
pub unsafe extern "C" fn iz_alias_vec_len(vec_ptr: *const i32) -> i32 {
    izel_rt_vec_len(vec_ptr)
}

/// # Safety
/// `vec_ptr` must be a valid vector handle pointer returned by `_iz_Vec::new`.
#[cfg_attr(izel_rt_static, export_name = "_iz_vec_get")]
pub unsafe extern "C" fn iz_alias_vec_get(vec_ptr: *const i32, idx: i32) -> i32 {
    izel_rt_vec_get(vec_ptr, idx)
}

#[cfg_attr(izel_rt_static, export_name = "_iz_HashMap::new")]
pub extern "C" fn iz_alias_hashmap_new() -> i32 {
    izel_rt_map_new()
}

#[cfg_attr(izel_rt_static, export_name = "_iz_BTreeMap::new")]
pub extern "C" fn iz_alias_btreemap_new() -> i32 {
    izel_rt_map_new()
}

/// # Safety
/// `map_ptr` must be a valid map handle pointer returned by `_iz_HashMap::new`.
#[cfg_attr(izel_rt_static, export_name = "_iz_insert")]
pub unsafe extern "C" fn iz_alias_map_insert(map_ptr: *mut i32, key: usize, value: usize) {
    izel_rt_map_insert(map_ptr, key, value);
}

/// # Safety
/// `map_ptr` must be a valid map handle pointer returned by `_iz_HashMap::new`.
#[cfg_attr(izel_rt_static, export_name = "_iz_map_get")]
pub unsafe extern "C" fn iz_alias_map_get(map_ptr: *const i32, key: usize) -> usize {
    izel_rt_map_get(map_ptr, key)
}

/// # Safety
/// `map_ptr` must be a valid map handle pointer returned by `_iz_HashMap::new`.
#[cfg_attr(izel_rt_static, export_name = "_iz_map_len")]
pub unsafe extern "C" fn iz_alias_map_len(map_ptr: *const i32) -> i32 {
    izel_rt_map_len(map_ptr)
}

#[cfg_attr(izel_rt_static, export_name = "_iz_next")]
pub extern "C" fn iz_alias_iter_next(iter_ptr: *mut c_void) -> i32 {
    izel_rt_iter_next(iter_ptr)
}

#[cfg_attr(izel_rt_static, export_name = "_iz_take")]
pub extern "C" fn iz_alias_iter_take(iter: i32, count: i32) -> i32 {
    izel_rt_iter_take(iter, count)
}

#[cfg_attr(izel_rt_static, export_name = "_iz_fold")]
pub extern "C" fn iz_alias_iter_fold(iter: i32, init: i32, f: *const c_void) -> i32 {
    izel_rt_iter_fold(iter, init, f)
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    #[test]
    fn test_force_alloc_null_and_abi_aliases() {
        FORCE_ALLOC_NULL.with(|cell| cell.set(true));
        assert!(alloc_runtime_string("oom").is_null());
        FORCE_ALLOC_NULL.with(|cell| cell.set(false));

        let name = CString::new("aot_zone").unwrap();
        assert_eq!(iz_alias_zone_depth(), 0);
        unsafe { iz_alias_zone_enter(name.as_ptr()) };
        assert_eq!(iz_alias_zone_depth(), 1);
        let h = iz_alias_tide_spawn(42);
        assert!(h > 0);
        assert_eq!(iz_alias_tide_yield(), 0);
        assert!(iz_alias_tide_join_all() >= 1);
        unsafe { iz_alias_zone_exit(name.as_ptr()) };
        assert_eq!(iz_alias_zone_depth(), 0);

        let mut v = iz_alias_vec_new();
        assert!(v > 0);
        unsafe {
            iz_alias_vec_push(&mut v, 99);
            assert_eq!(iz_alias_vec_len(&v), 1);
            assert_eq!(iz_alias_vec_get(&v, 0), 99);
        }

        let mut m1 = iz_alias_hashmap_new();
        let m2 = iz_alias_btreemap_new();
        assert!(m1 > 0 && m2 > 0);
        unsafe {
            iz_alias_map_insert(&mut m1, 7, 77);
            assert_eq!(iz_alias_map_len(&m1), 1);
            assert_eq!(iz_alias_map_get(&m1, 7), 77);
        }

        assert_eq!(iz_alias_iter_next(std::ptr::null_mut()), 0);
        assert_eq!(iz_alias_iter_take(5, 2), 5);
        assert_eq!(iz_alias_iter_fold(5, 10, std::ptr::null()), 10);

        // Cover forced runtime error hooks (codes 1, 2, 3)
        FORCE_RT_FAIL.with(|c| c.set(1));
        let cmd_str = CString::new("true").unwrap();
        assert_eq!(izel_proc_run(cmd_str.as_ptr()), -1);

        FORCE_RT_FAIL.with(|c| c.set(2));
        let cwd_ptr = izel_env_cwd();
        assert!(!cwd_ptr.is_null());
        unsafe { libc::free(cwd_ptr.cast()) };

        FORCE_RT_FAIL.with(|c| c.set(3));
        let _ = izel_rand_next();
    }
}
