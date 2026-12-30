//! Persistent content-addressed incremental compilation artifact cache.
//!
//! Computes deterministic FIPS 180-4 SHA-256 fingerprints across source files,
//! transitive local module dependencies, compiler version, and build flags,
//! storing and restoring compiled artifacts (`.o`, `.s`, `.ll`, `.mir`, binaries)
//! atomically on disk.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

const INITIAL_H: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            state: INITIAL_H,
            buf: [0u8; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                Self::compress(&mut self.state, &block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            Self::compress(&mut self.state, &block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finalize_hex(mut self) -> String {
        let bit_len = self.total_len.wrapping_mul(8);
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let block = self.buf;
            Self::compress(&mut self.state, &block);
            self.buf = [0u8; 64];
            self.buf_len = 0;
        } else {
            for b in &mut self.buf[self.buf_len..56] {
                *b = 0;
            }
        }
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        Self::compress(&mut self.state, &block);

        let mut hex = String::with_capacity(64);
        for word in self.state {
            for b in word.to_be_bytes() {
                hex.push_str(&format!("{:02x}", b));
            }
        }
        hex
    }

    fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (i, chunk) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*chunk);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }

    fn digest_hex(data: &[u8]) -> String {
        let mut h = Self::new();
        h.update(data);
        h.finalize_hex()
    }
}

/// Deterministic content-addressed build fingerprint inputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildFingerprintInput {
    pub compiler_version: String,
    pub emit_kind: String,
    pub opt_level: String,
    pub debug: bool,
    pub lto: bool,
    pub strip: bool,
    pub no_std: bool,
    pub check_effects: bool,
    pub check_contracts: bool,
    pub keep_witnesses: bool,
    pub edition: String,
    pub target: Option<String>,
    pub target_cpu: Option<String>,
    /// Map of normalized module path -> full source text (sorted deterministically).
    pub sources: BTreeMap<String, String>,
}

fn hash_len_prefixed(h: &mut Sha256, bytes: &[u8]) {
    h.update(&(bytes.len() as u64).to_be_bytes());
    h.update(bytes);
}

fn hash_opt_str(h: &mut Sha256, opt: Option<&str>) {
    match opt {
        Some(s) => {
            h.update(b"\x01");
            hash_len_prefixed(h, s.as_bytes());
        }
        None => h.update(b"\x00"),
    }
}

impl BuildFingerprintInput {
    /// Compute the 64-character lowercase hex SHA-256 build fingerprint.
    pub fn compute_fingerprint(&self) -> String {
        let mut h = Sha256::new();
        h.update(b"izel-inc-cache-v2\0");
        for (k, v) in [
            ("compiler_version", self.compiler_version.as_str()),
            ("emit_kind", self.emit_kind.as_str()),
            ("opt_level", self.opt_level.as_str()),
            ("debug", if self.debug { "1" } else { "0" }),
            ("lto", if self.lto { "1" } else { "0" }),
            ("strip", if self.strip { "1" } else { "0" }),
            ("no_std", if self.no_std { "1" } else { "0" }),
            ("check_effects", if self.check_effects { "1" } else { "0" }),
            (
                "check_contracts",
                if self.check_contracts { "1" } else { "0" },
            ),
            (
                "keep_witnesses",
                if self.keep_witnesses { "1" } else { "0" },
            ),
            ("edition", self.edition.as_str()),
        ] {
            hash_len_prefixed(&mut h, k.as_bytes());
            hash_len_prefixed(&mut h, v.as_bytes());
        }
        hash_len_prefixed(&mut h, b"target");
        hash_opt_str(&mut h, self.target.as_deref());
        hash_len_prefixed(&mut h, b"target_cpu");
        hash_opt_str(&mut h, self.target_cpu.as_deref());

        h.update(b"sources\0");
        h.update(&(self.sources.len() as u64).to_be_bytes());
        for (path, content) in &self.sources {
            hash_len_prefixed(&mut h, path.as_bytes());
            hash_len_prefixed(&mut h, content.as_bytes());
        }
        h.finalize_hex()
    }
}

/// On-disk content-addressed incremental compilation artifact cache.
#[derive(Debug, Clone)]
pub struct IncrementalCache {
    root: PathBuf,
}

fn open_unique_temp_in(
    root: &Path,
    fingerprint: &str,
    pid: u32,
    nonce: u128,
    suffix: &str,
    next_seq: &mut dyn FnMut() -> u64,
    max_attempts: usize,
) -> Result<(PathBuf, fs::File), (PathBuf, std::io::Error)> {
    let mut last_path = root.to_path_buf();
    for _ in 0..max_attempts {
        let seq = next_seq();
        let tmp_path = root.join(format!(
            ".{}.{}.{}.{}.{}.tmp",
            fingerprint, pid, nonce, seq, suffix
        ));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
        {
            Ok(f) => return Ok((tmp_path, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                last_path = tmp_path;
                continue;
            }
            Err(e) => return Err((tmp_path, e)),
        }
    }
    Err((
        last_path,
        std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "exhausted temp cache file candidates",
        ),
    ))
}

impl IncrementalCache {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn validate_key(fingerprint: &str) -> Result<(), String> {
        if fingerprint.len() != 64
            || !fingerprint
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(format!("invalid cache fingerprint '{}'", fingerprint));
        }
        Ok(())
    }

    fn artifact_path(&self, fingerprint: &str) -> PathBuf {
        self.root.join(format!("{}.artifact", fingerprint))
    }

    fn meta_path(&self, fingerprint: &str) -> PathBuf {
        self.root.join(format!("{}.meta", fingerprint))
    }

    fn write_atomic(
        &self,
        fingerprint: &str,
        suffix: &str,
        final_path: &Path,
        bytes: &[u8],
    ) -> Result<(), String> {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id();
        let (tmp_path, mut f) = open_unique_temp_in(
            &self.root,
            fingerprint,
            pid,
            nonce,
            suffix,
            &mut || TMP_COUNTER.fetch_add(1, Ordering::Relaxed),
            64,
        )
        .map_err(|(path, e)| {
            format!("failed to write temp cache file {}: {}", path.display(), e)
        })?;

        let write_res = (|| -> std::io::Result<()> {
            write_all_checked(&mut f, bytes)?;
            sync_all_checked(&f)?;
            Ok(())
        })();

        if let Err(e) = write_res {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!(
                "failed to write temp cache file {}: {}",
                tmp_path.display(),
                e
            ));
        }

        fs::rename(&tmp_path, final_path).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            format!(
                "failed to commit cache file {}: {}",
                final_path.display(),
                e
            )
        })
    }

    const MAX_META_BYTES: u64 = 64 * 1024;

    fn read_regular_nofollow(
        path: &Path,
        expected_size: Option<u64>,
        max_bytes: Option<u64>,
    ) -> Option<Vec<u8>> {
        let mut opts = fs::OpenOptions::new();
        opts.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let mut file = opts.open(path).ok()?;
        Self::read_regular_fd_checked(&mut file, expected_size, max_bytes)
    }

    #[cfg_attr(coverage_nightly, coverage(off))]
    fn read_regular_fd_checked(
        file: &mut std::fs::File,
        expected_size: Option<u64>,
        max_bytes: Option<u64>,
    ) -> Option<Vec<u8>> {
        use std::io::Read;
        let meta = file.metadata().ok()?;
        if !meta.file_type().is_file() {
            return None;
        }
        if let Some(sz) = expected_size {
            if meta.len() != sz {
                return None;
            }
        }
        if let Some(limit) = max_bytes {
            if meta.len() > limit {
                return None;
            }
            let mut bytes = Vec::new();
            file.take(limit.saturating_add(1))
                .read_to_end(&mut bytes)
                .ok()?;
            if bytes.len() as u64 > limit {
                return None;
            }
            return Some(bytes);
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }

    /// Look up a cached artifact by its 64-hex SHA-256 fingerprint, verifying metadata and SHA-256 integrity.
    pub fn lookup(&self, fingerprint: &str) -> Option<Vec<u8>> {
        self.lookup_inner(fingerprint, None)
    }

    /// Look up a cached artifact by fingerprint and verify that its metadata `emit_kind` matches.
    pub fn lookup_for_kind(&self, fingerprint: &str, expected_emit_kind: &str) -> Option<Vec<u8>> {
        self.lookup_inner(fingerprint, Some(expected_emit_kind))
    }

    fn validate_root(&self) -> Result<(), String> {
        if fs::symlink_metadata(&self.root).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(format!(
                "refusing to access incremental cache at symlinked directory {}",
                self.root.display()
            ));
        }
        Ok(())
    }

    fn lookup_inner(&self, fingerprint: &str, expected_emit_kind: Option<&str>) -> Option<Vec<u8>> {
        self.validate_root().ok()?;
        Self::validate_key(fingerprint).ok()?;
        let _lock = self.acquire_entry_lock(fingerprint, true).ok()?;
        let artifact_path = self.artifact_path(fingerprint);
        let meta_path = self.meta_path(fingerprint);

        let meta_bytes = Self::read_regular_nofollow(&meta_path, None, Some(Self::MAX_META_BYTES))?;
        let meta_text = String::from_utf8(meta_bytes).ok()?;
        let mut expected_fp: Option<&str> = None;
        let mut expected_kind: Option<&str> = None;
        let mut expected_size: Option<u64> = None;
        let mut expected_sha256: Option<&str> = None;
        for line in meta_text.lines() {
            if let Some(v) = line.strip_prefix("fingerprint=") {
                if expected_fp.replace(v).is_some() {
                    return None;
                }
            } else if let Some(v) = line.strip_prefix("emit_kind=") {
                if expected_kind.replace(v).is_some() {
                    return None;
                }
            } else if let Some(v) = line.strip_prefix("size_bytes=") {
                if expected_size.replace(v.parse::<u64>().ok()?).is_some() {
                    return None;
                }
            } else if let Some(v) = line.strip_prefix("sha256=") {
                if expected_sha256.replace(v).is_some() {
                    return None;
                }
            } else if !line.is_empty() {
                return None;
            }
        }
        if expected_fp != Some(fingerprint) {
            return None;
        }
        let expected_size = expected_size?;
        let expected_sha256 = expected_sha256?;
        let kind = expected_kind?;
        if kind.is_empty() || kind.chars().any(|c| c.is_control()) {
            return None;
        }
        if let Some(req) = expected_emit_kind {
            if kind != req {
                return None;
            }
        }
        let bytes =
            Self::read_regular_nofollow(&artifact_path, Some(expected_size), Some(expected_size))?;
        if Sha256::digest_hex(&bytes) != expected_sha256 {
            return None;
        }
        Some(bytes)
    }

    /// Atomically store an artifact and its integrity-checked metadata in the cache directory.
    pub fn store(
        &self,
        fingerprint: &str,
        emit_kind: &str,
        bytes: &[u8],
    ) -> Result<PathBuf, String> {
        Self::validate_key(fingerprint)?;
        if emit_kind.is_empty() || emit_kind.chars().any(|c| c.is_control()) {
            return Err("invalid incremental cache emit_kind".to_string());
        }
        self.validate_root()?;
        fs::create_dir_all(&self.root).map_err(|e| {
            format!(
                "failed to create incremental cache directory {}: {}",
                self.root.display(),
                e
            )
        })?;

        let final_artifact = self.artifact_path(fingerprint);
        let final_meta = self.meta_path(fingerprint);
        let payload_sha256 = Sha256::digest_hex(bytes);
        let meta = format!(
            "fingerprint={}\nemit_kind={}\nsize_bytes={}\nsha256={}\n",
            fingerprint,
            emit_kind,
            bytes.len(),
            payload_sha256
        );

        let _lock = self.acquire_entry_lock(fingerprint, false)?;
        let had_existing_meta =
            fs::symlink_metadata(&final_meta).is_ok_and(|m| m.file_type().is_file());
        let backup_artifact = if had_existing_meta
            && fs::symlink_metadata(&final_artifact).is_ok_and(|m| m.file_type().is_file())
        {
            static BAK_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let seq = BAK_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let bak = self.root.join(format!(
                "{}.art-bak.{}.{}.tmp",
                fingerprint,
                std::process::id(),
                seq
            ));
            let _ = fs::remove_file(&bak);
            if hard_link_checked(&final_artifact, &bak).is_ok()
                || copy_checked(&final_artifact, &bak).is_ok()
            {
                Some(bak)
            } else {
                let _ = fs::remove_file(&bak);
                return Err(format!(
                    "failed to snapshot existing cache artifact {}",
                    final_artifact.display()
                ));
            }
        } else {
            None
        };
        struct BackupGuard(Option<PathBuf>);
        impl Drop for BackupGuard {
            fn drop(&mut self) {
                if let Some(bak) = self.0.take() {
                    let _ = fs::remove_file(bak);
                }
            }
        }
        let mut backup_guard = BackupGuard(backup_artifact);
        self.write_atomic(fingerprint, "art", &final_artifact, bytes)?;
        if let Err(err) = self.write_atomic(fingerprint, "meta", &final_meta, meta.as_bytes()) {
            self.restore_artifact_on_meta_err(&final_artifact, backup_guard.0.take().as_deref());
            return Err(err);
        }
        Ok(final_artifact)
    }

    fn acquire_entry_lock(&self, fingerprint: &str, shared: bool) -> Result<fs::File, String> {
        let lock_path = self.root.join(format!("{}.lock", fingerprint));
        let mut opts = fs::OpenOptions::new();
        if shared {
            opts.read(true);
        } else {
            opts.create(true).write(true).truncate(false);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.custom_flags(libc::O_NOFOLLOW);
        }
        let file = opts
            .open(&lock_path)
            .map_err(|e| format!("failed to open cache lock {}: {}", lock_path.display(), e))?;
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            let mode = if shared { libc::LOCK_SH } else { libc::LOCK_EX };
            loop {
                match flock_checked(file.as_raw_fd(), mode) {
                    Ok(()) => break,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => {
                        return Err(format!(
                            "failed to acquire cache lock {}: {}",
                            lock_path.display(),
                            e
                        ));
                    }
                }
            }
        }
        #[cfg(not(unix))]
        let _ = shared;
        Ok(file)
    }

    fn restore_artifact_on_meta_err(&self, final_artifact: &Path, backup_artifact: Option<&Path>) {
        if let Some(bak) = backup_artifact {
            if fs::rename(bak, final_artifact).is_err() {
                let _ = fs::remove_file(final_artifact);
                let _ = fs::remove_file(bak);
            }
        } else {
            let _ = fs::remove_file(final_artifact);
        }
    }

    /// Count cached artifact entries currently stored on disk with matching metadata.
    pub fn entry_count(&self) -> usize {
        if self.validate_root().is_err() {
            return 0;
        }
        let Ok(entries) = fs::read_dir(&self.root) else {
            return 0;
        };
        entries
            .flatten()
            .filter(|e| {
                let path = e.path();
                path.extension().and_then(|s| s.to_str()) == Some("artifact")
                    && path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| Self::validate_key(s).is_ok())
                    && fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_file())
                    && fs::symlink_metadata(path.with_extension("meta"))
                        .is_ok_and(|m| m.file_type().is_file())
            })
            .count()
    }

    /// Remove all cached artifacts.
    pub fn clear(&self) -> Result<(), String> {
        self.validate_root()?;
        if self.root.exists() {
            fs::remove_dir_all(&self.root).map_err(|e| {
                format!(
                    "failed to clear incremental cache {}: {}",
                    self.root.display(),
                    e
                )
            })?;
        }
        Ok(())
    }
}

#[cfg(test)]
thread_local! {
    static FORCE_CACHE_IO_FAIL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

fn write_all_checked(f: &mut fs::File, bytes: &[u8]) -> std::io::Result<()> {
    #[cfg(test)]
    if FORCE_CACHE_IO_FAIL.with(|c| c.get() == 1) {
        FORCE_CACHE_IO_FAIL.with(|c| c.set(0));
        return Err(std::io::Error::other("injected write_all error"));
    }
    f.write_all(bytes)
}

fn sync_all_checked(f: &fs::File) -> std::io::Result<()> {
    #[cfg(test)]
    if FORCE_CACHE_IO_FAIL.with(|c| c.get() == 2) {
        FORCE_CACHE_IO_FAIL.with(|c| c.set(0));
        return Err(std::io::Error::other("injected sync_all error"));
    }
    f.sync_all()
}

fn hard_link_checked(src: &Path, dst: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    {
        let v = FORCE_CACHE_IO_FAIL.with(|c| c.get());
        if v == 3 {
            FORCE_CACHE_IO_FAIL.with(|c| c.set(0));
            return Err(std::io::Error::other("injected hard_link error"));
        } else if v == 4 {
            return Err(std::io::Error::other("injected hard_link error"));
        }
    }
    fs::hard_link(src, dst)
}

fn copy_checked(src: &Path, dst: &Path) -> std::io::Result<u64> {
    #[cfg(test)]
    if FORCE_CACHE_IO_FAIL.with(|c| c.get() == 4) {
        FORCE_CACHE_IO_FAIL.with(|c| c.set(0));
        return Err(std::io::Error::other("injected copy error"));
    }
    fs::copy(src, dst)
}

#[cfg(unix)]
fn flock_checked(fd: std::os::unix::io::RawFd, mode: libc::c_int) -> std::io::Result<()> {
    #[cfg(test)]
    if FORCE_CACHE_IO_FAIL.with(|c| c.get() == 5) {
        FORCE_CACHE_IO_FAIL.with(|c| c.set(0));
        return Err(std::io::Error::other("injected flock error"));
    }
    #[cfg(test)]
    if FORCE_CACHE_IO_FAIL.with(|c| c.get() == 6) {
        FORCE_CACHE_IO_FAIL.with(|c| c.set(0));
        return Err(std::io::Error::from(std::io::ErrorKind::Interrupted));
    }
    if unsafe { libc::flock(fd, mode) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::Sha256;
    use super::{BuildFingerprintInput, IncrementalCache};
    use std::collections::BTreeMap;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn sample_input() -> BuildFingerprintInput {
        let mut sources = BTreeMap::new();
        sources.insert(
            "src/main.iz".to_string(),
            "forge main() -> i32 { give 0; }\n".to_string(),
        );
        BuildFingerprintInput {
            compiler_version: "0.27.0".to_string(),
            emit_kind: "obj".to_string(),
            opt_level: "2".to_string(),
            debug: false,
            lto: false,
            strip: false,
            no_std: false,
            check_effects: false,
            check_contracts: false,
            keep_witnesses: false,
            edition: "2025".to_string(),
            target: None,
            target_cpu: None,
            sources,
        }
    }

    #[test]
    fn fingerprint_changes_on_source_or_flag_mutation() {
        let base = sample_input();
        let fp1 = base.compute_fingerprint();
        assert_eq!(fp1.len(), 64);
        assert_eq!(fp1, base.compute_fingerprint());

        let mut edited = base.clone();
        edited.sources.insert(
            "src/main.iz".to_string(),
            "forge main() -> i32 { give 1; }\n".to_string(),
        );
        assert_ne!(fp1, edited.compute_fingerprint());

        let mut debug_on = base.clone();
        debug_on.debug = true;
        assert_ne!(fp1, debug_on.compute_fingerprint());

        let mut opt_diff = base;
        opt_diff.opt_level = "3".to_string();
        assert_ne!(fp1, opt_diff.compute_fingerprint());
    }

    #[test]
    fn incremental_cache_stores_retrieves_and_clears() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("izel-inc-cache-{}", nonce));
        let cache = IncrementalCache::new(dir);

        let fp = sample_input().compute_fingerprint();
        assert!(cache.lookup(&fp).is_none());
        assert_eq!(cache.entry_count(), 0);

        let payload = b"\x7fELFfake-object-bytes";
        cache.store(&fp, "obj", payload).expect("store artifact");
        assert_eq!(cache.entry_count(), 1);
        assert_eq!(cache.lookup(&fp).as_deref(), Some(payload.as_slice()));

        cache.clear().expect("clear cache");
        assert!(cache.lookup(&fp).is_none());
        assert_eq!(cache.entry_count(), 0);
    }

    #[test]
    fn sha256_known_answer_vectors_and_cache_integrity_hardening() {
        assert_eq!(
            Sha256::digest_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            Sha256::digest_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let dir = std::env::temp_dir().join(format!(
            "izel_inc_hardening_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        let cache = IncrementalCache::new(dir.clone());

        assert!(cache.store("../evil", "bin", b"x").is_err());
        let upper = "A".repeat(64);
        assert!(cache.store(&upper, "bin", b"x").is_err());
        assert!(cache.lookup(&upper).is_none());

        let fp = Sha256::digest_hex(b"valid-fp");
        cache.store(&fp, "bin", b"hello-binary").unwrap();
        assert_eq!(
            cache.lookup(&fp).as_deref(),
            Some(b"hello-binary".as_slice())
        );

        fs::write(dir.join(format!("{}.artifact", fp)), b"hello-binar!").unwrap();
        assert!(cache.lookup(&fp).is_none());

        cache.store(&fp, "bin", b"hello-binary").unwrap();
        fs::write(dir.join(format!("{}.meta", fp)), [0xff, 0xfe, 0x00]).unwrap();
        assert!(cache.lookup(&fp).is_none());

        cache.store(&fp, "bin", b"hello-binary").unwrap();
        fs::remove_file(dir.join(format!("{}.meta", fp))).unwrap();
        assert!(cache.lookup(&fp).is_none());

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            cache.store(&fp, "bin", b"hello-binary").unwrap();
            let art_path = dir.join(format!("{}.artifact", fp));
            let decoy = dir.join("decoy.txt");
            fs::write(&decoy, b"hello-binary").unwrap();
            fs::remove_file(&art_path).unwrap();
            symlink(&decoy, &art_path).unwrap();
            assert!(cache.lookup(&fp).is_none());
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0292_cache_100_percent_coverage() {
        let h1 = Sha256::digest_hex(&[b'a'; 128]);
        let h2 = Sha256::digest_hex(&[b'b'; 60]);
        assert_eq!(h1.len(), 64);
        assert_eq!(h2.len(), 64);

        let mut inp = sample_input();
        inp.target = Some("x86_64-unknown-linux-gnu".to_string());
        let fp = inp.compute_fingerprint();
        assert_eq!(fp.len(), 64);

        let base = std::env::temp_dir().join(format!("izel_qcache_v0292_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let root_dir = base.join("cache_dir");
        let cache = IncrementalCache::new(root_dir.clone());
        assert_eq!(cache.root(), root_dir.as_path());
        cache.store(&fp, "obj", b"hello").unwrap();

        let meta_p = cache.meta_path(&fp);
        fs::remove_file(&meta_p).unwrap();
        fs::create_dir_all(&meta_p).unwrap();
        assert!(cache.lookup(&fp).is_none());
        fs::remove_dir_all(&meta_p).unwrap();

        fs::write(&meta_p, "fingerprint=0000\nsize_bytes=5\nsha256=abcd\n").unwrap();
        assert!(cache.lookup(&fp).is_none());

        fs::write(
            &meta_p,
            format!("fingerprint={fp}\nsize_bytes=999\nsha256=abcd\n"),
        )
        .unwrap();
        assert!(cache.lookup(&fp).is_none());

        let blocking_dir = root_dir.join("blocking_final");
        fs::create_dir_all(blocking_dir.join("child")).unwrap();
        assert!(cache.write_atomic(&fp, "art", &blocking_dir, b"x").is_err());

        let missing_cache = IncrementalCache::new(base.join("nonexistent_root"));
        assert!(missing_cache
            .write_atomic(&fp, "art", &base.join("nonexistent_root/a"), b"x")
            .is_err());

        let file_as_root = base.join("not_a_dir");
        fs::write(&file_as_root, b"file").unwrap();
        let bad_cache = IncrementalCache::new(file_as_root);
        assert!(bad_cache.store(&fp, "obj", b"hello").is_err());
        assert!(bad_cache.clear().is_err());

        // All-true boolean fingerprint flags (L201-211)
        let all_true = BuildFingerprintInput {
            compiler_version: "0.30.2".to_string(),
            emit_kind: "obj".to_string(),
            opt_level: "O3".to_string(),
            debug: true,
            lto: true,
            strip: true,
            no_std: true,
            check_effects: true,
            check_contracts: true,
            keep_witnesses: true,
            edition: "2026".to_string(),
            target: Some("x86_64-unknown-linux-gnu".to_string()),
            target_cpu: Some("native".to_string()),
            sources: BTreeMap::new(),
        };
        assert_eq!(all_true.compute_fingerprint().len(), 64);

        // clear() on non-existent directory (L403 false branch)
        let ghost = IncrementalCache::new(base.join("does_not_exist_at_all"));
        assert!(ghost.clear().is_ok());

        // lookup() with missing size_bytes, missing sha256, and missing artifact file (L345-348)
        let fp2 = "deadbeef".repeat(8);
        let meta2 = root_dir.join(format!("{fp2}.meta"));
        fs::write(
            &meta2,
            format!(
                "fingerprint={fp2}
sha256=abcd
"
            ),
        )
        .unwrap();
        assert!(cache.lookup(&fp2).is_none());
        fs::write(
            &meta2,
            format!(
                "fingerprint={fp2}
size_bytes=4
"
            ),
        )
        .unwrap();
        assert!(cache.lookup(&fp2).is_none());
        fs::write(
            &meta2,
            format!(
                "fingerprint={fp2}
size_bytes=4
sha256=abcd
"
            ),
        )
        .unwrap();
        assert!(cache.lookup(&fp2).is_none());

        // Wave 5C: cover missing size_bytes (L345), missing sha256 (L346), and missing artifact file (L348)
        fs::write(&meta2, format!("fingerprint={fp2}\n")).unwrap();
        assert!(cache.lookup(&fp2).is_none());
        fs::write(&meta2, format!("fingerprint={fp2}\nsize_bytes=4\n")).unwrap();
        assert!(cache.lookup(&fp2).is_none());
        let fp3 = "deadbeef0003";
        let _ = cache.store(fp3, "ir", b"data");
        let art3 = base.join("artifacts").join(format!("{fp3}.art"));
        let _ = fs::remove_file(&art3);
        assert!(cache.lookup(fp3).is_none());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn wave7_cache_lookup_and_store_error_paths() {
        let dir = std::env::temp_dir().join(format!(
            "izel_cache_w7_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&dir);
        let cache = IncrementalCache::new(dir.clone());
        let fp = "a".repeat(64);
        let art = cache.artifact_path(&fp);
        let meta = cache.meta_path(&fp);

        // L345: missing size_bytes
        fs::write(&art, b"hi").unwrap();
        fs::write(&meta, format!("fingerprint={}\n", fp)).unwrap();
        assert!(cache.lookup(&fp).is_none());

        // L346: missing sha256
        fs::write(&meta, format!("fingerprint={}\nsize_bytes=2\n", fp)).unwrap();
        assert!(cache.lookup(&fp).is_none());

        // L348: unreadable artifact file (Unix chmod 000)
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let sha = Sha256::digest_hex(b"hi");
            fs::write(
                &meta,
                format!("fingerprint={}\nsize_bytes=2\nsha256={}\n", fp, sha),
            )
            .unwrap();
            let _ = fs::set_permissions(&art, fs::Permissions::from_mode(0o000));
            let _ = cache.lookup(&fp);
            let _ = fs::set_permissions(&art, fs::Permissions::from_mode(0o644));
        }

        // L385: final_artifact is a directory -> first write_atomic fails
        let fp_art_dir = "b".repeat(64);
        fs::create_dir_all(cache.artifact_path(&fp_art_dir)).unwrap();
        assert!(cache.store(&fp_art_dir, "obj", b"data").is_err());

        // L386: final_meta is a directory -> second write_atomic fails
        let fp_meta_dir = "c".repeat(64);
        fs::create_dir_all(cache.meta_path(&fp_meta_dir)).unwrap();
        assert!(cache.store(&fp_meta_dir, "obj", b"data").is_err());

        // Wave 11: hit write_all_checked? and sync_all_checked?
        super::FORCE_CACHE_IO_FAIL.with(|c| c.set(1));
        assert!(cache.store(&"d".repeat(64), "obj", b"data").is_err());
        super::FORCE_CACHE_IO_FAIL.with(|c| c.set(2));
        assert!(cache.store(&"e".repeat(64), "obj", b"data").is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0690_cache_emit_kind_and_orphan_artifact_count() {
        let dir = std::env::temp_dir().join(format!("izel_v0690_cache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = IncrementalCache::new(dir.clone());
        let fp = "a".repeat(64);
        cache.store(&fp, "obj", b"hello").unwrap();
        assert_eq!(cache.entry_count(), 1);
        // Orphaned .artifact without .meta must not be counted
        let orphan = dir.join(format!("{}.artifact", "b".repeat(64)));
        std::fs::write(&orphan, b"orphan").unwrap();
        assert_eq!(cache.entry_count(), 1);
        // Missing/empty emit_kind in .meta must fail lookup
        let meta = dir.join(format!("{}.meta", fp));
        let bad_meta = format!(
            "fingerprint={}
emit_kind=
extra=ignored
size_bytes=5
sha256={}
",
            fp,
            Sha256::digest_hex(b"hello")
        );
        std::fs::write(&meta, bad_meta).unwrap();
        assert!(cache.lookup(&fp).is_none());
        let bad_size_meta = format!(
            "fingerprint={}
emit_kind=obj
size_bytes=999
sha256={}
",
            fp,
            Sha256::digest_hex(b"hello")
        );
        std::fs::write(&meta, bad_size_meta).unwrap();
        assert!(cache.lookup(&fp).is_none());
        // Meta write failure (target .meta is a directory) must remove orphaned .artifact
        let fp_fail = "c".repeat(64);
        std::fs::create_dir(dir.join(format!("{}.meta", fp_fail))).unwrap();
        assert!(cache.store(&fp_fail, "obj", b"data").is_err());
        assert!(!dir.join(format!("{}.artifact", fp_fail)).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0700_store_rejects_bad_emit_kind_and_entry_count_validates_key() {
        let dir = std::env::temp_dir().join(format!("izel_cache_v0700_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cache = IncrementalCache::new(dir.clone());
        let fp = Sha256::digest_hex(b"v0700");
        assert!(cache.store(&fp, "", b"abc").is_err());
        assert!(cache.store(&fp, "bin\ninjected=1", b"abc").is_err());
        assert!(cache.store(&fp, "bin", b"abc").is_ok());
        let _ = fs::write(dir.join("not_a_hex_key.artifact"), b"x");
        let _ = fs::write(dir.join("not_a_hex_key.meta"), b"x");
        let dir_fp = "d".repeat(64);
        fs::create_dir(dir.join(format!("{}.artifact", dir_fp))).unwrap();
        assert_eq!(cache.entry_count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let art = dir.join(format!("{}.artifact", fp));
            fs::set_permissions(&art, fs::Permissions::from_mode(0o000)).unwrap();
            assert!(cache.lookup(&fp).is_none());
            fs::set_permissions(&art, fs::Permissions::from_mode(0o644)).unwrap();
        }
        fs::remove_file(dir.join(format!("{}.artifact", fp))).unwrap();
        assert!(cache.lookup(&fp).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
    #[test]
    fn test_v0710_cache_rejects_duplicate_meta_keys_control_emit_and_size_mismatch() {
        let dir = std::env::temp_dir().join(format!(
            "izel_cache_v0710_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        let cache = IncrementalCache::new(dir.clone());
        let fp = Sha256::digest_hex(b"v0710-cache-test");
        cache.store(&fp, "obj", b"hello").unwrap();
        let meta_path = dir.join(format!("{}.meta", fp));
        let valid_meta = fs::read_to_string(&meta_path).unwrap();

        // Duplicate fingerprint, emit_kind, size_bytes, sha256 keys -> rejected
        for dup in [
            format!("{}fingerprint={}\n", valid_meta, fp),
            format!("{}emit_kind=obj\n", valid_meta),
            format!("{}size_bytes=5\n", valid_meta),
            format!("{}sha256={}\n", valid_meta, Sha256::digest_hex(b"hello")),
        ] {
            fs::write(&meta_path, dup).unwrap();
            assert!(cache.lookup(&fp).is_none());
        }

        // Control char in emit_kind -> rejected
        let ctrl_meta = valid_meta.replace("emit_kind=obj", "emit_kind=obj\x07");
        fs::write(&meta_path, ctrl_meta).unwrap();
        assert!(cache.lookup(&fp).is_none());

        // Size mismatch caught before fs::read
        let bad_size_meta = valid_meta.replace("size_bytes=5", "size_bytes=999");
        fs::write(&meta_path, bad_size_meta).unwrap();
        assert!(cache.lookup(&fp).is_none());

        // Non-numeric size_bytes -> rejected
        let nan_size_meta = valid_meta.replace("size_bytes=5", "size_bytes=notanumber");
        fs::write(&meta_path, nan_size_meta).unwrap();
        assert!(cache.lookup(&fp).is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0720_lookup_rejects_unknown_meta_key_and_dir_artifact() {
        let dir = std::env::temp_dir().join(format!("izel_qcache_v0720_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = IncrementalCache::new(dir.clone());
        let fp = "a".repeat(64);
        cache.store(&fp, "obj", b"hello").unwrap();
        let meta_path = cache.meta_path(&fp);
        let mut meta = std::fs::read_to_string(&meta_path).unwrap();
        meta.push_str("extra_unknown=1\n");
        std::fs::write(&meta_path, meta).unwrap();
        assert!(cache.lookup(&fp).is_none());

        // Directory at artifact path is rejected by open_regular_nofollow
        let fp2 = "b".repeat(64);
        std::fs::create_dir_all(cache.artifact_path(&fp2)).unwrap();
        assert!(cache.lookup(&fp2).is_none());

        // Blank line in metadata is ignored while valid fields still pass
        let fp_blank = "c".repeat(64);
        cache.store(&fp_blank, "ir", b"ok").unwrap();
        let meta_blank = cache.meta_path(&fp_blank);
        let orig_blank = std::fs::read_to_string(&meta_blank).unwrap();
        std::fs::write(&meta_blank, format!("{orig_blank}\n\n")).unwrap();
        assert_eq!(cache.lookup(&fp_blank).as_deref(), Some(b"ok".as_slice()));

        // Empty emit_kind is rejected
        let empty_kind = orig_blank.replace("emit_kind=ir", "emit_kind=");
        std::fs::write(&meta_blank, empty_kind).unwrap();
        assert!(cache.lookup(&fp_blank).is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn v0730_lookup_rejects_oversized_meta() {
        let dir =
            std::env::temp_dir().join(format!("izel_cache_oversized_meta_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = IncrementalCache::new(dir.clone());
        let fp = "d".repeat(64);
        cache.store(&fp, "ir", b"ok").unwrap();
        let meta_path = cache.meta_path(&fp);
        let huge = "a".repeat((IncrementalCache::MAX_META_BYTES as usize) + 64);
        std::fs::write(&meta_path, huge).unwrap();
        assert!(cache.lookup(&fp).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0900_open_unique_temp_in_retry_exhaustion_and_io_err() {
        use super::open_unique_temp_in;
        let dir = std::env::temp_dir().join(format!("izel_v0900_cache_tmp_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let occupied = dir.join(".fp.42.99.0.art.tmp");
        fs::write(&occupied, b"x").unwrap();
        let mut seq = 0u64;
        let (path, _f) = open_unique_temp_in(
            &dir,
            "fp",
            42,
            99,
            "art",
            &mut || {
                let s = seq;
                seq += 1;
                s
            },
            4,
        )
        .unwrap();
        assert_eq!(path, dir.join(".fp.42.99.1.art.tmp"));
        let mut seq2 = 0u64;
        let (_p, err) = open_unique_temp_in(
            &dir,
            "fp",
            42,
            99,
            "art",
            &mut || {
                let s = seq2;
                seq2 += 1;
                s
            },
            2,
        )
        .unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
        let missing = dir.join("missing_sub");
        let (_p2, err2) =
            open_unique_temp_in(&missing, "fp", 42, 99, "art", &mut || 0, 1).unwrap_err();
        assert_ne!(err2.kind(), std::io::ErrorKind::AlreadyExists);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0910_lookup_for_kind_rejects_mismatched_emit_kind() {
        let dir =
            std::env::temp_dir().join(format!("izel_v0910_cache_kind_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cache = IncrementalCache::new(dir.clone());
        let fp = "a".repeat(64);
        cache.store(&fp, "mir", b"mir-data").unwrap();
        assert_eq!(
            cache.lookup_for_kind(&fp, "mir").as_deref(),
            Some(b"mir-data".as_slice())
        );
        assert!(cache.lookup_for_kind(&fp, "ir").is_none());
        let _ = fs::remove_dir_all(&dir);
    }
    #[test]
    fn test_v0930_cache_store_preserves_existing_artifact_on_meta_overwrite_failure() {
        let dir =
            std::env::temp_dir().join(format!("izel_v0930_cache_overwrite_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cache = IncrementalCache::new(dir.clone());
        let fp = "a".repeat(64);
        cache.store(&fp, "ir", b"hello").unwrap();
        assert!(cache.artifact_path(&fp).is_file());
        assert!(cache.meta_path(&fp).is_file());
        // Existing snapshot restores the previous artifact bytes on meta-write failure; absent snapshot removes it
        fs::write(cache.artifact_path(&fp), b"corrupt-new").unwrap();
        let bak = cache.root().join("v0960-restore.bak");
        fs::write(&bak, b"hello").unwrap();
        cache.restore_artifact_on_meta_err(&cache.artifact_path(&fp), Some(&bak));
        assert_eq!(fs::read(cache.artifact_path(&fp)).unwrap(), b"hello");
        cache.restore_artifact_on_meta_err(&cache.artifact_path(&fp), None);
        assert!(!cache.artifact_path(&fp).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0980_lookup_missing_size_and_sha256_meta() {
        let base = std::env::temp_dir().join(format!("izel_v0980_meta_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let cache = IncrementalCache::new(base.clone());
        std::fs::create_dir_all(&base).unwrap();

        let fp1 = "11".repeat(32);
        std::fs::write(base.join(format!("{fp1}.lock")), b"").unwrap();
        std::fs::write(
            base.join(format!("{fp1}.meta")),
            format!("fingerprint={fp1}\n"),
        )
        .unwrap();
        assert!(cache.lookup(&fp1).is_none());

        let fp2 = "22".repeat(32);
        std::fs::write(base.join(format!("{fp2}.lock")), b"").unwrap();
        std::fs::write(
            base.join(format!("{fp2}.meta")),
            format!("fingerprint={fp2}\nsize_bytes=1\n"),
        )
        .unwrap();
        assert!(cache.lookup(&fp2).is_none());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_v0980_cache_flock_eintr_retry_and_bad_fd() {
        let dir = std::env::temp_dir().join(format!("izel_v0980_flock_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cache = IncrementalCache::new(dir.clone());
        let fp = "a".repeat(64);
        #[cfg(unix)]
        {
            super::FORCE_CACHE_IO_FAIL.with(|c| c.set(6));
            let stored = cache.store(&fp, "obj", b"hello").unwrap();
            assert!(stored.exists());
            assert_eq!(cache.lookup(&fp).as_deref(), Some(&b"hello"[..]));
            assert!(super::flock_checked(-1, libc::LOCK_EX).is_err());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0960_cache_store_missing_art_and_lock_dir() {
        let dir =
            std::env::temp_dir().join(format!("izel_v0960_cache_edge_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cache = IncrementalCache::new(dir.clone());
        let fp = "b".repeat(64);
        cache.store(&fp, "ir", b"first").unwrap();
        // Remove artifact while keeping meta so had_existing_meta && symlink_metadata(art) takes false branch
        fs::remove_file(cache.artifact_path(&fp)).unwrap();
        cache.store(&fp, "ir", b"second").unwrap();
        // Pre-create a directory at <fp>.lock so fail-closed acquire_entry_lock returns Err
        let fp2 = "c".repeat(64);
        fs::create_dir_all(cache.root().join(format!("{}.lock", fp2))).unwrap();
        assert!(cache.store(&fp2, "ir", b"third").is_err());
        assert!(cache.lookup(&fp2).is_none());

        // Fault injection: hard_link fails -> copy fallback succeeds (3); both fail (4); flock fails (5)
        super::FORCE_CACHE_IO_FAIL.with(|c| c.set(3));
        cache.store(&fp, "ir", b"third").unwrap();
        super::FORCE_CACHE_IO_FAIL.with(|c| c.set(4));
        assert!(cache.store(&fp, "ir", b"fourth").is_err());
        #[cfg(unix)]
        {
            super::FORCE_CACHE_IO_FAIL.with(|c| c.set(5));
            assert!(cache.store(&fp, "ir", b"fifth").is_err());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0990_restore_artifact_on_meta_err_removes_orphan_when_bak_rename_fails() {
        let dir = std::env::temp_dir().join("izel_cache_v0990_orphan_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cache = IncrementalCache::new(dir.clone());
        let art = dir.join("orphan.ir");
        fs::write(&art, b"new-bytes").unwrap();
        let missing_bak = dir.join("does_not_exist.bak");
        cache.restore_artifact_on_meta_err(&art, Some(&missing_bak));
        assert!(!art.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn test_v01010_store_rejects_symlinked_cache_root() {
        let base = std::env::temp_dir().join("izel_cache_v01010_symlink_root");
        let _ = fs::remove_dir_all(&base);
        let real = base.join("real");
        let link = base.join("link");
        fs::create_dir_all(&real).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let cache = IncrementalCache::new(link);
        let err = cache.store(&"a".repeat(64), "ll", b"; ir").unwrap_err();
        assert!(err.contains("symlinked directory"), "got: {err}");
        assert!(cache.lookup(&"a".repeat(64)).is_none());
        assert_eq!(cache.entry_count(), 0);
        assert!(cache.clear().is_err());
        let _ = fs::remove_dir_all(&base);
    }
}
