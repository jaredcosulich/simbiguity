//! Native C-ABI integration tests for `simbiguity-wind-wasm`.
//!
//! Calls the crate's `#[no_mangle] extern "C"` symbols exclusively through an
//! `extern "C" { ... }` block — matching how a C/C++, Godot GDExtension, or
//! Unity P/Invoke host links the native library — and verifies fingerprint
//! parity with the WebAssembly golden value as well as header agreement.

use std::path::Path;
use std::process::Command;

// Link the `simbiguity_wind_wasm` rlib so its `#[no_mangle]` symbols resolve.
use simbiguity_wind_wasm as _;

extern "C" {
    fn wind_abi_version() -> u32;
    fn wind_new(scene_code: u32) -> usize;
    fn wind_new_with(scene_code: u32, speed_m_s: f64, from_deg: f64, roughness_m: f64) -> usize;
    fn wind_mesh_count(handle: usize) -> i32;
    fn wind_advance(handle: usize, seconds: f64) -> i32;
    fn wind_fingerprint(handle: usize) -> u64;
    fn wind_free(handle: usize);
    fn wind_last_error_ptr() -> *const u8;
    fn wind_last_error_len() -> usize;
}

/// Creating the WindOverRidge preset (`scene_code = 2`) and advancing 1.0 s
/// through the raw `extern "C"` symbols produces the exact same 64-bit
/// fingerprint as the WebAssembly build (`4288617992353376105`).
#[test]
fn native_abi_ridge_fingerprint_matches_wasm() {
    unsafe {
        assert_eq!(wind_abi_version(), 1);
        let handle = wind_new(2);
        assert_ne!(handle, 0, "WindOverRidge handle should be non-zero");
        assert!(wind_mesh_count(handle) >= 4);
        assert_eq!(wind_advance(handle, 1.0), 0);
        let fp = wind_fingerprint(handle);
        wind_free(handle);
        assert_eq!(fp, 4288617992353376105u64);
    }
}

/// Creating the WindOverRidge preset via `wind_new_with` using its defaults
/// matches `wind_new` bit-for-bit, custom configs construct cleanly, and
/// invalid inputs return handle `0` with a UTF-8 error message.
#[test]
fn native_abi_wind_new_with_matches_default_and_validates_errors() {
    unsafe {
        let h_default = wind_new_with(2, 11.0, 270.0, 0.03);
        assert_ne!(h_default, 0);
        assert_eq!(wind_advance(h_default, 1.0), 0);
        let fp = wind_fingerprint(h_default);
        wind_free(h_default);
        assert_eq!(fp, 4288617992353376105u64);

        let h_custom = wind_new_with(2, 16.0, 225.0, 0.2);
        assert_ne!(h_custom, 0);
        assert!(wind_mesh_count(h_custom) >= 4);
        assert_ne!(wind_fingerprint(h_custom), 0);
        wind_free(h_custom);

        assert_eq!(wind_new_with(2, f64::NAN, 270.0, 0.03), 0);
        assert!(wind_last_error_len() > 0);
        assert_eq!(wind_new_with(2, 10.0, 270.0, -0.1), 0);
        assert!(wind_last_error_len() > 0);
    }
}

/// Passing an out-of-range scene code (`99`) to `wind_new` via the C ABI
/// returns handle `0` and records a non-empty UTF-8 error message readable via
/// `wind_last_error_ptr` / `wind_last_error_len`.
#[test]
fn native_abi_bad_scene_sets_last_error() {
    unsafe {
        let handle = wind_new(99);
        assert_eq!(handle, 0);
        let len = wind_last_error_len();
        assert!(len > 0, "expected non-empty error message for scene 99");
        let ptr = wind_last_error_ptr();
        assert!(!ptr.is_null());
        let msg = core::str::from_utf8(core::slice::from_raw_parts(ptr, len))
            .expect("last error should be valid UTF-8");
        assert!(!msg.trim().is_empty());
    }
}

/// Every `extern "C"` symbol declared by this native ABI test appears verbatim
/// with the matching C prototype in `include/simbiguity_wind.h`.
#[test]
fn native_abi_header_matches_declared_prototypes() {
    let header_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("include/simbiguity_wind.h");
    let header = std::fs::read_to_string(&header_path)
        .unwrap_or_else(|e| panic!("reading {}: {e}", header_path.display()));
    let expected_prototypes = [
        "uint32_t wind_abi_version(void);",
        "uintptr_t wind_new(uint32_t scene_code);",
        "uintptr_t wind_new_with(uint32_t scene_code, double speed_m_s, double from_deg, double roughness_m);",
        "int32_t wind_mesh_count(uintptr_t handle);",
        "int32_t wind_advance(uintptr_t handle, double seconds);",
        "uint64_t wind_fingerprint(uintptr_t handle);",
        "void wind_free(uintptr_t handle);",
        "const uint8_t* wind_last_error_ptr(void);",
        "uintptr_t wind_last_error_len(void);",
    ];
    for proto in expected_prototypes {
        assert!(
            header.contains(proto),
            "expected prototype `{proto}` in {}",
            header_path.display()
        );
    }
}

/// Compiles and runs `site/examples/native-c/wind_fingerprint.c` against the
/// `simbiguity-wind-wasm` staticlib via `scripts/native-smoke.sh` and verifies
/// the printed fingerprint matches the WebAssembly golden value (`4288617992353376105`).
#[test]
fn native_smoke_c_fingerprint() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/simbiguity-wind-wasm lives two levels below repo root");
    let output = Command::new("sh")
        .arg(repo_root.join("scripts/native-smoke.sh"))
        .current_dir(repo_root)
        .output()
        .expect("run scripts/native-smoke.sh");
    assert!(
        output.status.success(),
        "scripts/native-smoke.sh failed ({}):\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout.trim();
    if line.starts_with("skipped: no C compiler") {
        return;
    }
    let fp: u64 = line.parse().unwrap_or_else(|e| {
        panic!("expected u64 fingerprint from native-smoke.sh, got `{line}`: {e}")
    });
    assert_eq!(fp, 4288617992353376105u64);
}

/// Coverage runs (`cargo llvm-cov`) instrument every process they start,
/// through `RUSTC_WRAPPER` (cargo-llvm-cov 0.8) or `RUSTFLAGS="-C
/// instrument-coverage"`. A staticlib built that way calls into LLVM's
/// profiler runtime, which a plain C program does not link, so the smoke test
/// used to fail only under coverage. The script must build the library a C
/// host would really get. Here the wrapper points nowhere, so the build only
/// succeeds if the script drops it as it should.
#[test]
fn native_smoke_ignores_inherited_coverage_flags() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/simbiguity-wind-wasm lives two levels below repo root");
    for (key, value) in [
        ("RUSTC_WRAPPER", "/nonexistent/cargo-llvm-cov-wrapper"),
        ("RUSTFLAGS", "-C instrument-coverage"),
    ] {
        let output = Command::new("sh")
            .arg(repo_root.join("scripts/native-smoke.sh"))
            .current_dir(repo_root)
            .env("CARGO_LLVM_COV", "1")
            .env(key, value)
            .output()
            .expect("run scripts/native-smoke.sh");
        assert!(
            output.status.success(),
            "scripts/native-smoke.sh failed with inherited {key}={value} ({}):\nstderr: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr),
        );
    }
}

/// Builds `simbiguity-wind-wasm` as a `cdylib` with `[profile.native]` and
/// verifies that the stripped shared library stays within the `<= 2.0 MB`
/// advisory size target.
#[test]
fn native_release_lib_size_wind() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/simbiguity-wind-wasm lives two levels below repo root");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let status = Command::new(&cargo)
        .args([
            "rustc",
            "-p",
            "simbiguity-wind-wasm",
            "--lib",
            "--profile",
            "native",
            "--crate-type",
            "cdylib",
        ])
        // Measure the library users ship, not a coverage-instrumented one:
        // `cargo llvm-cov` instruments child builds through RUSTC_WRAPPER
        // (or RUSTFLAGS on older versions).
        .env_remove("RUSTC_WRAPPER")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .current_dir(repo_root)
        .status()
        .expect("run cargo rustc for native cdylib");
    assert!(status.success(), "native cdylib build failed ({status})");

    let target_dir = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| repo_root.join("target"));
    let native_dir = target_dir.join("native");
    let lib_path = [
        "libsimbiguity_wind_wasm.so",
        "libsimbiguity_wind_wasm.dylib",
        "simbiguity_wind_wasm.dll",
    ]
    .into_iter()
    .map(|name| native_dir.join(name))
    .find(|p| p.is_file())
    .unwrap_or_else(|| panic!("no native cdylib found in {}", native_dir.display()));

    let size_bytes = std::fs::metadata(&lib_path)
        .unwrap_or_else(|e| panic!("stat {}: {e}", lib_path.display()))
        .len();
    let size_mb = size_bytes as f64 / (1024.0 * 1024.0);
    assert!(
        size_mb <= 2.0,
        "{} was {size_mb:.2} MB ({size_bytes} bytes), exceeding 2.0 MB advisory target",
        lib_path.display()
    );
}
