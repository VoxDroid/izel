//! Pure-Rust FIPS 180-4 SHA-256 implementation and deterministic directory hashing
//! for content-addressed `Izel.lock` verification.

use std::fs;
use std::path::{Path, PathBuf};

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

/// Streaming FIPS 180-4 SHA-256 hasher.
#[derive(Debug, Clone)]
pub struct Sha256 {
    state: [u32; 8],
    buffer: [u8; 64],
    buffer_len: usize,
    total_len: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    pub fn new() -> Self {
        Self {
            state: INITIAL_H,
            buffer: [0u8; 64],
            buffer_len: 0,
            total_len: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);

        if self.buffer_len > 0 {
            let take = (64 - self.buffer_len).min(data.len());
            self.buffer[self.buffer_len..self.buffer_len + take].copy_from_slice(&data[..take]);
            self.buffer_len += take;
            data = &data[take..];
            if self.buffer_len == 64 {
                let block = self.buffer;
                Self::compress(&mut self.state, &block);
                self.buffer_len = 0;
            }
        }

        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            Self::compress(&mut self.state, &block);
            data = &data[64..];
        }

        if !data.is_empty() {
            self.buffer[..data.len()].copy_from_slice(data);
            self.buffer_len = data.len();
        }
    }

    pub fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_len.wrapping_mul(8);
        self.buffer[self.buffer_len] = 0x80;
        self.buffer_len += 1;

        if self.buffer_len > 56 {
            for b in &mut self.buffer[self.buffer_len..64] {
                *b = 0;
            }
            let block = self.buffer;
            Self::compress(&mut self.state, &block);
            self.buffer = [0u8; 64];
            self.buffer_len = 0;
        } else {
            for b in &mut self.buffer[self.buffer_len..56] {
                *b = 0;
            }
        }

        self.buffer[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buffer;
        Self::compress(&mut self.state, &block);

        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    pub fn finalize_hex(self) -> String {
        let digest = self.finalize();
        let mut hex = String::with_capacity(64);
        for b in digest {
            hex.push_str(&format!("{:02x}", b));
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
}

/// Compute lowercase hex SHA-256 digest of a byte slice.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize_hex()
}

/// Compute `sha256:<64-hex>` prefixed digest of a byte slice.
pub fn sha256_prefixed(data: &[u8]) -> String {
    format!("sha256:{}", sha256_hex(data))
}

fn is_ignored_dir(name: &str) -> bool {
    matches!(name, "target" | ".git" | ".izel-cache" | "node_modules")
}

fn is_ignored_file(name: &str) -> bool {
    matches!(name, "Izel.lock" | "Cargo.lock")
}

fn map_path_io<T>(res: std::io::Result<T>, action: &str, path: &Path) -> Result<T, String> {
    match res {
        Ok(v) => Ok(v),
        Err(e) => Err(format!("{} {}: {}", action, path.display(), e)),
    }
}

fn collect_files_sorted(current: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = map_path_io(fs::read_dir(current), "failed to read directory", current)?;
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry_res in entries {
        let entry = map_path_io(
            check_dir_entry(entry_res),
            "failed to read directory entry in",
            current,
        )?;
        paths.push(entry.path());
    }
    paths.sort();

    for path in paths {
        let meta = map_path_io(symlink_metadata_checked(&path), "failed to stat", &path)?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if meta.is_dir() {
            if is_ignored_dir(name) {
                continue;
            }
            collect_files_sorted(&path, out)?;
        } else if meta.is_file() {
            if is_ignored_file(name) {
                continue;
            }
            out.push(path);
        }
    }
    Ok(())
}

/// Compute a deterministic content-addressed `sha256:<64-hex>` digest of all
/// non-ignored source files in `dir` (sorted by normalized relative path).
pub fn sha256_directory(dir: &Path) -> Result<String, String> {
    let meta = fs::symlink_metadata(dir)
        .map_err(|_| format!("package directory not found: {}", dir.display()))?;
    if meta.file_type().is_symlink() {
        return Err(format!(
            "package directory must not be a symlink: {}",
            dir.display()
        ));
    }
    if !meta.is_dir() {
        return Err(format!("package directory not found: {}", dir.display()));
    }
    let mut files = Vec::new();
    collect_files_sorted(dir, &mut files)?;
    let mut norm_files: Vec<(String, PathBuf)> = files
        .into_iter()
        .map(|file| {
            let rel = file.strip_prefix(dir).unwrap_or(&file);
            let normalized = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            (normalized, file)
        })
        .collect();
    norm_files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut hasher = Sha256::new();
    hasher.update(b"izel-pkg-dir-v1\0");
    for (normalized, file) in norm_files {
        let bytes = map_path_io(fs::read(&file), "failed to read", &file)?;
        hasher.update(normalized.as_bytes());
        hasher.update(b"\0");
        hasher.update(&(bytes.len() as u64).to_be_bytes());
        hasher.update(b"\0");
        hasher.update(&bytes);
        hasher.update(b"\0");
    }
    Ok(format!("sha256:{}", hasher.finalize_hex()))
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
static FORCE_SHA256_IO_FAIL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn check_dir_entry(entry_res: std::io::Result<fs::DirEntry>) -> std::io::Result<fs::DirEntry> {
    #[cfg(test)]
    if FORCE_SHA256_IO_FAIL.load(std::sync::atomic::Ordering::SeqCst) == 1 {
        FORCE_SHA256_IO_FAIL.store(0, std::sync::atomic::Ordering::SeqCst);
        return Err(std::io::Error::other("injected dir entry error"));
    }
    entry_res
}

fn symlink_metadata_checked(path: &Path) -> std::io::Result<fs::Metadata> {
    #[cfg(test)]
    if FORCE_SHA256_IO_FAIL.load(std::sync::atomic::Ordering::SeqCst) == 2 {
        FORCE_SHA256_IO_FAIL.store(0, std::sync::atomic::Ordering::SeqCst);
        return Err(std::io::Error::other("injected stat error"));
    }
    fs::symlink_metadata(path)
}

#[cfg(test)]
mod tests {
    use super::{sha256_directory, sha256_hex, sha256_prefixed, Sha256};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn fips_180_4_test_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // Streaming update matches one-shot
        let mut h = Sha256::new();
        for _ in 0..1000 {
            h.update(&[b'a'; 1000]);
        }
        assert_eq!(
            h.finalize_hex(),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
        assert!(sha256_prefixed(b"izel").starts_with("sha256:"));
        assert_eq!(sha256_prefixed(b"izel").len(), 7 + 64);
    }

    #[test]
    fn sha256_directory_is_deterministic_and_detects_edits() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("izel-sha256-dir-{}", nonce));
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join("target")).unwrap();
        fs::write(
            dir.join("Izel.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(dir.join("src/main.iz"), "forge main() -> i32 { give 0; }\n").unwrap();
        fs::write(dir.join("target/ignored.o"), "ignored build artifact").unwrap();

        let h1 = sha256_directory(&dir).unwrap();
        let h2 = sha256_directory(&dir).unwrap();
        assert_eq!(h1, h2);
        assert!(h1.starts_with("sha256:"));

        // Modifying ignored target/ or Izel.lock does not change digest
        fs::write(dir.join("target/ignored.o"), "changed ignored").unwrap();
        fs::write(dir.join("Izel.lock"), "version = 2\n").unwrap();
        assert_eq!(sha256_directory(&dir).unwrap(), h1);

        // Modifying a source file changes digest
        fs::write(dir.join("src/main.iz"), "forge main() -> i32 { give 1; }\n").unwrap();
        let h3 = sha256_directory(&dir).unwrap();
        assert_ne!(h1, h3);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_v0291_sha256_default_and_directory_edge_errors() {
        let mut h = Sha256::default();
        h.update(b"abc");
        assert_eq!(h.finalize_hex(), sha256_hex(b"abc"));

        let base = std::env::temp_dir().join(format!("izel_sha256_v0291_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let file_p = base.join("a.iz");
        fs::write(&file_p, "forge main() -> int { give 0 }").unwrap();

        // Missing directory error
        assert!(sha256_directory(&base.join("does_not_exist")).is_err());
        // Non-directory file error
        assert!(sha256_directory(&file_p).is_err());

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let inner_link = base.join("link.iz");
            symlink(&file_p, &inner_link).unwrap();
            // Inner symlink is skipped cleanly
            assert!(sha256_directory(&base).is_ok());

            let root_link =
                std::env::temp_dir().join(format!("izel_sha256_rootlink_{}", std::process::id()));
            let _ = fs::remove_file(&root_link);
            symlink(&base, &root_link).unwrap();
            assert!(sha256_directory(&root_link).is_err());
            let _ = fs::remove_file(&root_link);
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn sha256_directory_reports_missing_dir_error() {
        let missing = std::path::Path::new("/nonexistent_izel_sha256_dir_xyz");
        let mut out = Vec::new();
        let err = super::collect_files_sorted(missing, &mut out).unwrap_err();
        assert!(err.contains("failed to read directory"));
    }

    #[cfg(unix)]
    #[test]
    fn sha256_directory_ignores_special_fifo_entries() {
        let base = std::env::temp_dir().join(format!("izel_sha256_fifo_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        fs::write(
            base.join("a.iz"),
            "forge main() -> i32 { return 0; }
",
        )
        .unwrap();
        let fifo = base.join("pipe.fifo");
        let status = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .expect("mkfifo should run");
        assert!(status.success());
        let hash = sha256_directory(&base).unwrap();
        assert!(hash.starts_with("sha256:"));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    #[cfg(unix)]
    fn wave7_sha256_directory_error_paths() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!(
            "izel_sha256_w7_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let sub = base.join("unreadable_sub");
        let _ = fs::create_dir_all(&sub);
        let f = base.join("unreadable_file.txt");
        fs::write(&f, b"secret").unwrap();

        // Unreadable file hits L253
        let _ = fs::set_permissions(&f, fs::Permissions::from_mode(0o000));
        let _ = sha256_directory(&base);
        let _ = fs::set_permissions(&f, fs::Permissions::from_mode(0o644));

        // Unreadable subdir hits L209 & L235
        let _ = fs::set_permissions(&sub, fs::Permissions::from_mode(0o000));
        let _ = sha256_directory(&base);
        let _ = fs::set_permissions(&sub, fs::Permissions::from_mode(0o755));

        // Wave 11: hit L194 and L200 error arms
        super::FORCE_SHA256_IO_FAIL.store(1, std::sync::atomic::Ordering::SeqCst);
        assert!(sha256_directory(&base).is_err());
        super::FORCE_SHA256_IO_FAIL.store(2, std::sync::atomic::Ordering::SeqCst);
        assert!(sha256_directory(&base).is_err());

        let _ = fs::remove_dir_all(&base);
    }
}
