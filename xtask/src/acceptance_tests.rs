#[cfg(test)]
pub(crate) mod tests {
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

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask sits inside the repo")
            .to_path_buf()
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
        let root = repo_root();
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

    /// Runs cargo with its own target directory, so it never waits on the
    /// lock of the `cargo test` build that is running this test.
    fn cargo(root: &Path) -> Command {
        let mut cmd = plain_cargo(root);
        cmd.args(["--color", "never"]);
        cmd
    }

    /// The `warning:` lines in rustdoc's output, minus cargo's
    /// "generated N warnings" summary lines, which repeat the count.
    fn doc_warnings(stderr: &str) -> Vec<&str> {
        stderr
            .lines()
            .filter(|l| l.starts_with("warning:") && !l.contains(" generated "))
            .collect()
    }

    /// Every `crates/<crate>/examples/<name>.rs`, as (crate, example name).
    fn examples(root: &Path) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for dir in crate::crate_dirs(root).expect("crates/ is readable") {
            let Ok(entries) = std::fs::read_dir(dir.join("examples")) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|x| x == "rs") {
                    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
                    out.push((
                        crate::public_api::crate_name(&dir),
                        stem.unwrap_or_default(),
                    ));
                }
            }
        }
        out.sort();
        out
    }

    /// `cargo doc` for the whole workspace gives 0 warnings: no broken
    /// intra-doc link, no bad code block. An outside program learns the API
    /// from these pages, so a link that goes nowhere is a bug.
    #[test]
    fn cargo_doc_warnings() {
        let _quiet = one_heavy_test_at_a_time();
        let root = repo_root();
        let out = cargo(&root)
            .args(["doc", "--workspace", "--no-deps"])
            .output()
            .expect("cargo runs");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "cargo doc failed:\n{stderr}");
        let warnings = doc_warnings(&stderr);
        assert_eq!(
            warnings.len(),
            0,
            "cargo doc warnings:\n{}",
            warnings.join("\n")
        );
    }

    /// Every example under `crates/*/examples/` builds and runs to a clean
    /// exit: 0 failures. Examples are the first code an outside programmer
    /// copies, so one that no longer runs teaches the wrong thing.
    #[test]
    fn examples_build_and_run() {
        let _quiet = one_heavy_test_at_a_time();
        let root = repo_root();
        let found = examples(&root);
        assert!(
            found.iter().any(|(_, n)| n == "room_with_a_falling_book"),
            "expected the falling-book example, found {found:?}"
        );
        let mut failures = Vec::new();
        for (krate, name) in &found {
            let out = cargo(&root)
                .args(["run", "-q", "-p", krate, "--example", name])
                .output()
                .expect("cargo runs");
            if !out.status.success() {
                failures.push(format!(
                    "{krate} --example {name}:\n{}",
                    String::from_utf8_lossy(&out.stderr)
                ));
            }
        }
        assert_eq!(failures.len(), 0, "{}", failures.join("\n"));
    }

    /// The warning counter skips cargo's per-crate summary line, so one
    /// broken link counts once, not twice.
    #[test]
    fn doc_warnings_counts_each_warning_once() {
        let stderr = "warning: unresolved link to `Wrold`\n  --> src/lib.rs:3:5\n\
                      warning: `simbiguity-physics` (lib doc) generated 1 warning\n\
                      Finished `dev` profile";
        assert_eq!(
            doc_warnings(stderr),
            vec!["warning: unresolved link to `Wrold`"]
        );
        assert!(doc_warnings("Documenting simbiguity-core\n").is_empty());
    }
}
