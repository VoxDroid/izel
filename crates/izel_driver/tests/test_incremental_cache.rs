use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(label: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "izel-inc-test-{}-{}-{}",
        label,
        std::process::id(),
        nonce
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn incremental_object_cache_hits_and_invalidates_on_edit_and_flag_change() {
    let dir = temp_dir("obj");
    let src = dir.join("prog.iz");
    let obj = dir.join("prog.o");
    let cache_dir = dir.join(".izel-cache");

    fs::write(
        &src,
        "forge compute(x: i64) -> i64 { give x * 3 + 7; }\nforge main() -> i32 { give 0; }\n",
    )
    .unwrap();

    let izelc = env!("CARGO_BIN_EXE_izelc");

    // 1. Cold build: cache miss
    let out1 = Command::new(izelc)
        .args([
            src.to_str().unwrap(),
            "--emit",
            "obj",
            "-o",
            obj.to_str().unwrap(),
            "--incremental",
            "--cache-dir",
            cache_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out1.status.success(),
        "cold build failed: {}",
        String::from_utf8_lossy(&out1.stderr)
    );
    let stdout1 = String::from_utf8_lossy(&out1.stdout);
    assert!(
        stdout1.contains("Incremental cache miss"),
        "expected cache miss, got: {}",
        stdout1
    );
    let obj_bytes_1 = fs::read(&obj).unwrap();
    assert!(obj_bytes_1.starts_with(b"\x7fELF"), "expected ELF object");

    // Remove output to prove cache hit restores it from cache
    fs::remove_file(&obj).unwrap();

    // 2. Warm build: cache hit (restores bit-for-bit identical object file, skips Type checking)
    let out2 = Command::new(izelc)
        .args([
            src.to_str().unwrap(),
            "--emit",
            "obj",
            "-o",
            obj.to_str().unwrap(),
            "--incremental",
            "--cache-dir",
            cache_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out2.status.success(),
        "warm build failed: {}",
        String::from_utf8_lossy(&out2.stderr)
    );
    let stdout2 = String::from_utf8_lossy(&out2.stdout);
    assert!(
        stdout2.contains("Incremental cache hit"),
        "expected cache hit, got: {}",
        stdout2
    );
    assert!(
        !stdout2.contains("Type checking..."),
        "cache hit should skip type checking: {}",
        stdout2
    );
    assert_eq!(fs::read(&obj).unwrap(), obj_bytes_1);

    // 3. Flag change (-O 2) triggers cache miss
    let out3 = Command::new(izelc)
        .args([
            src.to_str().unwrap(),
            "--emit",
            "obj",
            "-O",
            "2",
            "-o",
            obj.to_str().unwrap(),
            "--incremental",
            "--cache-dir",
            cache_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out3.status.success());
    let stdout3 = String::from_utf8_lossy(&out3.stdout);
    assert!(
        stdout3.contains("Incremental cache miss"),
        "flag change must trigger cache miss: {}",
        stdout3
    );

    // 4. Source edit triggers cache miss
    fs::write(
        &src,
        "forge compute(x: i64) -> i64 { give x * 5 + 1; }\nforge main() -> i32 { give 0; }\n",
    )
    .unwrap();
    let out4 = Command::new(izelc)
        .args([
            src.to_str().unwrap(),
            "--emit",
            "obj",
            "-o",
            obj.to_str().unwrap(),
            "--incremental",
            "--cache-dir",
            cache_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out4.status.success());
    let stdout4 = String::from_utf8_lossy(&out4.stdout);
    assert!(
        stdout4.contains("Incremental cache miss"),
        "source edit must trigger cache miss: {}",
        stdout4
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn incremental_binary_cache_restores_executable_and_invalidates_on_imported_module_edit() {
    let dir = temp_dir("bin-mod");
    let helper = dir.join("helper.iz");
    let main_iz = dir.join("main.iz");
    let bin = dir.join("app_bin");
    let cache_dir = dir.join(".izel-cache");

    fs::write(&helper, "open forge answer() -> i32 { give 11; }\n").unwrap();
    fs::write(
        &main_iz,
        "draw helper;\nforge main() -> i32 { give helper::answer(); }\n",
    )
    .unwrap();

    let izelc = env!("CARGO_BIN_EXE_izelc");

    // 1. Cold build
    let out1 = Command::new(izelc)
        .args([
            main_iz.to_str().unwrap(),
            "--emit",
            "bin",
            "-o",
            bin.to_str().unwrap(),
            "--incremental",
            "--cache-dir",
            cache_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out1.status.success(),
        "cold bin build failed: {}",
        String::from_utf8_lossy(&out1.stderr)
    );
    assert!(String::from_utf8_lossy(&out1.stdout).contains("Incremental cache miss"));
    let run1 = Command::new(&bin).status().unwrap();
    assert_eq!(run1.code(), Some(11));

    // 2. Warm build after removing binary: restores executable binary
    fs::remove_file(&bin).unwrap();
    let out2 = Command::new(izelc)
        .args([
            main_iz.to_str().unwrap(),
            "--emit",
            "bin",
            "-o",
            bin.to_str().unwrap(),
            "--incremental",
            "--cache-dir",
            cache_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out2.status.success());
    assert!(String::from_utf8_lossy(&out2.stdout).contains("Incremental cache hit"));
    let run2 = Command::new(&bin).status().unwrap();
    assert_eq!(run2.code(), Some(11));

    // 3. Edit imported local module helper.iz -> must invalidate cache and produce exit code 23
    fs::write(&helper, "open forge answer() -> i32 { give 23; }\n").unwrap();
    let out3 = Command::new(izelc)
        .args([
            main_iz.to_str().unwrap(),
            "--emit",
            "bin",
            "-o",
            bin.to_str().unwrap(),
            "--incremental",
            "--cache-dir",
            cache_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out3.status.success());
    assert!(String::from_utf8_lossy(&out3.stdout).contains("Incremental cache miss"));
    let run3 = Command::new(&bin).status().unwrap();
    assert_eq!(run3.code(), Some(23));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_v0920_incremental_quiet_logs_and_izel_cc_fingerprint() {
    let dir = std::env::temp_dir().join(format!(
        "izel_v0920_inc_quiet_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("main.iz");
    let cache = dir.join("cache");
    std::fs::write(&src, "forge main() -> i32 { give 7 }\n").unwrap();

    for _ in 0..2 {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
            .env("IZEL_CC", "cc")
            .arg(&src)
            .arg("--emit")
            .arg("ir")
            .arg("--incremental")
            .arg("--cache-dir")
            .arg(&cache)
            .arg("--error-format")
            .arg("json")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "izelc failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(!stdout.contains("Incremental cache"));
    }

    let obj = dir.join("main.o");
    for _ in 0..2 {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_izelc"))
            .env("IZEL_CC", "cc")
            .arg(&src)
            .arg("--emit")
            .arg("obj")
            .arg("-o")
            .arg(&obj)
            .arg("--incremental")
            .arg("--cache-dir")
            .arg(&cache)
            .arg("--error-format")
            .arg("json")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "izelc obj failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(!stdout.contains("Incremental cache"));
        assert!(obj.exists());
    }
    let _ = std::fs::remove_dir_all(&dir);
}
