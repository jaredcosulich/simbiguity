use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use crate::repo_root;
use crate::static_checks::TempFixtureDir;

const ZERO_SHA: &str = "0000000000000000000000000000000000000000";

fn run_git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .expect("git must execute");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn copy_hook_scripts(repo: &Path) {
    let root = repo_root();
    fs::create_dir_all(repo.join("scripts/git-hooks")).unwrap();
    fs::copy(
        root.join("scripts/git-hooks/pre-push-main-finalize.sh"),
        repo.join("scripts/git-hooks/pre-push-main-finalize.sh"),
    )
    .unwrap();
    fs::copy(
        root.join("scripts/install-git-hooks.sh"),
        repo.join("scripts/install-git-hooks.sh"),
    )
    .unwrap();
}

fn write_fake_codeyam_editor(bin_dir: &Path, log_file: &Path) {
    fs::create_dir_all(bin_dir).unwrap();
    let fake = bin_dir.join("codeyam-editor");
    let script = format!(
        r#"#!/bin/sh
printf '%s\n' "$*" >> "{log}"
sub="${{2:-}}"
case "$sub" in
  plan-only-range)
    exit "${{FAKE_PLAN_ONLY_EXIT:-2}}"
    ;;
  verify-no-deferred-finalize)
    if [ "${{FAKE_NO_DEFERRED_EXIT:-0}}" != "0" ]; then
      echo "Refusing to push: deferred-finalize commit(s) owed. Run codeyam-editor editor session-finalize" >&2
      exit "${{FAKE_NO_DEFERRED_EXIT}}"
    fi
    exit 0
    ;;
  verify-full-finalize)
    if [ "${{FAKE_FULL_FINALIZE_EXIT:-0}}" != "0" ]; then
      echo "Refusing to merge: HEAD is not covered by a full branch-wide finalize." >&2
      exit "${{FAKE_FULL_FINALIZE_EXIT}}"
    fi
    exit 0
    ;;
esac
exit 0
"#,
        log = log_file.display()
    );
    fs::write(&fake, script).unwrap();
    let mut perms = fs::metadata(&fake).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&fake, perms).unwrap();
}

fn run_hook_script(
    repo: &Path,
    path_env: &str,
    stdin_lines: &str,
    extra_env: &[(&str, &str)],
) -> Output {
    let mut cmd = Command::new("/bin/sh");
    cmd.current_dir(repo)
        .arg("scripts/git-hooks/pre-push-main-finalize.sh")
        .arg("origin")
        .arg("https://example.invalid/repo.git")
        .env("PATH", path_env)
        .env_remove("CODEYAM_ALLOW_DEFERRED_PUSH")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().expect("spawn pre-push hook script");
    if let Err(err) = child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin_lines.as_bytes())
    {
        assert_eq!(
            err.kind(),
            std::io::ErrorKind::BrokenPipe,
            "writing hook stdin failed unexpectedly: {err}"
        );
    }
    child.wait_with_output().expect("wait for hook script")
}

fn init_temp_repo(prefix: &str) -> (TempFixtureDir, PathBuf, String, String) {
    let fixture = TempFixtureDir::create(prefix).unwrap();
    let repo = fixture.path().join("repo");
    fs::create_dir_all(&repo).unwrap();
    run_git(&repo, &["init", "-q", "-b", "main"]);
    copy_hook_scripts(&repo);
    fs::write(repo.join("src.txt"), "v1\n").unwrap();
    run_git(&repo, &["add", "."]);
    run_git(&repo, &["commit", "-q", "-m", "base"]);
    let base_sha = run_git(&repo, &["rev-parse", "HEAD"]).trim().to_string();
    fs::write(repo.join("src.txt"), "v2\n").unwrap();
    run_git(&repo, &["add", "src.txt"]);
    run_git(&repo, &["commit", "-q", "-m", "change"]);
    let head_sha = run_git(&repo, &["rev-parse", "HEAD"]).trim().to_string();
    (fixture, repo, base_sha, head_sha)
}

/// Verifies `scripts/git-hooks/pre-push-main-finalize.sh` with a fake
/// `codeyam-editor` on PATH: a push to `refs/heads/main` with non-plan changes
/// runs both finalize verifies and blocks on failure, a plan-only range runs
/// neither, a non-main push or deletion runs neither, `CODEYAM_ALLOW_DEFERRED_PUSH=1`
/// overrides, and missing `codeyam-editor` fails loudly with an install hint.
#[test]
fn pre_push_main_finalize_enforces_gates_only_for_non_plan_main_pushes() {
    let (fixture, repo, base_sha, head_sha) = init_temp_repo("repo-rules-pre-push-hook");
    let bin_dir = fixture.path().join("fake-bin");
    let log_file = fixture.path().join("calls.log");
    write_fake_codeyam_editor(&bin_dir, &log_file);
    let path_with_fake = format!(
        "{}:{}",
        bin_dir.display(),
        std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into())
    );

    let main_push = format!("refs/heads/main {head_sha} refs/heads/main {base_sha}\n");

    // 1. Source change pushed to main runs plan-only-range + both verify commands.
    let ok = run_hook_script(&repo, &path_with_fake, &main_push, &[]);
    assert!(
        ok.status.success(),
        "clean verifies must pass: {}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let calls = fs::read_to_string(&log_file).unwrap();
    assert!(
        calls.contains(&format!(
            "editor plan-only-range --base {base_sha} --head {head_sha}"
        )),
        "{calls}"
    );
    assert!(
        calls.contains(&format!(
            "editor verify-no-deferred-finalize --base {base_sha} --head {head_sha} --format text"
        )),
        "{calls}"
    );
    assert!(
        calls.contains("editor verify-full-finalize --format text"),
        "{calls}"
    );

    // 2. Failing verify-no-deferred-finalize refuses push and prints recovery text.
    let _ = fs::remove_file(&log_file);
    let deferred_fail = run_hook_script(
        &repo,
        &path_with_fake,
        &main_push,
        &[("FAKE_NO_DEFERRED_EXIT", "1")],
    );
    assert!(!deferred_fail.status.success());
    assert!(String::from_utf8_lossy(&deferred_fail.stderr).contains("session-finalize"));

    // 3. Failing verify-full-finalize refuses push and prints recovery text.
    let _ = fs::remove_file(&log_file);
    let full_fail = run_hook_script(
        &repo,
        &path_with_fake,
        &main_push,
        &[("FAKE_FULL_FINALIZE_EXIT", "1")],
    );
    assert!(!full_fail.status.success());
    assert!(String::from_utf8_lossy(&full_fail.stderr).contains("full branch-wide finalize"));

    // 4. Plan-only range runs neither verify command and passes.
    let _ = fs::remove_file(&log_file);
    let plan_only = run_hook_script(
        &repo,
        &path_with_fake,
        &main_push,
        &[("FAKE_PLAN_ONLY_EXIT", "0")],
    );
    assert!(plan_only.status.success());
    let plan_calls = fs::read_to_string(&log_file).unwrap();
    assert!(
        !plan_calls.contains("verify-no-deferred-finalize"),
        "{plan_calls}"
    );
    assert!(!plan_calls.contains("verify-full-finalize"), "{plan_calls}");

    // 5. Non-main push runs neither verify command and passes.
    let _ = fs::remove_file(&log_file);
    let feature_push =
        format!("refs/heads/fast-sim-10 {head_sha} refs/heads/fast-sim-10 {base_sha}\n");
    let non_main = run_hook_script(&repo, &path_with_fake, &feature_push, &[]);
    assert!(non_main.status.success());
    assert!(
        !log_file.exists(),
        "non-main push must not invoke codeyam-editor"
    );

    // 6. Branch deletion on main runs neither verify command and passes.
    let delete_push = format!("(delete) {ZERO_SHA} refs/heads/main {base_sha}\n");
    let delete_res = run_hook_script(&repo, &path_with_fake, &delete_push, &[]);
    assert!(delete_res.status.success());
    assert!(
        !log_file.exists(),
        "branch deletion must not invoke codeyam-editor"
    );

    // 7. Escape hatch skips verifies cleanly.
    let override_res = run_hook_script(
        &repo,
        &path_with_fake,
        &main_push,
        &[
            ("CODEYAM_ALLOW_DEFERRED_PUSH", "1"),
            ("FAKE_FULL_FINALIZE_EXIT", "1"),
        ],
    );
    assert!(override_res.status.success());
    assert!(!log_file.exists());

    // 8. Missing codeyam-editor on PATH fails loudly with install hint.
    let empty_bin = fixture.path().join("empty-bin");
    fs::create_dir_all(&empty_bin).unwrap();
    let missing = run_hook_script(&repo, &empty_bin.to_string_lossy(), &main_push, &[]);
    assert!(!missing.status.success());
    let missing_stderr = String::from_utf8_lossy(&missing.stderr);
    assert!(missing_stderr.contains("not on PATH"), "{missing_stderr}");
    assert!(
        missing_stderr.contains("npm install -g"),
        "{missing_stderr}"
    );
}

/// Verifies `scripts/install-git-hooks.sh` is idempotent, creates a fresh hook
/// without touching `core.hooksPath`, appends to custom hooks, and chains
/// cleanly alongside `# >>> codeyam-managed:` so both guards receive git's
/// pre-push stdin lines.
#[test]
fn install_git_hooks_is_idempotent_and_chains_alongside_managed_block() {
    let (fixture, repo, base_sha, head_sha) = init_temp_repo("repo-rules-install-hooks");
    let hook_path = repo.join(".git/hooks/pre-push");
    let _ = fs::remove_file(&hook_path);

    // 1. Fresh install creates executable pre-push hook without setting core.hooksPath.
    let first = Command::new("/bin/sh")
        .current_dir(&repo)
        .arg("scripts/install-git-hooks.sh")
        .output()
        .expect("run install-git-hooks.sh");
    assert!(
        first.status.success(),
        "fresh install failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    let content_first = fs::read_to_string(&hook_path).unwrap();
    assert!(content_first.contains("scripts/git-hooks/pre-push-main-finalize.sh"));
    assert_ne!(
        fs::metadata(&hook_path).unwrap().permissions().mode() & 0o111,
        0
    );

    let hooks_path_cfg = Command::new("git")
        .current_dir(&repo)
        .args(["config", "--get", "core.hooksPath"])
        .output()
        .unwrap();
    assert!(
        !hooks_path_cfg.status.success(),
        "installer must not set core.hooksPath"
    );

    // 2. Re-running installer is idempotent.
    let second = Command::new("/bin/sh")
        .current_dir(&repo)
        .arg("scripts/install-git-hooks.sh")
        .output()
        .unwrap();
    assert!(second.status.success());
    assert_eq!(fs::read_to_string(&hook_path).unwrap(), content_first);

    // 3. Chaining alongside a codeyam-managed block (which consumes stdin and exits 0)
    // preserves stdin for both our guard and the managed block.
    let managed_log = fixture.path().join("managed.log");
    let managed_hook = format!(
        r#"#!/bin/sh
# >>> codeyam-managed: verify-no-deferred-finalize >>>
while read -r lref lsha rref rsha; do
  printf '%s %s\n' "$rref" "$lsha" >> "{log}"
done
exit 0
# <<< codeyam-managed: verify-no-deferred-finalize <<<
"#,
        log = managed_log.display()
    );
    fs::write(&hook_path, managed_hook).unwrap();

    let chained = Command::new("/bin/sh")
        .current_dir(&repo)
        .arg("scripts/install-git-hooks.sh")
        .output()
        .unwrap();
    assert!(chained.status.success());
    let chained_body = fs::read_to_string(&hook_path).unwrap();
    assert!(chained_body.contains("# >>> simbiguity-main-finalize-guard >>>"));
    assert!(chained_body.contains("# >>> codeyam-managed: verify-no-deferred-finalize >>>"));

    let bin_dir = fixture.path().join("fake-bin");
    let fake_log = fixture.path().join("fake.log");
    write_fake_codeyam_editor(&bin_dir, &fake_log);
    let path_with_fake = format!(
        "{}:{}",
        bin_dir.display(),
        std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into())
    );

    // Execute the installed hook on a clean push to main -> both guards see stdin!
    let main_push = format!("refs/heads/main {head_sha} refs/heads/main {base_sha}\n");
    let mut child = Command::new(&hook_path)
        .current_dir(&repo)
        .env("PATH", &path_with_fake)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn installed pre-push hook");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(main_push.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "chained hook failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(fs::read_to_string(&fake_log)
        .unwrap()
        .contains("verify-full-finalize"));
    assert!(fs::read_to_string(&managed_log)
        .unwrap()
        .contains(&format!("refs/heads/main {head_sha}")));
}
