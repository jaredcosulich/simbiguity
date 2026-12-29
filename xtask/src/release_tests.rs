#[cfg(test)]
mod tests {
    use crate::release::{
        changelog_section, check_listings_current, check_perf_snapshot, check_publish_ready,
        check_release_branch, check_tree_ready, check_workspace_version, parse_args, parse_semver,
        primary_branch, workspace_version,
    };

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    /// A version is exactly three whole numbers: `0.1.0` is accepted,
    /// while `0.1`, `v0.1.0` and `0.1.0-beta` are refused, because the
    /// git tag outside programs pin to is built from it.
    #[test]
    fn parse_semver_accepts_only_major_minor_patch() {
        assert_eq!(parse_semver("0.1.0"), Ok((0, 1, 0)));
        assert_eq!(parse_semver("12.4.30"), Ok((12, 4, 30)));
        assert!(parse_semver("0.1").is_err());
        assert!(parse_semver("v0.1.0").is_err());
        assert!(parse_semver("0.1.0-beta").is_err());
        assert!(parse_semver("").is_err());
    }

    /// The version is read from `[workspace.package]` only: a crate's own
    /// `version` in another table is ignored.
    #[test]
    fn workspace_version_reads_the_workspace_table() {
        let manifest = "[package]\nversion = \"9.9.9\"\n\n[workspace.package]\nedition = \"2021\"\nversion = \"0.1.0\"\n";
        assert_eq!(workspace_version(manifest).as_deref(), Some("0.1.0"));
        assert_eq!(workspace_version("[package]\nversion = \"1.0.0\"\n"), None);
    }

    /// Tagging a version the workspace doesn't carry is refused with the
    /// fix spelled out; the matching version passes.
    #[test]
    fn check_workspace_version_refuses_a_mismatch() {
        let manifest = "[workspace.package]\nversion = \"0.1.0\"\n";
        assert_eq!(check_workspace_version(manifest, "0.1.0"), Ok(()));
        let err = check_workspace_version(manifest, "0.2.0").unwrap_err();
        assert!(err.contains("Cargo.toml says 0.1.0, not 0.2.0"), "{err}");
        assert!(check_workspace_version("[package]\n", "0.1.0").is_err());
    }

    /// The release notes are the section's body up to the next version
    /// heading; a missing or empty section is refused, because a tag with
    /// no notes tells outside programs nothing.
    #[test]
    fn changelog_section_returns_the_notes_or_refuses() {
        let log = "# Changelog\n\n## [0.2.0]\n\n- Added waves.\n\n## [0.1.0]\n\n- First.\n";
        assert_eq!(
            changelog_section(log, "0.2.0").as_deref(),
            Ok("- Added waves.")
        );
        assert_eq!(changelog_section(log, "0.1.0").as_deref(), Ok("- First."));
        let missing = changelog_section(log, "0.3.0").unwrap_err();
        assert!(missing.contains("no `## [0.3.0]` section"), "{missing}");
        let empty = changelog_section("## [0.4.0]\n\n## [0.3.0]\n- x\n", "0.4.0").unwrap_err();
        assert!(empty.contains("is empty"), "{empty}");
    }

    /// The version may come before or after `--dry-run`; with no version
    /// at all the usage line is returned.
    #[test]
    fn parse_args_finds_the_version_and_dry_run_flag() {
        assert_eq!(
            parse_args(&args(&["0.1.0", "--dry-run"])),
            Ok(("0.1.0".to_string(), true))
        );
        assert_eq!(
            parse_args(&args(&["--dry-run", "0.1.0"])),
            Ok(("0.1.0".to_string(), true))
        );
        assert_eq!(
            parse_args(&args(&["0.1.0"])),
            Ok(("0.1.0".to_string(), false))
        );
        assert!(parse_args(&args(&["--dry-run"]))
            .unwrap_err()
            .contains("usage"));
    }

    /// Out-of-date listings stop a release and every stale crate is named,
    /// so the changelog can't be written against an API that isn't the
    /// one being tagged.
    #[test]
    fn check_listings_current_refuses_stale_listings() {
        assert_eq!(check_listings_current(&[]), Ok(()));
        let err = check_listings_current(&args(&[
            "api/simbiguity-core.txt is out of date",
            "api/simbiguity-math.txt is missing",
        ]))
        .unwrap_err();
        assert!(err.contains("simbiguity-core"), "{err}");
        assert!(err.contains("simbiguity-math"), "{err}");
    }

    fn git(dir: &std::path::Path, list: &[&str]) {
        let ok = std::process::Command::new("git")
            .current_dir(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(list)
            .output()
            .expect("git runs")
            .status
            .success();
        assert!(ok, "git {list:?} failed");
    }

    /// Against a real scratch repository: a clean tree with no tag passes,
    /// an uncommitted file is refused, and an existing tag is refused, so
    /// a tag always describes committed code and is never made twice.
    #[test]
    fn check_tree_ready_refuses_dirty_trees_and_existing_tags() {
        let dir = std::env::temp_dir().join(format!("xtask-release-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        git(&dir, &["init", "-q"]);
        std::fs::write(dir.join("a.txt"), "a").expect("write");
        git(&dir, &["add", "a.txt"]);
        git(&dir, &["commit", "-q", "-m", "first"]);
        assert_eq!(check_tree_ready(&dir, "v0.1.0"), Ok(()));

        std::fs::write(dir.join("b.txt"), "b").expect("write");
        let dirty = check_tree_ready(&dir, "v0.1.0").unwrap_err();
        assert!(dirty.contains("uncommitted"), "{dirty}");
        std::fs::remove_file(dir.join("b.txt")).expect("remove");

        git(&dir, &["tag", "v0.1.0"]);
        let tagged = check_tree_ready(&dir, "v0.1.0").unwrap_err();
        assert!(tagged.contains("already exists"), "{tagged}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The `git` output of `args` run in `dir`, as text.
    fn git_out(dir: &std::path::Path, list: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .current_dir(dir)
            .args(list)
            .output()
            .expect("git runs");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn write_perf_next(dir: &std::path::Path, commit: &str) {
        std::fs::create_dir_all(dir.join("site/status/history")).expect("history dir");
        std::fs::write(
            dir.join("site/status/history/releases.json"),
            "[\n  \"next\"\n]\n",
        )
        .expect("write releases.json");
        std::fs::write(
            dir.join("site/status/history/next.jsonl"),
            format!(
                "{{\"release\":\"next\",\"commit\":\"{commit}\",\"at\":\"2026-12-21\",\"adapter\":\"Apple Metal\",\"viewport\":\"1440x900@2\",\"runs\":3}}\n{{\"d\":\"walk\",\"l\":1200,\"p\":16.5,\"f\":0.09}}\n"
            ),
        )
        .expect("write next.jsonl");
    }

    /// `release --dry-run` refuses to tag when `site/status/history/next.jsonl`
    /// is missing or belongs to an older commit, and accepts a snapshot matching
    /// HEAD or HEAD's parent.
    #[test]
    fn release_requires_perf_snapshot() {
        let dir =
            std::env::temp_dir().join(format!("xtask-release-perf-snap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("crates")).expect("scratch dir");
        git(&dir, &["init", "-q", "-b", "release-0.3.0"]);
        git(&dir, &["config", "user.name", "t"]);
        git(&dir, &["config", "user.email", "t@t"]);
        git(&dir, &["config", "tag.gpgSign", "false"]);
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace.package]\nversion = \"0.6.0\"\n",
        )
        .expect("write Cargo.toml");
        std::fs::write(
            dir.join("CHANGELOG.md"),
            "# Changelog\n\n## [0.6.0]\n\n- Added history.\n",
        )
        .expect("write CHANGELOG.md");
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "initial"]);

        // No next.jsonl -> dry-run returns 1 error.
        let missing_res = crate::release::run(&dir, &args(&["0.6.0", "--dry-run"]));
        assert_eq!(usize::from(missing_res.is_err()), 1);
        let missing = missing_res.unwrap_err();
        assert!(missing.contains("next.jsonl"), "{missing}");

        // Stale commit in next.jsonl -> check_perf_snapshot refuses.
        write_perf_next(&dir, "0000000000000000000000000000000000000000");
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "stale snapshot"]);
        let stale = check_perf_snapshot(&dir, "v0.6.0").unwrap_err();
        assert!(stale.contains("not HEAD"), "{stale}");

        // Snapshot matching HEAD's parent (recorded right before committing next.jsonl) passes.
        let base_commit = git_out(&dir, &["rev-parse", "HEAD"]).trim().to_string();
        write_perf_next(&dir, &base_commit);
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "add perf snapshot"]);
        check_perf_snapshot(&dir, "v0.6.0").expect("parent-matching snapshot passes");
        crate::release::run(&dir, &args(&["0.6.0", "--dry-run"])).expect("dry run passes");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The whole `release` command against a real scratch repository whose
    /// workspace is at 0.3.0 with changelog notes. A dry run makes no tag; a
    /// dirty tree is refused and leaves no tag behind; a real run promotes
    /// `next.jsonl` to `v0.3.0.jsonl` and makes the annotated tag `v0.3.0`
    /// carrying the changelog notes; running it again is refused. This
    /// observes the effect itself, not just the checks.
    #[test]
    fn release_tags_only_a_clean_checked_version() {
        let dir = std::env::temp_dir().join(format!("xtask-release-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("crates")).expect("scratch dir");
        git(&dir, &["init", "-q", "-b", "release-0.3.0"]);
        git(&dir, &["config", "user.name", "t"]);
        git(&dir, &["config", "user.email", "t@t"]);
        git(&dir, &["config", "tag.gpgSign", "false"]);
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace.package]\nversion = \"0.3.0\"\n",
        )
        .expect("write");
        std::fs::write(
            dir.join("CHANGELOG.md"),
            "# Changelog\n\n## [0.3.0]\n\n- Added waves.\n",
        )
        .expect("write");
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "first"]);
        let base_head = git_out(&dir, &["rev-parse", "HEAD"]).trim().to_string();
        write_perf_next(&dir, &base_head);
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "perf snapshot"]);
        let tags = |d: &std::path::Path| git_out(d, &["tag", "--list", "v0.3.0"]);

        crate::release::run(&dir, &args(&["0.3.0", "--dry-run"])).expect("dry run passes");
        assert_eq!(tags(&dir).trim(), "", "a dry run makes no tag");
        assert!(dir.join("site/status/history/next.jsonl").is_file());

        std::fs::write(dir.join("notes.txt"), "wip").expect("write");
        let dirty = crate::release::run(&dir, &args(&["0.3.0"])).unwrap_err();
        assert!(dirty.contains("uncommitted"), "{dirty}");
        assert_eq!(tags(&dir).trim(), "", "a refused release leaves no tag");
        std::fs::remove_file(dir.join("notes.txt")).expect("remove");

        crate::release::run(&dir, &args(&["0.3.0"])).expect("release passes");
        assert_eq!(tags(&dir).trim(), "v0.3.0");
        assert!(dir.join("site/status/history/v0.3.0.jsonl").is_file());
        assert!(!dir.join("site/status/history/next.jsonl").exists());
        let releases = std::fs::read_to_string(dir.join("site/status/history/releases.json"))
            .expect("read releases.json");
        assert!(releases.contains("\"v0.3.0\""), "{releases}");
        let message = git_out(&dir, &["tag", "-l", "--format=%(contents)", "v0.3.0"]);
        assert!(message.contains("simbiguity 0.3.0"), "{message}");
        assert!(message.contains("- Added waves."), "{message}");

        let again = crate::release::run(&dir, &args(&["0.3.0"])).unwrap_err();
        assert!(again.contains("already exists"), "{again}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// When `changelog.d/` holds fragments, `release --dry-run` validates and
    /// previews without mutating `CHANGELOG.md` or deleting fragments; a dirty
    /// tree refuses without touching fragments; a real `release` folds all
    /// fragments into `## [<version>]`, empties `## [Unreleased]`, deletes the
    /// fragment files, promotes `next.jsonl` to `v0.4.0.jsonl`, commits those
    /// changes, and creates the annotated tag.
    #[test]
    fn release_folds_changelog_fragments_and_removes_them() {
        let dir =
            std::env::temp_dir().join(format!("xtask-release-fragments-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("crates")).expect("crates dir");
        std::fs::create_dir_all(dir.join("changelog.d")).expect("changelog.d dir");
        git(&dir, &["init", "-q", "-b", "release-0.4.0"]);
        git(&dir, &["config", "user.name", "t"]);
        git(&dir, &["config", "user.email", "t@t"]);
        git(&dir, &["config", "tag.gpgSign", "false"]);
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace.package]\nversion = \"0.4.0\"\n",
        )
        .expect("write Cargo.toml");
        std::fs::write(
            dir.join("CHANGELOG.md"),
            "# Changelog\n\n## [Unreleased]\n\n### Added\n- Added feature A.\n\n### Fixed\n- Fixed bug B.\n\n## [0.3.0]\n\n- Earlier.\n",
        )
        .expect("write CHANGELOG.md");
        std::fs::write(dir.join("changelog.d/README.md"), "# Fragments\n").expect("write README");
        std::fs::write(
            dir.join("changelog.d/feature-a.md"),
            "---\nsection: added\n---\n- Added feature A.\n",
        )
        .expect("write fragment a");
        std::fs::write(
            dir.join("changelog.d/bug-b.md"),
            "---\nsection: fixed\n---\n- Fixed bug B.\n",
        )
        .expect("write fragment b");
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "initial"]);
        let base_head = git_out(&dir, &["rev-parse", "HEAD"]).trim().to_string();
        write_perf_next(&dir, &base_head);
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "perf snapshot"]);

        // Dry run leaves fragments, CHANGELOG.md, and tags untouched.
        crate::release::run(&dir, &args(&["0.4.0", "--dry-run"])).expect("dry run passes");
        assert!(dir.join("changelog.d/feature-a.md").is_file());
        assert!(dir.join("changelog.d/bug-b.md").is_file());
        assert_eq!(git_out(&dir, &["tag", "--list", "v0.4.0"]).trim(), "");

        // Dirty tree fails before mutating CHANGELOG.md or removing fragments.
        std::fs::write(dir.join("stray.txt"), "wip").expect("write stray");
        let err = crate::release::run(&dir, &args(&["0.4.0"])).unwrap_err();
        assert!(err.contains("uncommitted"), "{err}");
        assert!(dir.join("changelog.d/feature-a.md").is_file());
        assert!(dir.join("changelog.d/bug-b.md").is_file());
        std::fs::remove_file(dir.join("stray.txt")).expect("remove stray");

        // Real release folds fragments into ## [0.4.0], deletes fragments,
        // keeps changelog.d/README.md, commits cleanly, and tags v0.4.0.
        crate::release::run(&dir, &args(&["0.4.0"])).expect("release passes");
        assert!(!dir.join("changelog.d/feature-a.md").exists());
        assert!(!dir.join("changelog.d/bug-b.md").exists());
        assert!(dir.join("changelog.d/README.md").is_file());
        assert_eq!(git_out(&dir, &["status", "--porcelain"]).trim(), "");

        let updated = std::fs::read_to_string(dir.join("CHANGELOG.md")).expect("read CHANGELOG");
        assert!(
            updated.contains("## [Unreleased]\n\n## [0.4.0]\n"),
            "{updated}"
        );
        assert!(
            updated.contains("### Added\n- Added feature A.\n"),
            "{updated}"
        );
        assert!(updated.contains("### Fixed\n- Fixed bug B.\n"), "{updated}");
        assert!(updated.contains("## [0.3.0]\n\n- Earlier.\n"), "{updated}");

        let tag_msg = git_out(&dir, &["tag", "-l", "--format=%(contents)", "v0.4.0"]);
        assert!(tag_msg.contains("simbiguity 0.4.0"), "{tag_msg}");
        assert!(tag_msg.contains("- Added feature A."), "{tag_msg}");
        assert!(tag_msg.contains("- Fixed bug B."), "{tag_msg}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two parallel git branches each adding their own `site/demos/<slug>/demo.toml`
    /// and `changelog.d/<slug>.md` merge cleanly with zero conflicts, and running
    /// `release::readme` + `release::changelog` renders both entries into
    /// `README.md` and `CHANGELOG.md`.
    #[test]
    fn parallel_demo_and_changelog_branches_merge_without_conflict() {
        let dir = std::env::temp_dir().join(format!("xtask-parallel-merge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("site/demos")).expect("demos dir");
        std::fs::create_dir_all(dir.join("changelog.d")).expect("changelog.d dir");
        git(&dir, &["init", "-q", "-b", "main"]);
        git(&dir, &["config", "user.name", "t"]);
        git(&dir, &["config", "user.email", "t@t"]);
        std::fs::write(
            dir.join("README.md"),
            "# Simbiguity\n\n<!-- demos:start -->\n<!-- demos:end -->\n",
        )
        .expect("write README");
        std::fs::write(
            dir.join("CHANGELOG.md"),
            "# Changelog\n\n## [Unreleased]\n\n## [0.1.0]\n\n- Base.\n",
        )
        .expect("write CHANGELOG");
        std::fs::write(dir.join("changelog.d/README.md"), "# Fragments\n").expect("write README");
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "base"]);

        // Plan A on branch-a adds demo-a + fragment-a.
        git(&dir, &["checkout", "-q", "-b", "branch-a"]);
        std::fs::create_dir_all(dir.join("site/demos/aurora")).unwrap();
        std::fs::write(
            dir.join("site/demos/aurora/demo.toml"),
            "title = \"Aurora\"\nblurb = \"Solar wind curtains.\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("changelog.d/aurora.md"),
            "---\nsection: added\n---\n- Added Aurora demo.\n",
        )
        .unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "plan a"]);

        // Plan B on branch-b (from main) adds demo-b + fragment-b.
        git(&dir, &["checkout", "-q", "main"]);
        git(&dir, &["checkout", "-q", "-b", "branch-b"]);
        std::fs::create_dir_all(dir.join("site/demos/geyser")).unwrap();
        std::fs::write(
            dir.join("site/demos/geyser/demo.toml"),
            "title = \"Geyser\"\nblurb = \"Boiling conduit eruptions.\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("changelog.d/geyser.md"),
            "---\nsection: added\n---\n- Added Geyser demo.\n",
        )
        .unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "plan b"]);

        // Merging branch-a into branch-b succeeds with zero conflicts.
        git(&dir, &["merge", "-q", "--no-edit", "branch-a"]);

        // Regenerate README.md and CHANGELOG.md: both entries appear cleanly.
        crate::release::readme(&dir).expect("readme generation");
        crate::release::readme(&dir).expect("readme second pass idempotent");
        crate::release::changelog(&dir).expect("changelog generation");
        crate::release::changelog(&dir).expect("changelog second pass idempotent");

        let readme = std::fs::read_to_string(dir.join("README.md")).unwrap();
        assert!(
            readme.contains("[Aurora](site/demos/aurora/) — Solar wind curtains."),
            "{readme}"
        );
        assert!(
            readme.contains("[Geyser](site/demos/geyser/) — Boiling conduit eruptions."),
            "{readme}"
        );

        let changelog = std::fs::read_to_string(dir.join("CHANGELOG.md")).unwrap();
        assert!(changelog.contains("- Added Aurora demo."), "{changelog}");
        assert!(changelog.contains("- Added Geyser demo."), "{changelog}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `release::manifest` and `release::demos` regenerate `site/demos/manifest.json`
    /// and `README.md` from `site/demos/*/demo.toml` idempotently (including
    /// `readme = false` demos in `manifest.json` only) and refuse to overwrite
    /// `manifest.json` when a demo directory containing `index.html` lacks `demo.toml`.
    #[test]
    fn manifest_and_demos_regenerate_manifest_json_and_readme_idempotently() {
        let dir = std::env::temp_dir().join(format!("xtask-demos-manifest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("site/demos/wildfire")).unwrap();
        std::fs::create_dir_all(dir.join("site/demos/hidden-lab")).unwrap();
        std::fs::write(
            dir.join("README.md"),
            "# Simbiguity\n\n<!-- demos:start -->\n<!-- demos:end -->\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("site/demos/wildfire/index.html"),
            "<!doctype html>",
        )
        .unwrap();
        std::fs::write(
            dir.join("site/demos/wildfire/demo.toml"),
            "title = \"Wildfire\"\nblurb = \"Surface spread.\"\norder = 10\ncapabilities = [\"wildfire.rothermel.spread\"]\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("site/demos/hidden-lab/index.html"),
            "<!doctype html>",
        )
        .unwrap();
        std::fs::write(
            dir.join("site/demos/hidden-lab/demo.toml"),
            "title = \"Hidden Lab\"\nblurb = \"Gallery only.\"\nreadme = false\norder = 20\n",
        )
        .unwrap();

        crate::release::demos(&dir).expect("demos generates README and manifest");
        crate::release::manifest(&dir).expect("manifest is idempotent");

        let readme = std::fs::read_to_string(dir.join("README.md")).unwrap();
        assert!(
            readme.contains("[Wildfire](site/demos/wildfire/)"),
            "{readme}"
        );
        assert!(!readme.contains("Hidden Lab"), "{readme}");

        let manifest = std::fs::read_to_string(dir.join("site/demos/manifest.json")).unwrap();
        assert!(manifest.contains("\"slug\": \"wildfire\""), "{manifest}");
        assert!(manifest.contains("\"slug\": \"hidden-lab\""), "{manifest}");

        // Adding a demo dir with index.html and no demo.toml fails and leaves
        // the previously generated manifest.json intact.
        std::fs::create_dir_all(dir.join("site/demos/orphan")).unwrap();
        std::fs::write(dir.join("site/demos/orphan/index.html"), "<!doctype html>").unwrap();
        let err = crate::release::manifest(&dir).unwrap_err();
        assert!(err.contains("orphan/demo.toml"), "{err}");
        assert_eq!(
            std::fs::read_to_string(dir.join("site/demos/manifest.json")).unwrap(),
            manifest
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `release::check_publish_ready` refuses a workspace with a missing crate
    /// README or broken manifest metadata, and passes once both are valid.
    #[test]
    fn release_check_publish_ready_refuses_bad_manifest_and_stale_readme() {
        let dir =
            std::env::temp_dir().join(format!("xtask-release-publish-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("crates/simbiguity-math/src")).expect("create math crate");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace.package]\nversion = \"0.3.0\"\nrepository = \"https://example.com/simbiguity\"\n",
        )
        .expect("write root manifest");
        std::fs::write(
            dir.join("crates/simbiguity-math/Cargo.toml"),
            r#"[package]
name = "simbiguity-math"
description = "Math primitives."
license.workspace = true
repository.workspace = true
readme = "README.md"
keywords = ["math", "simulation"]
categories = ["mathematics", "no-std"]
include = ["src/**", "Cargo.toml", "README.md"]

[package.metadata.docs.rs]
features = ["std"]
"#,
        )
        .expect("write crate manifest");
        std::fs::write(
            dir.join("crates/simbiguity-math/src/lib.rs"),
            "//! Deterministic vectors and matrices.\n",
        )
        .expect("write lib.rs");

        // Initially missing README -> refused.
        let stale_err = check_publish_ready(&dir, "0.3.0").unwrap_err();
        assert!(
            stale_err.contains("crate READMEs are out of date"),
            "{stale_err}"
        );

        // Generating crate READMEs makes the workspace pass the release gate.
        crate::publish::crate_readmes(&dir).expect("generate readmes");
        check_publish_ready(&dir, "0.3.0").expect("healthy workspace passes publish gate");

        // Setting publish = false on a publishable crate is refused.
        std::fs::write(
            dir.join("crates/simbiguity-math/Cargo.toml"),
            "[package]\nname = \"simbiguity-math\"\npublish = false\n",
        )
        .expect("mark publishable crate publish=false");
        let meta_err = check_publish_ready(&dir, "0.3.0").unwrap_err();
        assert!(
            meta_err.contains("manifests are not ready to publish to crates.io"),
            "{meta_err}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `primary_branch` reads `audit.branchBaseRef` from `.codeyam/editor.json`
    /// and falls back to `"main"` when the file is absent, malformed, or omits
    /// a non-empty string value.
    #[test]
    fn primary_branch_reads_editor_config_or_defaults_to_main() {
        let dir = std::env::temp_dir().join(format!("xtask-primary-branch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".codeyam")).expect("scratch .codeyam");

        assert_eq!(primary_branch(&dir), "main");

        std::fs::write(
            dir.join(".codeyam/editor.json"),
            r#"{ "audit": { "branchBaseRef": "trunk" } }"#,
        )
        .expect("write custom branchBaseRef");
        assert_eq!(primary_branch(&dir), "trunk");

        std::fs::write(dir.join(".codeyam/editor.json"), "{ invalid json").expect("write invalid");
        assert_eq!(primary_branch(&dir), "main");

        std::fs::write(
            dir.join(".codeyam/editor.json"),
            r#"{ "audit": { "branchBaseRef": "   " } }"#,
        )
        .expect("write blank branchBaseRef");
        assert_eq!(primary_branch(&dir), "main");

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn init_release_fixture(dir: &std::path::Path, branch: &str, version: &str) {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir.join("crates")).expect("scratch crates");
        git(dir, &["init", "-q", "-b", branch]);
        git(dir, &["config", "user.name", "t"]);
        git(dir, &["config", "user.email", "t@t"]);
        git(dir, &["config", "tag.gpgSign", "false"]);
        std::fs::write(
            dir.join("Cargo.toml"),
            format!("[workspace.package]\nversion = \"{version}\"\n"),
        )
        .expect("write Cargo.toml");
        std::fs::write(
            dir.join("CHANGELOG.md"),
            format!("# Changelog\n\n## [{version}]\n\n- Prepared release.\n"),
        )
        .expect("write CHANGELOG.md");
        git(dir, &["add", "."]);
        git(dir, &["commit", "-q", "-m", "initial"]);
        let base_head = git_out(dir, &["rev-parse", "HEAD"]).trim().to_string();
        write_perf_next(dir, &base_head);
        git(dir, &["add", "."]);
        git(dir, &["commit", "-q", "-m", "perf snapshot"]);
    }

    /// Required acceptance test `release_refuses_on_the_primary_branch`:
    /// `release` refuses on `main` (and any configured `audit.branchBaseRef`)
    /// with a message naming the `release-<version>` PR flow, leaves HEAD and
    /// tags untouched with no commit created, while `--dry-run` remains allowed.
    #[test]
    fn release_refuses_on_the_primary_branch() {
        let dir =
            std::env::temp_dir().join(format!("xtask-release-primary-{}", std::process::id()));
        init_release_fixture(&dir, "main", "0.7.0");
        let head_before = git_out(&dir, &["rev-parse", "HEAD"]).trim().to_string();

        // Dry run remains allowed on the primary branch.
        crate::release::run(&dir, &args(&["0.7.0", "--dry-run"]))
            .expect("dry run must stay allowed on main");

        // Real release on main is refused and creates no commit or tag.
        let res = crate::release::run(&dir, &args(&["0.7.0"]));
        assert_eq!(usize::from(res.is_err()), 1);
        let err = res.unwrap_err();
        assert!(err.contains("main"), "{err}");
        assert!(err.contains("release-0.7.0"), "{err}");
        assert!(err.contains("PR"), "{err}");
        assert!(err.contains("merge"), "{err}");
        assert!(err.contains("tag"), "{err}");
        assert_eq!(
            git_out(&dir, &["rev-parse", "HEAD"]).trim(),
            head_before,
            "refused release on main must create no commit"
        );
        assert_eq!(git_out(&dir, &["tag", "--list", "v0.7.0"]).trim(), "");
        assert!(dir.join("site/status/history/next.jsonl").is_file());

        // Also honors custom audit.branchBaseRef from .codeyam/editor.json.
        git(&dir, &["checkout", "-q", "-b", "trunk"]);
        std::fs::create_dir_all(dir.join(".codeyam")).expect(".codeyam dir");
        std::fs::write(
            dir.join(".codeyam/editor.json"),
            r#"{ "audit": { "branchBaseRef": "trunk" } }"#,
        )
        .expect("write custom branchBaseRef");
        let custom_err = check_release_branch(&dir, "0.7.0").unwrap_err();
        assert!(custom_err.contains("trunk"), "{custom_err}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `release` succeeds on a dedicated `release-<version>` branch, commits
    /// the promoted performance snapshot, and creates the annotated tag.
    #[test]
    fn release_runs_on_a_release_branch() {
        let dir =
            std::env::temp_dir().join(format!("xtask-release-branch-run-{}", std::process::id()));
        init_release_fixture(&dir, "release-0.7.0", "0.7.0");
        let head_before = git_out(&dir, &["rev-parse", "HEAD"]).trim().to_string();

        check_release_branch(&dir, "0.7.0").expect("release branch is permitted");
        crate::release::run(&dir, &args(&["0.7.0"])).expect("release succeeds on release branch");

        assert_ne!(
            git_out(&dir, &["rev-parse", "HEAD"]).trim(),
            head_before,
            "release on release branch must commit promoted snapshot"
        );
        assert!(dir.join("site/status/history/v0.7.0.jsonl").is_file());
        assert!(!dir.join("site/status/history/next.jsonl").exists());
        assert_eq!(git_out(&dir, &["tag", "--list", "v0.7.0"]).trim(), "v0.7.0");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `release --dry-run` validates pending WASM budget allowances and lists
    /// them via `format_dry_run_allowances` without mutating `site/pkg-budget/`,
    /// and refuses malformed or orphan allowances before tagging.
    #[test]
    fn release_dry_run_validates_and_lists_wasm_budget_allowances() {
        let dir = std::env::temp_dir().join(format!(
            "xtask-release-dry-run-allowances-{}",
            std::process::id()
        ));
        init_release_fixture(&dir, "main", "0.7.0");

        let budget_dir = dir.join("site/pkg-budget");
        let allow_dir = budget_dir.join("allowances/simbiguity_house_wasm.simd.wasm");
        std::fs::create_dir_all(&allow_dir).unwrap();
        let bundle_file = budget_dir.join("simbiguity_house_wasm.txt");
        let base_text = "# reason: base\nsimbiguity_house_wasm.simd.wasm 358000\n";
        std::fs::write(&bundle_file, base_text).unwrap();
        let allow_a = allow_dir.join("branch-a.txt");
        let allow_b = allow_dir.join("branch-b.txt");
        std::fs::write(&allow_a, "+2000 add skylights\n").unwrap();
        std::fs::write(&allow_b, "+3000 add cabinetry\n").unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "add budget and allowances"]);
        let head = git_out(&dir, &["rev-parse", "HEAD"]).trim().to_string();
        write_perf_next(&dir, &head);
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "refresh perf snapshot"]);

        let loaded = repo_rules::wasm_budget::load_allowances(&budget_dir).unwrap();
        let summary = repo_rules::wasm_budget::format_dry_run_allowances(&loaded)
            .expect("dry run summary must be present");
        assert!(summary.contains("simbiguity_house_wasm.simd.wasm"));
        assert!(summary.contains("branch-a"));
        assert!(summary.contains("branch-b"));

        crate::release::run(&dir, &args(&["0.7.0", "--dry-run"]))
            .expect("dry run with valid allowances must succeed");
        assert_eq!(std::fs::read_to_string(&bundle_file).unwrap(), base_text);
        assert!(allow_a.is_file() && allow_b.is_file());

        // Malformed allowance makes dry-run fail before tagging.
        let bad = allow_dir.join("bad.txt");
        std::fs::write(&bad, "not-an-allowance\n").unwrap();
        let bad_err = crate::release::run(&dir, &args(&["0.7.0", "--dry-run"])).unwrap_err();
        assert!(bad_err.contains("bad.txt"), "{bad_err}");
        std::fs::remove_file(&bad).unwrap();

        // Orphan allowance targeting unknown artifact also fails dry-run.
        let orphan_dir = budget_dir.join("allowances/simbiguity_unknown_wasm.wasm");
        std::fs::create_dir_all(&orphan_dir).unwrap();
        std::fs::write(orphan_dir.join("orphan.txt"), "+500 unknown\n").unwrap();
        let orphan_err = crate::release::run(&dir, &args(&["0.7.0", "--dry-run"])).unwrap_err();
        assert!(
            orphan_err.contains("simbiguity_unknown_wasm.wasm"),
            "{orphan_err}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// On a `release-<version>` branch, `release` folds pending WASM budget
    /// allowances into `site/pkg-budget/<bundle>.txt` with `# reason:` lines,
    /// deletes the allowance files, applies the release ratchet once when a
    /// built binary has excess headroom, and commits `site/pkg-budget` with the
    /// release preparation before creating the annotated tag.
    #[test]
    fn release_folds_wasm_budget_allowances_and_commits_pkg_budget() {
        let dir = std::env::temp_dir().join(format!(
            "xtask-release-fold-allowances-{}",
            std::process::id()
        ));
        init_release_fixture(&dir, "release-0.7.0", "0.7.0");

        let budget_dir = dir.join("site/pkg-budget");
        let allow_dir = budget_dir.join("allowances/simbiguity_house_wasm.simd.wasm");
        std::fs::create_dir_all(&allow_dir).unwrap();
        let bundle_file = budget_dir.join("simbiguity_house_wasm.txt");
        std::fs::write(
            &bundle_file,
            "# reason: base\nsimbiguity_house_wasm.simd.wasm 358000\n",
        )
        .unwrap();
        let allow_a = allow_dir.join("branch-a.txt");
        let allow_b = allow_dir.join("branch-b.txt");
        std::fs::write(&allow_a, "+2000 add skylights\n").unwrap();
        std::fs::write(&allow_b, "+3000 add cabinetry\n").unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "add budget and allowances"]);
        let head = git_out(&dir, &["rev-parse", "HEAD"]).trim().to_string();
        write_perf_next(&dir, &head);
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "refresh perf snapshot"]);

        // Place an untracked built artifact (ignored by git) with excess headroom
        // (340_000 vs effective 363_000 -> tightened 347_000) to verify the release ratchet.
        std::fs::write(dir.join(".gitignore"), "site/pkg/\n").unwrap();
        git(&dir, &["add", ".gitignore"]);
        git(&dir, &["commit", "-q", "-m", "ignore site/pkg"]);
        let head_after_ignore = git_out(&dir, &["rev-parse", "HEAD"]).trim().to_string();
        write_perf_next(&dir, &head_after_ignore);
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "refresh perf snapshot 2"]);

        let pkg_dir = dir.join("site/pkg");
        std::fs::create_dir_all(&pkg_dir).unwrap();
        std::fs::write(
            pkg_dir.join("simbiguity_house_wasm.simd.wasm"),
            vec![0u8; 340_000],
        )
        .unwrap();

        crate::release::run(&dir, &args(&["0.7.0"]))
            .expect("release must fold allowances and commit");

        assert!(!allow_a.exists());
        assert!(!allow_b.exists());
        assert!(!budget_dir.join("allowances").exists());

        let updated = std::fs::read_to_string(&bundle_file).unwrap();
        assert!(
            updated.contains("# reason: add skylights (+2000 B, folded from allowance branch-a)")
        );
        assert!(
            updated.contains("# reason: add cabinetry (+3000 B, folded from allowance branch-b)")
        );
        assert!(updated.contains(
            "release ratchet tightened after folding allowances (measured 340000 bytes)"
        ));
        assert!(updated.contains("simbiguity_house_wasm.simd.wasm 347000\n"));

        // Working tree must be completely clean (site/pkg-budget changes committed) and tag created.
        assert_eq!(git_out(&dir, &["status", "--porcelain"]).trim(), "");
        let commit_subject = git_out(&dir, &["log", "-1", "--pretty=%s"]);
        assert!(
            commit_subject.contains("fold WASM budget allowances"),
            "{commit_subject}"
        );
        assert_eq!(git_out(&dir, &["tag", "--list", "v0.7.0"]).trim(), "v0.7.0");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
