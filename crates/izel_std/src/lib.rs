//! Inventory and surface-contract verification for Izel's standard library.
//!
//! Distinguishes the live runtime-backed modules under `std/` (`io`, `mem`, `math`,
//! `fs`, `tui`, `str`, `bits`, `collections`, `env`, `path`, `hash`, `time`, `rand`, `json`, `bytes`, `csv`, `base64`, `url`, `semver`, `uuid`, `toml`, `glob`, `datetime`, `ip`, `regex`, `crypto`, `args`, `process`, `net`, `http`, `sync`, `thread`, `ui`, `log`, `ini`, `yaml`, `xml`, `compress`, `stats`, `matrix`) from the future language-specification fixtures under `library/std/`.

#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
/// Execution backing status of a standard library module.
#[derive(Debug, PartialEq, Eq)]
pub enum StdModuleStatus {
    /// Backed by live runtime C-ABI/LLVM intrinsics under `std/`.
    RuntimeBacked,
    /// Design-surface specification fixture under `library/std/` (not runtime-backed).
    SpecFixture,
}

/// Metadata entry describing a standard library module.
#[derive(Debug, PartialEq, Eq)]
pub struct StdModuleEntry {
    pub name: &'static str,
    pub path: &'static str,
    pub status: StdModuleStatus,
}

/// Returns the live, runtime-backed standard library modules loaded by `izelc`.
pub fn runtime_std_modules() -> &'static [StdModuleEntry] {
    &[
        StdModuleEntry {
            name: "io",
            path: "std/io.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "mem",
            path: "std/mem.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "math",
            path: "std/math.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "fs",
            path: "std/fs.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "tui",
            path: "std/tui.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "str",
            path: "std/str.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "bits",
            path: "std/bits.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "collections",
            path: "std/collections.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "env",
            path: "std/env.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "path",
            path: "std/path.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "hash",
            path: "std/hash.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "time",
            path: "std/time.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "rand",
            path: "std/rand.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "json",
            path: "std/json.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "bytes",
            path: "std/bytes.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "csv",
            path: "std/csv.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "base64",
            path: "std/base64.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "url",
            path: "std/url.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "semver",
            path: "std/semver.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "uuid",
            path: "std/uuid.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "toml",
            path: "std/toml.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "glob",
            path: "std/glob.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "datetime",
            path: "std/datetime.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "ip",
            path: "std/ip.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "regex",
            path: "std/regex.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "crypto",
            path: "std/crypto.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "args",
            path: "std/args.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "process",
            path: "std/process.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "net",
            path: "std/net.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "sync",
            path: "std/sync.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "thread",
            path: "std/thread.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "ui",
            path: "std/ui.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "http",
            path: "std/http.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "log",
            path: "std/log.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "ini",
            path: "std/ini.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "yaml",
            path: "std/yaml.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "xml",
            path: "std/xml.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "compress",
            path: "std/compress.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "stats",
            path: "std/stats.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "matrix",
            path: "std/matrix.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "sql",
            path: "std/sql.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "image",
            path: "std/image.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "audio",
            path: "std/audio.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "archive",
            path: "std/archive.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "graph",
            path: "std/graph.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "color",
            path: "std/color.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
        StdModuleEntry {
            name: "markdown",
            path: "std/markdown.iz",
            status: StdModuleStatus::RuntimeBacked,
        },
    ]
}

/// Returns `true` when `module_name` has a live runtime-backed module in `std/`.
pub fn is_runtime_backed(module_name: &str) -> bool {
    runtime_std_modules().iter().any(|m| m.name == module_name)
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn runtime_std_catalog_matches_files_on_disk() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mods = runtime_std_modules();
        assert_eq!(mods.len(), 47);
        let mut catalog_paths = std::collections::BTreeSet::new();
        for entry in mods {
            assert_eq!(entry.status, StdModuleStatus::RuntimeBacked);
            assert!(is_runtime_backed(entry.name));
            assert!(
                catalog_paths.insert(entry.path.to_string()),
                "duplicate catalog path {}",
                entry.path
            );
            assert!(
                repo_root.join(entry.path).exists(),
                "missing {}",
                entry.path
            );
        }
        let disk_paths: std::collections::BTreeSet<String> = fs::read_dir(repo_root.join("std"))
            .expect("failed to read std/ directory")
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                name.ends_with(".iz").then(|| format!("std/{name}"))
            })
            .collect();
        assert_eq!(catalog_paths, disk_paths);
        assert!(!is_runtime_backed("nonexistent_module"));
        assert_ne!(StdModuleStatus::RuntimeBacked, StdModuleStatus::SpecFixture);
        assert!(format!("{:?}", mods[0]).contains("RuntimeBacked"));
        assert_eq!(format!("{:?}", StdModuleStatus::SpecFixture), "SpecFixture");
    }

    #[test]
    fn std_iter_exposes_full_combinator_surface() {
        let iter_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../library/std/iter.iz");
        let src = fs::read_to_string(&iter_path).expect("failed to read std::iter fixture");

        let required = [
            "forge map<",
            "forge filter<",
            "forge filter_map<",
            "forge flat_map<",
            "forge flatten<",
            "forge fold<",
            "forge scan<",
            "forge take<",
            "forge skip<",
            "forge take_while<",
            "forge skip_while<",
            "forge zip<",
            "forge enumerate<",
            "forge chain<",
            "forge peekable<",
            "forge cloned<",
            "forge collect<",
            "forge count<",
            "forge sum<",
            "forge product<",
            "forge min<",
            "forge max<",
            "forge any<",
            "forge all<",
            "forge find<",
            "forge position<",
            "forge partition<",
            "forge chunks<",
            "forge windows<",
        ];

        for symbol in required {
            assert!(
                src.contains(symbol),
                "missing std::iter combinator declaration: {}",
                symbol
            );
        }
    }

    #[test]
    fn std_witness_exposes_builtin_surface() {
        let witness_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../library/std/witness.iz");
        let src = fs::read_to_string(&witness_path).expect("failed to read std::witness fixture");

        let required = [
            "shape NonZero<",
            "shape InBounds<",
            "shape Sorted<",
            "forge new(value: T) -> ?NonZero<T>",
            "forge assert(value: T) -> NonZero<T> !panic",
            "forge check_index(&~self, idx: usize) -> ?InBounds<usize>",
            "forge into_sorted(self) -> Sorted<Vec<T>>",
        ];

        for symbol in required {
            assert!(
                src.contains(symbol),
                "missing std::witness built-in declaration: {}",
                symbol
            );
        }
    }

    #[test]
    fn std_concurrency_exposes_thread_and_channel_surface() {
        let thread_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../library/std/thread.iz");
        let sync_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../library/std/sync.iz");
        let atomic_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../library/std/atomic.iz");
        let async_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../library/std/async.iz");
        let chan_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../library/std/chan.iz");

        let thread_src =
            fs::read_to_string(&thread_path).expect("failed to read std::thread fixture");
        let sync_src = fs::read_to_string(&sync_path).expect("failed to read std::sync fixture");
        let atomic_src =
            fs::read_to_string(&atomic_path).expect("failed to read std::atomic fixture");
        let async_src = fs::read_to_string(&async_path).expect("failed to read std::async fixture");
        let chan_src = fs::read_to_string(&chan_path).expect("failed to read std::chan fixture");

        let required_thread = [
            "shape JoinHandle<",
            "forge join(",
            "forge spawn<",
            "forge sleep",
            "forge park",
        ];
        let required_sync = [
            "shape Mutex<",
            "shape RwLock<",
            "shape Condvar",
            "shape Barrier",
            "shape Once",
        ];
        let required_atomic = ["scroll Ordering", "shape Atomic<", "forge fetch_add("];
        let required_chan = [
            "shape Sender<",
            "shape Receiver<",
            "forge send(",
            "flow forge recv(",
            "forge new<",
        ];
        let required_async = [
            "shape Flow<",
            "shape AsyncExecutor",
            "forge join<",
            "forge select<",
        ];

        for symbol in required_thread {
            assert!(
                thread_src.contains(symbol),
                "missing std::thread declaration: {}",
                symbol
            );
        }

        for symbol in required_sync {
            assert!(
                sync_src.contains(symbol),
                "missing std::sync declaration: {}",
                symbol
            );
        }

        for symbol in required_atomic {
            assert!(
                atomic_src.contains(symbol),
                "missing std::atomic declaration: {}",
                symbol
            );
        }

        for symbol in required_chan {
            assert!(
                chan_src.contains(symbol),
                "missing std::chan declaration: {}",
                symbol
            );
        }

        for symbol in required_async {
            assert!(
                async_src.contains(symbol),
                "missing std::async declaration: {}",
                symbol
            );
        }
    }

    #[test]
    fn std_atomic_exposes_surface() {
        let sync_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../library/std/atomic.iz");

        let src = fs::read_to_string(&sync_path).expect("failed to read std::atomic fixture");

        let required = [
            "scroll Ordering",
            "Relaxed",
            "Acquire",
            "Release",
            "AcqRel",
            "SeqCst",
            "shape Atomic<",
            "forge new(value: T) -> Atomic<T>",
            "forge load(&~self, _order: Ordering) -> T",
            "forge store(&~self, value: T, _order: Ordering)",
            "forge swap(&~self, value: T, _order: Ordering) -> T",
            "forge compare_exchange(",
            "forge fetch_add(&~self, val: T, _order: Ordering) -> T",
        ];

        for symbol in required {
            assert!(
                src.contains(symbol),
                "missing std::atomic declaration: {}",
                symbol
            );
        }
    }

    #[test]
    fn std_core_exposes_no_alloc_surface() {
        let checks: [(&str, &[&str]); 12] = [
            ("prim.iz", &["impl i32", "impl f64", "impl bool"]),
            (
                "ops.iz",
                &["weave Add", "weave Sub", "weave Mul", "weave Pipe"],
            ),
            ("cmp.iz", &["scroll Ordering", "weave Eq", "weave Ord"]),
            (
                "option.iz",
                &["scroll Option<", "forge is_some", "forge map<"],
            ),
            (
                "result.iz",
                &["scroll Result<", "shape Cascade<", "forge is_ok"],
            ),
            (
                "convert.iz",
                &[
                    "weave From<",
                    "weave Into<",
                    "weave TryFrom<",
                    "weave TryInto<",
                ],
            ),
            (
                "fmt.iz",
                &[
                    "shape Formatter",
                    "weave Display",
                    "weave Debug",
                    "macro format!",
                ],
            ),
            (
                "mem.iz",
                &[
                    "forge size_of<",
                    "forge align_of<",
                    "forge transmute<",
                    "forge drop<",
                ],
            ),
            (
                "ptr.iz",
                &[
                    "forge null<",
                    "forge null_mut<",
                    "forge write<",
                    "forge read<",
                ],
            ),
            ("slice.iz", &["shape Slice<", "forge len", "forge get"]),
            (
                "str.iz",
                &[
                    "impl str",
                    "forge len",
                    "forge starts_with",
                    "forge contains",
                    "forge trim",
                ],
            ),
            (
                "marker.iz",
                &[
                    "weave Copy",
                    "weave Send",
                    "weave Sync",
                    "weave Sized",
                    "weave Unpin",
                ],
            ),
        ];

        for (file_name, required) in checks {
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../../library/std/{}", file_name));
            let src = fs::read_to_string(&path).expect("failed to read std core fixture");

            for symbol in required {
                assert!(
                    src.contains(symbol),
                    "missing std::{} declaration: {}",
                    file_name,
                    symbol
                );
            }
        }
    }

    #[test]
    fn std_io_os_exposes_surface() {
        let checks: [(&str, &[&str]); 6] = [
            (
                "io.iz",
                &[
                    "forge println",
                    "forge eprintln",
                    "forge stdin",
                    "forge stdout",
                    "forge stderr",
                    "weave Read",
                    "weave Write",
                    "weave Seek",
                ],
            ),
            (
                "fs.iz",
                &[
                    "forge read_to_string",
                    "forge write",
                    "forge copy",
                    "forge create_dir",
                    "shape DirEntry",
                ],
            ),
            (
                "path.iz",
                &["shape Path", "shape PathBuf", "impl Path", "impl PathBuf"],
            ),
            (
                "env.iz",
                &[
                    "forge args",
                    "forge vars",
                    "forge var",
                    "forge current_dir",
                    "forge temp_dir",
                ],
            ),
            (
                "os.iz",
                &[
                    "OS-specific extensions",
                    "shape OsString",
                    "forge family",
                    "forge exit",
                ],
            ),
            ("ffi.iz", &["shape CStr", "shape CString"]),
        ];

        for (file_name, required) in checks {
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../../library/std/{}", file_name));
            let src = fs::read_to_string(&path).expect("failed to read std io fixture");

            for symbol in required {
                assert!(
                    src.contains(symbol),
                    "missing std::{} declaration: {}",
                    file_name,
                    symbol
                );
            }
        }
    }

    #[test]
    fn std_math_hash_codec_exposes_surface() {
        let checks: [(&str, &[&str]); 5] = [
            (
                "math.iz",
                &[
                    "forge sin",
                    "forge cos",
                    "forge tan",
                    "forge exp",
                    "forge ln",
                    "forge log",
                    "PI",
                    "E",
                    "INFINITY",
                    "NAN",
                ],
            ),
            (
                "hash.iz",
                &[
                    "weave Hash",
                    "weave Hasher",
                    "shape DefaultHasher",
                    "forge finish",
                ],
            ),
            ("crypt.iz", &["BLAKE3", "SHA-2", "forge constant_time_eq"]),
            (
                "codec.iz",
                &[
                    "shape Base64",
                    "shape Hex",
                    "forge encode_base64",
                    "forge decode_base64",
                    "forge encode_hex",
                    "forge decode_hex",
                ],
            ),
            (
                "json.iz",
                &[
                    "JSON",
                    "round-trip",
                    "forge encode_json",
                    "forge decode_json",
                ],
            ),
        ];

        for (file_name, required) in checks {
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../../library/std/{}", file_name));
            let src = fs::read_to_string(&path).expect("failed to read std math fixture");

            for symbol in required {
                assert!(
                    src.contains(symbol),
                    "missing std::{} declaration: {}",
                    file_name,
                    symbol
                );
            }
        }
    }

    #[test]
    fn std_testing_exposes_surface() {
        let checks: [(&str, &[&str]); 3] = [
            (
                "test.iz",
                &["#[test]", "assert!", "assert_eq!", "should_panic!"],
            ),
            (
                "bench.iz",
                &["#[bench]", "shape Bencher", "forge black_box"],
            ),
            (
                "mock.iz",
                &[
                    "Mocking weave declarations for effect testing",
                    "weave MockEffect",
                ],
            ),
        ];

        for (file_name, required) in checks {
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../../library/std/{}", file_name));
            let src = fs::read_to_string(&path).expect("failed to read std test fixture");

            for symbol in required {
                assert!(
                    src.contains(symbol),
                    "missing std::{} declaration: {}",
                    file_name,
                    symbol
                );
            }
        }
    }

    #[test]
    fn runtime_std_collections_and_str_utf8_surface_verified() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let coll = fs::read_to_string(repo_root.join("std/collections.iz"))
            .expect("failed to read std/collections.iz");
        for sym in [
            "forge vec_new(",
            "forge vec_new_in_zone(",
            "forge vec_push(",
            "forge vec_get(",
            "forge vec_pop(",
            "forge map_new(",
            "forge map_put(",
            "forge map_get_or(",
            "forge map_contains(",
            "forge map_remove(",
        ] {
            assert!(
                coll.contains(sym),
                "missing std/collections symbol: {}",
                sym
            );
        }

        let str_mod =
            fs::read_to_string(repo_root.join("std/str.iz")).expect("failed to read std/str.iz");
        for sym in [
            "forge index_of(",
            "forge count_byte(",
            "forge is_ascii_whitespace(",
            "forge trim_start_offset(",
            "forge trim_end_offset(",
            "forge utf8_char_count(",
        ] {
            assert!(str_mod.contains(sym), "missing std/str symbol: {}", sym);
        }
    }

    #[test]
    fn runtime_std_env_path_hash_surface_verified() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let env_mod =
            fs::read_to_string(repo_root.join("std/env.iz")).expect("failed to read std/env.iz");
        for sym in [
            "forge env_free_str(",
            "forge env_get(",
            "forge env_has(",
            "forge env_has_bool(",
            "forge env_set(",
            "forge env_set_ok(",
            "forge env_unset(",
            "forge env_unset_ok(",
            "forge env_cwd(",
            "forge env_temp_dir(",
            "forge env_argc(",
            "forge env_argv(",
        ] {
            assert!(env_mod.contains(sym), "missing std/env symbol: {}", sym);
        }

        let path_mod =
            fs::read_to_string(repo_root.join("std/path.iz")).expect("failed to read std/path.iz");
        for sym in [
            "forge path_is_sep(",
            "forge path_is_abs(",
            "forge path_is_rel(",
            "forge path_trimmed_len(",
            "forge path_basename_offset(",
            "forge path_dirname_len(",
            "forge path_ext_offset(",
            "forge path_has_ext(",
            "forge path_stem_len(",
            "forge path_is_hidden(",
            "forge path_depth(",
        ] {
            assert!(path_mod.contains(sym), "missing std/path symbol: {}", sym);
        }

        let hash_mod =
            fs::read_to_string(repo_root.join("std/hash.iz")).expect("failed to read std/hash.iz");
        for sym in [
            "forge fnv1a_32_init(",
            "forge fnv1a_32_step(",
            "forge fnv1a_32_str(",
            "forge djb2_str(",
            "forge sdbm_str(",
            "forge hash_i32(",
            "forge hash_combine(",
            "forge hash_str_nonneg(",
        ] {
            assert!(hash_mod.contains(sym), "missing std/hash symbol: {}", sym);
        }

        let coll_mod = fs::read_to_string(repo_root.join("std/collections.iz"))
            .expect("failed to read std/collections.iz");
        for sym in [
            "forge map_put_str(",
            "forge map_contains_str(",
            "forge map_get_str_or(",
            "forge map_remove_str(",
        ] {
            assert!(
                coll_mod.contains(sym),
                "missing std/collections string-key symbol: {}",
                sym
            );
        }
    }

    #[test]
    fn runtime_std_time_rand_json_surface_verified() {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let time_mod =
            fs::read_to_string(repo_root.join("std/time.iz")).expect("failed to read std/time.iz");
        for sym in [
            "forge time_now_secs(",
            "forge time_mono_ms(",
            "forge time_mono_us(",
            "forge time_sleep_ms(",
            "forge time_elapsed_ms(",
            "forge time_elapsed_us(",
            "forge time_sleep_ok(",
            "forge time_secs_to_ms(",
            "forge time_ms_to_us(",
        ] {
            assert!(time_mod.contains(sym), "missing std/time symbol: {}", sym);
        }

        let rand_mod =
            fs::read_to_string(repo_root.join("std/rand.iz")).expect("failed to read std/rand.iz");
        for sym in [
            "forge rand_seed(",
            "forge rand_next(",
            "forge rand_seed_ok(",
            "forge rand_next_nonneg(",
            "forge rand_range(",
            "forge rand_bool(",
            "forge lcg32_next(",
            "forge xorshift32_next(",
        ] {
            assert!(rand_mod.contains(sym), "missing std/rand symbol: {}", sym);
        }

        let json_mod =
            fs::read_to_string(repo_root.join("std/json.iz")).expect("failed to read std/json.iz");
        for sym in [
            "forge json_is_valid(",
            "forge json_find_key_value(",
            "forge json_has_key(",
            "forge json_get_int_or(",
            "forge json_get_bool_or(",
            "forge json_get_str_offset(",
            "forge json_get_str_len(",
            "forge json_array_len(",
            "forge json_object_len(",
        ] {
            assert!(json_mod.contains(sym), "missing std/json symbol: {}", sym);
        }
    }

    #[test]
    fn runtime_std_bytes_and_csv_surface_verified() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let bytes_src = fs::read_to_string(root.join("std/bytes.iz")).expect("std/bytes.iz");
        for sym in [
            "forge bytes_is_ascii_digit(",
            "forge bytes_is_ascii_hex(",
            "forge bytes_to_ascii_lower(",
            "forge bytes_to_ascii_upper(",
            "forge bytes_hex_nibble_val(",
            "forge bytes_hex_nibble_char(",
            "forge bytes_hex_is_valid(",
            "forge bytes_hex_decode_byte(",
            "forge bytes_eq_const_time(",
            "forge bytes_find_byte(",
            "forge bytes_count_byte(",
            "forge bytes_starts_with(",
            "forge bytes_ends_with(",
            "forge bytes_pack_u16_be(",
            "forge bytes_pack_u16_le(",
            "forge bytes_pack_u32_be(",
            "forge bytes_pack_u32_le(",
            "forge bytes_unpack_u16_hi(",
            "forge bytes_unpack_u16_lo(",
        ] {
            assert!(bytes_src.contains(sym), "missing std/bytes symbol: {sym}");
        }

        let csv_src = fs::read_to_string(root.join("std/csv.iz")).expect("std/csv.iz");
        for sym in [
            "forge csv_is_valid(",
            "forge csv_row_count(",
            "forge csv_field_count(",
            "forge csv_field_is_quoted(",
            "forge csv_field_offset(",
            "forge csv_field_len(",
            "forge csv_field_get_int_or(",
        ] {
            assert!(csv_src.contains(sym), "missing std/csv symbol: {sym}");
        }
    }

    #[test]
    fn runtime_std_base64_and_url_surface_verified() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let b64_src = fs::read_to_string(root.join("std/base64.iz")).expect("std/base64.iz");
        for sym in [
            "forge b64_char_val(",
            "forge b64_url_char_val(",
            "forge b64_is_std_char(",
            "forge b64_is_url_char(",
            "forge b64_encode_char(",
            "forge b64_url_encode_char(",
            "forge b64_encoded_len(",
            "forge b64_is_valid(",
            "forge b64_decoded_len(",
            "forge b64_decode_byte_at(",
        ] {
            assert!(b64_src.contains(sym), "missing std/base64 symbol: {sym}");
        }

        let url_src = fs::read_to_string(root.join("std/url.iz")).expect("std/url.iz");
        for sym in [
            "forge url_is_unreserved(",
            "forge url_is_scheme_char(",
            "forge url_pct_is_valid(",
            "forge url_pct_decoded_len(",
            "forge url_pct_decode_byte_at(",
            "forge url_scheme_len(",
            "forge url_has_authority(",
            "forge url_host_offset(",
            "forge url_host_len(",
            "forge url_port(",
            "forge url_path_offset(",
            "forge url_query_offset(",
            "forge url_fragment_offset(",
        ] {
            assert!(url_src.contains(sym), "missing std/url symbol: {sym}");
        }
    }

    #[test]
    fn runtime_std_semver_and_uuid_surface_verified() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let semver_src = fs::read_to_string(root.join("std/semver.iz")).expect("std/semver.iz");
        for sym in [
            "forge semver_is_valid(",
            "forge semver_major(",
            "forge semver_minor(",
            "forge semver_patch(",
            "forge semver_prerelease_offset(",
            "forge semver_has_prerelease(",
            "forge semver_build_offset(",
            "forge semver_has_build(",
            "forge semver_compare(",
            "forge semver_is_compatible(",
        ] {
            assert!(semver_src.contains(sym), "missing std/semver symbol: {sym}");
        }

        let uuid_src = fs::read_to_string(root.join("std/uuid.iz")).expect("std/uuid.iz");
        for sym in [
            "forge uuid_is_valid(",
            "forge uuid_is_compact_valid(",
            "forge uuid_is_nil(",
            "forge uuid_is_max(",
            "forge uuid_version(",
            "forge uuid_variant(",
            "forge uuid_byte_at(",
            "forge uuid_eq(",
            "forge uuid_compare(",
        ] {
            assert!(uuid_src.contains(sym), "missing std/uuid symbol: {sym}");
        }
    }

    #[test]
    fn runtime_std_toml_and_glob_surface_verified() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let toml_src = fs::read_to_string(root.join("std/toml.iz")).expect("std/toml.iz");
        for sym in [
            "forge toml_is_valid(",
            "forge toml_section_count(",
            "forge toml_key_count(",
            "forge toml_has_section(",
            "forge toml_has_key(",
            "forge toml_find_value_offset(",
            "forge toml_find_value_len(",
            "forge toml_find_in_section(",
            "forge toml_get_int_or(",
            "forge toml_get_bool_or(",
        ] {
            assert!(toml_src.contains(sym), "missing std/toml symbol: {sym}");
        }

        let glob_src = fs::read_to_string(root.join("std/glob.iz")).expect("std/glob.iz");
        for sym in [
            "forge glob_is_valid(",
            "forge glob_match(",
            "forge glob_match_nocase(",
            "forge glob_match_path(",
            "forge glob_has_meta(",
            "forge glob_literal_prefix_len(",
            "forge glob_star_count(",
            "forge glob_is_exact(",
        ] {
            assert!(glob_src.contains(sym), "missing std/glob symbol: {sym}");
        }
    }

    #[test]
    fn runtime_std_datetime_and_ip_surface_verified() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dt_src = fs::read_to_string(root.join("std/datetime.iz")).expect("std/datetime.iz");
        for sym in [
            "forge datetime_is_leap_year(",
            "forge datetime_days_in_month(",
            "forge datetime_is_valid_date(",
            "forge datetime_day_of_year(",
            "forge datetime_days_since_epoch(",
            "forge datetime_weekday(",
            "forge datetime_is_valid(",
            "forge datetime_year(",
            "forge datetime_month(",
            "forge datetime_day(",
            "forge datetime_tz_offset_mins(",
            "forge datetime_to_unix_secs(",
        ] {
            assert!(dt_src.contains(sym), "missing std/datetime symbol: {sym}");
        }

        let ip_src = fs::read_to_string(root.join("std/ip.iz")).expect("std/ip.iz");
        for sym in [
            "forge ip_is_valid_v4(",
            "forge ip_v4_to_u32(",
            "forge ip_v4_octet(",
            "forge ip_v4_is_loopback(",
            "forge ip_v4_is_private(",
            "forge ip_is_valid_cidr_v4(",
            "forge ip_v4_in_cidr(",
            "forge ip_is_valid_v6(",
            "forge ip_is_valid_cidr_v6(",
            "forge ip_v6_is_loopback(",
        ] {
            assert!(ip_src.contains(sym), "missing std/ip symbol: {sym}");
        }
    }

    #[test]
    fn runtime_std_regex_and_crypto_surface_verified() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let re_src = fs::read_to_string(root.join("std/regex.iz")).expect("std/regex.iz");
        for sym in [
            "forge regex_is_valid(",
            "forge regex_match_at(",
            "forge regex_match_full(",
            "forge regex_is_match(",
            "forge regex_find_from(",
            "forge regex_find_start(",
            "forge regex_find_end(",
            "forge regex_count(",
        ] {
            assert!(re_src.contains(sym), "missing std/regex symbol: {sym}");
        }

        let cr_src = fs::read_to_string(root.join("std/crypto.iz")).expect("std/crypto.iz");
        for sym in [
            "forge crypto_hex_nibble(",
            "forge crypto_is_hex_digest(",
            "forge crypto_ct_eq(",
            "forge crc32_update(",
            "forge crc32_str(",
            "forge adler32_str(",
            "forge fnv1a_64_str(",
            "forge crypto_luhn_is_valid(",
            "forge sha256_word(",
            "forge sha256_matches_hex(",
        ] {
            assert!(cr_src.contains(sym), "missing std/crypto symbol: {sym}");
        }
    }

    #[test]
    fn runtime_std_args_and_process_surface_verified() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let args_src = fs::read_to_string(root.join("std/args.iz")).expect("read std/args.iz");
        for sym in [
            "forge args_count(",
            "forge args_get(",
            "forge args_free_str(",
            "forge args_program(",
            "forge args_is_flag(",
            "forge args_find_flag(",
            "forge args_has_flag(",
            "forge args_positional_count(",
        ] {
            assert!(args_src.contains(sym), "std/args.iz missing {sym}");
        }

        let proc_src =
            fs::read_to_string(root.join("std/process.iz")).expect("read std/process.iz");
        for sym in [
            "forge proc_pid(",
            "forge proc_run(",
            "forge proc_is_ok(",
            "forge proc_is_error(",
            "forge proc_is_signaled(",
            "forge proc_signal_num(",
            "forge proc_exit_code(",
            "forge proc_run_ok(",
        ] {
            assert!(proc_src.contains(sym), "std/process.iz missing {sym}");
        }
    }

    #[test]
    fn runtime_std_fs_net_sync_thread_surface_verified() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let fs_src = fs::read_to_string(root.join("std/fs.iz")).expect("read std/fs.iz");
        for sym in [
            "forge fs_mkdir_all(",
            "forge fs_remove_dir_all(",
            "forge fs_rename(",
            "forge fs_copy(",
            "forge fs_file_size(",
            "forge fs_is_dir(",
            "forge fs_is_file(",
            "forge fs_mtime_secs(",
            "forge fs_temp_dir(",
            "forge fs_free_str(",
            "forge fs_is_ok(",
        ] {
            assert!(fs_src.contains(sym), "std/fs.iz missing {sym}");
        }

        let net_src = fs::read_to_string(root.join("std/net.iz")).expect("read std/net.iz");
        for sym in [
            "forge net_tcp_listen(",
            "forge net_tcp_local_port(",
            "forge net_tcp_accept(",
            "forge net_tcp_connect(",
            "forge net_tcp_connect_port(",
            "forge net_tcp_write(",
            "forge net_tcp_write_bytes(",
            "forge net_tcp_read(",
            "forge net_tcp_close(",
            "forge net_udp_bind(",
            "forge net_udp_local_port(",
            "forge net_udp_send_to(",
            "forge net_udp_send_to_port(",
            "forge net_udp_recv(",
            "forge net_udp_close(",
            "forge net_free_str(",
            "forge net_is_valid_port(",
            "forge net_is_ok(",
        ] {
            assert!(net_src.contains(sym), "std/net.iz missing {sym}");
        }

        let sync_src = fs::read_to_string(root.join("std/sync.iz")).expect("read std/sync.iz");
        for sym in [
            "forge sync_atomic_new(",
            "forge sync_atomic_load(",
            "forge sync_atomic_store(",
            "forge sync_atomic_fetch_add(",
            "forge sync_atomic_cas(",
            "forge sync_atomic_free(",
            "forge sync_mutex_new(",
            "forge sync_mutex_get(",
            "forge sync_mutex_set(",
            "forge sync_mutex_add(",
            "forge sync_mutex_free(",
            "forge sync_chan_new(",
            "forge sync_chan_send(",
            "forge sync_chan_recv(",
            "forge sync_chan_free(",
        ] {
            assert!(sync_src.contains(sym), "std/sync.iz missing {sym}");
        }

        let thread_src =
            fs::read_to_string(root.join("std/thread.iz")).expect("read std/thread.iz");
        for sym in [
            "forge thread_available_parallelism(",
            "forge thread_current_id(",
            "forge thread_yield(",
            "forge thread_sleep_ms(",
            "forge thread_spawn_add(",
            "forge thread_join(",
        ] {
            assert!(thread_src.contains(sym), "std/thread.iz missing {sym}");
        }
    }

    #[test]
    fn std_http_module_exports_expected_surface() {
        assert!(is_runtime_backed("http"));
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        let http_src = fs::read_to_string(root.join("std/http.iz")).expect("read std/http.iz");
        for sym in [
            "forge http_raw_request(",
            "forge http_get(",
            "forge http_post(",
            "forge http_send_response(",
            "forge http_status_code(",
            "forge http_body_offset(",
            "forge http_is_success(",
            "forge http_is_redirect(",
            "forge http_is_client_error(",
            "forge http_is_server_error(",
            "forge http_free_str(",
        ] {
            assert!(http_src.contains(sym), "std/http.iz missing {sym}");
        }
    }

    #[test]
    fn runtime_std_v01180_ui_and_seven_new_modules_surface_verified() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let checks: [(&str, &[&str]); 8] = [
            (
                "std/ui.iz",
                &[
                    "forge ui_rgb_lerp(",
                    "forge ui_theme_bg(",
                    "forge ui_flex_item_size(",
                    "forge ui_focus_next(",
                    "forge ui_scroll_clamp(",
                    "forge ui_slider_to_pos(",
                    "forge ui_event_pack(",
                    "forge ui_x11_key_press(",
                ],
            ),
            (
                "std/log.iz",
                &[
                    "forge log_level_info(",
                    "forge log_should_emit(",
                    "forge log_level_name(",
                    "forge log_emit(",
                    "forge log_kv(",
                    "forge log_kv_int(",
                ],
            ),
            (
                "std/ini.iz",
                &[
                    "forge ini_is_valid(",
                    "forge ini_section_count(",
                    "forge ini_key_count(",
                    "forge ini_has_section(",
                    "forge ini_find_value_offset(",
                    "forge ini_get_int_or(",
                    "forge ini_get_bool_or(",
                ],
            ),
            (
                "std/yaml.iz",
                &[
                    "forge yaml_is_valid(",
                    "forge yaml_indent_of(",
                    "forge yaml_key_count(",
                    "forge yaml_seq_count(",
                    "forge yaml_find_value_offset(",
                    "forge yaml_get_int_or(",
                    "forge yaml_get_bool_or(",
                ],
            ),
            (
                "std/xml.iz",
                &[
                    "forge xml_is_well_formed_tags(",
                    "forge xml_tag_count(",
                    "forge xml_find_tag_offset(",
                    "forge xml_inner_text_offset(",
                    "forge xml_inner_text_len(",
                    "forge xml_attr_offset(",
                    "forge xml_attr_len(",
                ],
            ),
            (
                "std/compress.iz",
                &[
                    "forge rle_encoded_size(",
                    "forge rle_encode(",
                    "forge rle_decode(",
                    "forge compress_ratio_pct(",
                    "forge compress_match_len(",
                    "forge compress_adler32_buf(",
                ],
            ),
            (
                "std/stats.iz",
                &[
                    "forge stats_mean_f64(",
                    "forge stats_variance_f64(",
                    "forge stats_stddev_f64(",
                    "forge stats_pearson_f64(",
                    "forge stats_linreg_slope_f64(",
                    "forge stats_linreg_intercept_f64(",
                    "forge stats_cosine_sim_f64(",
                ],
            ),
            (
                "std/matrix.iz",
                &[
                    "forge vec2_dot(",
                    "forge vec3_cross_z(",
                    "forge mat2_det(",
                    "forge mat_identity_f64(",
                    "forge mat_transpose_f64(",
                    "forge mat_mul_f64(",
                    "forge mat_trace_f64(",
                    "forge mat_frobenius_norm_f64(",
                ],
            ),
        ];
        for (path, syms) in checks {
            let src =
                fs::read_to_string(root.join(path)).unwrap_or_else(|e| panic!("read {path}: {e}"));
            for sym in syms {
                assert!(src.contains(sym), "{path} missing {sym}");
            }
        }
    }

    #[test]
    fn runtime_std_v01190_ui_and_seven_new_modules_surface_verified() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let checks: &[(&str, &[&str])] = &[
            (
                "std/ui.iz",
                &[
                    "forge ui_dpi_scale(",
                    "forge ui_dpi_unscale(",
                    "forge ui_window_aspect_x1000(",
                    "forge ui_canvas_pack_xrgb(",
                    "forge ui_hit_button_grid(",
                    "forge ui_x11_default_event_mask(",
                ],
            ),
            (
                "std/sql.iz",
                &[
                    "forge sql_is_select(",
                    "forge sql_param_count(",
                    "forge sql_is_balanced(",
                    "forge sql_has_where(",
                    "forge sql_has_injection_risk(",
                    "forge sql_ident_valid(",
                ],
            ),
            (
                "std/image.iz",
                &[
                    "forge img_buf_size(",
                    "forge img_set_rgba(",
                    "forge img_fill_rect(",
                    "forge img_grayscale_luma(",
                    "forge img_blend_channel(",
                    "forge img_invert_rgb(",
                    "forge img_bmp24_file_size(",
                ],
            ),
            (
                "std/audio.iz",
                &[
                    "forge audio_sample_count(",
                    "forge audio_wav_pcm16_file_size(",
                    "forge audio_f64_to_i16(",
                    "forge audio_square_wave(",
                    "forge audio_rms_f64(",
                    "forge audio_peak_f64(",
                ],
            ),
            (
                "std/archive.iz",
                &[
                    "forge tar_block_count(",
                    "forge tar_header_checksum(",
                    "forge tar_is_ustar_magic(",
                    "forge zip_is_local_header(",
                    "forge archive_crc16_ccitt(",
                ],
            ),
            (
                "std/graph.iz",
                &[
                    "forge graph_set_edge(",
                    "forge graph_has_edge(",
                    "forge graph_out_degree(",
                    "forge graph_edge_count(",
                    "forge graph_bfs_distance(",
                    "forge graph_bfs_reachable(",
                ],
            ),
            (
                "std/color.iz",
                &[
                    "forge color_rgb(",
                    "forge color_parse_hex6(",
                    "forge color_luminance_x1000(",
                    "forge color_contrast_ratio_x100(",
                    "forge color_wcag_aa(",
                    "forge color_wcag_aaa(",
                    "forge color_mix(",
                ],
            ),
            (
                "std/markdown.iz",
                &[
                    "forge md_heading_level(",
                    "forge md_is_code_fence(",
                    "forge md_link_count(",
                    "forge md_inline_code_count(",
                    "forge md_word_count(",
                    "forge md_reading_time_secs(",
                ],
            ),
        ];
        for (path, syms) in checks {
            let src =
                fs::read_to_string(root.join(path)).unwrap_or_else(|e| panic!("read {path}: {e}"));
            for sym in *syms {
                assert!(src.contains(sym), "{path} missing {sym}");
            }
        }
    }
}
