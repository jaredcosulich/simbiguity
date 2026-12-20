//! Shared CPU-isolation lock and uninstrumented nested-`cargo` helpers for
//! heavy `xtask` benchmark and timing tests.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

/// Coordinates CPU-heavy tests against timing-sensitive tests so a compile
/// or path-tracing batch on sibling cores cannot distort a frame-time or
/// repeatability measurement (`walk_path_p99_frame_ratio` measured 1.58
/// beside a compile, 1.5 allowed, and passes alone; `browser_bench_repeatability`
/// drifted 45% beside parallel FLIP renders on 4-vCPU CI runners).
///
/// Timing-sensitive tests and cargo builds acquire the exclusive write lock
/// via [`one_heavy_test_at_a_time`]; non-timing CPU-heavy tests acquire the
/// shared read lock via [`shared_heavy_cpu`] so they continue running in
/// parallel with each other while draining cleanly before any timing test.
static BUSY_CPU: RwLock<()> = RwLock::new(());

/// Takes an exclusive write lock on [`BUSY_CPU`]. A test that panicked
/// while holding it leaves it poisoned; the lock still only means
/// "exclusive CPU access", so carry on.
pub(crate) fn one_heavy_test_at_a_time() -> RwLockWriteGuard<'static, ()> {
    BUSY_CPU
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Takes a shared read lock on [`BUSY_CPU`] so CPU-heavy non-timing tests
/// run in parallel with each other without overlapping exclusive timing
/// tests.
pub(crate) fn shared_heavy_cpu() -> RwLockReadGuard<'static, ()> {
    BUSY_CPU
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Environment variables `cargo llvm-cov` exports to every child process.
/// It instruments through `RUSTC_WRAPPER`, which cargo leaves out of its
/// freshness check, so a nested build that inherits them writes
/// instrumented binaries that later plain runs still treat as up to date.
const COVERAGE_ENV: [&str; 9] = [
    "RUSTC_WRAPPER",
    "RUSTFLAGS",
    "CARGO_ENCODED_RUSTFLAGS",
    "LLVM_PROFILE_FILE",
    "CARGO_LLVM_COV",
    "CARGO_LLVM_COV_TARGET_DIR",
    "CARGO_LLVM_COV_BUILD_DIR",
    "__CARGO_LLVM_COV_RUSTC_WRAPPER",
    "__CARGO_LLVM_COV_RUSTC_WRAPPER_RUSTFLAGS",
];

/// A cargo command in the shared `target/xtask-checks` directory that
/// builds plain, uninstrumented code even when the calling test runs under
/// `cargo llvm-cov`. Tests that time a release binary or link its output
/// must measure what users get, not a coverage build (an instrumented
/// release `xtask` made the SIMD path slower than its scalar twin).
pub(crate) fn plain_cargo(root: &Path) -> Command {
    plain_cargo_with(root, std::env::var_os("CARGO_LLVM_COV").is_some())
}

fn plain_cargo_with(root: &Path, under_coverage: bool) -> Command {
    let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    cmd.current_dir(root)
        .env("CARGO_TARGET_DIR", root.join("target").join("xtask-checks"));
    if under_coverage {
        for key in COVERAGE_ENV {
            cmd.env_remove(key);
        }
        cmd.env_remove("__CARGO_LLVM_COV_RUSTC_WRAPPER_CRATE_NAMES");
    }
    cmd
}

/// Names of the variables a command explicitly removes from its
/// inherited environment.
fn removed_env(cmd: &Command) -> Vec<String> {
    cmd.get_envs()
        .filter(|(_, v)| v.is_none())
        .map(|(k, _)| k.to_string_lossy().into_owned())
        .collect()
}

/// Under `cargo llvm-cov` the plain-cargo helper strips every variable
/// that would make a nested build instrumented (above all the
/// `RUSTC_WRAPPER` cargo does not fingerprint), and outside coverage it
/// leaves the caller's environment alone, so a developer's own
/// `RUSTFLAGS` still apply. Both builds share `target/xtask-checks`.
#[test]
fn plain_cargo_strips_coverage_wrapper_only_under_coverage() {
    let root = crate::paths::repo_root();
    let covered = plain_cargo_with(&root, true);
    let removed = removed_env(&covered);
    for key in COVERAGE_ENV {
        assert!(removed.iter().any(|k| k == key), "{key} not removed");
    }
    let plain = plain_cargo_with(&root, false);
    assert!(removed_env(&plain).is_empty(), "plain run lost its env");
    for cmd in [&covered, &plain] {
        let target = cmd
            .get_envs()
            .find(|(k, _)| *k == "CARGO_TARGET_DIR")
            .and_then(|(_, v)| v);
        assert_eq!(
            target.map(PathBuf::from),
            Some(root.join("target").join("xtask-checks"))
        );
    }
}

/// `shared_heavy_cpu` permits concurrent shared read locks while blocking
/// exclusive writers, and `one_heavy_test_at_a_time` acquires an exclusive
/// write lock that blocks both readers and other writers until dropped.
#[test]
fn heavy_cpu_rwlock_supports_shared_readers_and_exclusive_writer() {
    {
        let _r1 = shared_heavy_cpu();
        let _r2 = shared_heavy_cpu();
        assert!(
            BUSY_CPU.try_write().is_err(),
            "exclusive write lock must block while shared_heavy_cpu readers hold BUSY_CPU"
        );
    }
    {
        let _w = one_heavy_test_at_a_time();
        assert!(
            BUSY_CPU.try_read().is_err(),
            "shared readers must block while one_heavy_test_at_a_time holds BUSY_CPU"
        );
        assert!(
            BUSY_CPU.try_write().is_err(),
            "a second exclusive writer must block while one_heavy_test_at_a_time holds BUSY_CPU"
        );
    }
    assert!(
        BUSY_CPU.try_write().is_ok(),
        "BUSY_CPU must be released after guards drop"
    );
}
