//! LLVM code generation for Izel.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
mod debug_info;
mod sys_runtime;
pub use debug_info::DebugEmitter;
pub use sys_runtime::*;

use anyhow::{anyhow, Result};
use inkwell::basic_block::BasicBlock as LlvmBasicBlock;
use inkwell::builder::Builder;
use inkwell::context::Context;
use inkwell::module::Module;
use inkwell::types::BasicType;

use inkwell::values::{
    BasicMetadataValueEnum, BasicValue, BasicValueEnum, FunctionValue, IntValue, PointerValue,
};
use inkwell::{FloatPredicate, IntPredicate};
use izel_hir::{HirForge, HirItem};
use izel_mir::{
    BinOp, BlockId, Constant, Instruction, Local, MirBody, Operand, Rvalue, Terminator, UnOp,
};
use izel_parser::ast;
use izel_resolve::DefId;
use izel_typeck::type_system::{PrimType, Type};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{c_char, c_void, CStr};
use std::io::Write;

thread_local! {
    static IO_LAST_STATUS: Cell<i32> = const { Cell::new(0) };
    #[cfg(test)]
    static FORCE_ALLOC_NULL: Cell<bool> = const { Cell::new(false) };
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

fn io_error_kind_from_status(status: i32) -> i32 {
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

fn decode_hex(text: &str) -> Result<Vec<u8>, i32> {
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

pub(crate) fn c_ptr_to_string(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let c_str = unsafe { CStr::from_ptr(ptr) };
    Some(c_str.to_string_lossy().into_owned())
}

#[cfg(test)]
thread_local! {
    static FORCE_CODEGEN_RT_FAIL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn take_forced_codegen_err(code: u8) -> Option<std::io::Error> {
    if FORCE_CODEGEN_RT_FAIL.with(|c| c.get() == code) {
        FORCE_CODEGEN_RT_FAIL.with(|c| c.set(0));
        Some(std::io::Error::other("forced codegen runtime test error"))
    } else {
        None
    }
}

unsafe fn alloc_c_buffer(len: usize) -> *mut u8 {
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

pub(crate) fn alloc_runtime_string(value: &str) -> *mut c_char {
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

pub extern "C" fn izel_io_last_status() -> i32 {
    IO_LAST_STATUS.with(|cell| cell.get())
}

pub extern "C" fn izel_io_set_last_status(status: i32) -> i32 {
    set_io_last_status(status);
    status
}

pub extern "C" fn izel_io_last_error_kind() -> i32 {
    io_error_kind_from_status(IO_LAST_STATUS.with(|cell| cell.get()))
}

fn read_stdin_from(reader: &mut dyn std::io::Read) -> *mut c_char {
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

pub extern "C" fn izel_io_read_stdin() -> *mut c_char {
    let stdin = std::io::stdin();
    let mut lock = stdin.lock();
    read_stdin_from(&mut lock)
}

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

fn read_stdin_int_from(reader: &mut dyn std::io::BufRead) -> i32 {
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

pub extern "C" fn izel_io_read_stdin_int() -> i32 {
    let stdin = std::io::stdin();
    let mut lock = stdin.lock();
    read_stdin_int_from(&mut lock)
}

fn read_stdin_float_from(reader: &mut dyn std::io::BufRead) -> f64 {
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

fn encode_unix_signal_exit(sig: i32) -> Option<i32> {
    if sig > 0 && sig <= 127 {
        Some(128 + sig)
    } else {
        None
    }
}

fn is_valid_env_key(key: &str) -> bool {
    !key.is_empty() && !key.contains('=') && !key.contains('\0')
}

pub extern "C" fn izel_args_count() -> i32 {
    let count = std::env::args_os().count();
    set_io_last_status(0);
    count.min(i32::MAX as usize) as i32
}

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

fn resolve_proc_exit_status(code: Option<i32>, signal: Option<i32>) -> i32 {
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

pub extern "C" fn izel_env_temp_dir() -> *mut c_char {
    set_io_last_status(0);
    alloc_runtime_string(&std::env::temp_dir().to_string_lossy())
}

static RT_MONO_START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
static RT_RAND_STATE: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0x9E37_79B9_7F4A_7C15);

fn mono_elapsed() -> std::time::Duration {
    RT_MONO_START.get_or_init(std::time::Instant::now).elapsed()
}

pub extern "C" fn izel_time_now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub extern "C" fn izel_time_mono_ms() -> i64 {
    mono_elapsed().as_millis() as i64
}

pub extern "C" fn izel_time_mono_us() -> i64 {
    mono_elapsed().as_micros() as i64
}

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

pub extern "C" fn izel_rand_seed(seed: i64) -> i32 {
    let raw = seed as u64;
    let normalized = if raw == 0 { 0x9E37_79B9_7F4A_7C15 } else { raw };
    RT_RAND_STATE.store(normalized, std::sync::atomic::Ordering::SeqCst);
    0
}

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

fn vec_new_from_len(vecs: &mut Vec<Vec<i32>>, current_len: usize) -> i32 {
    let Some(handle) = next_rt_handle(current_len) else {
        return -1;
    };
    vecs.push(Vec::new());
    handle
}

pub extern "C" fn izel_rt_vec_new() -> i32 {
    RT_VECS.with(|vecs| {
        let mut vecs = vecs.borrow_mut();
        let len = vecs.len();
        vec_new_from_len(&mut vecs, len)
    })
}

/// # Safety
/// `ptr` must be null or point to a valid `i32` runtime handle.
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

fn next_rt_handle(current_len: usize) -> Option<i32> {
    let cur = i32::try_from(current_len).ok()?;
    cur.checked_add(1)
}

fn map_new_from_len(
    maps: &mut Vec<std::collections::HashMap<usize, usize>>,
    current_len: usize,
) -> i32 {
    let Some(handle) = next_rt_handle(current_len) else {
        return -1;
    };
    maps.push(std::collections::HashMap::new());
    handle
}

pub extern "C" fn izel_rt_map_new() -> i32 {
    RT_MAPS.with(|maps| {
        let mut maps = maps.borrow_mut();
        let len = maps.len();
        map_new_from_len(&mut maps, len)
    })
}

/// # Safety
/// `map_ptr` must be null or point to a valid `i32` runtime handle.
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

#[no_mangle]
pub extern "C" fn izel_runtime_abi_version() -> u32 {
    1
}

fn shape_alloc_from_len(shapes: &mut Vec<Vec<i64>>, count: usize, current_len: usize) -> i32 {
    let Some(handle) = next_rt_handle(current_len) else {
        return 0;
    };
    shapes.push(vec![0; count]);
    handle
}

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
struct ZoneFrame {
    _name: String,
    pending_tasks: VecDeque<i32>,
    completed: i32,
}

#[derive(Default)]
struct ZoneScheduler {
    frames: Vec<ZoneFrame>,
    root_tasks: VecDeque<i32>,
    root_completed: i32,
    next_handle: i32,
}

thread_local! {
    static RT_ZONE_SCHEDULER: RefCell<ZoneScheduler> = RefCell::new(ZoneScheduler::default());
}

/// # Safety
/// `name` must be null or a valid NUL-terminated C string.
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

fn tide_spawn_checked(s: &mut ZoneScheduler, task_id: i32) -> i32 {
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

pub extern "C" fn izel_rt_tide_spawn(task_id: i32) -> i32 {
    RT_ZONE_SCHEDULER.with(|sched| tide_spawn_checked(&mut sched.borrow_mut(), task_id))
}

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

pub extern "C" fn izel_rt_zone_depth() -> i32 {
    RT_ZONE_SCHEDULER.with(|sched| i32::try_from(sched.borrow().frames.len()).unwrap_or(i32::MAX))
}

pub extern "C" fn izel_rt_iter_next(_iter_ptr: *mut c_void) -> i32 {
    0
}

pub extern "C" fn izel_rt_iter_take(iter: i32, _count: i32) -> i32 {
    iter
}

pub extern "C" fn izel_rt_iter_fold(_iter: i32, init: i32, _f: *const c_void) -> i32 {
    init
}

/// Statistical timing outcome of a single `@bench`-annotated function executed via JIT.
#[derive(Debug, Clone)]
pub struct JitBenchOutcome {
    pub name: String,
    pub warmup: usize,
    pub iterations: usize,
    pub total_ns: u128,
    pub min_ns: u64,
    pub median_ns: u64,
    pub mean_ns: f64,
    pub p95_ns: u64,
    pub max_ns: u64,
    pub ops_per_sec: f64,
    pub error: Option<String>,
}

/// Outcome of a single `@test` function executed via LLVM JIT.
fn compute_ops_per_sec(mean_ns: f64) -> f64 {
    if mean_ns > 0.0 {
        1_000_000_000.0 / mean_ns
    } else {
        1_000_000_000.0
    }
}

#[cfg(not(windows))]
type JitEngine<'ctx> = inkwell::execution_engine::ExecutionEngine<'ctx>;

#[cfg(windows)]
type JitEngine<'ctx> = WindowsJitEngine<'ctx>;

#[cfg(windows)]
struct WindowsJitEngine<'ctx> {
    ee: llvm_sys::execution_engine::LLVMExecutionEngineRef,
    module: llvm_sys::prelude::LLVMModuleRef,
    _marker: std::marker::PhantomData<&'ctx ()>,
}

#[cfg(windows)]
impl<'ctx> WindowsJitEngine<'ctx> {
    fn create(module: &Module<'ctx>, opt_level: inkwell::OptimizationLevel) -> Result<Self> {
        inkwell::targets::Target::initialize_native(
            &inkwell::targets::InitializationConfig::default(),
        )
        .map_err(|e| anyhow!("Failed to initialize native LLVM target: {}", e))?;
        unsafe {
            llvm_sys::execution_engine::LLVMLinkInMCJIT();
            let cloned_mod = llvm_sys::core::LLVMCloneModule(module.as_mut_ptr());
            let mut options = std::mem::MaybeUninit::<
                llvm_sys::execution_engine::LLVMMCJITCompilerOptions,
            >::uninit();
            llvm_sys::execution_engine::LLVMInitializeMCJITCompilerOptions(
                options.as_mut_ptr(),
                std::mem::size_of::<llvm_sys::execution_engine::LLVMMCJITCompilerOptions>(),
            );
            let mut options = options.assume_init();
            options.OptLevel = opt_level as u32;
            options.CodeModel = llvm_sys::target_machine::LLVMCodeModel::LLVMCodeModelLarge;
            let mut ee = std::ptr::null_mut();
            let mut err_msg: *mut libc::c_char = std::ptr::null_mut();
            let failed = llvm_sys::execution_engine::LLVMCreateMCJITCompilerForModule(
                &mut ee,
                cloned_mod,
                &mut options,
                std::mem::size_of::<llvm_sys::execution_engine::LLVMMCJITCompilerOptions>(),
                &mut err_msg,
            );
            if failed != 0 {
                llvm_sys::core::LLVMDisposeModule(cloned_mod);
                let msg = if !err_msg.is_null() {
                    let s = std::ffi::CStr::from_ptr(err_msg)
                        .to_string_lossy()
                        .into_owned();
                    llvm_sys::core::LLVMDisposeMessage(err_msg);
                    s
                } else {
                    "unknown LLVM MCJIT initialization error".to_string()
                };
                return Err(anyhow!("Failed to create JIT execution engine: {}", msg));
            }
            Ok(Self {
                ee,
                module: cloned_mod,
                _marker: std::marker::PhantomData,
            })
        }
    }

    fn add_global_mapping(&self, value: &FunctionValue<'ctx>, addr: usize) {
        unsafe {
            let name = value.get_name();
            let f = llvm_sys::core::LLVMGetNamedFunction(self.module, name.as_ptr());
            if !f.is_null() {
                llvm_sys::execution_engine::LLVMAddGlobalMapping(
                    self.ee,
                    f,
                    addr as *mut libc::c_void,
                );
            }
        }
    }

    fn get_function_address(
        &self,
        fn_name: &str,
    ) -> std::result::Result<usize, inkwell::execution_engine::FunctionLookupError> {
        let c_name = std::ffi::CString::new(fn_name)
            .map_err(|_| inkwell::execution_engine::FunctionLookupError::FunctionNotFound)?;
        let addr =
            unsafe { llvm_sys::execution_engine::LLVMGetFunctionAddress(self.ee, c_name.as_ptr()) };
        if addr == 0 {
            Err(inkwell::execution_engine::FunctionLookupError::FunctionNotFound)
        } else {
            Ok(addr as usize)
        }
    }
}

#[cfg(windows)]
impl<'ctx> Drop for WindowsJitEngine<'ctx> {
    fn drop(&mut self) {
        unsafe {
            llvm_sys::execution_engine::LLVMDisposeExecutionEngine(self.ee);
        }
    }
}

#[cfg(windows)]
extern "C" fn win_posix_write(fd: libc::c_int, buf: *const libc::c_void, count: usize) -> isize {
    let clamped = count.min(i32::MAX as usize) as libc::c_uint;
    unsafe { libc::write(fd, buf, clamped) as isize }
}

#[cfg(windows)]
extern "C" fn win_posix_read(fd: libc::c_int, buf: *mut libc::c_void, count: usize) -> isize {
    let clamped = count.min(i32::MAX as usize) as libc::c_uint;
    unsafe { libc::read(fd, buf, clamped) as isize }
}

#[cfg(windows)]
extern "C" fn win_posix_unsupported_i32() -> libc::c_int {
    -1
}

#[cfg(windows)]
extern "C" {
    fn atoi(s: *const libc::c_char) -> libc::c_int;
    fn atol(s: *const libc::c_char) -> libc::c_long;
    fn strtol(
        s: *const libc::c_char,
        endptr: *mut *mut libc::c_char,
        base: libc::c_int,
    ) -> libc::c_long;
    fn strtod(s: *const libc::c_char, endptr: *mut *mut libc::c_char) -> libc::c_double;
}

#[cfg(windows)]
extern "C" fn win_c_sqrt(x: f64) -> f64 {
    x.sqrt()
}
#[cfg(windows)]
extern "C" fn win_c_sin(x: f64) -> f64 {
    x.sin()
}
#[cfg(windows)]
extern "C" fn win_c_cos(x: f64) -> f64 {
    x.cos()
}
#[cfg(windows)]
extern "C" fn win_c_tan(x: f64) -> f64 {
    x.tan()
}
#[cfg(windows)]
extern "C" fn win_c_pow(x: f64, y: f64) -> f64 {
    x.powf(y)
}
#[cfg(windows)]
extern "C" fn win_c_floor(x: f64) -> f64 {
    x.floor()
}
#[cfg(windows)]
extern "C" fn win_c_ceil(x: f64) -> f64 {
    x.ceil()
}
#[cfg(windows)]
extern "C" fn win_c_fabs(x: f64) -> f64 {
    x.abs()
}

fn jit_lookup_err(err: impl std::fmt::Display) -> anyhow::Error {
    anyhow!("LLVM JIT Error: {}", err)
}

fn jit_test_error(name: &str, e: impl std::fmt::Display) -> JitTestOutcome {
    JitTestOutcome {
        name: name.to_string(),
        passed: false,
        exit_code: -1,
        error: Some(format!("LLVM JIT Error: {}", e)),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JitTestOutcome {
    pub name: String,
    pub passed: bool,
    pub exit_code: i32,
    pub error: Option<String>,
}

pub struct Codegen<'ctx, 'a> {
    pub context: &'ctx Context,
    pub module: Module<'ctx>,
    pub builder: Builder<'ctx>,
    pub source: &'a str,
    pub variables: HashMap<String, PointerValue<'ctx>>,
    pub known_shapes: HashSet<String>,
    pub shape_field_indices: HashMap<String, usize>,
    pub debug_emitter: Option<DebugEmitter<'ctx>>,
}

pub struct MirCodegen<'ctx, 'a> {
    pub context: &'ctx Context,
    pub module: &'a Module<'ctx>,
    pub builder: &'a Builder<'ctx>,
    pub locals: HashMap<Local, PointerValue<'ctx>>,
    pub blocks: HashMap<BlockId, LlvmBasicBlock<'ctx>>,
    pub known_shapes: HashSet<String>,
    pub shape_field_indices: HashMap<String, usize>,
    pub debug_ctx: Option<(
        &'a debug_info::DebugEmitter<'ctx>,
        inkwell::debug_info::DISubprogram<'ctx>,
        u32,
        u32,
        &'a str,
    )>,
}

impl<'ctx, 'a> MirCodegen<'ctx, 'a> {
    pub fn new(
        context: &'ctx Context,
        module: &'a Module<'ctx>,
        builder: &'a Builder<'ctx>,
    ) -> Self {
        Self {
            context,
            module,
            builder,
            locals: HashMap::new(),
            blocks: HashMap::new(),
            known_shapes: HashSet::new(),
            shape_field_indices: HashMap::new(),
            debug_ctx: None,
        }
    }

    pub fn with_debug_context(
        mut self,
        dbg: &'a debug_info::DebugEmitter<'ctx>,
        subprogram: inkwell::debug_info::DISubprogram<'ctx>,
        base_line: u32,
        base_col: u32,
        source: &'a str,
    ) -> Self {
        self.debug_ctx = Some((dbg, subprogram, base_line, base_col, source));
        self
    }

    pub fn with_known_shapes(mut self, known_shapes: HashSet<String>) -> Self {
        self.known_shapes = known_shapes;
        self
    }

    pub fn with_shape_field_indices(mut self, shape_field_indices: HashMap<String, usize>) -> Self {
        self.shape_field_indices = shape_field_indices;
        self
    }

    pub fn gen_mir_body(&mut self, function: FunctionValue<'ctx>, body: &MirBody) -> Result<()> {
        // 1. Pre-create all LLVM basic blocks
        for node in body.blocks.node_indices() {
            let label = format!("bb{}", node.index());
            let bb = self.context.append_basic_block(function, &label);
            self.blocks.insert(node, bb);
        }

        // 2. Allocate all locals in the entry block
        let entry_bb = self.blocks[&body.entry];
        self.builder.position_at_end(entry_bb);
        for (i, local_data) in body.locals.iter().enumerate() {
            let ty = llvm_type_static(self.context, &local_data.ty)?;
            let ptr = self
                .builder
                .build_alloca(ty, &local_data.name)
                .expect("LLVM IR builder");
            self.locals.insert(Local(i), ptr);
        }

        // 2.1 Store function parameters into locals (first N locals)
        for (i, llvm_param) in function.get_param_iter().enumerate() {
            let ptr = *self
                .locals
                .get(&Local(i))
                .ok_or_else(|| anyhow!("missing local slot for parameter {}", i))?;
            self.builder
                .build_store(ptr, llvm_param)
                .expect("LLVM IR builder");
        }

        // 3. Lower each block (emit all Phis first at block top, wire incoming edges after all blocks)
        let mut block_exit_bb: HashMap<BlockId, inkwell::basic_block::BasicBlock<'ctx>> =
            HashMap::new();
        let mut pending_phis: Vec<(
            inkwell::values::PhiValue<'ctx>,
            Vec<(izel_mir::BlockId, Local)>,
        )> = Vec::new();
        for node in body.blocks.node_indices() {
            let bb = self.blocks[&node];
            self.builder.position_at_end(bb);
            let mir_bb = &body.blocks[node];

            let mut block_phi_stores: Vec<(Local, BasicValueEnum<'ctx>)> = Vec::new();
            for inst in &mir_bb.instructions {
                if let Instruction::Phi(local, entries) = inst {
                    if !entries.is_empty() {
                        let ty = self.local_ty(*local, body);
                        let phi = self
                            .builder
                            .build_phi(ty, "phi_tmp")
                            .expect("LLVM IR builder");
                        block_phi_stores.push((*local, phi.as_basic_value()));
                        pending_phis.push((phi, entries.clone()));
                    }
                }
            }
            for (local, val) in block_phi_stores {
                let ptr = self.locals[&local];
                self.builder.build_store(ptr, val).expect("LLVM IR builder");
            }

            let mut last_loc = None;
            for (inst_idx, inst) in mir_bb.instructions.iter().enumerate() {
                if matches!(inst, Instruction::Phi(_, _)) {
                    continue;
                }
                if let Some((dbg, subprogram, base_line, base_col, source)) = self.debug_ctx {
                    use inkwell::debug_info::AsDIScope;
                    let (line, col) = body
                        .instr_spans
                        .get(&(node, inst_idx))
                        .map(|&off| debug_info::DebugEmitter::line_col(source, off))
                        .unwrap_or((base_line, base_col));
                    last_loc = Some((line, col));
                    let loc = dbg.dibuilder.create_debug_location(
                        self.context,
                        line,
                        col,
                        subprogram.as_debug_info_scope(),
                        None,
                    );
                    self.builder.set_current_debug_location(loc);
                }
                self.gen_instruction(inst, body)?;
            }

            if let Some((dbg, subprogram, base_line, base_col, _source)) = self.debug_ctx {
                use inkwell::debug_info::AsDIScope;
                let (line, col) = last_loc.unwrap_or((base_line, base_col));
                let loc = dbg.dibuilder.create_debug_location(
                    self.context,
                    line,
                    col,
                    subprogram.as_debug_info_scope(),
                    None,
                );
                self.builder.set_current_debug_location(loc);
            }
            if let Some(term) = &mir_bb.terminator {
                self.gen_terminator(term, body)?;
            } else {
                self.builder.build_unreachable().expect("LLVM IR builder");
            }
            let exit_bb = self.builder.get_insert_block().expect("positioned above");
            block_exit_bb.insert(node, exit_bb);
        }

        if !pending_phis.is_empty() {
            let temp_builder = self.context.create_builder();
            for (phi, entries) in pending_phis {
                let phi_ty = phi.as_basic_value().get_type();
                let mut incoming_values = Vec::with_capacity(entries.len());
                for (pred, src_local) in &entries {
                    let pred_bb = block_exit_bb
                        .get(pred)
                        .copied()
                        .unwrap_or(self.blocks[pred]);
                    let term = pred_bb
                        .get_terminator()
                        .expect("all blocks terminated above");
                    temp_builder.position_before(&term);
                    let src_ptr = self.locals[src_local];
                    let src_ty = self.local_ty(*src_local, body);
                    let mut loaded = temp_builder
                        .build_load(src_ty, src_ptr, "phi_in")
                        .expect("LLVM IR builder");
                    if let (
                        BasicValueEnum::IntValue(iv),
                        inkwell::types::BasicTypeEnum::IntType(target_it),
                    ) = (loaded, phi_ty)
                    {
                        let src_bw = iv.get_type().get_bit_width();
                        let dst_bw = target_it.get_bit_width();
                        if src_bw < dst_bw {
                            loaded = if src_bw == 1 || Self::is_unsigned_local(*src_local, body) {
                                temp_builder
                                    .build_int_z_extend(iv, target_it, "phi_zext")
                                    .expect("LLVM IR builder")
                                    .into()
                            } else {
                                temp_builder
                                    .build_int_s_extend(iv, target_it, "phi_sext")
                                    .expect("LLVM IR builder")
                                    .into()
                            };
                        } else if src_bw > dst_bw {
                            loaded = temp_builder
                                .build_int_truncate(iv, target_it, "phi_trunc")
                                .expect("LLVM IR builder")
                                .into();
                        }
                    } else if let (
                        BasicValueEnum::IntValue(iv),
                        inkwell::types::BasicTypeEnum::PointerType(pt),
                    ) = (loaded, phi_ty)
                    {
                        loaded = temp_builder
                            .build_int_to_ptr(iv, pt, "phi_inttoptr")
                            .expect("LLVM IR builder")
                            .into();
                    } else if let (
                        BasicValueEnum::PointerValue(pv),
                        inkwell::types::BasicTypeEnum::IntType(it),
                    ) = (loaded, phi_ty)
                    {
                        loaded = temp_builder
                            .build_ptr_to_int(pv, it, "phi_ptrtoint")
                            .expect("LLVM IR builder")
                            .into();
                    }
                    if loaded.get_type() != phi_ty {
                        return Err(anyhow!(
                            "PHI incoming type mismatch: expected {:?}, got {:?}",
                            phi_ty,
                            loaded.get_type()
                        ));
                    }
                    incoming_values.push((loaded, pred_bb));
                }
                let incoming_refs = incoming_values
                    .iter()
                    .map(|(val, bb)| (val as &dyn BasicValue<'ctx>, *bb))
                    .collect::<Vec<_>>();
                phi.add_incoming(&incoming_refs);
            }
        }

        Ok(())
    }

    fn is_unsigned_local(loc: Local, body: &MirBody) -> bool {
        matches!(
            body.locals.get(loc.0).map(|ld| &ld.ty),
            Some(Type::Prim(
                PrimType::U8
                    | PrimType::U16
                    | PrimType::U32
                    | PrimType::U64
                    | PrimType::U128
                    | PrimType::Bool
            ))
        )
    }

    fn is_unsigned_operand(op: &Operand, body: &MirBody) -> bool {
        matches!(op, Operand::Copy(loc) | Operand::Move(loc) if Self::is_unsigned_local(*loc, body))
    }

    fn is_nonneg_int_const(op: &Operand) -> bool {
        matches!(op, Operand::Constant(izel_mir::Constant::Int(v)) if *v >= 0)
    }

    fn binary_operand_signedness(lhs: &Operand, rhs: &Operand, body: &MirBody) -> (bool, bool) {
        let lu = Self::is_unsigned_operand(lhs, body);
        let ru = Self::is_unsigned_operand(rhs, body);
        (
            lu || (ru && Self::is_nonneg_int_const(lhs)),
            ru || (lu && Self::is_nonneg_int_const(rhs)),
        )
    }

    fn is_unsigned_rvalue(rv: &Rvalue, body: &MirBody) -> bool {
        match rv {
            Rvalue::Use(op) => Self::is_unsigned_operand(op, body),
            Rvalue::Binary(BinOp::Shl | BinOp::Shr, l, _) => Self::is_unsigned_operand(l, body),
            Rvalue::Binary(_, l, r) => {
                let (lu, ru) = Self::binary_operand_signedness(l, r, body);
                lu && ru
            }
            Rvalue::Unary(izel_mir::UnOp::Neg, _) => false,
            Rvalue::Unary(izel_mir::UnOp::Not, op) => Self::is_unsigned_operand(op, body),
            Rvalue::Cast(_, target_ty) => matches!(
                target_ty,
                Type::Prim(
                    PrimType::U8
                        | PrimType::U16
                        | PrimType::U32
                        | PrimType::U64
                        | PrimType::U128
                        | PrimType::Bool
                )
            ),
            Rvalue::Ref(_, _) | Rvalue::Array(_) => false,
        }
    }

    fn gen_instruction(&mut self, inst: &Instruction, body: &MirBody) -> Result<()> {
        match inst {
            Instruction::Assign(local, rvalue) => {
                let mut val = self.gen_rvalue(rvalue, body)?;
                let dest_ty = self.local_ty(*local, body);
                if let (BasicValueEnum::IntValue(iv), inkwell::types::BasicTypeEnum::IntType(it)) =
                    (val, dest_ty)
                {
                    let src_bw = iv.get_type().get_bit_width();
                    let dst_bw = it.get_bit_width();
                    if src_bw < dst_bw {
                        val = if src_bw == 1 || Self::is_unsigned_rvalue(rvalue, body) {
                            self.builder
                                .build_int_z_extend(iv, it, "assign_zext")
                                .expect("LLVM IR builder")
                                .into()
                        } else {
                            self.builder
                                .build_int_s_extend(iv, it, "assign_sext")
                                .expect("LLVM IR builder")
                                .into()
                        };
                    } else if src_bw > dst_bw {
                        let allow_trunc = matches!(
                            rvalue,
                            Rvalue::Cast(_, _)
                                | Rvalue::Use(Operand::Constant(Constant::Int(_)))
                                | Rvalue::Unary(UnOp::Neg, Operand::Constant(Constant::Int(_)))
                        );
                        if !allow_trunc {
                            return Err(anyhow!(
                                "Implicit integer narrowing assignment requires explicit cast: {} -> {} bits",
                                src_bw,
                                dst_bw
                            ));
                        }
                        val = self
                            .builder
                            .build_int_truncate(iv, it, "assign_trunc")
                            .expect("LLVM IR builder")
                            .into();
                    }
                } else if let (
                    BasicValueEnum::FloatValue(fv),
                    inkwell::types::BasicTypeEnum::FloatType(ft),
                ) = (val, dest_ty)
                {
                    if fv.get_type() != ft {
                        val = if ft == self.context.f32_type() {
                            let allow_ftrunc = matches!(
                                rvalue,
                                Rvalue::Cast(_, _)
                                    | Rvalue::Use(Operand::Constant(Constant::Float(_)))
                                    | Rvalue::Unary(
                                        UnOp::Neg,
                                        Operand::Constant(Constant::Float(_))
                                    )
                            );
                            if !allow_ftrunc {
                                return Err(anyhow!(
                                    "Implicit float narrowing assignment requires explicit cast: f64 -> f32"
                                ));
                            }
                            self.builder
                                .build_float_trunc(fv, ft, "assign_ftrunc")
                                .expect("LLVM IR builder")
                                .into()
                        } else {
                            self.builder
                                .build_float_ext(fv, ft, "assign_fext")
                                .expect("LLVM IR builder")
                                .into()
                        };
                    }
                } else if let (
                    BasicValueEnum::IntValue(iv),
                    inkwell::types::BasicTypeEnum::FloatType(ft),
                ) = (val, dest_ty)
                {
                    val = if iv.get_type().get_bit_width() == 1
                        || Self::is_unsigned_rvalue(rvalue, body)
                    {
                        self.builder
                            .build_unsigned_int_to_float(iv, ft, "assign_uitofp")
                            .expect("LLVM IR builder")
                            .into()
                    } else {
                        self.builder
                            .build_signed_int_to_float(iv, ft, "assign_sitofp")
                            .expect("LLVM IR builder")
                            .into()
                    };
                } else if let (
                    BasicValueEnum::FloatValue(fv),
                    inkwell::types::BasicTypeEnum::IntType(it),
                ) = (val, dest_ty)
                {
                    val = if it.get_bit_width() == 1 {
                        self.builder
                            .build_float_compare(
                                inkwell::FloatPredicate::ONE,
                                fv,
                                fv.get_type().const_zero(),
                                "assign_ftobool",
                            )
                            .expect("LLVM IR builder")
                            .into()
                    } else if Self::is_unsigned_local(*local, body) {
                        self.builder
                            .build_float_to_unsigned_int(fv, it, "assign_fptoui")
                            .expect("LLVM IR builder")
                            .into()
                    } else {
                        self.builder
                            .build_float_to_signed_int(fv, it, "assign_fptosi")
                            .expect("LLVM IR builder")
                            .into()
                    };
                } else if let (
                    BasicValueEnum::PointerValue(pv),
                    inkwell::types::BasicTypeEnum::IntType(it),
                ) = (val, dest_ty)
                {
                    val = self
                        .builder
                        .build_ptr_to_int(pv, it, "assign_ptrtoint")
                        .expect("LLVM IR builder")
                        .into();
                } else if let (
                    BasicValueEnum::IntValue(iv),
                    inkwell::types::BasicTypeEnum::PointerType(pt),
                ) = (val, dest_ty)
                {
                    val = self
                        .builder
                        .build_int_to_ptr(iv, pt, "assign_inttoptr")
                        .expect("LLVM IR builder")
                        .into();
                } else if let (
                    inkwell::types::BasicTypeEnum::StructType(st),
                    izel_typeck::type_system::Type::Optional(_)
                    | izel_typeck::type_system::Type::Cascade(_),
                ) = (dest_ty, &body.locals[local.0].ty)
                {
                    if !matches!(val, BasicValueEnum::StructValue(_)) {
                        if matches!(rvalue, Rvalue::Use(Operand::Constant(Constant::Nil))) {
                            val = st.const_zero().into();
                        } else {
                            let mut payload = val;
                            if let (
                                Some(inkwell::types::BasicTypeEnum::IntType(ft)),
                                BasicValueEnum::IntValue(iv),
                            ) = (st.get_field_type_at_index(1), payload)
                            {
                                let sb = iv.get_type().get_bit_width();
                                let db = ft.get_bit_width();
                                let is_unsigned_payload =
                                    sb == 1 || Self::is_unsigned_rvalue(rvalue, body);
                                if sb < db {
                                    payload = if is_unsigned_payload {
                                        self.builder
                                            .build_int_z_extend(iv, ft, "opt_zext")
                                            .expect("LLVM IR builder")
                                            .into()
                                    } else {
                                        self.builder
                                            .build_int_s_extend(iv, ft, "opt_sext")
                                            .expect("LLVM IR builder")
                                            .into()
                                    };
                                } else if sb > db {
                                    return Err(anyhow!(
                                        "Optional payload integer narrowing requires explicit cast: {} -> {} bits",
                                        sb,
                                        db
                                    ));
                                }
                            }
                            if let (
                                Some(inkwell::types::BasicTypeEnum::FloatType(ft)),
                                BasicValueEnum::FloatValue(fv),
                            ) = (st.get_field_type_at_index(1), payload)
                            {
                                if fv.get_type() != ft && ft == self.context.f64_type() {
                                    payload = self
                                        .builder
                                        .build_float_ext(fv, ft, "opt_fext")
                                        .expect("LLVM IR builder")
                                        .into();
                                }
                            }
                            if st.get_field_type_at_index(1) == Some(payload.get_type()) {
                                let tagged = self
                                    .builder
                                    .build_insert_value(
                                        st.const_zero(),
                                        self.context.bool_type().const_int(1, false),
                                        0,
                                        "opt_some_tag",
                                    )
                                    .expect("LLVM IR builder");
                                val = self
                                    .builder
                                    .build_insert_value(tagged, payload, 1, "opt_some_val")
                                    .expect("LLVM IR builder")
                                    .into_struct_value()
                                    .into();
                            } else {
                                return Err(anyhow!(
                                    "Optional payload type mismatch: expected {:?}, got {:?}",
                                    st.get_field_type_at_index(1),
                                    payload.get_type()
                                ));
                            }
                        }
                    }
                }
                let ptr = self.locals[local];
                self.builder.build_store(ptr, val).expect("LLVM IR builder");
            }
            Instruction::Call(dest, name, args) => {
                if name == "__izel_auto_free" {
                    if let Some(arg) = args.first() {
                        let val = self.gen_operand(arg, body);
                        if val.is_pointer_value() {
                            let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
                            let free_fn = self.module.get_function("free").unwrap_or_else(|| {
                                let fn_ty =
                                    self.context.void_type().fn_type(&[ptr_ty.into()], false);
                                self.module.add_function("free", fn_ty, None)
                            });
                            self.builder
                                .build_call(free_fn, &[val.into()], "")
                                .expect("LLVM IR builder");
                        }
                    }
                    return Ok(());
                }
                if self.known_shapes.contains(name.as_str()) && !args.is_empty() {
                    if let Some(dest_local) = dest {
                        let ty = self.local_ty(*dest_local, body);
                        let ptr = self.locals[dest_local];
                        if let inkwell::types::BasicTypeEnum::IntType(it) = ty {
                            let i32_ty = self.context.i32_type();
                            let i64_ty = self.context.i64_type();
                            let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
                            let alloc_fn = self
                                .module
                                .get_function("izel_rt_shape_alloc")
                                .unwrap_or_else(|| {
                                    let fn_ty = i32_ty.fn_type(&[i32_ty.into()], false);
                                    self.module.add_function("izel_rt_shape_alloc", fn_ty, None)
                                });
                            let set_fn = self
                                .module
                                .get_function("izel_rt_shape_set")
                                .unwrap_or_else(|| {
                                    let fn_ty = self.context.void_type().fn_type(
                                        &[ptr_ty.into(), i32_ty.into(), i64_ty.into()],
                                        false,
                                    );
                                    self.module.add_function("izel_rt_shape_set", fn_ty, None)
                                });
                            let count_val = i32_ty.const_int(args.len() as u64, false);
                            let handle_val = self
                                .builder
                                .build_call(alloc_fn, &[count_val.into()], "shape_handle")
                                .expect("LLVM IR builder")
                                .try_as_basic_value()
                                .basic()
                                .expect("shape alloc returns i32")
                                .into_int_value();
                            let stored = if it.get_bit_width() == 32 {
                                handle_val
                            } else {
                                self.builder
                                    .build_int_s_extend(handle_val, it, "shape_h_ext")
                                    .expect("LLVM IR builder")
                            };
                            self.builder
                                .build_store(ptr, stored)
                                .expect("LLVM IR builder");
                            for (idx, arg) in args.iter().enumerate() {
                                let val = self.gen_operand(arg, body);
                                let is_unsigned = Self::is_unsigned_operand(arg, body);
                                let val_i64 = self.shape_field_to_i64(val, is_unsigned);
                                let idx_val = i32_ty.const_int(idx as u64, false);
                                self.builder
                                    .build_call(
                                        set_fn,
                                        &[ptr.into(), idx_val.into(), val_i64.into()],
                                        "",
                                    )
                                    .expect("LLVM IR builder");
                            }
                            return Ok(());
                        }
                        self.builder
                            .build_store(ptr, ty.const_zero())
                            .expect("LLVM IR builder");
                    }
                    return Ok(());
                }
                if name == "zone::allocator"
                    || name == "Witness::new"
                    || self.known_shapes.contains(name.as_str())
                {
                    if let Some(dest_local) = dest {
                        let ty = self.local_ty(*dest_local, body);
                        let ptr = self.locals[dest_local];
                        self.builder
                            .build_store(ptr, ty.const_zero())
                            .expect("LLVM IR builder");
                    }
                    return Ok(());
                }
                if args.len() == 1
                    && self.module.get_function(&format!("_iz_{}", name)).is_none()
                    && self.shape_field_indices.contains_key(name.as_str())
                {
                    let arg0 = self.gen_operand(&args[0], body);
                    if let BasicValueEnum::PointerValue(recv_ptr) = arg0 {
                        let field_idx = self.shape_field_indices[name.as_str()];
                        let i32_ty = self.context.i32_type();
                        let i64_ty = self.context.i64_type();
                        let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
                        let get_fn = self
                            .module
                            .get_function("izel_rt_shape_get")
                            .unwrap_or_else(|| {
                                let fn_ty = i64_ty.fn_type(&[ptr_ty.into(), i32_ty.into()], false);
                                self.module.add_function("izel_rt_shape_get", fn_ty, None)
                            });
                        let idx_val = i32_ty.const_int(field_idx as u64, false);
                        let raw = self
                            .builder
                            .build_call(get_fn, &[recv_ptr.into(), idx_val.into()], "shape_fld")
                            .expect("LLVM IR builder")
                            .try_as_basic_value()
                            .basic()
                            .expect("shape get returns i64")
                            .into_int_value();
                        if let Some(dest_local) = dest {
                            let dest_ty = self.local_ty(*dest_local, body);
                            let ptr = self.locals[dest_local];
                            if let inkwell::types::BasicTypeEnum::IntType(it) = dest_ty {
                                let bw = it.get_bit_width();
                                let cast = if bw == 64 {
                                    raw
                                } else if bw < 64 {
                                    self.builder
                                        .build_int_truncate(raw, it, "fld_trunc")
                                        .expect("LLVM IR builder")
                                } else if matches!(
                                    body.locals[dest_local.0].ty,
                                    Type::Prim(
                                        PrimType::U8
                                            | PrimType::U16
                                            | PrimType::U32
                                            | PrimType::U64
                                            | PrimType::U128
                                            | PrimType::Bool
                                    )
                                ) {
                                    self.builder
                                        .build_int_z_extend(raw, it, "fld_zext")
                                        .expect("LLVM IR builder")
                                } else {
                                    self.builder
                                        .build_int_s_extend(raw, it, "fld_sext")
                                        .expect("LLVM IR builder")
                                };
                                self.builder
                                    .build_store(ptr, cast)
                                    .expect("LLVM IR builder");
                            } else if let inkwell::types::BasicTypeEnum::PointerType(pt) = dest_ty {
                                let pval = self
                                    .builder
                                    .build_int_to_ptr(raw, pt, "fld_i64_ptr")
                                    .expect("LLVM IR builder");
                                self.builder
                                    .build_store(ptr, pval)
                                    .expect("LLVM IR builder");
                            } else {
                                let ft = dest_ty.into_float_type();
                                let fval = if ft == self.context.f32_type() {
                                    let bits32 = self
                                        .builder
                                        .build_int_truncate(raw, i32_ty, "fld_i64_i32")
                                        .expect("LLVM IR builder");
                                    self.builder
                                        .build_bit_cast(bits32, ft, "fld_i32_f32")
                                        .expect("LLVM IR builder")
                                } else {
                                    self.builder
                                        .build_bit_cast(raw, ft, "fld_i64_f64")
                                        .expect("LLVM IR builder")
                                };
                                self.builder
                                    .build_store(ptr, fval)
                                    .expect("LLVM IR builder");
                            }
                        }
                        return Ok(());
                    }
                }
                let gen_name = format!("_iz_{}", name);
                let mut llvm_args: Vec<BasicMetadataValueEnum<'ctx>> = Vec::new();
                for arg in args {
                    llvm_args.push(self.gen_operand(arg, body).into());
                }

                if matches!(name.as_str(), "<anon>" | "unknown") {
                    return Err(anyhow!(
                        "unresolved callee '{}' reached codegen (placeholder from earlier lowering)",
                        name
                    ));
                }

                let function = if let Some(existing) = self.module.get_function(&gen_name) {
                    existing
                } else if let Some(existing) = self.module.get_function(name) {
                    existing
                } else if let Some(existing) = name
                    .rsplit("::")
                    .next()
                    .filter(|short| *short != name)
                    .and_then(|short| {
                        self.module
                            .get_function(&format!("_iz_{}", short))
                            .or_else(|| self.module.get_function(short))
                    })
                {
                    existing
                } else {
                    let param_types: Vec<inkwell::types::BasicMetadataTypeEnum<'ctx>> = llvm_args
                        .iter()
                        .map(|a| self.metadata_val_to_type(a))
                        .collect();
                    let fn_type = if let Some(dest_local) = dest {
                        let ret_ty = self.local_ty(*dest_local, body);
                        ret_ty.fn_type(&param_types, false)
                    } else {
                        self.context.void_type().fn_type(&param_types, false)
                    };

                    self.module.add_function(&gen_name, fn_type, None)
                };

                if !function.get_type().is_var_arg() {
                    let param_types = function.get_type().get_param_types();
                    for ((arg, param_ty), mir_arg) in llvm_args
                        .iter_mut()
                        .zip(param_types.iter())
                        .zip(args.iter())
                    {
                        match (*arg, *param_ty) {
                            (
                                BasicMetadataValueEnum::PointerValue(pv),
                                inkwell::types::BasicMetadataTypeEnum::IntType(it),
                            ) => {
                                let cast = self
                                    .builder
                                    .build_ptr_to_int(pv, it, "arg_ptr_to_int")
                                    .expect("LLVM IR builder");
                                *arg = cast.into();
                            }
                            (
                                BasicMetadataValueEnum::IntValue(iv),
                                inkwell::types::BasicMetadataTypeEnum::IntType(it),
                            ) => {
                                let src_bw = iv.get_type().get_bit_width();
                                let dst_bw = it.get_bit_width();
                                if src_bw < dst_bw {
                                    let cast = if src_bw == 1
                                        || Self::is_unsigned_operand(mir_arg, body)
                                    {
                                        self.builder
                                            .build_int_z_extend(iv, it, "arg_zext")
                                            .expect("LLVM IR builder")
                                    } else {
                                        self.builder
                                            .build_int_s_extend(iv, it, "arg_sext")
                                            .expect("LLVM IR builder")
                                    };
                                    *arg = cast.into();
                                } else if src_bw > dst_bw {
                                    let cast = self
                                        .builder
                                        .build_int_truncate(iv, it, "arg_trunc")
                                        .expect("LLVM IR builder");
                                    *arg = cast.into();
                                }
                            }
                            _ => {}
                        }
                    }
                }

                let call = self
                    .builder
                    .build_call(function, &llvm_args, "call_tmp")
                    .expect("LLVM IR builder");
                if let Some((dest_local, val)) = dest.as_ref().and_then(|dest_local| {
                    call.try_as_basic_value()
                        .basic()
                        .map(|val| (*dest_local, val))
                }) {
                    let ptr = self.locals[&dest_local];
                    let dest_ty = self.local_ty(dest_local, body);
                    let coerced: BasicValueEnum<'ctx> = match (val, dest_ty) {
                        (
                            BasicValueEnum::IntValue(iv),
                            inkwell::types::BasicTypeEnum::IntType(it),
                        ) => {
                            let src_bw = iv.get_type().get_bit_width();
                            let dst_bw = it.get_bit_width();
                            if src_bw < dst_bw {
                                let is_u = src_bw == 1
                                    || matches!(
                                        body.locals[dest_local.0].ty,
                                        Type::Prim(
                                            PrimType::U8
                                                | PrimType::U16
                                                | PrimType::U32
                                                | PrimType::U64
                                                | PrimType::U128
                                                | PrimType::Bool
                                        )
                                    );
                                if is_u {
                                    self.builder
                                        .build_int_z_extend(iv, it, "ret_zext")
                                        .expect("LLVM IR builder")
                                        .into()
                                } else {
                                    self.builder
                                        .build_int_s_extend(iv, it, "ret_sext")
                                        .expect("LLVM IR builder")
                                        .into()
                                }
                            } else if src_bw > dst_bw {
                                self.builder
                                    .build_int_truncate(iv, it, "ret_trunc")
                                    .expect("LLVM IR builder")
                                    .into()
                            } else {
                                iv.into()
                            }
                        }
                        (
                            BasicValueEnum::PointerValue(pv),
                            inkwell::types::BasicTypeEnum::IntType(it),
                        ) => self
                            .builder
                            .build_ptr_to_int(pv, it, "ret_ptr_to_int")
                            .expect("LLVM IR builder")
                            .into(),
                        (
                            BasicValueEnum::IntValue(iv),
                            inkwell::types::BasicTypeEnum::PointerType(pt),
                        ) => self
                            .builder
                            .build_int_to_ptr(iv, pt, "ret_int_to_ptr")
                            .expect("LLVM IR builder")
                            .into(),
                        (
                            BasicValueEnum::FloatValue(fv),
                            inkwell::types::BasicTypeEnum::FloatType(ft),
                        ) if fv.get_type() != ft => {
                            if ft == self.context.f64_type() {
                                self.builder
                                    .build_float_ext(fv, ft, "ret_fpext")
                                    .expect("LLVM IR builder")
                                    .into()
                            } else {
                                self.builder
                                    .build_float_trunc(fv, ft, "ret_fptrunc")
                                    .expect("LLVM IR builder")
                                    .into()
                            }
                        }
                        _ => val,
                    };
                    self.builder
                        .build_store(ptr, coerced)
                        .expect("LLVM IR builder");
                }
            }
            Instruction::Phi(local, entries) => {
                if entries.is_empty() {
                    return Ok(());
                }

                let ty = self.local_ty(*local, body);
                let phi = self
                    .builder
                    .build_phi(ty, "phi_tmp")
                    .expect("LLVM IR builder");

                let mut incoming_values = Vec::new();
                let temp_builder = self.context.create_builder();

                for (pred, src_local) in entries {
                    let pred_bb = self.blocks[pred];
                    if let Some(term) = pred_bb.get_terminator() {
                        temp_builder.position_before(&term);
                    } else {
                        temp_builder.position_at_end(pred_bb);
                    }

                    let src_ptr = self.locals[src_local];
                    let src_ty = self.local_ty(*src_local, body);
                    let loaded = temp_builder
                        .build_load(src_ty, src_ptr, "phi_in")
                        .expect("LLVM IR builder");
                    incoming_values.push((loaded, pred_bb));
                }

                let incoming_refs = incoming_values
                    .iter()
                    .map(|(val, bb)| (val as &dyn BasicValue<'ctx>, *bb))
                    .collect::<Vec<_>>();
                phi.add_incoming(&incoming_refs);

                let ptr = self.locals[local];
                self.builder
                    .build_store(ptr, phi.as_basic_value())
                    .expect("LLVM IR builder");
            }
            Instruction::Assert(op, _msg) => {
                let cond_raw = match self.gen_operand(op, body) {
                    BasicValueEnum::IntValue(iv) => iv,
                    other => {
                        return Err(anyhow!(
                            "Assert condition must be an integer/bool, got {:?}",
                            other.get_type()
                        ));
                    }
                };
                let cond = if cond_raw.get_type().get_bit_width() == 1 {
                    cond_raw
                } else {
                    self.builder
                        .build_int_compare(
                            inkwell::IntPredicate::NE,
                            cond_raw,
                            cond_raw.get_type().const_zero(),
                            "assert_i1",
                        )
                        .expect("LLVM IR builder")
                };
                let current_fn = self
                    .builder
                    .get_insert_block()
                    .unwrap()
                    .get_parent()
                    .unwrap();
                let ok_bb = self.context.append_basic_block(current_fn, "assert_ok");
                let fail_bb = self.context.append_basic_block(current_fn, "assert_fail");

                self.builder
                    .build_conditional_branch(cond, ok_bb, fail_bb)
                    .expect("LLVM IR builder");

                // Fail block: trap deterministically before unreachable
                self.builder.position_at_end(fail_bb);
                let trap_fn = self.module.get_function("llvm.trap").unwrap_or_else(|| {
                    let fn_ty = self.context.void_type().fn_type(&[], false);
                    self.module.add_function("llvm.trap", fn_ty, None)
                });
                self.builder
                    .build_call(trap_fn, &[], "")
                    .expect("LLVM IR builder");
                self.builder.build_unreachable().expect("LLVM IR builder");

                // OK block: continue
                self.builder.position_at_end(ok_bb);
            }
            Instruction::ZoneEnter(name) | Instruction::ZoneExit(name) => {
                let fn_name = if matches!(inst, Instruction::ZoneEnter(_)) {
                    "_iz_zone_enter"
                } else {
                    "_iz_zone_exit"
                };
                let helper = if let Some(existing) = self.module.get_function(fn_name) {
                    existing
                } else {
                    let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
                    let fn_ty = self.context.void_type().fn_type(&[ptr_ty.into()], false);
                    self.module.add_function(fn_name, fn_ty, None)
                };
                let label = self
                    .builder
                    .build_global_string_ptr(name, "zone_name")
                    .expect("LLVM IR builder");
                self.builder
                    .build_call(helper, &[label.as_pointer_value().into()], "")
                    .expect("LLVM IR builder");
            }
            Instruction::StorageLive(local) | Instruction::StorageDead(local) => {
                let intrinsic_name = if matches!(inst, Instruction::StorageLive(_)) {
                    "llvm.lifetime.start.p0"
                } else {
                    "llvm.lifetime.end.p0"
                };
                let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
                let i64_ty = self.context.i64_type();
                let intrinsic = if let Some(existing) = self.module.get_function(intrinsic_name) {
                    existing
                } else {
                    let fn_ty = self
                        .context
                        .void_type()
                        .fn_type(&[i64_ty.into(), ptr_ty.into()], false);
                    self.module.add_function(intrinsic_name, fn_ty, None)
                };
                if let Some(&ptr) = self.locals.get(local) {
                    let size = i64_ty.const_all_ones();
                    self.builder
                        .build_call(intrinsic, &[size.into(), ptr.into()], "")
                        .expect("LLVM IR builder");
                }
            }
        }
        Ok(())
    }

    fn gen_terminator(&mut self, term: &Terminator, body: &MirBody) -> Result<()> {
        match term {
            Terminator::Return(op) => {
                let expected_ret = self
                    .builder
                    .get_insert_block()
                    .and_then(|bb| bb.get_parent())
                    .and_then(|f| f.get_type().get_return_type());
                if let Some(o) = op {
                    let val = self.gen_operand(o, body);
                    if let Some(expected_ty) = expected_ret {
                        if val.get_type() != expected_ty {
                            if let (
                                BasicValueEnum::IntValue(iv),
                                inkwell::types::BasicTypeEnum::IntType(it),
                            ) = (val, expected_ty)
                            {
                                let cast = if iv.get_type().get_bit_width() < it.get_bit_width() {
                                    if iv.get_type().get_bit_width() == 1
                                        || Self::is_unsigned_operand(o, body)
                                    {
                                        self.builder
                                            .build_int_z_extend(iv, it, "ret_ext")
                                            .expect("LLVM IR builder")
                                    } else {
                                        self.builder
                                            .build_int_s_extend(iv, it, "ret_ext")
                                            .expect("LLVM IR builder")
                                    }
                                } else {
                                    self.builder
                                        .build_int_truncate_or_bit_cast(iv, it, "ret_trunc")
                                        .expect("LLVM IR builder")
                                };
                                self.builder
                                    .build_return(Some(&cast))
                                    .expect("LLVM IR builder");
                            } else if let (
                                BasicValueEnum::FloatValue(fv),
                                inkwell::types::BasicTypeEnum::FloatType(ft),
                            ) = (val, expected_ty)
                            {
                                let cast = if ft == self.context.f32_type() {
                                    self.builder
                                        .build_float_trunc(fv, ft, "ret_ftrunc")
                                        .expect("LLVM IR builder")
                                } else {
                                    self.builder
                                        .build_float_ext(fv, ft, "ret_fext")
                                        .expect("LLVM IR builder")
                                };
                                self.builder
                                    .build_return(Some(&cast))
                                    .expect("LLVM IR builder");
                            } else {
                                let zero = expected_ty.const_zero();
                                self.builder
                                    .build_return(Some(&zero))
                                    .expect("LLVM IR builder");
                            }
                        } else {
                            self.builder
                                .build_return(Some(&val))
                                .expect("LLVM IR builder");
                        }
                    } else {
                        self.builder.build_return(None).expect("LLVM IR builder");
                    }
                } else if let Some(expected_ty) = expected_ret {
                    let zero = expected_ty.const_zero();
                    self.builder
                        .build_return(Some(&zero))
                        .expect("LLVM IR builder");
                } else {
                    self.builder.build_return(None).expect("LLVM IR builder");
                }
            }
            Terminator::Goto(target) => {
                self.builder
                    .build_unconditional_branch(self.blocks[target])
                    .expect("LLVM IR builder");
            }
            Terminator::SwitchInt(op, targets, default) => {
                let val = match self.gen_operand(op, body) {
                    BasicValueEnum::IntValue(iv) => iv,
                    other => {
                        return Err(anyhow!(
                            "SwitchInt scrutinee must be an integer/bool, got {:?}",
                            other.get_type()
                        ));
                    }
                };
                let int_ty = val.get_type();
                let bw = int_ty.get_bit_width();
                let is_wide = bw > 64;
                let is_unsigned = bw == 1 || Self::is_unsigned_operand(op, body);
                let max_val = if bw < 128 {
                    (1u128 << bw) - 1
                } else {
                    u128::MAX
                };
                let max_signed = if bw < 128 {
                    (1u128 << (bw - 1)) - 1
                } else {
                    i128::MAX as u128
                };
                let min_signed = if bw < 128 {
                    -(1i128 << (bw - 1))
                } else {
                    i128::MIN
                };
                let mut seen_keys = std::collections::HashSet::new();
                let cases: Vec<(IntValue<'ctx>, LlvmBasicBlock<'ctx>)> = targets
                    .iter()
                    .filter_map(|(k, v)| {
                        let norm_k = if is_unsigned {
                            if *k <= max_val {
                                *k
                            } else {
                                return None;
                            }
                        } else if *k <= max_signed {
                            *k
                        } else if (*k as i128) >= min_signed && (*k as i128) < 0 {
                            *k & max_val
                        } else {
                            return None;
                        };
                        if !seen_keys.insert(norm_k) {
                            return None;
                        }
                        let case_val = if is_wide {
                            let words = [norm_k as u64, (norm_k >> 64) as u64];
                            int_ty.const_int_arbitrary_precision(&words)
                        } else {
                            int_ty.const_int(norm_k as u64, false)
                        };
                        Some((case_val, self.blocks[v]))
                    })
                    .collect();
                self.builder
                    .build_switch(val, self.blocks[default], &cases)
                    .expect("LLVM IR builder");
            }
            Terminator::Abort => {
                self.builder.build_unreachable().expect("LLVM IR builder");
            }
        }
        Ok(())
    }

    fn gen_rvalue(&mut self, rvalue: &Rvalue, body: &MirBody) -> Result<BasicValueEnum<'ctx>> {
        match rvalue {
            Rvalue::Use(op) => Ok(self.gen_operand(op, body)),
            Rvalue::Binary(op, lhs, rhs) => {
                if matches!(op, BinOp::Eq | BinOp::Ne)
                    && (matches!(lhs, Operand::Constant(Constant::Nil))
                        || matches!(rhs, Operand::Constant(Constant::Nil)))
                {
                    let other = if matches!(lhs, Operand::Constant(Constant::Nil)) {
                        rhs
                    } else {
                        lhs
                    };
                    let nil_match = match other {
                        Operand::Constant(Constant::Nil) => Some(true),
                        Operand::Constant(_) => Some(false),
                        Operand::Copy(loc) | Operand::Move(loc) => {
                            let decl = &body.locals[loc.0];
                            if matches!(
                                decl.ty,
                                izel_typeck::type_system::Type::Optional(_)
                                    | izel_typeck::type_system::Type::Cascade(_)
                            ) {
                                // Invariant: llvm_type_static always lowers Type::Optional(_) to a tagged StructType.
                                let opt_val = self.gen_operand(other, body).into_struct_value();
                                let is_some = self
                                    .builder
                                    .build_extract_value(opt_val, 0, "opt_is_some")
                                    .expect("LLVM IR builder")
                                    .into_int_value();
                                let res = if matches!(op, BinOp::Eq) {
                                    self.builder
                                        .build_not(is_some, "opt_is_nil")
                                        .expect("LLVM IR builder")
                                } else {
                                    is_some
                                };
                                return Ok(res.into());
                            }
                            if matches!(decl.ty, izel_typeck::type_system::Type::Pointer(..)) {
                                let pv = self.gen_operand(other, body).into_pointer_value();
                                let res = if matches!(op, BinOp::Eq) {
                                    self.builder
                                        .build_is_null(pv, "ptr_is_nil")
                                        .expect("LLVM IR builder")
                                } else {
                                    self.builder
                                        .build_is_not_null(pv, "ptr_is_not_nil")
                                        .expect("LLVM IR builder")
                                };
                                return Ok(res.into());
                            }
                            match decl.ty {
                                izel_typeck::type_system::Type::Prim(
                                    izel_typeck::type_system::PrimType::Void
                                    | izel_typeck::type_system::PrimType::None,
                                ) => Some(true),
                                izel_typeck::type_system::Type::Prim(_) => Some(false),
                                _ => None,
                            }
                        }
                    };
                    if let Some(is_eq) = nil_match {
                        let result = if matches!(op, BinOp::Eq) {
                            is_eq
                        } else {
                            !is_eq
                        };
                        return Ok(self
                            .context
                            .bool_type()
                            .const_int(result as u64, false)
                            .into());
                    }
                }
                let l = self.gen_operand(lhs, body);
                let r = self.gen_operand(rhs, body);
                let (lhs_unsigned, rhs_unsigned) = match op {
                    BinOp::Shl | BinOp::Shr => (
                        Self::is_unsigned_operand(lhs, body),
                        Self::is_unsigned_operand(rhs, body),
                    ),
                    _ => Self::binary_operand_signedness(lhs, rhs, body),
                };
                self.gen_bin_op_with_sign(*op, l, r, lhs_unsigned, rhs_unsigned)
            }
            Rvalue::Unary(op, inner) => {
                let val = self.gen_operand(inner, body);
                self.gen_un_op(*op, val)
            }
            Rvalue::Cast(inner, target_ty) => {
                let val = self.gen_operand(inner, body);
                let Ok(dst_ty) = llvm_type_static(self.context, target_ty) else {
                    return Ok(val);
                };
                let src_unsigned = Self::is_unsigned_operand(inner, body);
                let dst_unsigned = matches!(
                    target_ty,
                    Type::Prim(
                        PrimType::U8
                            | PrimType::U16
                            | PrimType::U32
                            | PrimType::U64
                            | PrimType::U128
                            | PrimType::Bool
                    )
                );
                let casted = match (val, dst_ty) {
                    (BasicValueEnum::IntValue(iv), inkwell::types::BasicTypeEnum::IntType(it)) => {
                        let src_bw = iv.get_type().get_bit_width();
                        let dst_bw = it.get_bit_width();
                        if dst_bw == 1 && src_bw > 1 {
                            self.builder
                                .build_int_compare(
                                    IntPredicate::NE,
                                    iv,
                                    iv.get_type().const_zero(),
                                    "cast_itobool",
                                )
                                .expect("LLVM IR builder")
                                .into()
                        } else if src_bw < dst_bw {
                            if src_bw == 1 || src_unsigned {
                                self.builder
                                    .build_int_z_extend(iv, it, "cast_zext")
                                    .expect("LLVM IR builder")
                                    .into()
                            } else {
                                self.builder
                                    .build_int_s_extend(iv, it, "cast_sext")
                                    .expect("LLVM IR builder")
                                    .into()
                            }
                        } else if src_bw > dst_bw {
                            self.builder
                                .build_int_truncate(iv, it, "cast_trunc")
                                .expect("LLVM IR builder")
                                .into()
                        } else {
                            val
                        }
                    }
                    (
                        BasicValueEnum::FloatValue(fv),
                        inkwell::types::BasicTypeEnum::FloatType(ft),
                    ) if fv.get_type() != ft => {
                        if ft == self.context.f32_type() {
                            self.builder
                                .build_float_trunc(fv, ft, "cast_ftrunc")
                                .expect("LLVM IR builder")
                                .into()
                        } else {
                            self.builder
                                .build_float_ext(fv, ft, "cast_fext")
                                .expect("LLVM IR builder")
                                .into()
                        }
                    }
                    (
                        BasicValueEnum::IntValue(iv),
                        inkwell::types::BasicTypeEnum::FloatType(ft),
                    ) => {
                        if iv.get_type().get_bit_width() == 1 || src_unsigned {
                            self.builder
                                .build_unsigned_int_to_float(iv, ft, "cast_uitofp")
                                .expect("LLVM IR builder")
                                .into()
                        } else {
                            self.builder
                                .build_signed_int_to_float(iv, ft, "cast_sitofp")
                                .expect("LLVM IR builder")
                                .into()
                        }
                    }
                    (
                        BasicValueEnum::FloatValue(fv),
                        inkwell::types::BasicTypeEnum::IntType(it),
                    ) => {
                        if it.get_bit_width() == 1 {
                            self.builder
                                .build_float_compare(
                                    FloatPredicate::UNE,
                                    fv,
                                    fv.get_type().const_zero(),
                                    "cast_ftobool",
                                )
                                .expect("LLVM IR builder")
                                .into()
                        } else if dst_unsigned {
                            self.builder
                                .build_float_to_unsigned_int(fv, it, "cast_fptoui")
                                .expect("LLVM IR builder")
                                .into()
                        } else {
                            self.builder
                                .build_float_to_signed_int(fv, it, "cast_fptosi")
                                .expect("LLVM IR builder")
                                .into()
                        }
                    }
                    (
                        BasicValueEnum::PointerValue(pv),
                        inkwell::types::BasicTypeEnum::IntType(it),
                    ) => {
                        if it.get_bit_width() == 1 {
                            self.builder
                                .build_is_not_null(pv, "cast_ptrtobool")
                                .expect("LLVM IR builder")
                                .into()
                        } else {
                            self.builder
                                .build_ptr_to_int(pv, it, "cast_ptrtoint")
                                .expect("LLVM IR builder")
                                .into()
                        }
                    }
                    (
                        BasicValueEnum::IntValue(iv),
                        inkwell::types::BasicTypeEnum::PointerType(pt),
                    ) => self
                        .builder
                        .build_int_to_ptr(iv, pt, "cast_inttoptr")
                        .expect("LLVM IR builder")
                        .into(),
                    _ if val.get_type() == dst_ty => val,
                    _ => {
                        return Err(anyhow!(
                            "unsupported MIR cast from {:?} to {:?}",
                            val.get_type(),
                            target_ty
                        ));
                    }
                };
                Ok(casted)
            }
            Rvalue::Array(ops) => {
                let vals: Vec<BasicValueEnum<'ctx>> =
                    ops.iter().map(|op| self.gen_operand(op, body)).collect();
                let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::from(0));
                let i64_ty = self.context.i64_type();
                let slice_ty = self
                    .context
                    .struct_type(&[ptr_ty.into(), i64_ty.into()], false);
                if vals.is_empty() {
                    let dangling = self
                        .builder
                        .build_int_to_ptr(i64_ty.const_int(16, false), ptr_ty, "empty_slice_ptr")
                        .expect("LLVM IR builder");
                    let s0 = self
                        .builder
                        .build_insert_value(slice_ty.const_zero(), dangling, 0, "slice_ptr")
                        .expect("LLVM IR builder");
                    let s1 = self
                        .builder
                        .build_insert_value(s0, i64_ty.const_zero(), 1, "slice_len")
                        .expect("LLVM IR builder");
                    return Ok(s1.into_struct_value().into());
                }
                let elem_ty = vals[0].get_type();
                if vals.iter().any(|v| v.get_type() != elem_ty) {
                    return Err(anyhow::anyhow!("Rvalue::Array element type mismatch"));
                }
                let elem_size = elem_ty.size_of().expect("sized LLVM basic type");
                let count_val = i64_ty.const_int(vals.len() as u64, false);
                let cur_fn = self
                    .builder
                    .get_insert_block()
                    .expect("active basic block")
                    .get_parent()
                    .expect("parent function");
                let oom_bb = self.context.append_basic_block(cur_fn, "arr_oom");
                let alloc_bb = self.context.append_basic_block(cur_fn, "arr_alloc");
                let ok_bb = self.context.append_basic_block(cur_fn, "arr_ok");
                let umul_ovf_fn = self
                    .module
                    .get_function("llvm.umul.with.overflow.i64")
                    .unwrap_or_else(|| {
                        let ret_ty = self
                            .context
                            .struct_type(&[i64_ty.into(), self.context.bool_type().into()], false);
                        self.module.add_function(
                            "llvm.umul.with.overflow.i64",
                            ret_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
                            None,
                        )
                    });
                let mul_res = self
                    .builder
                    .build_call(
                        umul_ovf_fn,
                        &[elem_size.into(), count_val.into()],
                        "arr_mul",
                    )
                    .expect("LLVM IR builder")
                    .try_as_basic_value()
                    .basic()
                    .expect("umul returns struct")
                    .into_struct_value();
                let total_bytes = self
                    .builder
                    .build_extract_value(mul_res, 0, "arr_bytes")
                    .expect("LLVM IR builder")
                    .into_int_value();
                let mul_ovf = self
                    .builder
                    .build_extract_value(mul_res, 1, "arr_mul_ovf")
                    .expect("LLVM IR builder")
                    .into_int_value();
                self.builder
                    .build_conditional_branch(mul_ovf, oom_bb, alloc_bb)
                    .expect("LLVM IR builder");
                self.builder.position_at_end(alloc_bb);
                let is_zero = self
                    .builder
                    .build_int_compare(
                        inkwell::IntPredicate::EQ,
                        total_bytes,
                        i64_ty.const_zero(),
                        "arr_zero_bytes",
                    )
                    .expect("LLVM IR builder");
                let alloc_bytes = self
                    .builder
                    .build_select(
                        is_zero,
                        i64_ty.const_int(1, false),
                        total_bytes,
                        "arr_alloc_bytes",
                    )
                    .expect("LLVM IR builder")
                    .into_int_value();
                let malloc = self.module.get_function("malloc").unwrap_or_else(|| {
                    self.module.add_function(
                        "malloc",
                        ptr_ty.fn_type(&[i64_ty.into()], false),
                        None,
                    )
                });
                let buf_ptr = self
                    .builder
                    .build_call(malloc, &[alloc_bytes.into()], "arr_buf")
                    .expect("LLVM IR builder")
                    .try_as_basic_value()
                    .basic()
                    .expect("malloc returns ptr")
                    .into_pointer_value();
                let is_null = self
                    .builder
                    .build_is_null(buf_ptr, "arr_is_null")
                    .expect("LLVM IR builder");
                self.builder
                    .build_conditional_branch(is_null, oom_bb, ok_bb)
                    .expect("LLVM IR builder");
                self.builder.position_at_end(oom_bb);
                let trap_fn = self.module.get_function("llvm.trap").unwrap_or_else(|| {
                    let void_ty = self.context.void_type();
                    self.module
                        .add_function("llvm.trap", void_ty.fn_type(&[], false), None)
                });
                self.builder
                    .build_call(trap_fn, &[], "")
                    .expect("LLVM IR builder");
                self.builder.build_unreachable().expect("LLVM IR builder");
                self.builder.position_at_end(ok_bb);
                for (i, v) in vals.iter().enumerate() {
                    let idx = [i64_ty.const_int(i as u64, false)];
                    let elem_ptr = unsafe {
                        self.builder
                            .build_in_bounds_gep(elem_ty, buf_ptr, &idx, "arr_elem_ptr")
                            .expect("LLVM IR builder")
                    };
                    self.builder
                        .build_store(elem_ptr, *v)
                        .expect("LLVM IR builder");
                }
                let s0 = self
                    .builder
                    .build_insert_value(slice_ty.const_zero(), buf_ptr, 0, "slice_ptr")
                    .expect("LLVM IR builder");
                let s1 = self
                    .builder
                    .build_insert_value(s0, count_val, 1, "slice_len")
                    .expect("LLVM IR builder");
                Ok(s1.into_struct_value().into())
            }
            Rvalue::Ref(local, _is_mut) => Ok(self.locals[local].as_basic_value_enum()),
        }
    }

    fn shape_field_to_i64(&self, val: BasicValueEnum<'ctx>, is_unsigned: bool) -> IntValue<'ctx> {
        let i32_ty = self.context.i32_type();
        let i64_ty = self.context.i64_type();
        match val {
            BasicValueEnum::IntValue(iv) => {
                let bw = iv.get_type().get_bit_width();
                if bw == 64 {
                    iv
                } else if bw > 64 {
                    self.builder
                        .build_int_truncate(iv, i64_ty, "fld_trunc")
                        .expect("LLVM IR builder")
                } else if bw == 1 || is_unsigned {
                    self.builder
                        .build_int_z_extend(iv, i64_ty, "fld_zext")
                        .expect("LLVM IR builder")
                } else {
                    self.builder
                        .build_int_s_extend(iv, i64_ty, "fld_ext")
                        .expect("LLVM IR builder")
                }
            }
            BasicValueEnum::PointerValue(pv) => self
                .builder
                .build_ptr_to_int(pv, i64_ty, "fld_ptr_i64")
                .expect("LLVM IR builder"),
            BasicValueEnum::FloatValue(fv) => {
                if fv.get_type() == self.context.f32_type() {
                    let bits32 = self
                        .builder
                        .build_bit_cast(fv, i32_ty, "fld_f32_i32")
                        .expect("LLVM IR builder")
                        .into_int_value();
                    self.builder
                        .build_int_z_extend(bits32, i64_ty, "fld_f32_i64")
                        .expect("LLVM IR builder")
                } else {
                    self.builder
                        .build_bit_cast(fv, i64_ty, "fld_f64_i64")
                        .expect("LLVM IR builder")
                        .into_int_value()
                }
            }
            _ => i64_ty.const_zero(),
        }
    }

    fn metadata_val_to_type(
        &self,
        val: &BasicMetadataValueEnum<'ctx>,
    ) -> inkwell::types::BasicMetadataTypeEnum<'ctx> {
        match val {
            BasicMetadataValueEnum::IntValue(v) => v.get_type().into(),
            BasicMetadataValueEnum::FloatValue(v) => v.get_type().into(),
            BasicMetadataValueEnum::PointerValue(v) => v.get_type().into(),
            BasicMetadataValueEnum::ArrayValue(v) => v.get_type().into(),
            BasicMetadataValueEnum::StructValue(v) => v.get_type().into(),
            BasicMetadataValueEnum::VectorValue(v) => v.get_type().into(),
            _ => self.context.i64_type().into(),
        }
    }

    fn local_ty(&self, local: Local, body: &MirBody) -> inkwell::types::BasicTypeEnum<'ctx> {
        llvm_type_static(self.context, &body.locals[local.0].ty)
            .expect("validated non-void local type")
    }

    fn gen_operand(&mut self, op: &Operand, body: &MirBody) -> BasicValueEnum<'ctx> {
        match op {
            Operand::Copy(l) | Operand::Move(l) => {
                let ptr = self.locals[l];
                let ty = self.local_ty(*l, body);
                self.builder
                    .build_load(ty, ptr, "load_tmp")
                    .expect("LLVM IR builder")
            }
            Operand::Constant(c) => match c {
                Constant::Int(i) => {
                    if *i > i64::MAX as i128 || *i < i64::MIN as i128 {
                        let bits = *i as u128;
                        let words = [bits as u64, (bits >> 64) as u64];
                        self.context
                            .i128_type()
                            .const_int_arbitrary_precision(&words)
                            .into()
                    } else if *i > i32::MAX as i128 || *i < i32::MIN as i128 {
                        self.context.i64_type().const_int(*i as u64, true).into()
                    } else {
                        self.context.i32_type().const_int(*i as u64, true).into()
                    }
                }
                Constant::Float(f) => self.context.f64_type().const_float(*f).into(),
                Constant::Bool(b) => self.context.bool_type().const_int(*b as u64, false).into(),
                Constant::Str(s) => {
                    let literal = decode_izel_string_literal(s);
                    let global = self
                        .builder
                        .build_global_string_ptr(&literal, "str_const")
                        .expect("LLVM IR builder");
                    global.as_pointer_value().into()
                }
                Constant::Nil => self.context.i64_type().const_zero().into(),
                Constant::Bytes(bytes) => {
                    let const_arr = self.context.const_string(bytes, true);
                    let global =
                        self.module
                            .add_global(const_arr.get_type(), None, "byte_str_const");
                    global.set_constant(true);
                    global.set_initializer(&const_arr);
                    global.as_pointer_value().into()
                }
            },
        }
    }

    #[allow(dead_code)]
    fn gen_bin_op(
        &mut self,
        op: BinOp,
        lhs: BasicValueEnum<'ctx>,
        rhs: BasicValueEnum<'ctx>,
    ) -> Result<BasicValueEnum<'ctx>> {
        self.gen_bin_op_with_sign(op, lhs, rhs, false, false)
    }

    fn gen_bin_op_with_sign(
        &mut self,
        op: BinOp,
        lhs: BasicValueEnum<'ctx>,
        rhs: BasicValueEnum<'ctx>,
        lhs_unsigned: bool,
        rhs_unsigned: bool,
    ) -> Result<BasicValueEnum<'ctx>> {
        if let Some(target_ft) = match (lhs, rhs) {
            (BasicValueEnum::FloatValue(lf), _) if lf.get_type() == self.context.f64_type() => {
                Some(self.context.f64_type())
            }
            (_, BasicValueEnum::FloatValue(rf)) if rf.get_type() == self.context.f64_type() => {
                Some(self.context.f64_type())
            }
            (BasicValueEnum::FloatValue(lf), _) => Some(lf.get_type()),
            (_, BasicValueEnum::FloatValue(rf)) => Some(rf.get_type()),
            _ => None,
        } {
            let l = if lhs.is_float_value() {
                let lf = lhs.into_float_value();
                if lf.get_type() != target_ft {
                    self.builder
                        .build_float_ext(lf, target_ft, "lhs_fpext")
                        .expect("LLVM IR builder")
                } else {
                    lf
                }
            } else if !lhs.is_int_value() {
                return Err(anyhow!(
                    "unsupported non-numeric operand in float binary op"
                ));
            } else {
                let li = lhs.into_int_value();
                if lhs_unsigned || li.get_type().get_bit_width() == 1 {
                    self.builder
                        .build_unsigned_int_to_float(li, target_ft, "lhs_uitofp")
                        .expect("LLVM IR builder")
                } else {
                    self.builder
                        .build_signed_int_to_float(li, target_ft, "lhs_sitofp")
                        .expect("LLVM IR builder")
                }
            };
            let r = if rhs.is_float_value() {
                let rf = rhs.into_float_value();
                if rf.get_type() != target_ft {
                    self.builder
                        .build_float_ext(rf, target_ft, "rhs_fpext")
                        .expect("LLVM IR builder")
                } else {
                    rf
                }
            } else if !rhs.is_int_value() {
                return Err(anyhow!(
                    "unsupported non-numeric operand in float binary op"
                ));
            } else {
                let ri = rhs.into_int_value();
                if rhs_unsigned || ri.get_type().get_bit_width() == 1 {
                    self.builder
                        .build_unsigned_int_to_float(ri, target_ft, "rhs_uitofp")
                        .expect("LLVM IR builder")
                } else {
                    self.builder
                        .build_signed_int_to_float(ri, target_ft, "rhs_sitofp")
                        .expect("LLVM IR builder")
                }
            };
            return match op {
                BinOp::Add => Ok(self
                    .builder
                    .build_float_add(l, r, "fadd_tmp")
                    .expect("LLVM IR builder")
                    .into()),
                BinOp::Sub => Ok(self
                    .builder
                    .build_float_sub(l, r, "fsub_tmp")
                    .expect("LLVM IR builder")
                    .into()),
                BinOp::Mul => Ok(self
                    .builder
                    .build_float_mul(l, r, "fmul_tmp")
                    .expect("LLVM IR builder")
                    .into()),
                BinOp::Div => Ok(self
                    .builder
                    .build_float_div(l, r, "fdiv_tmp")
                    .expect("LLVM IR builder")
                    .into()),
                BinOp::Rem => Ok(self
                    .builder
                    .build_float_rem(l, r, "frem_tmp")
                    .expect("LLVM IR builder")
                    .into()),
                BinOp::Eq => Ok(self
                    .builder
                    .build_float_compare(FloatPredicate::OEQ, l, r, "feq_tmp")
                    .expect("LLVM IR builder")
                    .into()),
                BinOp::Ne => Ok(self
                    .builder
                    .build_float_compare(FloatPredicate::UNE, l, r, "fne_tmp")
                    .expect("LLVM IR builder")
                    .into()),
                BinOp::Lt => Ok(self
                    .builder
                    .build_float_compare(FloatPredicate::OLT, l, r, "flt_tmp")
                    .expect("LLVM IR builder")
                    .into()),
                BinOp::Le => Ok(self
                    .builder
                    .build_float_compare(FloatPredicate::OLE, l, r, "fle_tmp")
                    .expect("LLVM IR builder")
                    .into()),
                BinOp::Gt => Ok(self
                    .builder
                    .build_float_compare(FloatPredicate::OGT, l, r, "fgt_tmp")
                    .expect("LLVM IR builder")
                    .into()),
                BinOp::Ge => Ok(self
                    .builder
                    .build_float_compare(FloatPredicate::OGE, l, r, "fge_tmp")
                    .expect("LLVM IR builder")
                    .into()),
                BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr => Err(
                    anyhow!("Bitwise operator {:?} is not supported on floats", op),
                ),
            };
        }

        let i64_ty = self.context.i64_type();
        let mut l = match lhs {
            BasicValueEnum::IntValue(iv) => iv,
            BasicValueEnum::PointerValue(pv) => self
                .builder
                .build_ptr_to_int(pv, i64_ty, "lhs_ptr_i64")
                .expect("LLVM IR builder"),
            other => {
                return Err(anyhow!(
                    "Unsupported LHS operand type {:?} for binary op {:?}",
                    other.get_type(),
                    op
                ));
            }
        };
        let mut r = match rhs {
            BasicValueEnum::IntValue(iv) => iv,
            BasicValueEnum::PointerValue(pv) => self
                .builder
                .build_ptr_to_int(pv, i64_ty, "rhs_ptr_i64")
                .expect("LLVM IR builder"),
            other => {
                return Err(anyhow!(
                    "Unsupported RHS operand type {:?} for binary op {:?}",
                    other.get_type(),
                    op
                ));
            }
        };
        let lbw = l.get_type().get_bit_width();
        let rbw = r.get_type().get_bit_width();
        let mut shift_oob = None;
        let mut const_shift_oob = false;
        if matches!(op, BinOp::Shl | BinOp::Shr) {
            if let Some(c) = r.get_zero_extended_constant() {
                if c >= u64::from(lbw) {
                    const_shift_oob = true;
                } else {
                    r = l.get_type().const_int(c, false);
                }
            } else {
                let oob = if rbw > lbw {
                    let max_shift = r.get_type().const_int(lbw as u64, false);
                    let oob = self
                        .builder
                        .build_int_compare(IntPredicate::UGE, r, max_shift, "shift_oob")
                        .expect("LLVM IR builder");
                    r = self
                        .builder
                        .build_int_truncate(r, l.get_type(), "rhs_trunc")
                        .expect("LLVM IR builder");
                    oob
                } else {
                    if rbw < lbw {
                        r = if rhs_unsigned || rbw == 1 {
                            self.builder
                                .build_int_z_extend(r, l.get_type(), "rhs_zext")
                                .expect("LLVM IR builder")
                        } else {
                            self.builder
                                .build_int_s_extend(r, l.get_type(), "rhs_sext")
                                .expect("LLVM IR builder")
                        };
                    }
                    let max_shift = l.get_type().const_int(lbw as u64, false);
                    self.builder
                        .build_int_compare(IntPredicate::UGE, r, max_shift, "shift_oob")
                        .expect("LLVM IR builder")
                };
                r = self
                    .builder
                    .build_select(oob, l.get_type().const_zero(), r, "safe_shift_amt")
                    .expect("LLVM IR builder")
                    .into_int_value();
                shift_oob = Some(oob);
            }
        } else if lbw < rbw {
            l = if lhs_unsigned || lbw == 1 {
                self.builder
                    .build_int_z_extend(l, r.get_type(), "lhs_zext")
                    .expect("LLVM IR builder")
            } else {
                self.builder
                    .build_int_s_extend(l, r.get_type(), "lhs_sext")
                    .expect("LLVM IR builder")
            };
        } else if rbw < lbw {
            r = if rhs_unsigned || rbw == 1 {
                self.builder
                    .build_int_z_extend(r, l.get_type(), "rhs_zext")
                    .expect("LLVM IR builder")
            } else {
                self.builder
                    .build_int_s_extend(r, l.get_type(), "rhs_sext")
                    .expect("LLVM IR builder")
            };
        }
        let is_unsigned = lhs_unsigned && rhs_unsigned;
        match op {
            BinOp::Add => Ok(self
                .builder
                .build_int_add(l, r, "add_tmp")
                .expect("LLVM IR builder")
                .into()),
            BinOp::Sub => Ok(self
                .builder
                .build_int_sub(l, r, "sub_tmp")
                .expect("LLVM IR builder")
                .into()),
            BinOp::Mul => Ok(self
                .builder
                .build_int_mul(l, r, "mul_tmp")
                .expect("LLVM IR builder")
                .into()),
            BinOp::Div | BinOp::Rem => {
                let both_unsigned = lhs_unsigned && rhs_unsigned;
                let int_ty = l.get_type();
                if let Some(const_r) = r.get_sign_extended_constant() {
                    if const_r != 0 && (both_unsigned || const_r != -1) {
                        let raw = if op == BinOp::Div {
                            if both_unsigned {
                                self.builder
                                    .build_int_unsigned_div(l, r, "udiv_tmp")
                                    .expect("LLVM IR builder")
                            } else {
                                self.builder
                                    .build_int_signed_div(l, r, "div_tmp")
                                    .expect("LLVM IR builder")
                            }
                        } else if both_unsigned {
                            self.builder
                                .build_int_unsigned_rem(l, r, "urem_tmp")
                                .expect("LLVM IR builder")
                        } else {
                            self.builder
                                .build_int_signed_rem(l, r, "rem_tmp")
                                .expect("LLVM IR builder")
                        };
                        return Ok(raw.into());
                    }
                }
                let zero = int_ty.const_zero();
                let one = int_ty.const_int(1, false);
                let is_zero = self
                    .builder
                    .build_int_compare(IntPredicate::EQ, r, zero, "div_zero")
                    .expect("LLVM IR builder");
                let bad = if both_unsigned {
                    is_zero
                } else {
                    let bw = int_ty.get_bit_width();
                    let min_val = if bw > 64 {
                        let words = bw.div_ceil(64) as usize;
                        let mut arr = vec![0u64; words];
                        arr[words - 1] = 1u64 << ((bw - 1) % 64);
                        int_ty.const_int_arbitrary_precision(&arr)
                    } else {
                        int_ty.const_int(1u64 << (bw - 1), false)
                    };
                    let neg_one = int_ty.const_all_ones();
                    let is_min = self
                        .builder
                        .build_int_compare(IntPredicate::EQ, l, min_val, "div_min")
                        .expect("LLVM IR builder");
                    let is_neg_one = self
                        .builder
                        .build_int_compare(IntPredicate::EQ, r, neg_one, "div_neg1")
                        .expect("LLVM IR builder");
                    let is_overflow = self
                        .builder
                        .build_and(is_min, is_neg_one, "div_ovf")
                        .expect("LLVM IR builder");
                    self.builder
                        .build_or(is_zero, is_overflow, "div_bad")
                        .expect("LLVM IR builder")
                };
                let safe_r = self
                    .builder
                    .build_select(bad, one, r, "safe_div_rhs")
                    .expect("LLVM IR builder")
                    .into_int_value();
                let raw = if op == BinOp::Div {
                    if both_unsigned {
                        self.builder
                            .build_int_unsigned_div(l, safe_r, "udiv_tmp")
                            .expect("LLVM IR builder")
                    } else {
                        self.builder
                            .build_int_signed_div(l, safe_r, "div_tmp")
                            .expect("LLVM IR builder")
                    }
                } else if both_unsigned {
                    self.builder
                        .build_int_unsigned_rem(l, safe_r, "urem_tmp")
                        .expect("LLVM IR builder")
                } else {
                    self.builder
                        .build_int_signed_rem(l, safe_r, "rem_tmp")
                        .expect("LLVM IR builder")
                };
                Ok(self
                    .builder
                    .build_select(bad, zero, raw, "div_rem_safe")
                    .expect("LLVM IR builder"))
            }
            BinOp::BitAnd => Ok(self
                .builder
                .build_and(l, r, "and_tmp")
                .expect("LLVM IR builder")
                .into()),
            BinOp::BitOr => Ok(self
                .builder
                .build_or(l, r, "or_tmp")
                .expect("LLVM IR builder")
                .into()),
            BinOp::BitXor => Ok(self
                .builder
                .build_xor(l, r, "xor_tmp")
                .expect("LLVM IR builder")
                .into()),
            BinOp::Shl => {
                if const_shift_oob {
                    return Ok(l.get_type().const_zero().into());
                }
                let shifted = self
                    .builder
                    .build_left_shift(l, r, "shl_tmp")
                    .expect("LLVM IR builder");
                if let Some(oob) = shift_oob {
                    Ok(self
                        .builder
                        .build_select(oob, l.get_type().const_zero(), shifted, "shl_safe")
                        .expect("LLVM IR builder"))
                } else {
                    Ok(shifted.into())
                }
            }
            BinOp::Shr => {
                let sign_fill = || {
                    if lhs_unsigned {
                        l.get_type().const_zero()
                    } else {
                        let sign_shift = l
                            .get_type()
                            .const_int(u64::from(l.get_type().get_bit_width() - 1), false);
                        self.builder
                            .build_right_shift(l, sign_shift, true, "shr_sign_fill")
                            .expect("LLVM IR builder")
                    }
                };
                if const_shift_oob {
                    return Ok(sign_fill().into());
                }
                let shifted = self
                    .builder
                    .build_right_shift(l, r, !lhs_unsigned, "shr_tmp")
                    .expect("LLVM IR builder");
                if let Some(oob) = shift_oob {
                    let oob_val = sign_fill();
                    Ok(self
                        .builder
                        .build_select(oob, oob_val, shifted, "shr_safe")
                        .expect("LLVM IR builder"))
                } else {
                    Ok(shifted.into())
                }
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let cmp = if lhs_unsigned != rhs_unsigned {
                    let signed_val = if lhs_unsigned { r } else { l };
                    let s_neg = self
                        .builder
                        .build_int_compare(
                            IntPredicate::SLT,
                            signed_val,
                            signed_val.get_type().const_zero(),
                            "mixed_s_neg",
                        )
                        .expect("LLVM IR builder");
                    let (u_pred, neg_res) = match op {
                        BinOp::Eq => (IntPredicate::EQ, false),
                        BinOp::Ne => (IntPredicate::NE, true),
                        BinOp::Lt => (IntPredicate::ULT, !lhs_unsigned),
                        BinOp::Le => (IntPredicate::ULE, !lhs_unsigned),
                        BinOp::Gt => (IntPredicate::UGT, lhs_unsigned),
                        _ => (IntPredicate::UGE, lhs_unsigned),
                    };
                    let u_cmp = self
                        .builder
                        .build_int_compare(u_pred, l, r, "mixed_ucmp")
                        .expect("LLVM IR builder");
                    let neg_const = self
                        .context
                        .bool_type()
                        .const_int(u64::from(neg_res), false);
                    self.builder
                        .build_select(s_neg, neg_const, u_cmp, "mixed_cmp")
                        .expect("LLVM IR builder")
                        .into_int_value()
                } else {
                    let pred = match op {
                        BinOp::Eq => IntPredicate::EQ,
                        BinOp::Ne => IntPredicate::NE,
                        BinOp::Lt if is_unsigned => IntPredicate::ULT,
                        BinOp::Lt => IntPredicate::SLT,
                        BinOp::Le if is_unsigned => IntPredicate::ULE,
                        BinOp::Le => IntPredicate::SLE,
                        BinOp::Gt if is_unsigned => IntPredicate::UGT,
                        BinOp::Gt => IntPredicate::SGT,
                        _ if is_unsigned => IntPredicate::UGE,
                        _ => IntPredicate::SGE,
                    };
                    self.builder
                        .build_int_compare(pred, l, r, "cmp_tmp")
                        .expect("LLVM IR builder")
                };
                Ok(cmp.into())
            }
        }
    }

    fn gen_un_op(&mut self, op: UnOp, val: BasicValueEnum<'ctx>) -> Result<BasicValueEnum<'ctx>> {
        if val.is_float_value() {
            let v = val.into_float_value();
            return match op {
                UnOp::Neg => Ok(self
                    .builder
                    .build_float_neg(v, "fneg_tmp")
                    .expect("LLVM IR builder")
                    .into()),
                UnOp::Not => Err(anyhow!("cannot apply logical not to float value")),
            };
        }

        if !val.is_int_value() {
            return Err(anyhow!(
                "cannot apply unary operator {:?} to non-integer value",
                op
            ));
        }

        let v = val.into_int_value();
        match op {
            UnOp::Not => Ok(self
                .builder
                .build_not(v, "not_tmp")
                .expect("LLVM IR builder")
                .into()),
            UnOp::Neg => Ok(self
                .builder
                .build_int_neg(v, "neg_tmp")
                .expect("LLVM IR builder")
                .into()),
        }
    }
}

fn decode_izel_string_literal(raw: &str) -> String {
    if raw.len() >= 2 && raw.starts_with('`') && raw.ends_with('`') {
        return raw[1..raw.len() - 1].to_string();
    }
    let inner = if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        &raw[1..raw.len() - 1]
    } else {
        raw
    };

    let mut out = String::new();
    let mut chars = inner.chars().peekable();

    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }

        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('0') => out.push('\0'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some('\'') => out.push('\''),
            Some('x') => {
                let mut hex = String::new();
                for _ in 0..2 {
                    if let Some(peek) = chars.peek() {
                        if peek.is_ascii_hexdigit() {
                            hex.push(*peek);
                            let _ = chars.next();
                        } else {
                            break;
                        }
                    }
                }

                if let Ok(value) = u8::from_str_radix(&hex, 16) {
                    out.push(value as char);
                } else {
                    out.push('x');
                    out.push_str(&hex);
                }
            }
            Some('u') => {
                if chars.peek() == Some(&'{') {
                    let _ = chars.next();
                    let mut hex = String::new();
                    for ch in chars.by_ref() {
                        if ch == '}' {
                            break;
                        }
                        if ch != '_' {
                            hex.push(ch);
                        }
                    }

                    if let Ok(value) = u32::from_str_radix(&hex, 16) {
                        if let Some(unicode) = char::from_u32(value) {
                            out.push(unicode);
                            continue;
                        }
                    }
                }
                out.push('u');
            }
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }

    out
}

pub fn llvm_type_static<'ctx>(
    context: &'ctx Context,
    ty: &Type,
) -> Result<inkwell::types::BasicTypeEnum<'ctx>> {
    match ty {
        Type::Prim(p) => match p {
            PrimType::I8 | PrimType::U8 => Ok(context.i8_type().into()),
            PrimType::I16 | PrimType::U16 => Ok(context.i16_type().into()),
            PrimType::I32 | PrimType::U32 => Ok(context.i32_type().into()),
            PrimType::I64 | PrimType::U64 => Ok(context.i64_type().into()),
            PrimType::I128 | PrimType::U128 => Ok(context.i128_type().into()),
            PrimType::F32 => Ok(context.f32_type().into()),
            PrimType::F64 => Ok(context.f64_type().into()),
            PrimType::Bool => Ok(context.bool_type().into()),
            PrimType::Str => Ok(context.ptr_type(inkwell::AddressSpace::from(0)).into()),
            PrimType::Void => Err(anyhow!("Cannot represent void as basic type")),
            _ => Ok(context.i32_type().into()),
        },
        Type::Pointer(_inner, _, _) => Ok(context.ptr_type(inkwell::AddressSpace::from(0)).into()),
        Type::Slice(_) => Ok(context
            .struct_type(
                &[
                    context.ptr_type(inkwell::AddressSpace::from(0)).into(),
                    context.i64_type().into(),
                ],
                false,
            )
            .into()),
        Type::Optional(inner) | Type::Cascade(inner) => {
            let inner_ty =
                llvm_type_static(context, inner).unwrap_or_else(|_| context.i32_type().into());
            Ok(context
                .struct_type(&[context.bool_type().into(), inner_ty], false)
                .into())
        }
        _ => Ok(context.i32_type().into()),
    }
}

impl<'ctx, 'a> Codegen<'ctx, 'a> {
    fn llvm_type(&self, ty: &Type) -> Result<inkwell::types::BasicTypeEnum<'ctx>> {
        llvm_type_static(self.context, ty)
    }

    pub fn new(context: &'ctx Context, name: &str, source: &'a str) -> Self {
        let module = context.create_module(name);
        let builder = context.create_builder();
        Self {
            context,
            module,
            builder,
            source,
            variables: HashMap::new(),
            known_shapes: HashSet::new(),
            shape_field_indices: HashMap::new(),
            debug_emitter: None,
        }
    }

    /// Enable DWARF debug info emission (`izelc -g`) for this module.
    pub fn enable_debug_info(&mut self, filename: &str, directory: &str, is_optimized: bool) {
        self.debug_emitter = Some(DebugEmitter::new(
            self.context,
            &self.module,
            filename,
            directory,
            is_optimized,
        ));
    }

    fn collect_shapes_from_items(
        items: &[HirItem],
        out: &mut HashSet<String>,
        out_fields: &mut HashMap<String, usize>,
    ) {
        for item in items {
            match item {
                HirItem::Shape(s) => {
                    out.insert(s.name.clone());
                    if !s.field_types.is_empty() {
                        for (idx, (field, _ty)) in s.field_types.iter().enumerate() {
                            out_fields.entry(field.clone()).or_insert(idx);
                        }
                    } else {
                        for (idx, field) in s.fields.iter().enumerate() {
                            out_fields.entry(field.clone()).or_insert(idx);
                        }
                    }
                }
                HirItem::Scroll(sc) => {
                    for (tag, variant) in sc.variants.iter().enumerate() {
                        out_fields
                            .entry(format!("{}::{}", sc.name, variant.name))
                            .or_insert(tag);
                    }
                }
                HirItem::Ward(w) => {
                    Self::collect_shapes_from_items(&w.items, out, out_fields);
                }
                _ => {}
            }
        }
    }

    pub fn gen_module(
        &mut self,
        module: &izel_hir::HirModule,
        mir_bodies: &HashMap<DefId, MirBody>,
    ) -> Result<()> {
        Self::collect_shapes_from_items(
            &module.items,
            &mut self.known_shapes,
            &mut self.shape_field_indices,
        );
        // First pass: Declare all functions
        for item in &module.items {
            self.declare_item(item)?;
        }

        // Second pass: Generate all bodies
        for item in &module.items {
            self.gen_item(item, mir_bodies)?;
        }

        if let Some(ref dbg) = self.debug_emitter {
            self.builder.unset_current_debug_location();
            dbg.finalize();
        }
        Ok(())
    }

    fn declare_item(&mut self, item: &HirItem) -> Result<()> {
        match item {
            HirItem::Forge(f) => {
                let mut arg_types = Vec::new();
                for p in &f.params {
                    arg_types.push(self.llvm_type(&p.ty)?.into());
                }

                let fn_type = if matches!(f.ret_type, Type::Prim(PrimType::Void)) {
                    self.context.void_type().fn_type(&arg_types, false)
                } else {
                    self.llvm_type(&f.ret_type)
                        .expect("non-void return type")
                        .fn_type(&arg_types, false)
                };

                let gen_name = format!("_iz_{}", f.name);
                self.module.add_function(&gen_name, fn_type, None);
            }
            HirItem::Bridge(b) => {
                for f in &b.items {
                    let mut arg_types = Vec::new();
                    for p in &f.params {
                        arg_types.push(self.llvm_type(&p.ty)?.into());
                    }
                    let fn_type = if matches!(f.ret_type, Type::Prim(PrimType::Void)) {
                        self.context.void_type().fn_type(&arg_types, false)
                    } else {
                        self.llvm_type(&f.ret_type)
                            .expect("non-void return type")
                            .fn_type(&arg_types, false)
                    };
                    if self.module.get_function(&f.name).is_none() {
                        self.module.add_function(
                            &f.name,
                            fn_type,
                            Some(inkwell::module::Linkage::External),
                        );
                    }
                }
            }
            HirItem::Ward(w) => {
                for it in &w.items {
                    self.declare_item(it)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn gen_item(&mut self, item: &HirItem, mir_bodies: &HashMap<DefId, MirBody>) -> Result<()> {
        match item {
            HirItem::Forge(f) => {
                self.gen_forge(f, mir_bodies)?;
            }
            HirItem::Ward(w) => {
                for it in &w.items {
                    self.gen_item(it, mir_bodies)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn gen_forge(
        &mut self,
        f: &HirForge,
        mir_bodies: &HashMap<DefId, MirBody>,
    ) -> Result<FunctionValue<'ctx>> {
        let gen_name = format!("_iz_{}", f.name);

        let function = self
            .module
            .get_function(&gen_name)
            .ok_or_else(|| anyhow!("Function not pre-declared: {}", gen_name))?;

        // Check for @intrinsic
        for attr in &f.attributes {
            if attr.name != "intrinsic" {
                continue;
            }
            if let Some(ast::Expr::Literal(ast::Literal::Str(name))) = attr.args.first() {
                let intrinsic_name = name.trim_matches('"');
                self.gen_intrinsic_body(function, intrinsic_name, &f.params)?;
                return Ok(function);
            }
        }

        if let Some(body) = mir_bodies.get(&f.def_id) {
            let debug_ctx = if let Some(ref dbg) = self.debug_emitter {
                let (line, col) = DebugEmitter::line_col(self.source, f.span.lo.0);
                let param_types: Vec<&Type> = f.params.iter().map(|p| &p.ty).collect();
                let (subprogram, loc) = dbg.attach_function(
                    self.context,
                    function,
                    &f.name,
                    &gen_name,
                    line,
                    col,
                    &f.ret_type,
                    &param_types,
                );
                self.builder.set_current_debug_location(loc);
                Some((subprogram, line, col))
            } else {
                None
            };

            let mut mir_codegen = MirCodegen::new(self.context, &self.module, &self.builder)
                .with_known_shapes(self.known_shapes.clone())
                .with_shape_field_indices(self.shape_field_indices.clone());
            if let (Some(ref dbg), Some((subprogram, line, col))) = (&self.debug_emitter, debug_ctx)
            {
                mir_codegen =
                    mir_codegen.with_debug_context(dbg, subprogram, line, col, self.source);
            }
            mir_codegen.gen_mir_body(function, body)?;

            if let (Some(ref dbg), Some((subprogram, line, col))) = (&self.debug_emitter, debug_ctx)
            {
                let entry_bb = mir_codegen.blocks[&body.entry];
                dbg.declare_locals(
                    self.context,
                    subprogram,
                    line,
                    col,
                    f.params.len(),
                    body,
                    &mir_codegen.locals,
                    entry_bb,
                );
                self.builder.unset_current_debug_location();
            }
        } else if f.body.is_some() {
            // If we have a body but no MIR, it might be an issue or just not lowered yet
            // Execution currently consumes MIR-lowered bodies.
        }

        Ok(function)
    }

    fn gen_intrinsic_body(
        &mut self,
        function: FunctionValue<'ctx>,
        name: &str,
        _params: &[izel_hir::HirParam],
    ) -> Result<()> {
        let entry = self.context.append_basic_block(function, "entry");
        self.builder.position_at_end(entry);

        match name {
            "i32_abs" => {
                let val = function.get_nth_param(0).unwrap().into_int_value();
                // LLVM doesn't have a direct 'abs' int instruction, we use the intrinsic
                let abs_intrinsic = self
                    .get_intrinsic("llvm.abs.i32")
                    .expect("builtin LLVM intrinsic");
                let abs_args = [
                    val.into(),
                    self.context.bool_type().const_int(0, false).into(),
                ];
                let call = self
                    .builder
                    .build_call(abs_intrinsic, &abs_args, "abs")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&call.try_as_basic_value().basic().unwrap()))
                    .expect("LLVM IR builder");
            }
            "f64_sqrt" => {
                for attr_name in ["alwaysinline", "nounwind", "willreturn", "mustprogress"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    let attr = self.context.create_enum_attribute(kind, 0);
                    function.add_attribute(inkwell::attributes::AttributeLoc::Function, attr);
                }
                let val = function.get_nth_param(0).unwrap().into_float_value();
                let sqrt_intrinsic = self
                    .get_intrinsic("llvm.sqrt.f64")
                    .expect("builtin LLVM intrinsic");
                let call = self
                    .builder
                    .build_call(sqrt_intrinsic, &[val.into()], "sqrt")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&call.try_as_basic_value().basic().unwrap()))
                    .expect("LLVM IR builder");
            }
            "f64_ceil" => {
                for attr_name in ["alwaysinline", "nounwind", "willreturn", "mustprogress"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    let attr = self.context.create_enum_attribute(kind, 0);
                    function.add_attribute(inkwell::attributes::AttributeLoc::Function, attr);
                }
                let val = function.get_nth_param(0).unwrap().into_float_value();
                let ceil_intrinsic = self
                    .get_intrinsic("llvm.ceil.f64")
                    .expect("builtin LLVM intrinsic");
                let call = self
                    .builder
                    .build_call(ceil_intrinsic, &[val.into()], "ceil")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&call.try_as_basic_value().basic().unwrap()))
                    .expect("LLVM IR builder");
            }
            "f64_floor" => {
                for attr_name in ["alwaysinline", "nounwind", "willreturn", "mustprogress"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    let attr = self.context.create_enum_attribute(kind, 0);
                    function.add_attribute(inkwell::attributes::AttributeLoc::Function, attr);
                }
                let val = function.get_nth_param(0).unwrap().into_float_value();
                let floor_intrinsic = self
                    .get_intrinsic("llvm.floor.f64")
                    .expect("builtin LLVM intrinsic");
                let call = self
                    .builder
                    .build_call(floor_intrinsic, &[val.into()], "floor")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&call.try_as_basic_value().basic().unwrap()))
                    .expect("LLVM IR builder");
            }
            "io_print_int" => {
                let val = function.get_nth_param(0).unwrap();
                let printf = self.get_printf();
                let format_str = self
                    .builder
                    .build_global_string_ptr("%d", "format_int")
                    .expect("LLVM IR builder");
                let printf_args = [format_str.as_pointer_value().into(), val.into()];
                self.builder
                    .build_call(printf, &printf_args, "printf")
                    .expect("LLVM IR builder");
                self.builder.build_return(None).expect("LLVM IR builder");
            }
            "io_print_str" => {
                let val = function.get_nth_param(0).unwrap();
                let printf = self.get_printf();
                let format_str = self
                    .builder
                    .build_global_string_ptr("%s", "format_str")
                    .expect("LLVM IR builder");
                let printf_args = [format_str.as_pointer_value().into(), val.into()];
                self.builder
                    .build_call(printf, &printf_args, "printf")
                    .expect("LLVM IR builder");
                self.builder.build_return(None).expect("LLVM IR builder");
            }
            "io_eprint_str" => {
                let val = function.get_nth_param(0).unwrap().into_pointer_value();
                let write = self.get_write();
                let strlen = self.get_strlen();

                let len_call = self
                    .builder
                    .build_call(strlen, &[val.into()], "strlen")
                    .expect("LLVM IR builder");
                let len = len_call
                    .try_as_basic_value()
                    .basic()
                    .expect("strlen did not return a length")
                    .into_int_value();

                let stderr_fd = self.context.i32_type().const_int(2, false);
                self.builder
                    .build_call(
                        write,
                        &[stderr_fd.into(), val.into(), len.into()],
                        "write_stderr",
                    )
                    .expect("LLVM IR builder");

                let newline = self
                    .builder
                    .build_global_string_ptr("\n", "stderr_nl")
                    .expect("LLVM IR builder");
                let one = self.context.i64_type().const_int(1, false);
                self.builder
                    .build_call(
                        write,
                        &[
                            stderr_fd.into(),
                            newline.as_pointer_value().into(),
                            one.into(),
                        ],
                        "write_stderr_nl",
                    )
                    .expect("LLVM IR builder");

                self.builder.build_return(None).expect("LLVM IR builder");
            }
            "io_read_stdin" => {
                let rt = self.get_izel_io_read_stdin();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_read_stdin")
                    .expect("LLVM IR builder");
                let buf = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_io_read_stdin did not return a buffer")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&buf))
                    .expect("LLVM IR builder");
            }
            "io_read_file" => {
                let path = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_io_read_file();
                let call = self
                    .builder
                    .build_call(rt, &[path.into()], "rt_read_file")
                    .expect("LLVM IR builder");
                let buf = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_io_read_file did not return a buffer")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&buf))
                    .expect("LLVM IR builder");
            }
            "io_write_file" => {
                let path = function.get_nth_param(0).unwrap().into_pointer_value();
                let content = function.get_nth_param(1).unwrap().into_pointer_value();
                let rt = self.get_izel_io_write_file();
                let call = self
                    .builder
                    .build_call(rt, &[path.into(), content.into()], "rt_write_file")
                    .expect("LLVM IR builder");
                let written = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_io_write_file did not return status")
                    .into_int_value();
                self.builder
                    .build_return(Some(&written))
                    .expect("LLVM IR builder");
            }
            "io_append_file" => {
                let path = function.get_nth_param(0).unwrap().into_pointer_value();
                let content = function.get_nth_param(1).unwrap().into_pointer_value();
                let rt = self.get_izel_io_append_file();
                let call = self
                    .builder
                    .build_call(rt, &[path.into(), content.into()], "rt_append_file")
                    .expect("LLVM IR builder");
                let written = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_io_append_file did not return status")
                    .into_int_value();
                self.builder
                    .build_return(Some(&written))
                    .expect("LLVM IR builder");
            }
            "io_remove_file" => {
                let path = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_io_remove_file();

                let call = self
                    .builder
                    .build_call(rt, &[path.into()], "rt_remove_file")
                    .expect("LLVM IR builder");
                let status = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_io_remove_file did not return a status code")
                    .into_int_value();
                self.builder
                    .build_return(Some(&status))
                    .expect("LLVM IR builder");
            }
            "io_file_exists" => {
                let path = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_io_file_exists();

                let call = self
                    .builder
                    .build_call(rt, &[path.into()], "rt_file_exists")
                    .expect("LLVM IR builder");
                let exists = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_io_file_exists did not return a status code")
                    .into_int_value();
                self.builder
                    .build_return(Some(&exists))
                    .expect("LLVM IR builder");
            }
            "io_file_exists_bool" => {
                let path = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_io_file_exists();

                let call = self
                    .builder
                    .build_call(rt, &[path.into()], "rt_file_exists_bool")
                    .expect("LLVM IR builder");
                let exists_i32 = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_io_file_exists did not return a status code")
                    .into_int_value();
                let exists_bool = self
                    .builder
                    .build_int_compare(
                        IntPredicate::EQ,
                        exists_i32,
                        self.context.i32_type().const_int(1, false),
                        "exists_bool",
                    )
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&exists_bool))
                    .expect("LLVM IR builder");
            }
            "args_count" => {
                let rt = self.get_izel_args_count();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_args_count")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_args_count did not return an i32")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "args_get" => {
                let idx = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_args_get();
                let call = self
                    .builder
                    .build_call(rt, &[idx.into()], "rt_args_get")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_args_get did not return a buffer")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "proc_pid" => {
                let rt = self.get_izel_proc_pid();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_proc_pid")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_proc_pid did not return an i32")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "proc_run" => {
                let cmd = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_proc_run();
                let call = self
                    .builder
                    .build_call(rt, &[cmd.into()], "rt_proc_run")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_proc_run did not return an i32")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "proc_spawn" => {
                let prog = function.get_nth_param(0).unwrap().into_pointer_value();
                let args = function.get_nth_param(1).unwrap().into_pointer_value();
                let rt = self.get_izel_proc_spawn();
                let call = self
                    .builder
                    .build_call(rt, &[prog.into(), args.into()], "rt_proc_spawn")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_proc_spawn did not return an i32")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "env_get" => {
                let name = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_env_get();
                let call = self
                    .builder
                    .build_call(rt, &[name.into()], "rt_env_get")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_env_get did not return a buffer")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "env_has" => {
                let name = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_env_has();
                let call = self
                    .builder
                    .build_call(rt, &[name.into()], "rt_env_has")
                    .expect("LLVM IR builder");
                let exists = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_env_has did not return an i32")
                    .into_int_value();
                self.builder
                    .build_return(Some(&exists))
                    .expect("LLVM IR builder");
            }
            "env_has_bool" => {
                let name = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_env_has();
                let call = self
                    .builder
                    .build_call(rt, &[name.into()], "rt_env_has_bool")
                    .expect("LLVM IR builder");
                let exists_i32 = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_env_has did not return an i32")
                    .into_int_value();
                let exists_bool = self
                    .builder
                    .build_int_compare(
                        IntPredicate::EQ,
                        exists_i32,
                        self.context.i32_type().const_int(1, false),
                        "env_has_bool",
                    )
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&exists_bool))
                    .expect("LLVM IR builder");
            }
            "env_set" => {
                let name = function.get_nth_param(0).unwrap().into_pointer_value();
                let value = function.get_nth_param(1).unwrap().into_pointer_value();
                let rt = self.get_izel_env_set();
                let call = self
                    .builder
                    .build_call(rt, &[name.into(), value.into()], "rt_env_set")
                    .expect("LLVM IR builder");
                let status = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_env_set did not return a status code")
                    .into_int_value();
                self.builder
                    .build_return(Some(&status))
                    .expect("LLVM IR builder");
            }
            "env_unset" => {
                let name = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_env_unset();
                let call = self
                    .builder
                    .build_call(rt, &[name.into()], "rt_env_unset")
                    .expect("LLVM IR builder");
                let status = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_env_unset did not return a status code")
                    .into_int_value();
                self.builder
                    .build_return(Some(&status))
                    .expect("LLVM IR builder");
            }
            "env_cwd" => {
                let rt = self.get_izel_env_cwd();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_env_cwd")
                    .expect("LLVM IR builder");
                let cwd = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_env_cwd did not return a buffer")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&cwd))
                    .expect("LLVM IR builder");
            }
            "env_temp_dir" => {
                let rt = self.get_izel_env_temp_dir();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_env_temp_dir")
                    .expect("LLVM IR builder");
                let tmp = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_env_temp_dir did not return a buffer")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&tmp))
                    .expect("LLVM IR builder");
            }
            "time_now_secs" => {
                let rt = self.get_izel_time_now_secs();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_time_now_secs")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_time_now_secs did not return i64")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "time_mono_ms" => {
                let rt = self.get_izel_time_mono_ms();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_time_mono_ms")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_time_mono_ms did not return i64")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "time_mono_us" => {
                let rt = self.get_izel_time_mono_us();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_time_mono_us")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_time_mono_us did not return i64")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "time_sleep_ms" => {
                let ms = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_time_sleep_ms();
                let call = self
                    .builder
                    .build_call(rt, &[ms.into()], "rt_time_sleep_ms")
                    .expect("LLVM IR builder");
                let status = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_time_sleep_ms did not return a status code")
                    .into_int_value();
                self.builder
                    .build_return(Some(&status))
                    .expect("LLVM IR builder");
            }
            "rand_seed" => {
                let seed = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_rand_seed();
                let call = self
                    .builder
                    .build_call(rt, &[seed.into()], "rt_rand_seed")
                    .expect("LLVM IR builder");
                let status = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_rand_seed did not return a status code")
                    .into_int_value();
                self.builder
                    .build_return(Some(&status))
                    .expect("LLVM IR builder");
            }
            "rand_next" => {
                let rt = self.get_izel_rand_next();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_rand_next")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_rand_next did not return i64")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "fs_mkdir_all" => {
                let path = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_fs_mkdir_all();
                let call = self
                    .builder
                    .build_call(rt, &[path.into()], "rt_fs_mkdir_all")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_fs_mkdir_all did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "fs_remove_dir_all" => {
                let path = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_fs_remove_dir_all();
                let call = self
                    .builder
                    .build_call(rt, &[path.into()], "rt_fs_remove_dir_all")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_fs_remove_dir_all did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "fs_rename" => {
                let from = function.get_nth_param(0).unwrap().into_pointer_value();
                let to = function.get_nth_param(1).unwrap().into_pointer_value();
                let rt = self.get_izel_fs_rename();
                let call = self
                    .builder
                    .build_call(rt, &[from.into(), to.into()], "rt_fs_rename")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_fs_rename did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "fs_copy" => {
                let from = function.get_nth_param(0).unwrap().into_pointer_value();
                let to = function.get_nth_param(1).unwrap().into_pointer_value();
                let rt = self.get_izel_fs_copy();
                let call = self
                    .builder
                    .build_call(rt, &[from.into(), to.into()], "rt_fs_copy")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_fs_copy did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "fs_file_size" => {
                let path = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_fs_file_size();
                let call = self
                    .builder
                    .build_call(rt, &[path.into()], "rt_fs_file_size")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_fs_file_size did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "fs_is_dir" => {
                let path = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_fs_is_dir();
                let call = self
                    .builder
                    .build_call(rt, &[path.into()], "rt_fs_is_dir")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_fs_is_dir did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "fs_is_file" => {
                let path = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_fs_is_file();
                let call = self
                    .builder
                    .build_call(rt, &[path.into()], "rt_fs_is_file")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_fs_is_file did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "fs_mtime_secs" => {
                let path = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_fs_mtime_secs();
                let call = self
                    .builder
                    .build_call(rt, &[path.into()], "rt_fs_mtime_secs")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_fs_mtime_secs did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "fs_temp_dir" => {
                let rt = self.get_izel_fs_temp_dir();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_fs_temp_dir")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_fs_temp_dir did not return a value")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_tcp_listen" => {
                let addr = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_net_tcp_listen();
                let call = self
                    .builder
                    .build_call(rt, &[addr.into()], "rt_net_tcp_listen")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_tcp_listen did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_tcp_local_port" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_net_tcp_local_port();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into()], "rt_net_tcp_local_port")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_tcp_local_port did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_tcp_accept" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let timeout_ms = function.get_nth_param(1).unwrap().into_int_value();
                let rt = self.get_izel_net_tcp_accept();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into(), timeout_ms.into()], "rt_net_tcp_accept")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_tcp_accept did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_tcp_connect_port" => {
                let host = function.get_nth_param(0).unwrap().into_pointer_value();
                let port = function.get_nth_param(1).unwrap().into_int_value();
                let timeout_ms = function.get_nth_param(2).unwrap().into_int_value();
                let rt = self.get_izel_net_tcp_connect_port();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[host.into(), port.into(), timeout_ms.into()],
                        "rt_net_tcp_connect_port",
                    )
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_tcp_connect_port did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_tcp_connect" => {
                let addr = function.get_nth_param(0).unwrap().into_pointer_value();
                let timeout_ms = function.get_nth_param(1).unwrap().into_int_value();
                let rt = self.get_izel_net_tcp_connect();
                let call = self
                    .builder
                    .build_call(rt, &[addr.into(), timeout_ms.into()], "rt_net_tcp_connect")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_tcp_connect did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_tcp_write" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let data = function.get_nth_param(1).unwrap().into_pointer_value();
                let rt = self.get_izel_net_tcp_write();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into(), data.into()], "rt_net_tcp_write")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_tcp_write did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_tcp_write_bytes" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let data = function.get_nth_param(1).unwrap().into_pointer_value();
                let len = function.get_nth_param(2).unwrap().into_int_value();
                let timeout_ms = function.get_nth_param(3).unwrap().into_int_value();
                let rt = self.get_izel_net_tcp_write_bytes();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[handle.into(), data.into(), len.into(), timeout_ms.into()],
                        "rt_net_tcp_write_bytes",
                    )
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_tcp_write_bytes did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_tcp_read" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let max_bytes = function.get_nth_param(1).unwrap().into_int_value();
                let timeout_ms = function.get_nth_param(2).unwrap().into_int_value();
                let rt = self.get_izel_net_tcp_read();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[handle.into(), max_bytes.into(), timeout_ms.into()],
                        "rt_net_tcp_read",
                    )
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_tcp_read did not return a value")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_tcp_read_hex" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let max_bytes = function.get_nth_param(1).unwrap().into_int_value();
                let timeout_ms = function.get_nth_param(2).unwrap().into_int_value();
                let rt = self.get_izel_net_tcp_read_hex();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[handle.into(), max_bytes.into(), timeout_ms.into()],
                        "rt_net_tcp_read_hex",
                    )
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_tcp_read_hex did not return a value")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_tcp_close" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_net_tcp_close();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into()], "rt_net_tcp_close")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_tcp_close did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_udp_bind" => {
                let addr = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_net_udp_bind();
                let call = self
                    .builder
                    .build_call(rt, &[addr.into()], "rt_net_udp_bind")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_udp_bind did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_udp_local_port" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_net_udp_local_port();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into()], "rt_net_udp_local_port")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_udp_local_port did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_udp_send_to_port" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let host = function.get_nth_param(1).unwrap().into_pointer_value();
                let port = function.get_nth_param(2).unwrap().into_int_value();
                let data = function.get_nth_param(3).unwrap().into_pointer_value();
                let rt = self.get_izel_net_udp_send_to_port();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[handle.into(), host.into(), port.into(), data.into()],
                        "rt_net_udp_send_to_port",
                    )
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_udp_send_to_port did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_udp_send_to" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let addr = function.get_nth_param(1).unwrap().into_pointer_value();
                let data = function.get_nth_param(2).unwrap().into_pointer_value();
                let rt = self.get_izel_net_udp_send_to();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[handle.into(), addr.into(), data.into()],
                        "rt_net_udp_send_to",
                    )
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_udp_send_to did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_udp_recv" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let max_bytes = function.get_nth_param(1).unwrap().into_int_value();
                let timeout_ms = function.get_nth_param(2).unwrap().into_int_value();
                let rt = self.get_izel_net_udp_recv();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[handle.into(), max_bytes.into(), timeout_ms.into()],
                        "rt_net_udp_recv",
                    )
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_udp_recv did not return a value")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_udp_recv_hex" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let max_bytes = function.get_nth_param(1).unwrap().into_int_value();
                let timeout_ms = function.get_nth_param(2).unwrap().into_int_value();
                let rt = self.get_izel_net_udp_recv_hex();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[handle.into(), max_bytes.into(), timeout_ms.into()],
                        "rt_net_udp_recv_hex",
                    )
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_udp_recv_hex did not return a value")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "str_slice" => {
                let s = function.get_nth_param(0).unwrap().into_pointer_value();
                let start = function.get_nth_param(1).unwrap().into_int_value();
                let end = function.get_nth_param(2).unwrap().into_int_value();
                let rt = self.get_izel_str_slice();
                let call = self
                    .builder
                    .build_call(rt, &[s.into(), start.into(), end.into()], "rt_str_slice")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_str_slice did not return a value")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "str_concat" => {
                let a = function.get_nth_param(0).unwrap().into_pointer_value();
                let b = function.get_nth_param(1).unwrap().into_pointer_value();
                let rt = self.get_izel_str_concat();
                let call = self
                    .builder
                    .build_call(rt, &[a.into(), b.into()], "rt_str_concat")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_str_concat did not return a value")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "str_trim" => {
                let s = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_str_trim();
                let call = self
                    .builder
                    .build_call(rt, &[s.into()], "rt_str_trim")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_str_trim did not return a value")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "str_replace" => {
                let s = function.get_nth_param(0).unwrap().into_pointer_value();
                let from = function.get_nth_param(1).unwrap().into_pointer_value();
                let to = function.get_nth_param(2).unwrap().into_pointer_value();
                let rt = self.get_izel_str_replace();
                let call = self
                    .builder
                    .build_call(rt, &[s.into(), from.into(), to.into()], "rt_str_replace")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_str_replace did not return a value")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "str_to_lower" => {
                let s = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_str_to_lower();
                let call = self
                    .builder
                    .build_call(rt, &[s.into()], "rt_str_to_lower")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_str_to_lower did not return a value")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "str_to_upper" => {
                let s = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_str_to_upper();
                let call = self
                    .builder
                    .build_call(rt, &[s.into()], "rt_str_to_upper")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_str_to_upper did not return a value")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_udp_close" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_net_udp_close();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into()], "rt_net_udp_close")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_udp_close did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "sync_atomic_new" => {
                let initial = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_sync_atomic_new();
                let call = self
                    .builder
                    .build_call(rt, &[initial.into()], "rt_sync_atomic_new")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_sync_atomic_new did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "sync_atomic_load" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_sync_atomic_load();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into()], "rt_sync_atomic_load")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_sync_atomic_load did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "sync_atomic_store" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let val = function.get_nth_param(1).unwrap().into_int_value();
                let rt = self.get_izel_sync_atomic_store();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into(), val.into()], "rt_sync_atomic_store")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_sync_atomic_store did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "sync_atomic_fetch_add" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let delta = function.get_nth_param(1).unwrap().into_int_value();
                let rt = self.get_izel_sync_atomic_fetch_add();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[handle.into(), delta.into()],
                        "rt_sync_atomic_fetch_add",
                    )
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_sync_atomic_fetch_add did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "sync_atomic_cas" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let expected = function.get_nth_param(1).unwrap().into_int_value();
                let desired = function.get_nth_param(2).unwrap().into_int_value();
                let rt = self.get_izel_sync_atomic_cas();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[handle.into(), expected.into(), desired.into()],
                        "rt_sync_atomic_cas",
                    )
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_sync_atomic_cas did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "sync_atomic_free" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_sync_atomic_free();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into()], "rt_sync_atomic_free")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_sync_atomic_free did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "sync_mutex_new" => {
                let initial = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_sync_mutex_new();
                let call = self
                    .builder
                    .build_call(rt, &[initial.into()], "rt_sync_mutex_new")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_sync_mutex_new did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "sync_mutex_get" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_sync_mutex_get();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into()], "rt_sync_mutex_get")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_sync_mutex_get did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "sync_mutex_set" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let val = function.get_nth_param(1).unwrap().into_int_value();
                let rt = self.get_izel_sync_mutex_set();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into(), val.into()], "rt_sync_mutex_set")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_sync_mutex_set did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "sync_mutex_add" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let delta = function.get_nth_param(1).unwrap().into_int_value();
                let rt = self.get_izel_sync_mutex_add();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into(), delta.into()], "rt_sync_mutex_add")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_sync_mutex_add did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "sync_mutex_free" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_sync_mutex_free();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into()], "rt_sync_mutex_free")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_sync_mutex_free did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "sync_chan_new" => {
                let rt = self.get_izel_sync_chan_new();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_sync_chan_new")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_sync_chan_new did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "sync_chan_send" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let val = function.get_nth_param(1).unwrap().into_int_value();
                let rt = self.get_izel_sync_chan_send();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into(), val.into()], "rt_sync_chan_send")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_sync_chan_send did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "sync_chan_recv" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let timeout_ms = function.get_nth_param(1).unwrap().into_int_value();
                let rt = self.get_izel_sync_chan_recv();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into(), timeout_ms.into()], "rt_sync_chan_recv")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_sync_chan_recv did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "sync_chan_free" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_sync_chan_free();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into()], "rt_sync_chan_free")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_sync_chan_free did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "thread_available_parallelism" => {
                let rt = self.get_izel_thread_available_parallelism();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_thread_available_parallelism")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_thread_available_parallelism did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "thread_current_id" => {
                let rt = self.get_izel_thread_current_id();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_thread_current_id")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_thread_current_id did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "thread_yield" => {
                let rt = self.get_izel_thread_yield();
                self.builder
                    .build_call(rt, &[], "rt_thread_yield")
                    .expect("LLVM IR builder");
                self.builder.build_return(None).expect("LLVM IR builder");
            }
            "thread_sleep_ms" => {
                let ms = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_thread_sleep_ms();
                let call = self
                    .builder
                    .build_call(rt, &[ms.into()], "rt_thread_sleep_ms")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_thread_sleep_ms did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "thread_spawn_add" => {
                let atomic_handle = function.get_nth_param(0).unwrap().into_int_value();
                let delta = function.get_nth_param(1).unwrap().into_int_value();
                let iterations = function.get_nth_param(2).unwrap().into_int_value();
                let rt = self.get_izel_thread_spawn_add();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[atomic_handle.into(), delta.into(), iterations.into()],
                        "rt_thread_spawn_add",
                    )
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_thread_spawn_add did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "thread_join" => {
                let handle = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_thread_join();
                let call = self
                    .builder
                    .build_call(rt, &[handle.into()], "rt_thread_join")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_thread_join did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "net_https_request" => {
                let method = function.get_nth_param(0).unwrap().into_pointer_value();
                let url = function.get_nth_param(1).unwrap().into_pointer_value();
                let body = function.get_nth_param(2).unwrap().into_pointer_value();
                let ct = function.get_nth_param(3).unwrap().into_pointer_value();
                let timeout_ms = function.get_nth_param(4).unwrap().into_int_value();
                let rt = self.get_izel_net_https_request();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[
                            method.into(),
                            url.into(),
                            body.into(),
                            ct.into(),
                            timeout_ms.into(),
                        ],
                        "rt_net_https_request",
                    )
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_net_https_request did not return a value")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "ui_window_open" => {
                let title = function.get_nth_param(0).unwrap().into_pointer_value();
                let width = function.get_nth_param(1).unwrap().into_int_value();
                let height = function.get_nth_param(2).unwrap().into_int_value();
                let rt = self.get_izel_ui_window_open();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[title.into(), width.into(), height.into()],
                        "rt_ui_open",
                    )
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_ui_window_open did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "ui_window_clear" => {
                let win = function.get_nth_param(0).unwrap().into_int_value();
                let color = function.get_nth_param(1).unwrap().into_int_value();
                let rt = self.get_izel_ui_window_clear();
                let call = self
                    .builder
                    .build_call(rt, &[win.into(), color.into()], "rt_ui_clear")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_ui_window_clear did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "ui_window_fill_rect" => {
                let win = function.get_nth_param(0).unwrap().into_int_value();
                let x = function.get_nth_param(1).unwrap().into_int_value();
                let y = function.get_nth_param(2).unwrap().into_int_value();
                let w = function.get_nth_param(3).unwrap().into_int_value();
                let h = function.get_nth_param(4).unwrap().into_int_value();
                let color = function.get_nth_param(5).unwrap().into_int_value();
                let rt = self.get_izel_ui_window_fill_rect();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[
                            win.into(),
                            x.into(),
                            y.into(),
                            w.into(),
                            h.into(),
                            color.into(),
                        ],
                        "rt_ui_rect",
                    )
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_ui_window_fill_rect did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "ui_window_draw_text" => {
                let win = function.get_nth_param(0).unwrap().into_int_value();
                let x = function.get_nth_param(1).unwrap().into_int_value();
                let y = function.get_nth_param(2).unwrap().into_int_value();
                let text = function.get_nth_param(3).unwrap().into_pointer_value();
                let color = function.get_nth_param(4).unwrap().into_int_value();
                let rt = self.get_izel_ui_window_draw_text();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[win.into(), x.into(), y.into(), text.into(), color.into()],
                        "rt_ui_text",
                    )
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_ui_window_draw_text did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "ui_window_present" => {
                let win = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_ui_window_present();
                let call = self
                    .builder
                    .build_call(rt, &[win.into()], "rt_ui_present")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_ui_window_present did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "ui_window_push_event" => {
                let win = function.get_nth_param(0).unwrap().into_int_value();
                let kind = function.get_nth_param(1).unwrap().into_int_value();
                let a = function.get_nth_param(2).unwrap().into_int_value();
                let b = function.get_nth_param(3).unwrap().into_int_value();
                let rt = self.get_izel_ui_window_push_event();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[win.into(), kind.into(), a.into(), b.into()],
                        "rt_ui_push_ev",
                    )
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_ui_window_push_event did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "ui_window_poll_event" => {
                let win = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_ui_window_poll_event();
                let call = self
                    .builder
                    .build_call(rt, &[win.into()], "rt_ui_poll_ev")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_ui_window_poll_event did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "ui_window_get_pixel" => {
                let win = function.get_nth_param(0).unwrap().into_int_value();
                let x = function.get_nth_param(1).unwrap().into_int_value();
                let y = function.get_nth_param(2).unwrap().into_int_value();
                let rt = self.get_izel_ui_window_get_pixel();
                let call = self
                    .builder
                    .build_call(rt, &[win.into(), x.into(), y.into()], "rt_ui_px")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_ui_window_get_pixel did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "ui_window_close" => {
                let win = function.get_nth_param(0).unwrap().into_int_value();
                let rt = self.get_izel_ui_window_close();
                let call = self
                    .builder
                    .build_call(rt, &[win.into()], "rt_ui_close")
                    .expect("LLVM IR builder");
                let val = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_ui_window_close did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "io_list_dir" => {
                let path = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_io_list_dir();
                let call = self
                    .builder
                    .build_call(rt, &[path.into()], "rt_list_dir")
                    .expect("LLVM IR builder");
                let out_buf = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_io_list_dir did not return a buffer")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&out_buf))
                    .expect("LLVM IR builder");
            }
            "io_list_dir_structured" => {
                let path = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_io_list_dir_structured();
                let call = self
                    .builder
                    .build_call(rt, &[path.into()], "rt_list_dir_structured")
                    .expect("LLVM IR builder");
                let out_buf = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_io_list_dir_structured did not return a buffer")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&out_buf))
                    .expect("LLVM IR builder");
            }
            "io_read_file_bytes_hex" => {
                let path = function.get_nth_param(0).unwrap().into_pointer_value();
                let rt = self.get_izel_io_read_file_bytes_hex();
                let call = self
                    .builder
                    .build_call(rt, &[path.into()], "rt_read_file_bytes_hex")
                    .expect("LLVM IR builder");
                let out_buf = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_io_read_file_bytes_hex did not return a buffer")
                    .into_pointer_value();
                self.builder
                    .build_return(Some(&out_buf))
                    .expect("LLVM IR builder");
            }
            "io_write_file_bytes_hex" => {
                let path = function.get_nth_param(0).unwrap().into_pointer_value();
                let content_hex = function.get_nth_param(1).unwrap().into_pointer_value();
                let rt = self.get_izel_io_write_file_bytes_hex();
                let call = self
                    .builder
                    .build_call(
                        rt,
                        &[path.into(), content_hex.into()],
                        "rt_write_file_bytes_hex",
                    )
                    .expect("LLVM IR builder");
                let written = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_io_write_file_bytes_hex did not return status")
                    .into_int_value();
                self.builder
                    .build_return(Some(&written))
                    .expect("LLVM IR builder");
            }
            "io_read_stdin_int" => {
                let rt = self.get_izel_io_read_stdin_int();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_read_stdin_int")
                    .expect("LLVM IR builder");
                let parsed = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_io_read_stdin_int did not return a value")
                    .into_int_value();
                self.builder
                    .build_return(Some(&parsed))
                    .expect("LLVM IR builder");
            }
            "io_read_stdin_float" => {
                let rt = self.get_izel_io_read_stdin_float();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_read_stdin_float")
                    .expect("LLVM IR builder");
                let parsed = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_io_read_stdin_float did not return a value")
                    .into_float_value();
                self.builder
                    .build_return(Some(&parsed))
                    .expect("LLVM IR builder");
            }
            "io_last_status" => {
                let rt = self.get_izel_io_last_status();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_io_last_status")
                    .expect("LLVM IR builder");
                let status = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_io_last_status did not return a status")
                    .into_int_value();
                self.builder
                    .build_return(Some(&status))
                    .expect("LLVM IR builder");
            }
            "io_set_last_status" => {
                let rt = self.get_izel_io_set_last_status();
                let status_arg = function.get_nth_param(0).unwrap().into_int_value();
                let call = self
                    .builder
                    .build_call(rt, &[status_arg.into()], "rt_io_set_last_status")
                    .expect("LLVM IR builder");
                let res = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_io_set_last_status did not return a status")
                    .into_int_value();
                self.builder
                    .build_return(Some(&res))
                    .expect("LLVM IR builder");
            }
            "io_last_error_kind" => {
                let rt = self.get_izel_io_last_error_kind();
                let call = self
                    .builder
                    .build_call(rt, &[], "rt_io_last_error_kind")
                    .expect("LLVM IR builder");
                let kind = call
                    .try_as_basic_value()
                    .basic()
                    .expect("izel_io_last_error_kind did not return a kind")
                    .into_int_value();
                self.builder
                    .build_return(Some(&kind))
                    .expect("LLVM IR builder");
            }
            "io_print_newline" => {
                let printf = self.get_printf();
                let format_str = self
                    .builder
                    .build_global_string_ptr("\n", "format_nl")
                    .expect("LLVM IR builder");
                let printf_args = [format_str.as_pointer_value().into()];
                self.builder
                    .build_call(printf, &printf_args, "printf")
                    .expect("LLVM IR builder");
                self.builder.build_return(None).expect("LLVM IR builder");
            }
            "i32_to_str" => {
                let val = function.get_nth_param(0).unwrap().into_int_value();
                let malloc = self.get_malloc();
                let snprintf = self.get_snprintf();

                let capacity = self.context.i64_type().const_int(32, false);
                let buf_call = self
                    .builder
                    .build_call(malloc, &[capacity.into()], "str_buf")
                    .expect("LLVM IR builder");
                let buf = buf_call
                    .try_as_basic_value()
                    .basic()
                    .expect("malloc did not return a buffer pointer")
                    .into_pointer_value();
                let is_null = self
                    .builder
                    .build_is_null(buf, "buf_is_null")
                    .expect("LLVM IR builder");
                let null_bb = self.context.append_basic_block(function, "i32_str_null");
                let ok_bb = self.context.append_basic_block(function, "i32_str_ok");
                self.builder
                    .build_conditional_branch(is_null, null_bb, ok_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(null_bb);
                self.builder
                    .build_return(Some(&buf))
                    .expect("LLVM IR builder");

                self.builder.position_at_end(ok_bb);
                let format_str = self
                    .builder
                    .build_global_string_ptr("%d", "format_i32_to_str")
                    .expect("LLVM IR builder");
                let snprintf_args = [
                    buf.into(),
                    capacity.into(),
                    format_str.as_pointer_value().into(),
                    val.into(),
                ];
                self.builder
                    .build_call(snprintf, &snprintf_args, "snprintf")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&buf))
                    .expect("LLVM IR builder");
            }
            "str_free" => {
                let ptr = function.get_nth_param(0).unwrap().into_pointer_value();
                let free = self.get_free();
                self.builder
                    .build_call(free, &[ptr.into()], "free_str")
                    .expect("LLVM IR builder");
                self.builder.build_return(None).expect("LLVM IR builder");
            }
            "mem_alloc" => {
                let noalias_kind =
                    inkwell::attributes::Attribute::get_named_enum_kind_id("noalias");
                let noalias_attr = self.context.create_enum_attribute(noalias_kind, 0);
                function.add_attribute(inkwell::attributes::AttributeLoc::Return, noalias_attr);
                let size = function.get_nth_param(0).unwrap().into_int_value();
                let i64_ty = self.context.i64_type();
                let zero_sz = size.get_type().const_zero();
                let is_neg = self
                    .builder
                    .build_int_compare(inkwell::IntPredicate::SLT, size, zero_sz, "malloc_neg")
                    .expect("LLVM IR builder");
                let clamped = self
                    .builder
                    .build_select(is_neg, zero_sz, size, "malloc_clamped")
                    .expect("LLVM IR builder")
                    .into_int_value();
                let size64 = if clamped.get_type().get_bit_width() < 64 {
                    self.builder
                        .build_int_z_extend(clamped, i64_ty, "malloc_sz")
                        .expect("LLVM IR builder")
                } else {
                    clamped
                };
                let malloc = self.get_malloc();
                let call = self
                    .builder
                    .build_call(malloc, &[size64.into()], "malloc")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&call.try_as_basic_value().basic().unwrap()))
                    .expect("LLVM IR builder");
            }
            "mem_calloc" => {
                let noalias_kind =
                    inkwell::attributes::Attribute::get_named_enum_kind_id("noalias");
                let noalias_attr = self.context.create_enum_attribute(noalias_kind, 0);
                function.add_attribute(inkwell::attributes::AttributeLoc::Return, noalias_attr);
                let size = function.get_nth_param(0).unwrap().into_int_value();
                let i64_ty = self.context.i64_type();
                let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::from(0));
                let fn_ty = ptr_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false);
                let calloc_fn = self
                    .module
                    .get_function("calloc")
                    .unwrap_or_else(|| self.module.add_function("calloc", fn_ty, None));
                let zero_sz = size.get_type().const_zero();
                let is_neg = self
                    .builder
                    .build_int_compare(inkwell::IntPredicate::SLT, size, zero_sz, "calloc_neg")
                    .expect("LLVM IR builder");
                let clamped = self
                    .builder
                    .build_select(is_neg, zero_sz, size, "calloc_clamped")
                    .expect("LLVM IR builder")
                    .into_int_value();
                let size64 = if clamped.get_type().get_bit_width() < 64 {
                    self.builder
                        .build_int_z_extend(clamped, i64_ty, "calloc_sz")
                        .expect("LLVM IR builder")
                } else {
                    clamped
                };
                let call = self
                    .builder
                    .build_call(
                        calloc_fn,
                        &[i64_ty.const_int(1, false).into(), size64.into()],
                        "calloc",
                    )
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&call.try_as_basic_value().basic().unwrap()))
                    .expect("LLVM IR builder");
            }
            "mem_free" => {
                let ptr = function.get_nth_param(0).unwrap().into_pointer_value();
                let free = self.get_free();
                self.builder
                    .build_call(free, &[ptr.into()], "free")
                    .expect("LLVM IR builder");
                self.builder.build_return(None).expect("LLVM IR builder");
            }
            "mem_read_i32" => {
                let base = function.get_nth_param(0).unwrap().into_pointer_value();
                let idx = function.get_nth_param(1).unwrap().into_int_value();
                let i32_ty = self.context.i32_type();
                let elem_ptr = unsafe {
                    self.builder
                        .build_in_bounds_gep(i32_ty, base, &[idx], "elem_ptr")
                        .expect("LLVM IR builder")
                };
                let val = self
                    .builder
                    .build_load(i32_ty, elem_ptr, "elem_val")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "mem_write_i32" => {
                let base = function.get_nth_param(0).unwrap().into_pointer_value();
                let idx = function.get_nth_param(1).unwrap().into_int_value();
                let val = function.get_nth_param(2).unwrap().into_int_value();
                let i32_ty = self.context.i32_type();
                let elem_ptr = unsafe {
                    self.builder
                        .build_in_bounds_gep(i32_ty, base, &[idx], "elem_ptr")
                        .expect("LLVM IR builder")
                };
                self.builder
                    .build_store(elem_ptr, val)
                    .expect("LLVM IR builder");
                self.builder.build_return(None).expect("LLVM IR builder");
            }
            "mem_read_i64" => {
                let base = function.get_nth_param(0).unwrap().into_pointer_value();
                let idx = function.get_nth_param(1).unwrap().into_int_value();
                let i64_ty = self.context.i64_type();
                let elem_ptr = unsafe {
                    self.builder
                        .build_in_bounds_gep(i64_ty, base, &[idx], "elem_i64_ptr")
                        .expect("LLVM IR builder")
                };
                let val = self
                    .builder
                    .build_load(i64_ty, elem_ptr, "elem_i64_val")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "mem_write_i64" => {
                let base = function.get_nth_param(0).unwrap().into_pointer_value();
                let idx = function.get_nth_param(1).unwrap().into_int_value();
                let val = function.get_nth_param(2).unwrap().into_int_value();
                let i64_ty = self.context.i64_type();
                let elem_ptr = unsafe {
                    self.builder
                        .build_in_bounds_gep(i64_ty, base, &[idx], "elem_i64_ptr")
                        .expect("LLVM IR builder")
                };
                self.builder
                    .build_store(elem_ptr, val)
                    .expect("LLVM IR builder");
                self.builder.build_return(None).expect("LLVM IR builder");
            }
            "mem_read_ptr" => {
                let base = function.get_nth_param(0).unwrap().into_pointer_value();
                let idx = function.get_nth_param(1).unwrap().into_int_value();
                let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
                let elem_ptr = unsafe {
                    self.builder
                        .build_in_bounds_gep(ptr_ty, base, &[idx], "elem_ptr_slot")
                        .expect("LLVM IR builder")
                };
                let val = self
                    .builder
                    .build_load(ptr_ty, elem_ptr, "elem_ptr_val")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "mem_write_ptr" => {
                let base = function.get_nth_param(0).unwrap().into_pointer_value();
                let idx = function.get_nth_param(1).unwrap().into_int_value();
                let val = function.get_nth_param(2).unwrap().into_pointer_value();
                let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
                let elem_ptr = unsafe {
                    self.builder
                        .build_in_bounds_gep(ptr_ty, base, &[idx], "elem_ptr_slot")
                        .expect("LLVM IR builder")
                };
                self.builder
                    .build_store(elem_ptr, val)
                    .expect("LLVM IR builder");
                self.builder.build_return(None).expect("LLVM IR builder");
            }
            "mem_ptr_to_int" => {
                let p = function.get_nth_param(0).unwrap().into_pointer_value();
                let i64_ty = self.context.i64_type();
                let addr = self
                    .builder
                    .build_ptr_to_int(p, i64_ty, "ptr_addr")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&addr))
                    .expect("LLVM IR builder");
            }
            "mem_int_to_ptr" => {
                let addr = function.get_nth_param(0).unwrap().into_int_value();
                let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
                let p = self
                    .builder
                    .build_int_to_ptr(addr, ptr_ty, "int_ptr")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&p))
                    .expect("LLVM IR builder");
            }
            "mem_read_u8" => {
                for attr_name in ["alwaysinline", "nounwind", "willreturn"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    function.add_attribute(
                        inkwell::attributes::AttributeLoc::Function,
                        self.context.create_enum_attribute(kind, 0),
                    );
                }
                for attr_name in ["readonly", "nocapture"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    function.add_attribute(
                        inkwell::attributes::AttributeLoc::Param(0),
                        self.context.create_enum_attribute(kind, 0),
                    );
                }
                let base = function.get_nth_param(0).unwrap().into_pointer_value();
                let idx = function.get_nth_param(1).unwrap().into_int_value();
                let i8_ty = self.context.i8_type();
                let i32_ty = self.context.i32_type();
                let elem_ptr = unsafe {
                    self.builder
                        .build_in_bounds_gep(i8_ty, base, &[idx], "byte_ptr")
                        .expect("LLVM IR builder")
                };
                let byte = self
                    .builder
                    .build_load(i8_ty, elem_ptr, "byte_val")
                    .expect("LLVM IR builder")
                    .into_int_value();
                let widened = self
                    .builder
                    .build_int_z_extend(byte, i32_ty, "byte_zext")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&widened))
                    .expect("LLVM IR builder");
            }
            "mem_write_u8" => {
                for attr_name in ["alwaysinline", "nounwind", "willreturn"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    function.add_attribute(
                        inkwell::attributes::AttributeLoc::Function,
                        self.context.create_enum_attribute(kind, 0),
                    );
                }
                for attr_name in ["writeonly", "nocapture"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    function.add_attribute(
                        inkwell::attributes::AttributeLoc::Param(0),
                        self.context.create_enum_attribute(kind, 0),
                    );
                }
                let base = function.get_nth_param(0).unwrap().into_pointer_value();
                let idx = function.get_nth_param(1).unwrap().into_int_value();
                let val = function.get_nth_param(2).unwrap().into_int_value();
                let i8_ty = self.context.i8_type();
                let elem_ptr = unsafe {
                    self.builder
                        .build_in_bounds_gep(i8_ty, base, &[idx], "byte_ptr")
                        .expect("LLVM IR builder")
                };
                let byte = self
                    .builder
                    .build_int_truncate(val, i8_ty, "byte_trunc")
                    .expect("LLVM IR builder");
                self.builder
                    .build_store(elem_ptr, byte)
                    .expect("LLVM IR builder");
                self.builder.build_return(None).expect("LLVM IR builder");
            }
            "io_print_f64" => {
                let val = function.get_nth_param(0).unwrap();
                let printf = self.get_printf();
                let format_str = self
                    .builder
                    .build_global_string_ptr("%.6f\n", "format_f64")
                    .expect("LLVM IR builder");
                self.builder
                    .build_call(
                        printf,
                        &[format_str.as_pointer_value().into(), val.into()],
                        "printf_f64",
                    )
                    .expect("LLVM IR builder");
                self.builder.build_return(None).expect("LLVM IR builder");
            }
            "i32_to_f64" => {
                for attr_name in ["alwaysinline", "nounwind", "willreturn", "speculatable"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    function.add_attribute(
                        inkwell::attributes::AttributeLoc::Function,
                        self.context.create_enum_attribute(kind, 0),
                    );
                }
                let val = function.get_nth_param(0).unwrap().into_int_value();
                let f64_ty = self.context.f64_type();
                let conv = self
                    .builder
                    .build_signed_int_to_float(val, f64_ty, "i32_to_f64")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&conv))
                    .expect("LLVM IR builder");
            }
            "zone_arena_new" => {
                let noalias_kind =
                    inkwell::attributes::Attribute::get_named_enum_kind_id("noalias");
                let noalias_attr = self.context.create_enum_attribute(noalias_kind, 0);
                function.add_attribute(inkwell::attributes::AttributeLoc::Return, noalias_attr);
                for attr_name in ["nounwind", "willreturn"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    let attr = self.context.create_enum_attribute(kind, 0);
                    function.add_attribute(inkwell::attributes::AttributeLoc::Function, attr);
                }
                let cap_i32 = function.get_nth_param(0).unwrap().into_int_value();
                let i64_ty = self.context.i64_type();
                let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
                let malloc = self.get_malloc();
                let is_neg = self
                    .builder
                    .build_int_compare(
                        inkwell::IntPredicate::SLT,
                        cap_i32,
                        self.context.i32_type().const_zero(),
                        "cap_neg",
                    )
                    .expect("LLVM IR builder");
                let safe_cap32 = self
                    .builder
                    .build_select(
                        is_neg,
                        self.context.i32_type().const_zero(),
                        cap_i32,
                        "safe_cap32",
                    )
                    .expect("LLVM IR builder")
                    .into_int_value();
                let cap_i64 = self
                    .builder
                    .build_int_z_extend(safe_cap32, i64_ty, "cap64")
                    .expect("LLVM IR builder");
                let hdr = self
                    .builder
                    .build_call(malloc, &[i64_ty.const_int(32, false).into()], "zone_hdr")
                    .expect("LLVM IR builder")
                    .try_as_basic_value()
                    .basic()
                    .unwrap()
                    .into_pointer_value();
                let hdr_null = self
                    .builder
                    .build_is_null(hdr, "hdr_null")
                    .expect("LLVM IR builder");
                let oom_hdr_bb = self.context.append_basic_block(function, "za_new_oom_hdr");
                let alloc_slab_bb = self.context.append_basic_block(function, "za_new_slab");
                self.builder
                    .build_conditional_branch(hdr_null, oom_hdr_bb, alloc_slab_bb)
                    .expect("LLVM IR builder");
                self.builder.position_at_end(oom_hdr_bb);
                self.builder
                    .build_return(Some(&ptr_ty.const_null()))
                    .expect("LLVM IR builder");
                self.builder.position_at_end(alloc_slab_bb);
                let slab_req = self
                    .builder
                    .build_int_add(cap_i64, i64_ty.const_int(63, false), "slab_req")
                    .expect("LLVM IR builder");
                let slab = self
                    .builder
                    .build_call(malloc, &[slab_req.into()], "zone_slab")
                    .expect("LLVM IR builder")
                    .try_as_basic_value()
                    .basic()
                    .unwrap()
                    .into_pointer_value();
                let slab_null = self
                    .builder
                    .build_is_null(slab, "slab_null")
                    .expect("LLVM IR builder");
                let cap_nonzero = self
                    .builder
                    .build_int_compare(
                        inkwell::IntPredicate::NE,
                        cap_i64,
                        i64_ty.const_zero(),
                        "cap_nz",
                    )
                    .expect("LLVM IR builder");
                let slab_oom = self
                    .builder
                    .build_and(slab_null, cap_nonzero, "slab_oom")
                    .expect("LLVM IR builder");
                let oom_slab_bb = self.context.append_basic_block(function, "za_new_oom_slab");
                let init_hdr_bb = self.context.append_basic_block(function, "za_new_init");
                self.builder
                    .build_conditional_branch(slab_oom, oom_slab_bb, init_hdr_bb)
                    .expect("LLVM IR builder");
                self.builder.position_at_end(oom_slab_bb);
                let free_fn = self.get_free();
                self.builder
                    .build_call(free_fn, &[hdr.into()], "free_oom_hdr")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&ptr_ty.const_null()))
                    .expect("LLVM IR builder");
                self.builder.position_at_end(init_hdr_bb);
                let base_slot = unsafe {
                    self.builder
                        .build_in_bounds_gep(
                            ptr_ty,
                            hdr,
                            &[i64_ty.const_int(0, false)],
                            "base_slot",
                        )
                        .expect("LLVM IR builder")
                };
                let off_slot = unsafe {
                    self.builder
                        .build_in_bounds_gep(i64_ty, hdr, &[i64_ty.const_int(1, false)], "off_slot")
                        .expect("LLVM IR builder")
                };
                let cap_slot = unsafe {
                    self.builder
                        .build_in_bounds_gep(i64_ty, hdr, &[i64_ty.const_int(2, false)], "cap_slot")
                        .expect("LLVM IR builder")
                };
                let raw_slot = unsafe {
                    self.builder
                        .build_in_bounds_gep(ptr_ty, hdr, &[i64_ty.const_int(3, false)], "raw_slot")
                        .expect("LLVM IR builder")
                };
                let raw_int = self
                    .builder
                    .build_ptr_to_int(slab, i64_ty, "raw_int")
                    .expect("LLVM IR builder");
                let aligned_int = self
                    .builder
                    .build_and(
                        self.builder
                            .build_int_add(raw_int, i64_ty.const_int(63, false), "raw_p63")
                            .expect("LLVM IR builder"),
                        i64_ty.const_int(!63u64, false),
                        "aligned_int",
                    )
                    .expect("LLVM IR builder");
                let aligned_base = self
                    .builder
                    .build_int_to_ptr(aligned_int, ptr_ty, "aligned_base")
                    .expect("LLVM IR builder");
                #[cfg(target_os = "linux")]
                {
                    let is_huge = self
                        .builder
                        .build_int_compare(
                            inkwell::IntPredicate::UGE,
                            cap_i64,
                            i64_ty.const_int(2 * 1024 * 1024, false),
                            "cap_is_huge",
                        )
                        .expect("LLVM IR builder");
                    let thp_bb = self.context.append_basic_block(function, "za_new_thp");
                    let done_bb = self.context.append_basic_block(function, "za_new_done");
                    self.builder
                        .build_conditional_branch(is_huge, thp_bb, done_bb)
                        .expect("LLVM IR builder");
                    self.builder.position_at_end(thp_bb);
                    let page_start = self
                        .builder
                        .build_and(
                            self.builder
                                .build_int_add(raw_int, i64_ty.const_int(4095, false), "raw_p4095")
                                .expect("LLVM IR builder"),
                            i64_ty.const_int(!4095u64, false),
                            "page_start",
                        )
                        .expect("LLVM IR builder");
                    let slab_end = self
                        .builder
                        .build_int_add(raw_int, slab_req, "slab_end")
                        .expect("LLVM IR builder");
                    let thp_len = self
                        .builder
                        .build_int_sub(slab_end, page_start, "thp_len")
                        .expect("LLVM IR builder");
                    let page_ptr = self
                        .builder
                        .build_int_to_ptr(page_start, ptr_ty, "page_ptr")
                        .expect("LLVM IR builder");
                    let madvise_fn = self.get_madvise();
                    // MADV_HUGEPAGE == 14 on Linux
                    self.builder
                        .build_call(
                            madvise_fn,
                            &[
                                page_ptr.into(),
                                thp_len.into(),
                                self.context.i32_type().const_int(14, false).into(),
                            ],
                            "madvise_thp",
                        )
                        .expect("LLVM IR builder");
                    self.builder
                        .build_unconditional_branch(done_bb)
                        .expect("LLVM IR builder");
                    self.builder.position_at_end(done_bb);
                }
                self.builder
                    .build_store(base_slot, aligned_base)
                    .expect("LLVM IR builder");
                self.builder
                    .build_store(off_slot, i64_ty.const_zero())
                    .expect("LLVM IR builder");
                self.builder
                    .build_store(cap_slot, cap_i64)
                    .expect("LLVM IR builder");
                self.builder
                    .build_store(raw_slot, slab)
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&hdr))
                    .expect("LLVM IR builder");
            }
            "zone_arena_alloc" => {
                let noalias_kind =
                    inkwell::attributes::Attribute::get_named_enum_kind_id("noalias");
                let noalias_attr = self.context.create_enum_attribute(noalias_kind, 0);
                function.add_attribute(inkwell::attributes::AttributeLoc::Return, noalias_attr);
                for attr_name in ["alwaysinline", "nounwind", "willreturn"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    let attr = self.context.create_enum_attribute(kind, 0);
                    function.add_attribute(inkwell::attributes::AttributeLoc::Function, attr);
                }
                let hdr = function.get_nth_param(0).unwrap().into_pointer_value();
                let size_i32 = function.get_nth_param(1).unwrap().into_int_value();
                let i8_ty = self.context.i8_type();
                let i32_ty = self.context.i32_type();
                let i64_ty = self.context.i64_type();
                let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
                let hdr_null = self
                    .builder
                    .build_is_null(hdr, "hdr_null")
                    .expect("LLVM IR builder");
                let bad_sz = self
                    .builder
                    .build_int_compare(
                        inkwell::IntPredicate::SLT,
                        size_i32,
                        i32_ty.const_zero(),
                        "bad_sz",
                    )
                    .expect("LLVM IR builder");
                let bad_input = self
                    .builder
                    .build_or(hdr_null, bad_sz, "bad_input")
                    .expect("LLVM IR builder");
                let oob_bb = self.context.append_basic_block(function, "za_oob");
                let chk_bb = self.context.append_basic_block(function, "za_chk");
                self.builder
                    .build_conditional_branch(bad_input, oob_bb, chk_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(oob_bb);
                self.builder
                    .build_return(Some(&ptr_ty.const_null()))
                    .expect("LLVM IR builder");

                self.builder.position_at_end(chk_bb);
                let base_slot = unsafe {
                    self.builder
                        .build_in_bounds_gep(
                            ptr_ty,
                            hdr,
                            &[i64_ty.const_int(0, false)],
                            "base_slot",
                        )
                        .expect("LLVM IR builder")
                };
                let off_slot = unsafe {
                    self.builder
                        .build_in_bounds_gep(i64_ty, hdr, &[i64_ty.const_int(1, false)], "off_slot")
                        .expect("LLVM IR builder")
                };
                let cap_slot = unsafe {
                    self.builder
                        .build_in_bounds_gep(i64_ty, hdr, &[i64_ty.const_int(2, false)], "cap_slot")
                        .expect("LLVM IR builder")
                };
                let base = self
                    .builder
                    .build_load(ptr_ty, base_slot, "base")
                    .expect("LLVM IR builder")
                    .into_pointer_value();
                let off = self
                    .builder
                    .build_load(i64_ty, off_slot, "off")
                    .expect("LLVM IR builder")
                    .into_int_value();
                let cap = self
                    .builder
                    .build_load(i64_ty, cap_slot, "cap")
                    .expect("LLVM IR builder")
                    .into_int_value();
                let sz64 = self
                    .builder
                    .build_int_z_extend(size_i32, i64_ty, "sz64")
                    .expect("LLVM IR builder");
                let ge64 = self
                    .builder
                    .build_int_compare(
                        inkwell::IntPredicate::UGE,
                        sz64,
                        i64_ty.const_int(64, false),
                        "ge64",
                    )
                    .expect("LLVM IR builder");
                let ge32 = self
                    .builder
                    .build_int_compare(
                        inkwell::IntPredicate::UGE,
                        sz64,
                        i64_ty.const_int(32, false),
                        "ge32",
                    )
                    .expect("LLVM IR builder");
                let mask32 = self
                    .builder
                    .build_select(
                        ge32,
                        i64_ty.const_int(31, false),
                        i64_ty.const_int(7, false),
                        "mask32",
                    )
                    .expect("LLVM IR builder")
                    .into_int_value();
                let align_mask = self
                    .builder
                    .build_select(ge64, i64_ty.const_int(63, false), mask32, "align_mask")
                    .expect("LLVM IR builder")
                    .into_int_value();
                let inv_mask = self
                    .builder
                    .build_not(align_mask, "inv_mask")
                    .expect("LLVM IR builder");
                let off_plus = self
                    .builder
                    .build_int_add(off, align_mask, "off_plus")
                    .expect("LLVM IR builder");
                let aligned_off = self
                    .builder
                    .build_and(off_plus, inv_mask, "aligned_off")
                    .expect("LLVM IR builder");
                let off_wrap = self
                    .builder
                    .build_int_compare(inkwell::IntPredicate::ULT, aligned_off, off, "za_awrap")
                    .expect("LLVM IR builder");
                let sz_plus7 = self
                    .builder
                    .build_int_add(sz64, i64_ty.const_int(7, false), "sz_plus7")
                    .expect("LLVM IR builder");
                let aligned_sz = self
                    .builder
                    .build_and(sz_plus7, i64_ty.const_int(!7u64, false), "aligned_sz")
                    .expect("LLVM IR builder");
                let next_off = self
                    .builder
                    .build_int_add(aligned_off, aligned_sz, "next_off")
                    .expect("LLVM IR builder");
                let wrapped = self
                    .builder
                    .build_int_compare(inkwell::IntPredicate::ULT, next_off, aligned_off, "za_wrap")
                    .expect("LLVM IR builder");
                let gt_cap = self
                    .builder
                    .build_int_compare(inkwell::IntPredicate::UGT, next_off, cap, "za_gt_cap")
                    .expect("LLVM IR builder");
                let wrap_any = self
                    .builder
                    .build_or(off_wrap, wrapped, "za_wrap_any")
                    .expect("LLVM IR builder");
                let overflow = self
                    .builder
                    .build_or(wrap_any, gt_cap, "za_overflow")
                    .expect("LLVM IR builder");
                let ok_bb = self.context.append_basic_block(function, "za_ok");
                self.builder
                    .build_conditional_branch(overflow, oob_bb, ok_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(ok_bb);
                self.builder
                    .build_store(off_slot, next_off)
                    .expect("LLVM IR builder");
                let out_ptr = unsafe {
                    self.builder
                        .build_in_bounds_gep(i8_ty, base, &[aligned_off], "bump_ptr")
                        .expect("LLVM IR builder")
                };
                self.builder
                    .build_return(Some(&out_ptr))
                    .expect("LLVM IR builder");
            }
            "zone_arena_reset" => {
                let hdr = function.get_nth_param(0).unwrap().into_pointer_value();
                let i64_ty = self.context.i64_type();
                let is_null = self
                    .builder
                    .build_is_null(hdr, "hdr_null")
                    .expect("LLVM IR builder");
                let done_bb = self.context.append_basic_block(function, "za_rst_done");
                let body_bb = self.context.append_basic_block(function, "za_rst_body");
                self.builder
                    .build_conditional_branch(is_null, done_bb, body_bb)
                    .expect("LLVM IR builder");
                self.builder.position_at_end(done_bb);
                self.builder.build_return(None).expect("LLVM IR builder");
                self.builder.position_at_end(body_bb);
                let off_slot = unsafe {
                    self.builder
                        .build_in_bounds_gep(i64_ty, hdr, &[i64_ty.const_int(1, false)], "off_slot")
                        .expect("LLVM IR builder")
                };
                self.builder
                    .build_store(off_slot, i64_ty.const_zero())
                    .expect("LLVM IR builder");
                self.builder.build_return(None).expect("LLVM IR builder");
            }
            "zone_arena_free" => {
                let hdr = function.get_nth_param(0).unwrap().into_pointer_value();
                let i64_ty = self.context.i64_type();
                let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
                let is_null = self
                    .builder
                    .build_is_null(hdr, "hdr_null")
                    .expect("LLVM IR builder");
                let done_bb = self.context.append_basic_block(function, "za_free_done");
                let body_bb = self.context.append_basic_block(function, "za_free_body");
                self.builder
                    .build_conditional_branch(is_null, done_bb, body_bb)
                    .expect("LLVM IR builder");
                self.builder.position_at_end(done_bb);
                self.builder.build_return(None).expect("LLVM IR builder");
                self.builder.position_at_end(body_bb);
                let free = self.get_free();
                let raw_slot = unsafe {
                    self.builder
                        .build_in_bounds_gep(ptr_ty, hdr, &[i64_ty.const_int(3, false)], "raw_slot")
                        .expect("LLVM IR builder")
                };
                let raw_slab = self
                    .builder
                    .build_load(ptr_ty, raw_slot, "raw_slab")
                    .expect("LLVM IR builder")
                    .into_pointer_value();
                self.builder
                    .build_call(free, &[raw_slab.into()], "free_slab")
                    .expect("LLVM IR builder");
                self.builder
                    .build_call(free, &[hdr.into()], "free_hdr")
                    .expect("LLVM IR builder");
                self.builder.build_return(None).expect("LLVM IR builder");
            }
            "mem_read_f64" => {
                for attr_name in ["alwaysinline", "nounwind", "willreturn"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    function.add_attribute(
                        inkwell::attributes::AttributeLoc::Function,
                        self.context.create_enum_attribute(kind, 0),
                    );
                }
                for attr_name in ["readonly", "nocapture"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    function.add_attribute(
                        inkwell::attributes::AttributeLoc::Param(0),
                        self.context.create_enum_attribute(kind, 0),
                    );
                }
                let ptr = function.get_nth_param(0).unwrap().into_pointer_value();
                let idx = function.get_nth_param(1).unwrap().into_int_value();
                let f64_ty = self.context.f64_type();
                let elem_ptr = unsafe {
                    self.builder
                        .build_in_bounds_gep(f64_ty, ptr, &[idx], "f64_ptr")
                        .expect("LLVM IR builder")
                };
                let val = self
                    .builder
                    .build_load(f64_ty, elem_ptr, "f64_val")
                    .expect("LLVM IR builder")
                    .into_float_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "mem_write_f64" => {
                for attr_name in ["alwaysinline", "nounwind", "willreturn"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    function.add_attribute(
                        inkwell::attributes::AttributeLoc::Function,
                        self.context.create_enum_attribute(kind, 0),
                    );
                }
                for attr_name in ["writeonly", "nocapture"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    function.add_attribute(
                        inkwell::attributes::AttributeLoc::Param(0),
                        self.context.create_enum_attribute(kind, 0),
                    );
                }
                let ptr = function.get_nth_param(0).unwrap().into_pointer_value();
                let idx = function.get_nth_param(1).unwrap().into_int_value();
                let val = function.get_nth_param(2).unwrap().into_float_value();
                let f64_ty = self.context.f64_type();
                let elem_ptr = unsafe {
                    self.builder
                        .build_in_bounds_gep(f64_ty, ptr, &[idx], "f64_ptr")
                        .expect("LLVM IR builder")
                };
                self.builder
                    .build_store(elem_ptr, val)
                    .expect("LLVM IR builder");
                self.builder.build_return(None).expect("LLVM IR builder");
            }
            "simd_f64x4_dot_off" => {
                for attr_name in ["alwaysinline", "nounwind", "willreturn", "mustprogress"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    let attr = self.context.create_enum_attribute(kind, 0);
                    function.add_attribute(inkwell::attributes::AttributeLoc::Function, attr);
                }
                for p_idx in [0u32, 2u32] {
                    for attr_name in ["readonly", "nocapture"] {
                        let kind =
                            inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                        let attr = self.context.create_enum_attribute(kind, 0);
                        function
                            .add_attribute(inkwell::attributes::AttributeLoc::Param(p_idx), attr);
                    }
                }
                let ptr_a = function.get_nth_param(0).unwrap().into_pointer_value();
                let off_a = function.get_nth_param(1).unwrap().into_int_value();
                let ptr_b = function.get_nth_param(2).unwrap().into_pointer_value();
                let off_b = function.get_nth_param(3).unwrap().into_int_value();
                let f64_ty = self.context.f64_type();
                let v4f64 = f64_ty.vec_type(4);
                let pa = unsafe {
                    self.builder
                        .build_in_bounds_gep(f64_ty, ptr_a, &[off_a], "pa")
                        .expect("LLVM IR builder")
                };
                let pb = unsafe {
                    self.builder
                        .build_in_bounds_gep(f64_ty, ptr_b, &[off_b], "pb")
                        .expect("LLVM IR builder")
                };
                let va_val = self
                    .builder
                    .build_load(v4f64, pa, "va")
                    .expect("LLVM IR builder");
                let _ = va_val.as_instruction_value().unwrap().set_alignment(8);
                let va = va_val.into_vector_value();
                let vb_val = self
                    .builder
                    .build_load(v4f64, pb, "vb")
                    .expect("LLVM IR builder");
                let _ = vb_val.as_instruction_value().unwrap().set_alignment(8);
                let vb = vb_val.into_vector_value();
                let prod = self
                    .builder
                    .build_float_mul(va, vb, "vprod")
                    .expect("LLVM IR builder");
                let i32_ty = self.context.i32_type();
                let e0 = self
                    .builder
                    .build_extract_element(prod, i32_ty.const_int(0, false), "e0")
                    .expect("LLVM IR builder")
                    .into_float_value();
                let e1 = self
                    .builder
                    .build_extract_element(prod, i32_ty.const_int(1, false), "e1")
                    .expect("LLVM IR builder")
                    .into_float_value();
                let e2 = self
                    .builder
                    .build_extract_element(prod, i32_ty.const_int(2, false), "e2")
                    .expect("LLVM IR builder")
                    .into_float_value();
                let e3 = self
                    .builder
                    .build_extract_element(prod, i32_ty.const_int(3, false), "e3")
                    .expect("LLVM IR builder")
                    .into_float_value();
                let s01 = self
                    .builder
                    .build_float_add(e0, e1, "s01")
                    .expect("LLVM IR builder");
                let s23 = self
                    .builder
                    .build_float_add(e2, e3, "s23")
                    .expect("LLVM IR builder");
                let sum = self
                    .builder
                    .build_float_add(s01, s23, "simd_dot4_off")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&sum))
                    .expect("LLVM IR builder");
            }
            "simd_f64x4_dot_at" => {
                for attr_name in ["alwaysinline", "nounwind", "willreturn", "mustprogress"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    let attr = self.context.create_enum_attribute(kind, 0);
                    function.add_attribute(inkwell::attributes::AttributeLoc::Function, attr);
                }
                for p_idx in [0u32, 1u32] {
                    for attr_name in ["readonly", "nocapture"] {
                        let kind =
                            inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                        let attr = self.context.create_enum_attribute(kind, 0);
                        function
                            .add_attribute(inkwell::attributes::AttributeLoc::Param(p_idx), attr);
                    }
                }
                let ptr_a = function.get_nth_param(0).unwrap().into_pointer_value();
                let ptr_b = function.get_nth_param(1).unwrap().into_pointer_value();
                let idx = function.get_nth_param(2).unwrap().into_int_value();
                let f64_ty = self.context.f64_type();
                let v4f64 = f64_ty.vec_type(4);
                let pa = unsafe {
                    self.builder
                        .build_in_bounds_gep(f64_ty, ptr_a, &[idx], "pa")
                        .expect("LLVM IR builder")
                };
                let pb = unsafe {
                    self.builder
                        .build_in_bounds_gep(f64_ty, ptr_b, &[idx], "pb")
                        .expect("LLVM IR builder")
                };
                let va_val = self
                    .builder
                    .build_load(v4f64, pa, "va")
                    .expect("LLVM IR builder");
                let _ = va_val.as_instruction_value().unwrap().set_alignment(8);
                let va = va_val.into_vector_value();
                let vb_val = self
                    .builder
                    .build_load(v4f64, pb, "vb")
                    .expect("LLVM IR builder");
                let _ = vb_val.as_instruction_value().unwrap().set_alignment(8);
                let vb = vb_val.into_vector_value();
                let prod = self
                    .builder
                    .build_float_mul(va, vb, "vprod")
                    .expect("LLVM IR builder");
                let i32_ty = self.context.i32_type();
                let e0 = self
                    .builder
                    .build_extract_element(prod, i32_ty.const_int(0, false), "e0")
                    .expect("LLVM IR builder")
                    .into_float_value();
                let e1 = self
                    .builder
                    .build_extract_element(prod, i32_ty.const_int(1, false), "e1")
                    .expect("LLVM IR builder")
                    .into_float_value();
                let e2 = self
                    .builder
                    .build_extract_element(prod, i32_ty.const_int(2, false), "e2")
                    .expect("LLVM IR builder")
                    .into_float_value();
                let e3 = self
                    .builder
                    .build_extract_element(prod, i32_ty.const_int(3, false), "e3")
                    .expect("LLVM IR builder")
                    .into_float_value();
                let s01 = self
                    .builder
                    .build_float_add(e0, e1, "s01")
                    .expect("LLVM IR builder");
                let s23 = self
                    .builder
                    .build_float_add(e2, e3, "s23")
                    .expect("LLVM IR builder");
                let sum = self
                    .builder
                    .build_float_add(s01, s23, "simd_dot4")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&sum))
                    .expect("LLVM IR builder");
            }
            "simd_f64_dot" => {
                for attr_name in ["nounwind", "willreturn", "mustprogress"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    let attr = self.context.create_enum_attribute(kind, 0);
                    function.add_attribute(inkwell::attributes::AttributeLoc::Function, attr);
                }
                for p_idx in 0..2u32 {
                    for attr_name in ["noalias", "readonly", "nocapture"] {
                        let kind =
                            inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                        let attr = self.context.create_enum_attribute(kind, 0);
                        function
                            .add_attribute(inkwell::attributes::AttributeLoc::Param(p_idx), attr);
                    }
                }
                let ptr_a = function.get_nth_param(0).unwrap().into_pointer_value();
                let ptr_b = function.get_nth_param(1).unwrap().into_pointer_value();
                let n_i32 = function.get_nth_param(2).unwrap().into_int_value();
                let i64_ty = self.context.i64_type();
                let i32_ty = self.context.i32_type();
                let f64_ty = self.context.f64_type();
                let v8f64 = f64_ty.vec_type(8);
                let fmuladd_v8 = self
                    .module
                    .get_function("llvm.fmuladd.v8f64")
                    .unwrap_or_else(|| {
                        let fn_ty =
                            v8f64.fn_type(&[v8f64.into(), v8f64.into(), v8f64.into()], false);
                        self.module.add_function("llvm.fmuladd.v8f64", fn_ty, None)
                    });
                let n = self
                    .builder
                    .build_int_s_extend(n_i32, i64_ty, "n64")
                    .expect("LLVM IR builder");
                let zero_v = v8f64.const_zero();
                let entry_bb = self.builder.get_insert_block().unwrap();
                let aligned_cond_bb = self.context.append_basic_block(function, "dot.avcond");
                let aligned_body_bb = self.context.append_basic_block(function, "dot.avbody");
                let unaligned_cond_bb = self.context.append_basic_block(function, "dot.uvcond");
                let unaligned_body_bb = self.context.append_basic_block(function, "dot.uvbody");
                let reduce_bb = self.context.append_basic_block(function, "dot.reduce");
                let tail_cond_bb = self.context.append_basic_block(function, "dot.tcond");
                let tail_body_bb = self.context.append_basic_block(function, "dot.tbody");
                let exit_bb = self.context.append_basic_block(function, "dot.exit");

                let pa_int = self
                    .builder
                    .build_ptr_to_int(ptr_a, i64_ty, "pa_int")
                    .expect("LLVM IR builder");
                let pb_int = self
                    .builder
                    .build_ptr_to_int(ptr_b, i64_ty, "pb_int")
                    .expect("LLVM IR builder");
                let ptr_or = self
                    .builder
                    .build_or(pa_int, pb_int, "ptr_or")
                    .expect("LLVM IR builder");
                let ptr_low = self
                    .builder
                    .build_and(ptr_or, i64_ty.const_int(63, false), "ptr_low64")
                    .expect("LLVM IR builder");
                let is_aligned64 = self
                    .builder
                    .build_int_compare(
                        inkwell::IntPredicate::EQ,
                        ptr_low,
                        i64_ty.const_zero(),
                        "is_aligned64",
                    )
                    .expect("LLVM IR builder");
                self.builder
                    .build_conditional_branch(is_aligned64, aligned_cond_bb, unaligned_cond_bb)
                    .expect("LLVM IR builder");

                let emit_vec_loop = |cond_bb: inkwell::basic_block::BasicBlock<'ctx>,
                                     body_bb: inkwell::basic_block::BasicBlock<'ctx>,
                                     align: u32| {
                    self.builder.position_at_end(cond_bb);
                    let pk = self
                        .builder
                        .build_phi(i64_ty, "k")
                        .expect("LLVM IR builder");
                    let pa0 = self
                        .builder
                        .build_phi(v8f64, "a0")
                        .expect("LLVM IR builder");
                    let pa1 = self
                        .builder
                        .build_phi(v8f64, "a1")
                        .expect("LLVM IR builder");
                    let pa2 = self
                        .builder
                        .build_phi(v8f64, "a2")
                        .expect("LLVM IR builder");
                    let pa3 = self
                        .builder
                        .build_phi(v8f64, "a3")
                        .expect("LLVM IR builder");
                    pk.add_incoming(&[(&i64_ty.const_zero(), entry_bb)]);
                    pa0.add_incoming(&[(&zero_v, entry_bb)]);
                    pa1.add_incoming(&[(&zero_v, entry_bb)]);
                    pa2.add_incoming(&[(&zero_v, entry_bb)]);
                    pa3.add_incoming(&[(&zero_v, entry_bb)]);
                    let kv = pk.as_basic_value().into_int_value();
                    let k32 = self
                        .builder
                        .build_int_add(kv, i64_ty.const_int(32, false), "k32")
                        .expect("LLVM IR builder");
                    let vcond = self
                        .builder
                        .build_int_compare(inkwell::IntPredicate::SLE, k32, n, "vcond")
                        .expect("LLVM IR builder");
                    self.builder
                        .build_conditional_branch(vcond, body_bb, reduce_bb)
                        .expect("LLVM IR builder");

                    self.builder.position_at_end(body_bb);
                    let mut next_accs = Vec::with_capacity(4);
                    let cur_accs = [
                        pa0.as_basic_value().into_vector_value(),
                        pa1.as_basic_value().into_vector_value(),
                        pa2.as_basic_value().into_vector_value(),
                        pa3.as_basic_value().into_vector_value(),
                    ];
                    for lane in 0..4u64 {
                        let off = self
                            .builder
                            .build_int_add(kv, i64_ty.const_int(lane * 8, false), "off")
                            .expect("LLVM IR builder");
                        let pa = unsafe {
                            self.builder
                                .build_in_bounds_gep(f64_ty, ptr_a, &[off], "pa")
                                .expect("LLVM IR builder")
                        };
                        let pb = unsafe {
                            self.builder
                                .build_in_bounds_gep(f64_ty, ptr_b, &[off], "pb")
                                .expect("LLVM IR builder")
                        };
                        let va = self
                            .builder
                            .build_load(v8f64, pa, "va")
                            .expect("LLVM IR builder");
                        let _ = va.as_instruction_value().unwrap().set_alignment(align);
                        let vb = self
                            .builder
                            .build_load(v8f64, pb, "vb")
                            .expect("LLVM IR builder");
                        let _ = vb.as_instruction_value().unwrap().set_alignment(align);
                        let sumv = self
                            .builder
                            .build_call(
                                fmuladd_v8,
                                &[va.into(), vb.into(), cur_accs[lane as usize].into()],
                                "vfma",
                            )
                            .expect("LLVM IR builder")
                            .try_as_basic_value()
                            .basic()
                            .unwrap()
                            .into_vector_value();
                        next_accs.push(sumv);
                    }
                    pk.add_incoming(&[(&k32, body_bb)]);
                    pa0.add_incoming(&[(&next_accs[0], body_bb)]);
                    pa1.add_incoming(&[(&next_accs[1], body_bb)]);
                    pa2.add_incoming(&[(&next_accs[2], body_bb)]);
                    pa3.add_incoming(&[(&next_accs[3], body_bb)]);
                    self.builder
                        .build_unconditional_branch(cond_bb)
                        .expect("LLVM IR builder");
                    (kv, pa0, pa1, pa2, pa3)
                };

                let (ak, aa0, aa1, aa2, aa3) = emit_vec_loop(aligned_cond_bb, aligned_body_bb, 64);
                let (uk, ua0, ua1, ua2, ua3) =
                    emit_vec_loop(unaligned_cond_bb, unaligned_body_bb, 8);

                self.builder.position_at_end(reduce_bb);
                let phi_k_red = self
                    .builder
                    .build_phi(i64_ty, "k_red")
                    .expect("LLVM IR builder");
                phi_k_red.add_incoming(&[(&ak, aligned_cond_bb), (&uk, unaligned_cond_bb)]);
                let k_val = phi_k_red.as_basic_value().into_int_value();
                let phi_a0 = self
                    .builder
                    .build_phi(v8f64, "r0")
                    .expect("LLVM IR builder");
                let phi_a1 = self
                    .builder
                    .build_phi(v8f64, "r1")
                    .expect("LLVM IR builder");
                let phi_a2 = self
                    .builder
                    .build_phi(v8f64, "r2")
                    .expect("LLVM IR builder");
                let phi_a3 = self
                    .builder
                    .build_phi(v8f64, "r3")
                    .expect("LLVM IR builder");
                let aa0_v = aa0.as_basic_value();
                let ua0_v = ua0.as_basic_value();
                let aa1_v = aa1.as_basic_value();
                let ua1_v = ua1.as_basic_value();
                let aa2_v = aa2.as_basic_value();
                let ua2_v = ua2.as_basic_value();
                let aa3_v = aa3.as_basic_value();
                let ua3_v = ua3.as_basic_value();
                phi_a0.add_incoming(&[(&aa0_v, aligned_cond_bb), (&ua0_v, unaligned_cond_bb)]);
                phi_a1.add_incoming(&[(&aa1_v, aligned_cond_bb), (&ua1_v, unaligned_cond_bb)]);
                phi_a2.add_incoming(&[(&aa2_v, aligned_cond_bb), (&ua2_v, unaligned_cond_bb)]);
                phi_a3.add_incoming(&[(&aa3_v, aligned_cond_bb), (&ua3_v, unaligned_cond_bb)]);
                let v01 = self
                    .builder
                    .build_float_add(
                        phi_a0.as_basic_value().into_vector_value(),
                        phi_a1.as_basic_value().into_vector_value(),
                        "v01",
                    )
                    .expect("LLVM IR builder");
                let v23 = self
                    .builder
                    .build_float_add(
                        phi_a2.as_basic_value().into_vector_value(),
                        phi_a3.as_basic_value().into_vector_value(),
                        "v23",
                    )
                    .expect("LLVM IR builder");
                let vtot = self
                    .builder
                    .build_float_add(v01, v23, "vtot")
                    .expect("LLVM IR builder");
                let mut elems = Vec::with_capacity(8);
                for idx in 0..8u64 {
                    elems.push(
                        self.builder
                            .build_extract_element(vtot, i32_ty.const_int(idx, false), "el")
                            .expect("LLVM IR builder")
                            .into_float_value(),
                    );
                }
                let r01 = self
                    .builder
                    .build_float_add(elems[0], elems[1], "r01")
                    .expect("LLVM IR builder");
                let r23 = self
                    .builder
                    .build_float_add(elems[2], elems[3], "r23")
                    .expect("LLVM IR builder");
                let r45 = self
                    .builder
                    .build_float_add(elems[4], elems[5], "r45")
                    .expect("LLVM IR builder");
                let r67 = self
                    .builder
                    .build_float_add(elems[6], elems[7], "r67")
                    .expect("LLVM IR builder");
                let r03 = self
                    .builder
                    .build_float_add(r01, r23, "r03")
                    .expect("LLVM IR builder");
                let r47 = self
                    .builder
                    .build_float_add(r45, r67, "r47")
                    .expect("LLVM IR builder");
                let init_sum = self
                    .builder
                    .build_float_add(r03, r47, "rsum")
                    .expect("LLVM IR builder");
                self.builder
                    .build_unconditional_branch(tail_cond_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(tail_cond_bb);
                let phi_tk = self
                    .builder
                    .build_phi(i64_ty, "tk")
                    .expect("LLVM IR builder");
                let phi_ts = self
                    .builder
                    .build_phi(f64_ty, "ts")
                    .expect("LLVM IR builder");
                phi_tk.add_incoming(&[(&k_val, reduce_bb)]);
                phi_ts.add_incoming(&[(&init_sum, reduce_bb)]);
                let tk_val = phi_tk.as_basic_value().into_int_value();
                let ts_val = phi_ts.as_basic_value().into_float_value();
                let tcond = self
                    .builder
                    .build_int_compare(inkwell::IntPredicate::SLT, tk_val, n, "tcond")
                    .expect("LLVM IR builder");
                self.builder
                    .build_conditional_branch(tcond, tail_body_bb, exit_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(tail_body_bb);
                let tpa = unsafe {
                    self.builder
                        .build_in_bounds_gep(f64_ty, ptr_a, &[tk_val], "tpa")
                        .expect("LLVM IR builder")
                };
                let tpb = unsafe {
                    self.builder
                        .build_in_bounds_gep(f64_ty, ptr_b, &[tk_val], "tpb")
                        .expect("LLVM IR builder")
                };
                let tva = self
                    .builder
                    .build_load(f64_ty, tpa, "tva")
                    .expect("LLVM IR builder")
                    .into_float_value();
                let tvb = self
                    .builder
                    .build_load(f64_ty, tpb, "tvb")
                    .expect("LLVM IR builder")
                    .into_float_value();
                let tprod = self
                    .builder
                    .build_float_mul(tva, tvb, "tprod")
                    .expect("LLVM IR builder");
                let tnext_s = self
                    .builder
                    .build_float_add(ts_val, tprod, "tnext_s")
                    .expect("LLVM IR builder");
                let tnext_k = self
                    .builder
                    .build_int_add(tk_val, i64_ty.const_int(1, false), "tnext_k")
                    .expect("LLVM IR builder");
                phi_tk.add_incoming(&[(&tnext_k, tail_body_bb)]);
                phi_ts.add_incoming(&[(&tnext_s, tail_body_bb)]);
                self.builder
                    .build_unconditional_branch(tail_cond_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(exit_bb);
                self.builder
                    .build_return(Some(&ts_val))
                    .expect("LLVM IR builder");
            }
            "simd_f64_conv1d4" => {
                for attr_name in ["nounwind", "willreturn", "mustprogress"] {
                    let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                    let attr = self.context.create_enum_attribute(kind, 0);
                    function.add_attribute(inkwell::attributes::AttributeLoc::Function, attr);
                }
                for p_idx in 0..2u32 {
                    for attr_name in ["noalias", "readonly", "nocapture"] {
                        let kind =
                            inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
                        let attr = self.context.create_enum_attribute(kind, 0);
                        function
                            .add_attribute(inkwell::attributes::AttributeLoc::Param(p_idx), attr);
                    }
                }
                let ptr_sig = function.get_nth_param(0).unwrap().into_pointer_value();
                let ptr_ker = function.get_nth_param(1).unwrap().into_pointer_value();
                let n_i32 = function.get_nth_param(2).unwrap().into_int_value();
                let i64_ty = self.context.i64_type();
                let i32_ty = self.context.i32_type();
                let f64_ty = self.context.f64_type();
                let v8f64 = f64_ty.vec_type(8);
                let n = self
                    .builder
                    .build_int_s_extend(n_i32, i64_ty, "n64")
                    .expect("LLVM IR builder");
                let zero_n = self
                    .builder
                    .build_int_compare(
                        inkwell::IntPredicate::SLE,
                        n,
                        i64_ty.const_zero(),
                        "conv_empty",
                    )
                    .expect("LLVM IR builder");
                let empty_bb = self.context.append_basic_block(function, "conv_early_zero");
                let start_bb = self.context.append_basic_block(function, "conv_start");
                self.builder
                    .build_conditional_branch(zero_n, empty_bb, start_bb)
                    .expect("LLVM IR builder");
                self.builder.position_at_end(empty_bb);
                self.builder
                    .build_return(Some(&f64_ty.const_float(0.0)))
                    .expect("LLVM IR builder");

                self.builder.position_at_end(start_bb);
                let mut ks = Vec::with_capacity(4);
                for t in 0..4u64 {
                    let kp = unsafe {
                        self.builder
                            .build_in_bounds_gep(
                                f64_ty,
                                ptr_ker,
                                &[i64_ty.const_int(t, false)],
                                "kp",
                            )
                            .expect("LLVM IR builder")
                    };
                    let kv = self
                        .builder
                        .build_load(f64_ty, kp, "kv")
                        .expect("LLVM IR builder")
                        .into_float_value();
                    ks.push(kv);
                }
                let small_n = self
                    .builder
                    .build_int_compare(
                        inkwell::IntPredicate::SLT,
                        n,
                        i64_ty.const_int(4, false),
                        "conv_small",
                    )
                    .expect("LLVM IR builder");
                let small_cond_bb = self.context.append_basic_block(function, "c1d.scond");
                let small_body_bb = self.context.append_basic_block(function, "c1d.sbody");
                let fast_bb = self.context.append_basic_block(function, "c1d.fast");
                let vcond_bb = self.context.append_basic_block(function, "c1d.vcond");
                let vbody_bb = self.context.append_basic_block(function, "c1d.vbody");
                let reduce_bb = self.context.append_basic_block(function, "c1d.reduce");
                let tcond_bb = self.context.append_basic_block(function, "c1d.tcond");
                let tbody_bb = self.context.append_basic_block(function, "c1d.tbody");
                let exit_bb = self.context.append_basic_block(function, "c1d.exit");
                self.builder
                    .build_conditional_branch(small_n, small_cond_bb, fast_bb)
                    .expect("LLVM IR builder");

                // Small path (1 <= n < 4): direct scalar convolution
                self.builder.position_at_end(small_cond_bb);
                let phi_sk = self
                    .builder
                    .build_phi(i64_ty, "sk")
                    .expect("LLVM IR builder");
                let phi_ssum = self
                    .builder
                    .build_phi(f64_ty, "ssum")
                    .expect("LLVM IR builder");
                phi_sk.add_incoming(&[(&i64_ty.const_zero(), start_bb)]);
                phi_ssum.add_incoming(&[(&f64_ty.const_float(0.0), start_bb)]);
                let sk_val = phi_sk.as_basic_value().into_int_value();
                let scond = self
                    .builder
                    .build_int_compare(inkwell::IntPredicate::SLT, sk_val, n, "scond")
                    .expect("LLVM IR builder");
                self.builder
                    .build_conditional_branch(scond, small_body_bb, exit_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(small_body_bb);
                let mut acc_s = phi_ssum.as_basic_value().into_float_value();
                for t in 0..4u64 {
                    let off = self
                        .builder
                        .build_int_add(sk_val, i64_ty.const_int(t, false), "soff")
                        .expect("LLVM IR builder");
                    let ps = unsafe {
                        self.builder
                            .build_in_bounds_gep(f64_ty, ptr_sig, &[off], "sps")
                            .expect("LLVM IR builder")
                    };
                    let sv = self
                        .builder
                        .build_load(f64_ty, ps, "ssv")
                        .expect("LLVM IR builder")
                        .into_float_value();
                    let sp = self
                        .builder
                        .build_float_mul(sv, ks[t as usize], "sp")
                        .expect("LLVM IR builder");
                    acc_s = self
                        .builder
                        .build_float_add(acc_s, sp, "sa")
                        .expect("LLVM IR builder");
                }
                let sk_next = self
                    .builder
                    .build_int_add(sk_val, i64_ty.const_int(1, false), "sk_next")
                    .expect("LLVM IR builder");
                phi_sk.add_incoming(&[(&sk_next, small_body_bb)]);
                phi_ssum.add_incoming(&[(&acc_s, small_body_bb)]);
                self.builder
                    .build_unconditional_branch(small_cond_bb)
                    .expect("LLVM IR builder");

                // Fast path (n >= 4): algebraic interior fold
                // sum_{i=0}^{n-1} sum_{t=0}^3 s[i+t]*k[t]
                //   = s[0]*k0 + s[1]*(k0+k1) + s[2]*(k0+k1+k2)
                //     + (sum_{j=3}^{n-1} s[j])*(k0+k1+k2+k3)
                //     + s[n]*(k1+k2+k3) + s[n+1]*(k2+k3) + s[n+2]*k3
                self.builder.position_at_end(fast_bb);
                let load_sig = |idx: inkwell::values::IntValue<'ctx>| {
                    let ps = unsafe {
                        self.builder
                            .build_in_bounds_gep(f64_ty, ptr_sig, &[idx], "bps")
                            .expect("LLVM IR builder")
                    };
                    self.builder
                        .build_load(f64_ty, ps, "bsv")
                        .expect("LLVM IR builder")
                        .into_float_value()
                };
                let k01 = self
                    .builder
                    .build_float_add(ks[0], ks[1], "k01")
                    .expect("LLVM IR builder");
                let k012 = self
                    .builder
                    .build_float_add(k01, ks[2], "k012")
                    .expect("LLVM IR builder");
                let k_sum = self
                    .builder
                    .build_float_add(k012, ks[3], "ksum")
                    .expect("LLVM IR builder");
                let k23 = self
                    .builder
                    .build_float_add(ks[2], ks[3], "k23")
                    .expect("LLVM IR builder");
                let k123 = self
                    .builder
                    .build_float_add(ks[1], k23, "k123")
                    .expect("LLVM IR builder");
                let n1 = self
                    .builder
                    .build_int_add(n, i64_ty.const_int(1, false), "n1")
                    .expect("LLVM IR builder");
                let n2 = self
                    .builder
                    .build_int_add(n, i64_ty.const_int(2, false), "n2")
                    .expect("LLVM IR builder");
                let b0 = self
                    .builder
                    .build_float_mul(load_sig(i64_ty.const_zero()), ks[0], "b0")
                    .expect("LLVM IR builder");
                let b1 = self
                    .builder
                    .build_float_mul(load_sig(i64_ty.const_int(1, false)), k01, "b1")
                    .expect("LLVM IR builder");
                let b2 = self
                    .builder
                    .build_float_mul(load_sig(i64_ty.const_int(2, false)), k012, "b2")
                    .expect("LLVM IR builder");
                let b3 = self
                    .builder
                    .build_float_mul(load_sig(n), k123, "b3")
                    .expect("LLVM IR builder");
                let b4 = self
                    .builder
                    .build_float_mul(load_sig(n1), k23, "b4")
                    .expect("LLVM IR builder");
                let b5 = self
                    .builder
                    .build_float_mul(load_sig(n2), ks[3], "b5")
                    .expect("LLVM IR builder");
                let b01 = self
                    .builder
                    .build_float_add(b0, b1, "b01")
                    .expect("LLVM IR builder");
                let b23 = self
                    .builder
                    .build_float_add(b2, b3, "b23")
                    .expect("LLVM IR builder");
                let b45 = self
                    .builder
                    .build_float_add(b4, b5, "b45")
                    .expect("LLVM IR builder");
                let b03 = self
                    .builder
                    .build_float_add(b01, b23, "b03")
                    .expect("LLVM IR builder");
                let bnd_sum = self
                    .builder
                    .build_float_add(b03, b45, "bnd_sum")
                    .expect("LLVM IR builder");
                let zero_v = v8f64.const_zero();
                self.builder
                    .build_unconditional_branch(vcond_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(vcond_bb);
                let phi_j = self
                    .builder
                    .build_phi(i64_ty, "j")
                    .expect("LLVM IR builder");
                let phi_vacc = self
                    .builder
                    .build_phi(v8f64, "vacc")
                    .expect("LLVM IR builder");
                phi_j.add_incoming(&[(&i64_ty.const_int(3, false), fast_bb)]);
                phi_vacc.add_incoming(&[(&zero_v, fast_bb)]);
                let j_val = phi_j.as_basic_value().into_int_value();
                let j8 = self
                    .builder
                    .build_int_add(j_val, i64_ty.const_int(8, false), "j8")
                    .expect("LLVM IR builder");
                let vcond = self
                    .builder
                    .build_int_compare(inkwell::IntPredicate::SLE, j8, n, "vcond")
                    .expect("LLVM IR builder");
                self.builder
                    .build_conditional_branch(vcond, vbody_bb, reduce_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(vbody_bb);
                let ps = unsafe {
                    self.builder
                        .build_in_bounds_gep(f64_ty, ptr_sig, &[j_val], "ps")
                        .expect("LLVM IR builder")
                };
                let vs = self
                    .builder
                    .build_load(v8f64, ps, "vs")
                    .expect("LLVM IR builder")
                    .into_vector_value();
                let _ = vs.as_instruction_value().unwrap().set_alignment(8);
                let next_vacc = self
                    .builder
                    .build_float_add(phi_vacc.as_basic_value().into_vector_value(), vs, "vadd")
                    .expect("LLVM IR builder");
                phi_j.add_incoming(&[(&j8, vbody_bb)]);
                phi_vacc.add_incoming(&[(&next_vacc, vbody_bb)]);
                self.builder
                    .build_unconditional_branch(vcond_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(reduce_bb);
                let vtot = phi_vacc.as_basic_value().into_vector_value();
                let mut elems = Vec::with_capacity(8);
                for idx in 0..8u64 {
                    elems.push(
                        self.builder
                            .build_extract_element(vtot, i32_ty.const_int(idx, false), "el")
                            .expect("LLVM IR builder")
                            .into_float_value(),
                    );
                }
                let r01 = self
                    .builder
                    .build_float_add(elems[0], elems[1], "r01")
                    .expect("LLVM IR builder");
                let r23 = self
                    .builder
                    .build_float_add(elems[2], elems[3], "r23")
                    .expect("LLVM IR builder");
                let r45 = self
                    .builder
                    .build_float_add(elems[4], elems[5], "r45")
                    .expect("LLVM IR builder");
                let r67 = self
                    .builder
                    .build_float_add(elems[6], elems[7], "r67")
                    .expect("LLVM IR builder");
                let r03 = self
                    .builder
                    .build_float_add(r01, r23, "r03")
                    .expect("LLVM IR builder");
                let r47 = self
                    .builder
                    .build_float_add(r45, r67, "r47")
                    .expect("LLVM IR builder");
                let vec_sum = self
                    .builder
                    .build_float_add(r03, r47, "c1d_vsum")
                    .expect("LLVM IR builder");
                self.builder
                    .build_unconditional_branch(tcond_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(tcond_bb);
                let phi_tj = self
                    .builder
                    .build_phi(i64_ty, "tj")
                    .expect("LLVM IR builder");
                let phi_tsum = self
                    .builder
                    .build_phi(f64_ty, "tsum")
                    .expect("LLVM IR builder");
                phi_tj.add_incoming(&[(&j_val, reduce_bb)]);
                phi_tsum.add_incoming(&[(&vec_sum, reduce_bb)]);
                let tj_val = phi_tj.as_basic_value().into_int_value();
                let tcond = self
                    .builder
                    .build_int_compare(inkwell::IntPredicate::SLT, tj_val, n, "tcond")
                    .expect("LLVM IR builder");
                let fast_done_bb = self.context.append_basic_block(function, "c1d.fdone");
                self.builder
                    .build_conditional_branch(tcond, tbody_bb, fast_done_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(tbody_bb);
                let tsv = load_sig(tj_val);
                let acc_t = self
                    .builder
                    .build_float_add(phi_tsum.as_basic_value().into_float_value(), tsv, "ta")
                    .expect("LLVM IR builder");
                let tj_next = self
                    .builder
                    .build_int_add(tj_val, i64_ty.const_int(1, false), "tj_next")
                    .expect("LLVM IR builder");
                phi_tj.add_incoming(&[(&tj_next, tbody_bb)]);
                phi_tsum.add_incoming(&[(&acc_t, tbody_bb)]);
                self.builder
                    .build_unconditional_branch(tcond_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(fast_done_bb);
                let interior_scaled = self
                    .builder
                    .build_float_mul(
                        phi_tsum.as_basic_value().into_float_value(),
                        k_sum,
                        "int_scaled",
                    )
                    .expect("LLVM IR builder");
                let fast_total = self
                    .builder
                    .build_float_add(interior_scaled, bnd_sum, "fast_total")
                    .expect("LLVM IR builder");
                self.builder
                    .build_unconditional_branch(exit_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(exit_bb);
                let phi_ret = self
                    .builder
                    .build_phi(f64_ty, "conv_total")
                    .expect("LLVM IR builder");
                phi_ret.add_incoming(&[
                    (&phi_ssum.as_basic_value().into_float_value(), small_cond_bb),
                    (&fast_total, fast_done_bb),
                ]);
                self.builder
                    .build_return(Some(&phi_ret.as_basic_value()))
                    .expect("LLVM IR builder");
            }
            "str_byte_at" => {
                let ptr = function.get_nth_param(0).unwrap().into_pointer_value();
                let idx = function.get_nth_param(1).unwrap().into_int_value();
                let i8_ty = self.context.i8_type();
                let i32_ty = self.context.i32_type();
                let is_null = self
                    .builder
                    .build_is_null(ptr, "str_byte_null")
                    .expect("LLVM IR builder");
                let is_neg = self
                    .builder
                    .build_int_compare(
                        inkwell::IntPredicate::SLT,
                        idx,
                        idx.get_type().const_zero(),
                        "str_byte_neg",
                    )
                    .expect("LLVM IR builder");
                let invalid = self
                    .builder
                    .build_or(is_null, is_neg, "str_byte_invalid")
                    .expect("LLVM IR builder");
                let invalid_bb = self
                    .context
                    .append_basic_block(function, "str_byte_invalid_bb");
                let ok_bb = self.context.append_basic_block(function, "str_byte_ok");
                self.builder
                    .build_conditional_branch(invalid, invalid_bb, ok_bb)
                    .expect("LLVM IR builder");
                self.builder.position_at_end(invalid_bb);
                self.builder
                    .build_return(Some(&i32_ty.const_zero()))
                    .expect("LLVM IR builder");
                self.builder.position_at_end(ok_bb);
                let byte_ptr = unsafe {
                    self.builder
                        .build_in_bounds_gep(i8_ty, ptr, &[idx], "str_byte_ptr")
                        .expect("LLVM IR builder")
                };
                let byte_val = self
                    .builder
                    .build_load(i8_ty, byte_ptr, "str_byte")
                    .expect("LLVM IR builder")
                    .into_int_value();
                let zext = self
                    .builder
                    .build_int_z_extend(byte_val, i32_ty, "str_byte_i32")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&zext))
                    .expect("LLVM IR builder");
            }
            "str_len" => {
                let ptr = function.get_nth_param(0).unwrap().into_pointer_value();
                let i32_ty = self.context.i32_type();
                let is_null = self
                    .builder
                    .build_is_null(ptr, "str_null")
                    .expect("LLVM IR builder");
                let null_bb = self.context.append_basic_block(function, "str_len_null");
                let ok_bb = self.context.append_basic_block(function, "str_len_ok");
                self.builder
                    .build_conditional_branch(is_null, null_bb, ok_bb)
                    .expect("LLVM IR builder");
                self.builder.position_at_end(null_bb);
                self.builder
                    .build_return(Some(&i32_ty.const_zero()))
                    .expect("LLVM IR builder");
                self.builder.position_at_end(ok_bb);
                let strlen = self.get_strlen();
                let len_call = self
                    .builder
                    .build_call(strlen, &[ptr.into()], "strlen")
                    .expect("LLVM IR builder");
                let len64 = len_call
                    .try_as_basic_value()
                    .basic()
                    .unwrap()
                    .into_int_value();
                let len32 = self
                    .builder
                    .build_int_truncate(len64, i32_ty, "str_len_i32")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&len32))
                    .expect("LLVM IR builder");
            }
            "native_write_file" => {
                self.emit_native_file_write(function, "wb", "mode_wb");
            }
            "native_append_file" => {
                self.emit_native_file_write(function, "ab", "mode_ab");
            }
            "native_read_file" => {
                self.emit_native_file_read(function);
            }
            "native_link_ll" => {
                let ll_ptr = function.get_nth_param(0).unwrap().into_pointer_value();
                let bin_ptr = function.get_nth_param(1).unwrap().into_pointer_value();
                let i32_ty = self.context.i32_type();
                let i64_ty = self.context.i64_type();
                let void_ty = self.context.void_type();
                let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
                let ptr_ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());

                let fork_fn = self.get_or_declare_c_fn("fork", i32_ty.fn_type(&[], false));
                let execvp_fn = self.get_or_declare_c_fn(
                    "execvp",
                    i32_ty.fn_type(&[ptr_ty.into(), ptr_ptr_ty.into()], false),
                );
                let exit_fn =
                    self.get_or_declare_c_fn("_exit", void_ty.fn_type(&[i32_ty.into()], false));
                let waitpid_fn = self.get_or_declare_c_fn(
                    "waitpid",
                    i32_ty.fn_type(
                        &[
                            i32_ty.into(),
                            self.context
                                .ptr_type(inkwell::AddressSpace::default())
                                .into(),
                            i32_ty.into(),
                        ],
                        false,
                    ),
                );

                let arg_clang = self
                    .builder
                    .build_global_string_ptr("clang", "arg_clang")
                    .expect("LLVM IR builder")
                    .as_pointer_value();
                let arg_o3 = self
                    .builder
                    .build_global_string_ptr("-O3", "arg_o3")
                    .expect("LLVM IR builder")
                    .as_pointer_value();
                let arg_no_warn = self
                    .builder
                    .build_global_string_ptr("-Wno-override-module", "arg_nowarn")
                    .expect("LLVM IR builder")
                    .as_pointer_value();
                let arg_dash_o = self
                    .builder
                    .build_global_string_ptr("-o", "arg_dash_o")
                    .expect("LLVM IR builder")
                    .as_pointer_value();

                let child_bb = self.context.append_basic_block(function, "link_child");
                let parent_bb = self.context.append_basic_block(function, "link_parent");
                let err_bb = self.context.append_basic_block(function, "link_err");
                let wait_bb = self.context.append_basic_block(function, "link_wait");
                let fork_bb = self.context.append_basic_block(function, "link_fork");
                let ll_null = self
                    .builder
                    .build_is_null(ll_ptr, "ll_null")
                    .expect("LLVM IR builder");
                let bin_null = self
                    .builder
                    .build_is_null(bin_ptr, "bin_null")
                    .expect("LLVM IR builder");
                let any_null = self
                    .builder
                    .build_or(ll_null, bin_null, "link_arg_null")
                    .expect("LLVM IR builder");
                self.builder
                    .build_conditional_branch(any_null, err_bb, fork_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(fork_bb);
                let pid = self
                    .builder
                    .build_call(fork_fn, &[], "pid")
                    .expect("LLVM IR builder")
                    .try_as_basic_value()
                    .basic()
                    .unwrap()
                    .into_int_value();
                let is_child = self
                    .builder
                    .build_int_compare(
                        inkwell::IntPredicate::EQ,
                        pid,
                        i32_ty.const_zero(),
                        "is_child",
                    )
                    .expect("LLVM IR builder");
                self.builder
                    .build_conditional_branch(is_child, child_bb, parent_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(child_bb);
                let argv = self
                    .builder
                    .build_alloca(ptr_ty.array_type(7), "link_argv")
                    .expect("LLVM IR builder");
                let args: [inkwell::values::PointerValue; 7] = [
                    arg_clang,
                    arg_o3,
                    arg_no_warn,
                    ll_ptr,
                    arg_dash_o,
                    bin_ptr,
                    ptr_ty.const_null(),
                ];
                for (idx, val) in args.iter().enumerate() {
                    let slot = unsafe {
                        self.builder
                            .build_in_bounds_gep(
                                ptr_ty,
                                argv,
                                &[i64_ty.const_int(idx as u64, false)],
                                &format!("argv_{idx}"),
                            )
                            .expect("LLVM IR builder")
                    };
                    self.builder
                        .build_store(slot, *val)
                        .expect("LLVM IR builder");
                }
                self.builder
                    .build_call(execvp_fn, &[arg_clang.into(), argv.into()], "exec_rc")
                    .expect("LLVM IR builder");
                self.builder
                    .build_call(exit_fn, &[i32_ty.const_int(127, false).into()], "")
                    .expect("LLVM IR builder");
                self.builder.build_unreachable().expect("LLVM IR builder");

                self.builder.position_at_end(parent_bb);
                let is_err = self
                    .builder
                    .build_int_compare(
                        inkwell::IntPredicate::SLT,
                        pid,
                        i32_ty.const_zero(),
                        "fork_err",
                    )
                    .expect("LLVM IR builder");
                self.builder
                    .build_conditional_branch(is_err, err_bb, wait_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(err_bb);
                let neg1 = i32_ty.const_int((-1i32) as u64, true);
                self.builder
                    .build_return(Some(&neg1))
                    .expect("LLVM IR builder");

                self.builder.position_at_end(wait_bb);
                let status_ptr = self
                    .builder
                    .build_alloca(i32_ty, "wait_status")
                    .expect("LLVM IR builder");
                self.builder
                    .build_store(status_ptr, i32_ty.const_zero())
                    .expect("LLVM IR builder");
                let wrc = self
                    .builder
                    .build_call(
                        waitpid_fn,
                        &[pid.into(), status_ptr.into(), i32_ty.const_zero().into()],
                        "wrc",
                    )
                    .expect("LLVM IR builder")
                    .try_as_basic_value()
                    .basic()
                    .unwrap()
                    .into_int_value();
                let wait_ok_bb = self.context.append_basic_block(function, "link_wait_ok");
                let wait_ok = self
                    .builder
                    .build_int_compare(inkwell::IntPredicate::EQ, wrc, pid, "wait_ok")
                    .expect("LLVM IR builder");
                self.builder
                    .build_conditional_branch(wait_ok, wait_ok_bb, err_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(wait_ok_bb);
                let st = self
                    .builder
                    .build_load(i32_ty, status_ptr, "st")
                    .expect("LLVM IR builder")
                    .into_int_value();
                let sig = self
                    .builder
                    .build_and(st, i32_ty.const_int(0x7f, false), "sig")
                    .expect("LLVM IR builder");
                let exited = self
                    .builder
                    .build_int_compare(
                        inkwell::IntPredicate::EQ,
                        sig,
                        i32_ty.const_zero(),
                        "exited",
                    )
                    .expect("LLVM IR builder");
                let shifted = self
                    .builder
                    .build_right_shift(st, i32_ty.const_int(8, false), false, "shifted")
                    .expect("LLVM IR builder");
                let code = self
                    .builder
                    .build_and(shifted, i32_ty.const_int(0xff, false), "exit_code")
                    .expect("LLVM IR builder");
                let res = self
                    .builder
                    .build_select(exited, code, i32_ty.const_int(1, false), "link_res")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&res))
                    .expect("LLVM IR builder");
            }
            "native_argc" => {
                let (g_argc, _) = self.get_or_declare_aot_arg_globals();
                let val = self
                    .builder
                    .build_load(self.context.i32_type(), g_argc.as_pointer_value(), "argc")
                    .expect("LLVM IR builder")
                    .into_int_value();
                self.builder
                    .build_return(Some(&val))
                    .expect("LLVM IR builder");
            }
            "native_argv" => {
                let idx = function.get_nth_param(0).unwrap().into_int_value();
                let (g_argc, g_argv) = self.get_or_declare_aot_arg_globals();
                let i32_ty = self.context.i32_type();
                let i64_ty = self.context.i64_type();
                let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
                let argc = self
                    .builder
                    .build_load(i32_ty, g_argc.as_pointer_value(), "argc")
                    .expect("LLVM IR builder")
                    .into_int_value();
                let argv = self
                    .builder
                    .build_load(ptr_ty, g_argv.as_pointer_value(), "argv")
                    .expect("LLVM IR builder")
                    .into_pointer_value();
                let ge_zero = self
                    .builder
                    .build_int_compare(
                        inkwell::IntPredicate::SGE,
                        idx,
                        i32_ty.const_zero(),
                        "ge_zero",
                    )
                    .expect("LLVM IR builder");
                let lt_argc = self
                    .builder
                    .build_int_compare(inkwell::IntPredicate::SLT, idx, argc, "lt_argc")
                    .expect("LLVM IR builder");
                let in_bounds = self
                    .builder
                    .build_and(ge_zero, lt_argc, "in_bounds")
                    .expect("LLVM IR builder");
                let ok_bb = self.context.append_basic_block(function, "argv_ok");
                let empty_bb = self.context.append_basic_block(function, "argv_empty");
                self.builder
                    .build_conditional_branch(in_bounds, ok_bb, empty_bb)
                    .expect("LLVM IR builder");

                self.builder.position_at_end(ok_bb);
                let idx64 = self
                    .builder
                    .build_int_s_extend(idx, i64_ty, "idx64")
                    .expect("LLVM IR builder");
                let slot = unsafe {
                    self.builder
                        .build_in_bounds_gep(ptr_ty, argv, &[idx64], "argv_slot")
                        .expect("LLVM IR builder")
                };
                let arg_ptr = self
                    .builder
                    .build_load(ptr_ty, slot, "arg_str")
                    .expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&arg_ptr))
                    .expect("LLVM IR builder");

                self.builder.position_at_end(empty_bb);
                let empty = self
                    .builder
                    .build_global_string_ptr("", "empty_arg")
                    .expect("LLVM IR builder")
                    .as_pointer_value();
                self.builder
                    .build_return(Some(&empty))
                    .expect("LLVM IR builder");
            }
            "bool_not" => {
                let val = function.get_nth_param(0).unwrap().into_int_value();
                let res = self.builder.build_not(val, "not").expect("LLVM IR builder");
                self.builder
                    .build_return(Some(&res))
                    .expect("LLVM IR builder");
            }
            "simd_i32x4_sum" => {
                let v4i32 = self.context.i32_type().vec_type(4);

                let mut vec = v4i32.get_undef();
                for i in 0..4u32 {
                    let lane = function.get_nth_param(i).unwrap().into_int_value();
                    let lane_index = self.context.i32_type().const_int(i as u64, false);
                    vec = self
                        .builder
                        .build_insert_element(vec, lane, lane_index, "ins")
                        .expect("LLVM IR builder");
                }

                let reduce_add = self
                    .get_intrinsic("llvm.vector.reduce.add.v4i32")
                    .expect("builtin LLVM intrinsic");
                let call = self
                    .builder
                    .build_call(reduce_add, &[vec.into()], "simd_reduce_add")
                    .expect("LLVM IR builder");
                let sum = call.try_as_basic_value().basic().unwrap().into_int_value();
                self.builder
                    .build_return(Some(&sum))
                    .expect("LLVM IR builder");
            }
            _ => {
                return Err(anyhow!("Unknown intrinsic: {}", name));
            }
        }

        Ok(())
    }

    fn get_printf(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("printf") {
            return f;
        }
        let i32_type = self.context.i32_type();
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = i32_type.fn_type(&[ptr_type.into()], true);
        self.module.add_function("printf", fn_type, None)
    }

    fn get_malloc(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("malloc") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let size_type = self.context.i64_type(); // Runtime ABI uses 64-bit size_t.
        let fn_type = ptr_type.fn_type(&[size_type.into()], false);
        self.module.add_function("malloc", fn_type, None)
    }

    fn get_strlen(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("strlen") {
            return f;
        }
        let size_type = self.context.i64_type();
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = size_type.fn_type(&[ptr_type.into()], false);
        self.module.add_function("strlen", fn_type, None)
    }

    fn get_write(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("write") {
            return f;
        }
        let i32_type = self.context.i32_type();
        let i64_type = self.context.i64_type();
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = i64_type.fn_type(&[i32_type.into(), ptr_type.into(), i64_type.into()], false);
        self.module.add_function("write", fn_type, None)
    }

    fn get_izel_io_read_stdin(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_io_read_stdin") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = ptr_type.fn_type(&[], false);
        self.module
            .add_function("izel_io_read_stdin", fn_type, None)
    }

    fn get_izel_io_read_file(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_io_read_file") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = ptr_type.fn_type(&[ptr_type.into()], false);
        self.module.add_function("izel_io_read_file", fn_type, None)
    }

    fn get_izel_io_write_file(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_io_write_file") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let i32_type = self.context.i32_type();
        let fn_type = i32_type.fn_type(&[ptr_type.into(), ptr_type.into()], false);
        self.module
            .add_function("izel_io_write_file", fn_type, None)
    }

    fn get_izel_io_append_file(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_io_append_file") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let i32_type = self.context.i32_type();
        let fn_type = i32_type.fn_type(&[ptr_type.into(), ptr_type.into()], false);
        self.module
            .add_function("izel_io_append_file", fn_type, None)
    }

    fn get_izel_io_remove_file(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_io_remove_file") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let i32_type = self.context.i32_type();
        let fn_type = i32_type.fn_type(&[ptr_type.into()], false);
        self.module
            .add_function("izel_io_remove_file", fn_type, None)
    }

    fn get_izel_io_file_exists(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_io_file_exists") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let i32_type = self.context.i32_type();
        let fn_type = i32_type.fn_type(&[ptr_type.into()], false);
        self.module
            .add_function("izel_io_file_exists", fn_type, None)
    }

    fn get_izel_io_list_dir(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_io_list_dir") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = ptr_type.fn_type(&[ptr_type.into()], false);
        self.module.add_function("izel_io_list_dir", fn_type, None)
    }

    fn get_izel_io_list_dir_structured(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_io_list_dir_structured") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = ptr_type.fn_type(&[ptr_type.into()], false);
        self.module
            .add_function("izel_io_list_dir_structured", fn_type, None)
    }

    fn get_izel_io_read_file_bytes_hex(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_io_read_file_bytes_hex") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = ptr_type.fn_type(&[ptr_type.into()], false);
        self.module
            .add_function("izel_io_read_file_bytes_hex", fn_type, None)
    }

    fn get_izel_io_write_file_bytes_hex(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_io_write_file_bytes_hex") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let i32_type = self.context.i32_type();
        let fn_type = i32_type.fn_type(&[ptr_type.into(), ptr_type.into()], false);
        self.module
            .add_function("izel_io_write_file_bytes_hex", fn_type, None)
    }

    fn get_izel_io_read_stdin_int(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_io_read_stdin_int") {
            return f;
        }
        let i32_type = self.context.i32_type();
        let fn_type = i32_type.fn_type(&[], false);
        self.module
            .add_function("izel_io_read_stdin_int", fn_type, None)
    }

    fn get_izel_io_read_stdin_float(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_io_read_stdin_float") {
            return f;
        }
        let f64_type = self.context.f64_type();
        let fn_type = f64_type.fn_type(&[], false);
        self.module
            .add_function("izel_io_read_stdin_float", fn_type, None)
    }

    fn get_izel_io_last_status(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_io_last_status") {
            return f;
        }
        let i32_type = self.context.i32_type();
        let fn_type = i32_type.fn_type(&[], false);
        self.module
            .add_function("izel_io_last_status", fn_type, None)
    }

    fn get_izel_io_set_last_status(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_io_set_last_status") {
            return f;
        }
        let i32_type = self.context.i32_type();
        let fn_type = i32_type.fn_type(&[i32_type.into()], false);
        self.module
            .add_function("izel_io_set_last_status", fn_type, None)
    }

    fn get_izel_io_last_error_kind(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_io_last_error_kind") {
            return f;
        }
        let i32_type = self.context.i32_type();
        let fn_type = i32_type.fn_type(&[], false);
        self.module
            .add_function("izel_io_last_error_kind", fn_type, None)
    }

    fn get_izel_args_count(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_args_count") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(&[], false);
        self.module.add_function("izel_args_count", fn_type, None)
    }

    fn get_izel_args_get(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_args_get") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let i32_type = self.context.i32_type();
        let fn_type = ptr_type.fn_type(&[i32_type.into()], false);
        self.module.add_function("izel_args_get", fn_type, None)
    }

    fn get_izel_proc_pid(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_proc_pid") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(&[], false);
        self.module.add_function("izel_proc_pid", fn_type, None)
    }

    fn get_izel_proc_run(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_proc_run") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let i32_type = self.context.i32_type();
        let fn_type = i32_type.fn_type(&[ptr_type.into()], false);
        self.module.add_function("izel_proc_run", fn_type, None)
    }

    fn get_izel_proc_spawn(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_proc_spawn") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let i32_type = self.context.i32_type();
        let fn_type = i32_type.fn_type(&[ptr_type.into(), ptr_type.into()], false);
        self.module.add_function("izel_proc_spawn", fn_type, None)
    }

    fn get_izel_env_get(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_env_get") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = ptr_type.fn_type(&[ptr_type.into()], false);
        self.module.add_function("izel_env_get", fn_type, None)
    }

    fn get_izel_env_has(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_env_has") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let i32_type = self.context.i32_type();
        let fn_type = i32_type.fn_type(&[ptr_type.into()], false);
        self.module.add_function("izel_env_has", fn_type, None)
    }

    fn get_izel_env_set(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_env_set") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let i32_type = self.context.i32_type();
        let fn_type = i32_type.fn_type(&[ptr_type.into(), ptr_type.into()], false);
        self.module.add_function("izel_env_set", fn_type, None)
    }

    fn get_izel_env_unset(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_env_unset") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let i32_type = self.context.i32_type();
        let fn_type = i32_type.fn_type(&[ptr_type.into()], false);
        self.module.add_function("izel_env_unset", fn_type, None)
    }

    fn get_izel_env_cwd(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_env_cwd") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = ptr_type.fn_type(&[], false);
        self.module.add_function("izel_env_cwd", fn_type, None)
    }

    fn get_izel_env_temp_dir(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_env_temp_dir") {
            return f;
        }
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = ptr_type.fn_type(&[], false);
        self.module.add_function("izel_env_temp_dir", fn_type, None)
    }

    fn get_izel_time_now_secs(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_time_now_secs") {
            return f;
        }
        let i64_type = self.context.i64_type();
        let fn_type = i64_type.fn_type(&[], false);
        self.module
            .add_function("izel_time_now_secs", fn_type, None)
    }

    fn get_izel_time_mono_ms(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_time_mono_ms") {
            return f;
        }
        let i64_type = self.context.i64_type();
        let fn_type = i64_type.fn_type(&[], false);
        self.module.add_function("izel_time_mono_ms", fn_type, None)
    }

    fn get_izel_time_mono_us(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_time_mono_us") {
            return f;
        }
        let i64_type = self.context.i64_type();
        let fn_type = i64_type.fn_type(&[], false);
        self.module.add_function("izel_time_mono_us", fn_type, None)
    }

    fn get_izel_time_sleep_ms(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_time_sleep_ms") {
            return f;
        }
        let i64_type = self.context.i64_type();
        let i32_type = self.context.i32_type();
        let fn_type = i32_type.fn_type(&[i64_type.into()], false);
        self.module
            .add_function("izel_time_sleep_ms", fn_type, None)
    }

    fn get_izel_fs_mkdir_all(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_fs_mkdir_all") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[self.context.ptr_type(inkwell::AddressSpace::from(0)).into()],
            false,
        );
        self.module.add_function("izel_fs_mkdir_all", fn_type, None)
    }

    fn get_izel_fs_remove_dir_all(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_fs_remove_dir_all") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[self.context.ptr_type(inkwell::AddressSpace::from(0)).into()],
            false,
        );
        self.module
            .add_function("izel_fs_remove_dir_all", fn_type, None)
    }

    fn get_izel_fs_rename(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_fs_rename") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[
                self.context.ptr_type(inkwell::AddressSpace::from(0)).into(),
                self.context.ptr_type(inkwell::AddressSpace::from(0)).into(),
            ],
            false,
        );
        self.module.add_function("izel_fs_rename", fn_type, None)
    }

    fn get_izel_fs_copy(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_fs_copy") {
            return f;
        }
        let fn_type = self.context.i64_type().fn_type(
            &[
                self.context.ptr_type(inkwell::AddressSpace::from(0)).into(),
                self.context.ptr_type(inkwell::AddressSpace::from(0)).into(),
            ],
            false,
        );
        self.module.add_function("izel_fs_copy", fn_type, None)
    }

    fn get_izel_fs_file_size(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_fs_file_size") {
            return f;
        }
        let fn_type = self.context.i64_type().fn_type(
            &[self.context.ptr_type(inkwell::AddressSpace::from(0)).into()],
            false,
        );
        self.module.add_function("izel_fs_file_size", fn_type, None)
    }

    fn get_izel_fs_is_dir(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_fs_is_dir") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[self.context.ptr_type(inkwell::AddressSpace::from(0)).into()],
            false,
        );
        self.module.add_function("izel_fs_is_dir", fn_type, None)
    }

    fn get_izel_fs_is_file(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_fs_is_file") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[self.context.ptr_type(inkwell::AddressSpace::from(0)).into()],
            false,
        );
        self.module.add_function("izel_fs_is_file", fn_type, None)
    }

    fn get_izel_fs_mtime_secs(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_fs_mtime_secs") {
            return f;
        }
        let fn_type = self.context.i64_type().fn_type(
            &[self.context.ptr_type(inkwell::AddressSpace::from(0)).into()],
            false,
        );
        self.module
            .add_function("izel_fs_mtime_secs", fn_type, None)
    }

    fn get_izel_fs_temp_dir(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_fs_temp_dir") {
            return f;
        }
        let fn_type = self
            .context
            .ptr_type(inkwell::AddressSpace::from(0))
            .fn_type(&[], false);
        self.module.add_function("izel_fs_temp_dir", fn_type, None)
    }

    fn get_izel_net_tcp_listen(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_tcp_listen") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[self.context.ptr_type(inkwell::AddressSpace::from(0)).into()],
            false,
        );
        self.module
            .add_function("izel_net_tcp_listen", fn_type, None)
    }

    fn get_izel_net_tcp_local_port(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_tcp_local_port") {
            return f;
        }
        let fn_type = self
            .context
            .i32_type()
            .fn_type(&[self.context.i32_type().into()], false);
        self.module
            .add_function("izel_net_tcp_local_port", fn_type, None)
    }

    fn get_izel_net_tcp_accept(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_tcp_accept") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[
                self.context.i32_type().into(),
                self.context.i32_type().into(),
            ],
            false,
        );
        self.module
            .add_function("izel_net_tcp_accept", fn_type, None)
    }

    fn get_izel_net_tcp_connect_port(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_tcp_connect_port") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[
                self.context.ptr_type(inkwell::AddressSpace::from(0)).into(),
                self.context.i32_type().into(),
                self.context.i32_type().into(),
            ],
            false,
        );
        self.module
            .add_function("izel_net_tcp_connect_port", fn_type, None)
    }

    fn get_izel_net_udp_send_to_port(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_udp_send_to_port") {
            return f;
        }
        let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let i32_ty = self.context.i32_type();
        let fn_type = i32_ty.fn_type(
            &[i32_ty.into(), ptr_ty.into(), i32_ty.into(), ptr_ty.into()],
            false,
        );
        self.module
            .add_function("izel_net_udp_send_to_port", fn_type, None)
    }

    fn get_izel_net_tcp_connect(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_tcp_connect") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[
                self.context.ptr_type(inkwell::AddressSpace::from(0)).into(),
                self.context.i32_type().into(),
            ],
            false,
        );
        self.module
            .add_function("izel_net_tcp_connect", fn_type, None)
    }

    fn get_izel_net_tcp_write(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_tcp_write") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[
                self.context.i32_type().into(),
                self.context.ptr_type(inkwell::AddressSpace::from(0)).into(),
            ],
            false,
        );
        self.module
            .add_function("izel_net_tcp_write", fn_type, None)
    }

    fn get_izel_net_tcp_write_bytes(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_tcp_write_bytes") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[
                self.context.i32_type().into(),
                self.context.ptr_type(inkwell::AddressSpace::from(0)).into(),
                self.context.i32_type().into(),
                self.context.i32_type().into(),
            ],
            false,
        );
        self.module
            .add_function("izel_net_tcp_write_bytes", fn_type, None)
    }

    fn get_izel_net_tcp_read(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_tcp_read") {
            return f;
        }
        let fn_type = self
            .context
            .ptr_type(inkwell::AddressSpace::from(0))
            .fn_type(
                &[
                    self.context.i32_type().into(),
                    self.context.i32_type().into(),
                    self.context.i32_type().into(),
                ],
                false,
            );
        self.module.add_function("izel_net_tcp_read", fn_type, None)
    }

    fn get_izel_net_tcp_read_hex(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_tcp_read_hex") {
            return f;
        }
        let fn_type = self
            .context
            .ptr_type(inkwell::AddressSpace::from(0))
            .fn_type(
                &[
                    self.context.i32_type().into(),
                    self.context.i32_type().into(),
                    self.context.i32_type().into(),
                ],
                false,
            );
        self.module
            .add_function("izel_net_tcp_read_hex", fn_type, None)
    }

    fn get_izel_net_tcp_close(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_tcp_close") {
            return f;
        }
        let fn_type = self
            .context
            .i32_type()
            .fn_type(&[self.context.i32_type().into()], false);
        self.module
            .add_function("izel_net_tcp_close", fn_type, None)
    }

    fn get_izel_net_udp_bind(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_udp_bind") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[self.context.ptr_type(inkwell::AddressSpace::from(0)).into()],
            false,
        );
        self.module.add_function("izel_net_udp_bind", fn_type, None)
    }

    fn get_izel_net_udp_local_port(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_udp_local_port") {
            return f;
        }
        let fn_type = self
            .context
            .i32_type()
            .fn_type(&[self.context.i32_type().into()], false);
        self.module
            .add_function("izel_net_udp_local_port", fn_type, None)
    }

    fn get_izel_net_udp_send_to(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_udp_send_to") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[
                self.context.i32_type().into(),
                self.context.ptr_type(inkwell::AddressSpace::from(0)).into(),
                self.context.ptr_type(inkwell::AddressSpace::from(0)).into(),
            ],
            false,
        );
        self.module
            .add_function("izel_net_udp_send_to", fn_type, None)
    }

    fn get_izel_net_udp_recv(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_udp_recv") {
            return f;
        }
        let fn_type = self
            .context
            .ptr_type(inkwell::AddressSpace::from(0))
            .fn_type(
                &[
                    self.context.i32_type().into(),
                    self.context.i32_type().into(),
                    self.context.i32_type().into(),
                ],
                false,
            );
        self.module.add_function("izel_net_udp_recv", fn_type, None)
    }

    fn get_izel_net_udp_recv_hex(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_udp_recv_hex") {
            return f;
        }
        let fn_type = self
            .context
            .ptr_type(inkwell::AddressSpace::from(0))
            .fn_type(
                &[
                    self.context.i32_type().into(),
                    self.context.i32_type().into(),
                    self.context.i32_type().into(),
                ],
                false,
            );
        self.module
            .add_function("izel_net_udp_recv_hex", fn_type, None)
    }

    fn get_izel_str_slice(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_str_slice") {
            return f;
        }
        let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = ptr_ty.fn_type(
            &[
                ptr_ty.into(),
                self.context.i32_type().into(),
                self.context.i32_type().into(),
            ],
            false,
        );
        self.module.add_function("izel_str_slice", fn_type, None)
    }

    fn get_izel_str_concat(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_str_concat") {
            return f;
        }
        let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = ptr_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false);
        self.module.add_function("izel_str_concat", fn_type, None)
    }

    fn get_izel_str_trim(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_str_trim") {
            return f;
        }
        let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = ptr_ty.fn_type(&[ptr_ty.into()], false);
        self.module.add_function("izel_str_trim", fn_type, None)
    }

    fn get_izel_str_replace(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_str_replace") {
            return f;
        }
        let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = ptr_ty.fn_type(&[ptr_ty.into(), ptr_ty.into(), ptr_ty.into()], false);
        self.module.add_function("izel_str_replace", fn_type, None)
    }

    fn get_izel_str_to_lower(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_str_to_lower") {
            return f;
        }
        let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = ptr_ty.fn_type(&[ptr_ty.into()], false);
        self.module.add_function("izel_str_to_lower", fn_type, None)
    }

    fn get_izel_str_to_upper(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_str_to_upper") {
            return f;
        }
        let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = ptr_ty.fn_type(&[ptr_ty.into()], false);
        self.module.add_function("izel_str_to_upper", fn_type, None)
    }

    fn get_izel_net_udp_close(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_udp_close") {
            return f;
        }
        let fn_type = self
            .context
            .i32_type()
            .fn_type(&[self.context.i32_type().into()], false);
        self.module
            .add_function("izel_net_udp_close", fn_type, None)
    }

    fn get_izel_sync_atomic_new(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_sync_atomic_new") {
            return f;
        }
        let fn_type = self
            .context
            .i32_type()
            .fn_type(&[self.context.i64_type().into()], false);
        self.module
            .add_function("izel_sync_atomic_new", fn_type, None)
    }

    fn get_izel_sync_atomic_load(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_sync_atomic_load") {
            return f;
        }
        let fn_type = self
            .context
            .i64_type()
            .fn_type(&[self.context.i32_type().into()], false);
        self.module
            .add_function("izel_sync_atomic_load", fn_type, None)
    }

    fn get_izel_sync_atomic_store(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_sync_atomic_store") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[
                self.context.i32_type().into(),
                self.context.i64_type().into(),
            ],
            false,
        );
        self.module
            .add_function("izel_sync_atomic_store", fn_type, None)
    }

    fn get_izel_sync_atomic_fetch_add(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_sync_atomic_fetch_add") {
            return f;
        }
        let fn_type = self.context.i64_type().fn_type(
            &[
                self.context.i32_type().into(),
                self.context.i64_type().into(),
            ],
            false,
        );
        self.module
            .add_function("izel_sync_atomic_fetch_add", fn_type, None)
    }

    fn get_izel_sync_atomic_cas(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_sync_atomic_cas") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[
                self.context.i32_type().into(),
                self.context.i64_type().into(),
                self.context.i64_type().into(),
            ],
            false,
        );
        self.module
            .add_function("izel_sync_atomic_cas", fn_type, None)
    }

    fn get_izel_sync_atomic_free(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_sync_atomic_free") {
            return f;
        }
        let fn_type = self
            .context
            .i32_type()
            .fn_type(&[self.context.i32_type().into()], false);
        self.module
            .add_function("izel_sync_atomic_free", fn_type, None)
    }

    fn get_izel_sync_mutex_new(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_sync_mutex_new") {
            return f;
        }
        let fn_type = self
            .context
            .i32_type()
            .fn_type(&[self.context.i64_type().into()], false);
        self.module
            .add_function("izel_sync_mutex_new", fn_type, None)
    }

    fn get_izel_sync_mutex_get(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_sync_mutex_get") {
            return f;
        }
        let fn_type = self
            .context
            .i64_type()
            .fn_type(&[self.context.i32_type().into()], false);
        self.module
            .add_function("izel_sync_mutex_get", fn_type, None)
    }

    fn get_izel_sync_mutex_set(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_sync_mutex_set") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[
                self.context.i32_type().into(),
                self.context.i64_type().into(),
            ],
            false,
        );
        self.module
            .add_function("izel_sync_mutex_set", fn_type, None)
    }

    fn get_izel_sync_mutex_add(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_sync_mutex_add") {
            return f;
        }
        let fn_type = self.context.i64_type().fn_type(
            &[
                self.context.i32_type().into(),
                self.context.i64_type().into(),
            ],
            false,
        );
        self.module
            .add_function("izel_sync_mutex_add", fn_type, None)
    }

    fn get_izel_sync_mutex_free(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_sync_mutex_free") {
            return f;
        }
        let fn_type = self
            .context
            .i32_type()
            .fn_type(&[self.context.i32_type().into()], false);
        self.module
            .add_function("izel_sync_mutex_free", fn_type, None)
    }

    fn get_izel_sync_chan_new(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_sync_chan_new") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(&[], false);
        self.module
            .add_function("izel_sync_chan_new", fn_type, None)
    }

    fn get_izel_sync_chan_send(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_sync_chan_send") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[
                self.context.i32_type().into(),
                self.context.i64_type().into(),
            ],
            false,
        );
        self.module
            .add_function("izel_sync_chan_send", fn_type, None)
    }

    fn get_izel_sync_chan_recv(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_sync_chan_recv") {
            return f;
        }
        let fn_type = self.context.i64_type().fn_type(
            &[
                self.context.i32_type().into(),
                self.context.i32_type().into(),
            ],
            false,
        );
        self.module
            .add_function("izel_sync_chan_recv", fn_type, None)
    }

    fn get_izel_sync_chan_free(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_sync_chan_free") {
            return f;
        }
        let fn_type = self
            .context
            .i32_type()
            .fn_type(&[self.context.i32_type().into()], false);
        self.module
            .add_function("izel_sync_chan_free", fn_type, None)
    }

    fn get_izel_thread_available_parallelism(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self
            .module
            .get_function("izel_thread_available_parallelism")
        {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(&[], false);
        self.module
            .add_function("izel_thread_available_parallelism", fn_type, None)
    }

    fn get_izel_thread_current_id(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_thread_current_id") {
            return f;
        }
        let fn_type = self.context.i64_type().fn_type(&[], false);
        self.module
            .add_function("izel_thread_current_id", fn_type, None)
    }

    fn get_izel_thread_yield(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_thread_yield") {
            return f;
        }
        let fn_type = self.context.void_type().fn_type(&[], false);
        self.module.add_function("izel_thread_yield", fn_type, None)
    }

    fn get_izel_thread_sleep_ms(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_thread_sleep_ms") {
            return f;
        }
        let fn_type = self
            .context
            .i32_type()
            .fn_type(&[self.context.i32_type().into()], false);
        self.module
            .add_function("izel_thread_sleep_ms", fn_type, None)
    }

    fn get_izel_thread_spawn_add(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_thread_spawn_add") {
            return f;
        }
        let fn_type = self.context.i32_type().fn_type(
            &[
                self.context.i32_type().into(),
                self.context.i64_type().into(),
                self.context.i32_type().into(),
            ],
            false,
        );
        self.module
            .add_function("izel_thread_spawn_add", fn_type, None)
    }

    fn get_izel_thread_join(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_thread_join") {
            return f;
        }
        let fn_type = self
            .context
            .i64_type()
            .fn_type(&[self.context.i32_type().into()], false);
        self.module.add_function("izel_thread_join", fn_type, None)
    }

    fn get_izel_net_https_request(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_net_https_request") {
            return f;
        }
        let ptr_t = self.context.ptr_type(inkwell::AddressSpace::default());
        let i32_t = self.context.i32_type();
        let fn_type = ptr_t.fn_type(
            &[
                ptr_t.into(),
                ptr_t.into(),
                ptr_t.into(),
                ptr_t.into(),
                i32_t.into(),
            ],
            false,
        );
        self.module
            .add_function("izel_net_https_request", fn_type, None)
    }

    fn get_izel_ui_window_open(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_ui_window_open") {
            return f;
        }
        let ptr_t = self.context.ptr_type(inkwell::AddressSpace::default());
        let i32_t = self.context.i32_type();
        let fn_type = i32_t.fn_type(&[ptr_t.into(), i32_t.into(), i32_t.into()], false);
        self.module
            .add_function("izel_ui_window_open", fn_type, None)
    }

    fn get_izel_ui_window_clear(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_ui_window_clear") {
            return f;
        }
        let i32_t = self.context.i32_type();
        let fn_type = i32_t.fn_type(&[i32_t.into(), i32_t.into()], false);
        self.module
            .add_function("izel_ui_window_clear", fn_type, None)
    }

    fn get_izel_ui_window_fill_rect(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_ui_window_fill_rect") {
            return f;
        }
        let i32_t = self.context.i32_type();
        let fn_type = i32_t.fn_type(
            &[
                i32_t.into(),
                i32_t.into(),
                i32_t.into(),
                i32_t.into(),
                i32_t.into(),
                i32_t.into(),
            ],
            false,
        );
        self.module
            .add_function("izel_ui_window_fill_rect", fn_type, None)
    }

    fn get_izel_ui_window_draw_text(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_ui_window_draw_text") {
            return f;
        }
        let ptr_t = self.context.ptr_type(inkwell::AddressSpace::default());
        let i32_t = self.context.i32_type();
        let fn_type = i32_t.fn_type(
            &[
                i32_t.into(),
                i32_t.into(),
                i32_t.into(),
                ptr_t.into(),
                i32_t.into(),
            ],
            false,
        );
        self.module
            .add_function("izel_ui_window_draw_text", fn_type, None)
    }

    fn get_izel_ui_window_present(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_ui_window_present") {
            return f;
        }
        let i32_t = self.context.i32_type();
        let fn_type = i32_t.fn_type(&[i32_t.into()], false);
        self.module
            .add_function("izel_ui_window_present", fn_type, None)
    }

    fn get_izel_ui_window_push_event(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_ui_window_push_event") {
            return f;
        }
        let i32_t = self.context.i32_type();
        let fn_type = i32_t.fn_type(
            &[i32_t.into(), i32_t.into(), i32_t.into(), i32_t.into()],
            false,
        );
        self.module
            .add_function("izel_ui_window_push_event", fn_type, None)
    }

    fn get_izel_ui_window_poll_event(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_ui_window_poll_event") {
            return f;
        }
        let i32_t = self.context.i32_type();
        let i64_t = self.context.i64_type();
        let fn_type = i64_t.fn_type(&[i32_t.into()], false);
        self.module
            .add_function("izel_ui_window_poll_event", fn_type, None)
    }

    fn get_izel_ui_window_get_pixel(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_ui_window_get_pixel") {
            return f;
        }
        let i32_t = self.context.i32_type();
        let fn_type = i32_t.fn_type(&[i32_t.into(), i32_t.into(), i32_t.into()], false);
        self.module
            .add_function("izel_ui_window_get_pixel", fn_type, None)
    }

    fn get_izel_ui_window_close(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_ui_window_close") {
            return f;
        }
        let i32_t = self.context.i32_type();
        let fn_type = i32_t.fn_type(&[i32_t.into()], false);
        self.module
            .add_function("izel_ui_window_close", fn_type, None)
    }

    fn get_izel_rand_seed(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_rand_seed") {
            return f;
        }
        let i64_type = self.context.i64_type();
        let i32_type = self.context.i32_type();
        let fn_type = i32_type.fn_type(&[i64_type.into()], false);
        self.module.add_function("izel_rand_seed", fn_type, None)
    }

    fn get_izel_rand_next(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("izel_rand_next") {
            return f;
        }
        let i64_type = self.context.i64_type();
        let fn_type = i64_type.fn_type(&[], false);
        self.module.add_function("izel_rand_next", fn_type, None)
    }

    fn get_snprintf(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("snprintf") {
            return f;
        }
        let i32_type = self.context.i32_type();
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let size_type = self.context.i64_type();
        let fn_type = i32_type.fn_type(&[ptr_type.into(), size_type.into(), ptr_type.into()], true);
        self.module.add_function("snprintf", fn_type, None)
    }

    fn get_free(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("free") {
            return f;
        }
        let void_type = self.context.void_type();
        let ptr_type = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = void_type.fn_type(&[ptr_type.into()], false);
        self.module.add_function("free", fn_type, None)
    }

    #[cfg(target_os = "linux")]
    fn get_madvise(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("madvise") {
            return f;
        }
        let i32_ty = self.context.i32_type();
        let i64_ty = self.context.i64_type();
        let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::from(0));
        let fn_type = i32_ty.fn_type(&[ptr_ty.into(), i64_ty.into(), i32_ty.into()], false);
        self.module.add_function("madvise", fn_type, None)
    }

    fn get_fopen(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("fopen") {
            return f;
        }
        let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
        let fn_ty = ptr_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false);
        self.module.add_function("fopen", fn_ty, None)
    }

    fn get_fwrite(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("fwrite") {
            return f;
        }
        let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
        let i64_ty = self.context.i64_type();
        let fn_ty = i64_ty.fn_type(
            &[ptr_ty.into(), i64_ty.into(), i64_ty.into(), ptr_ty.into()],
            false,
        );
        self.module.add_function("fwrite", fn_ty, None)
    }

    fn get_fclose(&self) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function("fclose") {
            return f;
        }
        let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
        let fn_ty = self.context.i32_type().fn_type(&[ptr_ty.into()], false);
        self.module.add_function("fclose", fn_ty, None)
    }

    fn emit_native_file_write(&self, function: FunctionValue<'ctx>, mode: &str, mode_name: &str) {
        let path = function.get_nth_param(0).unwrap().into_pointer_value();
        let content = function.get_nth_param(1).unwrap().into_pointer_value();
        let fopen = self.get_fopen();
        let strlen = self.get_strlen();
        let fwrite = self.get_fwrite();
        let fclose = self.get_fclose();
        let err_bb = self.context.append_basic_block(function, "io_err");
        let open_bb = self.context.append_basic_block(function, "io_open");
        let ok_bb = self.context.append_basic_block(function, "io_ok");
        let path_null = self
            .builder
            .build_is_null(path, "path_null")
            .expect("LLVM IR builder");
        let content_null = self
            .builder
            .build_is_null(content, "content_null")
            .expect("LLVM IR builder");
        let bad_arg = self
            .builder
            .build_or(path_null, content_null, "io_bad_arg")
            .expect("LLVM IR builder");
        self.builder
            .build_conditional_branch(bad_arg, err_bb, open_bb)
            .expect("LLVM IR builder");

        self.builder.position_at_end(open_bb);
        let mode_ptr = self
            .builder
            .build_global_string_ptr(mode, mode_name)
            .expect("LLVM IR builder")
            .as_pointer_value();
        let fp = self
            .builder
            .build_call(fopen, &[path.into(), mode_ptr.into()], "fp")
            .expect("LLVM IR builder")
            .try_as_basic_value()
            .basic()
            .unwrap()
            .into_pointer_value();
        let is_null = self
            .builder
            .build_is_null(fp, "fp_is_null")
            .expect("LLVM IR builder");
        self.builder
            .build_conditional_branch(is_null, err_bb, ok_bb)
            .expect("LLVM IR builder");

        self.builder.position_at_end(err_bb);
        let neg_one = self.context.i32_type().const_int((-1i32) as u64, true);
        self.builder
            .build_return(Some(&neg_one))
            .expect("LLVM IR builder");

        self.builder.position_at_end(ok_bb);
        let len = self
            .builder
            .build_call(strlen, &[content.into()], "content_len")
            .expect("LLVM IR builder")
            .try_as_basic_value()
            .basic()
            .unwrap()
            .into_int_value();
        let one = self.context.i64_type().const_int(1, false);
        let written = self
            .builder
            .build_call(
                fwrite,
                &[content.into(), one.into(), len.into(), fp.into()],
                "written",
            )
            .expect("LLVM IR builder")
            .try_as_basic_value()
            .basic()
            .unwrap()
            .into_int_value();
        let closed = self
            .builder
            .build_call(fclose, &[fp.into()], "closed")
            .expect("LLVM IR builder")
            .try_as_basic_value()
            .basic()
            .unwrap()
            .into_int_value();
        let write_ok = self
            .builder
            .build_int_compare(IntPredicate::EQ, written, len, "write_ok")
            .expect("LLVM IR builder");
        let close_ok = self
            .builder
            .build_int_compare(
                IntPredicate::EQ,
                closed,
                self.context.i32_type().const_zero(),
                "close_ok",
            )
            .expect("LLVM IR builder");
        let all_ok = self
            .builder
            .build_and(write_ok, close_ok, "io_all_ok")
            .expect("LLVM IR builder");
        let zero = self.context.i32_type().const_zero();
        let ret = self
            .builder
            .build_select(all_ok, zero, neg_one, "io_ret")
            .expect("LLVM IR builder");
        self.builder
            .build_return(Some(&ret))
            .expect("LLVM IR builder");
    }

    fn get_or_declare_c_fn(
        &self,
        name: &str,
        fn_ty: inkwell::types::FunctionType<'ctx>,
    ) -> FunctionValue<'ctx> {
        if let Some(f) = self.module.get_function(name) {
            return f;
        }
        self.module.add_function(name, fn_ty, None)
    }

    fn get_or_declare_aot_arg_globals(
        &self,
    ) -> (
        inkwell::values::GlobalValue<'ctx>,
        inkwell::values::GlobalValue<'ctx>,
    ) {
        let i32_ty = self.context.i32_type();
        let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
        let g_argc = self
            .module
            .get_global("__izel_aot_argc")
            .unwrap_or_else(|| {
                let g = self.module.add_global(i32_ty, None, "__izel_aot_argc");
                g.set_initializer(&i32_ty.const_zero());
                g.set_linkage(inkwell::module::Linkage::Internal);
                g
            });
        let g_argv = self
            .module
            .get_global("__izel_aot_argv")
            .unwrap_or_else(|| {
                let g = self.module.add_global(ptr_ty, None, "__izel_aot_argv");
                g.set_initializer(&ptr_ty.const_null());
                g.set_linkage(inkwell::module::Linkage::Internal);
                g
            });
        (g_argc, g_argv)
    }

    fn emit_native_file_read(&self, function: FunctionValue<'ctx>) {
        let path = function.get_nth_param(0).unwrap().into_pointer_value();
        let i8_ty = self.context.i8_type();
        let i32_ty = self.context.i32_type();
        let i64_ty = self.context.i64_type();
        let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());

        let fopen = self.get_fopen();
        let fclose = self.get_fclose();
        let malloc = self.get_malloc();
        let fseek = self.get_or_declare_c_fn(
            "fseek",
            i32_ty.fn_type(&[ptr_ty.into(), i64_ty.into(), i32_ty.into()], false),
        );
        let ftell = self.get_or_declare_c_fn("ftell", i64_ty.fn_type(&[ptr_ty.into()], false));
        let fread = self.get_or_declare_c_fn(
            "fread",
            i64_ty.fn_type(
                &[ptr_ty.into(), i64_ty.into(), i64_ty.into(), ptr_ty.into()],
                false,
            ),
        );

        let mode_rb = self
            .builder
            .build_global_string_ptr("rb", "mode_rb")
            .expect("LLVM IR builder")
            .as_pointer_value();
        let fp = self
            .builder
            .build_call(fopen, &[path.into(), mode_rb.into()], "fp")
            .expect("LLVM IR builder")
            .try_as_basic_value()
            .basic()
            .unwrap()
            .into_pointer_value();
        let is_null = self
            .builder
            .build_is_null(fp, "fp_null")
            .expect("LLVM IR builder");
        let err_bb = self.context.append_basic_block(function, "read_err");
        let ok_bb = self.context.append_basic_block(function, "read_ok");
        self.builder
            .build_conditional_branch(is_null, err_bb, ok_bb)
            .expect("LLVM IR builder");

        let calloc_fn_ty = ptr_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false);
        let calloc = self
            .module
            .get_function("calloc")
            .unwrap_or_else(|| self.module.add_function("calloc", calloc_fn_ty, None));
        let one64_init = i64_ty.const_int(1, false);

        self.builder.position_at_end(err_bb);
        let empty_err = self
            .builder
            .build_call(
                calloc,
                &[one64_init.into(), one64_init.into()],
                "read_empty",
            )
            .expect("LLVM IR builder")
            .try_as_basic_value()
            .basic()
            .unwrap()
            .into_pointer_value();
        self.builder
            .build_return(Some(&empty_err))
            .expect("LLVM IR builder");

        self.builder.position_at_end(ok_bb);
        let zero64 = i64_ty.const_zero();
        let seek_end = i32_ty.const_int(2, false);
        let seek_set = i32_ty.const_zero();
        self.builder
            .build_call(fseek, &[fp.into(), zero64.into(), seek_end.into()], "se")
            .expect("LLVM IR builder");
        let size = self
            .builder
            .build_call(ftell, &[fp.into()], "fsize")
            .expect("LLVM IR builder")
            .try_as_basic_value()
            .basic()
            .unwrap()
            .into_int_value();
        let bad_size = self
            .builder
            .build_int_compare(inkwell::IntPredicate::SLT, size, zero64, "bad_size")
            .expect("LLVM IR builder");
        let size_err_bb = self.context.append_basic_block(function, "read_size_err");
        let alloc_bb = self.context.append_basic_block(function, "read_alloc");
        self.builder
            .build_conditional_branch(bad_size, size_err_bb, alloc_bb)
            .expect("LLVM IR builder");

        self.builder.position_at_end(size_err_bb);
        self.builder
            .build_call(fclose, &[fp.into()], "closed_err")
            .expect("LLVM IR builder");
        let empty_size_err = self
            .builder
            .build_call(
                calloc,
                &[one64_init.into(), one64_init.into()],
                "read_size_empty",
            )
            .expect("LLVM IR builder")
            .try_as_basic_value()
            .basic()
            .unwrap()
            .into_pointer_value();
        self.builder
            .build_return(Some(&empty_size_err))
            .expect("LLVM IR builder");

        self.builder.position_at_end(alloc_bb);
        self.builder
            .build_call(fseek, &[fp.into(), zero64.into(), seek_set.into()], "ss")
            .expect("LLVM IR builder");
        let alloc_sz = self
            .builder
            .build_int_add(size, i64_ty.const_int(1, false), "alloc_sz")
            .expect("LLVM IR builder");
        let buf = self
            .builder
            .build_call(malloc, &[alloc_sz.into()], "buf")
            .expect("LLVM IR builder")
            .try_as_basic_value()
            .basic()
            .unwrap()
            .into_pointer_value();
        let buf_null = self
            .builder
            .build_is_null(buf, "buf_null")
            .expect("LLVM IR builder");
        let read_ok_bb = self.context.append_basic_block(function, "read_do");
        self.builder
            .build_conditional_branch(buf_null, size_err_bb, read_ok_bb)
            .expect("LLVM IR builder");
        self.builder.position_at_end(read_ok_bb);
        let one64 = i64_ty.const_int(1, false);
        let nread = self
            .builder
            .build_call(
                fread,
                &[buf.into(), one64.into(), size.into(), fp.into()],
                "nread",
            )
            .expect("LLVM IR builder")
            .try_as_basic_value()
            .basic()
            .unwrap()
            .into_int_value();
        let nul_ptr = unsafe {
            self.builder
                .build_in_bounds_gep(i8_ty, buf, &[nread], "nul")
                .expect("LLVM IR builder")
        };
        self.builder
            .build_store(nul_ptr, i8_ty.const_zero())
            .expect("LLVM IR builder");
        self.builder
            .build_call(fclose, &[fp.into()], "closed")
            .expect("LLVM IR builder");
        self.builder
            .build_return(Some(&buf))
            .expect("LLVM IR builder");
    }

    fn get_intrinsic(&self, name: &str) -> Result<FunctionValue<'ctx>> {
        if let Some(f) = self.module.get_function(name) {
            return Ok(f);
        }

        let i32_type = self.context.i32_type();
        let f64_type = self.context.f64_type();
        let bool_type = self.context.bool_type();

        let f = match name {
            "llvm.abs.i32" => {
                let fn_type = i32_type.fn_type(&[i32_type.into(), bool_type.into()], false);
                self.module.add_function(name, fn_type, None)
            }
            "llvm.sqrt.f64" | "llvm.ceil.f64" | "llvm.floor.f64" => {
                let fn_type = f64_type.fn_type(&[f64_type.into()], false);
                self.module.add_function(name, fn_type, None)
            }
            "llvm.vector.reduce.add.v4i32" => {
                let v4i32_type = i32_type.vec_type(4);
                let fn_type = i32_type.fn_type(&[v4i32_type.into()], false);
                self.module.add_function(name, fn_type, None)
            }
            _ => return Err(anyhow!("Unsupported LLVM intrinsic: {}", name)),
        };
        for attr_name in ["nounwind", "willreturn", "speculatable"] {
            let kind = inkwell::attributes::Attribute::get_named_enum_kind_id(attr_name);
            let attr = self.context.create_enum_attribute(kind, 0);
            f.add_attribute(inkwell::attributes::AttributeLoc::Function, attr);
        }
        Ok(f)
    }

    pub fn emit_llvm_ir(&self) -> String {
        self.module.print_to_string().to_string()
    }

    pub fn run_jit(&self) -> Result<i32> {
        self.run_jit_with_opt(inkwell::OptimizationLevel::None, false)
    }

    fn prepare_jit_engine(
        &self,
        opt_level: inkwell::OptimizationLevel,
        lto: bool,
    ) -> Result<JitEngine<'ctx>> {
        if let Err(err) = self.module.verify() {
            return Err(anyhow!(
                "LLVM module verification failed: {}",
                err.to_string()
            ));
        }
        if lto || opt_level != inkwell::OptimizationLevel::None {
            let _ = self
                .prepare_and_optimize_target(None, None, opt_level, lto)
                .expect("host target machine");
        }
        #[cfg(not(windows))]
        let execution_engine = self
            .module
            .create_jit_execution_engine(opt_level)
            .map_err(|e| anyhow!("Failed to create JIT execution engine: {}", e))?;
        #[cfg(windows)]
        let execution_engine = WindowsJitEngine::create(&self.module, opt_level)?;

        if let Some(f) = self.module.get_function("izel_io_read_stdin") {
            execution_engine.add_global_mapping(&f, izel_io_read_stdin as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_io_read_file") {
            execution_engine.add_global_mapping(&f, izel_io_read_file as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_io_write_file") {
            execution_engine.add_global_mapping(&f, izel_io_write_file as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_io_append_file") {
            execution_engine.add_global_mapping(&f, izel_io_append_file as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_io_remove_file") {
            execution_engine.add_global_mapping(&f, izel_io_remove_file as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_io_file_exists") {
            execution_engine.add_global_mapping(&f, izel_io_file_exists as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_io_list_dir") {
            execution_engine.add_global_mapping(&f, izel_io_list_dir as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_io_list_dir_structured") {
            execution_engine
                .add_global_mapping(&f, izel_io_list_dir_structured as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_io_read_file_bytes_hex") {
            execution_engine
                .add_global_mapping(&f, izel_io_read_file_bytes_hex as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_io_write_file_bytes_hex") {
            execution_engine
                .add_global_mapping(&f, izel_io_write_file_bytes_hex as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_io_read_stdin_int") {
            execution_engine.add_global_mapping(&f, izel_io_read_stdin_int as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_io_read_stdin_float") {
            execution_engine.add_global_mapping(&f, izel_io_read_stdin_float as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_io_last_status") {
            execution_engine.add_global_mapping(&f, izel_io_last_status as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_io_set_last_status") {
            execution_engine.add_global_mapping(&f, izel_io_set_last_status as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_io_last_error_kind") {
            execution_engine.add_global_mapping(&f, izel_io_last_error_kind as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_args_count") {
            execution_engine.add_global_mapping(&f, izel_args_count as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_args_get") {
            execution_engine.add_global_mapping(&f, izel_args_get as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_proc_pid") {
            execution_engine.add_global_mapping(&f, izel_proc_pid as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_proc_run") {
            execution_engine.add_global_mapping(&f, izel_proc_run as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_proc_spawn") {
            execution_engine.add_global_mapping(&f, izel_proc_spawn as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_env_get") {
            execution_engine.add_global_mapping(&f, izel_env_get as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_env_has") {
            execution_engine.add_global_mapping(&f, izel_env_has as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_env_set") {
            execution_engine.add_global_mapping(&f, izel_env_set as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_env_unset") {
            execution_engine.add_global_mapping(&f, izel_env_unset as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_env_cwd") {
            execution_engine.add_global_mapping(&f, izel_env_cwd as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_env_temp_dir") {
            execution_engine.add_global_mapping(&f, izel_env_temp_dir as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_time_now_secs") {
            execution_engine.add_global_mapping(&f, izel_time_now_secs as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_time_mono_ms") {
            execution_engine.add_global_mapping(&f, izel_time_mono_ms as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_time_mono_us") {
            execution_engine.add_global_mapping(&f, izel_time_mono_us as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_time_sleep_ms") {
            execution_engine.add_global_mapping(&f, izel_time_sleep_ms as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_rand_seed") {
            execution_engine.add_global_mapping(&f, izel_rand_seed as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_rand_next") {
            execution_engine.add_global_mapping(&f, izel_rand_next as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_fs_mkdir_all") {
            execution_engine.add_global_mapping(&f, izel_fs_mkdir_all as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_fs_remove_dir_all") {
            execution_engine.add_global_mapping(&f, izel_fs_remove_dir_all as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_fs_rename") {
            execution_engine.add_global_mapping(&f, izel_fs_rename as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_fs_copy") {
            execution_engine.add_global_mapping(&f, izel_fs_copy as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_fs_file_size") {
            execution_engine.add_global_mapping(&f, izel_fs_file_size as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_fs_is_dir") {
            execution_engine.add_global_mapping(&f, izel_fs_is_dir as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_fs_is_file") {
            execution_engine.add_global_mapping(&f, izel_fs_is_file as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_fs_mtime_secs") {
            execution_engine.add_global_mapping(&f, izel_fs_mtime_secs as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_fs_temp_dir") {
            execution_engine.add_global_mapping(&f, izel_fs_temp_dir as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_tcp_listen") {
            execution_engine.add_global_mapping(&f, izel_net_tcp_listen as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_tcp_local_port") {
            execution_engine.add_global_mapping(&f, izel_net_tcp_local_port as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_tcp_accept") {
            execution_engine.add_global_mapping(&f, izel_net_tcp_accept as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_tcp_connect_port") {
            execution_engine
                .add_global_mapping(&f, izel_net_tcp_connect_port as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_udp_send_to_port") {
            execution_engine
                .add_global_mapping(&f, izel_net_udp_send_to_port as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_tcp_connect") {
            execution_engine.add_global_mapping(&f, izel_net_tcp_connect as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_tcp_write") {
            execution_engine.add_global_mapping(&f, izel_net_tcp_write as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_tcp_write_bytes") {
            execution_engine.add_global_mapping(&f, izel_net_tcp_write_bytes as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_tcp_read") {
            execution_engine.add_global_mapping(&f, izel_net_tcp_read as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_tcp_read_hex") {
            execution_engine.add_global_mapping(&f, izel_net_tcp_read_hex as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_tcp_close") {
            execution_engine.add_global_mapping(&f, izel_net_tcp_close as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_udp_bind") {
            execution_engine.add_global_mapping(&f, izel_net_udp_bind as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_udp_local_port") {
            execution_engine.add_global_mapping(&f, izel_net_udp_local_port as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_udp_send_to") {
            execution_engine.add_global_mapping(&f, izel_net_udp_send_to as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_udp_recv") {
            execution_engine.add_global_mapping(&f, izel_net_udp_recv as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_udp_recv_hex") {
            execution_engine.add_global_mapping(&f, izel_net_udp_recv_hex as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_str_slice") {
            execution_engine.add_global_mapping(&f, izel_str_slice as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_str_concat") {
            execution_engine.add_global_mapping(&f, izel_str_concat as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_str_trim") {
            execution_engine.add_global_mapping(&f, izel_str_trim as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_str_replace") {
            execution_engine.add_global_mapping(&f, izel_str_replace as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_str_to_lower") {
            execution_engine.add_global_mapping(&f, izel_str_to_lower as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_str_to_upper") {
            execution_engine.add_global_mapping(&f, izel_str_to_upper as *const () as usize);
        }
        #[cfg(target_os = "linux")]
        if let Some(f) = self.module.get_function("madvise") {
            execution_engine.add_global_mapping(&f, libc::madvise as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_udp_close") {
            execution_engine.add_global_mapping(&f, izel_net_udp_close as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_sync_atomic_new") {
            execution_engine.add_global_mapping(&f, izel_sync_atomic_new as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_sync_atomic_load") {
            execution_engine.add_global_mapping(&f, izel_sync_atomic_load as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_sync_atomic_store") {
            execution_engine.add_global_mapping(&f, izel_sync_atomic_store as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_sync_atomic_fetch_add") {
            execution_engine
                .add_global_mapping(&f, izel_sync_atomic_fetch_add as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_sync_atomic_cas") {
            execution_engine.add_global_mapping(&f, izel_sync_atomic_cas as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_sync_atomic_free") {
            execution_engine.add_global_mapping(&f, izel_sync_atomic_free as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_sync_mutex_new") {
            execution_engine.add_global_mapping(&f, izel_sync_mutex_new as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_sync_mutex_get") {
            execution_engine.add_global_mapping(&f, izel_sync_mutex_get as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_sync_mutex_set") {
            execution_engine.add_global_mapping(&f, izel_sync_mutex_set as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_sync_mutex_add") {
            execution_engine.add_global_mapping(&f, izel_sync_mutex_add as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_sync_mutex_free") {
            execution_engine.add_global_mapping(&f, izel_sync_mutex_free as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_sync_chan_new") {
            execution_engine.add_global_mapping(&f, izel_sync_chan_new as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_sync_chan_send") {
            execution_engine.add_global_mapping(&f, izel_sync_chan_send as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_sync_chan_recv") {
            execution_engine.add_global_mapping(&f, izel_sync_chan_recv as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_sync_chan_free") {
            execution_engine.add_global_mapping(&f, izel_sync_chan_free as *const () as usize);
        }
        if let Some(f) = self
            .module
            .get_function("izel_thread_available_parallelism")
        {
            execution_engine
                .add_global_mapping(&f, izel_thread_available_parallelism as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_thread_current_id") {
            execution_engine.add_global_mapping(&f, izel_thread_current_id as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_thread_yield") {
            execution_engine.add_global_mapping(&f, izel_thread_yield as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_thread_sleep_ms") {
            execution_engine.add_global_mapping(&f, izel_thread_sleep_ms as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_thread_spawn_add") {
            execution_engine.add_global_mapping(&f, izel_thread_spawn_add as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_thread_join") {
            execution_engine.add_global_mapping(&f, izel_thread_join as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_net_https_request") {
            execution_engine.add_global_mapping(&f, izel_net_https_request as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_ui_window_open") {
            execution_engine.add_global_mapping(&f, izel_ui_window_open as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_ui_window_clear") {
            execution_engine.add_global_mapping(&f, izel_ui_window_clear as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_ui_window_fill_rect") {
            execution_engine.add_global_mapping(&f, izel_ui_window_fill_rect as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_ui_window_draw_text") {
            execution_engine.add_global_mapping(&f, izel_ui_window_draw_text as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_ui_window_present") {
            execution_engine.add_global_mapping(&f, izel_ui_window_present as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_ui_window_push_event") {
            execution_engine
                .add_global_mapping(&f, izel_ui_window_push_event as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_ui_window_poll_event") {
            execution_engine
                .add_global_mapping(&f, izel_ui_window_poll_event as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_ui_window_get_pixel") {
            execution_engine.add_global_mapping(&f, izel_ui_window_get_pixel as *const () as usize);
        }
        if let Some(f) = self.module.get_function("izel_ui_window_close") {
            execution_engine.add_global_mapping(&f, izel_ui_window_close as *const () as usize);
        }
        let rt_mappings: &[(&str, usize)] = &[
            ("_iz_Vec::new", izel_rt_vec_new as *const () as usize),
            ("_iz_push", izel_rt_vec_push as *const () as usize),
            ("_iz_len", izel_rt_vec_len as *const () as usize),
            ("_iz_vec_get", izel_rt_vec_get as *const () as usize),
            ("_iz_HashMap::new", izel_rt_map_new as *const () as usize),
            ("_iz_BTreeMap::new", izel_rt_map_new as *const () as usize),
            ("_iz_insert", izel_rt_map_insert as *const () as usize),
            ("_iz_map_get", izel_rt_map_get as *const () as usize),
            ("_iz_map_len", izel_rt_map_len as *const () as usize),
            (
                "izel_rt_shape_alloc",
                izel_rt_shape_alloc as *const () as usize,
            ),
            ("izel_rt_shape_set", izel_rt_shape_set as *const () as usize),
            ("izel_rt_shape_get", izel_rt_shape_get as *const () as usize),
            ("_iz_next", izel_rt_iter_next as *const () as usize),
            ("_iz_take", izel_rt_iter_take as *const () as usize),
            ("_iz_fold", izel_rt_iter_fold as *const () as usize),
            ("_iz_tide_spawn", izel_rt_tide_spawn as *const () as usize),
            ("_iz_tide_yield", izel_rt_tide_yield as *const () as usize),
            (
                "_iz_tide_join_all",
                izel_rt_tide_join_all as *const () as usize,
            ),
            ("_iz_zone_depth", izel_rt_zone_depth as *const () as usize),
            ("_iz_zone_enter", izel_rt_zone_enter as *const () as usize),
            ("_iz_zone_exit", izel_rt_zone_exit as *const () as usize),
            (
                "izel_rt_zone_enter",
                izel_rt_zone_enter as *const () as usize,
            ),
            ("izel_rt_zone_exit", izel_rt_zone_exit as *const () as usize),
        ];
        for &(sym, addr) in rt_mappings {
            if let Some(f) = self.module.get_function(sym) {
                execution_engine.add_global_mapping(&f, addr);
            }
        }
        #[cfg(windows)]
        {
            let win_c_mappings: &[(&str, usize)] = &[
                ("printf", libc::printf as *const () as usize),
                ("snprintf", libc::snprintf as *const () as usize),
                ("sprintf", libc::sprintf as *const () as usize),
                ("puts", libc::puts as *const () as usize),
                ("putchar", libc::putchar as *const () as usize),
                ("malloc", libc::malloc as *const () as usize),
                ("calloc", libc::calloc as *const () as usize),
                ("realloc", libc::realloc as *const () as usize),
                ("free", libc::free as *const () as usize),
                ("memcpy", libc::memcpy as *const () as usize),
                ("memmove", libc::memmove as *const () as usize),
                ("memset", libc::memset as *const () as usize),
                ("memcmp", libc::memcmp as *const () as usize),
                ("strlen", libc::strlen as *const () as usize),
                ("strcmp", libc::strcmp as *const () as usize),
                ("strncmp", libc::strncmp as *const () as usize),
                ("strcpy", libc::strcpy as *const () as usize),
                ("strncpy", libc::strncpy as *const () as usize),
                ("fopen", libc::fopen as *const () as usize),
                ("fclose", libc::fclose as *const () as usize),
                ("fseek", libc::fseek as *const () as usize),
                ("ftell", libc::ftell as *const () as usize),
                ("fread", libc::fread as *const () as usize),
                ("fwrite", libc::fwrite as *const () as usize),
                ("fflush", libc::fflush as *const () as usize),
                ("exit", libc::exit as *const () as usize),
                ("_exit", libc::_exit as *const () as usize),
                ("abort", libc::abort as *const () as usize),
                ("getchar", libc::getchar as *const () as usize),
                ("system", libc::system as *const () as usize),
                ("write", win_posix_write as *const () as usize),
                ("read", win_posix_read as *const () as usize),
                ("open", libc::open as *const () as usize),
                ("close", libc::close as *const () as usize),
                ("lseek", libc::lseek as *const () as usize),
                ("fork", win_posix_unsupported_i32 as *const () as usize),
                ("execvp", win_posix_unsupported_i32 as *const () as usize),
                ("waitpid", win_posix_unsupported_i32 as *const () as usize),
                ("atoi", atoi as *const () as usize),
                ("atol", atol as *const () as usize),
                ("strtol", strtol as *const () as usize),
                ("strtod", strtod as *const () as usize),
                ("sqrt", win_c_sqrt as *const () as usize),
                ("sin", win_c_sin as *const () as usize),
                ("cos", win_c_cos as *const () as usize),
                ("tan", win_c_tan as *const () as usize),
                ("pow", win_c_pow as *const () as usize),
                ("floor", win_c_floor as *const () as usize),
                ("ceil", win_c_ceil as *const () as usize),
                ("fabs", win_c_fabs as *const () as usize),
            ];
            for &(sym, addr) in win_c_mappings {
                if let Some(f) = self.module.get_function(sym) {
                    execution_engine.add_global_mapping(&f, addr);
                }
            }
        }

        const KNOWN_C_SYMBOLS: &[&str] = &[
            "printf", "puts", "putchar", "getchar", "write", "read", "open", "close", "lseek",
            "malloc", "calloc", "realloc", "free", "madvise", "memcpy", "memmove", "memset",
            "memcmp", "strlen", "strcmp", "strncmp", "strcpy", "strncpy", "snprintf", "sprintf",
            "fopen", "fclose", "system", "fseek", "ftell", "fread", "fwrite", "fflush", "exit",
            "_exit", "abort", "fork", "execvp", "waitpid", "atoi", "atol", "strtol", "strtod",
            "sqrt", "sin", "cos", "tan", "pow", "floor", "ceil", "fabs",
        ];
        for f in self.module.get_functions() {
            if f.count_basic_blocks() == 0 {
                let name = f.get_name().to_string_lossy();
                let is_rt_mapped = rt_mappings.iter().any(|(sym, _)| *sym == name.as_ref());
                if !name.starts_with("llvm.")
                    && !name.starts_with("izel_io_")
                    && !name.starts_with("izel_env_")
                    && !name.starts_with("izel_time_")
                    && !name.starts_with("izel_rand_")
                    && !name.starts_with("izel_args_")
                    && !name.starts_with("izel_proc_")
                    && !name.starts_with("izel_fs_")
                    && !name.starts_with("izel_net_")
                    && !name.starts_with("izel_sync_")
                    && !name.starts_with("izel_thread_")
                    && !name.starts_with("izel_str_")
                    && !name.starts_with("izel_ui_")
                    && !is_rt_mapped
                    && !KNOWN_C_SYMBOLS.contains(&name.as_ref())
                {
                    return Err(anyhow!(
                        "LLVM JIT Error: unresolved external function '{}'",
                        name
                    ));
                }
            }
        }

        Ok(execution_engine)
    }

    pub fn run_jit_with_opt(
        &self,
        opt_level: inkwell::OptimizationLevel,
        lto: bool,
    ) -> Result<i32> {
        let execution_engine = self.prepare_jit_engine(opt_level, lto)?;

        let ret_bw = self
            .module
            .get_function("_iz_main")
            .and_then(|f| f.get_type().get_return_type())
            .and_then(|rt| match rt {
                inkwell::types::BasicTypeEnum::IntType(it) => Some(it.get_bit_width()),
                _ => None,
            });
        unsafe {
            println!("--- JIT Execution ---");
            let addr = execution_engine
                .get_function_address("_iz_main")
                .map_err(jit_lookup_err)?;
            let res: i32 = match ret_bw {
                None => {
                    let main_fn: unsafe extern "C" fn() = std::mem::transmute(addr);
                    main_fn();
                    0
                }
                Some(1) => {
                    let main_fn: unsafe extern "C" fn() -> u8 = std::mem::transmute(addr);
                    (main_fn() & 1) as i32
                }
                Some(8) => {
                    let main_fn: unsafe extern "C" fn() -> i8 = std::mem::transmute(addr);
                    main_fn() as i32
                }
                Some(16) => {
                    let main_fn: unsafe extern "C" fn() -> i16 = std::mem::transmute(addr);
                    main_fn() as i32
                }
                Some(64) => {
                    let main_fn: unsafe extern "C" fn() -> i64 = std::mem::transmute(addr);
                    main_fn() as i32
                }
                Some(128) => {
                    let main_fn: unsafe extern "C" fn() -> i128 = std::mem::transmute(addr);
                    main_fn() as i32
                }
                Some(_) => {
                    let main_fn: unsafe extern "C" fn() -> i32 = std::mem::transmute(addr);
                    main_fn()
                }
            };
            println!("JIT Exit Code: {}", res);
            println!("----------------------");
            Ok(res)
        }
    }

    /// Execute a list of `@bench`-annotated zero-argument functions via LLVM JIT,
    /// collecting warmup + per-iteration timing statistics (min/median/mean/p95/max ns).
    pub fn run_jit_bench_suite(
        &self,
        bench_names: &[String],
        warmup: usize,
        iterations: usize,
        opt_level: inkwell::OptimizationLevel,
        lto: bool,
    ) -> Result<Vec<JitBenchOutcome>> {
        let execution_engine = self.prepare_jit_engine(opt_level, lto)?;
        let iters = iterations.max(1);
        let mut outcomes = Vec::with_capacity(bench_names.len());

        let err_outcome = |name: &str, msg: String| JitBenchOutcome {
            name: name.to_string(),
            warmup,
            iterations: iters,
            total_ns: 0,
            min_ns: 0,
            median_ns: 0,
            mean_ns: 0.0,
            p95_ns: 0,
            max_ns: 0,
            ops_per_sec: 0.0,
            error: Some(msg),
        };

        for name in bench_names {
            let sym = if self.module.get_function(&format!("_iz_{}", name)).is_some() {
                format!("_iz_{}", name)
            } else {
                name.clone()
            };
            let Some(func) = self.module.get_function(&sym) else {
                outcomes.push(err_outcome(
                    name,
                    format!("symbol '{}' not found in LLVM module", sym),
                ));
                continue;
            };
            if func.count_params() != 0 || func.get_type().is_var_arg() {
                outcomes.push(err_outcome(
                    name,
                    "@bench function must take 0 non-variadic parameters".to_string(),
                ));
                continue;
            }
            if func.count_basic_blocks() == 0 {
                outcomes.push(err_outcome(
                    name,
                    format!("@bench function '{}' has no body", sym),
                ));
                continue;
            }

            let ret_type = func.get_type().get_return_type();
            let sample_res: std::result::Result<Vec<u64>, String> = unsafe {
                macro_rules! measure_fn {
                    ($fty:ty) => {
                        match execution_engine.get_function_address(&sym) {
                            Ok(addr) => {
                                let f: $fty = std::mem::transmute(addr);
                                for _ in 0..warmup {
                                    std::hint::black_box(f());
                                }
                                let mut samples = Vec::with_capacity(iters);
                                for _ in 0..iters {
                                    let t0 = std::time::Instant::now();
                                    std::hint::black_box(f());
                                    let dt = t0.elapsed().as_nanos().min(u64::MAX as u128) as u64;
                                    samples.push(dt);
                                }
                                Ok(samples)
                            }
                            Err(e) => Err(format!("LLVM JIT Error: {}", e)),
                        }
                    };
                }

                match ret_type {
                    None => measure_fn!(unsafe extern "C" fn()),
                    Some(inkwell::types::BasicTypeEnum::IntType(it)) => match it.get_bit_width() {
                        1 | 8 => measure_fn!(unsafe extern "C" fn() -> u8),
                        16 => measure_fn!(unsafe extern "C" fn() -> i16),
                        32 => measure_fn!(unsafe extern "C" fn() -> i32),
                        64 => measure_fn!(unsafe extern "C" fn() -> i64),
                        128 => measure_fn!(unsafe extern "C" fn() -> i128),
                        bw => Err(format!("unsupported @bench integer return width i{}", bw)),
                    },
                    Some(inkwell::types::BasicTypeEnum::FloatType(ft)) => {
                        if ft == self.context.f64_type() {
                            measure_fn!(unsafe extern "C" fn() -> f64)
                        } else if ft == self.context.f32_type() {
                            measure_fn!(unsafe extern "C" fn() -> f32)
                        } else {
                            Err(format!("unsupported @bench float return type {:?}", ft))
                        }
                    }
                    Some(other) => Err(format!("unsupported @bench return type {:?}", other)),
                }
            };

            match sample_res {
                Ok(mut samples) => {
                    let total_ns: u128 = samples.iter().map(|&v| v as u128).sum();
                    samples.sort_unstable();
                    let n = samples.len();
                    let min_ns = samples[0];
                    let max_ns = samples[n - 1];
                    let median_ns = if n % 2 == 1 {
                        samples[n / 2]
                    } else {
                        ((samples[n / 2 - 1] as u128 + samples[n / 2] as u128) / 2) as u64
                    };
                    let p95_idx = ((n * 95).div_ceil(100)).saturating_sub(1).min(n - 1);
                    let p95_ns = samples[p95_idx];
                    let mean_ns = total_ns as f64 / n as f64;
                    let ops_per_sec = compute_ops_per_sec(mean_ns);
                    outcomes.push(JitBenchOutcome {
                        name: name.clone(),
                        warmup,
                        iterations: n,
                        total_ns,
                        min_ns,
                        median_ns,
                        mean_ns,
                        p95_ns,
                        max_ns,
                        ops_per_sec,
                        error: None,
                    });
                }
                Err(msg) => outcomes.push(err_outcome(name, msg)),
            }
        }

        Ok(outcomes)
    }

    /// Execute a list of `@test`-annotated zero-argument functions via LLVM JIT.
    ///
    /// Return convention:
    /// - `void` (`()`): passes (exit code 0)
    /// - `bool` (`i1`): `true` passes (exit code 0), `false` fails (exit code 1)
    /// - integer (`i8`/`i16`/`i32`/`i64`/`i128`): `0` passes, non-zero fails
    pub fn run_jit_test_suite(
        &self,
        test_names: &[String],
        opt_level: inkwell::OptimizationLevel,
        lto: bool,
    ) -> Result<Vec<JitTestOutcome>> {
        let execution_engine = self.prepare_jit_engine(opt_level, lto)?;
        let mut outcomes = Vec::with_capacity(test_names.len());

        for name in test_names {
            let sym = if self.module.get_function(&format!("_iz_{}", name)).is_some() {
                format!("_iz_{}", name)
            } else {
                name.clone()
            };
            let Some(func) = self.module.get_function(&sym) else {
                outcomes.push(JitTestOutcome {
                    name: name.clone(),
                    passed: false,
                    exit_code: -1,
                    error: Some(format!("symbol '{}' not found in LLVM module", sym)),
                });
                continue;
            };
            if func.count_params() != 0 || func.get_type().is_var_arg() {
                outcomes.push(JitTestOutcome {
                    name: name.clone(),
                    passed: false,
                    exit_code: -1,
                    error: Some("@test function must take 0 non-variadic parameters".to_string()),
                });
                continue;
            }
            if func.count_basic_blocks() == 0 {
                outcomes.push(JitTestOutcome {
                    name: name.clone(),
                    passed: false,
                    exit_code: -1,
                    error: Some(format!("@test function '{}' has no body", sym)),
                });
                continue;
            }
            let ret_type = func.get_type().get_return_type();
            #[cfg(test)]
            let addr_res = if take_forced_codegen_err(5).is_some() {
                Err(inkwell::execution_engine::FunctionLookupError::FunctionNotFound)
            } else {
                execution_engine.get_function_address(&sym)
            };
            #[cfg(not(test))]
            let addr_res = execution_engine.get_function_address(&sym);
            let addr = match addr_res {
                Ok(a) => a,
                Err(e) => {
                    outcomes.push(jit_test_error(name, e));
                    continue;
                }
            };
            let outcome = unsafe {
                match ret_type {
                    None => {
                        let f: unsafe extern "C" fn() = std::mem::transmute(addr);
                        f();
                        JitTestOutcome {
                            name: name.clone(),
                            passed: true,
                            exit_code: 0,
                            error: None,
                        }
                    }
                    Some(inkwell::types::BasicTypeEnum::IntType(it)) => {
                        let bw = it.get_bit_width();
                        match bw {
                            1 => {
                                let f: unsafe extern "C" fn() -> u8 = std::mem::transmute(addr);
                                let ok = (f() & 1) != 0;
                                JitTestOutcome {
                                    name: name.clone(),
                                    passed: ok,
                                    exit_code: if ok { 0 } else { 1 },
                                    error: if ok {
                                        None
                                    } else {
                                        Some("returned false".to_string())
                                    },
                                }
                            }
                            8 => {
                                let f: unsafe extern "C" fn() -> i8 = std::mem::transmute(addr);
                                let code = f() as i32;
                                JitTestOutcome {
                                    name: name.clone(),
                                    passed: code == 0,
                                    exit_code: code,
                                    error: None,
                                }
                            }
                            16 => {
                                let f: unsafe extern "C" fn() -> i16 = std::mem::transmute(addr);
                                let code = f() as i32;
                                JitTestOutcome {
                                    name: name.clone(),
                                    passed: code == 0,
                                    exit_code: code,
                                    error: None,
                                }
                            }
                            32 => {
                                let f: unsafe extern "C" fn() -> i32 = std::mem::transmute(addr);
                                let code = f();
                                JitTestOutcome {
                                    name: name.clone(),
                                    passed: code == 0,
                                    exit_code: code,
                                    error: None,
                                }
                            }
                            64 => {
                                let f: unsafe extern "C" fn() -> i64 = std::mem::transmute(addr);
                                let raw = f();
                                let passed = raw == 0;
                                let exit_code = if passed {
                                    0
                                } else if (raw as i32) == 0 {
                                    1
                                } else {
                                    raw as i32
                                };
                                JitTestOutcome {
                                    name: name.clone(),
                                    passed,
                                    exit_code,
                                    error: None,
                                }
                            }
                            128 => {
                                let f: unsafe extern "C" fn() -> i128 = std::mem::transmute(addr);
                                let raw = f();
                                let passed = raw == 0;
                                let exit_code = if passed {
                                    0
                                } else if (raw as i32) == 0 {
                                    1
                                } else {
                                    raw as i32
                                };
                                JitTestOutcome {
                                    name: name.clone(),
                                    passed,
                                    exit_code,
                                    error: None,
                                }
                            }
                            other => JitTestOutcome {
                                name: name.clone(),
                                passed: false,
                                exit_code: -1,
                                error: Some(format!(
                                    "unsupported @test integer return width i{} (expected void, bool, i8, i16, i32, i64, or i128)",
                                    other
                                )),
                            },
                        }
                    }
                    Some(_) => JitTestOutcome {
                        name: name.clone(),
                        passed: false,
                        exit_code: -1,
                        error: Some(
                            "unsupported @test return type (expected void, bool, or integer)"
                                .to_string(),
                        ),
                    },
                }
            };
            outcomes.push(outcome);
        }

        Ok(outcomes)
    }

    pub fn ensure_c_main_wrapper(&self) -> Result<()> {
        if self.module.get_function("main").is_some() {
            return Ok(());
        }
        let Some(iz_main) = self.module.get_function("_iz_main") else {
            return Ok(());
        };
        let i32_ty = self.context.i32_type();
        let ptr_ty = self.context.ptr_type(inkwell::AddressSpace::default());
        let main_ty = i32_ty.fn_type(&[i32_ty.into(), ptr_ty.into()], false);
        let c_main = self.module.add_function("main", main_ty, None);
        let entry = self.context.append_basic_block(c_main, "entry");
        let builder = self.context.create_builder();
        builder.position_at_end(entry);
        let (g_argc, g_argv) = self.get_or_declare_aot_arg_globals();
        let argc_param = c_main.get_nth_param(0).unwrap().into_int_value();
        let argv_param = c_main.get_nth_param(1).unwrap().into_pointer_value();
        builder
            .build_store(g_argc.as_pointer_value(), argc_param)
            .expect("LLVM IR builder");
        builder
            .build_store(g_argv.as_pointer_value(), argv_param)
            .expect("LLVM IR builder");
        let call = builder
            .build_call(iz_main, &[], "iz_main_ret")
            .expect("LLVM IR builder");
        let ret_val = match call.try_as_basic_value().basic() {
            Some(val) if val.is_int_value() => {
                let int_val = val.into_int_value();
                let bw = int_val.get_type().get_bit_width();
                if bw == 32 {
                    int_val
                } else if bw < 32 {
                    builder
                        .build_int_z_extend(int_val, i32_ty, "ret_i32")
                        .expect("LLVM IR builder")
                } else {
                    builder
                        .build_int_truncate(int_val, i32_ty, "ret_i32")
                        .expect("LLVM IR builder")
                }
            }
            _ => i32_ty.const_zero(),
        };
        builder
            .build_return(Some(&ret_val))
            .expect("LLVM IR builder");
        self.materialize_aot_shape_runtime();
        self.materialize_aot_zone_runtime();
        for f in self.module.get_functions() {
            if f.count_basic_blocks() > 0 && f.get_name().to_str() != Ok("main") {
                f.set_linkage(inkwell::module::Linkage::Internal);
            }
        }
        Ok(())
    }

    fn materialize_aot_zone_runtime(&self) {
        let enter_fn = self
            .module
            .get_function("_iz_zone_enter")
            .filter(|f| f.count_basic_blocks() == 0);
        let exit_fn = self
            .module
            .get_function("_iz_zone_exit")
            .filter(|f| f.count_basic_blocks() == 0);
        let depth_fn = self
            .module
            .get_function("_iz_zone_depth")
            .filter(|f| f.count_basic_blocks() == 0);
        if enter_fn.is_none() && exit_fn.is_none() && depth_fn.is_none() {
            return;
        }

        let i32_ty = self.context.i32_type();
        let g_depth = self
            .module
            .get_global("__izel_aot_zone_depth")
            .unwrap_or_else(|| {
                let g = self
                    .module
                    .add_global(i32_ty, None, "__izel_aot_zone_depth");
                g.set_initializer(&i32_ty.const_zero());
                g.set_linkage(inkwell::module::Linkage::Internal);
                g
            });

        if let Some(f) = enter_fn {
            let entry = self.context.append_basic_block(f, "entry");
            let b = self.context.create_builder();
            b.position_at_end(entry);
            let cur = b
                .build_load(i32_ty, g_depth.as_pointer_value(), "zd")
                .expect("LLVM IR builder")
                .into_int_value();
            let next = b
                .build_int_add(cur, i32_ty.const_int(1, false), "zd_inc")
                .expect("LLVM IR builder");
            b.build_store(g_depth.as_pointer_value(), next)
                .expect("LLVM IR builder");
            b.build_return(None).expect("LLVM IR builder");
        }
        if let Some(f) = exit_fn {
            let entry = self.context.append_basic_block(f, "entry");
            let b = self.context.create_builder();
            b.position_at_end(entry);
            let cur = b
                .build_load(i32_ty, g_depth.as_pointer_value(), "zd")
                .expect("LLVM IR builder")
                .into_int_value();
            let is_pos = b
                .build_int_compare(IntPredicate::SGT, cur, i32_ty.const_zero(), "zd_pos")
                .expect("LLVM IR builder");
            let dec = b
                .build_int_sub(cur, i32_ty.const_int(1, false), "zd_dec")
                .expect("LLVM IR builder");
            let next = b
                .build_select(is_pos, dec, i32_ty.const_zero(), "zd_clamped")
                .expect("LLVM IR builder");
            b.build_store(g_depth.as_pointer_value(), next)
                .expect("LLVM IR builder");
            b.build_return(None).expect("LLVM IR builder");
        }
        if let Some(f) = depth_fn {
            let entry = self.context.append_basic_block(f, "entry");
            let b = self.context.create_builder();
            b.position_at_end(entry);
            let cur = b
                .build_load(i32_ty, g_depth.as_pointer_value(), "zd")
                .expect("LLVM IR builder");
            b.build_return(Some(&cur)).expect("LLVM IR builder");
        }
    }

    fn materialize_aot_shape_runtime(&self) {
        let needs_alloc = self
            .module
            .get_function("izel_rt_shape_alloc")
            .is_some_and(|f| f.count_basic_blocks() == 0);
        let needs_set = self
            .module
            .get_function("izel_rt_shape_set")
            .is_some_and(|f| f.count_basic_blocks() == 0);
        let needs_get = self
            .module
            .get_function("izel_rt_shape_get")
            .is_some_and(|f| f.count_basic_blocks() == 0);
        if !needs_alloc && !needs_set && !needs_get {
            return;
        }

        let i32_ty = self.context.i32_type();
        let i64_ty = self.context.i64_type();
        let offs_arr_ty = i32_ty.array_type(8192);
        let data_arr_ty = i64_ty.array_type(65536);

        let g_next_handle = self
            .module
            .add_global(i32_ty, None, "__izel_aot_shapes_next_handle");
        g_next_handle.set_initializer(&i32_ty.const_int(1, false));
        g_next_handle.set_linkage(inkwell::module::Linkage::Internal);

        let g_next_off = self
            .module
            .add_global(i32_ty, None, "__izel_aot_shapes_next_off");
        g_next_off.set_initializer(&i32_ty.const_zero());
        g_next_off.set_linkage(inkwell::module::Linkage::Internal);

        let g_offs = self
            .module
            .add_global(offs_arr_ty, None, "__izel_aot_shapes_offs");
        g_offs.set_initializer(&offs_arr_ty.const_zero());
        g_offs.set_linkage(inkwell::module::Linkage::Internal);

        let g_lens = self
            .module
            .add_global(offs_arr_ty, None, "__izel_aot_shapes_lens");
        g_lens.set_initializer(&offs_arr_ty.const_zero());
        g_lens.set_linkage(inkwell::module::Linkage::Internal);

        let g_data = self
            .module
            .add_global(data_arr_ty, None, "__izel_aot_shapes_data");
        g_data.set_initializer(&data_arr_ty.const_zero());
        g_data.set_linkage(inkwell::module::Linkage::Internal);

        let b = self.context.create_builder();
        let zero64 = i64_ty.const_zero();

        let alwaysinline_kind =
            inkwell::attributes::Attribute::get_named_enum_kind_id("alwaysinline");
        let alwaysinline_attr = self.context.create_enum_attribute(alwaysinline_kind, 0);
        if needs_alloc {
            let f = self.module.get_function("izel_rt_shape_alloc").unwrap();
            f.set_linkage(inkwell::module::Linkage::Internal);
            f.add_attribute(
                inkwell::attributes::AttributeLoc::Function,
                alwaysinline_attr,
            );
            let bb = self.context.append_basic_block(f, "entry");
            b.position_at_end(bb);
            let count = f.get_nth_param(0).unwrap().into_int_value();
            let h = b
                .build_load(i32_ty, g_next_handle.as_pointer_value(), "h")
                .expect("LLVM IR builder")
                .into_int_value();
            let off = b
                .build_load(i32_ty, g_next_off.as_pointer_value(), "off")
                .expect("LLVM IR builder")
                .into_int_value();
            let h_ok = b
                .build_int_compare(
                    inkwell::IntPredicate::ULT,
                    h,
                    i32_ty.const_int(8192, false),
                    "h_ok",
                )
                .expect("LLVM IR builder");
            let count_ok = b
                .build_int_compare(
                    inkwell::IntPredicate::SGE,
                    count,
                    i32_ty.const_zero(),
                    "cnt_ok",
                )
                .expect("LLVM IR builder");
            let off64 = b
                .build_int_z_extend(off, i64_ty, "off64")
                .expect("LLVM IR builder");
            let count64 = b
                .build_int_z_extend(count, i64_ty, "cnt64")
                .expect("LLVM IR builder");
            let off_next64 = b
                .build_int_add(off64, count64, "off_next64")
                .expect("LLVM IR builder");
            let data_ok = b
                .build_int_compare(
                    inkwell::IntPredicate::ULE,
                    off_next64,
                    i64_ty.const_int(65536, false),
                    "data_ok",
                )
                .expect("LLVM IR builder");
            let off_next = b
                .build_int_truncate(off_next64, i32_ty, "off_next")
                .expect("LLVM IR builder");
            let ok_1 = b.build_and(h_ok, count_ok, "ok1").expect("LLVM IR builder");
            let ok_all = b
                .build_and(ok_1, data_ok, "ok_all")
                .expect("LLVM IR builder");
            let ok_bb = self.context.append_basic_block(f, "alloc_ok");
            let oob_bb = self.context.append_basic_block(f, "alloc_oob");
            b.build_conditional_branch(ok_all, ok_bb, oob_bb)
                .expect("LLVM IR builder");
            b.position_at_end(oob_bb);
            b.build_return(Some(&i32_ty.const_zero()))
                .expect("LLVM IR builder");
            b.position_at_end(ok_bb);
            let h_next = b
                .build_int_add(h, i32_ty.const_int(1, false), "h_next")
                .expect("LLVM IR builder");
            b.build_store(g_next_handle.as_pointer_value(), h_next)
                .expect("LLVM IR builder");
            b.build_store(g_next_off.as_pointer_value(), off_next)
                .expect("LLVM IR builder");
            let h64 = b
                .build_int_z_extend(h, i64_ty, "h64")
                .expect("LLVM IR builder");
            let off_ptr = unsafe {
                b.build_in_bounds_gep(
                    offs_arr_ty,
                    g_offs.as_pointer_value(),
                    &[zero64, h64],
                    "off_ptr",
                )
                .expect("LLVM IR builder")
            };
            b.build_store(off_ptr, off).expect("LLVM IR builder");
            let len_ptr = unsafe {
                b.build_in_bounds_gep(
                    offs_arr_ty,
                    g_lens.as_pointer_value(),
                    &[zero64, h64],
                    "len_ptr",
                )
                .expect("LLVM IR builder")
            };
            b.build_store(len_ptr, count).expect("LLVM IR builder");
            b.build_return(Some(&h)).expect("LLVM IR builder");
        }

        if needs_set {
            let f = self.module.get_function("izel_rt_shape_set").unwrap();
            f.set_linkage(inkwell::module::Linkage::Internal);
            f.add_attribute(
                inkwell::attributes::AttributeLoc::Function,
                alwaysinline_attr,
            );
            let bb = self.context.append_basic_block(f, "entry");
            let load_h_bb = self.context.append_basic_block(f, "set_load_h");
            let load_base_bb = self.context.append_basic_block(f, "set_load_base");
            let store_bb = self.context.append_basic_block(f, "set_store");
            let oob_bb = self.context.append_basic_block(f, "set_oob");
            b.position_at_end(bb);
            let handle_ptr = f.get_nth_param(0).unwrap().into_pointer_value();
            let idx = f.get_nth_param(1).unwrap().into_int_value();
            let val = f.get_nth_param(2).unwrap().into_int_value();
            let ptr_null = b
                .build_is_null(handle_ptr, "ptr_null")
                .expect("LLVM IR builder");
            let idx_neg = b
                .build_int_compare(
                    inkwell::IntPredicate::SLT,
                    idx,
                    i32_ty.const_zero(),
                    "idx_neg",
                )
                .expect("LLVM IR builder");
            let bad0 = b
                .build_or(ptr_null, idx_neg, "bad0")
                .expect("LLVM IR builder");
            b.build_conditional_branch(bad0, oob_bb, load_h_bb)
                .expect("LLVM IR builder");

            b.position_at_end(load_h_bb);
            let h = b
                .build_load(i32_ty, handle_ptr, "h")
                .expect("LLVM IR builder")
                .into_int_value();
            let h_ge1 = b
                .build_int_compare(
                    inkwell::IntPredicate::SGE,
                    h,
                    i32_ty.const_int(1, false),
                    "h_ge1",
                )
                .expect("LLVM IR builder");
            let h_lt = b
                .build_int_compare(
                    inkwell::IntPredicate::SLT,
                    h,
                    i32_ty.const_int(8192, false),
                    "h_lt",
                )
                .expect("LLVM IR builder");
            let h_ok = b.build_and(h_ge1, h_lt, "h_ok").expect("LLVM IR builder");
            b.build_conditional_branch(h_ok, load_base_bb, oob_bb)
                .expect("LLVM IR builder");

            b.position_at_end(load_base_bb);
            let h64 = b
                .build_int_z_extend(h, i64_ty, "h64")
                .expect("LLVM IR builder");
            let off_ptr = unsafe {
                b.build_in_bounds_gep(
                    offs_arr_ty,
                    g_offs.as_pointer_value(),
                    &[zero64, h64],
                    "off_ptr",
                )
                .expect("LLVM IR builder")
            };
            let base = b
                .build_load(i32_ty, off_ptr, "base")
                .expect("LLVM IR builder")
                .into_int_value();
            let len_ptr = unsafe {
                b.build_in_bounds_gep(
                    offs_arr_ty,
                    g_lens.as_pointer_value(),
                    &[zero64, h64],
                    "len_ptr",
                )
                .expect("LLVM IR builder")
            };
            let shape_len = b
                .build_load(i32_ty, len_ptr, "shape_len")
                .expect("LLVM IR builder")
                .into_int_value();
            let idx_in_shape = b
                .build_int_compare(inkwell::IntPredicate::ULT, idx, shape_len, "idx_in_shape")
                .expect("LLVM IR builder");
            let slot = b.build_int_add(base, idx, "slot").expect("LLVM IR builder");
            let slot_in_data = b
                .build_int_compare(
                    inkwell::IntPredicate::ULT,
                    slot,
                    i32_ty.const_int(65536, false),
                    "slot_ok",
                )
                .expect("LLVM IR builder");
            let slot_ok = b
                .build_and(idx_in_shape, slot_in_data, "slot_all_ok")
                .expect("LLVM IR builder");
            b.build_conditional_branch(slot_ok, store_bb, oob_bb)
                .expect("LLVM IR builder");

            b.position_at_end(store_bb);
            let slot64 = b
                .build_int_z_extend(slot, i64_ty, "slot64")
                .expect("LLVM IR builder");
            let val_ptr = unsafe {
                b.build_in_bounds_gep(
                    data_arr_ty,
                    g_data.as_pointer_value(),
                    &[zero64, slot64],
                    "val_ptr",
                )
                .expect("LLVM IR builder")
            };
            b.build_store(val_ptr, val).expect("LLVM IR builder");
            b.build_return(None).expect("LLVM IR builder");

            b.position_at_end(oob_bb);
            b.build_return(None).expect("LLVM IR builder");
        }

        if needs_get {
            let f = self.module.get_function("izel_rt_shape_get").unwrap();
            f.set_linkage(inkwell::module::Linkage::Internal);
            f.add_attribute(
                inkwell::attributes::AttributeLoc::Function,
                alwaysinline_attr,
            );
            let bb = self.context.append_basic_block(f, "entry");
            let load_h_bb = self.context.append_basic_block(f, "get_load_h");
            let load_base_bb = self.context.append_basic_block(f, "get_load_base");
            let load_val_bb = self.context.append_basic_block(f, "get_load_val");
            let oob_bb = self.context.append_basic_block(f, "get_oob");
            b.position_at_end(bb);
            let handle_ptr = f.get_nth_param(0).unwrap().into_pointer_value();
            let idx = f.get_nth_param(1).unwrap().into_int_value();
            let ptr_null = b
                .build_is_null(handle_ptr, "ptr_null")
                .expect("LLVM IR builder");
            let idx_neg = b
                .build_int_compare(
                    inkwell::IntPredicate::SLT,
                    idx,
                    i32_ty.const_zero(),
                    "idx_neg",
                )
                .expect("LLVM IR builder");
            let bad0 = b
                .build_or(ptr_null, idx_neg, "bad0")
                .expect("LLVM IR builder");
            b.build_conditional_branch(bad0, oob_bb, load_h_bb)
                .expect("LLVM IR builder");

            b.position_at_end(load_h_bb);
            let h = b
                .build_load(i32_ty, handle_ptr, "h")
                .expect("LLVM IR builder")
                .into_int_value();
            let h_ge1 = b
                .build_int_compare(
                    inkwell::IntPredicate::SGE,
                    h,
                    i32_ty.const_int(1, false),
                    "h_ge1",
                )
                .expect("LLVM IR builder");
            let h_lt = b
                .build_int_compare(
                    inkwell::IntPredicate::SLT,
                    h,
                    i32_ty.const_int(8192, false),
                    "h_lt",
                )
                .expect("LLVM IR builder");
            let h_ok = b.build_and(h_ge1, h_lt, "h_ok").expect("LLVM IR builder");
            b.build_conditional_branch(h_ok, load_base_bb, oob_bb)
                .expect("LLVM IR builder");

            b.position_at_end(load_base_bb);
            let h64 = b
                .build_int_z_extend(h, i64_ty, "h64")
                .expect("LLVM IR builder");
            let off_ptr = unsafe {
                b.build_in_bounds_gep(
                    offs_arr_ty,
                    g_offs.as_pointer_value(),
                    &[zero64, h64],
                    "off_ptr",
                )
                .expect("LLVM IR builder")
            };
            let base = b
                .build_load(i32_ty, off_ptr, "base")
                .expect("LLVM IR builder")
                .into_int_value();
            let len_ptr = unsafe {
                b.build_in_bounds_gep(
                    offs_arr_ty,
                    g_lens.as_pointer_value(),
                    &[zero64, h64],
                    "len_ptr",
                )
                .expect("LLVM IR builder")
            };
            let shape_len = b
                .build_load(i32_ty, len_ptr, "shape_len")
                .expect("LLVM IR builder")
                .into_int_value();
            let idx_in_shape = b
                .build_int_compare(inkwell::IntPredicate::ULT, idx, shape_len, "idx_in_shape")
                .expect("LLVM IR builder");
            let slot = b.build_int_add(base, idx, "slot").expect("LLVM IR builder");
            let slot_in_data = b
                .build_int_compare(
                    inkwell::IntPredicate::ULT,
                    slot,
                    i32_ty.const_int(65536, false),
                    "slot_ok",
                )
                .expect("LLVM IR builder");
            let slot_ok = b
                .build_and(idx_in_shape, slot_in_data, "slot_all_ok")
                .expect("LLVM IR builder");
            b.build_conditional_branch(slot_ok, load_val_bb, oob_bb)
                .expect("LLVM IR builder");

            b.position_at_end(load_val_bb);
            let slot64 = b
                .build_int_z_extend(slot, i64_ty, "slot64")
                .expect("LLVM IR builder");
            let val_ptr = unsafe {
                b.build_in_bounds_gep(
                    data_arr_ty,
                    g_data.as_pointer_value(),
                    &[zero64, slot64],
                    "val_ptr",
                )
                .expect("LLVM IR builder")
            };
            let val = b
                .build_load(i64_ty, val_ptr, "val")
                .expect("LLVM IR builder");
            b.build_return(Some(&val)).expect("LLVM IR builder");

            b.position_at_end(oob_bb);
            b.build_return(Some(&zero64)).expect("LLVM IR builder");
        }
    }

    fn prepare_and_optimize_target(
        &self,
        target_triple: Option<&str>,
        target_cpu: Option<&str>,
        opt_level: inkwell::OptimizationLevel,
        lto: bool,
    ) -> Result<inkwell::targets::TargetMachine> {
        use inkwell::passes::PassBuilderOptions;
        use inkwell::targets::{
            CodeModel, InitializationConfig, RelocMode, Target, TargetMachine, TargetTriple,
        };

        #[cfg(not(windows))]
        if target_triple.is_some() {
            Target::initialize_all(&InitializationConfig::default());
        } else {
            let _ = Target::initialize_native(&InitializationConfig::default());
        }
        #[cfg(windows)]
        let _ = Target::initialize_native(&InitializationConfig::default());
        let triple = match target_triple {
            Some(t) => TargetTriple::create(t),
            None => TargetMachine::get_default_triple(),
        };
        let target = Target::from_triple(&triple).map_err(|e| {
            anyhow!(
                "LLVM target error for '{}': {}",
                triple.as_str().to_string_lossy(),
                e
            )
        })?;
        let host_cpu;
        let host_features;
        let (cpu, features) = if target_cpu == Some("native")
            || (target_cpu.is_none()
                && target_triple.is_none()
                && opt_level == inkwell::OptimizationLevel::Aggressive)
        {
            host_cpu = TargetMachine::get_host_cpu_name();
            host_features = TargetMachine::get_host_cpu_features();
            (
                host_cpu.to_str().unwrap_or("generic"),
                host_features.to_str().unwrap_or(""),
            )
        } else if let Some(explicit_cpu) = target_cpu {
            (explicit_cpu, "")
        } else {
            ("generic", "")
        };
        let target_machine = target
            .create_target_machine(
                &triple,
                cpu,
                features,
                opt_level,
                RelocMode::PIC,
                CodeModel::Default,
            )
            .expect("valid target should create TargetMachine");

        self.module
            .set_data_layout(&target_machine.get_target_data().get_data_layout());
        self.module.set_triple(&triple);

        let nounwind_kind = inkwell::attributes::Attribute::get_named_enum_kind_id("nounwind");
        let nounwind_attr = self.context.create_enum_attribute(nounwind_kind, 0);
        let cpu_attr = if cpu != "generic" {
            Some(self.context.create_string_attribute("target-cpu", cpu))
        } else {
            None
        };
        let tune_attr = if cpu != "generic" {
            Some(self.context.create_string_attribute("tune-cpu", cpu))
        } else {
            None
        };
        let feat_attr = if !features.is_empty() {
            Some(
                self.context
                    .create_string_attribute("target-features", features),
            )
        } else {
            None
        };
        let has_aot_main = self.module.get_function("main").is_some();
        for f in self.module.get_functions() {
            let fname = f.get_name().to_str().unwrap_or("");
            if f.count_basic_blocks() > 0 {
                f.add_attribute(inkwell::attributes::AttributeLoc::Function, nounwind_attr);
                if let Some(a) = cpu_attr {
                    f.add_attribute(inkwell::attributes::AttributeLoc::Function, a);
                }
                if let Some(a) = tune_attr {
                    f.add_attribute(inkwell::attributes::AttributeLoc::Function, a);
                }
                if let Some(a) = feat_attr {
                    f.add_attribute(inkwell::attributes::AttributeLoc::Function, a);
                }
                if has_aot_main && fname.starts_with("_iz_") && fname != "_iz_main" {
                    f.set_linkage(inkwell::module::Linkage::Internal);
                }
            } else if !fname.starts_with("llvm.") {
                f.add_attribute(inkwell::attributes::AttributeLoc::Function, nounwind_attr);
            }
        }

        if lto || opt_level != inkwell::OptimizationLevel::None {
            let pass_pipeline = if lto || opt_level == inkwell::OptimizationLevel::Aggressive {
                "default<O3>"
            } else if opt_level == inkwell::OptimizationLevel::Default {
                "default<O2>"
            } else {
                "default<O1>"
            };
            let pass_opts = PassBuilderOptions::create();
            pass_opts.set_loop_vectorization(true);
            pass_opts.set_loop_slp_vectorization(true);
            pass_opts.set_loop_unrolling(true);
            pass_opts.set_loop_interleaving(true);
            pass_opts
                .set_merge_functions(lto || opt_level == inkwell::OptimizationLevel::Aggressive);
            self.module
                .run_passes(pass_pipeline, &target_machine, pass_opts)
                .expect("LLVM pass pipeline should succeed");
        } else if self.module.get_function("main").is_some() {
            let pass_opts = PassBuilderOptions::create();
            self.module
                .run_passes("globaldce", &target_machine, pass_opts)
                .expect("LLVM globaldce pass should succeed");
        }

        Ok(target_machine)
    }

    pub fn emit_to_file(
        &self,
        path: &std::path::Path,
        file_type: inkwell::targets::FileType,
        target_triple: Option<&str>,
        target_cpu: Option<&str>,
        opt_level: inkwell::OptimizationLevel,
        lto: bool,
    ) -> Result<()> {
        if let Err(err) = self.module.verify() {
            return Err(anyhow!(
                "LLVM module verification failed: {}",
                err.to_string()
            ));
        }
        let target_machine =
            self.prepare_and_optimize_target(target_triple, target_cpu, opt_level, lto)?;
        target_machine
            .write_to_file(&self.module, file_type, path)
            .map_err(|e| anyhow!("LLVM write_to_file failed: {}", e))?;
        Ok(())
    }

    #[cfg_attr(coverage_nightly, coverage(off))]
    #[cfg(windows)]
    fn discover_windows_linker() -> Option<String> {
        let candidates = ["clang", "gcc", "cc", "cl"];
        if let Ok(path_var) = std::env::var("PATH") {
            for dir in std::env::split_paths(&path_var) {
                for cand in candidates {
                    let exe = dir.join(format!("{}.exe", cand));
                    if exe.is_file() {
                        return Some(exe.to_string_lossy().into_owned());
                    }
                }
            }
        }
        for fixed in [
            r"C:\Program Files\LLVM\bin\clang.exe",
            r"C:\msys64\ucrt64\bin\gcc.exe",
            r"C:\msys64\mingw64\bin\gcc.exe",
        ] {
            if std::path::Path::new(fixed).is_file() {
                return Some(fixed.to_string());
            }
        }
        if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
            let vswhere = std::path::Path::new(&pf86)
                .join("Microsoft Visual Studio")
                .join("Installer")
                .join("vswhere.exe");
            if vswhere.is_file() {
                if let Ok(out) = std::process::Command::new(&vswhere)
                    .args([
                        "-latest",
                        "-products",
                        "*",
                        "-requires",
                        "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                        "-property",
                        "installationPath",
                    ])
                    .output()
                {
                    let root = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    let msvc_dir = std::path::Path::new(&root)
                        .join("VC")
                        .join("Tools")
                        .join("MSVC");
                    if let Ok(entries) = std::fs::read_dir(&msvc_dir) {
                        let mut versions: Vec<_> = entries.filter_map(|e| e.ok()).collect();
                        versions.sort_by_key(|e| e.file_name());
                        if let Some(latest) = versions.last() {
                            let cl = latest
                                .path()
                                .join("bin")
                                .join("Hostx64")
                                .join("x64")
                                .join("cl.exe");
                            if cl.is_file() {
                                return Some(cl.to_string_lossy().into_owned());
                            }
                        }
                    }
                }
            }
        }
        None
    }

    fn is_msvc_cl_linker(linker: &str) -> bool {
        let base = linker.rsplit(['/', '\\']).next().unwrap_or(linker);
        base.eq_ignore_ascii_case("cl") || base.eq_ignore_ascii_case("cl.exe")
    }

    fn is_lld_link_linker(linker: &str) -> bool {
        let file = std::path::Path::new(linker)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(linker);
        file.eq_ignore_ascii_case("lld-link") || file.eq_ignore_ascii_case("lld-link.exe")
    }

    fn is_ld_lld_linker(linker: &str) -> bool {
        let file = std::path::Path::new(linker)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(linker);
        file.eq_ignore_ascii_case("ld.lld")
    }

    fn discover_bundled_linker(exe_dir: &std::path::Path) -> Option<String> {
        #[cfg(windows)]
        let candidates: &[&str] = &["izel-cc.exe", "clang.exe", "lld-link.exe"];
        #[cfg(not(windows))]
        let candidates: &[&str] = &["izel-cc", "ld.lld"];
        for name in candidates {
            let p = exe_dir.join(name);
            if p.is_file() {
                return Some(p.to_string_lossy().into_owned());
            }
        }
        None
    }

    fn resolve_linker_in_dir(exe_dir: Option<&std::path::Path>) -> String {
        if let Ok(cc) = std::env::var("IZEL_CC") {
            if !cc.is_empty() {
                return cc;
            }
        }
        #[cfg(windows)]
        {
            if let Some(dir) = exe_dir {
                for name in ["izel-cc.exe", "clang.exe"] {
                    let p = dir.join(name);
                    if p.is_file() {
                        return p.to_string_lossy().into_owned();
                    }
                }
            }
            if let Some(found) = Self::discover_windows_linker() {
                return found;
            }
            if let Some(dir) = exe_dir {
                if let Some(bundled) = Self::discover_bundled_linker(dir) {
                    return bundled;
                }
            }
            "clang".to_string()
        }
        #[cfg(not(windows))]
        {
            if let Some(dir) = exe_dir {
                if let Some(bundled) = Self::discover_bundled_linker(dir) {
                    return bundled;
                }
            }
            "cc".to_string()
        }
    }

    fn resolve_linker_program() -> String {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()));
        Self::resolve_linker_in_dir(exe_dir.as_deref())
    }

    pub fn link_executable(
        obj_path: &std::path::Path,
        out_path: &std::path::Path,
        strip: bool,
    ) -> Result<()> {
        let linker = Self::resolve_linker_program();
        let (program, fuse_ld) = if !cfg!(windows) && Self::is_ld_lld_linker(&linker) {
            ("cc".to_string(), Some(linker.clone()))
        } else {
            (linker.clone(), None)
        };
        let mut cmd = std::process::Command::new(&program);
        if Self::is_msvc_cl_linker(&program) {
            cmd.arg("/nologo")
                .arg(obj_path)
                .arg(format!("/Fe:{}", out_path.display()));
        } else if Self::is_lld_link_linker(&program) {
            cmd.arg("/NOLOGO")
                .arg("/SUBSYSTEM:CONSOLE")
                .arg(obj_path)
                .arg(format!("/OUT:{}", out_path.display()));
        } else {
            if let Some(ref lld_path) = fuse_ld {
                if let Some(parent) = std::path::Path::new(lld_path)
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                {
                    cmd.arg("-B").arg(parent);
                }
                cmd.arg("-fuse-ld=lld");
            }
            cmd.arg(obj_path).arg("-o").arg(out_path);
            #[cfg(target_os = "linux")]
            cmd.arg("-Wl,--gc-sections").arg("-Wl,--as-needed");
            #[cfg(target_os = "macos")]
            cmd.arg("-Wl,-dead_strip");
            #[cfg(unix)]
            cmd.arg("-lm");
            if strip {
                cmd.arg("-s");
            }
        }
        #[cfg(test)]
        let status_res = match take_forced_codegen_err(4) {
            Some(err) => Err(err),
            None => cmd.status(),
        };
        #[cfg(not(test))]
        let status_res = cmd.status();
        let status = status_res.map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                anyhow!(
                    "Linker `{}` not found on PATH. Install Clang/LLVM, GCC/MinGW-w64, or Visual Studio Build Tools, or set IZEL_CC=/path/to/linker.",
                    program
                )
            } else {
                anyhow!("Failed to launch linker `{}`: {}", program, err)
            }
        })?;
        if !status.success() {
            return Err(anyhow!(
                "Linker `{}` failed with status {}",
                program,
                status
            ));
        }
        Ok(())
    }
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use izel_hir::*;
    use izel_parser::ast;
    use izel_span::Span;
    use izel_typeck::type_system::{Lifetime, PrimType, Type};

    fn param(id: usize, name: &str, ty: Type) -> HirParam {
        HirParam {
            name: name.to_string(),
            def_id: DefId(id),
            ty,
            default_value: None,
            is_variadic: false,
            span: Span::dummy(),
        }
    }

    fn intrinsic_forge(
        id: usize,
        name: &str,
        intrinsic: &str,
        params: Vec<HirParam>,
        ret_type: Type,
    ) -> HirForge {
        HirForge {
            name: name.to_string(),
            name_span: Span::dummy(),
            def_id: DefId(id),
            params,
            ret_type,
            attributes: vec![ast::Attribute {
                name: "intrinsic".to_string(),
                args: vec![ast::Expr::Literal(ast::Literal::Str(intrinsic.to_string()))],
                span: Span::dummy(),
            }],
            body: None,
            requires: vec![],
            ensures: vec![],
            span: Span::dummy(),
        }
    }

    #[test]
    fn test_decode_izel_string_literal_handles_quotes_and_escapes() {
        let text = decode_izel_string_literal("\"line1\\nline2\\t\\x41\\u{1F600}\\\"\\\\\"");
        assert_eq!(text, "line1\nline2\tA😀\"\\");

        let raw = decode_izel_string_literal("plain\\ntext");
        assert_eq!(raw, "plain\ntext");
    }

    #[test]
    fn test_intrinsic_codegen() -> Result<()> {
        let context = Context::create();
        let source = "";
        let mut codegen = Codegen::new(&context, "test", source);

        // forge abs(val: i32) -> i32
        let abs_forge = HirForge {
            name: "abs".to_string(),
            name_span: Span::dummy(),
            def_id: DefId(1),
            params: vec![HirParam {
                name: "val".to_string(),
                def_id: DefId(2),
                ty: Type::Prim(PrimType::I32),
                default_value: None,
                is_variadic: false,
                span: Span::dummy(),
            }],
            ret_type: Type::Prim(PrimType::I32),
            attributes: vec![ast::Attribute {
                name: "intrinsic".to_string(),
                args: vec![ast::Expr::Literal(ast::Literal::Str("i32_abs".to_string()))],
                span: Span::dummy(),
            }],
            body: None,
            requires: vec![],
            ensures: vec![],
            span: Span::dummy(),
        };

        let mir_bodies = HashMap::new();
        let item = HirItem::Forge(Box::new(abs_forge));
        codegen.declare_item(&item)?;
        codegen.gen_item(&item, &mir_bodies)?;

        let ir = codegen.emit_llvm_ir();
        // println!("Generated IR:\n{}", ir);
        assert!(ir.contains("declare i32 @llvm.abs.i32(i32, i1")); // flexible match
        assert!(ir.contains("define i32 @_iz_abs(i32 %0)"));
        assert!(ir.contains("call i32 @llvm.abs.i32(i32 %0, i1 false)"));

        // Test bool_not
        let not_forge = HirForge {
            name: "not".to_string(),
            name_span: Span::dummy(),
            def_id: DefId(3),
            params: vec![HirParam {
                name: "b".to_string(),
                def_id: DefId(4),
                ty: Type::Prim(PrimType::Bool),
                default_value: None,
                is_variadic: false,
                span: Span::dummy(),
            }],
            ret_type: Type::Prim(PrimType::Bool),
            attributes: vec![ast::Attribute {
                name: "intrinsic".to_string(),
                args: vec![ast::Expr::Literal(ast::Literal::Str(
                    "bool_not".to_string(),
                ))],
                span: Span::dummy(),
            }],
            body: Some(HirBlock {
                stmts: vec![HirStmt::Let {
                    name: "x".to_string(),
                    def_id: DefId(5),
                    ty: Type::Prim(PrimType::I32),
                    init: Some(HirExpr::Literal(ast::Literal::Int(30))),
                    span: Span::dummy(),
                }],
                expr: None,
                span: Span::dummy(),
            }),
            requires: vec![],
            ensures: vec![],
            span: Span::dummy(),
        };

        let item2 = HirItem::Forge(Box::new(not_forge));
        codegen.declare_item(&item2)?;
        codegen.gen_item(&item2, &mir_bodies)?;
        let ir2 = codegen.emit_llvm_ir();
        assert!(ir2.contains("xor i1 %0, true"));

        // Test f64_sqrt
        let sqrt_forge = HirForge {
            name: "sqrt".to_string(),
            name_span: Span::dummy(),
            def_id: DefId(6),
            params: vec![HirParam {
                name: "v".to_string(),
                def_id: DefId(7),
                ty: Type::Prim(PrimType::F64),
                default_value: None,
                is_variadic: false,
                span: Span::dummy(),
            }],
            ret_type: Type::Prim(PrimType::F64),
            attributes: vec![ast::Attribute {
                name: "intrinsic".to_string(),
                args: vec![ast::Expr::Literal(ast::Literal::Str(
                    "f64_sqrt".to_string(),
                ))],
                span: Span::dummy(),
            }],
            requires: vec![],
            ensures: vec![],
            body: None,
            span: Span::dummy(),
        };

        let item3 = HirItem::Forge(Box::new(sqrt_forge));
        codegen.declare_item(&item3)?;
        codegen.gen_item(&item3, &mir_bodies)?;
        let ir3 = codegen.emit_llvm_ir();
        assert!(ir3.contains("call double @llvm.sqrt.f64(double %0)"));

        // Test simd_i32x4_sum
        let simd_sum_forge = HirForge {
            name: "simd_sum".to_string(),
            name_span: Span::dummy(),
            def_id: DefId(8),
            params: vec![
                HirParam {
                    name: "a".to_string(),
                    def_id: DefId(9),
                    ty: Type::Prim(PrimType::I32),
                    default_value: None,
                    is_variadic: false,
                    span: Span::dummy(),
                },
                HirParam {
                    name: "b".to_string(),
                    def_id: DefId(10),
                    ty: Type::Prim(PrimType::I32),
                    default_value: None,
                    is_variadic: false,
                    span: Span::dummy(),
                },
                HirParam {
                    name: "c".to_string(),
                    def_id: DefId(11),
                    ty: Type::Prim(PrimType::I32),
                    default_value: None,
                    is_variadic: false,
                    span: Span::dummy(),
                },
                HirParam {
                    name: "d".to_string(),
                    def_id: DefId(12),
                    ty: Type::Prim(PrimType::I32),
                    default_value: None,
                    is_variadic: false,
                    span: Span::dummy(),
                },
            ],
            ret_type: Type::Prim(PrimType::I32),
            attributes: vec![ast::Attribute {
                name: "intrinsic".to_string(),
                args: vec![ast::Expr::Literal(ast::Literal::Str(
                    "simd_i32x4_sum".to_string(),
                ))],
                span: Span::dummy(),
            }],
            requires: vec![],
            ensures: vec![],
            body: None,
            span: Span::dummy(),
        };

        let item4 = HirItem::Forge(Box::new(simd_sum_forge));
        codegen.declare_item(&item4)?;
        codegen.gen_item(&item4, &mir_bodies)?;
        let ir4 = codegen.emit_llvm_ir();
        assert!(ir4.contains("declare i32 @llvm.vector.reduce.add.v4i32(<4 x i32>)"));
        assert!(ir4.contains("define i32 @_iz_simd_sum(i32 %0, i32 %1, i32 %2, i32 %3)"));
        assert!(ir4.contains("call i32 @llvm.vector.reduce.add.v4i32(<4 x i32>"));

        Ok(())
    }

    #[test]
    fn test_qualified_call_resolves_declared_short_function() {
        let context = Context::create();
        let mut codegen = Codegen::new(&context, "qualified_call_test", "");
        let target_forge = HirForge {
            def_id: DefId(1),
            name: "println".to_string(),
            name_span: Span::dummy(),
            params: vec![],
            ret_type: Type::Prim(PrimType::Void),
            requires: vec![],
            ensures: vec![],
            body: Some(HirBlock {
                stmts: vec![],
                expr: None,
                span: Span::dummy(),
            }),
            attributes: vec![],
            span: Span::dummy(),
        };
        let caller_forge = HirForge {
            def_id: DefId(2),
            name: "main".to_string(),
            name_span: Span::dummy(),
            params: vec![],
            ret_type: Type::Prim(PrimType::Void),
            requires: vec![],
            ensures: vec![],
            body: Some(HirBlock {
                stmts: vec![],
                expr: None,
                span: Span::dummy(),
            }),
            attributes: vec![],
            span: Span::dummy(),
        };
        let mut caller_mir = MirBody::new();
        caller_mir
            .blocks
            .node_weight_mut(caller_mir.entry)
            .unwrap()
            .instructions
            .push(Instruction::Call(
                None,
                "std::io::println".to_string(),
                vec![],
            ));
        caller_mir
            .blocks
            .node_weight_mut(caller_mir.entry)
            .unwrap()
            .terminator = Some(Terminator::Return(None));

        let mut target_mir = MirBody::new();
        target_mir
            .blocks
            .node_weight_mut(target_mir.entry)
            .unwrap()
            .terminator = Some(Terminator::Return(None));

        let mut mir_bodies = HashMap::new();
        mir_bodies.insert(DefId(1), target_mir);
        mir_bodies.insert(DefId(2), caller_mir);

        let module = HirModule {
            items: vec![
                HirItem::Forge(Box::new(target_forge)),
                HirItem::Forge(Box::new(caller_forge)),
            ],
        };
        codegen
            .gen_module(&module, &mir_bodies)
            .expect("gen_module should succeed");
        let ir = codegen.emit_llvm_ir();
        assert!(ir.contains("call void @_iz_println()"));
        assert!(!ir.contains("_iz_std::io::println"));
    }

    #[test]
    fn test_mir_codegen() -> Result<()> {
        use izel_mir::LocalData;
        let context = Context::create();
        let module = context.create_module("test_mir");
        let builder = context.create_builder();

        // Target: forge add(a: i32, b: i32) -> i32 { return a + b }
        let i32_type = context.i32_type();
        let fn_type = i32_type.fn_type(&[i32_type.into(), i32_type.into()], false);
        let function = module.add_function("add", fn_type, None);

        let mut body = MirBody::new();
        body.locals = vec![
            LocalData {
                name: "ret".into(),
                ty: Type::Prim(PrimType::I32),
            }, // Local(0)
            LocalData {
                name: "a".into(),
                ty: Type::Prim(PrimType::I32),
            }, // Local(1)
            LocalData {
                name: "b".into(),
                ty: Type::Prim(PrimType::I32),
            }, // Local(2)
        ];

        let entry = body.entry;
        {
            let bb = body.blocks.node_weight_mut(entry).unwrap();
            // Local(0) = 10 + 20
            bb.instructions.push(Instruction::Assign(
                Local(0),
                Rvalue::Binary(
                    BinOp::Add,
                    Operand::Constant(Constant::Int(10)),
                    Operand::Constant(Constant::Int(20)),
                ),
            ));
            bb.terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        }

        let mut mir_codegen = MirCodegen::new(&context, &module, &builder);
        mir_codegen.gen_mir_body(function, &body)?;

        let ir = module.print_to_string().to_string();
        assert!(ir.contains("define i32 @add(i32 %0, i32 %1)"));
        assert!(ir.contains("store i32 30, ptr %ret"));
        assert!(ir.contains("ret i32 %load_tmp"));

        Ok(())
    }

    #[test]
    fn test_additional_intrinsics_and_helper_caches() -> Result<()> {
        let context = Context::create();
        let mut codegen = Codegen::new(&context, "extra_intrinsics", "");
        let mir_bodies = HashMap::new();

        let items = vec![
            HirItem::Forge(Box::new(intrinsic_forge(
                100,
                "print_int",
                "io_print_int",
                vec![param(101, "v", Type::Prim(PrimType::I32))],
                Type::Prim(PrimType::Void),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                102,
                "print_nl",
                "io_print_newline",
                vec![],
                Type::Prim(PrimType::Void),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                111,
                "print_str",
                "io_print_str",
                vec![param(112, "msg", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::Void),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                117,
                "eprint_str",
                "io_eprint_str",
                vec![param(118, "msg", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::Void),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                119,
                "read_stdin",
                "io_read_stdin",
                vec![],
                Type::Prim(PrimType::Str),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                120,
                "read_file",
                "io_read_file",
                vec![param(121, "path", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::Str),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                122,
                "write_file",
                "io_write_file",
                vec![
                    param(123, "path", Type::Prim(PrimType::Str)),
                    param(124, "content", Type::Prim(PrimType::Str)),
                ],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                125,
                "append_file",
                "io_append_file",
                vec![
                    param(126, "path", Type::Prim(PrimType::Str)),
                    param(127, "content", Type::Prim(PrimType::Str)),
                ],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                128,
                "remove_file",
                "io_remove_file",
                vec![param(129, "path", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                130,
                "file_exists",
                "io_file_exists",
                vec![param(131, "path", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                137,
                "file_exists_bool",
                "io_file_exists_bool",
                vec![param(138, "path", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::Bool),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                132,
                "list_dir",
                "io_list_dir",
                vec![param(133, "path", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::Str),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                139,
                "list_dir_structured",
                "io_list_dir_structured",
                vec![param(140, "path", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::Str),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                141,
                "read_file_bytes_hex",
                "io_read_file_bytes_hex",
                vec![param(142, "path", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::Str),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                143,
                "write_file_bytes_hex",
                "io_write_file_bytes_hex",
                vec![
                    param(144, "path", Type::Prim(PrimType::Str)),
                    param(145, "content_hex", Type::Prim(PrimType::Str)),
                ],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                134,
                "read_stdin_int",
                "io_read_stdin_int",
                vec![],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                135,
                "read_stdin_float",
                "io_read_stdin_float",
                vec![],
                Type::Prim(PrimType::F64),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                136,
                "last_status",
                "io_last_status",
                vec![],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                147,
                "set_last_status",
                "io_set_last_status",
                vec![param(148, "s", Type::Prim(PrimType::I32))],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                146,
                "last_error_kind",
                "io_last_error_kind",
                vec![],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                113,
                "i32_to_str",
                "i32_to_str",
                vec![param(114, "v", Type::Prim(PrimType::I32))],
                Type::Prim(PrimType::Str),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                115,
                "free_str",
                "str_free",
                vec![param(116, "msg", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::Void),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                103,
                "alloc",
                "mem_alloc",
                vec![param(104, "size", Type::Prim(PrimType::I64))],
                Type::Pointer(Box::new(Type::Prim(PrimType::I8)), false, Lifetime::Static),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                105,
                "free_mem",
                "mem_free",
                vec![param(
                    106,
                    "ptr",
                    Type::Pointer(Box::new(Type::Prim(PrimType::I8)), false, Lifetime::Static),
                )],
                Type::Prim(PrimType::Void),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                107,
                "ceil",
                "f64_ceil",
                vec![param(108, "x", Type::Prim(PrimType::F64))],
                Type::Prim(PrimType::F64),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                109,
                "floor",
                "f64_floor",
                vec![param(110, "x", Type::Prim(PrimType::F64))],
                Type::Prim(PrimType::F64),
            ))),
        ];

        for item in &items {
            codegen.declare_item(item)?;
            codegen.gen_item(item, &mir_bodies)?;
        }

        let ir = codegen.emit_llvm_ir();
        assert!(ir.contains("define void @_iz_print_int(i32 %0)"));
        assert!(ir.contains("define void @_iz_print_nl()"));
        assert!(ir.contains("define void @_iz_print_str(ptr %0)"));
        assert!(ir.contains("define void @_iz_eprint_str(ptr %0)"));
        assert!(ir.contains("define ptr @_iz_read_stdin()"));
        assert!(ir.contains("define ptr @_iz_read_file(ptr %0)"));
        assert!(ir.contains("define i32 @_iz_write_file(ptr %0, ptr %1)"));
        assert!(ir.contains("define i32 @_iz_append_file(ptr %0, ptr %1)"));
        assert!(ir.contains("define i32 @_iz_remove_file(ptr %0)"));
        assert!(ir.contains("define i32 @_iz_file_exists(ptr %0)"));
        assert!(ir.contains("define i1 @_iz_file_exists_bool(ptr %0)"));
        assert!(ir.contains("define ptr @_iz_list_dir(ptr %0)"));
        assert!(ir.contains("define ptr @_iz_list_dir_structured(ptr %0)"));
        assert!(ir.contains("define ptr @_iz_read_file_bytes_hex(ptr %0)"));
        assert!(ir.contains("define i32 @_iz_write_file_bytes_hex(ptr %0, ptr %1)"));
        assert!(ir.contains("define i32 @_iz_read_stdin_int()"));
        assert!(ir.contains("define double @_iz_read_stdin_float()"));
        assert!(ir.contains("define i32 @_iz_last_status()"));
        assert!(ir.contains("define i32 @_iz_last_error_kind()"));
        assert!(ir.contains("define ptr @_iz_i32_to_str(i32 %0)"));
        assert!(ir.contains("define void @_iz_free_str(ptr %0)"));
        assert!(ir.contains("declare i32 @printf(ptr, ...)"));
        assert!(ir.contains("declare i32 @izel_io_last_status()"));
        assert!(ir.contains("declare i32 @izel_io_last_error_kind()"));
        assert!(ir.contains("declare ptr @izel_io_read_stdin()"));
        assert!(ir.contains("declare ptr @izel_io_read_file(ptr)"));
        assert!(ir.contains("declare i32 @izel_io_write_file(ptr, ptr)"));
        assert!(ir.contains("declare i32 @izel_io_append_file(ptr, ptr)"));
        assert!(ir.contains("declare i32 @izel_io_remove_file(ptr)"));
        assert!(ir.contains("declare i32 @izel_io_file_exists(ptr)"));
        assert!(ir.contains("declare ptr @izel_io_list_dir(ptr)"));
        assert!(ir.contains("declare ptr @izel_io_list_dir_structured(ptr)"));
        assert!(ir.contains("declare ptr @izel_io_read_file_bytes_hex(ptr)"));
        assert!(ir.contains("declare i32 @izel_io_write_file_bytes_hex(ptr, ptr)"));
        assert!(ir.contains("declare i32 @izel_io_read_stdin_int()"));
        assert!(ir.contains("declare double @izel_io_read_stdin_float()"));
        assert!(ir.contains("declare i64 @strlen(ptr)"));
        assert!(ir.contains("declare i64 @write(i32, ptr, i64)"));
        assert!(ir.contains("declare i32 @snprintf(ptr, i64, ptr, ...)"));
        assert!(ir.contains("declare ptr @malloc(i64)"));
        assert!(ir.contains("declare void @free(ptr)"));
        assert!(ir.contains("call double @llvm.ceil.f64(double %0)"));
        assert!(ir.contains("call double @llvm.floor.f64(double %0)"));

        // Repeated lookups should return existing declarations.
        let printf1 = codegen.get_printf();
        let printf2 = codegen.get_printf();
        assert_eq!(
            printf1.as_global_value().as_pointer_value(),
            printf2.as_global_value().as_pointer_value()
        );

        let malloc1 = codegen.get_malloc();
        let malloc2 = codegen.get_malloc();
        assert_eq!(
            malloc1.as_global_value().as_pointer_value(),
            malloc2.as_global_value().as_pointer_value()
        );

        let snprintf1 = codegen.get_snprintf();
        let snprintf2 = codegen.get_snprintf();
        assert_eq!(
            snprintf1.as_global_value().as_pointer_value(),
            snprintf2.as_global_value().as_pointer_value()
        );

        let strlen1 = codegen.get_strlen();
        let strlen2 = codegen.get_strlen();
        assert_eq!(
            strlen1.as_global_value().as_pointer_value(),
            strlen2.as_global_value().as_pointer_value()
        );

        let write1 = codegen.get_write();
        let write2 = codegen.get_write();
        assert_eq!(
            write1.as_global_value().as_pointer_value(),
            write2.as_global_value().as_pointer_value()
        );

        let rt_read_stdin1 = codegen.get_izel_io_read_stdin();
        let rt_read_stdin2 = codegen.get_izel_io_read_stdin();
        assert_eq!(
            rt_read_stdin1.as_global_value().as_pointer_value(),
            rt_read_stdin2.as_global_value().as_pointer_value()
        );

        let rt_read_file1 = codegen.get_izel_io_read_file();
        let rt_read_file2 = codegen.get_izel_io_read_file();
        assert_eq!(
            rt_read_file1.as_global_value().as_pointer_value(),
            rt_read_file2.as_global_value().as_pointer_value()
        );

        let rt_write_file1 = codegen.get_izel_io_write_file();
        let rt_write_file2 = codegen.get_izel_io_write_file();
        assert_eq!(
            rt_write_file1.as_global_value().as_pointer_value(),
            rt_write_file2.as_global_value().as_pointer_value()
        );

        let rt_append_file1 = codegen.get_izel_io_append_file();
        let rt_append_file2 = codegen.get_izel_io_append_file();
        assert_eq!(
            rt_append_file1.as_global_value().as_pointer_value(),
            rt_append_file2.as_global_value().as_pointer_value()
        );

        let rt_remove_file1 = codegen.get_izel_io_remove_file();
        let rt_remove_file2 = codegen.get_izel_io_remove_file();
        assert_eq!(
            rt_remove_file1.as_global_value().as_pointer_value(),
            rt_remove_file2.as_global_value().as_pointer_value()
        );

        let rt_exists1 = codegen.get_izel_io_file_exists();
        let rt_exists2 = codegen.get_izel_io_file_exists();
        assert_eq!(
            rt_exists1.as_global_value().as_pointer_value(),
            rt_exists2.as_global_value().as_pointer_value()
        );

        let rt_list_dir1 = codegen.get_izel_io_list_dir();
        let rt_list_dir2 = codegen.get_izel_io_list_dir();
        assert_eq!(
            rt_list_dir1.as_global_value().as_pointer_value(),
            rt_list_dir2.as_global_value().as_pointer_value()
        );

        let rt_list_dir_structured1 = codegen.get_izel_io_list_dir_structured();
        let rt_list_dir_structured2 = codegen.get_izel_io_list_dir_structured();
        assert_eq!(
            rt_list_dir_structured1.as_global_value().as_pointer_value(),
            rt_list_dir_structured2.as_global_value().as_pointer_value()
        );

        let rt_read_bytes_hex1 = codegen.get_izel_io_read_file_bytes_hex();
        let rt_read_bytes_hex2 = codegen.get_izel_io_read_file_bytes_hex();
        assert_eq!(
            rt_read_bytes_hex1.as_global_value().as_pointer_value(),
            rt_read_bytes_hex2.as_global_value().as_pointer_value()
        );

        let rt_write_bytes_hex1 = codegen.get_izel_io_write_file_bytes_hex();
        let rt_write_bytes_hex2 = codegen.get_izel_io_write_file_bytes_hex();
        assert_eq!(
            rt_write_bytes_hex1.as_global_value().as_pointer_value(),
            rt_write_bytes_hex2.as_global_value().as_pointer_value()
        );

        let rt_read_stdin_int1 = codegen.get_izel_io_read_stdin_int();
        let rt_read_stdin_int2 = codegen.get_izel_io_read_stdin_int();
        assert_eq!(
            rt_read_stdin_int1.as_global_value().as_pointer_value(),
            rt_read_stdin_int2.as_global_value().as_pointer_value()
        );

        let rt_read_stdin_float1 = codegen.get_izel_io_read_stdin_float();
        let rt_read_stdin_float2 = codegen.get_izel_io_read_stdin_float();
        assert_eq!(
            rt_read_stdin_float1.as_global_value().as_pointer_value(),
            rt_read_stdin_float2.as_global_value().as_pointer_value()
        );

        let rt_last_status1 = codegen.get_izel_io_last_status();
        let rt_last_status2 = codegen.get_izel_io_last_status();
        assert_eq!(
            rt_last_status1.as_global_value().as_pointer_value(),
            rt_last_status2.as_global_value().as_pointer_value()
        );

        let rt_last_error_kind1 = codegen.get_izel_io_last_error_kind();
        let rt_last_error_kind2 = codegen.get_izel_io_last_error_kind();
        assert_eq!(
            rt_last_error_kind1.as_global_value().as_pointer_value(),
            rt_last_error_kind2.as_global_value().as_pointer_value()
        );

        let free1 = codegen.get_free();
        let free2 = codegen.get_free();
        assert_eq!(
            free1.as_global_value().as_pointer_value(),
            free2.as_global_value().as_pointer_value()
        );

        let err = codegen
            .get_intrinsic("llvm.unknown.thing")
            .expect_err("unknown llvm intrinsic should error");
        assert!(err.to_string().contains("Unsupported LLVM intrinsic"));

        Ok(())
    }

    #[test]
    fn test_codegen_error_paths_for_intrinsics_and_predeclare() {
        let context = Context::create();
        let mut codegen = Codegen::new(&context, "errors", "");
        let mir_bodies = HashMap::new();

        let unknown = HirItem::Forge(Box::new(intrinsic_forge(
            120,
            "mystery",
            "totally_unknown",
            vec![],
            Type::Prim(PrimType::Void),
        )));
        codegen
            .declare_item(&unknown)
            .expect("declare unknown intrinsic forge");
        let err = codegen
            .gen_item(&unknown, &mir_bodies)
            .expect_err("unknown intrinsic should fail during body generation");
        assert!(err.to_string().contains("Unknown intrinsic"));

        let not_declared = HirItem::Forge(Box::new(HirForge {
            name: "plain".to_string(),
            name_span: Span::dummy(),
            def_id: DefId(121),
            params: vec![],
            ret_type: Type::Prim(PrimType::I32),
            attributes: vec![],
            body: None,
            requires: vec![],
            ensures: vec![],
            span: Span::dummy(),
        }));
        let err = codegen
            .gen_item(&not_declared, &mir_bodies)
            .expect_err("non-declared forge should fail");
        assert!(err.to_string().contains("not pre-declared"));
    }

    #[test]
    fn test_mir_codegen_control_flow_and_operand_variants() -> Result<()> {
        use izel_mir::LocalData;

        let context = Context::create();
        let module = context.create_module("test_mir_flow");
        let builder = context.create_builder();

        let i32_ty = context.i32_type();
        let bool_ty = context.bool_type();
        let void_ty = context.void_type();
        module.add_function(
            "_iz_callee",
            i32_ty.fn_type(&[i32_ty.into(), i32_ty.into()], false),
            None,
        );
        module.add_function("_iz_sink", void_ty.fn_type(&[bool_ty.into()], false), None);

        let function = module.add_function("flow", i32_ty.fn_type(&[], false), None);

        let mut body = MirBody::new();
        let branch_bb = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: Vec::new(),
            terminator: None,
        });
        let exit_bb = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: Vec::new(),
            terminator: None,
        });

        body.locals = vec![
            LocalData {
                name: "ret".into(),
                ty: Type::Prim(PrimType::I32),
            },
            LocalData {
                name: "tmp".into(),
                ty: Type::Prim(PrimType::I32),
            },
            LocalData {
                name: "flag".into(),
                ty: Type::Prim(PrimType::Bool),
            },
            LocalData {
                name: "flt".into(),
                ty: Type::Prim(PrimType::F64),
            },
            LocalData {
                name: "ptr".into(),
                ty: Type::Pointer(Box::new(Type::Prim(PrimType::I32)), false, Lifetime::Static),
            },
        ];

        {
            let entry = body.entry;
            let bb = body.blocks.node_weight_mut(entry).expect("entry block");
            bb.instructions.push(Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Int(5))),
            ));
            bb.instructions.push(Instruction::Assign(
                Local(1),
                Rvalue::Unary(UnOp::Neg, Operand::Constant(Constant::Int(2))),
            ));
            bb.instructions.push(Instruction::Assign(
                Local(2),
                Rvalue::Use(Operand::Constant(Constant::Bool(true))),
            ));
            bb.instructions.push(Instruction::Assign(
                Local(3),
                Rvalue::Use(Operand::Constant(Constant::Float(3.5))),
            ));
            bb.instructions
                .push(Instruction::Assign(Local(4), Rvalue::Ref(Local(1), false)));
            bb.instructions.push(Instruction::Call(
                Some(Local(0)),
                "callee".to_string(),
                vec![Operand::Copy(Local(0)), Operand::Move(Local(1))],
            ));
            bb.instructions.push(Instruction::Call(
                None,
                "sink".to_string(),
                vec![Operand::Copy(Local(2))],
            ));
            bb.instructions.push(Instruction::Assert(
                Operand::Copy(Local(2)),
                "must hold".to_string(),
            ));
            bb.instructions.push(Instruction::Phi(Local(0), vec![]));
            bb.instructions.push(Instruction::StorageLive(Local(0)));
            bb.instructions
                .push(Instruction::ZoneEnter("z".to_string()));
            bb.terminator = Some(Terminator::SwitchInt(
                Operand::Copy(Local(0)),
                vec![(5, branch_bb)],
                exit_bb,
            ));
        }

        {
            let bb = body
                .blocks
                .node_weight_mut(branch_bb)
                .expect("branch block");
            bb.instructions.push(Instruction::Assign(
                Local(0),
                Rvalue::Binary(
                    BinOp::Sub,
                    Operand::Copy(Local(0)),
                    Operand::Constant(Constant::Int(1)),
                ),
            ));
            bb.terminator = Some(Terminator::Goto(exit_bb));
        }

        {
            let bb = body.blocks.node_weight_mut(exit_bb).expect("exit block");
            bb.instructions.push(Instruction::ZoneExit("z".to_string()));
            bb.terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));
        }

        let mut mir_codegen = MirCodegen::new(&context, &module, &builder);
        mir_codegen.gen_mir_body(function, &body)?;

        let str_const =
            mir_codegen.gen_operand(&Operand::Constant(Constant::Str("x".to_string())), &body);
        assert!(matches!(str_const, BasicValueEnum::PointerValue(_)));

        let ir = module.print_to_string().to_string();
        assert!(ir.contains("call i32 @_iz_callee(i32"));
        assert!(ir.contains("call void @_iz_sink(i1"));
        assert!(ir.contains("switch i32"));
        assert!(ir.contains("assert_fail"));
        assert!(ir.contains("br label"));
        assert!(ir.contains("ret i32"));

        Ok(())
    }

    #[test]
    fn test_mir_codegen_abort_return_none_and_missing_terminator() -> Result<()> {
        let context = Context::create();
        let module = context.create_module("test_mir_misc_terms");
        let builder = context.create_builder();

        let void_fn_ty = context.void_type().fn_type(&[], false);

        let abort_fn = module.add_function("abort_fn", void_fn_ty, None);
        let mut abort_body = MirBody::new();
        abort_body.blocks[abort_body.entry].terminator = Some(Terminator::Abort);
        MirCodegen::new(&context, &module, &builder).gen_mir_body(abort_fn, &abort_body)?;

        let ret_void_fn = module.add_function("ret_void_fn", void_fn_ty, None);
        let mut ret_void_body = MirBody::new();
        ret_void_body.blocks[ret_void_body.entry].terminator = Some(Terminator::Return(None));
        MirCodegen::new(&context, &module, &builder).gen_mir_body(ret_void_fn, &ret_void_body)?;

        let no_term_fn = module.add_function("no_term_fn", void_fn_ty, None);
        let no_term_body = MirBody::new();
        MirCodegen::new(&context, &module, &builder).gen_mir_body(no_term_fn, &no_term_body)?;

        let ir = module.print_to_string().to_string();
        assert!(ir.contains("define void @abort_fn()"));
        assert!(ir.contains("define void @ret_void_fn()"));
        assert!(ir.contains("ret void"));
        assert!(ir.contains("define void @no_term_fn()"));
        assert!(ir.contains("unreachable"));

        Ok(())
    }

    #[test]
    fn test_mir_codegen_phi_with_incoming_entries() -> Result<()> {
        use izel_mir::{BasicBlock, LocalData};

        let context = Context::create();
        let module = context.create_module("test_phi_codegen");
        let builder = context.create_builder();
        let function = module.add_function("phi_fn", context.i32_type().fn_type(&[], false), None);

        let mut body = MirBody::new();
        let pred_with_term = body.blocks.add_node(BasicBlock {
            instructions: Vec::new(),
            terminator: Some(Terminator::Goto(body.entry)),
        });
        let pred_without_term = body.blocks.add_node(BasicBlock {
            instructions: Vec::new(),
            terminator: None,
        });
        let target = body.blocks.add_node(BasicBlock {
            instructions: Vec::new(),
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
        });

        body.locals = vec![
            LocalData {
                name: "a".into(),
                ty: Type::Prim(PrimType::I32),
            },
            LocalData {
                name: "b".into(),
                ty: Type::Prim(PrimType::I32),
            },
        ];

        let entry_bb = context.append_basic_block(function, "entry");
        let pred_term_bb = context.append_basic_block(function, "pred_term");
        let pred_none_bb = context.append_basic_block(function, "pred_none");
        let target_bb = context.append_basic_block(function, "target");

        let mut mir_codegen = MirCodegen::new(&context, &module, &builder);
        mir_codegen.blocks.insert(body.entry, entry_bb);
        mir_codegen.blocks.insert(pred_with_term, pred_term_bb);
        mir_codegen.blocks.insert(pred_without_term, pred_none_bb);
        mir_codegen.blocks.insert(target, target_bb);

        builder.position_at_end(entry_bb);
        let a_ptr = builder.build_alloca(context.i32_type(), "a")?;
        let b_ptr = builder.build_alloca(context.i32_type(), "b")?;
        builder.build_store(a_ptr, context.i32_type().const_int(7, false))?;
        builder.build_store(b_ptr, context.i32_type().const_int(0, false))?;
        builder.build_unconditional_branch(target_bb)?;

        builder.position_at_end(pred_term_bb);
        builder.build_unconditional_branch(target_bb)?;

        builder.position_at_end(target_bb);
        mir_codegen.locals.insert(Local(0), a_ptr);
        mir_codegen.locals.insert(Local(1), b_ptr);

        let phi_inst = Instruction::Phi(
            Local(1),
            vec![(pred_with_term, Local(0)), (pred_without_term, Local(0))],
        );
        mir_codegen.gen_instruction(&phi_inst, &body)?;
        mir_codegen.gen_terminator(&Terminator::Return(Some(Operand::Copy(Local(1)))), &body)?;

        let ir = module.print_to_string().to_string();
        assert!(ir.contains("phi i32"));
        Ok(())
    }

    #[test]
    fn test_codegen_covers_remaining_bin_un_and_type_arms() -> Result<()> {
        let context = Context::create();
        let module = context.create_module("ops_and_types");
        let builder = context.create_builder();

        let fn_ty = context.i32_type().fn_type(&[], false);
        let function = module.add_function("ops", fn_ty, None);
        let entry = context.append_basic_block(function, "entry");
        builder.position_at_end(entry);

        let mut mir_codegen = MirCodegen::new(&context, &module, &builder);
        let lhs = context.i32_type().const_int(8, false).into();
        let rhs = context.i32_type().const_int(2, false).into();

        for op in [
            BinOp::Mul,
            BinOp::Div,
            BinOp::Eq,
            BinOp::Ne,
            BinOp::Lt,
            BinOp::Le,
            BinOp::Gt,
            BinOp::Ge,
        ] {
            let _ = mir_codegen.gen_bin_op(op, lhs, rhs)?;
        }

        let _ = mir_codegen.gen_un_op(UnOp::Not, context.bool_type().const_int(1, false).into())?;
        builder.build_return(Some(&context.i32_type().const_int(0, false)))?;

        let i8 = llvm_type_static(&context, &Type::Prim(PrimType::I8))?;
        assert!(matches!(
            i8,
            inkwell::types::BasicTypeEnum::IntType(t) if t.get_bit_width() == 8
        ));

        let i16 = llvm_type_static(&context, &Type::Prim(PrimType::I16))?;
        assert!(matches!(
            i16,
            inkwell::types::BasicTypeEnum::IntType(t) if t.get_bit_width() == 16
        ));

        let i128 = llvm_type_static(&context, &Type::Prim(PrimType::I128))?;
        assert!(matches!(
            i128,
            inkwell::types::BasicTypeEnum::IntType(t) if t.get_bit_width() == 128
        ));

        let f32 = llvm_type_static(&context, &Type::Prim(PrimType::F32))?;
        assert!(matches!(f32, inkwell::types::BasicTypeEnum::FloatType(_)));

        let str_ptr = llvm_type_static(&context, &Type::Prim(PrimType::Str))?;
        assert!(matches!(
            str_ptr,
            inkwell::types::BasicTypeEnum::PointerType(_)
        ));

        Ok(())
    }

    #[test]
    fn test_codegen_body_without_mir_and_intrinsic_cache_hit() -> Result<()> {
        let context = Context::create();
        let mut codegen = Codegen::new(&context, "body_without_mir", "");

        let item = HirItem::Forge(Box::new(HirForge {
            name: "no_mir_body".to_string(),
            name_span: Span::dummy(),
            def_id: DefId(900),
            params: vec![],
            ret_type: Type::Prim(PrimType::I32),
            attributes: vec![],
            body: Some(HirBlock {
                stmts: vec![],
                expr: Some(Box::new(HirExpr::Literal(ast::Literal::Int(0)))),
                span: Span::dummy(),
            }),
            requires: vec![],
            ensures: vec![],
            span: Span::dummy(),
        }));

        codegen.declare_item(&item)?;
        codegen.gen_item(&item, &HashMap::new())?;

        let first = codegen.get_intrinsic("llvm.abs.i32")?;
        let second = codegen.get_intrinsic("llvm.abs.i32")?;
        assert_eq!(
            first.as_global_value().as_pointer_value(),
            second.as_global_value().as_pointer_value()
        );

        Ok(())
    }

    #[test]
    fn test_codegen_skips_non_intrinsic_and_non_string_intrinsic_attrs() -> Result<()> {
        let context = Context::create();
        let mut codegen = Codegen::new(&context, "attr_fallbacks", "");

        let item = HirItem::Forge(Box::new(HirForge {
            name: "attr_paths".to_string(),
            name_span: Span::dummy(),
            def_id: DefId(901),
            params: vec![],
            ret_type: Type::Prim(PrimType::I32),
            attributes: vec![
                ast::Attribute {
                    name: "inline".to_string(),
                    args: vec![],
                    span: Span::dummy(),
                },
                ast::Attribute {
                    name: "intrinsic".to_string(),
                    args: vec![ast::Expr::Literal(ast::Literal::Int(1))],
                    span: Span::dummy(),
                },
            ],
            body: None,
            requires: vec![],
            ensures: vec![],
            span: Span::dummy(),
        }));

        codegen.declare_item(&item)?;
        codegen.gen_item(&item, &HashMap::new())?;

        assert!(codegen.module.get_function("_iz_attr_paths").is_some());
        Ok(())
    }

    #[test]
    fn test_codegen_exercises_remaining_intrinsic_paths() -> Result<()> {
        let context = Context::create();
        let mut codegen = Codegen::new(&context, "intrinsic_paths", "");

        let i32_abs = HirItem::Forge(Box::new(intrinsic_forge(
            902,
            "abs_again",
            "i32_abs",
            vec![param(903, "v", Type::Prim(PrimType::I32))],
            Type::Prim(PrimType::I32),
        )));
        let io_print_int = HirItem::Forge(Box::new(intrinsic_forge(
            904,
            "print_int",
            "io_print_int",
            vec![param(905, "v", Type::Prim(PrimType::I32))],
            Type::Prim(PrimType::Void),
        )));
        let io_print_newline = HirItem::Forge(Box::new(intrinsic_forge(
            906,
            "print_newline",
            "io_print_newline",
            vec![],
            Type::Prim(PrimType::Void),
        )));
        let io_print_str = HirItem::Forge(Box::new(intrinsic_forge(
            907,
            "print_str",
            "io_print_str",
            vec![param(908, "msg", Type::Prim(PrimType::Str))],
            Type::Prim(PrimType::Void),
        )));
        let io_eprint_str = HirItem::Forge(Box::new(intrinsic_forge(
            918,
            "eprint_str",
            "io_eprint_str",
            vec![param(919, "msg", Type::Prim(PrimType::Str))],
            Type::Prim(PrimType::Void),
        )));
        let i32_to_str = HirItem::Forge(Box::new(intrinsic_forge(
            909,
            "i32_to_str",
            "i32_to_str",
            vec![param(910, "v", Type::Prim(PrimType::I32))],
            Type::Prim(PrimType::Str),
        )));
        let str_free = HirItem::Forge(Box::new(intrinsic_forge(
            916,
            "free_str",
            "str_free",
            vec![param(917, "msg", Type::Prim(PrimType::Str))],
            Type::Prim(PrimType::Void),
        )));
        let simd_sum = HirItem::Forge(Box::new(intrinsic_forge(
            911,
            "simd_sum",
            "simd_i32x4_sum",
            vec![
                param(912, "a", Type::Prim(PrimType::I32)),
                param(913, "b", Type::Prim(PrimType::I32)),
                param(914, "c", Type::Prim(PrimType::I32)),
                param(915, "d", Type::Prim(PrimType::I32)),
            ],
            Type::Prim(PrimType::I32),
        )));

        let items = [
            i32_abs,
            io_print_int,
            io_print_newline,
            io_print_str,
            io_eprint_str,
            i32_to_str,
            str_free,
            simd_sum,
        ];
        for item in &items {
            codegen.declare_item(item)?;
            codegen.gen_item(item, &HashMap::new())?;
        }

        let ir = codegen.emit_llvm_ir();
        assert!(ir.contains("@llvm.abs.i32"));
        // Also cover mem_read/write_i32/u8, io_print_f64, i32_to_f64, and zone_arena_* intrinsics
        let ptr_t = Type::Pointer(
            Box::new(Type::Prim(PrimType::I8)),
            true,
            izel_typeck::type_system::Lifetime::Static,
        );
        let extra_intrinsics = [
            HirItem::Forge(Box::new(intrinsic_forge(
                950,
                "mr32",
                "mem_read_i32",
                vec![
                    param(951, "p", ptr_t.clone()),
                    param(952, "i", Type::Prim(PrimType::I32)),
                ],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                953,
                "mw32",
                "mem_write_i32",
                vec![
                    param(954, "p", ptr_t.clone()),
                    param(955, "i", Type::Prim(PrimType::I32)),
                    param(956, "v", Type::Prim(PrimType::I32)),
                ],
                Type::Prim(PrimType::Void),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                957,
                "mr8",
                "mem_read_u8",
                vec![
                    param(958, "p", ptr_t.clone()),
                    param(959, "i", Type::Prim(PrimType::I32)),
                ],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                960,
                "mw8",
                "mem_write_u8",
                vec![
                    param(961, "p", ptr_t.clone()),
                    param(962, "i", Type::Prim(PrimType::I32)),
                    param(963, "v", Type::Prim(PrimType::I32)),
                ],
                Type::Prim(PrimType::Void),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                964,
                "pf64",
                "io_print_f64",
                vec![param(965, "v", Type::Prim(PrimType::F64))],
                Type::Prim(PrimType::Void),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                966,
                "itof",
                "i32_to_f64",
                vec![param(967, "v", Type::Prim(PrimType::I32))],
                Type::Prim(PrimType::F64),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                968,
                "znew",
                "zone_arena_new",
                vec![param(969, "c", Type::Prim(PrimType::I32))],
                ptr_t.clone(),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                970,
                "zalloc",
                "zone_arena_alloc",
                vec![
                    param(971, "a", ptr_t.clone()),
                    param(972, "s", Type::Prim(PrimType::I32)),
                ],
                ptr_t.clone(),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                973,
                "zrst",
                "zone_arena_reset",
                vec![param(974, "a", ptr_t.clone())],
                Type::Prim(PrimType::Void),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                975,
                "zfree",
                "zone_arena_free",
                vec![param(976, "a", ptr_t.clone())],
                Type::Prim(PrimType::Void),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                977,
                "rf64",
                "mem_read_f64",
                vec![
                    param(978, "p", ptr_t.clone()),
                    param(979, "i", Type::Prim(PrimType::I32)),
                ],
                Type::Prim(PrimType::F64),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                980,
                "wf64",
                "mem_write_f64",
                vec![
                    param(981, "p", ptr_t.clone()),
                    param(982, "i", Type::Prim(PrimType::I32)),
                    param(983, "v", Type::Prim(PrimType::F64)),
                ],
                Type::Prim(PrimType::Void),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                984,
                "sdot4",
                "simd_f64x4_dot_at",
                vec![
                    param(985, "a", ptr_t.clone()),
                    param(986, "b", ptr_t.clone()),
                    param(987, "i", Type::Prim(PrimType::I32)),
                ],
                Type::Prim(PrimType::F64),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                1084,
                "sdot4_off",
                "simd_f64x4_dot_off",
                vec![
                    param(1085, "a", ptr_t.clone()),
                    param(1086, "oa", Type::Prim(PrimType::I32)),
                    param(1087, "b", ptr_t.clone()),
                    param(1088, "ob", Type::Prim(PrimType::I32)),
                ],
                Type::Prim(PrimType::F64),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                1089,
                "zcalloc",
                "mem_calloc",
                vec![param(1090, "sz", Type::Prim(PrimType::I32))],
                ptr_t.clone(),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                1091,
                "sdot_vec",
                "simd_f64_dot",
                vec![
                    param(1092, "a", ptr_t.clone()),
                    param(1093, "b", ptr_t.clone()),
                    param(1094, "n", Type::Prim(PrimType::I32)),
                ],
                Type::Prim(PrimType::F64),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                1095,
                "sconv1d4",
                "simd_f64_conv1d4",
                vec![
                    param(1096, "sig", ptr_t.clone()),
                    param(1097, "ker", ptr_t.clone()),
                    param(1098, "n", Type::Prim(PrimType::I32)),
                ],
                Type::Prim(PrimType::F64),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                988,
                "sbyte",
                "str_byte_at",
                vec![
                    param(989, "s", Type::Prim(PrimType::Str)),
                    param(990, "i", Type::Prim(PrimType::I32)),
                ],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                991,
                "slen",
                "str_len",
                vec![param(992, "s", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                997,
                "nwf",
                "native_write_file",
                vec![
                    param(993, "path", Type::Prim(PrimType::Str)),
                    param(994, "content", Type::Prim(PrimType::Str)),
                ],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                998,
                "naf",
                "native_append_file",
                vec![
                    param(995, "path", Type::Prim(PrimType::Str)),
                    param(996, "content", Type::Prim(PrimType::Str)),
                ],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                999,
                "nrf",
                "native_read_file",
                vec![param(1000, "path", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::Str),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                1001,
                "nrf2",
                "native_read_file",
                vec![param(1002, "path", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::Str),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                1010,
                "nlink",
                "native_link_ll",
                vec![
                    param(1011, "ll_path", Type::Prim(PrimType::Str)),
                    param(1012, "bin_path", Type::Prim(PrimType::Str)),
                ],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                1003,
                "nargc",
                "native_argc",
                vec![],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                1004,
                "nargv",
                "native_argv",
                vec![param(1005, "idx", Type::Prim(PrimType::I32))],
                Type::Prim(PrimType::Str),
            ))),
        ];
        for item in &extra_intrinsics {
            codegen.declare_item(item)?;
            codegen.gen_item(item, &HashMap::new())?;
        }
        let ir2 = codegen.emit_llvm_ir();
        assert!(ir2.contains("bump_ptr"));
        assert!(ir2.contains("i32_to_f64"));
        assert!(ir.contains("@printf"));
        assert!(ir.contains("@write"));
        assert!(ir.contains("@strlen"));
        assert!(ir.contains("@snprintf"));
        assert!(ir.contains("@llvm.vector.reduce.add.v4i32"));
        Ok(())
    }

    #[test]
    fn test_codegen_ieee754_f32_and_f64_arithmetic() -> Result<()> {
        let context = Context::create();
        let module = context.create_module("ieee754_floats");
        let builder = context.create_builder();

        let fn_ty = context.f64_type().fn_type(
            &[
                context.f32_type().into(),
                context.f32_type().into(),
                context.f64_type().into(),
                context.f64_type().into(),
            ],
            false,
        );
        let function = module.add_function("float_ops", fn_ty, None);
        let entry = context.append_basic_block(function, "entry");
        builder.position_at_end(entry);

        let mut mir_codegen = MirCodegen::new(&context, &module, &builder);

        let f32_a = function.get_nth_param(0).expect("f32_a");
        let f32_b = function.get_nth_param(1).expect("f32_b");
        for op in [
            BinOp::Add,
            BinOp::Sub,
            BinOp::Mul,
            BinOp::Div,
            BinOp::Eq,
            BinOp::Lt,
        ] {
            let _ = mir_codegen.gen_bin_op(op, f32_a, f32_b)?;
        }
        let _ = mir_codegen.gen_un_op(UnOp::Neg, f32_a)?;

        let f64_a = function.get_nth_param(2).expect("f64_a");
        let f64_b = function.get_nth_param(3).expect("f64_b");
        let sum64 = mir_codegen.gen_bin_op(BinOp::Add, f64_a, f64_b)?;
        let _ = mir_codegen.gen_bin_op(BinOp::Div, sum64, f64_b)?;
        builder.build_return(Some(&sum64))?;

        let ir = module.print_to_string().to_string();
        assert!(ir.contains("fadd float"));
        assert!(ir.contains("fsub float"));
        assert!(ir.contains("fmul float"));
        assert!(ir.contains("fdiv float"));
        assert!(ir.contains("fcmp oeq float"));
        assert!(ir.contains("fcmp olt float"));
        assert!(ir.contains("fneg float"));
        assert!(ir.contains("fadd double"));
        assert!(ir.contains("fdiv double"));
        Ok(())
    }

    #[test]
    fn test_codegen_ffi_memcpy_and_malloc_null_pointer_in_raw() -> Result<()> {
        let context = Context::create();
        let codegen = Codegen::new(&context, "ffi_raw_interop", "");
        let ptr_ty = context.ptr_type(inkwell::AddressSpace::from(0));
        let i64_ty = context.i64_type();
        let shape_ty = context.struct_type(
            &[context.i32_type().into(), context.i32_type().into()],
            false,
        );

        let fn_ty = ptr_ty.fn_type(&[], false);
        let func = codegen.module.add_function("raw_ffi_copy", fn_ty, None);
        let entry = context.append_basic_block(func, "entry");
        let non_null_bb = context.append_basic_block(func, "non_null");
        let null_bb = context.append_basic_block(func, "null_ptr");
        codegen.builder.position_at_end(entry);

        let malloc_fn = codegen.get_malloc();
        let size = i64_ty.const_int(8, false);
        let alloc_ptr = codegen
            .builder
            .build_call(malloc_fn, &[size.into()], "raw_buf")?
            .try_as_basic_value()
            .basic()
            .expect("malloc returned void")
            .into_pointer_value();

        let is_null = codegen.builder.build_is_null(alloc_ptr, "is_null")?;
        codegen
            .builder
            .build_conditional_branch(is_null, null_bb, non_null_bb)?;

        codegen.builder.position_at_end(non_null_bb);
        let src_shape = codegen.builder.build_alloca(shape_ty, "src_shape")?;
        let _ = codegen
            .builder
            .build_memcpy(alloc_ptr, 4, src_shape, 4, size)?;
        codegen.builder.build_return(Some(&alloc_ptr))?;

        codegen.builder.position_at_end(null_bb);
        codegen.builder.build_return(Some(&ptr_ty.const_null()))?;

        let ir = codegen.emit_llvm_ir();
        assert!(ir.contains("@malloc"));
        assert!(ir.contains("icmp eq ptr"));
        assert!(ir.contains("@llvm.memcpy"));
        Ok(())
    }

    struct FailingBufRead;
    impl std::io::Read for FailingBufRead {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "broken pipe",
            ))
        }
    }
    impl std::io::BufRead for FailingBufRead {
        fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "broken pipe",
            ))
        }
        fn consume(&mut self, _amt: usize) {}
    }

    #[test]
    fn test_runtime_io_edge_branches_and_jit_error() {
        use std::ffi::CString;
        let oom = unsafe { alloc_c_buffer(usize::MAX) };
        assert!(oom.is_null());
        assert_eq!(izel_io_last_status(), -12);

        FORCE_ALLOC_NULL.with(|cell| cell.set(true));
        assert!(alloc_runtime_string("oom").is_null());
        FORCE_ALLOC_NULL.with(|cell| cell.set(false));

        std::io::BufRead::consume(&mut FailingBufRead, 0);

        #[cfg(target_os = "linux")]
        {
            let dev_full = CString::new("/dev/full").unwrap();
            let dev_full_content = CString::new("x").unwrap();
            assert_eq!(
                izel_io_append_file(dev_full.as_ptr(), dev_full_content.as_ptr()),
                -1
            );
            assert_ne!(izel_io_last_status(), 0);
        }

        let not_dir = CString::new("/dev/null/invalid").unwrap();
        assert_eq!(izel_io_file_exists(not_dir.as_ptr()), 0);
        assert_ne!(izel_io_last_status(), 0);

        let mut ok_str = std::io::Cursor::new(b"hello\n");
        let s_ptr = read_stdin_from(&mut ok_str);
        assert!(!s_ptr.is_null());
        unsafe { drop(CString::from_raw(s_ptr)) };
        assert_eq!(izel_io_last_status(), 0);

        let mut fail = FailingBufRead;
        let err_ptr = read_stdin_from(&mut fail);
        assert!(!err_ptr.is_null());
        unsafe { drop(CString::from_raw(err_ptr)) };
        assert_ne!(izel_io_last_status(), 0);

        let mut ok_int = std::io::Cursor::new(b"42\n");
        assert_eq!(read_stdin_int_from(&mut ok_int), 42);
        assert_eq!(izel_io_last_status(), 0);
        assert_eq!(read_stdin_int_from(&mut fail), 0);
        assert_ne!(izel_io_last_status(), 0);

        let mut ok_float = std::io::Cursor::new(b"3.5\n");
        assert!((read_stdin_float_from(&mut ok_float) - 3.5).abs() < 1e-9);
        assert_eq!(izel_io_last_status(), 0);
        assert_eq!(read_stdin_float_from(&mut fail), 0.0);
        assert_ne!(izel_io_last_status(), 0);

        let base = std::env::temp_dir().join(format!(
            "izel-codegen-io-edge-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let sub = base.join("subdir");
        std::fs::create_dir_all(&sub).unwrap();
        let file = base.join("data.txt");
        std::fs::write(&file, "abc").unwrap();

        let c_file = CString::new(file.to_string_lossy().as_ref()).unwrap();
        let read_ptr = izel_io_read_file(c_file.as_ptr());
        assert!(!read_ptr.is_null());
        unsafe { drop(CString::from_raw(read_ptr)) };
        assert_eq!(izel_io_last_status(), 0);

        let c_bad_file =
            CString::new(base.join("missing/data.txt").to_string_lossy().as_ref()).unwrap();
        let c_data = CString::new("x").unwrap();
        assert_eq!(
            izel_io_append_file(c_bad_file.as_ptr(), c_data.as_ptr()),
            -1
        );
        assert_ne!(izel_io_last_status(), 0);

        let c_missing_dir =
            CString::new(base.join("no_such_dir").to_string_lossy().as_ref()).unwrap();
        let missing_dir_ptr = izel_io_list_dir(c_missing_dir.as_ptr());
        assert!(!missing_dir_ptr.is_null());
        unsafe { drop(CString::from_raw(missing_dir_ptr)) };
        assert_ne!(izel_io_last_status(), 0);

        #[cfg(unix)]
        {
            let fifo = base.join("pipe_other");
            let status = std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap();
            assert!(status.success());
        }
        let c_base = CString::new(base.to_string_lossy().as_ref()).unwrap();
        let entries_ptr = izel_io_list_dir_structured(c_base.as_ptr());
        let entries_str = unsafe { CString::from_raw(entries_ptr) }
            .into_string()
            .unwrap();
        assert!(entries_str.contains("subdir"));
        #[cfg(unix)]
        assert!(entries_str.contains("other"));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_runtime_io_helpers_string_escapes_and_mixed_bin_un_ops() -> anyhow::Result<()> {
        use std::ffi::CString;
        use std::time::{SystemTime, UNIX_EPOCH};

        // io_error_kind_from_status all arms
        assert_eq!(io_error_kind_from_status(0), 0);
        assert_eq!(io_error_kind_from_status(-2), 5);
        assert_eq!(io_error_kind_from_status(-12), 7);
        assert_eq!(io_error_kind_from_status(2), 1);
        assert_eq!(io_error_kind_from_status(5), 2);
        assert_eq!(io_error_kind_from_status(17), 3);
        assert_eq!(io_error_kind_from_status(4), 4);
        assert_eq!(io_error_kind_from_status(22), 6);
        assert_eq!(io_error_kind_from_status(999), 255);

        // hex_nibble / decode_hex / c_ptr_to_string
        assert_eq!(decode_hex("4A4b"), Ok(vec![0x4A, 0x4B]));
        assert_eq!(decode_hex("123"), Err(-2));
        assert_eq!(decode_hex("1Z"), Err(-2));
        assert!(c_ptr_to_string(std::ptr::null()).is_none());

        let _ = izel_io_last_status();
        unsafe {
            let s = izel_io_read_stdin();
            assert!(!s.is_null());
            drop(CString::from_raw(s));
        }
        let _ = izel_io_read_stdin_int();
        let _ = izel_io_read_stdin_float();

        // Null pointer guards on FFI functions
        unsafe {
            let p = izel_io_read_file(std::ptr::null());
            assert!(!p.is_null());
            drop(CString::from_raw(p));
            assert_eq!(izel_io_last_error_kind(), 255);

            assert_eq!(izel_io_write_file(std::ptr::null(), std::ptr::null()), -1);
            let dummy = CString::new("x").unwrap();
            assert_eq!(izel_io_write_file(dummy.as_ptr(), std::ptr::null()), -1);
            assert_eq!(izel_io_append_file(std::ptr::null(), std::ptr::null()), -1);
            assert_eq!(izel_io_append_file(dummy.as_ptr(), std::ptr::null()), -1);
            assert_eq!(izel_io_remove_file(std::ptr::null()), -1);
            assert_eq!(izel_io_file_exists(std::ptr::null()), 0);

            drop(CString::from_raw(izel_io_list_dir(std::ptr::null())));
            drop(CString::from_raw(izel_io_list_dir_structured(
                std::ptr::null(),
            )));
            drop(CString::from_raw(izel_io_read_file_bytes_hex(
                std::ptr::null(),
            )));
            assert_eq!(
                izel_io_write_file_bytes_hex(std::ptr::null(), std::ptr::null()),
                -1
            );
            assert_eq!(
                izel_io_write_file_bytes_hex(dummy.as_ptr(), std::ptr::null()),
                -1
            );
        }

        // Real temp dir operations including dir, file, symlink, missing, invalid hex
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("izel_codegen_io_{}", nonce));
        std::fs::create_dir_all(&dir)?;
        let file_path = dir.join("data.bin");
        let file_c = CString::new(file_path.to_string_lossy().as_ref()).unwrap();
        let dir_c = CString::new(dir.to_string_lossy().as_ref()).unwrap();
        let missing_c = CString::new(dir.join("missing.txt").to_string_lossy().as_ref()).unwrap();

        #[cfg(unix)]
        {
            let link_path = dir.join("sym");
            let _ = std::os::unix::fs::symlink(&file_path, &link_path);
        }

        let bad_hex = CString::new("ZZ").unwrap();
        assert_eq!(
            izel_io_write_file_bytes_hex(file_c.as_ptr(), bad_hex.as_ptr()),
            -1
        );
        let good_hex = CString::new("4142").unwrap();
        assert_eq!(
            izel_io_write_file_bytes_hex(file_c.as_ptr(), good_hex.as_ptr()),
            2
        );
        let dir_as_file = izel_io_write_file_bytes_hex(dir_c.as_ptr(), good_hex.as_ptr());
        assert_eq!(dir_as_file, -1);

        unsafe {
            drop(CString::from_raw(izel_io_read_file_bytes_hex(
                file_c.as_ptr(),
            )));
            drop(CString::from_raw(izel_io_read_file_bytes_hex(
                missing_c.as_ptr(),
            )));
            drop(CString::from_raw(izel_io_read_file(missing_c.as_ptr())));
        }

        assert_eq!(izel_io_write_file(file_c.as_ptr(), good_hex.as_ptr()), 4);
        assert_eq!(izel_io_remove_file(file_c.as_ptr()), 0);
        assert_eq!(izel_io_remove_file(missing_c.as_ptr()), -1);
        assert_eq!(izel_io_file_exists(missing_c.as_ptr()), 0);
        assert_eq!(izel_io_write_file(dir_c.as_ptr(), good_hex.as_ptr()), -1);
        assert_eq!(izel_io_append_file(dir_c.as_ptr(), good_hex.as_ptr()), -1);
        assert_eq!(
            izel_io_append_file(missing_c.as_ptr(), good_hex.as_ptr()),
            4
        );
        assert_eq!(izel_io_file_exists(missing_c.as_ptr()), 1);

        unsafe {
            drop(CString::from_raw(izel_io_list_dir(dir_c.as_ptr())));
            drop(CString::from_raw(izel_io_list_dir(missing_c.as_ptr())));
            drop(CString::from_raw(izel_io_list_dir_structured(
                dir_c.as_ptr(),
            )));
            drop(CString::from_raw(izel_io_list_dir_structured(
                missing_c.as_ptr(),
            )));
        }

        let _ = std::fs::remove_dir_all(&dir);

        // decode_izel_string_literal edge escapes
        assert_eq!(
            decode_izel_string_literal(r#""\r\0\'\x41\xZ\u{41}\u{ZZZZ}\u12\q""#),
            "\r\0'AxZAuu12q"
        );
        assert_eq!(decode_izel_string_literal("\"abc\\"), "\"abc\\");
        assert_eq!(decode_izel_string_literal(r#""\x""#), "x");
        assert_eq!(decode_izel_string_literal(r#""\u{00_41}\u{110000}""#), "Au");

        // Mixed int/float BinOp, float comparisons, and invalid UnOp errors
        let context = Context::create();
        let codegen = Codegen::new(&context, "ops_test", "");
        // MirCodegen missing local slot for parameter
        let mut mir_cg_err = MirCodegen::new(&context, &codegen.module, &codegen.builder);
        let param_fn_ty = context
            .void_type()
            .fn_type(&[context.i32_type().into()], false);
        let param_fn = codegen
            .module
            .add_function("missing_param_slot", param_fn_ty, None);
        let mut empty_body = MirBody::new();
        assert!(mir_cg_err.gen_mir_body(param_fn, &empty_body).is_err());
        let _ = &mut empty_body;
        let i_val: BasicValueEnum = context.i32_type().const_int(3, false).into();
        let f_val: BasicValueEnum = context.f64_type().const_float(2.5).into();
        let p_val: BasicValueEnum = context
            .ptr_type(inkwell::AddressSpace::from(0))
            .const_null()
            .into();

        let fn_ty = context.void_type().fn_type(&[], false);
        let f = codegen.module.add_function("ops_fn", fn_ty, None);
        let bb = context.append_basic_block(f, "entry");
        codegen.builder.position_at_end(bb);

        let mut mir_cg = MirCodegen::new(&context, &codegen.module, &codegen.builder);
        let _ = mir_cg.gen_bin_op(BinOp::Add, i_val, f_val)?;
        let _ = mir_cg.gen_bin_op(BinOp::Add, f_val, i_val)?;
        for op in [BinOp::Ne, BinOp::Le, BinOp::Gt, BinOp::Ge] {
            let _ = mir_cg.gen_bin_op(op, f_val, f_val)?;
        }
        assert!(mir_cg.gen_un_op(UnOp::Not, f_val).is_err());
        assert!(mir_cg.gen_un_op(UnOp::Neg, p_val).is_err());

        // run_jit without _iz_main
        assert!(codegen.run_jit().is_err());
        Ok(())
    }

    #[test]
    fn codegen_emits_zone_and_storage_markers_and_native_outputs() {
        use inkwell::targets::FileType;
        use inkwell::OptimizationLevel;
        use izel_mir::{
            BasicBlock, Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue,
            Terminator,
        };
        use izel_typeck::type_system::{PrimType, Type};

        let ctx = Context::create();
        let cg = Codegen::new(&ctx, "zone_mod", "");
        let i32_ty = ctx.i32_type();
        let fn_ty = i32_ty.fn_type(&[], false);
        let func = cg.module.add_function("_iz_main", fn_ty, None);

        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "ret".into(),
            ty: Type::Prim(PrimType::I32),
        });
        body.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Prim(PrimType::I32),
        });
        let entry = body.entry;
        body.blocks[entry] = BasicBlock {
            instructions: vec![
                Instruction::ZoneEnter("scratch".into()),
                Instruction::ZoneEnter("scratch".into()),
                Instruction::StorageLive(Local(1)),
                Instruction::StorageLive(Local(1)),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(42)))),
                Instruction::StorageDead(Local(1)),
                Instruction::StorageLive(Local(99)),
                Instruction::ZoneExit("scratch".into()),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(1))))),
        };

        let mut mir_cg = MirCodegen::new(&ctx, &cg.module, &cg.builder);
        mir_cg.gen_mir_body(func, &body).unwrap();
        cg.ensure_c_main_wrapper().unwrap();
        // Second call hits existing "main"
        cg.ensure_c_main_wrapper().unwrap();

        let ir = cg.emit_llvm_ir();
        assert!(ir.contains("_iz_zone_enter"));
        assert!(ir.contains("_iz_zone_exit"));
        assert!(ir.contains("llvm.lifetime.start.p0"));
        assert!(ir.contains("llvm.lifetime.end.p0"));

        let tmp_dir = std::env::temp_dir();
        let obj_path = tmp_dir.join(format!("izel_cg_test_{}.o", std::process::id()));
        let asm_path = tmp_dir.join(format!("izel_cg_test_{}.s", std::process::id()));
        let bin_path = tmp_dir.join(format!("izel_cg_test_{}_bin", std::process::id()));

        cg.emit_to_file(
            &asm_path,
            FileType::Assembly,
            None,
            Some("generic"),
            OptimizationLevel::Less,
            false,
        )
        .unwrap();
        cg.emit_to_file(
            &obj_path,
            FileType::Object,
            None,
            None,
            OptimizationLevel::Default,
            true,
        )
        .unwrap();
        Codegen::link_executable(&obj_path, &bin_path, true).unwrap();

        let status = std::process::Command::new(&bin_path).status().unwrap();
        assert_eq!(status.code(), Some(42));

        assert!(cg
            .emit_to_file(
                std::path::Path::new("/nonexistent_izel_dir_xyz/out.o"),
                FileType::Object,
                None,
                None,
                OptimizationLevel::None,
                false
            )
            .is_err());
        // Error paths
        assert!(cg
            .emit_to_file(
                &obj_path,
                FileType::Object,
                Some("invalid-unknown-triple-xyz"),
                None,
                OptimizationLevel::Aggressive,
                false
            )
            .is_err());
        assert!(
            Codegen::link_executable(&tmp_dir.join("missing_nonexistent.o"), &bin_path, false)
                .is_err()
        );

        // Emit library module without main at -O0
        let lib_ctx = Context::create();
        let lib_cg = Codegen::new(&lib_ctx, "lib_no_main", "");
        lib_cg
            .emit_to_file(
                &obj_path,
                FileType::Object,
                None,
                None,
                OptimizationLevel::None,
                false,
            )
            .unwrap();

        let _ = std::fs::remove_file(&obj_path);
        let _ = std::fs::remove_file(&asm_path);
        let _ = std::fs::remove_file(&bin_path);
    }

    #[test]
    fn test_rem_binop_optimized_jit_and_o0_globaldce() -> Result<()> {
        let context = Context::create();
        let codegen = Codegen::new(&context, "rem_opt_mod", "");
        let i32_ty = context.i32_type();
        let f64_ty = context.f64_type();
        let fn_ty = i32_ty.fn_type(&[], false);
        let iz_main = codegen.module.add_function("_iz_main", fn_ty, None);
        let entry = context.append_basic_block(iz_main, "entry");
        codegen.builder.position_at_end(entry);

        let mut mir_cg = MirCodegen::new(&context, &codegen.module, &codegen.builder);
        let i_rem = mir_cg.gen_bin_op(
            BinOp::Rem,
            i32_ty.const_int(17, false).into(),
            i32_ty.const_int(5, false).into(),
        )?;
        let _f_rem = mir_cg.gen_bin_op(
            BinOp::Rem,
            f64_ty.const_float(9.5).into(),
            f64_ty.const_float(4.0).into(),
        )?;
        let _b_and = mir_cg.gen_bin_op(
            BinOp::BitAnd,
            i32_ty.const_int(0b1101, false).into(),
            i32_ty.const_int(0b1011, false).into(),
        )?;
        let _b_or = mir_cg.gen_bin_op(
            BinOp::BitOr,
            i32_ty.const_int(0b1100, false).into(),
            i32_ty.const_int(0b0011, false).into(),
        )?;
        let _b_xor = mir_cg.gen_bin_op(
            BinOp::BitXor,
            i32_ty.const_int(0b1100, false).into(),
            i32_ty.const_int(0b1010, false).into(),
        )?;
        let _b_shl = mir_cg.gen_bin_op(
            BinOp::Shl,
            i32_ty.const_int(3, false).into(),
            i32_ty.const_int(2, false).into(),
        )?;
        let _b_shr = mir_cg.gen_bin_op(
            BinOp::Shr,
            i32_ty.const_int(16, false).into(),
            i32_ty.const_int(2, false).into(),
        )?;
        assert!(mir_cg
            .gen_bin_op(
                BinOp::BitAnd,
                f64_ty.const_float(1.0).into(),
                f64_ty.const_float(2.0).into()
            )
            .is_err());
        codegen.builder.build_return(Some(&i_rem))?;

        let rc = codegen.run_jit_with_opt(inkwell::OptimizationLevel::Aggressive, false)?;
        assert_eq!(rc, 2);

        let context2 = Context::create();
        let cg2 = Codegen::new(&context2, "o0_dce_mod", "");
        let f_main =
            cg2.module
                .add_function("_iz_main", context2.i32_type().fn_type(&[], false), None);
        let bb = context2.append_basic_block(f_main, "entry");
        cg2.builder.position_at_end(bb);
        cg2.builder
            .build_return(Some(&context2.i32_type().const_int(0, false)))?;
        cg2.ensure_c_main_wrapper()?;
        let obj_path = std::env::temp_dir().join("izel_o0_globaldce_test.o");
        cg2.emit_to_file(
            &obj_path,
            inkwell::targets::FileType::Object,
            None,
            None,
            inkwell::OptimizationLevel::None,
            false,
        )?;
        assert!(obj_path.exists());
        let _ = std::fs::remove_file(&obj_path);
        Ok(())
    }

    #[test]
    fn ensure_c_main_wrapper_handles_missing_void_and_i64_main() {
        let ctx = Context::create();
        // Missing _iz_main
        let cg_empty = Codegen::new(&ctx, "empty", "");
        cg_empty.ensure_c_main_wrapper().unwrap();

        // Void _iz_main
        let cg_void = Codegen::new(&ctx, "void_m", "");
        cg_void
            .module
            .add_function("_iz_main", ctx.void_type().fn_type(&[], false), None);
        cg_void.ensure_c_main_wrapper().unwrap();
        assert!(cg_void.module.get_function("main").is_some());

        // i64 _iz_main
        let cg_i64 = Codegen::new(&ctx, "i64_m", "");
        cg_i64
            .module
            .add_function("_iz_main", ctx.i64_type().fn_type(&[], false), None);
        cg_i64.ensure_c_main_wrapper().unwrap();
        assert!(cg_i64.module.get_function("main").is_some());
    }

    #[test]
    fn ensure_c_main_wrapper_materializes_aot_shape_runtime() {
        let ctx = Context::create();
        let cg = Codegen::new(&ctx, "aot_shapes", "");
        let i32_ty = ctx.i32_type();
        let i64_ty = ctx.i64_type();
        let ptr_ty = ctx.ptr_type(inkwell::AddressSpace::default());
        cg.module
            .add_function("_iz_main", i32_ty.fn_type(&[], false), None);
        cg.module.add_function(
            "izel_rt_shape_alloc",
            i32_ty.fn_type(&[i32_ty.into()], false),
            None,
        );
        cg.module.add_function(
            "izel_rt_shape_set",
            ctx.void_type()
                .fn_type(&[ptr_ty.into(), i32_ty.into(), i64_ty.into()], false),
            None,
        );
        cg.module.add_function(
            "izel_rt_shape_get",
            i64_ty.fn_type(&[ptr_ty.into(), i32_ty.into()], false),
            None,
        );
        cg.ensure_c_main_wrapper().unwrap();
        let ir = cg.emit_llvm_ir();
        assert!(ir.contains("__izel_aot_shapes_data"));
        assert!(ir.contains("define internal i32 @izel_rt_shape_alloc"));
        assert!(ir.contains("define internal void @izel_rt_shape_set"));
        assert!(ir.contains("define internal i64 @izel_rt_shape_get"));

        // Partial shape helper declarations cover each false branch independently
        let cg_alloc_only = Codegen::new(&ctx, "aot_shapes_alloc_only", "");
        cg_alloc_only
            .module
            .add_function("_iz_main", i32_ty.fn_type(&[], false), None);
        cg_alloc_only.module.add_function(
            "izel_rt_shape_alloc",
            i32_ty.fn_type(&[i32_ty.into()], false),
            None,
        );
        cg_alloc_only.ensure_c_main_wrapper().unwrap();

        let cg_get_only = Codegen::new(&ctx, "aot_shapes_get_only", "");
        cg_get_only
            .module
            .add_function("_iz_main", i32_ty.fn_type(&[], false), None);
        cg_get_only.module.add_function(
            "izel_rt_shape_get",
            i64_ty.fn_type(&[ptr_ty.into(), i32_ty.into()], false),
            None,
        );
        cg_get_only.ensure_c_main_wrapper().unwrap();
    }

    #[test]
    fn run_jit_rejects_unresolved_external_call_and_handles_zone_allocator() {
        use izel_mir::{
            BasicBlock, Constant, Instruction, Local, LocalData, MirBody, Operand, Terminator,
        };
        use izel_typeck::type_system::{PrimType, Type};

        let ctx = Context::create();
        let cg = Codegen::new(&ctx, "zone_alloc_test", "");
        let i32_ty = ctx.i32_type();
        let func = cg
            .module
            .add_function("_iz_main", i32_ty.fn_type(&[], false), None);

        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "alloc".into(),
            ty: Type::Prim(PrimType::ZoneAllocator),
        });
        let entry = body.entry;
        body.blocks[entry] = BasicBlock {
            instructions: vec![
                Instruction::Call(Some(Local(0)), "zone::allocator".into(), vec![]),
                Instruction::Call(None, "zone::allocator".into(), vec![]),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                0,
            ))))),
        };
        let mut mir_cg = MirCodegen::new(&ctx, &cg.module, &cg.builder);
        mir_cg.gen_mir_body(func, &body).unwrap();
        let _ = cg.run_jit();

        // Unresolved external call should return an error instead of segfaulting.
        let ctx2 = Context::create();
        let cg2 = Codegen::new(&ctx2, "unresolved_test", "");
        let i32_ty = ctx2.i32_type();
        let main_fn = cg2
            .module
            .add_function("_iz_main", i32_ty.fn_type(&[], false), None);
        let ext_fn =
            cg2.module
                .add_function("_iz_missing_runtime_fn", i32_ty.fn_type(&[], false), None);
        let bb = ctx2.append_basic_block(main_fn, "entry");
        cg2.builder.position_at_end(bb);
        let call = cg2.builder.build_call(ext_fn, &[], "res").unwrap();
        let val = call.try_as_basic_value().basic().unwrap();
        cg2.builder.build_return(Some(&val)).unwrap();
        let err = cg2.run_jit().unwrap_err();
        assert!(err.to_string().contains("unresolved external function"));
    }

    #[test]
    fn mir_return_normalizes_mismatched_and_missing_return_values() {
        use izel_mir::{BasicBlock, Constant, MirBody, Operand, Terminator};

        let ctx = Context::create();
        let cg = Codegen::new(&ctx, "ret_norm_mod", "");
        let i32_ty = ctx.i32_type();
        let void_ty = ctx.void_type();

        // 1. i1 returned from i32 function -> zext
        let f_zext = cg
            .module
            .add_function("f_zext", i32_ty.fn_type(&[], false), None);
        let mut b_zext = MirBody::new();
        b_zext.blocks[b_zext.entry] = BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Bool(
                true,
            ))))),
        };
        MirCodegen::new(&ctx, &cg.module, &cg.builder)
            .gen_mir_body(f_zext, &b_zext)
            .unwrap();

        // 2. i64 returned from i32 function -> trunc
        let f_trunc = cg
            .module
            .add_function("f_trunc", i32_ty.fn_type(&[], false), None);
        let bb_t = ctx.append_basic_block(f_trunc, "entry");
        cg.builder.position_at_end(bb_t);
        let mut mc_trunc = MirCodegen::new(&ctx, &cg.module, &cg.builder);
        let i64_val = ctx.i64_type().const_int(7, false);
        let i64_ptr = cg.builder.build_alloca(ctx.i64_type(), "v64").unwrap();
        cg.builder.build_store(i64_ptr, i64_val).unwrap();
        let mut b_trunc = MirBody::new();
        b_trunc.locals.push(izel_mir::LocalData {
            name: "v64".into(),
            ty: Type::Prim(PrimType::I64),
        });
        mc_trunc.locals.insert(izel_mir::Local(0), i64_ptr);
        mc_trunc
            .gen_terminator(
                &Terminator::Return(Some(Operand::Copy(izel_mir::Local(0)))),
                &b_trunc,
            )
            .unwrap();

        // 3. f64 returned from i32 function -> zero fallback
        let f_float = cg
            .module
            .add_function("f_float", i32_ty.fn_type(&[], false), None);
        let mut b_float = MirBody::new();
        b_float.blocks[b_float.entry] = BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(Some(Operand::Constant(
                Constant::Float(1.5),
            )))),
        };
        MirCodegen::new(&ctx, &cg.module, &cg.builder)
            .gen_mir_body(f_float, &b_float)
            .unwrap();

        // 4. Unresolved void call + value returned from void function -> ret void
        let f_void = cg
            .module
            .add_function("f_void", void_ty.fn_type(&[], false), None);
        let mut b_void = MirBody::new();
        b_void.blocks[b_void.entry] = BasicBlock {
            instructions: vec![izel_mir::Instruction::Call(
                None,
                "some_void_ext".into(),
                vec![],
            )],
            terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                1,
            ))))),
        };
        MirCodegen::new(&ctx, &cg.module, &cg.builder)
            .gen_mir_body(f_void, &b_void)
            .unwrap();

        // 5. Return(None) from i32 function -> zero fallback
        let f_none = cg
            .module
            .add_function("f_none", i32_ty.fn_type(&[], false), None);
        let mut b_none = MirBody::new();
        b_none.blocks[b_none.entry] = BasicBlock {
            instructions: vec![],
            terminator: Some(Terminator::Return(None)),
        };
        MirCodegen::new(&ctx, &cg.module, &cg.builder)
            .gen_mir_body(f_none, &b_none)
            .unwrap();

        assert!(cg.module.verify().is_ok());
    }

    #[test]
    fn test_runtime_collections_iter_and_shape_constructors() {
        use izel_mir::{
            BasicBlock, Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue,
            Terminator,
        };
        use izel_typeck::type_system::{PrimType, Type};

        // Direct unit coverage for runtime C-ABI helpers including null/invalid handle guards
        unsafe {
            izel_rt_vec_push(std::ptr::null_mut(), 10);
            assert_eq!(izel_rt_vec_len(std::ptr::null()), 0);
            izel_rt_map_insert(std::ptr::null_mut(), 0, 0);

            let mut invalid: i32 = 0;
            izel_rt_vec_push(&mut invalid, 10);
            assert_eq!(izel_rt_vec_len(&invalid), 0);
            izel_rt_map_insert(&mut invalid, 0, 0);

            let mut out_of_range: i32 = 999_999;
            izel_rt_vec_push(&mut out_of_range, 10);
            assert_eq!(izel_rt_vec_len(&out_of_range), 0);
            izel_rt_map_insert(&mut out_of_range, 0, 0);

            assert_eq!(izel_rt_vec_get(std::ptr::null(), 0), 0);
            assert_eq!(izel_rt_vec_get(&invalid, 0), 0);
            assert_eq!(izel_rt_vec_get(&out_of_range, 0), 0);

            assert_eq!(izel_rt_map_get(std::ptr::null(), 1), 0);
            assert_eq!(izel_rt_map_get(&invalid, 1), 0);
            assert_eq!(izel_rt_map_len(std::ptr::null()), 0);
            assert_eq!(izel_rt_map_len(&invalid), 0);

            izel_rt_shape_set(std::ptr::null_mut(), 0, 1);
            izel_rt_shape_set(&mut invalid, 0, 1);
            izel_rt_shape_set(&mut out_of_range, 0, 1);
            assert_eq!(izel_rt_shape_get(std::ptr::null(), 0), 0);
            assert_eq!(izel_rt_shape_get(&invalid, 0), 0);
            assert_eq!(izel_rt_shape_get(&out_of_range, 0), 0);

            let mut vh = izel_rt_vec_new();
            assert!(vh > 0);
            izel_rt_vec_push(&mut vh, 42);
            izel_rt_vec_push(&mut vh, 7);
            assert_eq!(izel_rt_vec_len(&vh), 2);
            assert_eq!(izel_rt_vec_get(&vh, 0), 42);
            assert_eq!(izel_rt_vec_get(&vh, 99), 0);

            let mut mh = izel_rt_map_new();
            assert!(mh > 0);
            izel_rt_map_insert(&mut mh, 1, 2);
            assert_eq!(izel_rt_map_get(&mh, 1), 2);
            assert_eq!(izel_rt_map_get(&mh, 99), 0);
            assert_eq!(izel_rt_map_len(&mh), 1);

            let mut sh = izel_rt_shape_alloc(2);
            assert!(sh > 0);
            izel_rt_shape_set(&mut sh, 0, 123);
            izel_rt_shape_set(&mut sh, 99, 1);
            assert_eq!(izel_rt_shape_get(&sh, 0), 123);
            assert_eq!(izel_rt_shape_get(&sh, 99), 0);

            assert_eq!(izel_rt_iter_next(std::ptr::null_mut()), 0);
            assert_eq!(izel_rt_iter_take(5, 2), 5);
            assert_eq!(izel_rt_iter_fold(5, 99, std::ptr::null()), 99);
        }

        // JIT execution covering Witness::new, known_shapes, ptr->int arg coercion, and rt_mappings
        let ctx = Context::create();
        let cg = Codegen::new(&ctx, "rt_collections_test", "");
        let i32_ty = ctx.i32_type();

        let score_fn =
            cg.module
                .add_function("_iz_score", i32_ty.fn_type(&[i32_ty.into()], false), None);
        let score_bb = ctx.append_basic_block(score_fn, "entry");
        cg.builder.position_at_end(score_bb);
        cg.builder
            .build_return(Some(&i32_ty.const_int(1, false)))
            .unwrap();

        let main_fn = cg
            .module
            .add_function("_iz_main", i32_ty.fn_type(&[], false), None);

        let mut shapes = HashSet::new();
        shapes.insert("DemoNode".to_string());

        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "w".into(),
            ty: Type::Prim(PrimType::I32),
        });
        body.locals.push(LocalData {
            name: "node".into(),
            ty: Type::Prim(PrimType::I32),
        });
        body.locals.push(LocalData {
            name: "node_ref".into(),
            ty: Type::Pointer(
                Box::new(Type::Prim(PrimType::I32)),
                false,
                izel_typeck::type_system::Lifetime::Anonymous(0),
            ),
        });
        body.locals.push(LocalData {
            name: "vec_h".into(),
            ty: Type::Prim(PrimType::I32),
        });
        body.locals.push(LocalData {
            name: "vec_ref".into(),
            ty: Type::Pointer(
                Box::new(Type::Prim(PrimType::I32)),
                false,
                izel_typeck::type_system::Lifetime::Anonymous(0),
            ),
        });
        body.locals.push(LocalData {
            name: "vlen".into(),
            ty: Type::Prim(PrimType::I32),
        });
        body.locals.push(LocalData {
            name: "score_out".into(),
            ty: Type::Prim(PrimType::I32),
        });

        let entry = body.entry;
        body.blocks[entry] = BasicBlock {
            instructions: vec![
                Instruction::Call(Some(Local(0)), "Witness::new".into(), vec![]),
                Instruction::Call(Some(Local(1)), "DemoNode".into(), vec![]),
                Instruction::Assign(Local(2), Rvalue::Ref(Local(1), false)),
                Instruction::Call(
                    Some(Local(6)),
                    "score".into(),
                    vec![Operand::Copy(Local(2))],
                ),
                Instruction::Call(Some(Local(3)), "Vec::new".into(), vec![]),
                Instruction::Assign(Local(4), Rvalue::Ref(Local(3), false)),
                Instruction::Call(
                    None,
                    "push".into(),
                    vec![
                        Operand::Copy(Local(4)),
                        Operand::Constant(Constant::Int(11)),
                    ],
                ),
                Instruction::Call(Some(Local(5)), "len".into(), vec![Operand::Copy(Local(4))]),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(5))))),
        };

        let mut field_indices = HashMap::new();
        field_indices.insert("f0".into(), 0);
        let mut mir_cg = MirCodegen::new(&ctx, &cg.module, &cg.builder)
            .with_known_shapes(shapes.clone())
            .with_shape_field_indices(field_indices.clone());
        mir_cg.gen_mir_body(main_fn, &body).unwrap();
        assert_eq!(cg.run_jit().unwrap(), 1);

        // Cover i64 shape handle, ptr/float field args, ptr dest fallback, and i64/void field gets
        let ctx2 = Context::create();
        let cg2 = Codegen::new(&ctx2, "rt_shape_edges", "");
        let helper_fn =
            cg2.module
                .add_function("shape_edges", ctx2.i64_type().fn_type(&[], false), None);
        let mut b2 = MirBody::new();
        b2.locals = vec![
            LocalData {
                name: "s64".into(),
                ty: Type::Prim(PrimType::I64),
            },
            LocalData {
                name: "ptr_l".into(),
                ty: Type::Pointer(
                    Box::new(Type::Prim(PrimType::I32)),
                    false,
                    izel_typeck::type_system::Lifetime::Static,
                ),
            },
            LocalData {
                name: "f64_l".into(),
                ty: Type::Prim(PrimType::F64),
            },
            LocalData {
                name: "s_ptr".into(),
                ty: Type::Pointer(
                    Box::new(Type::Prim(PrimType::I32)),
                    false,
                    izel_typeck::type_system::Lifetime::Static,
                ),
            },
            LocalData {
                name: "fld64".into(),
                ty: Type::Prim(PrimType::I64),
            },
        ];
        b2.blocks[b2.entry] = BasicBlock {
            instructions: vec![
                Instruction::Assign(
                    Local(2),
                    Rvalue::Use(Operand::Constant(Constant::Float(2.5))),
                ),
                Instruction::Assign(Local(1), Rvalue::Ref(Local(0), false)),
                Instruction::Call(
                    Some(Local(0)),
                    "DemoShape".into(),
                    vec![
                        Operand::Copy(Local(0)),
                        Operand::Copy(Local(1)),
                        Operand::Copy(Local(2)),
                    ],
                ),
                Instruction::Call(
                    Some(Local(3)),
                    "DemoShape".into(),
                    vec![Operand::Constant(Constant::Int(9))],
                ),
                Instruction::Assign(Local(1), Rvalue::Ref(Local(0), false)),
                Instruction::Call(
                    None,
                    "DemoShape".into(),
                    vec![Operand::Constant(Constant::Int(9))],
                ),
                Instruction::Call(Some(Local(4)), "f0".into(), vec![Operand::Copy(Local(1))]),
                Instruction::Call(Some(Local(3)), "f0".into(), vec![Operand::Copy(Local(1))]),
                Instruction::Call(None, "f0".into(), vec![Operand::Copy(Local(1))]),
                Instruction::Call(
                    Some(Local(4)),
                    "f0".into(),
                    vec![Operand::Constant(Constant::Int(1))],
                ),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(4))))),
        };
        let mut shapes2 = shapes;
        shapes2.insert("DemoShape".to_string());
        let mut mir_cg2 = MirCodegen::new(&ctx2, &cg2.module, &cg2.builder)
            .with_known_shapes(shapes2)
            .with_shape_field_indices(field_indices);
        mir_cg2.gen_mir_body(helper_fn, &b2).unwrap();
        assert!(cg2.module.verify().is_ok());
    }
    #[test]
    fn test_simd_f64_dot_and_conv1d4_exact_tail_execution() {
        let context = Context::create();
        let mut codegen = Codegen::new(&context, "simd_tail_exec", "");
        let ptr_t = Type::Pointer(
            Box::new(Type::Prim(PrimType::I8)),
            true,
            izel_typeck::type_system::Lifetime::Static,
        );
        let items = [
            HirItem::Forge(Box::new(intrinsic_forge(
                7001,
                "sdot_vec",
                "simd_f64_dot",
                vec![
                    param(7002, "a", ptr_t.clone()),
                    param(7003, "b", ptr_t.clone()),
                    param(7004, "n", Type::Prim(PrimType::I32)),
                ],
                Type::Prim(PrimType::F64),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                7005,
                "sconv1d4",
                "simd_f64_conv1d4",
                vec![
                    param(7006, "sig", ptr_t.clone()),
                    param(7007, "ker", ptr_t.clone()),
                    param(7008, "n", Type::Prim(PrimType::I32)),
                ],
                Type::Prim(PrimType::F64),
            ))),
        ];
        for item in &items {
            codegen.declare_item(item).unwrap();
        }
        for item in &items {
            codegen.gen_item(item, &HashMap::new()).unwrap();
        }
        let ee = codegen
            .module
            .create_jit_execution_engine(inkwell::OptimizationLevel::Default)
            .unwrap();

        let dot_fn = unsafe {
            ee.get_function::<unsafe extern "C" fn(*const f64, *const f64, i32) -> f64>(
                "_iz_sdot_vec",
            )
        }
        .unwrap();
        let conv_fn = unsafe {
            ee.get_function::<unsafe extern "C" fn(*const f64, *const f64, i32) -> f64>(
                "_iz_sconv1d4",
            )
        }
        .unwrap();

        let ker = [0.25_f64, 0.5, 0.75, 1.0];
        for n in [0usize, 1, 3, 7, 8, 15, 19, 31, 32, 35, 67] {
            let a: Vec<f64> = (1..=n).map(|i| (i as f64) * 0.5 - 3.0).collect();
            let b: Vec<f64> = (1..=n).map(|i| (i as f64) * 1.25 + 1.0).collect();
            let expected_dot: f64 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
            let got_dot = unsafe { dot_fn.call(a.as_ptr(), b.as_ptr(), n as i32) };
            assert!(
                (got_dot - expected_dot).abs() < 1e-7,
                "dot mismatch at n={n}: got={got_dot}, expected={expected_dot}"
            );

            // Aliasing check (a == b)
            let expected_self: f64 = a.iter().map(|x| x * x).sum();
            let got_self = unsafe { dot_fn.call(a.as_ptr(), a.as_ptr(), n as i32) };
            assert!(
                (got_self - expected_self).abs() < 1e-7,
                "self-dot mismatch at n={n}: got={got_self}, expected={expected_self}"
            );

            let sig: Vec<f64> = (1..=(n + 3)).map(|i| (i as f64) * 0.75).collect();
            let mut expected_conv = 0.0_f64;
            for k in 0..n {
                for t in 0..4 {
                    expected_conv += sig[k + t] * ker[t];
                }
            }
            let got_conv = unsafe { conv_fn.call(sig.as_ptr(), ker.as_ptr(), n as i32) };
            assert!(
                (got_conv - expected_conv).abs() < 1e-7,
                "conv1d4 mismatch at n={n}: got={got_conv}, expected={expected_conv}"
            );
        }

        // n <= 0 must not dereference ker or sig
        assert_eq!(
            unsafe { conv_fn.call(std::ptr::null(), std::ptr::null(), 0) },
            0.0
        );
        assert_eq!(
            unsafe { conv_fn.call(std::ptr::null(), std::ptr::null(), -5) },
            0.0
        );
        assert_eq!(
            unsafe { dot_fn.call(std::ptr::null(), std::ptr::null(), -5) },
            0.0
        );

        // NaN propagation
        let nan_a = [1.0, f64::NAN, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
        let ones = [1.0; 9];
        assert!(unsafe { dot_fn.call(nan_a.as_ptr(), ones.as_ptr(), 9) }.is_nan());
        assert!(unsafe { conv_fn.call(nan_a.as_ptr(), ker.as_ptr(), 6) }.is_nan());
        assert_eq!(izel_runtime_abi_version(), 1);
    }

    #[test]
    fn test_short_circuit_logical_and_or_jit() {
        use izel_hir::{HirBlock, HirExpr, HirModule, HirParam, HirStmt};
        use izel_parser::ast::{BinaryOp, Literal};
        use izel_span::Span;

        let x_ident = || {
            HirExpr::Ident(
                "x".to_string(),
                DefId(2),
                Type::Prim(PrimType::I32),
                Span::dummy(),
            )
        };
        let div_by_x_eq_1 = || {
            HirExpr::Binary(
                BinaryOp::Eq,
                Box::new(HirExpr::Binary(
                    BinaryOp::Div,
                    Box::new(HirExpr::Literal(Literal::Int(10))),
                    Box::new(x_ident()),
                    Type::Prim(PrimType::I32),
                )),
                Box::new(HirExpr::Literal(Literal::Int(1))),
                Type::Prim(PrimType::Bool),
            )
        };
        let score_ident = || {
            HirExpr::Ident(
                "score".to_string(),
                DefId(3),
                Type::Prim(PrimType::I32),
                Span::dummy(),
            )
        };
        let add_score = |delta: i128| HirBlock {
            stmts: vec![HirStmt::Assign {
                def_id: DefId(3),
                expr: HirExpr::Binary(
                    BinaryOp::Add,
                    Box::new(score_ident()),
                    Box::new(HirExpr::Literal(Literal::Int(delta))),
                    Type::Prim(PrimType::I32),
                ),
                span: Span::dummy(),
            }],
            expr: None,
            span: Span::dummy(),
        };

        let forge = HirForge {
            name: "check_logic".to_string(),
            name_span: Span::dummy(),
            def_id: DefId(1),
            params: vec![HirParam {
                name: "x".to_string(),
                def_id: DefId(2),
                ty: Type::Prim(PrimType::I32),
                default_value: None,
                is_variadic: false,
                span: Span::dummy(),
            }],
            ret_type: Type::Prim(PrimType::I32),
            attributes: vec![],
            requires: vec![],
            ensures: vec![],
            span: Span::dummy(),
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Let {
                        name: "score".to_string(),
                        def_id: DefId(3),
                        ty: Type::Prim(PrimType::I32),
                        init: Some(HirExpr::Literal(Literal::Int(0))),
                        span: Span::dummy(),
                    },
                    // true && true -> true (+1)
                    HirStmt::Expr(HirExpr::Given {
                        cond: Box::new(HirExpr::Binary(
                            BinaryOp::And,
                            Box::new(HirExpr::Literal(Literal::Bool(true))),
                            Box::new(HirExpr::Literal(Literal::Bool(true))),
                            Type::Prim(PrimType::Bool),
                        )),
                        then_block: add_score(1),
                        else_expr: None,
                        ty: Type::Prim(PrimType::Void),
                    }),
                    // false && (10 / x == 1) -> false without dividing by zero (+10 in else)
                    HirStmt::Expr(HirExpr::Given {
                        cond: Box::new(HirExpr::Binary(
                            BinaryOp::And,
                            Box::new(HirExpr::Literal(Literal::Bool(false))),
                            Box::new(div_by_x_eq_1()),
                            Type::Prim(PrimType::Bool),
                        )),
                        then_block: add_score(9999),
                        else_expr: Some(Box::new(HirExpr::Block {
                            block: add_score(10),
                            ty: Type::Prim(PrimType::Void),
                        })),
                        ty: Type::Prim(PrimType::Void),
                    }),
                    // true || (10 / x == 1) -> true without dividing by zero (+100)
                    HirStmt::Expr(HirExpr::Given {
                        cond: Box::new(HirExpr::Binary(
                            BinaryOp::Or,
                            Box::new(HirExpr::Literal(Literal::Bool(true))),
                            Box::new(div_by_x_eq_1()),
                            Type::Prim(PrimType::Bool),
                        )),
                        then_block: add_score(100),
                        else_expr: None,
                        ty: Type::Prim(PrimType::Void),
                    }),
                    // false || false -> false (+1000 in else)
                    HirStmt::Expr(HirExpr::Given {
                        cond: Box::new(HirExpr::Binary(
                            BinaryOp::Or,
                            Box::new(HirExpr::Literal(Literal::Bool(false))),
                            Box::new(HirExpr::Literal(Literal::Bool(false))),
                            Type::Prim(PrimType::Bool),
                        )),
                        then_block: add_score(9999),
                        else_expr: Some(Box::new(HirExpr::Block {
                            block: add_score(1000),
                            ty: Type::Prim(PrimType::Void),
                        })),
                        ty: Type::Prim(PrimType::Void),
                    }),
                ],
                expr: Some(Box::new(score_ident())),
                span: Span::dummy(),
            }),
        };

        let mut mir_lowerer = izel_mir::lower::MirLowerer::new();
        let mir = mir_lowerer.lower_forge(&forge);
        let mut mir_bodies = HashMap::new();
        mir_bodies.insert(forge.def_id, mir);
        let hir = HirModule {
            items: vec![HirItem::Forge(Box::new(forge))],
        };

        let context = Context::create();
        let mut codegen = Codegen::new(&context, "short_circuit_test", "");
        codegen.gen_module(&hir, &mir_bodies).unwrap();
        let ee = codegen
            .module
            .create_jit_execution_engine(inkwell::OptimizationLevel::None)
            .unwrap();
        let check_fn =
            unsafe { ee.get_function::<unsafe extern "C" fn(i32) -> i32>("_iz_check_logic") }
                .unwrap();
        // Passing x = 0 proves both `false && (10 / x == 1)` and `true || (10 / x == 1)` short-circuit!
        assert_eq!(unsafe { check_fn.call(0) }, 1111);
    }

    #[test]
    fn test_iep007_structured_concurrency_zone_scheduler_runtime_and_jit() {
        // 1. Direct runtime verification: root scope + nested structured concurrency zones
        assert_eq!(izel_rt_zone_depth(), 0);
        let h_root = izel_rt_tide_spawn(10);
        assert!(h_root >= 1);
        assert_eq!(izel_rt_tide_yield(), 0);
        assert_eq!(izel_rt_tide_yield(), 0);
        let root_done = izel_rt_tide_join_all();
        assert!(root_done >= 1);

        let z_name = std::ffi::CString::new("worker_zone").unwrap();
        unsafe { izel_rt_zone_enter(z_name.as_ptr()) };
        assert_eq!(izel_rt_zone_depth(), 1);
        let h1 = izel_rt_tide_spawn(101);
        let h2 = izel_rt_tide_spawn(102);
        assert!(h2 > h1);
        // Cooperative yield drains 1 task in FIFO order, leaving 1 pending
        assert_eq!(izel_rt_tide_yield(), 1);
        // Joining drains remaining task -> 2 completed in zone
        assert_eq!(izel_rt_tide_join_all(), 2);
        // Yield on empty zone returns 0
        assert_eq!(izel_rt_tide_yield(), 0);
        // Spawn one more and exit zone: structured concurrency drains it automatically
        let _ = izel_rt_tide_spawn(103);
        unsafe { izel_rt_zone_exit(z_name.as_ptr()) };
        assert_eq!(izel_rt_zone_depth(), 0);
        // Extra zone_exit when empty is safe no-op
        unsafe { izel_rt_zone_exit(std::ptr::null()) };

        // 2. Native LLVM JIT execution calling _iz_tide_spawn / _iz_tide_yield / _iz_tide_join_all / _iz_zone_depth
        use izel_hir::{HirBlock, HirExpr, HirModule, HirStmt};
        use izel_parser::ast::Literal;
        use izel_span::Span;

        let call = |name: &str, args: Vec<HirExpr>| {
            HirExpr::Call(
                Box::new(HirExpr::Ident(
                    name.to_string(),
                    DefId(50),
                    Type::Error,
                    Span::dummy(),
                )),
                args,
                vec![],
                Type::Prim(PrimType::I32),
            )
        };
        let forge = HirForge {
            name: "main".to_string(),
            name_span: Span::dummy(),
            def_id: DefId(1),
            params: vec![],
            ret_type: Type::Prim(PrimType::I32),
            attributes: vec![],
            requires: vec![],
            ensures: vec![],
            span: Span::dummy(),
            body: Some(HirBlock {
                stmts: vec![
                    HirStmt::Expr(HirExpr::Tide(
                        Box::new(call("tide_spawn", vec![HirExpr::Literal(Literal::Int(7))])),
                        Type::Prim(PrimType::I32),
                    )),
                    HirStmt::Expr(call("tide_yield", vec![])),
                    HirStmt::Expr(call("tide_join_all", vec![])),
                ],
                expr: Some(Box::new(call("zone_depth", vec![]))),
                span: Span::dummy(),
            }),
        };
        let mut mir_lowerer = izel_mir::lower::MirLowerer::new();
        let mir = mir_lowerer.lower_forge(&forge);
        let mut mir_bodies = HashMap::new();
        mir_bodies.insert(forge.def_id, mir);
        let hir = HirModule {
            items: vec![HirItem::Forge(Box::new(forge))],
        };
        let context = Context::create();
        let mut codegen = Codegen::new(&context, "iep007_jit", "");
        codegen.gen_module(&hir, &mir_bodies).unwrap();
        codegen
            .run_jit_with_opt(inkwell::OptimizationLevel::None, false)
            .unwrap();
    }

    #[test]
    fn test_float_width_coercion_and_une_comparison() {
        use izel_mir::{BasicBlock, LocalData};
        let context = Context::create();
        let cg = Codegen::new(&context, "float_coercion_test", "");

        // Body 1: assigns f64 literal to f32 local and returns f32 (coerced from f64 operand)
        let f32_fn =
            cg.module
                .add_function("_iz_ret_f32", context.f32_type().fn_type(&[], false), None);
        let mut b_f32 = MirBody::new();
        b_f32.locals.push(LocalData {
            name: "x".into(),
            ty: Type::Prim(PrimType::F32),
        });
        let entry0 = b_f32.entry;
        b_f32.blocks[entry0] = BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Float(3.5))),
            )],
            terminator: Some(Terminator::Return(Some(Operand::Constant(
                Constant::Float(2.5),
            )))),
        };
        let mut mir_cg = MirCodegen::new(&context, &cg.module, &cg.builder);
        mir_cg.gen_mir_body(f32_fn, &b_f32).unwrap();

        // Body 2: float != uses IEEE-754 fcmp une
        let f64_ty = context.f64_type();
        let fne_fn = cg.module.add_function(
            "_iz_fne_check",
            context
                .bool_type()
                .fn_type(&[f64_ty.into(), f64_ty.into()], false),
            None,
        );
        let mut b_fne = MirBody::new();
        b_fne.locals.push(LocalData {
            name: "a".into(),
            ty: Type::Prim(PrimType::F64),
        });
        b_fne.locals.push(LocalData {
            name: "b".into(),
            ty: Type::Prim(PrimType::F64),
        });
        b_fne.locals.push(LocalData {
            name: "r".into(),
            ty: Type::Prim(PrimType::Bool),
        });
        let entry1 = b_fne.entry;
        b_fne.blocks[entry1] = BasicBlock {
            instructions: vec![Instruction::Assign(
                Local(2),
                Rvalue::Binary(BinOp::Ne, Operand::Copy(Local(0)), Operand::Copy(Local(1))),
            )],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(2))))),
        };
        let mut mir_cg2 = MirCodegen::new(&context, &cg.module, &cg.builder);
        mir_cg2.gen_mir_body(fne_fn, &b_fne).unwrap();

        let ir = cg.emit_llvm_ir();
        assert!(
            ir.contains("store float 3.500000e+00"),
            "expected coerced float store in IR:\n{}",
            ir
        );
        assert!(
            ir.contains("ret float 2.500000e+00"),
            "expected coerced float return in IR:\n{}",
            ir
        );
        assert!(
            ir.contains("fcmp une double"),
            "expected fcmp une in IR:\n{}",
            ir
        );
        assert!(
            cg.module.verify().is_ok(),
            "LLVM module must verify cleanly"
        );
    }

    #[test]
    fn test_zone_enter_exit_aot_materialization() {
        use izel_mir::BasicBlock;
        let context = Context::create();
        let cg = Codegen::new(&context, "zone_aot_test", "");
        let fn_ty = context.i32_type().fn_type(&[], false);
        let func = cg.module.add_function("_iz_main", fn_ty, None);

        let mut body = MirBody::new();
        let entry = body.entry;
        body.blocks[entry] = BasicBlock {
            instructions: vec![
                Instruction::ZoneEnter("arena".to_string()),
                Instruction::ZoneExit("arena".to_string()),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                0,
            ))))),
        };

        let mut mir_cg = MirCodegen::new(&context, &cg.module, &cg.builder);
        mir_cg.gen_mir_body(func, &body).unwrap();
        cg.ensure_c_main_wrapper().unwrap();
        let ir = cg.emit_llvm_ir();
        assert!(ir.contains("__izel_aot_zone_depth"));
        assert!(ir.contains("define internal void @_iz_zone_enter"));
        assert!(ir.contains("define internal void @_iz_zone_exit"));
        assert!(
            cg.module.verify().is_ok(),
            "AOT zone module must verify cleanly"
        );
    }

    #[test]
    fn env_runtime_intrinsics_roundtrip_and_guards() {
        use std::ffi::{CStr, CString};
        extern "C" {
            fn free(p: *mut c_void);
        }

        let key = CString::new("IZEL_TEST_ENV_V0160").unwrap();
        let val = CString::new("hello_izel_016").unwrap();
        let bad_empty = CString::new("").unwrap();
        let bad_eq = CString::new("BAD=KEY").unwrap();

        assert_eq!(izel_env_set(std::ptr::null(), val.as_ptr()), -1);
        assert_eq!(izel_env_set(key.as_ptr(), std::ptr::null()), -1);
        assert_eq!(izel_env_set(bad_empty.as_ptr(), val.as_ptr()), -1);
        assert_eq!(izel_env_set(bad_eq.as_ptr(), val.as_ptr()), -1);
        assert_eq!(izel_env_unset(std::ptr::null()), -1);
        assert_eq!(izel_env_unset(bad_empty.as_ptr()), -1);
        assert_eq!(izel_env_has(std::ptr::null()), 0);
        assert_eq!(izel_env_has(bad_eq.as_ptr()), 0);

        let null_get = izel_env_get(std::ptr::null());
        unsafe {
            assert_eq!(CStr::from_ptr(null_get).to_str().unwrap(), "");
            free(null_get as *mut c_void);
        }
        let bad_get = izel_env_get(bad_eq.as_ptr());
        unsafe {
            assert_eq!(CStr::from_ptr(bad_get).to_str().unwrap(), "");
            free(bad_get as *mut c_void);
        }

        assert_eq!(izel_env_unset(key.as_ptr()), 0);
        assert_eq!(izel_env_has(key.as_ptr()), 0);
        let missing = izel_env_get(key.as_ptr());
        unsafe {
            assert_eq!(CStr::from_ptr(missing).to_str().unwrap(), "");
            free(missing as *mut c_void);
        }

        assert_eq!(izel_env_set(key.as_ptr(), val.as_ptr()), 0);
        assert_eq!(izel_env_has(key.as_ptr()), 1);
        let got = izel_env_get(key.as_ptr());
        unsafe {
            assert_eq!(CStr::from_ptr(got).to_str().unwrap(), "hello_izel_016");
            free(got as *mut c_void);
        }
        assert_eq!(izel_env_unset(key.as_ptr()), 0);
        assert_eq!(izel_env_has(key.as_ptr()), 0);

        let cwd = izel_env_cwd();
        unsafe {
            assert!(!CStr::from_ptr(cwd).to_str().unwrap().is_empty());
            free(cwd as *mut c_void);
        }
        let tmp = izel_env_temp_dir();
        unsafe {
            assert!(!CStr::from_ptr(tmp).to_str().unwrap().is_empty());
            free(tmp as *mut c_void);
        }
    }

    #[test]
    fn env_intrinsics_emit_llvm_ir_and_reuse_decls() -> Result<()> {
        let context = Context::create();
        let mut codegen = Codegen::new(&context, "env_test", "");
        let mir_bodies = HashMap::new();

        let items = vec![
            HirItem::Forge(Box::new(intrinsic_forge(
                901,
                "e_get",
                "env_get",
                vec![param(902, "k", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::Str),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                903,
                "e_has",
                "env_has",
                vec![param(904, "k", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                905,
                "e_has_b",
                "env_has_bool",
                vec![param(906, "k", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::Bool),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                907,
                "e_set",
                "env_set",
                vec![
                    param(908, "k", Type::Prim(PrimType::Str)),
                    param(909, "v", Type::Prim(PrimType::Str)),
                ],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                910,
                "e_unset",
                "env_unset",
                vec![param(911, "k", Type::Prim(PrimType::Str))],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                912,
                "e_cwd",
                "env_cwd",
                vec![],
                Type::Prim(PrimType::Str),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                913,
                "e_tmp",
                "env_temp_dir",
                vec![],
                Type::Prim(PrimType::Str),
            ))),
        ];

        codegen.gen_module(&HirModule { items }, &mir_bodies)?;
        let ir = codegen.module.print_to_string().to_string();
        assert!(ir.contains("declare ptr @izel_env_get(ptr)"));
        assert!(ir.contains("declare i32 @izel_env_has(ptr)"));
        assert!(ir.contains("declare i32 @izel_env_set(ptr, ptr)"));
        assert!(ir.contains("declare i32 @izel_env_unset(ptr)"));
        assert!(ir.contains("declare ptr @izel_env_cwd()"));
        assert!(ir.contains("declare ptr @izel_env_temp_dir()"));

        assert_eq!(codegen.get_izel_env_get(), codegen.get_izel_env_get());
        assert_eq!(codegen.get_izel_env_has(), codegen.get_izel_env_has());
        assert_eq!(codegen.get_izel_env_set(), codegen.get_izel_env_set());
        assert_eq!(codegen.get_izel_env_unset(), codegen.get_izel_env_unset());
        assert_eq!(codegen.get_izel_env_cwd(), codegen.get_izel_env_cwd());
        assert_eq!(
            codegen.get_izel_env_temp_dir(),
            codegen.get_izel_env_temp_dir()
        );
        codegen.module.verify().expect("LLVM module verify failed");
        Ok(())
    }

    #[test]
    fn time_and_rand_intrinsics_emit_llvm_ir_and_reuse_decls() -> Result<()> {
        let context = Context::create();
        let mut codegen = Codegen::new(&context, "test_time_rand", "");
        let mir_bodies = HashMap::new();
        let items = vec![
            HirItem::Forge(Box::new(intrinsic_forge(
                920,
                "t_now",
                "time_now_secs",
                vec![],
                Type::Prim(PrimType::I64),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                921,
                "t_ms",
                "time_mono_ms",
                vec![],
                Type::Prim(PrimType::I64),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                922,
                "t_us",
                "time_mono_us",
                vec![],
                Type::Prim(PrimType::I64),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                923,
                "t_sleep",
                "time_sleep_ms",
                vec![param(926, "ms", Type::Prim(PrimType::I64))],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                924,
                "r_seed",
                "rand_seed",
                vec![param(927, "seed", Type::Prim(PrimType::I64))],
                Type::Prim(PrimType::I32),
            ))),
            HirItem::Forge(Box::new(intrinsic_forge(
                925,
                "r_next",
                "rand_next",
                vec![],
                Type::Prim(PrimType::I64),
            ))),
        ];

        codegen.gen_module(&HirModule { items }, &mir_bodies)?;
        let ir = codegen.module.print_to_string().to_string();
        assert!(ir.contains("declare i64 @izel_time_now_secs()"));
        assert!(ir.contains("declare i64 @izel_time_mono_ms()"));
        assert!(ir.contains("declare i64 @izel_time_mono_us()"));
        assert!(ir.contains("declare i32 @izel_time_sleep_ms(i64)"));
        assert!(ir.contains("declare i32 @izel_rand_seed(i64)"));
        assert!(ir.contains("declare i64 @izel_rand_next()"));

        assert_eq!(
            codegen.get_izel_time_now_secs(),
            codegen.get_izel_time_now_secs()
        );
        assert_eq!(
            codegen.get_izel_time_mono_ms(),
            codegen.get_izel_time_mono_ms()
        );
        assert_eq!(
            codegen.get_izel_time_mono_us(),
            codegen.get_izel_time_mono_us()
        );
        assert_eq!(
            codegen.get_izel_time_sleep_ms(),
            codegen.get_izel_time_sleep_ms()
        );
        assert_eq!(codegen.get_izel_rand_seed(), codegen.get_izel_rand_seed());
        assert_eq!(codegen.get_izel_rand_next(), codegen.get_izel_rand_next());

        // Runtime C-ABI sanity checks
        assert!(izel_time_now_secs() > 1_500_000_000);
        let t0 = izel_time_mono_us();
        assert_eq!(izel_time_sleep_ms(0), 0);
        assert_eq!(izel_time_sleep_ms(-5), -1);
        let t1 = izel_time_mono_us();
        assert!(t1 >= t0);
        assert!(izel_time_mono_ms() >= 0);

        assert_eq!(izel_rand_seed(42), 0);
        let a1 = izel_rand_next();
        let a2 = izel_rand_next();
        assert_ne!(a1, a2);
        assert_eq!(izel_rand_seed(42), 0);
        assert_eq!(izel_rand_next(), a1);
        assert_eq!(izel_rand_next(), a2);
        // Zero seed normalizes to non-zero state
        assert_eq!(izel_rand_seed(0), 0);
        assert_ne!(izel_rand_next(), 0);

        codegen.module.verify().expect("LLVM module verify failed");
        Ok(())
    }

    #[test]
    fn args_and_process_runtime_intrinsics_roundtrip_and_guards() {
        extern "C" {
            fn free(p: *mut std::ffi::c_void);
        }
        let count = izel_args_count();
        assert!(count >= 1, "expected at least argv[0]");

        let argv0 = izel_args_get(0);
        assert!(!argv0.is_null());
        unsafe {
            let s = std::ffi::CStr::from_ptr(argv0)
                .to_string_lossy()
                .into_owned();
            assert!(!s.is_empty());
            free(argv0 as *mut std::ffi::c_void);
        }

        let neg = izel_args_get(-1);
        assert!(!neg.is_null());
        unsafe {
            assert_eq!(std::ffi::CStr::from_ptr(neg).to_str().unwrap(), "");
            free(neg as *mut std::ffi::c_void);
        }
        let oob = izel_args_get(count + 100);
        assert!(!oob.is_null());
        unsafe {
            assert_eq!(std::ffi::CStr::from_ptr(oob).to_str().unwrap(), "");
            free(oob as *mut std::ffi::c_void);
        }

        let pid = izel_proc_pid();
        assert!(pid > 0);
        assert_eq!(pid as u32, std::process::id());

        assert_eq!(izel_proc_run(std::ptr::null()), -1);
        assert_eq!(izel_proc_spawn(std::ptr::null(), std::ptr::null()), -1);
        let empty_prog = std::ffi::CString::new("").unwrap();
        assert_eq!(izel_proc_spawn(empty_prog.as_ptr(), std::ptr::null()), -1);
        #[cfg(unix)]
        {
            let true_prog = std::ffi::CString::new("/bin/true").unwrap();
            let empty_args = std::ffi::CString::new("").unwrap();
            assert_eq!(izel_proc_spawn(true_prog.as_ptr(), std::ptr::null()), 0);
            assert_eq!(izel_proc_spawn(true_prog.as_ptr(), empty_args.as_ptr()), 0);
            let test_prog = std::ffi::CString::new("/bin/sh").unwrap();
            let test_args = std::ffi::CString::new("-c\nexit 0").unwrap();
            assert_eq!(izel_proc_spawn(test_prog.as_ptr(), test_args.as_ptr()), 0);
        }
        std::env::set_var("IZEL_CC", "custom-cc");
        assert_eq!(Codegen::resolve_linker_program(), "custom-cc");
        std::env::set_var("IZEL_CC", "");
        assert_eq!(Codegen::resolve_linker_program(), "cc");
        std::env::remove_var("IZEL_CC");
        assert_eq!(Codegen::resolve_linker_program(), "cc");
        let empty = std::ffi::CString::new("").unwrap();
        assert_eq!(izel_proc_run(empty.as_ptr()), -1);
        let ok_cmd = std::ffi::CString::new("true").unwrap();
        assert_eq!(izel_proc_run(ok_cmd.as_ptr()), 0);
        let fail_cmd = std::ffi::CString::new("false").unwrap();
        assert_ne!(izel_proc_run(fail_cmd.as_ptr()), 0);

        #[cfg(unix)]
        {
            let k = std::ffi::CString::new("IZEL_AUDIT_PROC_ENV_TEST").unwrap();
            let v = std::ffi::CString::new("overlay_ok_42").unwrap();
            assert_eq!(izel_env_set(k.as_ptr(), v.as_ptr()), 0);
            let check_set =
                std::ffi::CString::new(r#"[ "$IZEL_AUDIT_PROC_ENV_TEST" = "overlay_ok_42" ]"#)
                    .unwrap();
            assert_eq!(izel_proc_run(check_set.as_ptr()), 0);
            assert_eq!(izel_env_unset(k.as_ptr()), 0);
            let check_unset =
                std::ffi::CString::new(r#"[ -z "${IZEL_AUDIT_PROC_ENV_TEST:-}" ]"#).unwrap();
            assert_eq!(izel_proc_run(check_unset.as_ptr()), 0);
        }
    }

    #[test]
    fn test_v0292_codegen_all_sys_runtime_decl_helpers() {
        let context = Context::create();
        let cg = Codegen::new(&context, "v0292_decl_helpers", "");
        {
            let _ = cg.get_izel_io_read_stdin();
            let _ = cg.get_izel_io_read_stdin();
            let _ = cg.get_izel_io_read_file();
            let _ = cg.get_izel_io_read_file();
            let _ = cg.get_izel_io_write_file();
            let _ = cg.get_izel_io_write_file();
            let _ = cg.get_izel_io_append_file();
            let _ = cg.get_izel_io_append_file();
            let _ = cg.get_izel_io_remove_file();
            let _ = cg.get_izel_io_remove_file();
            let _ = cg.get_izel_io_file_exists();
            let _ = cg.get_izel_io_file_exists();
            let _ = cg.get_izel_io_list_dir();
            let _ = cg.get_izel_io_list_dir();
            let _ = cg.get_izel_io_list_dir_structured();
            let _ = cg.get_izel_io_list_dir_structured();
            let _ = cg.get_izel_io_read_file_bytes_hex();
            let _ = cg.get_izel_io_read_file_bytes_hex();
            let _ = cg.get_izel_io_write_file_bytes_hex();
            let _ = cg.get_izel_io_write_file_bytes_hex();
            let _ = cg.get_izel_io_read_stdin_int();
            let _ = cg.get_izel_io_read_stdin_int();
            let _ = cg.get_izel_io_read_stdin_float();
            let _ = cg.get_izel_io_read_stdin_float();
            let _ = cg.get_izel_io_last_status();
            let _ = cg.get_izel_io_last_status();
            let _ = cg.get_izel_io_last_error_kind();
            let _ = cg.get_izel_io_last_error_kind();
            let _ = cg.get_izel_args_count();
            let _ = cg.get_izel_args_count();
            let _ = cg.get_izel_args_get();
            let _ = cg.get_izel_args_get();
            let _ = cg.get_izel_proc_pid();
            let _ = cg.get_izel_proc_pid();
            let _ = cg.get_izel_proc_run();
            let _ = cg.get_izel_proc_run();
            let _ = cg.get_izel_proc_spawn();
            let _ = cg.get_izel_proc_spawn();
            let _ = cg.get_izel_env_get();
            let _ = cg.get_izel_env_get();
            let _ = cg.get_izel_env_has();
            let _ = cg.get_izel_env_has();
            let _ = cg.get_izel_env_set();
            let _ = cg.get_izel_env_set();
            let _ = cg.get_izel_env_unset();
            let _ = cg.get_izel_env_unset();
            let _ = cg.get_izel_env_cwd();
            let _ = cg.get_izel_env_cwd();
            let _ = cg.get_izel_env_temp_dir();
            let _ = cg.get_izel_env_temp_dir();
            let _ = cg.get_izel_time_now_secs();
            let _ = cg.get_izel_time_now_secs();
            let _ = cg.get_izel_time_mono_ms();
            let _ = cg.get_izel_time_mono_ms();
            let _ = cg.get_izel_time_mono_us();
            let _ = cg.get_izel_time_mono_us();
            let _ = cg.get_izel_time_sleep_ms();
            let _ = cg.get_izel_time_sleep_ms();
            let _ = cg.get_izel_fs_mkdir_all();
            let _ = cg.get_izel_fs_mkdir_all();
            let _ = cg.get_izel_fs_remove_dir_all();
            let _ = cg.get_izel_fs_remove_dir_all();
            let _ = cg.get_izel_fs_rename();
            let _ = cg.get_izel_fs_rename();
            let _ = cg.get_izel_fs_copy();
            let _ = cg.get_izel_fs_copy();
            let _ = cg.get_izel_fs_file_size();
            let _ = cg.get_izel_fs_file_size();
            let _ = cg.get_izel_fs_is_dir();
            let _ = cg.get_izel_fs_is_dir();
            let _ = cg.get_izel_fs_is_file();
            let _ = cg.get_izel_fs_is_file();
            let _ = cg.get_izel_fs_mtime_secs();
            let _ = cg.get_izel_fs_mtime_secs();
            let _ = cg.get_izel_fs_temp_dir();
            let _ = cg.get_izel_fs_temp_dir();
            let _ = cg.get_izel_net_tcp_listen();
            let _ = cg.get_izel_net_tcp_listen();
            let _ = cg.get_izel_net_tcp_local_port();
            let _ = cg.get_izel_net_tcp_local_port();
            let _ = cg.get_izel_net_tcp_accept();
            let _ = cg.get_izel_net_tcp_accept();
            let _ = cg.get_izel_net_tcp_connect_port();
            let _ = cg.get_izel_net_tcp_connect_port();
            let _ = cg.get_izel_net_udp_send_to_port();
            let _ = cg.get_izel_net_udp_send_to_port();
            let _ = cg.get_izel_net_tcp_connect();
            let _ = cg.get_izel_net_tcp_connect();
            let _ = cg.get_izel_net_tcp_write();
            let _ = cg.get_izel_net_tcp_write();
            let _ = cg.get_izel_net_tcp_read();
            let _ = cg.get_izel_net_tcp_read();
            let _ = cg.get_izel_net_tcp_read_hex();
            let _ = cg.get_izel_net_tcp_read_hex();
            let _ = cg.get_izel_net_tcp_close();
            let _ = cg.get_izel_net_tcp_close();
            let _ = cg.get_izel_net_udp_bind();
            let _ = cg.get_izel_net_udp_bind();
            let _ = cg.get_izel_net_udp_local_port();
            let _ = cg.get_izel_net_udp_local_port();
            let _ = cg.get_izel_net_udp_send_to();
            let _ = cg.get_izel_net_udp_send_to();
            let _ = cg.get_izel_net_udp_recv();
            let _ = cg.get_izel_net_udp_recv();
            let _ = cg.get_izel_net_udp_close();
            let _ = cg.get_izel_net_udp_close();
            let _ = cg.get_izel_sync_atomic_new();
            let _ = cg.get_izel_sync_atomic_new();
            let _ = cg.get_izel_sync_atomic_load();
            let _ = cg.get_izel_sync_atomic_load();
            let _ = cg.get_izel_sync_atomic_store();
            let _ = cg.get_izel_sync_atomic_store();
            let _ = cg.get_izel_sync_atomic_fetch_add();
            let _ = cg.get_izel_sync_atomic_fetch_add();
            let _ = cg.get_izel_sync_atomic_cas();
            let _ = cg.get_izel_sync_atomic_cas();
            let _ = cg.get_izel_sync_atomic_free();
            let _ = cg.get_izel_sync_atomic_free();
            let _ = cg.get_izel_sync_mutex_new();
            let _ = cg.get_izel_sync_mutex_new();
            let _ = cg.get_izel_sync_mutex_get();
            let _ = cg.get_izel_sync_mutex_get();
            let _ = cg.get_izel_sync_mutex_set();
            let _ = cg.get_izel_sync_mutex_set();
            let _ = cg.get_izel_sync_mutex_add();
            let _ = cg.get_izel_sync_mutex_add();
            let _ = cg.get_izel_sync_mutex_free();
            let _ = cg.get_izel_sync_mutex_free();
            let _ = cg.get_izel_sync_chan_new();
            let _ = cg.get_izel_sync_chan_new();
            let _ = cg.get_izel_sync_chan_send();
            let _ = cg.get_izel_sync_chan_send();
            let _ = cg.get_izel_sync_chan_recv();
            let _ = cg.get_izel_sync_chan_recv();
            let _ = cg.get_izel_sync_chan_free();
            let _ = cg.get_izel_sync_chan_free();
            let _ = cg.get_izel_thread_available_parallelism();
            let _ = cg.get_izel_thread_available_parallelism();
            let _ = cg.get_izel_thread_current_id();
            let _ = cg.get_izel_thread_current_id();
            let _ = cg.get_izel_thread_yield();
            let _ = cg.get_izel_thread_yield();
            let _ = cg.get_izel_thread_sleep_ms();
            let _ = cg.get_izel_thread_sleep_ms();
            let _ = cg.get_izel_thread_spawn_add();
            let _ = cg.get_izel_thread_spawn_add();
            let _ = cg.get_izel_thread_join();
            let _ = cg.get_izel_thread_join();
            let _ = cg.get_izel_rand_seed();
            let _ = cg.get_izel_rand_seed();
            let _ = cg.get_izel_rand_next();
            let _ = cg.get_izel_rand_next();
        }
    }

    #[test]
    fn test_v0292_codegen_gen_intrinsic_body_all_45_sys_intrinsics() {
        let context = Context::create();
        let mut cg = Codegen::new(&context, "v0292_sys_intrinsics", "");
        {
            let rt = cg.get_izel_fs_mkdir_all();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_fs_mkdir_all", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "fs_mkdir_all", &[]).unwrap();
        }
        {
            let rt = cg.get_izel_fs_remove_dir_all();
            let fn_ty = rt.get_type();
            let wrapper = cg
                .module
                .add_function("wrap_fs_remove_dir_all", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "fs_remove_dir_all", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_fs_rename();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_fs_rename", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "fs_rename", &[]).unwrap();
        }
        {
            let rt = cg.get_izel_fs_copy();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_fs_copy", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "fs_copy", &[]).unwrap();
        }
        {
            let rt = cg.get_izel_fs_file_size();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_fs_file_size", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "fs_file_size", &[]).unwrap();
        }
        {
            let rt = cg.get_izel_fs_is_dir();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_fs_is_dir", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "fs_is_dir", &[]).unwrap();
        }
        {
            let rt = cg.get_izel_fs_is_file();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_fs_is_file", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "fs_is_file", &[]).unwrap();
        }
        {
            let rt = cg.get_izel_fs_mtime_secs();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_fs_mtime_secs", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "fs_mtime_secs", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_fs_temp_dir();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_fs_temp_dir", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "fs_temp_dir", &[]).unwrap();
        }
        {
            let rt = cg.get_izel_net_tcp_listen();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_net_tcp_listen", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "net_tcp_listen", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_net_tcp_local_port();
            let fn_ty = rt.get_type();
            let wrapper = cg
                .module
                .add_function("wrap_net_tcp_local_port", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "net_tcp_local_port", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_net_tcp_accept();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_net_tcp_accept", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "net_tcp_accept", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_net_tcp_connect_port();
            let fn_ty = rt.get_type();
            let wrapper = cg
                .module
                .add_function("wrap_net_tcp_connect_port", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "net_tcp_connect_port", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_net_tcp_connect();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_net_tcp_connect", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "net_tcp_connect", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_net_tcp_write();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_net_tcp_write", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "net_tcp_write", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_net_tcp_write_bytes();
            let fn_ty = rt.get_type();
            let wrapper = cg
                .module
                .add_function("wrap_net_tcp_write_bytes", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "net_tcp_write_bytes", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_net_tcp_read();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_net_tcp_read", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "net_tcp_read", &[]).unwrap();
            let rt_hex = cg.get_izel_net_tcp_read_hex();
            let fn_ty_hex = rt_hex.get_type();
            let wrapper_hex = cg
                .module
                .add_function("wrap_net_tcp_read_hex", fn_ty_hex, None);
            cg.gen_intrinsic_body(wrapper_hex, "net_tcp_read_hex", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_net_tcp_close();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_net_tcp_close", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "net_tcp_close", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_net_udp_bind();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_net_udp_bind", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "net_udp_bind", &[]).unwrap();
        }
        {
            let rt = cg.get_izel_net_udp_local_port();
            let fn_ty = rt.get_type();
            let wrapper = cg
                .module
                .add_function("wrap_net_udp_local_port", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "net_udp_local_port", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_net_udp_send_to_port();
            let fn_ty = rt.get_type();
            let wrapper = cg
                .module
                .add_function("wrap_net_udp_send_to_port", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "net_udp_send_to_port", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_net_udp_send_to();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_net_udp_send_to", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "net_udp_send_to", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_net_udp_recv();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_net_udp_recv", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "net_udp_recv", &[]).unwrap();
        }
        {
            let rt = cg.get_izel_net_udp_close();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_net_udp_close", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "net_udp_close", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_sync_atomic_new();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_sync_atomic_new", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "sync_atomic_new", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_sync_atomic_load();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_sync_atomic_load", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "sync_atomic_load", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_sync_atomic_store();
            let fn_ty = rt.get_type();
            let wrapper = cg
                .module
                .add_function("wrap_sync_atomic_store", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "sync_atomic_store", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_sync_atomic_fetch_add();
            let fn_ty = rt.get_type();
            let wrapper = cg
                .module
                .add_function("wrap_sync_atomic_fetch_add", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "sync_atomic_fetch_add", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_sync_atomic_cas();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_sync_atomic_cas", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "sync_atomic_cas", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_sync_atomic_free();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_sync_atomic_free", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "sync_atomic_free", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_sync_mutex_new();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_sync_mutex_new", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "sync_mutex_new", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_sync_mutex_get();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_sync_mutex_get", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "sync_mutex_get", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_sync_mutex_set();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_sync_mutex_set", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "sync_mutex_set", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_sync_mutex_add();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_sync_mutex_add", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "sync_mutex_add", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_sync_mutex_free();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_sync_mutex_free", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "sync_mutex_free", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_sync_chan_new();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_sync_chan_new", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "sync_chan_new", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_sync_chan_send();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_sync_chan_send", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "sync_chan_send", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_sync_chan_recv();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_sync_chan_recv", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "sync_chan_recv", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_sync_chan_free();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_sync_chan_free", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "sync_chan_free", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_thread_available_parallelism();
            let fn_ty = rt.get_type();
            let wrapper = cg
                .module
                .add_function("wrap_thread_available_parallelism", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "thread_available_parallelism", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_thread_current_id();
            let fn_ty = rt.get_type();
            let wrapper = cg
                .module
                .add_function("wrap_thread_current_id", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "thread_current_id", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_thread_yield();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_thread_yield", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "thread_yield", &[]).unwrap();
        }
        {
            let rt = cg.get_izel_thread_sleep_ms();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_thread_sleep_ms", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "thread_sleep_ms", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_thread_spawn_add();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_thread_spawn_add", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "thread_spawn_add", &[])
                .unwrap();
        }
        {
            let rt = cg.get_izel_thread_join();
            let fn_ty = rt.get_type();
            let wrapper = cg.module.add_function("wrap_thread_join", fn_ty, None);
            cg.gen_intrinsic_body(wrapper, "thread_join", &[]).unwrap();
        }
    }

    #[test]
    fn test_v0292_codegen_args_proc_intrinsics_and_debug_info() {
        let context = Context::create();
        let mut cg = Codegen::new(&context, "v0292_extra_intrinsics", "");
        cg.enable_debug_info("main.iz", ".", false);
        {
            let rt = cg.get_izel_args_count();
            let wrapper = cg
                .module
                .add_function("wrap_args_count", rt.get_type(), None);
            cg.gen_intrinsic_body(wrapper, "args_count", &[]).unwrap();
        }
        {
            let rt = cg.get_izel_args_get();
            let wrapper = cg.module.add_function("wrap_args_get", rt.get_type(), None);
            cg.gen_intrinsic_body(wrapper, "args_get", &[]).unwrap();
        }
        {
            let rt = cg.get_izel_proc_pid();
            let wrapper = cg.module.add_function("wrap_proc_pid", rt.get_type(), None);
            cg.gen_intrinsic_body(wrapper, "proc_pid", &[]).unwrap();
        }
        {
            let rt = cg.get_izel_proc_run();
            let wrapper = cg.module.add_function("wrap_proc_run", rt.get_type(), None);
            cg.gen_intrinsic_body(wrapper, "proc_run", &[]).unwrap();
            let rt_sp = cg.get_izel_proc_spawn();
            let wrapper_sp = cg
                .module
                .add_function("wrap_proc_spawn", rt_sp.get_type(), None);
            cg.gen_intrinsic_body(wrapper_sp, "proc_spawn", &[])
                .unwrap();
        }
    }

    #[test]
    fn test_v0292_jit_test_and_bench_suites_all_return_types_and_errors() {
        fn populate<'ctx>(context: &'ctx Context) -> Codegen<'ctx, 'static> {
            let cg = Codegen::new(context, "v0292_jit_suites", "");
            let add_void = |name: &str| {
                let f = cg
                    .module
                    .add_function(name, context.void_type().fn_type(&[], false), None);
                let bb = context.append_basic_block(f, "entry");
                cg.builder.position_at_end(bb);
                cg.builder.build_return(None).unwrap();
            };
            let add_int = |name: &str, bits: u32, val: u64| {
                let it = context
                    .custom_width_int_type(std::num::NonZeroU32::new(bits).unwrap())
                    .unwrap();
                let f = cg.module.add_function(name, it.fn_type(&[], false), None);
                let bb = context.append_basic_block(f, "entry");
                cg.builder.position_at_end(bb);
                cg.builder
                    .build_return(Some(&it.const_int(val, false)))
                    .unwrap();
            };
            let add_f32 = |name: &str| {
                let ft = context.f32_type();
                let f = cg.module.add_function(name, ft.fn_type(&[], false), None);
                let bb = context.append_basic_block(f, "entry");
                cg.builder.position_at_end(bb);
                cg.builder.build_return(Some(&ft.const_float(1.5))).unwrap();
            };
            let add_f64 = |name: &str| {
                let ft = context.f64_type();
                let f = cg.module.add_function(name, ft.fn_type(&[], false), None);
                let bb = context.append_basic_block(f, "entry");
                cg.builder.position_at_end(bb);
                cg.builder.build_return(Some(&ft.const_float(2.5))).unwrap();
            };
            let add_f16 = |name: &str| {
                let ft = context.f16_type();
                let f = cg.module.add_function(name, ft.fn_type(&[], false), None);
                let bb = context.append_basic_block(f, "entry");
                cg.builder.position_at_end(bb);
                cg.builder.build_return(Some(&ft.const_float(0.0))).unwrap();
            };
            let add_ptr = |name: &str| {
                let pt = context.ptr_type(inkwell::AddressSpace::default());
                let f = cg.module.add_function(name, pt.fn_type(&[], false), None);
                let bb = context.append_basic_block(f, "entry");
                cg.builder.position_at_end(bb);
                cg.builder.build_return(Some(&pt.const_null())).unwrap();
            };

            add_void("_iz_t_void");
            add_int("t_bool_ok", 1, 1);
            add_int("t_bool_fail", 1, 0);
            add_int("t_i8", 8, 0);
            add_int("t_i16", 16, 0);
            add_int("t_i32", 32, 0);
            add_int("t_i64", 64, 0);
            add_int("t_i128", 128, 0);
            add_int("t_i24", 24, 0);
            add_f32("t_f32");
            add_f64("t_f64");
            add_f16("t_f16");
            add_ptr("t_ptr");

            let f_param = cg.module.add_function(
                "t_param",
                context
                    .i32_type()
                    .fn_type(&[context.i32_type().into()], false),
                None,
            );
            let bb_p = context.append_basic_block(f_param, "entry");
            cg.builder.position_at_end(bb_p);
            cg.builder
                .build_return(Some(&context.i32_type().const_int(0, false)))
                .unwrap();

            let _ = cg.get_izel_proc_pid();
            cg
        }

        let names: Vec<String> = [
            "t_void",
            "t_bool_ok",
            "t_bool_fail",
            "t_i8",
            "t_i16",
            "t_i32",
            "t_i64",
            "t_i128",
            "t_i24",
            "t_f32",
            "t_f64",
            "t_f16",
            "t_ptr",
            "t_param",
            "izel_proc_pid",
            "t_missing_sym",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let ctx1 = Context::create();
        let cg1 = populate(&ctx1);
        let test_outcomes = cg1
            .run_jit_test_suite(&names, inkwell::OptimizationLevel::None, false)
            .unwrap();
        assert_eq!(test_outcomes.len(), names.len());
        assert!(test_outcomes[0].passed);
        assert!(test_outcomes[1].passed);
        assert!(!test_outcomes[2].passed);
        assert!(test_outcomes[3].passed);
        assert!(test_outcomes[4].passed);
        assert!(test_outcomes[5].passed);
        assert!(test_outcomes[6].passed);
        assert!(test_outcomes[7].passed);
        assert!(!test_outcomes[8].passed);
        assert!(!test_outcomes[9].passed);
        assert!(!test_outcomes[13].passed);
        assert!(!test_outcomes[14].passed);
        assert!(!test_outcomes[15].passed);

        let ctx2 = Context::create();
        let cg2 = populate(&ctx2);
        let bench_outcomes = cg2
            .run_jit_bench_suite(&names, 1, 3, inkwell::OptimizationLevel::None, false)
            .unwrap();
        assert_eq!(bench_outcomes.len(), names.len());
        assert!(bench_outcomes[0].error.is_none());
        assert!(bench_outcomes[5].error.is_none());
        assert!(bench_outcomes[9].error.is_none());
        assert!(bench_outcomes[10].error.is_none());
        assert!(bench_outcomes[11].error.is_some());
        assert!(bench_outcomes[12].error.is_some());
        assert!(bench_outcomes[13].error.is_some());
        assert!(bench_outcomes[14].error.is_some());
        assert!(bench_outcomes[15].error.is_some());
    }

    #[test]
    fn test_v0292_compile_forge_with_debug_info_enabled() {
        let context = Context::create();
        let src = "forge add_dbg(a: i32, b: i32) -> i32 { give a + b }\n";
        let mut cg = Codegen::new(&context, "v0292_dbg_forge", src);
        cg.enable_debug_info("dbg_test.iz", ".", false);

        let mut mir = izel_mir::MirBody::new();
        mir.arg_count = 2;
        mir.locals.push(izel_mir::LocalData {
            name: "a".into(),
            ty: Type::Prim(PrimType::I32),
        });
        mir.locals.push(izel_mir::LocalData {
            name: "b".into(),
            ty: Type::Prim(PrimType::I32),
        });
        mir.locals.push(izel_mir::LocalData {
            name: "sum".into(),
            ty: Type::Prim(PrimType::I32),
        });
        let e = mir.entry;
        mir.blocks[e]
            .instructions
            .push(izel_mir::Instruction::Assign(
                izel_mir::Local(2),
                izel_mir::Rvalue::Binary(
                    izel_mir::BinOp::Add,
                    izel_mir::Operand::Copy(izel_mir::Local(0)),
                    izel_mir::Operand::Copy(izel_mir::Local(1)),
                ),
            ));
        mir.blocks[e].terminator = Some(izel_mir::Terminator::Return(Some(
            izel_mir::Operand::Copy(izel_mir::Local(2)),
        )));

        let def_id = izel_resolve::DefId(700);
        let forge = izel_hir::HirForge {
            name: "add_dbg".into(),
            name_span: izel_span::Span::dummy(),
            def_id,
            params: vec![
                izel_hir::HirParam {
                    name: "a".into(),
                    def_id: izel_resolve::DefId(701),
                    ty: Type::Prim(PrimType::I32),
                    default_value: None,
                    is_variadic: false,
                    span: izel_span::Span::dummy(),
                },
                izel_hir::HirParam {
                    name: "b".into(),
                    def_id: izel_resolve::DefId(702),
                    ty: Type::Prim(PrimType::I32),
                    default_value: None,
                    is_variadic: false,
                    span: izel_span::Span::dummy(),
                },
            ],
            ret_type: Type::Prim(PrimType::I32),
            attributes: vec![],
            body: None,
            requires: vec![],
            ensures: vec![],
            span: izel_span::Span::dummy(),
        };
        let hir_mod = izel_hir::HirModule {
            items: vec![izel_hir::HirItem::Forge(Box::new(forge))],
        };
        let mut mir_map = std::collections::HashMap::new();
        mir_map.insert(def_id, mir);
        cg.gen_module(&hir_mod, &mir_map).unwrap();
    }

    #[test]
    fn test_v0292_run_jit_all_return_widths_and_zone_depth() {
        // Test run_jit with void, i1, i8, i16, i32, i64, i128 return types
        for width in [0u32, 1, 8, 16, 32, 64, 128] {
            let ctx = Context::create();
            let cg = Codegen::new(&ctx, "v0292_jit_ret", "");
            let f = if width == 0 {
                cg.module
                    .add_function("_iz_main", ctx.void_type().fn_type(&[], false), None)
            } else {
                let it = ctx
                    .custom_width_int_type(std::num::NonZeroU32::new(width).unwrap())
                    .unwrap();
                cg.module
                    .add_function("_iz_main", it.fn_type(&[], false), None)
            };
            let bb = ctx.append_basic_block(f, "entry");
            cg.builder.position_at_end(bb);
            if width == 0 {
                cg.builder.build_return(None).unwrap();
            } else {
                let it = ctx
                    .custom_width_int_type(std::num::NonZeroU32::new(width).unwrap())
                    .unwrap();
                cg.builder
                    .build_return(Some(&it.const_int(0, false)))
                    .unwrap();
            }
            let code = cg.run_jit().unwrap();
            assert_eq!(code, 0);
        }

        // Test materialize_aot_zone_runtime when _iz_zone_depth is declared
        let ctx = Context::create();
        let cg = Codegen::new(&ctx, "v0292_zone_depth", "");
        let _ = cg
            .module
            .add_function("_iz_zone_depth", ctx.i32_type().fn_type(&[], false), None);
        cg.materialize_aot_zone_runtime();
        let zd = cg.module.get_function("_iz_zone_depth").unwrap();
        assert!(zd.count_basic_blocks() > 0);
    }

    #[test]
    fn test_v0292_mir_codegen_phi_coercions_unsigned_float_and_errors() {
        let ctx = Context::create();
        let cg = Codegen::new(&ctx, "v0292_mir_cg", "");

        // 1. Phi across two predecessor blocks + Assert with non-i1 int + unsigned/float binary
        let mut body = izel_mir::MirBody::new();
        body.arg_count = 1;
        body.locals.push(izel_mir::LocalData {
            name: "cond".into(),
            ty: Type::Prim(PrimType::I32),
        });
        body.locals.push(izel_mir::LocalData {
            name: "v1".into(),
            ty: Type::Prim(PrimType::I32),
        });
        body.locals.push(izel_mir::LocalData {
            name: "v2".into(),
            ty: Type::Prim(PrimType::I32),
        });
        body.locals.push(izel_mir::LocalData {
            name: "phi_out".into(),
            ty: Type::Prim(PrimType::I32),
        });
        body.locals.push(izel_mir::LocalData {
            name: "u32_v".into(),
            ty: Type::Prim(PrimType::U32),
        });
        body.locals.push(izel_mir::LocalData {
            name: "f64_v".into(),
            ty: Type::Prim(PrimType::F64),
        });
        body.locals.push(izel_mir::LocalData {
            name: "fsum1".into(),
            ty: Type::Prim(PrimType::F64),
        });
        body.locals.push(izel_mir::LocalData {
            name: "fsum2".into(),
            ty: Type::Prim(PrimType::F64),
        });
        body.locals.push(izel_mir::LocalData {
            name: "i128_v".into(),
            ty: Type::Prim(PrimType::I128),
        });
        body.locals.push(izel_mir::LocalData {
            name: "u128_v".into(),
            ty: Type::Prim(PrimType::U128),
        });
        body.locals.push(izel_mir::LocalData {
            name: "i16_v".into(),
            ty: Type::Prim(PrimType::I16),
        });
        body.locals.push(izel_mir::LocalData {
            name: "f32_v".into(),
            ty: Type::Prim(PrimType::F32),
        });
        body.locals.push(izel_mir::LocalData {
            name: "obj_ptr".into(),
            ty: Type::Pointer(
                Box::new(Type::Prim(PrimType::I8)),
                false,
                izel_typeck::type_system::Lifetime::Static,
            ),
        });

        let e = body.entry;
        let b1 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b2 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let merge = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        body.blocks
            .add_edge(e, b1, izel_mir::ControlFlow::Conditional(true));
        body.blocks
            .add_edge(e, b2, izel_mir::ControlFlow::Conditional(false));
        body.blocks
            .add_edge(b1, merge, izel_mir::ControlFlow::Unconditional);
        body.blocks
            .add_edge(b2, merge, izel_mir::ControlFlow::Unconditional);

        body.blocks[e].instructions.extend([
            izel_mir::Instruction::Assert(izel_mir::Operand::Copy(izel_mir::Local(0)), "nz".into()),
            izel_mir::Instruction::Assign(
                izel_mir::Local(4),
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(5))),
            ),
            izel_mir::Instruction::Assign(
                izel_mir::Local(5),
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Float(2.0))),
            ),
            // u32 + f64 (lhs unsigned int -> float) and f64 + u32 (rhs unsigned int -> float)
            izel_mir::Instruction::Assign(
                izel_mir::Local(6),
                izel_mir::Rvalue::Binary(
                    izel_mir::BinOp::Add,
                    izel_mir::Operand::Copy(izel_mir::Local(4)),
                    izel_mir::Operand::Copy(izel_mir::Local(5)),
                ),
            ),
            izel_mir::Instruction::Assign(
                izel_mir::Local(7),
                izel_mir::Rvalue::Binary(
                    izel_mir::BinOp::Add,
                    izel_mir::Operand::Copy(izel_mir::Local(5)),
                    izel_mir::Operand::Copy(izel_mir::Local(4)),
                ),
            ),
            // Shape field set/get with i128, u32, f32, i16, u128, f64
            izel_mir::Instruction::Call(
                Some(izel_mir::Local(12)),
                "__izel_shape_alloc".into(),
                vec![izel_mir::Operand::Constant(izel_mir::Constant::Int(8))],
            ),
            izel_mir::Instruction::Call(
                None,
                "__izel_shape_set".into(),
                vec![
                    izel_mir::Operand::Copy(izel_mir::Local(12)),
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(0)),
                    izel_mir::Operand::Copy(izel_mir::Local(8)), // i128 (bw > 64)
                ],
            ),
            izel_mir::Instruction::Call(
                None,
                "__izel_shape_set".into(),
                vec![
                    izel_mir::Operand::Copy(izel_mir::Local(12)),
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(1)),
                    izel_mir::Operand::Copy(izel_mir::Local(4)), // u32 (unsigned)
                ],
            ),
            izel_mir::Instruction::Call(
                None,
                "__izel_shape_set".into(),
                vec![
                    izel_mir::Operand::Copy(izel_mir::Local(12)),
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(2)),
                    izel_mir::Operand::Copy(izel_mir::Local(11)), // f32
                ],
            ),
            izel_mir::Instruction::Call(
                Some(izel_mir::Local(10)), // i16 (bw < 64)
                "__izel_shape_get".into(),
                vec![
                    izel_mir::Operand::Copy(izel_mir::Local(12)),
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(0)),
                ],
            ),
            izel_mir::Instruction::Call(
                Some(izel_mir::Local(9)), // u128 (bw > 64 unsigned zext)
                "__izel_shape_get".into(),
                vec![
                    izel_mir::Operand::Copy(izel_mir::Local(12)),
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(1)),
                ],
            ),
            izel_mir::Instruction::Call(
                Some(izel_mir::Local(8)), // i128 (bw > 64 signed sext)
                "__izel_shape_get".into(),
                vec![
                    izel_mir::Operand::Copy(izel_mir::Local(12)),
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(1)),
                ],
            ),
            izel_mir::Instruction::Call(
                Some(izel_mir::Local(11)), // f32
                "__izel_shape_get".into(),
                vec![
                    izel_mir::Operand::Copy(izel_mir::Local(12)),
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(2)),
                ],
            ),
            izel_mir::Instruction::Call(
                Some(izel_mir::Local(5)), // f64
                "__izel_shape_get".into(),
                vec![
                    izel_mir::Operand::Copy(izel_mir::Local(12)),
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(2)),
                ],
            ),
        ]);
        body.blocks[e].terminator = Some(izel_mir::Terminator::SwitchInt(
            izel_mir::Operand::Copy(izel_mir::Local(0)),
            vec![(1, b1)],
            b2,
        ));
        body.blocks[b1]
            .instructions
            .push(izel_mir::Instruction::Assign(
                izel_mir::Local(1),
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(10))),
            ));
        body.blocks[b1].terminator = Some(izel_mir::Terminator::Goto(merge));
        body.blocks[b2]
            .instructions
            .push(izel_mir::Instruction::Assign(
                izel_mir::Local(2),
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(20))),
            ));
        body.blocks[b2].terminator = Some(izel_mir::Terminator::Goto(merge));
        body.blocks[merge]
            .instructions
            .push(izel_mir::Instruction::Phi(
                izel_mir::Local(3),
                vec![(b1, izel_mir::Local(1)), (b2, izel_mir::Local(2))],
            ));
        body.blocks[merge].terminator = Some(izel_mir::Terminator::Return(Some(
            izel_mir::Operand::Copy(izel_mir::Local(3)),
        )));

        let fn_ty = ctx.i32_type().fn_type(&[ctx.i32_type().into()], false);
        let llvm_fn = cg.module.add_function("v0292_phi_fn", fn_ty, None);
        let mut mcg = MirCodegen::new(&ctx, &cg.module, &cg.builder);
        mcg.gen_mir_body(llvm_fn, &body).unwrap();

        // 2. Error branch: Call to "<anon>"
        let mut err_call = izel_mir::MirBody::new();
        err_call.blocks[err_call.entry]
            .instructions
            .push(izel_mir::Instruction::Call(None, "<anon>".into(), vec![]));
        err_call.blocks[err_call.entry].terminator = Some(izel_mir::Terminator::Return(None));
        let f_err1 = cg
            .module
            .add_function("err_anon", ctx.void_type().fn_type(&[], false), None);
        let mut mcg1 = MirCodegen::new(&ctx, &cg.module, &cg.builder);
        assert!(mcg1.gen_mir_body(f_err1, &err_call).is_err());

        // 3. Error branch: Assert on non-integer (float)
        let mut err_assert = izel_mir::MirBody::new();
        err_assert.blocks[err_assert.entry]
            .instructions
            .push(izel_mir::Instruction::Assert(
                izel_mir::Operand::Constant(izel_mir::Constant::Float(1.0)),
                "bad".into(),
            ));
        err_assert.blocks[err_assert.entry].terminator = Some(izel_mir::Terminator::Return(None));
        let f_err2 =
            cg.module
                .add_function("err_assert", ctx.void_type().fn_type(&[], false), None);
        let mut mcg2 = MirCodegen::new(&ctx, &cg.module, &cg.builder);
        assert!(mcg2.gen_mir_body(f_err2, &err_assert).is_err());
    }

    #[test]
    fn test_v0292_codegen_mixed_widths_shape_fields_unsigned_rvalue_and_signal() {
        use izel_mir::{
            BinOp, Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue, Terminator,
            UnOp,
        };
        use izel_typeck::type_system::{PrimType, Type};

        // 1. Signal-terminated process (L554-560)
        #[cfg(unix)]
        {
            let cmd = std::ffi::CString::new("kill -9 $$").unwrap();
            let code = izel_proc_run(cmd.as_ptr());
            assert!(code == 137 || code == -1);
        }

        // 2. MIR covering mixed-width binary ops, is_unsigned_rvalue, and __izel_shape_new/get
        let ctx = Context::create();
        let cg = Codegen::new(&ctx, "v0292_widths_and_shapes", "");
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "_0".into(),
            ty: Type::Prim(PrimType::I64),
        }); // 0
        body.locals.push(LocalData {
            name: "u8v".into(),
            ty: Type::Prim(PrimType::U8),
        }); // 1
        body.locals.push(LocalData {
            name: "i32v".into(),
            ty: Type::Prim(PrimType::I32),
        }); // 2
        body.locals.push(LocalData {
            name: "i64v".into(),
            ty: Type::Prim(PrimType::I64),
        }); // 3
        body.locals.push(LocalData {
            name: "i128v".into(),
            ty: Type::Prim(PrimType::I128),
        }); // 4
        body.locals.push(LocalData {
            name: "f32v".into(),
            ty: Type::Prim(PrimType::F32),
        }); // 5
        body.locals.push(LocalData {
            name: "f64v".into(),
            ty: Type::Prim(PrimType::F64),
        }); // 6
        body.locals.push(LocalData {
            name: "ptrv".into(),
            ty: Type::Prim(PrimType::Str),
        }); // 7
        body.locals.push(LocalData {
            name: "shp".into(),
            ty: Type::Prim(PrimType::I64),
        }); // 8
        body.locals.push(LocalData {
            name: "out_f32".into(),
            ty: Type::Prim(PrimType::F32),
        }); // 9
        body.locals.push(LocalData {
            name: "out_f64".into(),
            ty: Type::Prim(PrimType::F64),
        }); // 10
        body.locals.push(LocalData {
            name: "out_ptr".into(),
            ty: Type::Prim(PrimType::Str),
        }); // 11
        body.locals.push(LocalData {
            name: "ref_dst".into(),
            ty: Type::Prim(PrimType::I64),
        }); // 12

        let e = body.entry;
        body.blocks[e].instructions.extend([
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(5)))),
            Instruction::Assign(Local(2), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
            Instruction::Assign(Local(3), Rvalue::Use(Operand::Constant(Constant::Int(11)))),
            Instruction::Assign(Local(4), Rvalue::Use(Operand::Constant(Constant::Int(13)))),
            Instruction::Assign(
                Local(5),
                Rvalue::Use(Operand::Constant(Constant::Float(1.5))),
            ),
            Instruction::Assign(
                Local(6),
                Rvalue::Use(Operand::Constant(Constant::Float(2.5))),
            ),
            Instruction::Assign(
                Local(7),
                Rvalue::Use(Operand::Constant(Constant::Str("hi".into()))),
            ),
            // Mixed-width binary ops (lbw < rbw unsigned & signed, rbw < lbw unsigned & signed)
            Instruction::Assign(
                Local(0),
                Rvalue::Binary(BinOp::Add, Operand::Copy(Local(1)), Operand::Copy(Local(3))),
            ),
            Instruction::Assign(
                Local(0),
                Rvalue::Binary(BinOp::Add, Operand::Copy(Local(2)), Operand::Copy(Local(3))),
            ),
            Instruction::Assign(
                Local(0),
                Rvalue::Binary(BinOp::Add, Operand::Copy(Local(3)), Operand::Copy(Local(1))),
            ),
            Instruction::Assign(
                Local(0),
                Rvalue::Binary(BinOp::Add, Operand::Copy(Local(3)), Operand::Copy(Local(2))),
            ),
            // is_unsigned_rvalue: Binary, Unary, Ref assigned to wider i64
            Instruction::Assign(
                Local(0),
                Rvalue::Binary(BinOp::Add, Operand::Copy(Local(1)), Operand::Copy(Local(1))),
            ),
            Instruction::Assign(Local(0), Rvalue::Unary(UnOp::Neg, Operand::Copy(Local(1)))),
            Instruction::Assign(Local(12), Rvalue::Ref(Local(1), false)),
            // __izel_shape_new with i128 (bw>64), u8 (unsigned), i32 (signed), f32, f64, ptr
            Instruction::Call(
                Some(Local(8)),
                "__izel_shape_new".into(),
                vec![
                    Operand::Copy(Local(4)),
                    Operand::Copy(Local(1)),
                    Operand::Copy(Local(2)),
                    Operand::Copy(Local(5)),
                    Operand::Copy(Local(6)),
                    Operand::Copy(Local(7)),
                ],
            ),
            // __izel_shape_get for f32, f64, ptr
            Instruction::Call(
                Some(Local(9)),
                "__izel_shape_get".into(),
                vec![Operand::Copy(Local(8)), Operand::Constant(Constant::Int(3))],
            ),
            Instruction::Call(
                Some(Local(10)),
                "__izel_shape_get".into(),
                vec![Operand::Copy(Local(8)), Operand::Constant(Constant::Int(4))],
            ),
            Instruction::Call(
                Some(Local(11)),
                "__izel_shape_get".into(),
                vec![Operand::Copy(Local(8)), Operand::Constant(Constant::Int(5))],
            ),
        ]);
        body.blocks[e].terminator = Some(Terminator::Return(Some(Operand::Copy(Local(0)))));

        let fn_ty = ctx.i64_type().fn_type(&[], false);
        let llvm_fn = cg.module.add_function("v0292_mix", fn_ty, None);
        let mut mcg = MirCodegen::new(&ctx, &cg.module, &cg.builder);
        mcg.gen_mir_body(llvm_fn, &body).unwrap();
    }

    #[test]
    fn test_v0292_codegen_jit_global_mappings_env_fallback_shape_floats_and_binop_coercions() {
        use std::ffi::CString;

        // 1. izel_env_get / izel_env_has fallback to real std::env::var_os (L598-632)
        let path_c = CString::new("PATH").unwrap();
        assert_eq!(izel_env_has(path_c.as_ptr()), 1);
        let p_ptr = izel_env_get(path_c.as_ptr());
        assert!(!p_ptr.is_null());
        let missing_c = CString::new("IZEL_V0292_DEFINITELY_UNSET_ENV_VAR_9999").unwrap();
        assert_eq!(izel_env_has(missing_c.as_ptr()), 0);
        let m_ptr = izel_env_get(missing_c.as_ptr());
        assert!(!m_ptr.is_null());

        // 2. Declare all runtime C shims in one module + trivial main(), then call run_jit(0)
        //    to execute all add_global_mapping branches (L6282-6512)!
        {
            let ctx = Context::create();
            let cg = Codegen::new(&ctx, "v0292_all_jit_maps", "");
            let void_fn = ctx.void_type().fn_type(&[], false);
            for name in [
                "izel_io_read_stdin",
                "izel_io_read_file",
                "izel_io_write_file",
                "izel_io_append_file",
                "izel_io_remove_file",
                "izel_io_file_exists",
                "izel_io_list_dir",
                "izel_io_list_dir_structured",
                "izel_io_read_file_bytes_hex",
                "izel_io_write_file_bytes_hex",
                "izel_io_read_stdin_int",
                "izel_io_read_stdin_float",
                "izel_io_last_status",
                "izel_io_set_last_status",
                "izel_io_last_error_kind",
                "izel_args_count",
                "izel_args_get",
                "izel_proc_run",
                "izel_proc_spawn",
                "izel_env_get",
                "izel_env_has",
                "izel_env_set",
                "izel_env_unset",
                "izel_env_cwd",
                "izel_env_temp_dir",
                "izel_time_now_secs",
                "izel_time_mono_ms",
                "izel_time_mono_us",
                "izel_time_sleep_ms",
                "izel_rand_seed",
                "izel_rand_next",
                "izel_fs_mkdir_all",
                "izel_fs_remove_dir_all",
                "izel_fs_rename",
                "izel_fs_copy",
                "izel_fs_file_size",
                "izel_fs_is_dir",
                "izel_fs_is_file",
                "izel_fs_mtime_secs",
                "izel_fs_temp_dir",
                "izel_net_tcp_listen",
                "izel_net_tcp_local_port",
                "izel_net_tcp_accept",
                "izel_net_tcp_connect_port",
                "izel_net_udp_send_to_port",
                "izel_net_tcp_connect",
                "izel_net_tcp_write",
                "izel_net_tcp_write_bytes",
                "izel_net_tcp_read",
                "izel_net_tcp_read_hex",
                "izel_net_tcp_close",
                "izel_net_udp_bind",
                "izel_net_udp_local_port",
                "izel_net_udp_send_to",
                "izel_net_udp_recv",
                "izel_net_udp_close",
                "izel_sync_atomic_new",
                "izel_sync_atomic_load",
                "izel_sync_atomic_store",
                "izel_sync_atomic_fetch_add",
                "izel_sync_atomic_cas",
                "izel_sync_atomic_free",
                "izel_sync_mutex_new",
                "izel_sync_mutex_get",
                "izel_sync_mutex_set",
                "izel_sync_mutex_add",
                "izel_sync_mutex_free",
                "izel_sync_chan_new",
                "izel_sync_chan_send",
                "izel_sync_chan_recv",
                "izel_sync_chan_free",
                "izel_thread_available_parallelism",
                "izel_thread_current_id",
                "izel_thread_yield",
                "izel_thread_sleep_ms",
                "izel_thread_spawn_add",
                "izel_thread_join",
            ] {
                cg.module.add_function(name, void_fn, None);
            }
            let main_fn = cg
                .module
                .add_function("main", ctx.i32_type().fn_type(&[], false), None);
            let bb = ctx.append_basic_block(main_fn, "entry");
            cg.builder.position_at_end(bb);
            cg.builder
                .build_return(Some(&ctx.i32_type().const_int(0, false)))
                .unwrap();
            let _ = cg.run_jit();
        }

        // 3. Shape field packing (>64-bit i128, bool/u32 zext, i32 sext, f32 bitcast+zext, f64 bitcast)
        //    AND shape field unpacking into f32 & f64 locals (L1343-1370, L1460-1472)
        {
            let ctx = Context::create();
            let cg = Codegen::new(&ctx, "v0292_shape_pack_unpack", "");
            let mut body = izel_mir::MirBody::new();
            body.locals.push(izel_mir::LocalData {
                name: "i128_v".into(),
                ty: Type::Prim(PrimType::I128),
            }); // 0
            body.locals.push(izel_mir::LocalData {
                name: "u32_v".into(),
                ty: Type::Prim(PrimType::U32),
            }); // 1
            body.locals.push(izel_mir::LocalData {
                name: "i32_v".into(),
                ty: Type::Prim(PrimType::I32),
            }); // 2
            body.locals.push(izel_mir::LocalData {
                name: "f32_v".into(),
                ty: Type::Prim(PrimType::F32),
            }); // 3
            body.locals.push(izel_mir::LocalData {
                name: "f64_v".into(),
                ty: Type::Prim(PrimType::F64),
            }); // 4
            body.locals.push(izel_mir::LocalData {
                name: "obj".into(),
                ty: Type::Prim(PrimType::I64),
            }); // 5
            body.locals.push(izel_mir::LocalData {
                name: "out_f32".into(),
                ty: Type::Prim(PrimType::F32),
            }); // 6
            body.locals.push(izel_mir::LocalData {
                name: "out_f64".into(),
                ty: Type::Prim(PrimType::F64),
            }); // 7
            let e = body.entry;
            body.blocks[e].instructions.extend([
                izel_mir::Instruction::Assign(
                    izel_mir::Local(0),
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(12))),
                ),
                izel_mir::Instruction::Assign(
                    izel_mir::Local(1),
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(34))),
                ),
                izel_mir::Instruction::Assign(
                    izel_mir::Local(2),
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(-5))),
                ),
                izel_mir::Instruction::Assign(
                    izel_mir::Local(3),
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Float(
                        1.5,
                    ))),
                ),
                izel_mir::Instruction::Assign(
                    izel_mir::Local(4),
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Float(
                        2.5,
                    ))),
                ),
                izel_mir::Instruction::Call(
                    Some(izel_mir::Local(5)),
                    "__izel_shape_ctor_PackDemo".into(),
                    vec![
                        izel_mir::Operand::Copy(izel_mir::Local(0)),
                        izel_mir::Operand::Copy(izel_mir::Local(1)),
                        izel_mir::Operand::Copy(izel_mir::Local(2)),
                        izel_mir::Operand::Copy(izel_mir::Local(3)),
                        izel_mir::Operand::Copy(izel_mir::Local(4)),
                    ],
                ),
                izel_mir::Instruction::Call(
                    Some(izel_mir::Local(6)),
                    "__izel_field_get_3".into(),
                    vec![izel_mir::Operand::Copy(izel_mir::Local(5))],
                ),
                izel_mir::Instruction::Call(
                    Some(izel_mir::Local(7)),
                    "__izel_field_get_4".into(),
                    vec![izel_mir::Operand::Copy(izel_mir::Local(5))],
                ),
            ]);
            body.blocks[e].terminator = Some(izel_mir::Terminator::Return(None));
            let f = cg
                .module
                .add_function("pack_demo", ctx.void_type().fn_type(&[], false), None);
            let mut mir_cg = MirCodegen::new(&ctx, &cg.module, &cg.builder);
            mir_cg.gen_mir_body(f, &body).unwrap();
        }

        // 4. Binary op coercions: lbw < rbw & rbw < lbw (signed & unsigned), and PointerValue LHS/RHS (L2042-2081)
        {
            let ctx = Context::create();
            let cg = Codegen::new(&ctx, "v0292_binop_coercions", "");
            let mut body = izel_mir::MirBody::new();
            body.locals.push(izel_mir::LocalData {
                name: "s32".into(),
                ty: Type::Prim(PrimType::I32),
            }); // 0
            body.locals.push(izel_mir::LocalData {
                name: "s64".into(),
                ty: Type::Prim(PrimType::I64),
            }); // 1
            body.locals.push(izel_mir::LocalData {
                name: "u32".into(),
                ty: Type::Prim(PrimType::U32),
            }); // 2
            body.locals.push(izel_mir::LocalData {
                name: "u64".into(),
                ty: Type::Prim(PrimType::U64),
            }); // 3
            body.locals.push(izel_mir::LocalData {
                name: "r1".into(),
                ty: Type::Prim(PrimType::I64),
            }); // 4
            body.locals.push(izel_mir::LocalData {
                name: "r2".into(),
                ty: Type::Prim(PrimType::I64),
            }); // 5
            body.locals.push(izel_mir::LocalData {
                name: "r3".into(),
                ty: Type::Prim(PrimType::U64),
            }); // 6
            body.locals.push(izel_mir::LocalData {
                name: "r4".into(),
                ty: Type::Prim(PrimType::U64),
            }); // 7
            body.locals.push(izel_mir::LocalData {
                name: "p1".into(),
                ty: Type::Prim(PrimType::Str),
            }); // 8
            body.locals.push(izel_mir::LocalData {
                name: "p2".into(),
                ty: Type::Prim(PrimType::Str),
            }); // 9
            body.locals.push(izel_mir::LocalData {
                name: "peq".into(),
                ty: Type::Prim(PrimType::Bool),
            }); // 10
            let e = body.entry;
            body.blocks[e].instructions.extend([
                izel_mir::Instruction::Assign(
                    izel_mir::Local(0),
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(1))),
                ),
                izel_mir::Instruction::Assign(
                    izel_mir::Local(1),
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(2))),
                ),
                izel_mir::Instruction::Assign(
                    izel_mir::Local(2),
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(3))),
                ),
                izel_mir::Instruction::Assign(
                    izel_mir::Local(3),
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(4))),
                ),
                // lbw < rbw signed & unsigned
                izel_mir::Instruction::Assign(
                    izel_mir::Local(4),
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Add,
                        izel_mir::Operand::Copy(izel_mir::Local(0)),
                        izel_mir::Operand::Copy(izel_mir::Local(1)),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    izel_mir::Local(6),
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Add,
                        izel_mir::Operand::Copy(izel_mir::Local(2)),
                        izel_mir::Operand::Copy(izel_mir::Local(3)),
                    ),
                ),
                // rbw < lbw signed & unsigned
                izel_mir::Instruction::Assign(
                    izel_mir::Local(5),
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Add,
                        izel_mir::Operand::Copy(izel_mir::Local(1)),
                        izel_mir::Operand::Copy(izel_mir::Local(0)),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    izel_mir::Local(7),
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Add,
                        izel_mir::Operand::Copy(izel_mir::Local(3)),
                        izel_mir::Operand::Copy(izel_mir::Local(2)),
                    ),
                ),
                // PointerValue LHS & RHS
                izel_mir::Instruction::Assign(
                    izel_mir::Local(8),
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Str(
                        "a".into(),
                    ))),
                ),
                izel_mir::Instruction::Assign(
                    izel_mir::Local(9),
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Str(
                        "b".into(),
                    ))),
                ),
                izel_mir::Instruction::Assign(
                    izel_mir::Local(10),
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Eq,
                        izel_mir::Operand::Copy(izel_mir::Local(8)),
                        izel_mir::Operand::Copy(izel_mir::Local(9)),
                    ),
                ),
            ]);
            body.blocks[e].terminator = Some(izel_mir::Terminator::Return(None));
            let f = cg.module.add_function(
                "binop_coercions",
                ctx.void_type().fn_type(&[], false),
                None,
            );
            let mut mir_cg = MirCodegen::new(&ctx, &cg.module, &cg.builder);
            mir_cg.gen_mir_body(f, &body).unwrap();
        }
    }

    #[test]
    fn test_v0292_codegen_shape_fields_call_coercions_and_rt_edges() {
        fn add_loc(body: &mut izel_mir::MirBody, name: &str, ty: Type) -> izel_mir::Local {
            let idx = body.locals.len();
            body.locals.push(izel_mir::LocalData {
                name: name.into(),
                ty,
            });
            izel_mir::Local(idx)
        }

        // 1. Runtime FFI edge paths (L717, L733, L890)
        assert_eq!(izel_time_sleep_ms(1), 0);
        RT_RAND_STATE.store(0, std::sync::atomic::Ordering::SeqCst);
        let _ = izel_rand_next();
        assert_eq!(izel_rt_shape_alloc(70_000), 0);

        let ctx = Context::create();
        let cg = Codegen::new(&ctx, "w16_mod", "");

        let i16_ty = ctx.i16_type();
        let i64_ty = ctx.i64_type();
        let f64_ty = ctx.f64_type();
        let ptr_ty = ctx.ptr_type(inkwell::AddressSpace::default());
        cg.module.add_function(
            "_iz_callee_i",
            i64_ty.fn_type(&[i64_ty.into(), i16_ty.into()], false),
            None,
        );
        cg.module
            .add_function("_iz_callee_p", ptr_ty.fn_type(&[], false), None);
        cg.module
            .add_function("_iz_callee_f", f64_ty.fn_type(&[], false), None);

        // 2. Shape constructor + field getters + call arg/return coercions + empty Phi + Ref + f32->f64 assign
        {
            let mut body = izel_mir::MirBody::new();
            let l_h32 = add_loc(&mut body, "h32", Type::Prim(PrimType::I32));
            let l_i128 = add_loc(&mut body, "i128v", Type::Prim(PrimType::I128));
            let l_u8 = add_loc(&mut body, "u8v", Type::Prim(PrimType::U8));
            let l_i8 = add_loc(&mut body, "i8v", Type::Prim(PrimType::I8));
            let l_f32 = add_loc(&mut body, "f32v", Type::Prim(PrimType::F32));
            let l_f64 = add_loc(&mut body, "f64v", Type::Prim(PrimType::F64));
            let l_u128 = add_loc(&mut body, "u128v", Type::Prim(PrimType::U128));
            let l_i64 = add_loc(&mut body, "i64v", Type::Prim(PrimType::I64));
            let l_str = add_loc(&mut body, "strv", Type::Prim(PrimType::Str));
            let l_ref = add_loc(&mut body, "refv", Type::Prim(PrimType::I32));
            let l_phi = add_loc(&mut body, "phiv", Type::Prim(PrimType::I32));

            let e = body.entry;
            body.blocks[e].instructions.extend([
                // f32 -> f64 assign coercion (L1285)
                izel_mir::Instruction::Assign(
                    l_f32,
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Float(
                        1.5,
                    ))),
                ),
                izel_mir::Instruction::Assign(
                    l_f64,
                    izel_mir::Rvalue::Use(izel_mir::Operand::Copy(l_f32)),
                ),
                // Ref rvalue (L1244)
                izel_mir::Instruction::Assign(l_ref, izel_mir::Rvalue::Ref(l_h32, false)),
                // Shape ctor into i32 handle (L1330) with i128 (L1343), u8 (L1349), i8 (L1353), f32 (L1362), f64 (L1372)
                izel_mir::Instruction::Call(
                    Some(l_h32),
                    "MyShape".to_string(),
                    vec![
                        izel_mir::Operand::Copy(l_i128),
                        izel_mir::Operand::Copy(l_u8),
                        izel_mir::Operand::Copy(l_i8),
                        izel_mir::Operand::Copy(l_f32),
                        izel_mir::Operand::Copy(l_f64),
                    ],
                ),
                // Shape field gets into i32 (L1439), u128 (L1452), i128 (L1454), f32 (L1461), f64 (L1469)
                izel_mir::Instruction::Call(
                    Some(l_h32),
                    "fld".to_string(),
                    vec![izel_mir::Operand::Copy(l_str)],
                ),
                izel_mir::Instruction::Call(
                    Some(l_u128),
                    "fld".to_string(),
                    vec![izel_mir::Operand::Copy(l_str)],
                ),
                izel_mir::Instruction::Call(
                    Some(l_i128),
                    "fld".to_string(),
                    vec![izel_mir::Operand::Copy(l_str)],
                ),
                izel_mir::Instruction::Call(
                    Some(l_f32),
                    "fld".to_string(),
                    vec![izel_mir::Operand::Copy(l_str)],
                ),
                izel_mir::Instruction::Call(
                    Some(l_f64),
                    "fld".to_string(),
                    vec![izel_mir::Operand::Copy(l_str)],
                ),
                // Call arg coercions: i32->i64 (sext L1552), i64->i16 (trunc L1557), return i64->i32 (trunc L1600)
                izel_mir::Instruction::Call(
                    Some(l_h32),
                    "callee_i".to_string(),
                    vec![
                        izel_mir::Operand::Copy(l_h32),
                        izel_mir::Operand::Copy(l_i64),
                    ],
                ),
                // Call return i64->ptr (L1615)
                izel_mir::Instruction::Call(
                    Some(l_str),
                    "callee_i".to_string(),
                    vec![
                        izel_mir::Operand::Copy(l_i64),
                        izel_mir::Operand::Copy(l_i64),
                    ],
                ),
                // Call return ptr->i64 (L1608)
                izel_mir::Instruction::Call(Some(l_i64), "callee_p".to_string(), vec![]),
                // Call return f64->f32 (L1626)
                izel_mir::Instruction::Call(Some(l_f32), "callee_f".to_string(), vec![]),
                // Empty Phi (L1638)
                izel_mir::Instruction::Phi(l_phi, vec![]),
            ]);
            body.blocks[e].terminator = Some(izel_mir::Terminator::Return(None));

            let f = cg.module.add_function(
                "shape_and_coercions",
                ctx.void_type().fn_type(&[], false),
                None,
            );
            let mut mir_cg = MirCodegen::new(&ctx, &cg.module, &cg.builder);
            mir_cg.known_shapes.insert("MyShape".to_string());
            mir_cg.shape_field_indices.insert("fld".to_string(), 0);
            mir_cg.gen_mir_body(f, &body).unwrap();
        }

        // 3. Return coercions: i32->i64 (sext L1787), u32->u64 (zext L1783), f32->f64 (fext L1805)
        {
            let mut b1 = izel_mir::MirBody::new();
            let l0 = add_loc(&mut b1, "v", Type::Prim(PrimType::I32));
            let e = b1.entry;
            b1.blocks[e].terminator = Some(izel_mir::Terminator::Return(Some(
                izel_mir::Operand::Copy(l0),
            )));
            let f1 = cg
                .module
                .add_function("ret_sext", i64_ty.fn_type(&[], false), None);
            let mut m1 = MirCodegen::new(&ctx, &cg.module, &cg.builder);
            m1.gen_mir_body(f1, &b1).unwrap();

            let mut b2 = izel_mir::MirBody::new();
            let l0 = add_loc(&mut b2, "v", Type::Prim(PrimType::U32));
            let e = b2.entry;
            b2.blocks[e].terminator = Some(izel_mir::Terminator::Return(Some(
                izel_mir::Operand::Copy(l0),
            )));
            let f2 = cg
                .module
                .add_function("ret_zext", i64_ty.fn_type(&[], false), None);
            let mut m2 = MirCodegen::new(&ctx, &cg.module, &cg.builder);
            m2.gen_mir_body(f2, &b2).unwrap();

            let mut b3 = izel_mir::MirBody::new();
            let l0 = add_loc(&mut b3, "v", Type::Prim(PrimType::F32));
            let e = b3.entry;
            b3.blocks[e].terminator = Some(izel_mir::Terminator::Return(Some(
                izel_mir::Operand::Copy(l0),
            )));
            let f3 = cg
                .module
                .add_function("ret_fext", f64_ty.fn_type(&[], false), None);
            let mut m3 = MirCodegen::new(&ctx, &cg.module, &cg.builder);
            m3.gen_mir_body(f3, &b3).unwrap();
        }

        // 4. SwitchInt with non-int scrutinee -> Err (L1833..1836)
        {
            let mut b4 = izel_mir::MirBody::new();
            let l0 = add_loc(&mut b4, "v", Type::Prim(PrimType::F64));
            let e = b4.entry;
            b4.blocks[e].terminator = Some(izel_mir::Terminator::SwitchInt(
                izel_mir::Operand::Copy(l0),
                vec![(0, e)],
                e,
            ));
            let f4 =
                cg.module
                    .add_function("bad_switch", ctx.void_type().fn_type(&[], false), None);
            let mut m4 = MirCodegen::new(&ctx, &cg.module, &cg.builder);
            assert!(m4.gen_mir_body(f4, &b4).is_err());
        }
    }

    #[test]
    fn test_v0292_codegen_unsigned_binops_float_ext_ward_and_jit_suites() {
        fn add_loc(body: &mut izel_mir::MirBody, name: &str, ty: Type) -> izel_mir::Local {
            let idx = body.locals.len();
            body.locals.push(izel_mir::LocalData {
                name: name.into(),
                ty,
            });
            izel_mir::Local(idx)
        }

        let ctx = Context::create();
        let cg = Codegen::new(&ctx, "w16_part2", "");

        // 1. llvm_type_static Void error (L2295)
        assert!(llvm_type_static(&ctx, &Type::Prim(PrimType::Void)).is_err());

        // 2. Float f32/f64 coercions + signed/unsigned int width coercions + unsigned Div/Rem/Lt/Le/Gt/Ge
        {
            let mut body = izel_mir::MirBody::new();
            let l_f32 = add_loc(&mut body, "f32v", Type::Prim(PrimType::F32));
            let l_f64 = add_loc(&mut body, "f64v", Type::Prim(PrimType::F64));
            let l_u8 = add_loc(&mut body, "u8v", Type::Prim(PrimType::U8));
            let l_u64 = add_loc(&mut body, "u64v", Type::Prim(PrimType::U64));
            let l_i8 = add_loc(&mut body, "i8v", Type::Prim(PrimType::I8));
            let l_i64 = add_loc(&mut body, "i64v", Type::Prim(PrimType::I64));
            let l_b = add_loc(&mut body, "bv", Type::Prim(PrimType::Bool));
            let e = body.entry;
            body.blocks[e].instructions.extend([
                // f32 + f64 (L1965) and f64 + f32 (L1959, L1985)
                izel_mir::Instruction::Assign(
                    l_f64,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Add,
                        izel_mir::Operand::Copy(l_f32),
                        izel_mir::Operand::Copy(l_f64),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    l_f64,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Add,
                        izel_mir::Operand::Copy(l_f64),
                        izel_mir::Operand::Copy(l_f32),
                    ),
                ),
                // lbw < rbw unsigned (L2069) & signed (L2072), rbw < lbw unsigned (L2077) & signed (L2080)
                izel_mir::Instruction::Assign(
                    l_u64,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Add,
                        izel_mir::Operand::Copy(l_u8),
                        izel_mir::Operand::Copy(l_u64),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    l_i64,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Add,
                        izel_mir::Operand::Copy(l_i8),
                        izel_mir::Operand::Copy(l_i64),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    l_u64,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Add,
                        izel_mir::Operand::Copy(l_u64),
                        izel_mir::Operand::Copy(l_u8),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    l_i64,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Add,
                        izel_mir::Operand::Copy(l_i64),
                        izel_mir::Operand::Copy(l_i8),
                    ),
                ),
                // Unsigned Div/Rem/Lt/Le/Gt/Ge (L2089..L2168)
                izel_mir::Instruction::Assign(
                    l_u64,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Div,
                        izel_mir::Operand::Copy(l_u64),
                        izel_mir::Operand::Copy(l_u64),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    l_u64,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Rem,
                        izel_mir::Operand::Copy(l_u64),
                        izel_mir::Operand::Copy(l_u64),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    l_b,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Lt,
                        izel_mir::Operand::Copy(l_u64),
                        izel_mir::Operand::Copy(l_u64),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    l_b,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Le,
                        izel_mir::Operand::Copy(l_u64),
                        izel_mir::Operand::Copy(l_u64),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    l_b,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Gt,
                        izel_mir::Operand::Copy(l_u64),
                        izel_mir::Operand::Copy(l_u64),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    l_b,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Ge,
                        izel_mir::Operand::Copy(l_u64),
                        izel_mir::Operand::Copy(l_u64),
                    ),
                ),
            ]);
            body.blocks[e].terminator = Some(izel_mir::Terminator::Return(None));
            let f = cg.module.add_function(
                "unsigned_and_float_ops",
                ctx.void_type().fn_type(&[], false),
                None,
            );
            let mut mir_cg = MirCodegen::new(&ctx, &cg.module, &cg.builder);
            mir_cg.gen_mir_body(f, &body).unwrap();
        }

        // 3. Ward containing Shape + Forge via gen_module (L2345..2351, L2403..2422)
        {
            let mut cg_w = Codegen::new(&ctx, "w16_ward", "");
            let sp = izel_span::Span::new(
                izel_span::BytePos(0),
                izel_span::BytePos(0),
                izel_span::SourceId(0),
            );
            let hir = izel_hir::HirModule {
                items: vec![izel_hir::HirItem::Ward(izel_hir::HirWard {
                    name: "sub".to_string(),
                    span: sp,
                    items: vec![
                        izel_hir::HirItem::Shape(izel_hir::HirShape {
                            name: "Pt".to_string(),
                            fields: vec!["x".to_string(), "y".to_string()],
                            field_types: vec![
                                ("x".to_string(), Type::Prim(PrimType::I32)),
                                ("y".to_string(), Type::Prim(PrimType::I32)),
                            ],
                            def_id: izel_resolve::DefId(1),
                            span: sp,
                        }),
                        izel_hir::HirItem::Forge(Box::new(izel_hir::HirForge {
                            name: "wf".to_string(),
                            name_span: sp,
                            def_id: izel_resolve::DefId(2),
                            params: vec![],
                            ret_type: Type::Prim(PrimType::I32),
                            body: None,
                            attributes: vec![],
                            requires: vec![],
                            ensures: vec![],
                            span: sp,
                        })),
                    ],
                })],
            };
            let mir_bodies = std::collections::HashMap::new();
            cg_w.gen_module(&hir, &mir_bodies).unwrap();
        }

        // 4. ensure_c_main_wrapper with u8 main (L7065) + JIT bench even iters (L6771) + JIT test i64 high-bit / nonzero (L6961..6964, L6988..6991)
        {
            let cg_j = Codegen::new(&ctx, "w16_jit", "");
            let i8_ty = ctx.i8_type();
            let i64_ty = ctx.i64_type();
            let f_main = cg_j
                .module
                .add_function("_iz_main", i8_ty.fn_type(&[], false), None);
            let bb = ctx.append_basic_block(f_main, "entry");
            cg_j.builder.position_at_end(bb);
            cg_j.builder
                .build_return(Some(&i8_ty.const_int(0, false)))
                .unwrap();
            cg_j.ensure_c_main_wrapper().unwrap();

            let f_b =
                cg_j.module
                    .add_function("_iz_b_even", ctx.void_type().fn_type(&[], false), None);
            let bb = ctx.append_basic_block(f_b, "entry");
            cg_j.builder.position_at_end(bb);
            cg_j.builder.build_return(None).unwrap();
            let benches = cg_j
                .run_jit_bench_suite(
                    &["b_even".to_string()],
                    0,
                    2,
                    inkwell::OptimizationLevel::None,
                    false,
                )
                .unwrap();
            assert_eq!(benches.len(), 1);

            // Calling a second JIT engine on the already-owned module covers L6280
            assert!(cg_j
                .run_jit_test_suite(
                    &["b_even".to_string()],
                    inkwell::OptimizationLevel::None,
                    false,
                )
                .is_err());

            let cg_t = Codegen::new(&ctx, "w16_jit_t", "");
            let f_t1 = cg_t
                .module
                .add_function("_iz_t_hi", i64_ty.fn_type(&[], false), None);
            let bb = ctx.append_basic_block(f_t1, "entry");
            cg_t.builder.position_at_end(bb);
            cg_t.builder
                .build_return(Some(&i64_ty.const_int(1u64 << 32, false)))
                .unwrap();

            let f_t2 = cg_t
                .module
                .add_function("_iz_t_nz", i64_ty.fn_type(&[], false), None);
            let bb = ctx.append_basic_block(f_t2, "entry");
            cg_t.builder.position_at_end(bb);
            cg_t.builder
                .build_return(Some(&i64_ty.const_int(5, false)))
                .unwrap();

            let outcomes = cg_t
                .run_jit_test_suite(
                    &["t_hi".to_string(), "t_nz".to_string()],
                    inkwell::OptimizationLevel::None,
                    false,
                )
                .unwrap();
            assert_eq!(outcomes.len(), 2);
            assert_eq!(outcomes[0].exit_code, 1);
            assert_eq!(outcomes[1].exit_code, 5);
        }
    }

    #[test]
    fn test_v0292_codegen_remaining_phi_binop_intrinsics_and_jit_paths() {
        fn add_loc(body: &mut izel_mir::MirBody, name: &str, ty: Type) -> izel_mir::Local {
            let idx = body.locals.len();
            body.locals.push(izel_mir::LocalData {
                name: name.into(),
                ty,
            });
            izel_mir::Local(idx)
        }

        let ctx = Context::create();
        let mut cg = Codegen::new(&ctx, "wave19_mod", "");

        // 1. is_unsigned_rvalue with Rvalue::Ref (L1244)
        let mut dummy_body = izel_mir::MirBody::new();
        let l_x = add_loc(&mut dummy_body, "x", Type::Prim(PrimType::I32));
        assert!(!MirCodegen::is_unsigned_rvalue(
            &izel_mir::Rvalue::Ref(l_x, false),
            &dummy_body
        ));

        // 2. Empty Phi (L1638), pending Phi from unterminated pred_bb (L1205),
        //    and Constant::Int > i32::MAX (L1913)
        {
            let mut body = izel_mir::MirBody::new();
            let l_ret = add_loc(&mut body, "ret", Type::Prim(PrimType::I64));
            let l_src = add_loc(&mut body, "src", Type::Prim(PrimType::I64));
            let l_empty = add_loc(&mut body, "empty_phi", Type::Prim(PrimType::I64));
            let e = body.entry;
            let pred = body.blocks.add_node(izel_mir::BasicBlock {
                instructions: vec![],
                terminator: None,
            });
            // Leave pred.terminator as None so pending_phis hits L1205 (position_at_end)
            body.blocks[e].instructions.extend([
                izel_mir::Instruction::Assign(
                    l_src,
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(
                        5_000_000_000_i128,
                    ))),
                ),
                izel_mir::Instruction::Phi(l_empty, vec![]),
                izel_mir::Instruction::Phi(l_ret, vec![(pred, l_src)]),
            ]);
            body.blocks[e].terminator = Some(izel_mir::Terminator::Return(Some(
                izel_mir::Operand::Copy(l_ret),
            )));
            let f_phi = cg.module.add_function(
                "phi_and_i64_const",
                ctx.i64_type().fn_type(&[], false),
                None,
            );
            let mut mc = MirCodegen::new(&ctx, &cg.module, &cg.builder);
            mc.gen_mir_body(f_phi, &body).unwrap();
        }

        // 3. gen_bin_op_with_sign: (i32, f32) (L1959) and mismatched int widths (L2068-2082)
        {
            let f_ops =
                cg.module
                    .add_function("binop_widths", ctx.i32_type().fn_type(&[], false), None);
            let bb = ctx.append_basic_block(f_ops, "entry");
            cg.builder.position_at_end(bb);
            let mut mc = MirCodegen::new(&ctx, &cg.module, &cg.builder);
            let i8_v: inkwell::values::BasicValueEnum = ctx.i8_type().const_int(3, false).into();
            let i32_v: inkwell::values::BasicValueEnum = ctx.i32_type().const_int(10, false).into();
            let f32_v: inkwell::values::BasicValueEnum = ctx.f32_type().const_float(2.5).into();
            let _ = mc
                .gen_bin_op_with_sign(izel_mir::BinOp::Add, i32_v, f32_v, false, false)
                .unwrap();
            let _ = mc
                .gen_bin_op_with_sign(izel_mir::BinOp::Add, i8_v, i32_v, true, true)
                .unwrap();
            let _ = mc
                .gen_bin_op_with_sign(izel_mir::BinOp::Add, i8_v, i32_v, false, false)
                .unwrap();
            let _ = mc
                .gen_bin_op_with_sign(izel_mir::BinOp::Add, i32_v, i8_v, true, true)
                .unwrap();
            let _ = mc
                .gen_bin_op_with_sign(izel_mir::BinOp::Add, i32_v, i8_v, false, false)
                .unwrap();
            cg.builder
                .build_return(Some(&ctx.i32_type().const_int(0, false)))
                .unwrap();
        }

        // 4. emit_native_file_read with fresh calloc (L6126), mem_alloc with i32 param (L3669-3670),
        //    mem_calloc with i64 param (L3712), simd_f64_conv1d4 (L4355-4358)
        let ptr_ty = ctx.ptr_type(inkwell::AddressSpace::from(0));
        let f64_ptr_ty = ctx.ptr_type(inkwell::AddressSpace::from(0));

        let f_read = cg.module.add_function(
            "test_native_read",
            ptr_ty.fn_type(&[ptr_ty.into()], false),
            None,
        );
        let rbb = ctx.append_basic_block(f_read, "entry");
        cg.builder.position_at_end(rbb);
        cg.emit_native_file_read(f_read);

        let f_alloc = cg.module.add_function(
            "test_mem_alloc_i32",
            ptr_ty.fn_type(&[ctx.i32_type().into()], false),
            None,
        );
        cg.gen_intrinsic_body(f_alloc, "mem_alloc", &[]).unwrap();

        let f_calloc = cg.module.add_function(
            "test_mem_calloc_i64",
            ptr_ty.fn_type(&[ctx.i64_type().into()], false),
            None,
        );
        cg.gen_intrinsic_body(f_calloc, "mem_calloc", &[]).unwrap();

        let f_conv = cg.module.add_function(
            "test_simd_conv1d4",
            ctx.f64_type().fn_type(
                &[f64_ptr_ty.into(), f64_ptr_ty.into(), ctx.i32_type().into()],
                false,
            ),
            None,
        );
        cg.gen_intrinsic_body(f_conv, "simd_f64_conv1d4", &[])
            .unwrap();

        // 5. run_jit with f64-returning _iz_main (L6604) and OptimizationLevel::Default (L7504)
        {
            let cg_f64 = Codegen::new(&ctx, "jit_f64_o2", "");
            let f_main =
                cg_f64
                    .module
                    .add_function("_iz_main", ctx.f64_type().fn_type(&[], false), None);
            let mbb = ctx.append_basic_block(f_main, "entry");
            cg_f64.builder.position_at_end(mbb);
            cg_f64
                .builder
                .build_return(Some(&ctx.f64_type().const_float(0.0)))
                .unwrap();
            let code = cg_f64
                .run_jit_with_opt(inkwell::OptimizationLevel::Default, false)
                .unwrap();
            assert_eq!(code, 0);
        }

        // 6. run_jit_test_suite with i128 returning (1 << 32) and 5 (L6988-6991)
        {
            let cg_128 = Codegen::new(&ctx, "jit_i128_tests", "");
            let i128_ty = ctx.i128_type();
            let f1 = cg_128
                .module
                .add_function("_iz_t128_hi", i128_ty.fn_type(&[], false), None);
            let bb1 = ctx.append_basic_block(f1, "entry");
            cg_128.builder.position_at_end(bb1);
            let hi_val = i128_ty.const_int_arbitrary_precision(&[1u64 << 32, 0]);
            cg_128.builder.build_return(Some(&hi_val)).unwrap();

            let f2 = cg_128
                .module
                .add_function("_iz_t128_lo", i128_ty.fn_type(&[], false), None);
            let bb2 = ctx.append_basic_block(f2, "entry");
            cg_128.builder.position_at_end(bb2);
            let lo_val = i128_ty.const_int(5, false);
            cg_128.builder.build_return(Some(&lo_val)).unwrap();

            let outcomes = cg_128
                .run_jit_test_suite(
                    &["t128_hi".to_string(), "t128_lo".to_string()],
                    inkwell::OptimizationLevel::None,
                    false,
                )
                .unwrap();
            assert_eq!(outcomes.len(), 2);
            assert!(!outcomes[0].passed);
            assert_eq!(outcomes[0].exit_code, 1);
            assert!(!outcomes[1].passed);
            assert_eq!(outcomes[1].exit_code, 5);
        }
    }

    #[test]
    fn test_v0301_jit_test_error_helper() {
        let out = jit_test_error("sample_test", "symbol lookup failed");
        assert!(!out.passed);
        assert_eq!(out.exit_code, -1);
        assert_eq!(
            out.error.as_deref(),
            Some("LLVM JIT Error: symbol lookup failed")
        );
    }

    #[test]
    fn jit_lookup_err_formats_message() {
        let err = jit_lookup_err("missing _iz_main");
        assert!(err.to_string().contains("LLVM JIT Error: missing _iz_main"));
    }

    #[test]
    fn codegen_rt_negative_index_and_env_guards() {
        assert!(izel_runtime_abi_version() >= 1);
        let mut h: i32 = 1;
        unsafe {
            assert_eq!(izel_rt_vec_get(&h as *const i32, -1), 0);
            izel_rt_shape_set(&mut h as *mut i32, -1, 42);
            assert_eq!(izel_rt_shape_get(&h as *const i32, -1), 0);
        }

        // encode_unix_signal_exit & compute_ops_per_sec
        #[cfg(unix)]
        {
            assert_eq!(encode_unix_signal_exit(0), None);
            assert_eq!(encode_unix_signal_exit(9), Some(137));
            assert_eq!(encode_unix_signal_exit(128), None);
        }
        assert_eq!(compute_ops_per_sec(0.0), 1_000_000_000.0);
        assert_eq!(compute_ops_per_sec(10.0), 100_000_000.0);

        // decode_izel_string_literal backtick & unmatched edges
        assert_eq!(decode_izel_string_literal("`raw`"), "raw");
        assert_eq!(decode_izel_string_literal("`unclosed"), "`unclosed");
        assert_eq!(decode_izel_string_literal("plain"), "plain");

        // Codegen edge paths: vararg @test/@bench, LTO JIT, invalid verify on emit_target_file,
        // non-int _iz_main wrapper, partial AOT zone/shape materialization, cross-target Aggressive
        let ctx = Context::create();
        let cg = Codegen::new(&ctx, "w4b_edges", "");
        let i32_ty = ctx.i32_type();
        let f64_ty = ctx.f64_type();
        let vararg_ty = i32_ty.fn_type(&[], true);
        let vf = cg.module.add_function("_iz_va_fn", vararg_ty, None);
        let bb = ctx.append_basic_block(vf, "entry");
        cg.builder.position_at_end(bb);
        cg.builder
            .build_return(Some(&i32_ty.const_int(0, false)))
            .unwrap();

        let test_out = cg
            .run_jit_test_suite(
                &["va_fn".to_string()],
                inkwell::OptimizationLevel::None,
                true,
            )
            .unwrap();
        assert!(!test_out[0].passed);
        let cg2 = Codegen::new(&ctx, "w4b_edges_bench", "");
        let vf2 = cg2.module.add_function("_iz_va_fn", vararg_ty, None);
        let bb2 = ctx.append_basic_block(vf2, "entry");
        cg2.builder.position_at_end(bb2);
        cg2.builder
            .build_return(Some(&i32_ty.const_int(0, false)))
            .unwrap();
        let bench_out = cg2
            .run_jit_bench_suite(
                &["va_fn".to_string()],
                0,
                1,
                inkwell::OptimizationLevel::None,
                false,
            )
            .unwrap();
        assert!(bench_out[0].error.is_some());

        // Non-int _iz_main returning f64
        let cg_f64 = Codegen::new(&ctx, "w4b_f64_main", "");
        let m_fn = cg_f64
            .module
            .add_function("_iz_main", f64_ty.fn_type(&[], false), None);
        let m_bb = ctx.append_basic_block(m_fn, "entry");
        cg_f64.builder.position_at_end(m_bb);
        cg_f64
            .builder
            .build_return(Some(&f64_ty.const_float(1.0)))
            .unwrap();
        cg_f64.ensure_c_main_wrapper().unwrap();

        // Partial AOT zone (only _iz_zone_exit) and shape (only izel_rt_shape_set)
        let cg_aot = Codegen::new(&ctx, "w4b_aot_partial", "");
        cg_aot
            .module
            .add_function("_iz_zone_exit", ctx.void_type().fn_type(&[], false), None);
        cg_aot.materialize_aot_zone_runtime();
        let i64_ty = ctx.i64_type();
        let ptr_ty = ctx.ptr_type(inkwell::AddressSpace::default());
        cg_aot.module.add_function(
            "izel_rt_shape_set",
            ctx.void_type()
                .fn_type(&[ptr_ty.into(), i32_ty.into(), i64_ty.into()], false),
            None,
        );
        cg_aot.materialize_aot_shape_runtime();

        // prepare_and_optimize_target with explicit triple + Aggressive opt
        let _ = cg_aot.prepare_and_optimize_target(
            Some("x86_64-unknown-linux-gnu"),
            None,
            inkwell::OptimizationLevel::Aggressive,
            false,
        );

        // emit_target_file verification failure on malformed module (block without terminator)
        let cg_bad = Codegen::new(&ctx, "w4b_bad_mod", "");
        let bf = cg_bad
            .module
            .add_function("broken", ctx.void_type().fn_type(&[], false), None);
        let _ = ctx.append_basic_block(bf, "entry");
        let err = cg_bad.emit_to_file(
            std::path::Path::new("/tmp/izel_w4b_bad.o"),
            inkwell::targets::FileType::Object,
            None,
            None,
            inkwell::OptimizationLevel::None,
            false,
        );
        assert!(err.is_err());

        // MIR codegen unit test covering bool(i1) widening in BinOp, Call arg/ret, empty Phi,
        // vararg call, and is_unsigned_rvalue Binary(signed, unsigned)
        let mut body = izel_mir::MirBody::new();
        let l_ret = izel_mir::Local(0);
        body.locals.push(izel_mir::LocalData {
            name: "ret".into(),
            ty: Type::Prim(PrimType::I32),
        });
        let l_bool = izel_mir::Local(1);
        body.locals.push(izel_mir::LocalData {
            name: "b".into(),
            ty: Type::Prim(PrimType::Bool),
        });
        let l_i32 = izel_mir::Local(2);
        body.locals.push(izel_mir::LocalData {
            name: "i".into(),
            ty: Type::Prim(PrimType::I32),
        });
        let l_u32 = izel_mir::Local(3);
        body.locals.push(izel_mir::LocalData {
            name: "u".into(),
            ty: Type::Prim(PrimType::U32),
        });
        let l_res = izel_mir::Local(4);
        body.locals.push(izel_mir::LocalData {
            name: "res".into(),
            ty: Type::Prim(PrimType::I32),
        });
        let bb0 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![
                izel_mir::Instruction::Assign(
                    l_bool,
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Bool(
                        true,
                    ))),
                ),
                izel_mir::Instruction::Assign(
                    l_i32,
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(1))),
                ),
                izel_mir::Instruction::Assign(
                    l_res,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Add,
                        izel_mir::Operand::Copy(l_bool),
                        izel_mir::Operand::Copy(l_i32),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    l_res,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Add,
                        izel_mir::Operand::Copy(l_i32),
                        izel_mir::Operand::Copy(l_bool),
                    ),
                ),
                izel_mir::Instruction::Call(
                    Some(l_ret),
                    "takes_i32_ret_i1".into(),
                    vec![izel_mir::Operand::Copy(l_bool)],
                ),
                izel_mir::Instruction::Phi(l_res, vec![]),
                izel_mir::Instruction::Call(
                    Some(l_res),
                    "printf".into(),
                    vec![izel_mir::Operand::Constant(izel_mir::Constant::Str(
                        "\"ok\"".into(),
                    ))],
                ),
            ],
            terminator: Some(izel_mir::Terminator::Return(Some(izel_mir::Operand::Copy(
                l_ret,
            )))),
        });
        body.entry = bb0;

        // Exercise is_unsigned_rvalue: mixed signed/unsigned is NOT unsigned; both unsigned IS
        assert!(!MirCodegen::is_unsigned_rvalue(
            &izel_mir::Rvalue::Binary(
                izel_mir::BinOp::Add,
                izel_mir::Operand::Copy(l_i32),
                izel_mir::Operand::Copy(l_u32),
            ),
            &body
        ));
        assert!(MirCodegen::is_unsigned_rvalue(
            &izel_mir::Rvalue::Binary(
                izel_mir::BinOp::Add,
                izel_mir::Operand::Copy(l_u32),
                izel_mir::Operand::Copy(l_u32),
            ),
            &body
        ));
        assert!(!MirCodegen::is_unsigned_rvalue(
            &izel_mir::Rvalue::Binary(
                izel_mir::BinOp::Add,
                izel_mir::Operand::Copy(l_i32),
                izel_mir::Operand::Copy(l_i32),
            ),
            &body
        ));

        let cg_mir = Codegen::new(&ctx, "w4b_mir_i1", "");
        let i1_ty = ctx.bool_type();
        cg_mir.module.add_function(
            "_iz_takes_i32_ret_i1",
            i1_ty.fn_type(&[i32_ty.into()], false),
            None,
        );
        cg_mir
            .module
            .add_function("printf", i32_ty.fn_type(&[ptr_ty.into()], true), None);

        let test_fn = cg_mir
            .module
            .add_function("_iz_test_i1", i32_ty.fn_type(&[], false), None);
        let mut mcg = MirCodegen::new(&ctx, &cg_mir.module, &cg_mir.builder);
        mcg.gen_mir_body(test_fn, &body).unwrap();

        // Wave 5D-2: cover remaining codegen unit branches:
        // - empty Phi (L1743)
        // - Constant::Int(< i32::MIN) (L2060)
        // - unsigned u32/u64 binary op & call arg (L1399, L2241, L2251)
        // - vararg printf call (L1602)
        // - pred_bb without terminator on Phi (L1241)
        let mut body2 = izel_mir::MirBody::new();
        let u32_ty = Type::Prim(PrimType::U32);
        let u64_ty = Type::Prim(PrimType::U64);
        let i64_mty = Type::Prim(PrimType::I64);
        let f64_mty = Type::Prim(PrimType::F64);
        body2.locals.push(izel_mir::LocalData {
            name: "u1".into(),
            ty: u32_ty.clone(),
        });
        body2.locals.push(izel_mir::LocalData {
            name: "u2".into(),
            ty: u64_ty.clone(),
        });
        body2.locals.push(izel_mir::LocalData {
            name: "negbig".into(),
            ty: i64_mty.clone(),
        });
        body2.locals.push(izel_mir::LocalData {
            name: "fval".into(),
            ty: f64_mty.clone(),
        });
        body2.locals.push(izel_mir::LocalData {
            name: "phi_empty".into(),
            ty: i64_mty.clone(),
        });
        body2.locals.push(izel_mir::LocalData {
            name: "sum".into(),
            ty: u64_ty.clone(),
        });
        let e0 = body2.entry;
        let e1 = body2.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        body2.blocks[e0].instructions = vec![
            izel_mir::Instruction::Assign(
                izel_mir::Local(0),
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(5))),
            ),
            izel_mir::Instruction::Assign(
                izel_mir::Local(1),
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(10))),
            ),
            izel_mir::Instruction::Assign(
                izel_mir::Local(2),
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(
                    (i32::MIN as i128) - 10,
                ))),
            ),
            izel_mir::Instruction::Assign(
                izel_mir::Local(5),
                izel_mir::Rvalue::Binary(
                    izel_mir::BinOp::Add,
                    izel_mir::Operand::Copy(izel_mir::Local(0)),
                    izel_mir::Operand::Copy(izel_mir::Local(1)),
                ),
            ),
            izel_mir::Instruction::Call(
                None,
                "_iz_takes_u64".into(),
                vec![izel_mir::Operand::Copy(izel_mir::Local(0))],
            ),
            izel_mir::Instruction::Call(Some(izel_mir::Local(3)), "_iz_ret_f64".into(), vec![]),
            izel_mir::Instruction::Call(
                None,
                "printf".into(),
                vec![izel_mir::Operand::Constant(izel_mir::Constant::Str(
                    "%d\n".into(),
                ))],
            ),
            izel_mir::Instruction::Phi(izel_mir::Local(4), vec![]),
        ];
        body2.blocks[e0].terminator = Some(izel_mir::Terminator::Goto(e1));
        body2.blocks[e1].terminator = Some(izel_mir::Terminator::Return(Some(
            izel_mir::Operand::Constant(izel_mir::Constant::Int(0)),
        )));

        let i64_llvm = ctx.i64_type();
        let f64_llvm = ctx.f64_type();
        cg_mir.module.add_function(
            "_iz_takes_u64",
            ctx.void_type().fn_type(&[i64_llvm.into()], false),
            None,
        );
        cg_mir
            .module
            .add_function("_iz_ret_f64", f64_llvm.fn_type(&[], false), None);
        let test_fn2 =
            cg_mir
                .module
                .add_function("_iz_test_w5d2", i32_ty.fn_type(&[], false), None);
        let mut mcg2 = MirCodegen::new(&ctx, &cg_mir.module, &cg_mir.builder);
        mcg2.gen_mir_body(test_fn2, &body2).unwrap();
    }

    #[test]
    fn wave7_codegen_edge_paths() {
        use izel_mir::{
            BasicBlock, BinOp, Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue,
            Terminator,
        };
        use izel_typeck::type_system::{Lifetime, PrimType, Type};

        let ctx = Context::create();
        let cg = Codegen::new(&ctx, "wave7_mod", "");

        // 1. L8500-8525 (target_cpu != "generic") and L7251 (prepare_jit_engine with opt_level != None)
        let f_simple =
            cg.module
                .add_function("_iz_w7_simple", ctx.i64_type().fn_type(&[], false), None);
        let bb_s = ctx.append_basic_block(f_simple, "entry");
        cg.builder.position_at_end(bb_s);
        cg.builder
            .build_return(Some(&ctx.i64_type().const_int(7, false)))
            .unwrap();
        let _ = cg
            .prepare_and_optimize_target(
                None,
                Some("x86-64"),
                inkwell::OptimizationLevel::Default,
                false,
            )
            .unwrap();
        let _ = cg
            .prepare_jit_engine(inkwell::OptimizationLevel::Default, false)
            .unwrap();

        // 2. MIR edge paths
        let ctx2 = Context::create();
        let cg2 = Codegen::new(&ctx2, "wave7_mir", "");
        let i8_ptr = ctx2.ptr_type(inkwell::AddressSpace::default());
        cg2.module.add_function(
            "printf",
            ctx2.i32_type().fn_type(&[i8_ptr.into()], true),
            None,
        );

        let add_loc = |b: &mut MirBody, name: &str, ty: Type| -> Local {
            let id = Local(b.locals.len());
            b.locals.push(LocalData {
                name: name.to_string(),
                ty,
            });
            id
        };

        let mut body = MirBody::new();
        let l_ret = add_loc(&mut body, "ret", Type::Prim(PrimType::I64));
        let l_bool = add_loc(&mut body, "b", Type::Prim(PrimType::Bool));
        let l_i64 = add_loc(&mut body, "i", Type::Prim(PrimType::I64));
        let l_phi_empty = add_loc(&mut body, "pe", Type::Prim(PrimType::I64));
        let l_phi_unterm = add_loc(&mut body, "pu", Type::Prim(PrimType::I64));
        let l_arr = add_loc(
            &mut body,
            "arr",
            Type::Slice(Box::new(Type::Prim(PrimType::I64))),
        );
        let l_tup = add_loc(
            &mut body,
            "tup",
            Type::Slice(Box::new(Type::Prim(PrimType::I64))),
        );
        let l_vec = add_loc(
            &mut body,
            "vec",
            Type::Optional(Box::new(Type::Prim(PrimType::I64))),
        );
        let l_shape = add_loc(
            &mut body,
            "shp",
            Type::Pointer(Box::new(Type::Prim(PrimType::I8)), false, Lifetime::Static),
        );
        let l_str = add_loc(&mut body, "s", Type::Prim(PrimType::Str));

        let b0 = body.entry;
        let b_unterm = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b_merge = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });

        body.blocks[b0].instructions.push(Instruction::Assign(
            l_bool,
            Rvalue::Use(Operand::Constant(Constant::Bool(true))),
        ));
        body.blocks[b0].instructions.push(Instruction::Assign(
            l_i64,
            Rvalue::Use(Operand::Constant(Constant::Int(10))),
        ));
        // L2241: lbw == 1 < rbw == 64 (signed)
        body.blocks[b0].instructions.push(Instruction::Assign(
            l_ret,
            Rvalue::Binary(BinOp::Add, Operand::Copy(l_bool), Operand::Copy(l_i64)),
        ));
        // L2251: rbw == 1 < lbw == 64 (signed)
        body.blocks[b0].instructions.push(Instruction::Assign(
            l_ret,
            Rvalue::Binary(BinOp::Add, Operand::Copy(l_i64), Operand::Copy(l_bool)),
        ));
        // L1399: __izel_shape_alloc + __izel_shape_set with Bool arg
        body.blocks[b0].instructions.push(Instruction::Call(
            Some(l_shape),
            "__izel_shape_alloc".to_string(),
            vec![Operand::Constant(Constant::Int(2))],
        ));
        body.blocks[b0].instructions.push(Instruction::Call(
            None,
            "__izel_shape_set".to_string(),
            vec![
                Operand::Copy(l_shape),
                Operand::Constant(Constant::Int(0)),
                Operand::Copy(l_bool),
            ],
        ));
        // L1533 F: __izel_shape_get with Array dest_ty (not Int/Ptr/Float)
        body.blocks[b0].instructions.push(Instruction::Call(
            Some(l_arr),
            "__izel_shape_get".to_string(),
            vec![Operand::Copy(l_shape), Operand::Constant(Constant::Int(0))],
        ));
        // L1602 F: vararg call to printf
        body.blocks[b0].instructions.push(Instruction::Assign(
            l_str,
            Rvalue::Use(Operand::Constant(Constant::Str("\"hi\"".to_string()))),
        ));
        body.blocks[b0].instructions.push(Instruction::Call(
            None,
            "printf".to_string(),
            vec![Operand::Copy(l_str), Operand::Copy(l_i64)],
        ));
        // L1584-1586: undeclared fn with Array, Struct (Tuple), Vector args
        body.blocks[b0].instructions.push(Instruction::Call(
            None,
            "undeclared_w7_agg".to_string(),
            vec![
                Operand::Copy(l_arr),
                Operand::Copy(l_tup),
                Operand::Copy(l_vec),
            ],
        ));
        // L1743-1744: empty Phi
        body.blocks[b0]
            .instructions
            .push(Instruction::Phi(l_phi_empty, vec![]));
        body.blocks[b0].terminator = Some(Terminator::Goto(b_merge));

        // b_unterm intentionally has terminator: None -> hits L1241 F / L1244
        body.blocks[b_unterm].instructions.push(Instruction::Assign(
            l_i64,
            Rvalue::Use(Operand::Constant(Constant::Int(20))),
        ));
        body.blocks[b_unterm].terminator = None;

        body.blocks[b_merge].instructions.push(Instruction::Phi(
            l_phi_unterm,
            vec![(b0, l_i64), (b_unterm, l_i64)],
        ));
        body.blocks[b_merge].terminator = Some(Terminator::Return(Some(Operand::Copy(l_ret))));

        let test_fn =
            cg2.module
                .add_function("_iz_w7_mir", ctx2.i64_type().fn_type(&[], false), None);
        let mut mcg = MirCodegen::new(&ctx2, &cg2.module, &cg2.builder);
        mcg.gen_mir_body(test_fn, &body).unwrap();

        // 3. L2217 / L2231: unsupported LHS / RHS types in gen_binary_op
        let sv: inkwell::values::BasicValueEnum = ctx2.struct_type(&[], false).const_zero().into();
        let iv: inkwell::values::BasicValueEnum = ctx2.i64_type().const_int(1, false).into();
        assert!(mcg.gen_bin_op(BinOp::Add, sv, iv).is_err());
        assert!(mcg.gen_bin_op(BinOp::Add, iv, sv).is_err());
    }

    #[test]
    fn wave9_codegen_remaining_branches() {
        use izel_mir::{
            BasicBlock, Constant, ControlFlow, Instruction, Local, LocalData, MirBody, Operand,
            Rvalue, Terminator,
        };
        use izel_typeck::type_system::{PrimType, Type};

        // L900-901: izel_runtime_abi_version
        assert_eq!(izel_runtime_abi_version(), 1);

        let ctx = Context::create();
        let cg = Codegen::new(&ctx, "w9_cg", "");

        // Declare vararg printf so L1602 F (!is_var_arg() == false) executes
        let i8_ptr = ctx.ptr_type(inkwell::AddressSpace::default());
        let printf_ty = ctx.i32_type().fn_type(&[i8_ptr.into()], true);
        cg.module.add_function("w9_vararg_fn", printf_ty, None);

        let mut body = MirBody::new();
        let l_bool = Local(0);
        body.locals.push(LocalData {
            name: "b".into(),
            ty: Type::Prim(PrimType::Bool),
        });
        let l_i64 = Local(1);
        body.locals.push(LocalData {
            name: "n".into(),
            ty: Type::Prim(PrimType::I64),
        });
        let l_phi_empty = Local(2);
        body.locals.push(LocalData {
            name: "pe".into(),
            ty: Type::Prim(PrimType::I64),
        });
        let l_phi_unterm = Local(3);
        body.locals.push(LocalData {
            name: "pu".into(),
            ty: Type::Prim(PrimType::I64),
        });
        let l_tuple = Local(4);
        body.locals.push(LocalData {
            name: "tup".into(),
            ty: Type::Slice(Box::new(Type::Prim(PrimType::I64))),
        });
        let l_ptr = Local(5);
        body.locals.push(LocalData {
            name: "p".into(),
            ty: Type::Prim(PrimType::Str),
        });

        let b0 = body.entry;
        let b_unterm = body.blocks.add_node(BasicBlock {
            instructions: vec![],
            terminator: None,
        });
        let b_merge = body.blocks.add_node(BasicBlock {
            instructions: vec![
                // L1743-1744: empty Phi
                Instruction::Phi(l_phi_empty, vec![]),
                // L1241 F + L1244: Phi referencing unterminated pred b_unterm
                Instruction::Phi(l_phi_unterm, vec![(b0, l_i64), (b_unterm, l_i64)]),
                // L2240 T: lbw == 1 (Bool) < rbw == 64 (I64)
                Instruction::Assign(
                    l_i64,
                    Rvalue::Binary(BinOp::Add, Operand::Copy(l_bool), Operand::Copy(l_i64)),
                ),
                // L1602 F: call vararg function
                Instruction::Call(None, "w9_vararg_fn".into(), vec![Operand::Copy(l_ptr)]),
                // L1533 F: __izel_shape_get_field into non-Int/non-Ptr/non-Float dest (Tuple)
                Instruction::Call(
                    Some(l_tuple),
                    "__izel_shape_get_field".into(),
                    vec![Operand::Copy(l_i64), Operand::Constant(Constant::Int(0))],
                ),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Copy(l_i64)))),
        });
        body.blocks[b0].instructions = vec![
            Instruction::Assign(l_bool, Rvalue::Use(Operand::Constant(Constant::Bool(true)))),
            Instruction::Assign(l_i64, Rvalue::Use(Operand::Constant(Constant::Int(5)))),
            Instruction::Assign(
                l_ptr,
                Rvalue::Use(Operand::Constant(Constant::Str("hi".into()))),
            ),
        ];
        body.blocks[b0].terminator = Some(Terminator::Goto(b_merge));
        body.blocks
            .add_edge(b0, b_merge, ControlFlow::Unconditional);
        body.blocks
            .add_edge(b_unterm, b_merge, ControlFlow::Unconditional);

        let f = cg
            .module
            .add_function("w9_mir_fn", ctx.i64_type().fn_type(&[], false), None);
        let mut mcg = MirCodegen::new(&ctx, &cg.module, &cg.builder);
        mcg.gen_mir_body(f, &body).unwrap();
    }

    #[test]
    fn wave10_codegen_remaining_branches() {
        let context = Context::create();
        let cg = Codegen::new(&context, "wave10_cg", "");

        // Declare a vararg C function (printf) for L1602 F, an llvm.* intrinsic for L7541 F,
        // and a KNOWN_C_SYMBOLS function (puts) for L7553 F.
        let ptr_ty = context.ptr_type(inkwell::AddressSpace::default());
        let i32_ty = context.i32_type();
        let i64_ty = context.i64_type();
        cg.module.add_function(
            "_iz_w10_vararg",
            i32_ty.fn_type(&[ptr_ty.into()], true),
            None,
        );

        // Build MIR body exercising:
        // - L1241 F: Phi whose pred_bb has terminator == None
        // - L1743 T: Phi with empty entries
        // - L1399 T: __izel_shape_set_field with bool (bw == 1) value
        // - L1533 F: __izel_shape_get_field into non-int/non-ptr/non-float (Array/Slice/Struct) dest_ty
        // - L1602 F: Call to vararg `printf`
        // - L2240 T & L2250 T: Binary op with bool (bw == 1) + i64 and i64 + bool
        let mut body = izel_mir::MirBody::new();
        body.locals.push(izel_mir::LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "a".to_string(),
        }); // Local(0): i64
        body.locals.push(izel_mir::LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::Bool),
            name: "b".to_string(),
        }); // Local(1): bool (bw == 1)
        body.locals.push(izel_mir::LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
            name: "c".to_string(),
        }); // Local(2): i64
        body.locals.push(izel_mir::LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::F64),
            name: "agg".to_string(),
        }); // Local(3): f64 dest_ty
        body.locals.push(izel_mir::LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::Str),
            name: "s".to_string(),
        }); // Local(4): str/ptr
        body.locals.push(izel_mir::LocalData {
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::U32),
            name: "u".to_string(),
        }); // Local(5): u32 (bw != 1, is_unsigned_operand == true -> L1398 T)

        let b0 = body.entry;
        let b_noterm = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![izel_mir::Instruction::Assign(
                izel_mir::Local(0),
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(1))),
            )],
            terminator: None, // L1241 F: pred_bb.get_terminator() is None!
        });
        let b_phi = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![
                izel_mir::Instruction::Phi(
                    izel_mir::Local(2),
                    vec![(b_noterm, izel_mir::Local(0))],
                ),
                izel_mir::Instruction::Phi(izel_mir::Local(0), vec![]), // L1743 T
            ],
            terminator: Some(izel_mir::Terminator::Return(Some(izel_mir::Operand::Copy(
                izel_mir::Local(2),
            )))),
        });

        body.blocks[b0].instructions = vec![
            izel_mir::Instruction::Assign(
                izel_mir::Local(0),
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(10))),
            ),
            izel_mir::Instruction::Assign(
                izel_mir::Local(1),
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Bool(true))),
            ),
            // L2240 T: is_unsigned == false && lbw (1) == 1 (via Constant::Bool)
            izel_mir::Instruction::Assign(
                izel_mir::Local(2),
                izel_mir::Rvalue::Binary(
                    izel_mir::BinOp::Add,
                    izel_mir::Operand::Constant(izel_mir::Constant::Bool(true)),
                    izel_mir::Operand::Copy(izel_mir::Local(0)),
                ),
            ),
            // L2250 T: is_unsigned == false && rbw (1) == 1 (via Constant::Bool)
            izel_mir::Instruction::Assign(
                izel_mir::Local(2),
                izel_mir::Rvalue::Binary(
                    izel_mir::BinOp::Add,
                    izel_mir::Operand::Copy(izel_mir::Local(0)),
                    izel_mir::Operand::Constant(izel_mir::Constant::Bool(true)),
                ),
            ),
            // L1398 T: __izel_shape_set_field with bw == 1 operand and u32 unsigned operand
            izel_mir::Instruction::Call(
                None,
                "__izel_shape_set_field".to_string(),
                vec![
                    izel_mir::Operand::Copy(izel_mir::Local(0)),
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(0)),
                    izel_mir::Operand::Copy(izel_mir::Local(1)),
                ],
            ),
            izel_mir::Instruction::Assign(
                izel_mir::Local(5),
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(7))),
            ),
            izel_mir::Instruction::Call(
                None,
                "__izel_shape_set_field".to_string(),
                vec![
                    izel_mir::Operand::Copy(izel_mir::Local(0)),
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(0)),
                    izel_mir::Operand::Copy(izel_mir::Local(5)),
                ],
            ),
            // L1533 F: __izel_shape_get_field into non-int/non-ptr/non-float dest_ty
            izel_mir::Instruction::Call(
                Some(izel_mir::Local(3)),
                "__izel_shape_get_field".to_string(),
                vec![
                    izel_mir::Operand::Copy(izel_mir::Local(0)),
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(0)),
                ],
            ),
            // L1602 F: call vararg _iz_w10_vararg
            izel_mir::Instruction::Call(
                None,
                "w10_vararg".to_string(),
                vec![izel_mir::Operand::Copy(izel_mir::Local(4))],
            ),
        ];
        body.blocks[b0].terminator = Some(izel_mir::Terminator::Goto(b_phi));
        body.blocks
            .add_edge(b0, b_phi, izel_mir::ControlFlow::Unconditional);

        let fn_val = cg
            .module
            .add_function("w10_fn", i64_ty.fn_type(&[], false), None);
        let mut mir_cg = MirCodegen::new(&context, &cg.module, &cg.builder);
        mir_cg.gen_mir_body(fn_val, &body).unwrap();
        // L1743 T: empty Phi directly in gen_instruction
        mir_cg
            .gen_instruction(
                &izel_mir::Instruction::Phi(izel_mir::Local(0), vec![]),
                &body,
            )
            .unwrap();
        // L2240 T/F & L2250 T/F: direct gen_bin_op_with_sign with i1/i32/i64 and is_unsigned=false
        let b1 = context.bool_type().const_int(1, false).into();
        let v32 = i32_ty.const_int(3, false).into();
        let v64 = i64_ty.const_int(4, false).into();
        mir_cg
            .gen_bin_op_with_sign(izel_mir::BinOp::Add, b1, v64, false, false)
            .unwrap();
        mir_cg
            .gen_bin_op_with_sign(izel_mir::BinOp::Add, v32, v64, false, false)
            .unwrap();
        mir_cg
            .gen_bin_op_with_sign(izel_mir::BinOp::Add, v64, b1, false, false)
            .unwrap();
        mir_cg
            .gen_bin_op_with_sign(izel_mir::BinOp::Add, v64, v32, false, false)
            .unwrap();

        // L7541 F (llvm.*) & L7553 F (puts in KNOWN_C_SYMBOLS) in prepare_jit_engine on a valid module
        let cg_jit = Codegen::new(&context, "wave10_jit", "");
        cg_jit
            .module
            .add_function("puts", i32_ty.fn_type(&[ptr_ty.into()], false), None);
        cg_jit.module.add_function(
            "llvm.ctlz.i64",
            i64_ty.fn_type(&[i64_ty.into(), context.bool_type().into()], false),
            None,
        );
        assert!(cg_jit
            .prepare_jit_engine(inkwell::OptimizationLevel::None, false)
            .is_ok());
    }

    #[test]
    fn wave11_codegen_remaining_branches_and_regions() {
        // 1. resolve_proc_exit_status: Some(code), signal Some, signal None
        assert_eq!(resolve_proc_exit_status(Some(7), None), 7);
        assert_eq!(resolve_proc_exit_status(None, Some(9)), 137);
        assert_eq!(resolve_proc_exit_status(None, None), -1);

        // 2. Forced OS errors in izel_proc_run, izel_env_cwd, izel_rand_next CAS retry, link_executable
        let cmd_str = std::ffi::CString::new("true").unwrap();
        FORCE_CODEGEN_RT_FAIL.with(|c| c.set(1));
        assert_eq!(izel_proc_run(cmd_str.as_ptr()), -1);

        FORCE_CODEGEN_RT_FAIL.with(|c| c.set(2));
        let cwd_ptr = izel_env_cwd();
        assert!(!cwd_ptr.is_null());
        extern "C" {
            fn free(ptr: *mut std::ffi::c_void);
        }
        unsafe { free(cwd_ptr as *mut std::ffi::c_void) };

        FORCE_CODEGEN_RT_FAIL.with(|c| c.set(3));
        let _ = izel_rand_next();

        FORCE_CODEGEN_RT_FAIL.with(|c| c.set(4));
        assert!(Codegen::link_executable(
            std::path::Path::new("a.o"),
            std::path::Path::new("a.out"),
            false,
        )
        .is_err());

        // 3. shape_field_to_i64: bw == 1 (bool) AND fallback `_ => i64_ty.const_zero()` (ArrayValue)
        //    plus metadata_val_to_type for ArrayValue, StructValue, VectorValue, MetadataValue
        let context = Context::create();
        let module = context.create_module("wave11_helpers");
        let builder = context.create_builder();
        let void_fn =
            module.add_function("helper_fn", context.void_type().fn_type(&[], false), None);
        let entry = context.append_basic_block(void_fn, "entry");
        builder.position_at_end(entry);
        let mir_cg = MirCodegen::new(&context, &module, &builder);

        let b1 = context.bool_type().const_int(1, false);
        let _ = mir_cg.shape_field_to_i64(b1.into(), false);
        let arr_val = context
            .i32_type()
            .const_array(&[context.i32_type().const_int(1, false)]);
        let _ = mir_cg.shape_field_to_i64(arr_val.into(), false);

        let struct_val =
            context.const_struct(&[context.i32_type().const_int(1, false).into()], false);
        let vec_val = context.i32_type().vec_type(2).const_zero();
        let meta_val: BasicMetadataValueEnum = context.metadata_string("w11").into();
        let _ = mir_cg.metadata_val_to_type(&arr_val.into());
        let _ = mir_cg.metadata_val_to_type(&struct_val.into());
        let _ = mir_cg.metadata_val_to_type(&vec_val.into());
        let _ = mir_cg.metadata_val_to_type(&meta_val);

        // 4. gen_mir_body error on PrimType::Void local, plus gen_instruction Assign rvalue error
        let mut void_body = izel_mir::MirBody::new();
        void_body.locals.push(izel_mir::LocalData {
            name: "bad_void".to_string(),
            ty: Type::Prim(PrimType::Void),
        });
        let f_void = module.add_function(
            "f_void_local",
            context.void_type().fn_type(&[], false),
            None,
        );
        let mut mir_cg_err = MirCodegen::new(&context, &module, &builder);
        assert!(mir_cg_err.gen_mir_body(f_void, &void_body).is_err());

        let mut bad_rval_body = izel_mir::MirBody::new();
        let l0 = Local(bad_rval_body.locals.len());
        bad_rval_body.locals.push(izel_mir::LocalData {
            name: "x".to_string(),
            ty: Type::Prim(PrimType::F64),
        });
        bad_rval_body.blocks[bad_rval_body.entry]
            .instructions
            .push(izel_mir::Instruction::Assign(
                l0,
                izel_mir::Rvalue::Unary(
                    izel_mir::UnOp::Not,
                    izel_mir::Operand::Constant(izel_mir::Constant::Float(1.5)),
                ),
            ));
        bad_rval_body.blocks[bad_rval_body.entry].terminator =
            Some(izel_mir::Terminator::Return(None));
        let f_bad_rval =
            module.add_function("f_bad_rval", context.void_type().fn_type(&[], false), None);
        let mut mir_cg_rval = MirCodegen::new(&context, &module, &builder);
        assert!(mir_cg_rval
            .gen_mir_body(f_bad_rval, &bad_rval_body)
            .is_err());

        // 5. gen_module -> declare_item (Ward -> Forge with Void param) and gen_item (Ward -> Forge failing gen_mir_body)
        let dummy_span = izel_span::Span {
            lo: izel_span::BytePos(0),
            hi: izel_span::BytePos(0),
            source_id: izel_span::SourceId(0),
        };
        let bad_param_forge = HirItem::Forge(Box::new(HirForge {
            name: "bad_param".to_string(),
            name_span: dummy_span,
            def_id: DefId(901),
            attributes: vec![],
            params: vec![HirParam {
                name: "p".to_string(),
                def_id: DefId(902),
                ty: Type::Prim(PrimType::Void),
                default_value: None,
                is_variadic: false,
                span: dummy_span,
            }],
            ret_type: Type::Prim(PrimType::Void),
            requires: vec![],
            ensures: vec![],
            body: None,
            span: dummy_span,
        }));
        let ward_bad_decl = HirItem::Ward(HirWard {
            name: "w_decl".to_string(),
            items: vec![bad_param_forge],
            span: dummy_span,
        });
        let mut cg_decl = Codegen::new(&context, "w11_decl_err", "");
        assert!(cg_decl
            .gen_module(
                &HirModule {
                    items: vec![ward_bad_decl]
                },
                &HashMap::new(),
            )
            .is_err());

        let bad_gen_forge = HirItem::Forge(Box::new(HirForge {
            name: "bad_gen".to_string(),
            name_span: dummy_span,
            def_id: DefId(911),
            attributes: vec![],
            params: vec![],
            ret_type: Type::Prim(PrimType::Void),
            requires: vec![],
            ensures: vec![],
            body: None,
            span: dummy_span,
        }));
        let ward_bad_gen = HirItem::Ward(HirWard {
            name: "w_gen".to_string(),
            items: vec![bad_gen_forge],
            span: dummy_span,
        });
        let mut mir_map = HashMap::new();
        mir_map.insert(DefId(911), void_body);
        let mut cg_gen = Codegen::new(&context, "w11_gen_err", "");
        assert!(cg_gen
            .gen_module(
                &HirModule {
                    items: vec![ward_bad_gen]
                },
                &mir_map
            )
            .is_err());

        // 6. run_jit_bench_suite error propagation from prepare_jit_engine (invalid LLVM module)
        let cg_invalid = Codegen::new(&context, "w11_invalid_bench", "");
        let bad_f = cg_invalid.module.add_function(
            "_iz_bad_bench",
            context.i32_type().fn_type(&[], false),
            None,
        );
        let bb = context.append_basic_block(bad_f, "entry");
        cg_invalid.builder.position_at_end(bb);
        // Unterminated basic block fails module.verify()
        assert!(cg_invalid
            .run_jit_bench_suite(
                &["bad_bench".to_string()],
                0,
                1,
                inkwell::OptimizationLevel::None,
                false,
            )
            .is_err());

        // 7. run_jit_test_suite forced lookup error
        let cg_test = Codegen::new(&context, "w11_test_lookup_err", "");
        let ok_f = cg_test.module.add_function(
            "_iz_t_lookup",
            context.void_type().fn_type(&[], false),
            None,
        );
        let tbb = context.append_basic_block(ok_f, "entry");
        cg_test.builder.position_at_end(tbb);
        cg_test.builder.build_return(None).unwrap();
        FORCE_CODEGEN_RT_FAIL.with(|c| c.set(5));
        let outcomes = cg_test
            .run_jit_test_suite(
                &["t_lookup".to_string()],
                inkwell::OptimizationLevel::None,
                false,
            )
            .unwrap();
        assert_eq!(outcomes.len(), 1);
        assert!(!outcomes[0].passed);
    }

    #[test]
    fn test_w11d_binop_rhs_unsigned_operand() {
        let context = Context::create();
        let mut cg = Codegen::new(&context, "w11d_rhs_u64", "");
        let mut body = izel_mir::MirBody::new();
        body.locals.push(izel_mir::LocalData {
            name: "ret".to_string(),
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::U64),
        });
        body.locals.push(izel_mir::LocalData {
            name: "u".to_string(),
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::U64),
        });
        body.locals.push(izel_mir::LocalData {
            name: "s".to_string(),
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let l0 = izel_mir::Local(0);
        let l1 = izel_mir::Local(1);
        let l2 = izel_mir::Local(2);
        let bb = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![
                izel_mir::Instruction::Assign(
                    l1,
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(2))),
                ),
                izel_mir::Instruction::Assign(
                    l2,
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(3))),
                ),
                izel_mir::Instruction::Assign(
                    l2,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Add,
                        izel_mir::Operand::Constant(izel_mir::Constant::Int(1)),
                        izel_mir::Operand::Copy(l2),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    l2,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Add,
                        izel_mir::Operand::Constant(izel_mir::Constant::Int(1)),
                        izel_mir::Operand::Constant(izel_mir::Constant::Int(2)),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    l0,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Div,
                        izel_mir::Operand::Constant(izel_mir::Constant::Int(10)),
                        izel_mir::Operand::Copy(l1),
                    ),
                ),
            ],
            terminator: Some(izel_mir::Terminator::Return(Some(izel_mir::Operand::Copy(
                l0,
            )))),
        });
        body.entry = bb;
        let f = HirItem::Forge(Box::new(HirForge {
            name: "rhs_u64".to_string(),
            name_span: izel_span::Span::dummy(),
            def_id: DefId(9911),
            attributes: vec![],
            params: vec![],
            ret_type: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::U64),
            requires: vec![],
            ensures: vec![],
            body: None,
            span: izel_span::Span::dummy(),
        }));
        let mut mir_map = HashMap::new();
        mir_map.insert(DefId(9911), body);
        cg.gen_module(&HirModule { items: vec![f] }, &mir_map)
            .unwrap();
    }

    #[test]
    fn collect_shapes_from_items_indexes_scroll_variants_and_field_types() {
        let mut shapes = HashSet::new();
        let mut fields = HashMap::new();
        let span = izel_span::Span::dummy();
        let items = vec![
            izel_hir::HirItem::Shape(izel_hir::HirShape {
                name: "Pt".into(),
                def_id: izel_resolve::DefId(1),
                fields: vec!["x".into()],
                field_types: vec![("x".into(), Type::Prim(PrimType::I32))],
                span,
            }),
            izel_hir::HirItem::Shape(izel_hir::HirShape {
                name: "LegacyPt".into(),
                def_id: izel_resolve::DefId(3),
                fields: vec!["y".into()],
                field_types: vec![],
                span,
            }),
            izel_hir::HirItem::Scroll(izel_hir::HirScroll {
                name: "Color".into(),
                def_id: izel_resolve::DefId(2),
                variants: vec![izel_hir::HirVariant {
                    name: "Red".into(),
                    fields: vec![],
                    span,
                }],
                span,
            }),
        ];
        Codegen::collect_shapes_from_items(&items, &mut shapes, &mut fields);
        assert!(shapes.contains("Pt"));
        assert_eq!(fields.get("x"), Some(&0));
        assert_eq!(fields.get("Color::Red"), Some(&0));
    }

    #[test]
    fn test_v0590_next_rt_handle_overflow_returns_none() {
        assert_eq!(super::next_rt_handle(0), Some(1));
        assert_eq!(super::next_rt_handle(i32::MAX as usize), None);
        assert_eq!(super::next_rt_handle(usize::MAX), None);
        let mut maps = Vec::new();
        assert_eq!(super::map_new_from_len(&mut maps, 0), 1);
        assert_eq!(maps.len(), 1);
        assert_eq!(super::map_new_from_len(&mut maps, i32::MAX as usize), -1);
        assert_eq!(maps.len(), 1);
    }

    #[test]
    fn test_v0600_rt_handle_overflow_guards() {
        let mut vecs = Vec::new();
        assert_eq!(super::vec_new_from_len(&mut vecs, 0), 1);
        assert_eq!(vecs.len(), 1);
        assert_eq!(super::vec_new_from_len(&mut vecs, i32::MAX as usize), -1);
        assert_eq!(vecs.len(), 1);

        let mut shapes = Vec::new();
        assert_eq!(super::shape_alloc_from_len(&mut shapes, 2, 0), 1);
        assert_eq!(shapes.len(), 1);
        assert_eq!(
            super::shape_alloc_from_len(&mut shapes, 2, i32::MAX as usize),
            0
        );
        assert_eq!(shapes.len(), 1);

        let mut sched = super::ZoneScheduler {
            frames: Vec::new(),
            root_tasks: std::collections::VecDeque::new(),
            root_completed: 0,
            next_handle: i32::MAX,
        };
        assert_eq!(super::tide_spawn_checked(&mut sched, 7), -1);
        assert!(sched.root_tasks.is_empty());
    }

    #[test]
    fn test_v0620_codegen_cast_assign_and_float_binary_guard() {
        use inkwell::context::Context;
        use izel_mir::{
            BinOp, Constant, Instruction, Local, LocalData, MirBody, Operand, Rvalue, Terminator,
        };
        use izel_typeck::type_system::{Lifetime, PrimType, Type};

        let ctx = Context::create();
        let module = ctx.create_module("v0620_cast_assign");
        let builder = ctx.create_builder();
        let mut mir_cg = MirCodegen::new(&ctx, &module, &builder);

        let fn_ty = ctx.i64_type().fn_type(&[], false);
        let f_casts = module.add_function("v0620_casts", fn_ty, None);

        let mut body = MirBody::new();
        body.locals.push(LocalData {
            name: "s_i64".to_string(),
            ty: Type::Prim(PrimType::I64),
        });
        body.locals.push(LocalData {
            name: "u_u64".to_string(),
            ty: Type::Prim(PrimType::U64),
        });
        body.locals.push(LocalData {
            name: "f_dst1".to_string(),
            ty: Type::Prim(PrimType::F64),
        });
        body.locals.push(LocalData {
            name: "f_dst2".to_string(),
            ty: Type::Prim(PrimType::F64),
        });
        body.locals.push(LocalData {
            name: "i_dst".to_string(),
            ty: Type::Prim(PrimType::I64),
        });
        body.locals.push(LocalData {
            name: "u_dst".to_string(),
            ty: Type::Prim(PrimType::U64),
        });
        body.locals.push(LocalData {
            name: "p_src".to_string(),
            ty: Type::Pointer(Box::new(Type::Prim(PrimType::I64)), false, Lifetime::Static),
        });
        body.locals.push(LocalData {
            name: "p_addr".to_string(),
            ty: Type::Prim(PrimType::I64),
        });
        body.locals.push(LocalData {
            name: "p_dst".to_string(),
            ty: Type::Pointer(Box::new(Type::Prim(PrimType::I64)), false, Lifetime::Static),
        });
        body.locals.push(LocalData {
            name: "b_flag".to_string(),
            ty: Type::Prim(PrimType::Bool),
        });
        body.locals.push(LocalData {
            name: "f_from_bool".to_string(),
            ty: Type::Prim(PrimType::F64),
        });

        body.blocks[body.entry].instructions = vec![
            Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(-7)))),
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(9)))),
            Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(0)))),
            Instruction::Assign(Local(3), Rvalue::Use(Operand::Copy(Local(1)))),
            Instruction::Assign(Local(4), Rvalue::Use(Operand::Copy(Local(2)))),
            Instruction::Assign(Local(5), Rvalue::Use(Operand::Copy(Local(3)))),
            Instruction::Assign(Local(6), Rvalue::Ref(Local(0), false)),
            Instruction::Assign(Local(7), Rvalue::Use(Operand::Copy(Local(6)))),
            Instruction::Assign(Local(8), Rvalue::Use(Operand::Copy(Local(7)))),
            Instruction::Assign(
                Local(9),
                Rvalue::Use(Operand::Constant(Constant::Bool(true))),
            ),
            Instruction::Assign(Local(10), Rvalue::Use(Operand::Copy(Local(9)))),
        ];
        body.blocks[body.entry].terminator =
            Some(Terminator::Return(Some(Operand::Copy(Local(4)))));
        mir_cg
            .gen_mir_body(f_casts, &body)
            .expect("cast assigns should compile");
        let ir = module.print_to_string().to_string();
        assert!(ir.contains("sitofp"));
        assert!(ir.contains("uitofp"));
        assert!(ir.contains("fptosi"));
        assert!(ir.contains("fptoui"));
        assert!(ir.contains("ptrtoint"));
        assert!(ir.contains("inttoptr"));

        // Mixed pointer + float binary op returns Err instead of panicking (both LHS and RHS)
        let void_ty = ctx.void_type().fn_type(&[], false);
        for ptr_on_lhs in [true, false] {
            let f_bad = module.add_function(
                if ptr_on_lhs {
                    "v0620_bad_lhs"
                } else {
                    "v0620_bad_rhs"
                },
                void_ty,
                None,
            );
            let mut bad = MirBody::new();
            bad.locals.push(LocalData {
                name: "x".to_string(),
                ty: Type::Prim(PrimType::I64),
            });
            bad.locals.push(LocalData {
                name: "p".to_string(),
                ty: Type::Pointer(Box::new(Type::Prim(PrimType::I64)), false, Lifetime::Static),
            });
            bad.locals.push(LocalData {
                name: "f".to_string(),
                ty: Type::Prim(PrimType::F64),
            });
            bad.locals.push(LocalData {
                name: "out".to_string(),
                ty: Type::Prim(PrimType::F64),
            });
            let (l, r) = if ptr_on_lhs {
                (Operand::Copy(Local(1)), Operand::Copy(Local(2)))
            } else {
                (Operand::Copy(Local(2)), Operand::Copy(Local(1)))
            };
            bad.blocks[bad.entry].instructions = vec![
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(1)))),
                Instruction::Assign(Local(1), Rvalue::Ref(Local(0), false)),
                Instruction::Assign(
                    Local(2),
                    Rvalue::Use(Operand::Constant(Constant::Float(1.5))),
                ),
                Instruction::Assign(Local(3), Rvalue::Binary(BinOp::Add, l, r)),
            ];
            bad.blocks[bad.entry].terminator = Some(Terminator::Return(None));
            let err = mir_cg.gen_mir_body(f_bad, &bad).unwrap_err();
            assert!(err.to_string().contains("non-numeric"));
        }

        // v0.63.0: FloatValue -> i1 (bool) uses fcmp one instead of fptoui
        let f_fb = mir_cg
            .module
            .add_function("test_v0630_ftobool", void_ty, None);
        let mut fb_body = MirBody::new();
        fb_body.locals.push(LocalData {
            name: "f".to_string(),
            ty: Type::Prim(PrimType::F64),
        });
        fb_body.locals.push(LocalData {
            name: "b".to_string(),
            ty: Type::Prim(PrimType::Bool),
        });
        fb_body.blocks[fb_body.entry].instructions = vec![
            Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Float(0.5))),
            ),
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
        ];
        fb_body.blocks[fb_body.entry].terminator = Some(Terminator::Return(None));
        mir_cg.gen_mir_body(f_fb, &fb_body).unwrap();
        let ir = mir_cg.module.print_to_string().to_string();
        assert!(
            ir.contains("fcmp one"),
            "expected fcmp one in IR:
{ir}"
        );
    }

    #[test]
    fn test_v0640_bool_float_binop_uses_uitofp() {
        let context = Context::create();
        let module = context.create_module("v0640_bool_float_binop");
        let builder = context.create_builder();
        let mut cg = MirCodegen::new(&context, &module, &builder);
        let f64_ty = context.f64_type();
        let fn_ty = f64_ty.fn_type(&[context.bool_type().into(), f64_ty.into()], false);
        let f_fn = cg.module.add_function("test_bool_float", fn_ty, None);
        let entry = context.append_basic_block(f_fn, "entry");
        cg.builder.position_at_end(entry);

        let b_true = f_fn.get_nth_param(0).unwrap();
        let f_val = f_fn.get_nth_param(1).unwrap();
        let lhs_res = cg
            .gen_bin_op_with_sign(izel_mir::BinOp::Add, b_true, f_val, false, false)
            .unwrap();
        let rhs_res = cg
            .gen_bin_op_with_sign(izel_mir::BinOp::Add, f_val, b_true, false, false)
            .unwrap();
        let total = cg
            .builder
            .build_float_add(
                lhs_res.into_float_value(),
                rhs_res.into_float_value(),
                "sum",
            )
            .unwrap();
        cg.builder.build_return(Some(&total)).unwrap();

        let ir = cg.module.print_to_string().to_string();
        assert!(
            ir.contains("uitofp i1"),
            "expected uitofp i1 in IR:
{ir}"
        );
        assert!(
            !ir.contains("sitofp i1"),
            "unexpected sitofp i1 in IR:
{ir}"
        );
    }

    #[test]
    fn test_v0670_shift_preserves_lhs_width_and_signedness() {
        let context = Context::create();
        let module = context.create_module("v0670_shift_widths");
        let builder = context.create_builder();
        let mut cg = MirCodegen::new(&context, &module, &builder);
        let i8_ty = context.i8_type();
        let i32_ty = context.i32_type();
        let bool_ty = context.bool_type();
        let fn_ty = i32_ty.fn_type(&[i8_ty.into(), i32_ty.into(), bool_ty.into()], false);
        let f_fn = cg.module.add_function("test_shifts", fn_ty, None);
        let entry = context.append_basic_block(f_fn, "entry");
        cg.builder.position_at_end(entry);

        let a8 = f_fn.get_nth_param(0).unwrap();
        let a32 = f_fn.get_nth_param(1).unwrap();
        let b1 = f_fn.get_nth_param(2).unwrap();

        // i8 << i32 -> truncates shift amount to i8, keeps shl i8
        let r1 = cg
            .gen_bin_op_with_sign(izel_mir::BinOp::Shl, a8, a32, false, false)
            .unwrap();
        assert_eq!(r1.into_int_value().get_type().get_bit_width(), 8);

        // i32 >> u32 -> arithmetic shift right (ashr i32) because LHS is signed
        let r2 = cg
            .gen_bin_op_with_sign(izel_mir::BinOp::Shr, a32, a32, false, true)
            .unwrap();

        // i32 << i8 (signed rhs) -> sext rhs to i32
        let _r3 = cg
            .gen_bin_op_with_sign(izel_mir::BinOp::Shl, a32, a8, false, false)
            .unwrap();

        // i32 << u8 (unsigned rhs) -> zext rhs to i32
        let _r4 = cg
            .gen_bin_op_with_sign(izel_mir::BinOp::Shl, a32, a8, false, true)
            .unwrap();

        // i32 << i1 (bool rhs) -> zext rhs to i32
        let _r5 = cg
            .gen_bin_op_with_sign(izel_mir::BinOp::Shl, a32, b1, false, false)
            .unwrap();

        cg.builder.build_return(Some(&r2)).unwrap();
        let ir = cg.module.print_to_string().to_string();
        assert!(ir.contains("shl i8"), "expected shl i8 in IR:\n{ir}");
        assert!(ir.contains("ashr i32"), "expected ashr i32 in IR:\n{ir}");
    }

    #[test]
    fn test_v0680_shift_oob_guard_emits_safe_select() {
        let context = Context::create();
        let module = context.create_module("v0680_shift_oob");
        let builder = context.create_builder();
        let mut cg = MirCodegen::new(&context, &module, &builder);
        let i8_ty = context.i8_type();
        let i32_ty = context.i32_type();
        let fn_ty = i8_ty.fn_type(&[i8_ty.into(), i32_ty.into()], false);
        let func = cg.module.add_function("shl_oob_trunc", fn_ty, None);
        let bb = context.append_basic_block(func, "entry");
        cg.builder.position_at_end(bb);
        let lhs = func.get_nth_param(0).unwrap();
        let rhs = func.get_nth_param(1).unwrap();
        let res = cg
            .gen_bin_op_with_sign(izel_mir::BinOp::Shl, lhs, rhs, true, false)
            .unwrap();
        cg.builder.build_return(Some(&res)).unwrap();

        let ir = cg.module.print_to_string().to_string();
        assert!(
            ir.contains("shift_oob"),
            "expected shift_oob guard in IR:
{}",
            ir
        );
        assert!(
            ir.contains("shl_safe"),
            "expected shl_safe select in IR:
{}",
            ir
        );
        assert!(
            ir.contains("shl i8"),
            "expected i8 shift in IR:
{}",
            ir
        );
    }

    #[test]
    fn test_v0690_codegen_unsigned_shr_and_div_rem_guards() {
        let context = inkwell::context::Context::create();
        let module = context.create_module("v0690_shr_div");
        let builder = context.create_builder();
        let i64_ty = context.i64_type();
        let fn_ty = i64_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false);
        let func = module.add_function("u_ops", fn_ty, None);
        let bb = context.append_basic_block(func, "entry");
        builder.position_at_end(bb);
        let mut cg = MirCodegen::new(&context, &module, &builder);
        let lhs = func.get_nth_param(0).unwrap();
        let rhs = func.get_nth_param(1).unwrap();
        let r1 = cg
            .gen_bin_op_with_sign(BinOp::Shr, lhs, rhs, true, true)
            .unwrap();
        let r2 = cg
            .gen_bin_op_with_sign(BinOp::Div, r1, rhs, true, true)
            .unwrap();
        let r3 = cg
            .gen_bin_op_with_sign(BinOp::Rem, r2, rhs, true, true)
            .unwrap();
        let r4 = cg
            .gen_bin_op_with_sign(BinOp::Shr, r3, rhs, false, false)
            .unwrap();
        let _ = cg
            .gen_bin_op_with_sign(BinOp::Div, r3, rhs, false, false)
            .unwrap();
        let i8_ty = context.i8_type();
        let _ = cg
            .gen_bin_op_with_sign(
                BinOp::Div,
                i8_ty.const_int(4, false).into(),
                i8_ty.const_int(2, false).into(),
                false,
                false,
            )
            .unwrap();
        let i128_ty = context.i128_type();
        let f128 = module.add_function(
            "f128_div",
            i128_ty.fn_type(&[i128_ty.into(), i128_ty.into()], false),
            None,
        );
        let bb128 = context.append_basic_block(f128, "entry");
        cg.builder.position_at_end(bb128);
        let res128 = cg
            .gen_bin_op_with_sign(
                BinOp::Div,
                f128.get_nth_param(0).unwrap(),
                f128.get_nth_param(1).unwrap(),
                false,
                false,
            )
            .unwrap();
        cg.builder.build_return(Some(&res128)).unwrap();
        cg.builder.position_at_end(bb);
        builder.build_return(Some(&r4)).unwrap();
        let ir = module.print_to_string().to_string();
        assert!(
            ir.contains("shr_safe") && ir.contains("shr_sign_fill") && ir.contains("div_rem_safe")
        );
        assert!(ir.contains("-170141183460469231731687303715884105728"));
    }

    #[test]
    fn v0730_mixed_signed_unsigned_div_rem_uses_signed_ops() {
        let context = Context::create();
        let module = context.create_module("v0730_mixed_div_rem");
        let builder = context.create_builder();
        let i64_ty = context.i64_type();
        let fn_ty = i64_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false);
        let func = module.add_function("mixed", fn_ty, None);
        let bb = context.append_basic_block(func, "entry");
        builder.position_at_end(bb);
        let mut cg = MirCodegen::new(&context, &module, &builder);
        let lhs = func.get_nth_param(0).unwrap();
        let rhs = func.get_nth_param(1).unwrap();
        let q1 = cg
            .gen_bin_op_with_sign(BinOp::Div, lhs, rhs, false, true)
            .unwrap();
        let r1 = cg
            .gen_bin_op_with_sign(BinOp::Rem, q1, rhs, true, false)
            .unwrap();
        builder.build_return(Some(&r1)).unwrap();
        let ir = module.print_to_string().to_string();
        assert!(ir.contains("sdiv"), "expected sdiv in IR:\n{ir}");
        assert!(ir.contains("srem"), "expected srem in IR:\n{ir}");
        assert!(!ir.contains("udiv"), "unexpected udiv in IR:\n{ir}");
        assert!(!ir.contains("urem"), "unexpected urem in IR:\n{ir}");
    }

    #[test]
    fn v0750_unsigned_const_and_shift_and_io_set_last_status() {
        // 1. Direct runtime io_set_last_status + cached LLVM declaration + JIT mapping
        assert_eq!(izel_io_set_last_status(-7), -7);
        assert_eq!(izel_io_last_status(), -7);
        assert_eq!(izel_io_set_last_status(0), 0);
        assert_eq!(izel_io_last_status(), 0);

        let context = Context::create();
        let cg = Codegen::new(&context, "v0750_io_set_status", "");
        let f1 = cg.get_izel_io_set_last_status();
        let f2 = cg.get_izel_io_set_last_status();
        assert_eq!(
            f1.as_global_value().as_pointer_value(),
            f2.as_global_value().as_pointer_value()
        );
        // Add a tiny main calling izel_io_set_last_status(-42) and run via JIT to cover mapping
        let i32_ty = context.i32_type();
        let main_fn = cg
            .module
            .add_function("_iz_main", i32_ty.fn_type(&[], false), None);
        let bb = context.append_basic_block(main_fn, "entry");
        cg.builder.position_at_end(bb);
        let call = cg
            .builder
            .build_call(f1, &[i32_ty.const_int((-42i32) as u64, true).into()], "r")
            .unwrap();
        let ret = call.try_as_basic_value().basic().unwrap().into_int_value();
        cg.builder.build_return(Some(&ret)).unwrap();
        let rc = cg.run_jit().expect("run_jit");
        assert_eq!(rc, -42);
        assert_eq!(izel_io_last_status(), -42);
        assert_eq!(izel_io_set_last_status(0), 0);

        // 2. Unsigned local vs constant comparisons & shift rvalue signedness
        let mut body = MirBody::new();
        let l_u32 = izel_mir::Local(0);
        body.locals.push(izel_mir::LocalData {
            name: "u".into(),
            ty: Type::Prim(PrimType::U32),
        });
        let l_i32 = izel_mir::Local(1);
        body.locals.push(izel_mir::LocalData {
            name: "s".into(),
            ty: Type::Prim(PrimType::I32),
        });
        let l_cmp1 = izel_mir::Local(2);
        body.locals.push(izel_mir::LocalData {
            name: "c1".into(),
            ty: Type::Prim(PrimType::Bool),
        });
        let l_cmp2 = izel_mir::Local(3);
        body.locals.push(izel_mir::LocalData {
            name: "c2".into(),
            ty: Type::Prim(PrimType::Bool),
        });
        let l_cmp3 = izel_mir::Local(4);
        body.locals.push(izel_mir::LocalData {
            name: "c3".into(),
            ty: Type::Prim(PrimType::Bool),
        });
        let bb0 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![
                izel_mir::Instruction::Assign(
                    l_u32,
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(
                        100,
                    ))),
                ),
                izel_mir::Instruction::Assign(
                    l_i32,
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(1))),
                ),
                izel_mir::Instruction::Assign(
                    l_cmp1,
                    izel_mir::Rvalue::Binary(
                        BinOp::Lt,
                        izel_mir::Operand::Copy(l_u32),
                        izel_mir::Operand::Constant(izel_mir::Constant::Int(10)),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    l_cmp2,
                    izel_mir::Rvalue::Binary(
                        BinOp::Lt,
                        izel_mir::Operand::Constant(izel_mir::Constant::Int(10)),
                        izel_mir::Operand::Copy(l_u32),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    l_cmp3,
                    izel_mir::Rvalue::Binary(
                        BinOp::Lt,
                        izel_mir::Operand::Copy(l_u32),
                        izel_mir::Operand::Constant(izel_mir::Constant::Int(-1)),
                    ),
                ),
            ],
            terminator: Some(izel_mir::Terminator::Return(Some(izel_mir::Operand::Copy(
                l_cmp1,
            )))),
        });
        body.entry = bb0;

        assert!(MirCodegen::is_unsigned_rvalue(
            &izel_mir::Rvalue::Binary(
                BinOp::Shr,
                izel_mir::Operand::Copy(l_u32),
                izel_mir::Operand::Copy(l_i32),
            ),
            &body
        ));
        assert!(MirCodegen::is_unsigned_rvalue(
            &izel_mir::Rvalue::Binary(
                BinOp::Shl,
                izel_mir::Operand::Copy(l_u32),
                izel_mir::Operand::Constant(izel_mir::Constant::Int(2)),
            ),
            &body
        ));
        assert!(!MirCodegen::is_unsigned_rvalue(
            &izel_mir::Rvalue::Binary(
                BinOp::Shr,
                izel_mir::Operand::Copy(l_i32),
                izel_mir::Operand::Copy(l_u32),
            ),
            &body
        ));
        assert!(MirCodegen::is_unsigned_rvalue(
            &izel_mir::Rvalue::Binary(
                BinOp::Add,
                izel_mir::Operand::Copy(l_u32),
                izel_mir::Operand::Constant(izel_mir::Constant::Int(5)),
            ),
            &body
        ));
        assert!(!MirCodegen::is_unsigned_rvalue(
            &izel_mir::Rvalue::Binary(
                BinOp::Add,
                izel_mir::Operand::Copy(l_u32),
                izel_mir::Operand::Constant(izel_mir::Constant::Bool(true)),
            ),
            &body
        ));

        let cg2 = Codegen::new(&context, "v0750_u32_cmp_mod", "");
        let test_fn =
            cg2.module
                .add_function("u32_cmp", context.bool_type().fn_type(&[], false), None);
        let mut mcg = MirCodegen::new(&context, &cg2.module, &cg2.builder);
        mcg.gen_mir_body(test_fn, &body).expect("gen_mir_body");
        let ir2 = cg2.module.print_to_string().to_string();
        assert_eq!(ir2.matches("icmp ult").count(), 3, "IR:\n{ir2}");
        assert!(ir2.contains("mixed_cmp"), "IR:\n{ir2}");
    }

    #[test]
    fn test_v0760_shift_signedness_and_i128_constants() {
        let context = Context::create();
        let cg = Codegen::new(&context, "v0760_shift_i128", "");
        let mut body = izel_mir::MirBody::new();
        let l_i32 = izel_mir::Local(0);
        let l_u32 = izel_mir::Local(1);
        let l_shr = izel_mir::Local(2);
        let l_shl = izel_mir::Local(3);
        let l_big_pos = izel_mir::Local(4);
        let l_big_neg = izel_mir::Local(5);
        for (name, ty) in [
            ("s", Type::Prim(PrimType::I32)),
            ("u", Type::Prim(PrimType::U32)),
            ("r_shr", Type::Prim(PrimType::I32)),
            ("r_shl", Type::Prim(PrimType::U32)),
            ("big_pos", Type::Prim(PrimType::I128)),
            ("big_neg", Type::Prim(PrimType::I128)),
        ] {
            body.locals.push(izel_mir::LocalData {
                name: name.into(),
                ty,
            });
        }
        let bb0 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![
                izel_mir::Instruction::Assign(
                    l_i32,
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(
                        -16,
                    ))),
                ),
                izel_mir::Instruction::Assign(
                    l_u32,
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(2))),
                ),
                izel_mir::Instruction::Assign(
                    l_shr,
                    izel_mir::Rvalue::Binary(
                        BinOp::Shr,
                        izel_mir::Operand::Copy(l_i32),
                        izel_mir::Operand::Copy(l_u32),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    l_shl,
                    izel_mir::Rvalue::Binary(
                        BinOp::Shl,
                        izel_mir::Operand::Copy(l_u32),
                        izel_mir::Operand::Copy(l_i32),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    l_big_pos,
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(
                        i128::MAX,
                    ))),
                ),
                izel_mir::Instruction::Assign(
                    l_big_neg,
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(
                        i128::MIN,
                    ))),
                ),
            ],
            terminator: Some(izel_mir::Terminator::Return(Some(izel_mir::Operand::Copy(
                l_shr,
            )))),
        });
        body.entry = bb0;

        let test_fn =
            cg.module
                .add_function("shift_i128", context.i32_type().fn_type(&[], false), None);
        let mut mcg = MirCodegen::new(&context, &cg.module, &cg.builder);
        mcg.gen_mir_body(test_fn, &body).expect("gen_mir_body");
        let ir = cg.module.print_to_string().to_string();
        assert!(ir.contains("ashr i32"), "expected ashr in IR:\n{ir}");
        assert!(!ir.contains("lshr i32"), "unexpected lshr in IR:\n{ir}");
        assert!(ir.contains("shl i32"), "expected shl in IR:\n{ir}");
        assert!(
            ir.contains("170141183460469231731687303715884105727"),
            "expected i128::MAX in IR:\n{ir}"
        );
        assert!(
            ir.contains("-170141183460469231731687303715884105728"),
            "expected i128::MIN in IR:\n{ir}"
        );
    }

    #[test]
    fn test_v0770_u64_max_constant_and_i128_switch_int() {
        let context = Context::create();
        let cg = Codegen::new(&context, "test_v0770_u64_max_and_switch", "");
        let mut body = izel_mir::MirBody::new();
        let l_val = izel_mir::Local(0);
        let l_res = izel_mir::Local(1);
        for (name, ty) in [
            ("val", Type::Prim(PrimType::I128)),
            ("res", Type::Prim(PrimType::I32)),
        ] {
            body.locals.push(izel_mir::LocalData {
                name: name.into(),
                ty,
            });
        }
        let bb_hit = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![izel_mir::Instruction::Assign(
                l_res,
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(1))),
            )],
            terminator: Some(izel_mir::Terminator::Return(Some(izel_mir::Operand::Copy(
                l_res,
            )))),
        });
        let bb_def = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![izel_mir::Instruction::Assign(
                l_res,
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(0))),
            )],
            terminator: Some(izel_mir::Terminator::Return(Some(izel_mir::Operand::Copy(
                l_res,
            )))),
        });
        let wide_case: u128 = 1u128 << 80;
        let bb0 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![izel_mir::Instruction::Assign(
                l_val,
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(
                    u64::MAX as i128,
                ))),
            )],
            terminator: Some(izel_mir::Terminator::SwitchInt(
                izel_mir::Operand::Copy(l_val),
                vec![(wide_case, bb_hit)],
                bb_def,
            )),
        });
        body.entry = bb0;

        let test_fn =
            cg.module
                .add_function("switch_i128", context.i32_type().fn_type(&[], false), None);
        let mut mcg = MirCodegen::new(&context, &cg.module, &cg.builder);
        mcg.gen_mir_body(test_fn, &body).expect("gen_mir_body");
        let ir = cg.module.print_to_string().to_string();
        assert!(
            ir.contains("18446744073709551615"),
            "expected unsigned u64::MAX as i128 in IR:\n{ir}"
        );
        assert!(
            ir.contains("1208925819614629174706176"),
            "expected 2^80 switch case in IR:\n{ir}"
        );
    }

    #[test]
    fn test_v0780_switch_int_filters_oob_and_duplicate_keys() {
        let context = Context::create();
        let cg = Codegen::new(&context, "v0780_switch_oob", "");
        let mut body = izel_mir::MirBody::new();
        let l_x = izel_mir::Local(0);
        let l_res = izel_mir::Local(1);
        for (name, ty) in [
            ("x", Type::Prim(PrimType::U8)),
            ("res", Type::Prim(PrimType::I32)),
        ] {
            body.locals.push(izel_mir::LocalData {
                name: name.into(),
                ty,
            });
        }
        let b1 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![izel_mir::Instruction::Assign(
                l_res,
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(10))),
            )],
            terminator: Some(izel_mir::Terminator::Return(Some(izel_mir::Operand::Copy(
                l_res,
            )))),
        });
        let b2 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![izel_mir::Instruction::Assign(
                l_res,
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(20))),
            )],
            terminator: Some(izel_mir::Terminator::Return(Some(izel_mir::Operand::Copy(
                l_res,
            )))),
        });
        let b0 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![izel_mir::Instruction::Assign(
                l_x,
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(1))),
            )],
            terminator: Some(izel_mir::Terminator::SwitchInt(
                izel_mir::Operand::Copy(l_x),
                vec![
                    (257u128, b1),
                    (1u128, b1),
                    (1u128, b2),
                    ((-1i128) as u128, b1),
                    (255u128, b2),
                    ((-200i128) as u128, b2),
                ],
                b2,
            )),
        });
        body.entry = b0;

        let test_fn = cg.module.add_function(
            "switch_u8_oob",
            context.i32_type().fn_type(&[], false),
            None,
        );
        let mut mcg = MirCodegen::new(&context, &cg.module, &cg.builder);
        mcg.gen_mir_body(test_fn, &body).expect("gen_mir_body");
        let ir = cg.module.print_to_string().to_string();
        assert_eq!(ir.matches("i8 1, label").count(), 1, "IR:\n{ir}");
        assert_eq!(ir.matches("i8 -1, label").count(), 1, "IR:\n{ir}");
        // Unsigned u8 scrutinee must reject (-1i128) as u128 -> b1 and map 255u128 -> b2 (bb_1).
        assert!(ir.contains("i8 -1, label %bb2"), "IR:\n{ir}");
    }

    #[test]
    fn test_v0800_switch_int_signed_i8_rejects_oob_positive_and_negative() {
        let context = Context::create();
        let cg = Codegen::new(&context, "v0800_switch_i8", "");
        let mut body = izel_mir::MirBody::new();
        let l_x = izel_mir::Local(0);
        let l_res = izel_mir::Local(1);
        for (name, ty) in [
            ("x", Type::Prim(PrimType::I8)),
            ("res", Type::Prim(PrimType::I32)),
        ] {
            body.locals.push(izel_mir::LocalData {
                name: name.into(),
                ty,
            });
        }
        let b1 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![izel_mir::Instruction::Assign(
                l_res,
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(10))),
            )],
            terminator: Some(izel_mir::Terminator::Return(Some(izel_mir::Operand::Copy(
                l_res,
            )))),
        });
        let b2 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![izel_mir::Instruction::Assign(
                l_res,
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(20))),
            )],
            terminator: Some(izel_mir::Terminator::Return(Some(izel_mir::Operand::Copy(
                l_res,
            )))),
        });
        let b0 = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![izel_mir::Instruction::Assign(
                l_x,
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(-1))),
            )],
            terminator: Some(izel_mir::Terminator::SwitchInt(
                izel_mir::Operand::Copy(l_x),
                vec![
                    (128u128, b2),
                    ((-129i128) as u128, b2),
                    ((-1i128) as u128, b1),
                    (127u128, b2),
                ],
                b2,
            )),
        });
        body.entry = b0;

        let test_fn = cg.module.add_function(
            "switch_i8_signed",
            context.i32_type().fn_type(&[], false),
            None,
        );
        let mut mcg = MirCodegen::new(&context, &cg.module, &cg.builder);
        mcg.gen_mir_body(test_fn, &body).expect("gen_mir_body");
        let ir = cg.module.print_to_string().to_string();
        assert!(ir.contains("i8 -1, label %bb1"), "IR:\n{ir}");
        assert!(ir.contains("i8 127, label %bb2"), "IR:\n{ir}");
        assert!(!ir.contains("i8 -128,"), "IR:\n{ir}");
    }

    #[test]
    fn test_v0840_codegen_constant_bytes_preserves_raw_high_bytes() {
        let context = Context::create();
        let cg = Codegen::new(&context, "v0840_bytes", "");
        let fn_type = context.void_type().fn_type(&[], false);
        let func = cg.module.add_function("f", fn_type, None);
        let bb = context.append_basic_block(func, "entry");
        cg.builder.position_at_end(bb);
        let body = MirBody::new();
        let mut mir_cg = MirCodegen::new(&context, &cg.module, &cg.builder);
        let _val = mir_cg.gen_operand(&Operand::Constant(Constant::Bytes(vec![0x80, 0xff])), &body);
        let _nil_val = mir_cg.gen_operand(&Operand::Constant(Constant::Nil), &body);
        let ir = cg.module.print_to_string().to_string();
        assert!(ir.contains(r#"c"\80\FF\00""#), "IR:\n{ir}");
    }

    #[test]
    fn test_v0900_codegen_nil_comparisons_do_not_conflate_zero() {
        let context = Context::create();
        let cg = Codegen::new(&context, "nil_cmp_test", "");
        let mut body = izel_mir::MirBody::new();
        let locals_spec = [
            ("i", Type::Prim(PrimType::I32)),
            ("f", Type::Prim(PrimType::F64)),
            ("o", Type::Optional(Box::new(Type::Prim(PrimType::I32)))),
            ("b1", Type::Prim(PrimType::Bool)),
            ("b2", Type::Prim(PrimType::Bool)),
            ("b3", Type::Prim(PrimType::Bool)),
            ("b4", Type::Prim(PrimType::Bool)),
            ("b5", Type::Prim(PrimType::Bool)),
            ("b6", Type::Prim(PrimType::Bool)),
        ];
        for (name, ty) in locals_spec {
            body.locals.push(izel_mir::LocalData {
                name: name.into(),
                ty,
            });
        }
        let l_i32 = izel_mir::Local(0);
        let l_f64 = izel_mir::Local(1);
        let l_opt = izel_mir::Local(2);
        let b1 = izel_mir::Local(3);
        let b2 = izel_mir::Local(4);
        let b3 = izel_mir::Local(5);
        let b4 = izel_mir::Local(6);
        let b5 = izel_mir::Local(7);
        let b6 = izel_mir::Local(8);
        let entry = body.blocks.add_node(izel_mir::BasicBlock {
            instructions: vec![
                izel_mir::Instruction::Assign(
                    l_i32,
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(0))),
                ),
                izel_mir::Instruction::Assign(
                    l_f64,
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Float(
                        0.0,
                    ))),
                ),
                izel_mir::Instruction::Assign(
                    l_opt,
                    izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Nil)),
                ),
                izel_mir::Instruction::Assign(
                    b1,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Eq,
                        izel_mir::Operand::Constant(izel_mir::Constant::Nil),
                        izel_mir::Operand::Constant(izel_mir::Constant::Nil),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    b2,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Eq,
                        izel_mir::Operand::Constant(izel_mir::Constant::Int(0)),
                        izel_mir::Operand::Constant(izel_mir::Constant::Nil),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    b3,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Eq,
                        izel_mir::Operand::Copy(l_i32),
                        izel_mir::Operand::Constant(izel_mir::Constant::Nil),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    b4,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Ne,
                        izel_mir::Operand::Copy(l_f64),
                        izel_mir::Operand::Constant(izel_mir::Constant::Nil),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    b5,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Eq,
                        izel_mir::Operand::Copy(l_opt),
                        izel_mir::Operand::Constant(izel_mir::Constant::Nil),
                    ),
                ),
                izel_mir::Instruction::Assign(
                    b6,
                    izel_mir::Rvalue::Binary(
                        izel_mir::BinOp::Eq,
                        izel_mir::Operand::Constant(izel_mir::Constant::Nil),
                        izel_mir::Operand::Copy(l_opt),
                    ),
                ),
            ],
            terminator: Some(izel_mir::Terminator::Return(Some(izel_mir::Operand::Copy(
                b4,
            )))),
        });
        body.entry = entry;
        let test_fn =
            cg.module
                .add_function("f_nil_cmp", context.bool_type().fn_type(&[], false), None);
        let mut mcg = MirCodegen::new(&context, &cg.module, &cg.builder);
        mcg.gen_mir_body(test_fn, &body)
            .expect("codegen nil comparisons");
        // Also exercise Void local vs Constant::Nil directly via gen_rvalue.
        let mut void_body = izel_mir::MirBody::new();
        void_body.locals.push(izel_mir::LocalData {
            name: "v".into(),
            ty: Type::Prim(PrimType::Void),
        });
        let rv_void = mcg
            .gen_rvalue(
                &izel_mir::Rvalue::Binary(
                    izel_mir::BinOp::Ne,
                    izel_mir::Operand::Constant(izel_mir::Constant::Nil),
                    izel_mir::Operand::Copy(izel_mir::Local(0)),
                ),
                &void_body,
            )
            .expect("void local != nil");
        assert!(rv_void.is_int_value());
        let ir = cg.module.print_to_string().to_string();
        assert!(
            ir.contains("store i1 true, ptr %b4"),
            "f64(0.0) != nil must fold to true: {ir}"
        );
        assert!(
            ir.contains("store i1 false, ptr %b3"),
            "i32(0) == nil must fold to false: {ir}"
        );
        assert!(
            ir.contains("store i1 true, ptr %b1"),
            "nil == nil must fold to true: {ir}"
        );
    }

    #[test]
    fn test_v0910_optional_tagged_struct_phi_coercion_and_raw_string() {
        use izel_mir::{
            BasicBlock, BinOp, Constant, ControlFlow, Instruction, Local, LocalData, MirBody,
            Operand, Rvalue, Terminator,
        };
        use izel_typeck::type_system::{PrimType, Type};

        // 1. Raw backtick string returns verbatim without escape decoding
        assert_eq!(decode_izel_string_literal("`a\\nb`"), "a\\nb");

        let context = Context::create();
        // 2. Optional<Void> falls back to i32 payload in llvm_type_static
        let opt_void_ty = llvm_type_static(
            &context,
            &Type::Optional(Box::new(Type::Prim(PrimType::Void))),
        )
        .unwrap();
        assert!(opt_void_ty.is_struct_type());

        let cg = Codegen::new(&context, "v0910_opt_phi", "");
        let mut mcg = MirCodegen::new(&context, &cg.module, &cg.builder);
        // 3. Optional<i64> & Optional<f64> assign (Nil, widen i32->i64, trunc i128->i64, same i64, f64, copy struct) + == nil / != nil
        let mut body = MirBody::new();
        let l_opt_i64 = Local(0);
        let l_opt_i64_copy = Local(1);
        let l_opt_f64 = Local(2);
        let l_i32 = Local(3);
        let l_i128 = Local(4);
        let l_i64 = Local(5);
        let l_f64 = Local(6);
        let l_eq = Local(7);
        let l_ne = Local(8);
        body.locals = vec![
            LocalData {
                name: "opt_i64".into(),
                ty: Type::Optional(Box::new(Type::Prim(PrimType::I64))),
            },
            LocalData {
                name: "opt_i64_copy".into(),
                ty: Type::Optional(Box::new(Type::Prim(PrimType::I64))),
            },
            LocalData {
                name: "opt_f64".into(),
                ty: Type::Optional(Box::new(Type::Prim(PrimType::F64))),
            },
            LocalData {
                name: "v32".into(),
                ty: Type::Prim(PrimType::I32),
            },
            LocalData {
                name: "v128".into(),
                ty: Type::Prim(PrimType::I128),
            },
            LocalData {
                name: "v64".into(),
                ty: Type::Prim(PrimType::I64),
            },
            LocalData {
                name: "vf64".into(),
                ty: Type::Prim(PrimType::F64),
            },
            LocalData {
                name: "eq".into(),
                ty: Type::Prim(PrimType::Bool),
            },
            LocalData {
                name: "ne".into(),
                ty: Type::Prim(PrimType::Bool),
            },
        ];
        body.blocks[body.entry].instructions = vec![
            Instruction::Assign(l_i32, Rvalue::Use(Operand::Constant(Constant::Int(0)))),
            Instruction::Assign(
                l_i128,
                Rvalue::Use(Operand::Constant(Constant::Int(
                    170_141_183_460_469_231_731_687_303_715_884_105_727,
                ))),
            ),
            Instruction::Assign(l_i64, Rvalue::Use(Operand::Constant(Constant::Int(42)))),
            Instruction::Assign(l_f64, Rvalue::Use(Operand::Constant(Constant::Float(3.5)))),
            Instruction::Assign(l_opt_i64, Rvalue::Use(Operand::Constant(Constant::Nil))),
            Instruction::Assign(l_opt_i64, Rvalue::Use(Operand::Copy(l_i32))),
            Instruction::Assign(l_opt_i64, Rvalue::Use(Operand::Copy(l_i64))),
            Instruction::Assign(l_opt_i64_copy, Rvalue::Use(Operand::Copy(l_opt_i64))),
            Instruction::Assign(l_opt_f64, Rvalue::Use(Operand::Copy(l_f64))),
            Instruction::Assign(
                l_eq,
                Rvalue::Binary(
                    BinOp::Eq,
                    Operand::Copy(l_opt_i64_copy),
                    Operand::Constant(Constant::Nil),
                ),
            ),
            Instruction::Assign(
                l_ne,
                Rvalue::Binary(
                    BinOp::Ne,
                    Operand::Copy(l_opt_i64_copy),
                    Operand::Constant(Constant::Nil),
                ),
            ),
        ];
        body.blocks[body.entry].terminator = Some(Terminator::Return(Some(Operand::Copy(l_ne))));
        let fn_ty = context.bool_type().fn_type(&[], false);
        let f = cg.module.add_function("opt_test", fn_ty, None);
        mcg.gen_mir_body(f, &body).unwrap();

        // 4. Phi incoming width coercions (bool zext, u8 zext, i8 sext, i64 trunc -> i32, plus f64 phi, plus Assert splitting pred BB)
        let mut pbody = MirBody::new();
        pbody.locals = vec![
            LocalData {
                name: "b".into(),
                ty: Type::Prim(PrimType::Bool),
            },
            LocalData {
                name: "u".into(),
                ty: Type::Prim(PrimType::U8),
            },
            LocalData {
                name: "s".into(),
                ty: Type::Prim(PrimType::I8),
            },
            LocalData {
                name: "w".into(),
                ty: Type::Prim(PrimType::I64),
            },
            LocalData {
                name: "phi_i32".into(),
                ty: Type::Prim(PrimType::I32),
            },
            LocalData {
                name: "fl".into(),
                ty: Type::Prim(PrimType::F64),
            },
            LocalData {
                name: "phi_f64".into(),
                ty: Type::Prim(PrimType::F64),
            },
        ];
        let b1 = pbody.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(
                    Local(0),
                    Rvalue::Use(Operand::Constant(Constant::Bool(true))),
                ),
                Instruction::Assign(
                    Local(5),
                    Rvalue::Use(Operand::Constant(Constant::Float(1.0))),
                ),
                Instruction::Assert(Operand::Constant(Constant::Bool(true)), "ok".into()),
            ],
            terminator: None,
        });
        let b2 = pbody.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(7)))),
                Instruction::Assign(
                    Local(5),
                    Rvalue::Use(Operand::Constant(Constant::Float(2.0))),
                ),
            ],
            terminator: None,
        });
        let b3 = pbody.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(2), Rvalue::Use(Operand::Constant(Constant::Int(-3)))),
                Instruction::Assign(
                    Local(5),
                    Rvalue::Use(Operand::Constant(Constant::Float(3.0))),
                ),
            ],
            terminator: None,
        });
        let b4 = pbody.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Assign(Local(3), Rvalue::Use(Operand::Constant(Constant::Int(99)))),
                Instruction::Assign(
                    Local(5),
                    Rvalue::Use(Operand::Constant(Constant::Float(4.0))),
                ),
            ],
            terminator: None,
        });
        let join = pbody.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Phi(
                    Local(4),
                    vec![
                        (b1, Local(0)),
                        (b2, Local(1)),
                        (b3, Local(2)),
                        (b4, Local(3)),
                    ],
                ),
                Instruction::Phi(
                    Local(6),
                    vec![
                        (b1, Local(5)),
                        (b2, Local(5)),
                        (b3, Local(5)),
                        (b4, Local(5)),
                    ],
                ),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(4))))),
        });
        pbody.blocks[pbody.entry].terminator = Some(Terminator::SwitchInt(
            Operand::Constant(Constant::Int(0)),
            vec![(0, b1), (1, b2), (2, b3)],
            b4,
        ));
        for &(src_b, dst_b) in &[
            (pbody.entry, b1),
            (pbody.entry, b2),
            (pbody.entry, b3),
            (pbody.entry, b4),
        ] {
            pbody
                .blocks
                .add_edge(src_b, dst_b, ControlFlow::Conditional(true));
        }
        for &src_b in &[b1, b2, b3, b4] {
            pbody.blocks[src_b].terminator = Some(Terminator::Goto(join));
            pbody
                .blocks
                .add_edge(src_b, join, ControlFlow::Unconditional);
        }
        let pfn_ty = context.i32_type().fn_type(&[], false);
        let pf = cg.module.add_function("phi_coerce_test", pfn_ty, None);
        mcg.gen_mir_body(pf, &pbody).unwrap();
        let ir = cg.module.print_to_string().to_string();
        assert!(
            ir.contains("phi_zext") && ir.contains("phi_sext") && ir.contains("phi_trunc"),
            "{ir}"
        );
        assert!(
            ir.contains("opt_sext") && ir.contains("opt_is_some"),
            "{ir}"
        );
        // Verify implicit narrowing into Optional payload returns an explicit error
        let mut narrow_body = MirBody::new();
        narrow_body.locals = vec![
            LocalData {
                name: "w128".into(),
                ty: Type::Prim(PrimType::I128),
            },
            LocalData {
                name: "o64".into(),
                ty: Type::Optional(Box::new(Type::Prim(PrimType::I64))),
            },
        ];
        narrow_body.blocks[narrow_body.entry].instructions = vec![
            Instruction::Assign(
                Local(0),
                Rvalue::Use(Operand::Constant(Constant::Int(
                    170_141_183_460_469_231_731_687_303_715_884_105_727,
                ))),
            ),
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(0)))),
        ];
        let nfn = cg.module.add_function(
            "opt_narrow_err_test",
            context.void_type().fn_type(&[], false),
            None,
        );
        assert!(mcg.gen_mir_body(nfn, &narrow_body).is_err());
        unsafe {
            nfn.delete();
        }
        assert!(
            cg.module.verify().is_ok(),
            "LLVM module verify failed:\n{ir}"
        );
        let mut fbody = izel_mir::MirBody::new();
        fbody.locals = vec![izel_mir::LocalData {
            name: "of".into(),
            ty: izel_typeck::type_system::Type::Optional(Box::new(
                izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::F64),
            )),
        }];
        let fb = fbody.entry;
        fbody.blocks[fb]
            .instructions
            .push(izel_mir::Instruction::Assign(
                izel_mir::Local(0),
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Float(1.5))),
            ));
        fbody.blocks[fb].terminator = Some(izel_mir::Terminator::Return(None));
        let ffn = cg.module.add_function(
            "opt_f64_test",
            context.void_type().fn_type(&[], false),
            None,
        );
        let mut fmir = MirCodegen::new(&context, &cg.module, &cg.builder);
        fmir.gen_mir_body(ffn, &fbody).unwrap();

        // Pointer local == nil falls through nil_match = None to gen_bin_op_with_sign
        let mut ptr_body = izel_mir::MirBody::new();
        ptr_body.locals = vec![
            izel_mir::LocalData {
                name: "p".into(),
                ty: izel_typeck::type_system::Type::Pointer(
                    Box::new(izel_typeck::type_system::Type::Prim(
                        izel_typeck::type_system::PrimType::I32,
                    )),
                    false,
                    izel_typeck::type_system::Lifetime::Static,
                ),
            },
            izel_mir::LocalData {
                name: "eq".into(),
                ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::Bool),
            },
        ];
        let pb = ptr_body.entry;
        ptr_body.blocks[pb]
            .instructions
            .push(izel_mir::Instruction::Assign(
                izel_mir::Local(1),
                izel_mir::Rvalue::Binary(
                    izel_mir::BinOp::Eq,
                    izel_mir::Operand::Copy(izel_mir::Local(0)),
                    izel_mir::Operand::Constant(izel_mir::Constant::Nil),
                ),
            ));
        ptr_body.blocks[pb].terminator = Some(izel_mir::Terminator::Return(Some(
            izel_mir::Operand::Copy(izel_mir::Local(1)),
        )));
        let pnil_fn = cg.module.add_function(
            "ptr_nil_eq_test",
            context.bool_type().fn_type(&[], false),
            None,
        );
        let mut pmir = MirCodegen::new(&context, &cg.module, &cg.builder);
        pmir.gen_mir_body(pnil_fn, &ptr_body).unwrap();
    }

    #[test]
    fn test_v0920_optional_unsigned_zext_phi_ptr_int_and_guards() {
        use izel_mir::{
            BasicBlock, Constant, ControlFlow, Instruction, Local, LocalData, MirBody, Operand,
            Rvalue, Terminator,
        };
        use izel_typeck::type_system::{Lifetime, PrimType, Type};

        let ctx = Context::create();
        let cg = Codegen::new(&ctx, "v0920_opt_phi", "");
        let mut mcg = MirCodegen::new(&ctx, &cg.module, &cg.builder);

        let mut body = MirBody::new();
        body.locals = vec![
            LocalData {
                name: "ret".into(),
                ty: Type::Prim(PrimType::I64),
            }, // 0
            LocalData {
                name: "u8v".into(),
                ty: Type::Prim(PrimType::U8),
            }, // 1
            LocalData {
                name: "opt_u32".into(),
                ty: Type::Optional(Box::new(Type::Prim(PrimType::U32))),
            }, // 2
            LocalData {
                name: "opt_i64".into(),
                ty: Type::Optional(Box::new(Type::Prim(PrimType::I64))),
            }, // 3
            LocalData {
                name: "b".into(),
                ty: Type::Prim(PrimType::Bool),
            }, // 4
            LocalData {
                name: "f".into(),
                ty: Type::Prim(PrimType::F64),
            }, // 5
            LocalData {
                name: "ptr_phi".into(),
                ty: Type::Pointer(Box::new(Type::Prim(PrimType::I8)), false, Lifetime::Static),
            }, // 6
            LocalData {
                name: "int_phi".into(),
                ty: Type::Prim(PrimType::I64),
            }, // 7
            LocalData {
                name: "p_src".into(),
                ty: Type::Pointer(Box::new(Type::Prim(PrimType::I8)), false, Lifetime::Static),
            }, // 8
            LocalData {
                name: "i_src".into(),
                ty: Type::Prim(PrimType::I64),
            }, // 9
        ];

        let bb0 = body.entry;
        let bb1 = body.blocks.add_node(BasicBlock {
            instructions: vec![
                Instruction::Phi(Local(6), vec![(bb0, Local(9))]),
                Instruction::Phi(Local(7), vec![(bb0, Local(8))]),
                Instruction::Assign(Local(0), Rvalue::Use(Operand::Constant(Constant::Int(0)))),
            ],
            terminator: Some(Terminator::Return(Some(Operand::Copy(Local(0))))),
        });
        body.blocks.add_edge(bb0, bb1, ControlFlow::Unconditional);

        body.blocks[bb0].instructions = vec![
            Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(200)))),
            Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(1)))),
            Instruction::Assign(
                Local(4),
                Rvalue::Use(Operand::Constant(Constant::Bool(true))),
            ),
            Instruction::Assign(Local(3), Rvalue::Use(Operand::Copy(Local(4)))),
            Instruction::Assign(
                Local(5),
                Rvalue::Use(Operand::Constant(Constant::Float(1.5))),
            ),
            Instruction::Assign(Local(9), Rvalue::Use(Operand::Constant(Constant::Int(0)))),
        ];
        body.blocks[bb0].terminator = Some(Terminator::Goto(bb1));

        let fn_ty = ctx.i64_type().fn_type(&[], false);
        let f = cg.module.add_function("v0920_opt_fn", fn_ty, None);
        mcg.gen_mir_body(f, &body).unwrap();
        cg.module.verify().expect("valid LLVM IR");
        let ir = cg.module.print_to_string().to_string();
        assert!(ir.contains("opt_zext"), "expected opt_zext in IR:\n{ir}");
        assert!(
            ir.contains("phi_inttoptr"),
            "expected phi_inttoptr in IR:\n{ir}"
        );
        assert!(
            ir.contains("phi_ptrtoint"),
            "expected phi_ptrtoint in IR:\n{ir}"
        );
    }
    #[test]
    fn test_v0930_optional_mismatch_phi_mismatch_and_ptr_nil_cmp() {
        use izel_mir::{BasicBlock, ControlFlow, LocalData};
        let ctx = Context::create();

        // 1. Mismatched Optional payload returns Err instead of invalid LLVM store
        {
            let cg = Codegen::new(&ctx, "v0930_opt_err", "");
            let mut mcg = MirCodegen::new(&ctx, &cg.module, &cg.builder);
            let mut body = MirBody::new();
            body.locals = vec![
                LocalData {
                    name: "ret".into(),
                    ty: Type::Prim(PrimType::I64),
                },
                LocalData {
                    name: "opt".into(),
                    ty: Type::Optional(Box::new(Type::Prim(PrimType::I64))),
                },
                LocalData {
                    name: "flt".into(),
                    ty: Type::Prim(PrimType::F64),
                },
            ];
            let bb0 = body.entry;
            body.blocks[bb0].instructions = vec![
                Instruction::Assign(
                    Local(2),
                    Rvalue::Use(Operand::Constant(Constant::Float(1.5))),
                ),
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Copy(Local(2)))),
            ];
            body.blocks[bb0].terminator = Some(Terminator::Return(Some(Operand::Constant(
                Constant::Int(0),
            ))));
            let f = cg
                .module
                .add_function("opt_err_fn", ctx.i64_type().fn_type(&[], false), None);
            let err = mcg.gen_mir_body(f, &body).unwrap_err();
            assert!(err.to_string().contains("Optional payload type mismatch"));
        }

        // 2. Incompatible PHI incoming type (f64 into i64 PHI) returns Err
        {
            let cg = Codegen::new(&ctx, "v0930_phi_err", "");
            let mut mcg = MirCodegen::new(&ctx, &cg.module, &cg.builder);
            let mut body = MirBody::new();
            body.locals = vec![
                LocalData {
                    name: "ret".into(),
                    ty: Type::Prim(PrimType::I64),
                },
                LocalData {
                    name: "dst".into(),
                    ty: Type::Prim(PrimType::I64),
                },
                LocalData {
                    name: "flt".into(),
                    ty: Type::Prim(PrimType::F64),
                },
            ];
            let bb0 = body.entry;
            let bb1 = body.blocks.add_node(BasicBlock {
                instructions: vec![Instruction::Phi(Local(1), vec![(bb0, Local(2))])],
                terminator: Some(Terminator::Return(Some(Operand::Constant(Constant::Int(
                    0,
                ))))),
            });
            body.blocks.add_edge(bb0, bb1, ControlFlow::Unconditional);
            body.blocks[bb0].instructions = vec![Instruction::Assign(
                Local(2),
                Rvalue::Use(Operand::Constant(Constant::Float(2.5))),
            )];
            body.blocks[bb0].terminator = Some(Terminator::Goto(bb1));
            let f = cg
                .module
                .add_function("phi_err_fn", ctx.i64_type().fn_type(&[], false), None);
            let err = mcg.gen_mir_body(f, &body).unwrap_err();
            assert!(err.to_string().contains("PHI incoming type mismatch"));
        }

        // 3. Pointer == nil and Pointer != nil emit icmp eq/ne ptr null and verify cleanly
        {
            let cg = Codegen::new(&ctx, "v0930_ptr_nil", "");
            let mut mcg = MirCodegen::new(&ctx, &cg.module, &cg.builder);
            let mut body = MirBody::new();
            body.locals = vec![
                LocalData {
                    name: "ret".into(),
                    ty: Type::Prim(PrimType::I64),
                },
                LocalData {
                    name: "p".into(),
                    ty: Type::Pointer(Box::new(Type::Prim(PrimType::I8)), false, Lifetime::Static),
                },
                LocalData {
                    name: "is_eq".into(),
                    ty: Type::Prim(PrimType::Bool),
                },
                LocalData {
                    name: "is_ne".into(),
                    ty: Type::Prim(PrimType::Bool),
                },
            ];
            let bb0 = body.entry;
            body.blocks[bb0].instructions = vec![
                Instruction::Assign(
                    Local(2),
                    Rvalue::Binary(
                        BinOp::Eq,
                        Operand::Copy(Local(1)),
                        Operand::Constant(Constant::Nil),
                    ),
                ),
                Instruction::Assign(
                    Local(3),
                    Rvalue::Binary(
                        BinOp::Ne,
                        Operand::Constant(Constant::Nil),
                        Operand::Copy(Local(1)),
                    ),
                ),
            ];
            body.blocks[bb0].terminator = Some(Terminator::Return(Some(Operand::Constant(
                Constant::Int(0),
            ))));
            let f = cg
                .module
                .add_function("ptr_nil_fn", ctx.i64_type().fn_type(&[], false), None);
            mcg.gen_mir_body(f, &body).unwrap();
            cg.module.verify().expect("valid LLVM IR for ptr nil cmp");
            let ir = cg.module.print_to_string().to_string();
            assert!(
                ir.contains("ptr_is_nil"),
                "expected ptr_is_nil in IR:
{ir}"
            );
            assert!(
                ir.contains("ptr_is_not_nil"),
                "expected ptr_is_not_nil in IR:
{ir}"
            );
        }
        {
            let ctx = Context::create();
            let cg = Codegen::new(&ctx, "v0930_adt_nil", "");
            let mut mcg = MirCodegen::new(&ctx, &cg.module, &cg.builder);
            let mut body = MirBody::new();
            let bb0 = body.entry;
            body.locals.push(LocalData {
                ty: Type::Prim(PrimType::I64),
                name: String::new(),
            });
            body.locals.push(LocalData {
                ty: Type::Adt(izel_resolve::DefId(0)),
                name: String::new(),
            });
            body.locals.push(LocalData {
                ty: Type::Prim(PrimType::Bool),
                name: String::new(),
            });
            body.blocks[bb0].instructions = vec![Instruction::Assign(
                Local(2),
                Rvalue::Binary(
                    BinOp::Eq,
                    Operand::Copy(Local(1)),
                    Operand::Constant(Constant::Nil),
                ),
            )];
            body.blocks[bb0].terminator = Some(Terminator::Return(Some(Operand::Constant(
                Constant::Int(0),
            ))));
            let f = cg
                .module
                .add_function("adt_nil_fn", ctx.i64_type().fn_type(&[], false), None);
            let _ = mcg.gen_mir_body(f, &body);
        }
        // v0.94.0: Optional widening uses source signedness (i8 -> ?u64 uses sext, u8 -> ?i64 uses zext)
        // and PrimType::None == nil folds to true.
        {
            let ctx = Context::create();
            let cg = Codegen::new(&ctx, "v0940_opt_sign_and_none_nil", "");
            let mut mcg = MirCodegen::new(&ctx, &cg.module, &cg.builder);
            let mut body = MirBody::new();
            let bb0 = body.entry;
            body.locals.push(LocalData {
                ty: Type::Prim(PrimType::I64),
                name: String::new(),
            });
            body.locals.push(LocalData {
                ty: Type::Prim(PrimType::I8),
                name: "s8".to_string(),
            });
            body.locals.push(LocalData {
                ty: Type::Optional(Box::new(Type::Prim(PrimType::U64))),
                name: "opt_u64".to_string(),
            });
            body.locals.push(LocalData {
                ty: Type::Prim(PrimType::U8),
                name: "u8v".to_string(),
            });
            body.locals.push(LocalData {
                ty: Type::Optional(Box::new(Type::Prim(PrimType::I64))),
                name: "opt_i64".to_string(),
            });
            body.locals.push(LocalData {
                ty: Type::Prim(PrimType::None),
                name: "none_v".to_string(),
            });
            body.locals.push(LocalData {
                ty: Type::Prim(PrimType::Bool),
                name: "is_nil".to_string(),
            });
            body.blocks[bb0].instructions = vec![
                Instruction::Assign(Local(1), Rvalue::Use(Operand::Constant(Constant::Int(-1)))),
                Instruction::Assign(Local(2), Rvalue::Use(Operand::Copy(Local(1)))),
                Instruction::Assign(Local(3), Rvalue::Use(Operand::Constant(Constant::Int(250)))),
                Instruction::Assign(Local(4), Rvalue::Use(Operand::Copy(Local(3)))),
                Instruction::Assign(
                    Local(6),
                    Rvalue::Binary(
                        BinOp::Eq,
                        Operand::Copy(Local(5)),
                        Operand::Constant(Constant::Nil),
                    ),
                ),
            ];
            body.blocks[bb0].terminator = Some(Terminator::Return(Some(Operand::Constant(
                Constant::Int(0),
            ))));
            let f = cg.module.add_function(
                "opt_sign_none_nil",
                ctx.i64_type().fn_type(&[], false),
                None,
            );
            mcg.gen_mir_body(f, &body).expect("v0940 mir codegen");
            let wb1 = cg.get_izel_net_tcp_write_bytes();
            let wb2 = cg.get_izel_net_tcp_write_bytes();
            assert_eq!(wb1, wb2);
            let ir = cg.emit_llvm_ir();
            assert!(
                ir.contains("opt_sext"),
                "expected opt_sext for i8 -> ?u64: {ir}"
            );
            assert!(
                ir.contains("opt_zext"),
                "expected opt_zext for u8 -> ?i64: {ir}"
            );
            assert!(
                ir.contains("store i1 true"),
                "expected PrimType::None == nil to fold true: {ir}"
            );
        }
    }

    #[test]
    fn test_v0950_is_unsigned_rvalue_unary_ops() {
        let mut body = izel_mir::MirBody::new();
        body.locals.push(izel_mir::LocalData {
            name: "u".to_string(),
            ty: Type::Prim(PrimType::U32),
        });
        let op = izel_mir::Operand::Copy(izel_mir::Local(0));
        assert!(!MirCodegen::is_unsigned_rvalue(
            &izel_mir::Rvalue::Unary(izel_mir::UnOp::Neg, op.clone()),
            &body
        ));
        assert!(MirCodegen::is_unsigned_rvalue(
            &izel_mir::Rvalue::Unary(izel_mir::UnOp::Not, op),
            &body
        ));
    }

    #[test]
    fn test_v0960_codegen_cast_array_narrowing_opt_float_and_debug_spans() {
        // is_unsigned_rvalue on Rvalue::Cast inspects source operand signedness
        let mut body = izel_mir::MirBody::new();
        body.locals.push(izel_mir::LocalData {
            name: "u".to_string(),
            ty: Type::Prim(PrimType::U32),
        });
        body.locals.push(izel_mir::LocalData {
            name: "s".to_string(),
            ty: Type::Prim(PrimType::I32),
        });
        assert!(!MirCodegen::is_unsigned_rvalue(
            &izel_mir::Rvalue::Cast(
                izel_mir::Operand::Copy(izel_mir::Local(0)),
                Type::Prim(PrimType::I64),
            ),
            &body
        ));
        assert!(MirCodegen::is_unsigned_rvalue(
            &izel_mir::Rvalue::Cast(
                izel_mir::Operand::Copy(izel_mir::Local(1)),
                Type::Prim(PrimType::U64),
            ),
            &body
        ));

        // End-to-end MIR codegen for Rvalue::Cast, Rvalue::Array (non-empty + empty), and debug_ctx instr_spans
        let ctx = Context::create();
        let module = ctx.create_module("v0960_cov");
        let builder = ctx.create_builder();
        let mut cg = MirCodegen::new(&ctx, &module, &builder);
        let mut mir = izel_mir::MirBody::new();
        mir.arg_count = 1;
        mir.locals.push(izel_mir::LocalData {
            name: "x".to_string(),
            ty: Type::Prim(PrimType::I64),
        });
        mir.locals.push(izel_mir::LocalData {
            name: "c".to_string(),
            ty: Type::Prim(PrimType::I32),
        });
        mir.locals.push(izel_mir::LocalData {
            name: "arr1".to_string(),
            ty: Type::Slice(Box::new(Type::Prim(PrimType::I64))),
        });
        mir.locals.push(izel_mir::LocalData {
            name: "arr0".to_string(),
            ty: Type::Slice(Box::new(Type::Prim(PrimType::I64))),
        });
        mir.blocks[mir.entry].instructions = vec![
            izel_mir::Instruction::Assign(
                izel_mir::Local(1),
                izel_mir::Rvalue::Cast(
                    izel_mir::Operand::Copy(izel_mir::Local(0)),
                    Type::Prim(PrimType::I32),
                ),
            ),
            izel_mir::Instruction::Assign(
                izel_mir::Local(2),
                izel_mir::Rvalue::Array(vec![
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(10)),
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(20)),
                ]),
            ),
            izel_mir::Instruction::Assign(izel_mir::Local(3), izel_mir::Rvalue::Array(vec![])),
        ];
        mir.blocks[mir.entry].terminator = Some(izel_mir::Terminator::Return(Some(
            izel_mir::Operand::Copy(izel_mir::Local(1)),
        )));
        mir.instr_spans.insert((mir.entry, 0), 5);
        let fn_ty1 = ctx.i32_type().fn_type(&[ctx.i64_type().into()], false);
        let fn1 = module.add_function("f_cast_arr", fn_ty1, None);
        let dbg = debug_info::DebugEmitter::new(&ctx, &module, "test.iz", ".", false);
        let (sp, _loc) = dbg.attach_function(
            &ctx,
            fn1,
            "f_cast_arr",
            "f_cast_arr",
            1,
            1,
            &Type::Prim(PrimType::I32),
            &[&Type::Prim(PrimType::I64)],
        );
        cg.debug_ctx = Some((
            &dbg,
            sp,
            1,
            1,
            "forge f_cast_arr(x: i64) -> i32 { x as i32 }",
        ));
        cg.gen_mir_body(fn1, &mir).expect("valid cast/array body");
        cg.debug_ctx = None;
        dbg.finalize();

        // Implicit narrowing assignment without Rvalue::Cast -> Err (L1714-1719)
        let mut bad_mir = izel_mir::MirBody::new();
        bad_mir.arg_count = 1;
        bad_mir.locals.push(izel_mir::LocalData {
            name: "x".to_string(),
            ty: Type::Prim(PrimType::I64),
        });
        bad_mir.locals.push(izel_mir::LocalData {
            name: "y".to_string(),
            ty: Type::Prim(PrimType::I32),
        });
        bad_mir.blocks[bad_mir.entry].instructions = vec![izel_mir::Instruction::Assign(
            izel_mir::Local(1),
            izel_mir::Rvalue::Use(izel_mir::Operand::Copy(izel_mir::Local(0))),
        )];
        bad_mir.blocks[bad_mir.entry].terminator = Some(izel_mir::Terminator::Return(Some(
            izel_mir::Operand::Copy(izel_mir::Local(1)),
        )));
        let fn_bad = module.add_function("f_bad_narrow", fn_ty1, None);
        assert!(cg.gen_mir_body(fn_bad, &bad_mir).is_err());

        // Optional float promotion: f32 -> ?f64 (T&&T) AND f64 -> ?f32 (T&&F) (L1854-1859)
        let mut opt_mir = izel_mir::MirBody::new();
        opt_mir.arg_count = 2;
        opt_mir.locals.push(izel_mir::LocalData {
            name: "a32".to_string(),
            ty: Type::Prim(PrimType::F32),
        });
        opt_mir.locals.push(izel_mir::LocalData {
            name: "a64".to_string(),
            ty: Type::Prim(PrimType::F64),
        });
        opt_mir.locals.push(izel_mir::LocalData {
            name: "o64".to_string(),
            ty: Type::Optional(Box::new(Type::Prim(PrimType::F64))),
        });
        opt_mir.locals.push(izel_mir::LocalData {
            name: "o32".to_string(),
            ty: Type::Optional(Box::new(Type::Prim(PrimType::F32))),
        });
        opt_mir.blocks[opt_mir.entry].instructions = vec![
            izel_mir::Instruction::Assign(
                izel_mir::Local(2),
                izel_mir::Rvalue::Use(izel_mir::Operand::Copy(izel_mir::Local(0))),
            ),
            izel_mir::Instruction::Assign(
                izel_mir::Local(3),
                izel_mir::Rvalue::Use(izel_mir::Operand::Copy(izel_mir::Local(1))),
            ),
        ];
        opt_mir.blocks[opt_mir.entry].terminator = Some(izel_mir::Terminator::Return(None));
        let fn_ty_opt = ctx
            .void_type()
            .fn_type(&[ctx.f32_type().into(), ctx.f64_type().into()], false);
        let fn_opt = module.add_function("f_opt_float", fn_ty_opt, None);
        assert!(cg.gen_mir_body(fn_opt, &opt_mir).is_err());
    }

    #[test]
    fn test_v0990_codegen_cast_widening_uses_source_signedness() {
        let ctx = Context::create();
        let module = ctx.create_module("v0990_cast_sign");
        let builder = ctx.create_builder();
        let mut cg = MirCodegen::new(&ctx, &module, &builder);

        let mut b1 = izel_mir::MirBody::new();
        b1.locals.push(izel_mir::LocalData {
            name: "s8".into(),
            ty: Type::Prim(PrimType::I8),
        });
        b1.locals.push(izel_mir::LocalData {
            name: "u64_dst".into(),
            ty: Type::Prim(PrimType::U64),
        });
        b1.blocks[b1.entry]
            .instructions
            .push(izel_mir::Instruction::Assign(
                izel_mir::Local(0),
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(-1))),
            ));
        b1.blocks[b1.entry]
            .instructions
            .push(izel_mir::Instruction::Assign(
                izel_mir::Local(1),
                izel_mir::Rvalue::Cast(
                    izel_mir::Operand::Copy(izel_mir::Local(0)),
                    Type::Prim(PrimType::U64),
                ),
            ));
        b1.blocks[b1.entry].terminator = Some(izel_mir::Terminator::Return(Some(
            izel_mir::Operand::Copy(izel_mir::Local(1)),
        )));
        let fn_ty1 = ctx.i64_type().fn_type(&[], false);
        let fn1 = module.add_function("sext_i8_to_u64", fn_ty1, None);
        cg.gen_mir_body(fn1, &b1).unwrap();

        let mut b2 = izel_mir::MirBody::new();
        b2.locals.push(izel_mir::LocalData {
            name: "u8_l".into(),
            ty: Type::Prim(PrimType::U8),
        });
        b2.locals.push(izel_mir::LocalData {
            name: "i64_dst".into(),
            ty: Type::Prim(PrimType::I64),
        });
        b2.blocks[b2.entry]
            .instructions
            .push(izel_mir::Instruction::Assign(
                izel_mir::Local(0),
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(200))),
            ));
        b2.blocks[b2.entry]
            .instructions
            .push(izel_mir::Instruction::Assign(
                izel_mir::Local(1),
                izel_mir::Rvalue::Cast(
                    izel_mir::Operand::Copy(izel_mir::Local(0)),
                    Type::Prim(PrimType::I64),
                ),
            ));
        b2.blocks[b2.entry].terminator = Some(izel_mir::Terminator::Return(Some(
            izel_mir::Operand::Copy(izel_mir::Local(1)),
        )));
        let fn_ty2 = ctx.i64_type().fn_type(&[], false);
        let fn2 = module.add_function("zext_u8_to_i64", fn_ty2, None);
        cg.gen_mir_body(fn2, &b2).unwrap();

        let ir = module.print_to_string().to_string();
        assert!(ir.contains("sext i8"), "i8->u64 must emit sext: {}", ir);
        assert!(ir.contains("zext i8"), "u8->i64 must emit zext: {}", ir);
    }

    #[test]
    fn test_v0980_codegen_array_element_mismatch_rejected() {
        let ctx = Context::create();
        let module = ctx.create_module("v0980_arr_mismatch");
        let builder = ctx.create_builder();
        let mut cg = MirCodegen::new(&ctx, &module, &builder);
        let mut body = izel_mir::MirBody::new();
        body.locals.push(izel_mir::LocalData {
            name: "a".to_string(),
            ty: Type::Slice(Box::new(Type::Prim(PrimType::I64))),
        });
        body.blocks[body.entry]
            .instructions
            .push(izel_mir::Instruction::Assign(
                izel_mir::Local(0),
                izel_mir::Rvalue::Array(vec![
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(1)),
                    izel_mir::Operand::Constant(izel_mir::Constant::Bool(true)),
                ]),
            ));
        body.blocks[body.entry].terminator = Some(izel_mir::Terminator::Return(None));
        let fn_ty = ctx.void_type().fn_type(&[], false);
        let fn_val = module.add_function("bad_arr", fn_ty, None);
        let err = cg
            .gen_mir_body(fn_val, &body)
            .expect_err("mixed element types in Rvalue::Array must fail");
        assert!(
            err.to_string().contains("element type mismatch"),
            "err={err}"
        );
    }

    #[test]
    fn test_v0970_codegen_rejects_implicit_f64_to_f32_narrowing() {
        let ctx = Context::create();
        let module = ctx.create_module("v0970_ftrunc");
        let builder = ctx.create_builder();
        let mut cg = MirCodegen::new(&ctx, &module, &builder);
        let mut mir = izel_mir::MirBody::new();
        mir.arg_count = 1;
        mir.locals.push(izel_mir::LocalData {
            name: "d".to_string(),
            ty: Type::Prim(PrimType::F64),
        });
        mir.locals.push(izel_mir::LocalData {
            name: "f".to_string(),
            ty: Type::Prim(PrimType::F32),
        });
        mir.blocks[mir.entry]
            .instructions
            .push(izel_mir::Instruction::Assign(
                izel_mir::Local(1),
                izel_mir::Rvalue::Use(izel_mir::Operand::Copy(izel_mir::Local(0))),
            ));
        let fn_ty = ctx.f32_type().fn_type(&[ctx.f64_type().into()], false);
        let f = module.add_function("bad_ftrunc", fn_ty, None);
        let err = cg.gen_mir_body(f, &mir).unwrap_err();
        assert!(err.to_string().contains("Implicit float narrowing"));

        // Explicit Rvalue::Cast allows f64 -> f32
        let mut cg2 = MirCodegen::new(&ctx, &module, &builder);
        mir.blocks[mir.entry].instructions[0] = izel_mir::Instruction::Assign(
            izel_mir::Local(1),
            izel_mir::Rvalue::Cast(
                izel_mir::Operand::Copy(izel_mir::Local(0)),
                Type::Prim(PrimType::F32),
            ),
        );
        mir.blocks[mir.entry].terminator = Some(izel_mir::Terminator::Return(Some(
            izel_mir::Operand::Copy(izel_mir::Local(1)),
        )));
        let f2 = module.add_function("ok_ftrunc", fn_ty, None);
        cg2.gen_mir_body(f2, &mir).expect("explicit f64->f32 cast");
    }

    #[test]
    fn test_v01040_cast_to_bool_runtime_edge_values() {
        let context = Context::create();
        let module = context.create_module("cast_bool_edges");
        let builder = context.create_builder();
        let mut cg = MirCodegen::new(&context, &module, &builder);

        let mut mir = izel_mir::MirBody::new();
        let mut push_local = |name: &str, ty: Type| -> izel_mir::Local {
            let idx = mir.locals.len();
            mir.locals.push(izel_mir::LocalData {
                name: name.to_string(),
                ty,
            });
            izel_mir::Local(idx)
        };
        let ptr_ty = Type::Pointer(
            Box::new(Type::Prim(PrimType::I8)),
            false,
            izel_typeck::type_system::Lifetime::Static,
        );
        let l_i64_zero = push_local("i_zero", Type::Prim(PrimType::I64));
        let l_i64_hi = push_local("i_hi", Type::Prim(PrimType::I64));
        let l_f64_neg0 = push_local("f_neg0", Type::Prim(PrimType::F64));
        let l_f64_nan = push_local("f_nan", Type::Prim(PrimType::F64));
        let l_ptr_null = push_local("p_null", ptr_ty.clone());
        let l_ptr_nn = push_local("p_nn", ptr_ty.clone());
        let l_b0 = push_local("b0", Type::Prim(PrimType::Bool));
        let l_b1 = push_local("b1", Type::Prim(PrimType::Bool));
        let l_b2 = push_local("b2", Type::Prim(PrimType::Bool));
        let l_b3 = push_local("b3", Type::Prim(PrimType::Bool));
        let l_b4 = push_local("b4", Type::Prim(PrimType::Bool));
        let l_b5 = push_local("b5", Type::Prim(PrimType::Bool));
        let l_z0 = push_local("z0", Type::Prim(PrimType::I64));
        let l_z1 = push_local("z1", Type::Prim(PrimType::I64));
        let l_z2 = push_local("z2", Type::Prim(PrimType::I64));
        let l_z3 = push_local("z3", Type::Prim(PrimType::I64));
        let l_z4 = push_local("z4", Type::Prim(PrimType::I64));
        let l_z5 = push_local("z5", Type::Prim(PrimType::I64));
        let l_s0 = push_local("s0", Type::Prim(PrimType::I64));
        let l_s1 = push_local("s1", Type::Prim(PrimType::I64));
        let l_s2 = push_local("s2", Type::Prim(PrimType::I64));
        let l_s3 = push_local("s3", Type::Prim(PrimType::I64));
        let l_s4 = push_local("s4", Type::Prim(PrimType::I64));
        let l_s5 = push_local("s5", Type::Prim(PrimType::I64));
        let l_t1 = push_local("t1", Type::Prim(PrimType::I64));
        let l_t2 = push_local("t2", Type::Prim(PrimType::I64));
        let l_t3 = push_local("t3", Type::Prim(PrimType::I64));
        let l_t4 = push_local("t4", Type::Prim(PrimType::I64));
        let l_ret = push_local("ret", Type::Prim(PrimType::I64));

        use izel_mir::{BinOp, Constant, Instruction, Operand, Rvalue, Terminator};
        mir.blocks[mir.entry].instructions = vec![
            Instruction::Assign(l_i64_zero, Rvalue::Use(Operand::Constant(Constant::Int(0)))),
            Instruction::Assign(
                l_i64_hi,
                Rvalue::Use(Operand::Constant(Constant::Int(0x100))),
            ),
            Instruction::Assign(
                l_f64_neg0,
                Rvalue::Use(Operand::Constant(Constant::Float(-0.0))),
            ),
            Instruction::Assign(
                l_f64_nan,
                Rvalue::Use(Operand::Constant(Constant::Float(f64::NAN))),
            ),
            Instruction::Assign(
                l_ptr_null,
                Rvalue::Cast(Operand::Constant(Constant::Int(0)), ptr_ty.clone()),
            ),
            Instruction::Assign(
                l_ptr_nn,
                Rvalue::Cast(Operand::Constant(Constant::Int(16)), ptr_ty),
            ),
            Instruction::Assign(
                l_b0,
                Rvalue::Cast(Operand::Copy(l_i64_zero), Type::Prim(PrimType::Bool)),
            ),
            Instruction::Assign(
                l_b1,
                Rvalue::Cast(Operand::Copy(l_i64_hi), Type::Prim(PrimType::Bool)),
            ),
            Instruction::Assign(
                l_b2,
                Rvalue::Cast(Operand::Copy(l_f64_neg0), Type::Prim(PrimType::Bool)),
            ),
            Instruction::Assign(
                l_b3,
                Rvalue::Cast(Operand::Copy(l_f64_nan), Type::Prim(PrimType::Bool)),
            ),
            Instruction::Assign(
                l_b4,
                Rvalue::Cast(Operand::Copy(l_ptr_null), Type::Prim(PrimType::Bool)),
            ),
            Instruction::Assign(
                l_b5,
                Rvalue::Cast(Operand::Copy(l_ptr_nn), Type::Prim(PrimType::Bool)),
            ),
            Instruction::Assign(
                l_z0,
                Rvalue::Cast(Operand::Copy(l_b0), Type::Prim(PrimType::I64)),
            ),
            Instruction::Assign(
                l_z1,
                Rvalue::Cast(Operand::Copy(l_b1), Type::Prim(PrimType::I64)),
            ),
            Instruction::Assign(
                l_z2,
                Rvalue::Cast(Operand::Copy(l_b2), Type::Prim(PrimType::I64)),
            ),
            Instruction::Assign(
                l_z3,
                Rvalue::Cast(Operand::Copy(l_b3), Type::Prim(PrimType::I64)),
            ),
            Instruction::Assign(
                l_z4,
                Rvalue::Cast(Operand::Copy(l_b4), Type::Prim(PrimType::I64)),
            ),
            Instruction::Assign(
                l_z5,
                Rvalue::Cast(Operand::Copy(l_b5), Type::Prim(PrimType::I64)),
            ),
            Instruction::Assign(
                l_s0,
                Rvalue::Binary(
                    BinOp::Shl,
                    Operand::Copy(l_z0),
                    Operand::Constant(Constant::Int(0)),
                ),
            ),
            Instruction::Assign(
                l_s1,
                Rvalue::Binary(
                    BinOp::Shl,
                    Operand::Copy(l_z1),
                    Operand::Constant(Constant::Int(1)),
                ),
            ),
            Instruction::Assign(
                l_s2,
                Rvalue::Binary(
                    BinOp::Shl,
                    Operand::Copy(l_z2),
                    Operand::Constant(Constant::Int(2)),
                ),
            ),
            Instruction::Assign(
                l_s3,
                Rvalue::Binary(
                    BinOp::Shl,
                    Operand::Copy(l_z3),
                    Operand::Constant(Constant::Int(3)),
                ),
            ),
            Instruction::Assign(
                l_s4,
                Rvalue::Binary(
                    BinOp::Shl,
                    Operand::Copy(l_z4),
                    Operand::Constant(Constant::Int(4)),
                ),
            ),
            Instruction::Assign(
                l_s5,
                Rvalue::Binary(
                    BinOp::Shl,
                    Operand::Copy(l_z5),
                    Operand::Constant(Constant::Int(5)),
                ),
            ),
            Instruction::Assign(
                l_t1,
                Rvalue::Binary(BinOp::BitOr, Operand::Copy(l_s0), Operand::Copy(l_s1)),
            ),
            Instruction::Assign(
                l_t2,
                Rvalue::Binary(BinOp::BitOr, Operand::Copy(l_t1), Operand::Copy(l_s2)),
            ),
            Instruction::Assign(
                l_t3,
                Rvalue::Binary(BinOp::BitOr, Operand::Copy(l_t2), Operand::Copy(l_s3)),
            ),
            Instruction::Assign(
                l_t4,
                Rvalue::Binary(BinOp::BitOr, Operand::Copy(l_t3), Operand::Copy(l_s4)),
            ),
            Instruction::Assign(
                l_ret,
                Rvalue::Binary(BinOp::BitOr, Operand::Copy(l_t4), Operand::Copy(l_s5)),
            ),
        ];
        mir.blocks[mir.entry].terminator = Some(Terminator::Return(Some(Operand::Copy(l_ret))));

        let fn_ty = context.i64_type().fn_type(&[], false);
        let f = module.add_function("main", fn_ty, None);
        cg.gen_mir_body(f, &mir).expect("cast bool edge body");
        let ee = module
            .create_jit_execution_engine(inkwell::OptimizationLevel::None)
            .expect("jit engine");
        let func: inkwell::execution_engine::JitFunction<'_, unsafe extern "C" fn() -> i64> =
            unsafe { ee.get_function("main") }.expect("main fn");
        let bits = unsafe { func.call() };
        // Expected bits: b0(0)=0, b1(0x100)=1, b2(-0.0)=0, b3(NaN)=1, b4(null)=0, b5(0x10)=1 => 0b101010 = 42
        assert_eq!(
            bits, 0b10_1010,
            "unexpected cast-to-bool bitmask: {bits:#b}"
        );
    }

    #[test]
    fn test_v01000_rvalue_cast_all_target_conversions_and_empty_slice_align16() {
        let context = Context::create();
        let module = context.create_module("v01000_casts");
        let builder = context.create_builder();
        let mut cg = MirCodegen::new(&context, &module, &builder);

        let mut mir = izel_mir::MirBody::new();
        let mut push_local = |name: &str, ty: Type| -> izel_mir::Local {
            let idx = mir.locals.len();
            mir.locals.push(izel_mir::LocalData {
                name: name.to_string(),
                ty,
            });
            izel_mir::Local(idx)
        };
        let ptr_ty = Type::Pointer(
            Box::new(Type::Prim(PrimType::I8)),
            false,
            izel_typeck::type_system::Lifetime::Static,
        );
        let l_bool = push_local("a_bool", Type::Prim(PrimType::Bool));
        let l_u8 = push_local("a_u8", Type::Prim(PrimType::U8));
        let l_i8 = push_local("a_i8", Type::Prim(PrimType::I8));
        let l_i64 = push_local("a_i64", Type::Prim(PrimType::I64));
        let l_f32 = push_local("a_f32", Type::Prim(PrimType::F32));
        let l_f64 = push_local("a_f64", Type::Prim(PrimType::F64));
        let l_ptr = push_local("a_ptr", ptr_ty.clone());
        let l_u64 = push_local("a_u64", Type::Prim(PrimType::U64));
        let l_i32 = push_local("a_i32", Type::Prim(PrimType::I32));
        let l_slice = push_local("a_slice", Type::Slice(Box::new(Type::Prim(PrimType::I128))));

        mir.blocks[mir.entry].instructions = vec![
            izel_mir::Instruction::Assign(
                l_bool,
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Bool(true))),
            ),
            izel_mir::Instruction::Assign(
                l_i64,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_bool), Type::Prim(PrimType::I64)),
            ),
            izel_mir::Instruction::Assign(
                l_f64,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_bool), Type::Prim(PrimType::F64)),
            ),
            izel_mir::Instruction::Assign(
                l_u8,
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(5))),
            ),
            izel_mir::Instruction::Assign(
                l_i8,
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(-2))),
            ),
            izel_mir::Instruction::Assign(
                l_i64,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_u8), Type::Prim(PrimType::I64)),
            ),
            izel_mir::Instruction::Assign(
                l_i64,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_i8), Type::Prim(PrimType::I64)),
            ),
            izel_mir::Instruction::Assign(
                l_i32,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_i64), Type::Prim(PrimType::I32)),
            ),
            izel_mir::Instruction::Assign(
                l_i64,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_i64), Type::Prim(PrimType::I64)),
            ),
            izel_mir::Instruction::Assign(
                l_f64,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_u8), Type::Prim(PrimType::F64)),
            ),
            izel_mir::Instruction::Assign(
                l_f64,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_i8), Type::Prim(PrimType::F64)),
            ),
            izel_mir::Instruction::Assign(
                l_f32,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_f64), Type::Prim(PrimType::F32)),
            ),
            izel_mir::Instruction::Assign(
                l_f64,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_f32), Type::Prim(PrimType::F64)),
            ),
            izel_mir::Instruction::Assign(
                l_f64,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_f64), Type::Prim(PrimType::F64)),
            ),
            izel_mir::Instruction::Assign(
                l_u64,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_f64), Type::Prim(PrimType::U64)),
            ),
            izel_mir::Instruction::Assign(
                l_i64,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_f64), Type::Prim(PrimType::I64)),
            ),
            izel_mir::Instruction::Assign(
                l_bool,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_f64), Type::Prim(PrimType::Bool)),
            ),
            izel_mir::Instruction::Assign(
                l_ptr,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_i64), ptr_ty),
            ),
            izel_mir::Instruction::Assign(
                l_i64,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_ptr), Type::Prim(PrimType::I64)),
            ),
            izel_mir::Instruction::Assign(
                l_bool,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_i64), Type::Prim(PrimType::Bool)),
            ),
            izel_mir::Instruction::Assign(
                l_bool,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_bool), Type::Prim(PrimType::Bool)),
            ),
            izel_mir::Instruction::Assign(
                l_bool,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_ptr), Type::Prim(PrimType::Bool)),
            ),
            izel_mir::Instruction::Assign(l_slice, izel_mir::Rvalue::Array(vec![])),
            izel_mir::Instruction::Assign(
                l_i64,
                izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_i64), Type::Prim(PrimType::Void)),
            ),
            izel_mir::Instruction::Assign(
                l_slice,
                izel_mir::Rvalue::Cast(
                    izel_mir::Operand::Copy(l_slice),
                    Type::Slice(Box::new(Type::Prim(PrimType::I128))),
                ),
            ),
        ];
        mir.blocks[mir.entry].terminator = Some(izel_mir::Terminator::Return(Some(
            izel_mir::Operand::Copy(l_i64),
        )));

        let fn_ty = context.i64_type().fn_type(&[], false);
        let f = module.add_function("test_casts", fn_ty, None);
        cg.gen_mir_body(f, &mir).expect("all Rvalue::Cast variants");
        let ir = module.print_to_string().to_string();
        assert!(ir.contains("cast_zext") && ir.contains("cast_sext") && ir.contains("cast_trunc"));
        assert!(ir.contains("cast_ftrunc") && ir.contains("cast_fext"));
        assert!(ir.contains("cast_uitofp") && ir.contains("cast_sitofp"));
        assert!(
            ir.contains("cast_fptoui") && ir.contains("cast_fptosi") && ir.contains("cast_ftobool")
        );
        assert!(ir.contains("fcmp une") && ir.contains("cast_ftobool"));
        assert!(ir.contains("icmp ne i64") && ir.contains("cast_itobool"));
        assert!(ir.contains("icmp ne ptr") && ir.contains("cast_ptrtobool"));
        assert!(ir.contains("cast_inttoptr") && ir.contains("cast_ptrtoint"));
        assert!(ir.contains("inttoptr (i64 16 to ptr)") || ir.contains("i64 16"));

        // Verify is_unsigned_rvalue uses Cast target type signedness
        assert!(MirCodegen::is_unsigned_rvalue(
            &izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_i8), Type::Prim(PrimType::U64)),
            &mir
        ));
        assert!(!MirCodegen::is_unsigned_rvalue(
            &izel_mir::Rvalue::Cast(izel_mir::Operand::Copy(l_u8), Type::Prim(PrimType::I64)),
            &mir
        ));

        // Verify unsupported mismatched cast (slice -> f64) returns Err instead of silently returning source
        let mut bad_mir = izel_mir::MirBody::new();
        bad_mir.locals.push(izel_mir::LocalData {
            name: "sl".to_string(),
            ty: Type::Slice(Box::new(Type::Prim(PrimType::I64))),
        });
        bad_mir.locals.push(izel_mir::LocalData {
            name: "out".to_string(),
            ty: Type::Prim(PrimType::F64),
        });
        bad_mir.blocks[bad_mir.entry].instructions = vec![
            izel_mir::Instruction::Assign(izel_mir::Local(0), izel_mir::Rvalue::Array(vec![])),
            izel_mir::Instruction::Assign(
                izel_mir::Local(1),
                izel_mir::Rvalue::Cast(
                    izel_mir::Operand::Copy(izel_mir::Local(0)),
                    Type::Prim(PrimType::F64),
                ),
            ),
        ];
        bad_mir.blocks[bad_mir.entry].terminator = Some(izel_mir::Terminator::Return(None));
        let bad_fn = module.add_function(
            "test_bad_cast",
            context.void_type().fn_type(&[], false),
            None,
        );
        let err = cg.gen_mir_body(bad_fn, &bad_mir).unwrap_err();
        assert!(
            err.to_string().contains("unsupported MIR cast"),
            "got: {err}"
        );
    }

    #[test]
    fn test_v01080_time_sleep_ms_validation_and_str_byte_at_ir() {
        assert_eq!(izel_time_sleep_ms(-5), -1);
        assert_eq!(izel_io_last_status(), -1);
        assert_eq!(izel_time_sleep_ms(0), 0);
        assert_eq!(izel_io_last_status(), 0);
        assert_eq!(izel_time_sleep_ms(1), 0);
        assert_eq!(izel_io_last_status(), 0);
    }

    #[test]
    fn test_v01090_mixed_signedness_cmp_and_io_link_guards() {
        let context = Context::create();
        let cg = Codegen::new(&context, "v01090_mixed_cmp", "");
        let mut body = izel_mir::MirBody::new();
        let i32_ty = izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I32);
        let u64_ty = izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::U64);
        let bool_ty =
            izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::Bool);
        let s = izel_mir::Local(0);
        body.locals.push(izel_mir::LocalData {
            name: "s".into(),
            ty: i32_ty,
        });
        let u = izel_mir::Local(1);
        body.locals.push(izel_mir::LocalData {
            name: "u".into(),
            ty: u64_ty,
        });
        let b = izel_mir::Local(2);
        body.locals.push(izel_mir::LocalData {
            name: "b".into(),
            ty: bool_ty,
        });
        let bb = body.entry;
        body.blocks[bb]
            .instructions
            .push(izel_mir::Instruction::Assign(
                s,
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(-1))),
            ));
        body.blocks[bb]
            .instructions
            .push(izel_mir::Instruction::Assign(
                u,
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(10))),
            ));
        for op in [
            BinOp::Eq,
            BinOp::Ne,
            BinOp::Lt,
            BinOp::Le,
            BinOp::Gt,
            BinOp::Ge,
        ] {
            body.blocks[bb]
                .instructions
                .push(izel_mir::Instruction::Assign(
                    b,
                    izel_mir::Rvalue::Binary(
                        op,
                        izel_mir::Operand::Copy(s),
                        izel_mir::Operand::Copy(u),
                    ),
                ));
            body.blocks[bb]
                .instructions
                .push(izel_mir::Instruction::Assign(
                    b,
                    izel_mir::Rvalue::Binary(
                        op,
                        izel_mir::Operand::Copy(u),
                        izel_mir::Operand::Copy(s),
                    ),
                ));
        }
        body.blocks[bb].terminator = Some(izel_mir::Terminator::Return(Some(
            izel_mir::Operand::Copy(b),
        )));
        let f = cg
            .module
            .add_function("mixed_all", context.bool_type().fn_type(&[], false), None);
        let mut mcg = MirCodegen::new(&context, &cg.module, &cg.builder);
        mcg.gen_mir_body(f, &body).expect("gen_mir_body");
        let ir = cg.module.print_to_string().to_string();
        assert_eq!(
            ir.matches("= select i1 %mixed_s_neg").count(),
            12,
            "IR:\n{ir}"
        );
    }

    #[test]
    fn codegen_const_divisor_unsigned_and_guarded_edge_cases() {
        let context = inkwell::context::Context::create();
        let cg = Codegen::new(&context, "const_div_edges", "");
        let mut body = izel_mir::MirBody::new();
        let u = izel_mir::Local(0);
        let s = izel_mir::Local(1);
        let out_u = izel_mir::Local(2);
        let out_s = izel_mir::Local(3);
        body.locals.push(izel_mir::LocalData {
            name: "u".into(),
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::U64),
        });
        body.locals.push(izel_mir::LocalData {
            name: "s".into(),
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        body.locals.push(izel_mir::LocalData {
            name: "out_u".into(),
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::U64),
        });
        body.locals.push(izel_mir::LocalData {
            name: "out_s".into(),
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let bb = body.entry;
        body.blocks[bb].instructions.extend([
            izel_mir::Instruction::Assign(
                u,
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(100))),
            ),
            izel_mir::Instruction::Assign(
                s,
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Int(-100))),
            ),
            // Unsigned const div & rem -> fast-path udiv_tmp / urem_tmp
            izel_mir::Instruction::Assign(
                out_u,
                izel_mir::Rvalue::Binary(
                    izel_mir::BinOp::Div,
                    izel_mir::Operand::Copy(u),
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(7)),
                ),
            ),
            izel_mir::Instruction::Assign(
                out_u,
                izel_mir::Rvalue::Binary(
                    izel_mir::BinOp::Rem,
                    izel_mir::Operand::Copy(u),
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(7)),
                ),
            ),
            // Signed div by 0 and -1 -> fall through to guarded path
            izel_mir::Instruction::Assign(
                out_s,
                izel_mir::Rvalue::Binary(
                    izel_mir::BinOp::Div,
                    izel_mir::Operand::Copy(s),
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(0)),
                ),
            ),
            izel_mir::Instruction::Assign(
                out_s,
                izel_mir::Rvalue::Binary(
                    izel_mir::BinOp::Div,
                    izel_mir::Operand::Copy(s),
                    izel_mir::Operand::Constant(izel_mir::Constant::Int(-1)),
                ),
            ),
        ]);
        body.blocks[bb].terminator = Some(izel_mir::Terminator::Return(Some(
            izel_mir::Operand::Copy(out_s),
        )));
        let f =
            cg.module
                .add_function("const_div_fn", context.i64_type().fn_type(&[], false), None);
        let mut mcg = MirCodegen::new(&context, &cg.module, &cg.builder);
        mcg.gen_mir_body(f, &body).expect("gen_mir_body");
        // Also cover `src_bw == 1` widening in Assign (`Bool -> I64`) and non-`llvm.` decls in AOT object emission.
        let mut bool_body = izel_mir::MirBody::new();
        bool_body.locals.push(izel_mir::LocalData {
            name: "dst".into(),
            ty: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I64),
        });
        let bbb = bool_body.entry;
        bool_body.blocks[bbb]
            .instructions
            .push(izel_mir::Instruction::Assign(
                izel_mir::Local(0),
                izel_mir::Rvalue::Use(izel_mir::Operand::Constant(izel_mir::Constant::Bool(true))),
            ));
        bool_body.blocks[bbb].terminator = Some(izel_mir::Terminator::Return(Some(
            izel_mir::Operand::Copy(izel_mir::Local(0)),
        )));
        let bf = cg.module.add_function(
            "bool_widen_fn",
            context.i64_type().fn_type(&[], false),
            None,
        );
        let mut mcg2 = MirCodegen::new(&context, &cg.module, &cg.builder);
        mcg2.gen_mir_body(bf, &bool_body)
            .expect("gen_mir_body bool");
        let _ext = cg.module.add_function(
            "izel_ext_nounwind_probe",
            context.void_type().fn_type(&[], false),
            None,
        );
        let ir = cg.module.print_to_string().to_string();
        assert!(ir.contains("udiv "), "expected udiv in IR:\n{ir}");
        assert!(ir.contains("urem "), "expected urem in IR:\n{ir}");
        cg.prepare_and_optimize_target(None, None, inkwell::OptimizationLevel::None, false)
            .expect("prepare_and_optimize_target");
    }

    #[test]
    fn test_v01120_const_shift_oob_and_native_cpu_and_conv1d4() {
        let ctx = Context::create();
        let cg = Codegen::new(&ctx, "v01120_cov", "");
        let i32_ty = ctx.i32_type();
        let fn_ty = i32_ty.fn_type(&[i32_ty.into()], false);
        let f = cg.module.add_function("shift_oob_test", fn_ty, None);
        let bb = ctx.append_basic_block(f, "entry");
        cg.builder.position_at_end(bb);
        let p0 = f.get_nth_param(0).unwrap();
        let c64 = i32_ty.const_int(64, false).into();
        let mut mc = MirCodegen::new(&ctx, &cg.module, &cg.builder);
        let _ = mc
            .gen_bin_op_with_sign(izel_mir::BinOp::Shl, p0, c64, false, false)
            .unwrap();
        let _ = mc
            .gen_bin_op_with_sign(izel_mir::BinOp::Shr, p0, c64, false, false)
            .unwrap();
        cg.builder
            .build_return(Some(&i32_ty.const_int(0, false)))
            .unwrap();
        let _ = cg
            .prepare_and_optimize_target(
                None,
                Some("native"),
                inkwell::OptimizationLevel::Default,
                false,
            )
            .unwrap();
    }

    #[test]
    fn test_v01130_codegen_udp_recv_hex_decl_and_jit_mapping() {
        let ctx = Context::create();
        let mut cg = Codegen::new(&ctx, "v01130_udp_hex", "");
        let f1 = cg.get_izel_net_udp_recv_hex();
        let f2 = cg.get_izel_net_udp_recv_hex();
        assert_eq!(f1, f2);
        let ptr_ty = ctx.ptr_type(inkwell::AddressSpace::from(0));
        let i32_t = ctx.i32_type();
        let wrapper_ty = ptr_ty.fn_type(&[i32_t.into(), i32_t.into(), i32_t.into()], false);
        let wrapper_fn = cg
            .module
            .add_function("wrap_udp_recv_hex", wrapper_ty, None);
        cg.gen_intrinsic_body(wrapper_fn, "net_udp_recv_hex", &[])
            .unwrap();
        let i32_ty = ctx.i32_type();
        let main_fn = cg
            .module
            .add_function("main", i32_ty.fn_type(&[], false), None);
        let bb = ctx.append_basic_block(main_fn, "entry");
        cg.builder.position_at_end(bb);
        let neg1 = i32_ty.const_int((-1i32) as u64, true);
        let max_b = i32_ty.const_int(16, false);
        let tmo = i32_ty.const_int(1, false);
        let _ = cg
            .builder
            .build_call(f1, &[neg1.into(), max_b.into(), tmo.into()], "call_udp_hex")
            .unwrap();
        cg.builder
            .build_return(Some(&i32_ty.const_int(0, false)))
            .unwrap();
        let ee = cg
            .prepare_jit_engine(inkwell::OptimizationLevel::None, false)
            .unwrap();
        unsafe {
            let func = ee
                .get_function::<unsafe extern "C" fn() -> i32>("main")
                .unwrap();
            assert_eq!(func.call(), 0);
        }
    }

    #[test]
    fn test_v01140_str_intrinsics_codegen_and_jit_mapping() {
        let context = Context::create();
        let mut cg = Codegen::new(&context, "v01140_str_test", "");
        let ptr_ty = context.ptr_type(inkwell::AddressSpace::from(0));
        let i32_ty = context.i32_type();

        // Hit both creation and cached-lookup branches for all 6 helpers
        assert_eq!(cg.get_izel_str_slice(), cg.get_izel_str_slice());
        assert_eq!(cg.get_izel_str_concat(), cg.get_izel_str_concat());
        assert_eq!(cg.get_izel_str_trim(), cg.get_izel_str_trim());
        assert_eq!(cg.get_izel_str_replace(), cg.get_izel_str_replace());
        assert_eq!(cg.get_izel_str_to_lower(), cg.get_izel_str_to_lower());
        assert_eq!(cg.get_izel_str_to_upper(), cg.get_izel_str_to_upper());
        #[cfg(target_os = "linux")]
        assert_eq!(cg.get_madvise(), cg.get_madvise());

        let w_slice = cg.module.add_function(
            "w_str_slice",
            ptr_ty.fn_type(&[ptr_ty.into(), i32_ty.into(), i32_ty.into()], false),
            None,
        );
        cg.gen_intrinsic_body(w_slice, "str_slice", &[]).unwrap();
        let w_concat = cg.module.add_function(
            "w_str_concat",
            ptr_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
            None,
        );
        cg.gen_intrinsic_body(w_concat, "str_concat", &[]).unwrap();
        let w_trim =
            cg.module
                .add_function("w_str_trim", ptr_ty.fn_type(&[ptr_ty.into()], false), None);
        cg.gen_intrinsic_body(w_trim, "str_trim", &[]).unwrap();
        let w_replace = cg.module.add_function(
            "w_str_replace",
            ptr_ty.fn_type(&[ptr_ty.into(), ptr_ty.into(), ptr_ty.into()], false),
            None,
        );
        cg.gen_intrinsic_body(w_replace, "str_replace", &[])
            .unwrap();
        let w_lower = cg.module.add_function(
            "w_str_to_lower",
            ptr_ty.fn_type(&[ptr_ty.into()], false),
            None,
        );
        cg.gen_intrinsic_body(w_lower, "str_to_lower", &[]).unwrap();
        let w_upper = cg.module.add_function(
            "w_str_to_upper",
            ptr_ty.fn_type(&[ptr_ty.into()], false),
            None,
        );
        cg.gen_intrinsic_body(w_upper, "str_to_upper", &[]).unwrap();

        // Also prepare JIT engine so all 6 add_global_mapping branches execute
        let _ee = cg
            .prepare_jit_engine(inkwell::OptimizationLevel::None, false)
            .expect("JIT engine should prepare cleanly");
    }

    #[test]
    fn test_bridge_c_unmangled_and_ptr_i64_intrinsics_and_obj_main() {
        let context = Context::create();
        let mut cg = Codegen::new(&context, "bridge_ptr_test", "");
        let i32_ty = context.i32_type();
        let i64_ty = context.i64_type();
        let ptr_ty = context.ptr_type(inkwell::AddressSpace::from(0));
        let void_ty = context.void_type();
        let sp = izel_span::Span::new(
            izel_span::BytePos(0),
            izel_span::BytePos(0),
            izel_span::SourceId(0),
        );

        let bridge_item = izel_hir::HirItem::Bridge(izel_hir::HirBridge {
            abi: Some("C".to_string()),
            items: vec![
                izel_hir::HirForge {
                    name: "abs".to_string(),
                    name_span: sp,
                    def_id: izel_resolve::DefId(1),
                    params: vec![izel_hir::HirParam {
                        name: "x".to_string(),
                        def_id: izel_resolve::DefId(2),
                        ty: izel_typeck::type_system::Type::Prim(
                            izel_typeck::type_system::PrimType::I32,
                        ),
                        default_value: None,
                        is_variadic: false,
                        span: sp,
                    }],
                    ret_type: izel_typeck::type_system::Type::Prim(
                        izel_typeck::type_system::PrimType::I32,
                    ),
                    attributes: vec![],
                    body: None,
                    requires: vec![],
                    ensures: vec![],
                    span: sp,
                },
                izel_hir::HirForge {
                    name: "srand".to_string(),
                    name_span: sp,
                    def_id: izel_resolve::DefId(3),
                    params: vec![izel_hir::HirParam {
                        name: "seed".to_string(),
                        def_id: izel_resolve::DefId(4),
                        ty: izel_typeck::type_system::Type::Prim(
                            izel_typeck::type_system::PrimType::I32,
                        ),
                        default_value: None,
                        is_variadic: false,
                        span: sp,
                    }],
                    ret_type: izel_typeck::type_system::Type::Prim(
                        izel_typeck::type_system::PrimType::Void,
                    ),
                    attributes: vec![],
                    body: None,
                    requires: vec![],
                    ensures: vec![],
                    span: sp,
                },
            ],
            span: sp,
        });
        let main_item = izel_hir::HirItem::Forge(Box::new(izel_hir::HirForge {
            name: "main".to_string(),
            name_span: sp,
            def_id: izel_resolve::DefId(5),
            params: vec![],
            ret_type: izel_typeck::type_system::Type::Prim(izel_typeck::type_system::PrimType::I32),
            attributes: vec![],
            body: Some(izel_hir::HirBlock {
                stmts: vec![],
                expr: None,
                span: sp,
            }),
            requires: vec![],
            ensures: vec![],
            span: sp,
        }));

        cg.declare_item(&bridge_item).expect("declare bridge");
        // Declare a second time to cover existing-symbol idempotency branch
        cg.declare_item(&bridge_item).expect("declare bridge again");
        cg.declare_item(&main_item).expect("declare main");
        cg.ensure_c_main_wrapper().expect("ensure_c_main_wrapper");
        cg.ensure_c_main_wrapper().expect("ensure_c_main_wrapper");

        assert!(cg.module.get_function("abs").is_some());
        assert!(cg.module.get_function("srand").is_some());
        assert!(cg.module.get_function("main").is_some());
        assert!(cg.module.get_function("_iz_abs").is_none());

        // Exercise all 6 new 64-bit i64/ptr memory intrinsics
        let f_ri64 = cg.module.add_function(
            "w_mem_read_i64",
            i64_ty.fn_type(&[ptr_ty.into(), i32_ty.into()], false),
            None,
        );
        cg.gen_intrinsic_body(f_ri64, "mem_read_i64", &[]).unwrap();

        let f_wi64 = cg.module.add_function(
            "w_mem_write_i64",
            void_ty.fn_type(&[ptr_ty.into(), i32_ty.into(), i64_ty.into()], false),
            None,
        );
        cg.gen_intrinsic_body(f_wi64, "mem_write_i64", &[]).unwrap();

        let f_rptr = cg.module.add_function(
            "w_mem_read_ptr",
            ptr_ty.fn_type(&[ptr_ty.into(), i32_ty.into()], false),
            None,
        );
        cg.gen_intrinsic_body(f_rptr, "mem_read_ptr", &[]).unwrap();

        let f_wptr = cg.module.add_function(
            "w_mem_write_ptr",
            void_ty.fn_type(&[ptr_ty.into(), i32_ty.into(), ptr_ty.into()], false),
            None,
        );
        cg.gen_intrinsic_body(f_wptr, "mem_write_ptr", &[]).unwrap();

        let f_p2i = cg.module.add_function(
            "w_mem_ptr_to_int",
            i64_ty.fn_type(&[ptr_ty.into()], false),
            None,
        );
        cg.gen_intrinsic_body(f_p2i, "mem_ptr_to_int", &[]).unwrap();

        let f_i2p = cg.module.add_function(
            "w_mem_int_to_ptr",
            ptr_ty.fn_type(&[i64_ty.into()], false),
            None,
        );
        cg.gen_intrinsic_body(f_i2p, "mem_int_to_ptr", &[]).unwrap();

        let ir = cg.module.print_to_string().to_string();
        assert!(ir.contains("declare i32 @abs(i32)"));
        assert!(ir.contains("declare void @srand(i32)"));
        assert!(ir.contains("define i32 @main("));
        assert!(ir.contains("ptrtoint"));
        assert!(ir.contains("inttoptr"));

        // Cover invalid Void parameter type error branch inside Bridge declare_item.
        let bad_span = izel_span::Span::new(
            izel_span::BytePos(0),
            izel_span::BytePos(0),
            izel_span::SourceId(0),
        );
        let bad_bridge = HirItem::Bridge(izel_hir::HirBridge {
            abi: Some("C".to_string()),
            items: vec![izel_hir::HirForge {
                name: "bad_void_param".to_string(),
                name_span: bad_span,
                def_id: izel_resolve::DefId(0),
                attributes: vec![],
                params: vec![izel_hir::HirParam {
                    name: "v".to_string(),
                    def_id: izel_resolve::DefId(1),
                    ty: Type::Prim(PrimType::Void),
                    default_value: None,
                    is_variadic: false,
                    span: bad_span,
                }],
                ret_type: Type::Prim(PrimType::Void),
                requires: vec![],
                ensures: vec![],
                body: None,
                span: bad_span,
            }],
            span: bad_span,
        });
        assert!(cg.declare_item(&bad_bridge).is_err());
    }

    #[test]
    fn test_linker_resolution_and_missing_linker_diagnostic() {
        assert!(Codegen::is_msvc_cl_linker("cl"));
        assert!(Codegen::is_msvc_cl_linker("cl.exe"));
        assert!(Codegen::is_msvc_cl_linker("C:\\MSVC\\bin\\CL.EXE"));
        assert!(!Codegen::is_msvc_cl_linker("cc"));
        assert!(!Codegen::is_msvc_cl_linker("clang"));
        assert!(!Codegen::resolve_linker_program().is_empty());

        let prev = std::env::var("IZEL_CC").ok();
        let tmp_obj = std::env::temp_dir().join("izel_missing_linker_test.o");
        let tmp_out = std::env::temp_dir().join("izel_missing_linker_test.bin");

        // Cover MSVC cl.exe argument builder + NotFound actionable error
        std::env::set_var("IZEL_CC", "/nonexistent_dir_izel/cl.exe");
        let err_cl = Codegen::link_executable(&tmp_obj, &tmp_out, false)
            .expect_err("expected missing cl.exe error")
            .to_string();
        assert!(err_cl.contains("cl.exe"));
        assert!(err_cl.contains("IZEL_CC"));

        // Cover non-NotFound launch error (e.g. PermissionDenied on directory)
        std::env::set_var("IZEL_CC", "/tmp");
        let err_perm = Codegen::link_executable(&tmp_obj, &tmp_out, false)
            .expect_err("expected launch failure on directory")
            .to_string();
        assert!(err_perm.contains("Failed to launch linker"));

        if let Some(v) = prev {
            std::env::set_var("IZEL_CC", v);
        } else {
            std::env::remove_var("IZEL_CC");
        }
    }

    #[test]
    fn test_v100_codegen_auto_free_instruction_branches() {
        use inkwell::context::Context;
        use izel_mir::{
            BasicBlock, Constant, Instruction, Local, LocalData, MirBody, Operand, Terminator,
        };
        use izel_typeck::type_system::{Lifetime, PrimType, Type};

        let ctx = Context::create();
        let module = ctx.create_module("v100_auto_free");
        let builder = ctx.create_builder();
        let mut cg = MirCodegen::new(&ctx, &module, &builder);
        let fn_type = ctx.void_type().fn_type(&[], false);
        let fn_val = module.add_function("test_auto_free", fn_type, None);
        let mut body = MirBody::new();
        body.locals.push(LocalData {
            ty: Type::Pointer(Box::new(Type::Prim(PrimType::U8)), false, Lifetime::Static),
            name: "p".to_string(),
        });
        let bb = body.blocks.add_node(BasicBlock {
            instructions: vec![
                // Empty args branch
                Instruction::Call(None, "__izel_auto_free".to_string(), vec![]),
                // Non-pointer operand branch
                Instruction::Call(
                    None,
                    "__izel_auto_free".to_string(),
                    vec![Operand::Constant(Constant::Int(42))],
                ),
                // Pointer operand (declares free)
                Instruction::Call(
                    None,
                    "__izel_auto_free".to_string(),
                    vec![Operand::Copy(Local(0))],
                ),
                // Pointer operand again (reuses existing free)
                Instruction::Call(
                    None,
                    "__izel_auto_free".to_string(),
                    vec![Operand::Copy(Local(0))],
                ),
            ],
            terminator: Some(Terminator::Return(None)),
        });
        body.entry = bb;
        cg.gen_mir_body(fn_val, &body)
            .expect("codegen should succeed");
        let ir = module.print_to_string().to_string();
        assert!(
            ir.contains("call void @free(ptr"),
            "ir was:
{ir}"
        );
    }
    #[test]
    fn test_v100_pillar3_codegen_https_and_ui_intrinsics() {
        let ctx = Context::create();
        let mut cg = Codegen::new(&ctx, "v100_p3", "");

        for _ in 0..2 {
            let _ = cg.get_izel_net_https_request();
            let _ = cg.get_izel_ui_window_open();
            let _ = cg.get_izel_ui_window_clear();
            let _ = cg.get_izel_ui_window_fill_rect();
            let _ = cg.get_izel_ui_window_draw_text();
            let _ = cg.get_izel_ui_window_present();
            let _ = cg.get_izel_ui_window_push_event();
            let _ = cg.get_izel_ui_window_poll_event();
            let _ = cg.get_izel_ui_window_get_pixel();
            let _ = cg.get_izel_ui_window_close();
        }

        let str_t = Type::Prim(PrimType::Str);
        let i32_t = Type::Prim(PrimType::I32);
        let i64_t = Type::Prim(PrimType::I64);

        let prog = HirModule {
            items: vec![
                HirItem::Forge(Box::new(intrinsic_forge(
                    9001,
                    "p3_https",
                    "net_https_request",
                    vec![
                        param(1, "m", str_t.clone()),
                        param(2, "u", str_t.clone()),
                        param(3, "b", str_t.clone()),
                        param(4, "c", str_t.clone()),
                        param(5, "t", i32_t.clone()),
                    ],
                    str_t.clone(),
                ))),
                HirItem::Forge(Box::new(intrinsic_forge(
                    9002,
                    "p3_open",
                    "ui_window_open",
                    vec![
                        param(1, "t", str_t.clone()),
                        param(2, "w", i32_t.clone()),
                        param(3, "h", i32_t.clone()),
                    ],
                    i32_t.clone(),
                ))),
                HirItem::Forge(Box::new(intrinsic_forge(
                    9003,
                    "p3_clear",
                    "ui_window_clear",
                    vec![param(1, "w", i32_t.clone()), param(2, "c", i32_t.clone())],
                    i32_t.clone(),
                ))),
                HirItem::Forge(Box::new(intrinsic_forge(
                    9004,
                    "p3_rect",
                    "ui_window_fill_rect",
                    vec![
                        param(1, "w", i32_t.clone()),
                        param(2, "x", i32_t.clone()),
                        param(3, "y", i32_t.clone()),
                        param(4, "rw", i32_t.clone()),
                        param(5, "rh", i32_t.clone()),
                        param(6, "c", i32_t.clone()),
                    ],
                    i32_t.clone(),
                ))),
                HirItem::Forge(Box::new(intrinsic_forge(
                    9005,
                    "p3_text",
                    "ui_window_draw_text",
                    vec![
                        param(1, "w", i32_t.clone()),
                        param(2, "x", i32_t.clone()),
                        param(3, "y", i32_t.clone()),
                        param(4, "s", str_t.clone()),
                        param(5, "c", i32_t.clone()),
                    ],
                    i32_t.clone(),
                ))),
                HirItem::Forge(Box::new(intrinsic_forge(
                    9006,
                    "p3_pres",
                    "ui_window_present",
                    vec![param(1, "w", i32_t.clone())],
                    i32_t.clone(),
                ))),
                HirItem::Forge(Box::new(intrinsic_forge(
                    9007,
                    "p3_push",
                    "ui_window_push_event",
                    vec![
                        param(1, "w", i32_t.clone()),
                        param(2, "k", i32_t.clone()),
                        param(3, "a", i32_t.clone()),
                        param(4, "b", i32_t.clone()),
                    ],
                    i32_t.clone(),
                ))),
                HirItem::Forge(Box::new(intrinsic_forge(
                    9008,
                    "p3_poll",
                    "ui_window_poll_event",
                    vec![param(1, "w", i32_t.clone())],
                    i64_t.clone(),
                ))),
                HirItem::Forge(Box::new(intrinsic_forge(
                    9009,
                    "p3_px",
                    "ui_window_get_pixel",
                    vec![
                        param(1, "w", i32_t.clone()),
                        param(2, "x", i32_t.clone()),
                        param(3, "y", i32_t.clone()),
                    ],
                    i32_t.clone(),
                ))),
                HirItem::Forge(Box::new(intrinsic_forge(
                    9010,
                    "p3_close",
                    "ui_window_close",
                    vec![param(1, "w", i32_t.clone())],
                    i32_t.clone(),
                ))),
            ],
        };
        cg.gen_module(&prog, &std::collections::HashMap::new())
            .expect("gen_module should succeed");
        let main_fn = cg
            .module
            .add_function("_iz_main", ctx.i32_type().fn_type(&[], false), None);
        let bb = ctx.append_basic_block(main_fn, "entry");
        cg.builder.position_at_end(bb);
        let _ = cg
            .builder
            .build_return(Some(&ctx.i32_type().const_int(0, false)));
        assert_eq!(cg.run_jit().unwrap(), 0);
    }
    #[test]
    fn test_v100_pillar4_bundled_linker_and_lld_link_resolution() {
        assert!(Codegen::is_lld_link_linker("lld-link"));
        assert!(Codegen::is_lld_link_linker("/opt/llvm/bin/lld-link.exe"));
        assert!(!Codegen::is_lld_link_linker("cc"));
        assert!(Codegen::is_ld_lld_linker("ld.lld"));
        assert!(Codegen::is_ld_lld_linker("/opt/llvm/bin/ld.lld"));
        assert!(!Codegen::is_ld_lld_linker("lld-link"));

        let prev = std::env::var("IZEL_CC").ok();
        std::env::remove_var("IZEL_CC");

        let tmp = std::env::temp_dir().join(format!(
            "izel_p4_linker_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        // Empty dir and None exe_dir -> fall back to platform default
        assert_eq!(Codegen::discover_bundled_linker(&tmp), None);
        let fallback = Codegen::resolve_linker_in_dir(Some(&tmp));
        assert!(!fallback.is_empty());
        assert!(!Codegen::resolve_linker_in_dir(None).is_empty());

        // Bundled linker present next to izelc -> discovered automatically
        #[cfg(not(windows))]
        {
            // Non-Windows must NOT pick bare lld-link
            let wrong_linker = tmp.join("lld-link");
            std::fs::write(&wrong_linker, "#!/bin/sh\nexit 0\n").unwrap();
            assert_eq!(Codegen::discover_bundled_linker(&tmp), None);

            // ld.lld is discovered when present
            let ld_lld = tmp.join("ld.lld");
            std::fs::write(&ld_lld, "#!/bin/sh\nexit 0\n").unwrap();
            assert_eq!(
                Codegen::discover_bundled_linker(&tmp),
                Some(ld_lld.to_string_lossy().into_owned())
            );
            assert_eq!(
                Codegen::resolve_linker_in_dir(Some(&tmp)),
                ld_lld.to_string_lossy()
            );

            // izel-cc takes priority over ld.lld
            let izel_cc = tmp.join("izel-cc");
            std::fs::write(&izel_cc, "#!/bin/sh\nexit 0\n").unwrap();
            assert_eq!(
                Codegen::discover_bundled_linker(&tmp),
                Some(izel_cc.to_string_lossy().into_owned())
            );
        }
        #[cfg(windows)]
        {
            // izel-cc.exe takes priority over clang.exe and lld-link.exe
            let lld_link = tmp.join("lld-link.exe");
            std::fs::write(&lld_link, "").unwrap();
            assert_eq!(
                Codegen::discover_bundled_linker(&tmp),
                Some(lld_link.to_string_lossy().into_owned())
            );
            let izel_cc = tmp.join("izel-cc.exe");
            std::fs::write(&izel_cc, "").unwrap();
            assert_eq!(
                Codegen::discover_bundled_linker(&tmp),
                Some(izel_cc.to_string_lossy().into_owned())
            );
            assert_eq!(
                Codegen::resolve_linker_in_dir(Some(&tmp)),
                izel_cc.to_string_lossy()
            );
        }

        // Exercise lld-link command construction branch via IZEL_CC pointing at nonexistent lld-link
        let missing_lld = tmp.join("missing_dir").join("lld-link");
        std::env::set_var("IZEL_CC", missing_lld.to_string_lossy().as_ref());
        let err = Codegen::link_executable(&tmp.join("a.o"), &tmp.join("a.exe"), false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("not found on PATH"));
        #[cfg(not(windows))]
        {
            let ld_lld_path = tmp.join("ld.lld");
            std::env::set_var("IZEL_CC", ld_lld_path.to_string_lossy().as_ref());
            let _ = Codegen::link_executable(&tmp.join("a.o"), &tmp.join("a.out"), false);
            // Bare ld.lld (no parent directory) exercises the None filter branch
            std::env::set_var("IZEL_CC", "ld.lld");
            let _ = Codegen::link_executable(&tmp.join("a.o"), &tmp.join("a.out"), false);
        }

        let _ = std::fs::remove_dir_all(&tmp);
        if let Some(v) = prev {
            std::env::set_var("IZEL_CC", v);
        } else {
            std::env::remove_var("IZEL_CC");
        }
    }
}
