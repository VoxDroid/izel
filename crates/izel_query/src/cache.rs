//! Persistent content-addressed incremental compilation artifact cache.
//!
//! Computes deterministic FIPS 180-4 SHA-256 fingerprints across source files,
//! transitive local module dependencies, compiler version, and build flags,
//! storing and restoring compiled artifacts (`.o`, `.s`, `.ll`, `.mir`, binaries)
//! atomically on disk.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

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
        for (i, chunk) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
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

impl BuildFingerprintInput {
    /// Compute the 64-character lowercase hex SHA-256 build fingerprint.
    pub fn compute_fingerprint(&self) -> String {
        let mut h = Sha256::new();
        h.update(b"izel-inc-cache-v1\0");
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
            ("target", self.target.as_deref().unwrap_or("")),
            ("target_cpu", self.target_cpu.as_deref().unwrap_or("")),
        ] {
            h.update(k.as_bytes());
            h.update(b"=");
            h.update(v.as_bytes());
            h.update(b"\0");
        }
        h.update(b"sources\0");
        for (path, content) in &self.sources {
            h.update(path.as_bytes());
            h.update(b"\0");
            h.update(&(content.len() as u64).to_be_bytes());
            h.update(b"\0");
            h.update(content.as_bytes());
            h.update(b"\0");
        }
        h.finalize_hex()
    }
}

/// On-disk content-addressed incremental compilation artifact cache.
#[derive(Debug, Clone)]
pub struct IncrementalCache {
    root: PathBuf,
}

impl IncrementalCache {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn validate_key(fingerprint: &str) -> Result<(), String> {
        if fingerprint.len() != 64 || !fingerprint.bytes().all(|b| b.is_ascii_hexdigit()) {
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

    /// Look up a cached artifact by its 64-hex SHA-256 fingerprint.
    pub fn lookup(&self, fingerprint: &str) -> Option<Vec<u8>> {
        Self::validate_key(fingerprint).ok()?;
        let path = self.artifact_path(fingerprint);
        if !path.is_file() {
            return None;
        }
        fs::read(path).ok()
    }

    /// Atomically store an artifact and its metadata in the cache directory.
    pub fn store(
        &self,
        fingerprint: &str,
        emit_kind: &str,
        bytes: &[u8],
    ) -> Result<PathBuf, String> {
        Self::validate_key(fingerprint)?;
        fs::create_dir_all(&self.root).map_err(|e| {
            format!(
                "failed to create incremental cache directory {}: {}",
                self.root.display(),
                e
            )
        })?;

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id();

        let tmp_artifact = self
            .root
            .join(format!(".{}.{}.{}.tmp", fingerprint, pid, nonce));
        let final_artifact = self.artifact_path(fingerprint);
        fs::write(&tmp_artifact, bytes).map_err(|e| {
            format!(
                "failed to write temp cache artifact {}: {}",
                tmp_artifact.display(),
                e
            )
        })?;
        fs::rename(&tmp_artifact, &final_artifact).map_err(|e| {
            let _ = fs::remove_file(&tmp_artifact);
            format!(
                "failed to commit cache artifact {}: {}",
                final_artifact.display(),
                e
            )
        })?;

        let meta = format!(
            "fingerprint={}\nemit_kind={}\nsize_bytes={}\n",
            fingerprint,
            emit_kind,
            bytes.len()
        );
        let _ = fs::write(self.meta_path(fingerprint), meta);
        Ok(final_artifact)
    }

    /// Count cached artifact entries currently stored on disk.
    pub fn entry_count(&self) -> usize {
        let Ok(entries) = fs::read_dir(&self.root) else {
            return 0;
        };
        entries
            .flatten()
            .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("artifact"))
            .count()
    }

    /// Remove all cached artifacts.
    pub fn clear(&self) -> Result<(), String> {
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
mod tests {
    use super::{BuildFingerprintInput, IncrementalCache};
    use std::collections::BTreeMap;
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
}
