use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::repo_root;

static NEXT_DIR_ID: AtomicUsize = AtomicUsize::new(0);

/// Isolated temporary workspace for invoking `scripts/check-budgets.sh` without
/// touching tracked files; automatically cleaned up on drop.
struct ScriptFixture {
    dir: PathBuf,
    budget_path: PathBuf,
    build_script: PathBuf,
}

impl ScriptFixture {
    fn new(
        tag: &str,
        bridges: &[&str],
        budget_content: &str,
        artifacts: &[(&str, usize)],
        baseline_content: Option<&str>,
    ) -> Self {
        let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("wasm-budget-{}-{}-{id}", std::process::id(), tag));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let budget_path = dir.join("pkg-budget.txt");
        fs::write(&budget_path, budget_content).unwrap();

        let has_simd = artifacts
            .iter()
            .any(|(name, _)| name.ends_with(".simd.wasm"));
        let simd_line = if has_simd {
            "simd_file=\"${stem}.simd.wasm\"\n"
        } else {
            ""
        };
        let build_script = dir.join("build-site.sh");
        fs::write(
            &build_script,
            format!(
                "#!/usr/bin/env sh\nbridges=\"{}\"\n{simd_line}",
                bridges.join(" ")
            ),
        )
        .unwrap();

        for (name, size) in artifacts {
            fs::write(dir.join(name), vec![b'x'; *size]).unwrap();
        }

        if let Some(content) = baseline_content {
            fs::write(dir.join("pkg-baseline.txt"), content).unwrap();
        }

        Self {
            dir,
            budget_path,
            build_script,
        }
    }

    fn run(&self, explicit_baseline: Option<&Path>) -> Output {
        let script = repo_root().join("scripts/check-budgets.sh");
        let mut cmd = Command::new("sh");
        cmd.current_dir(&self.dir)
            .arg(script)
            .arg(&self.budget_path)
            .arg(&self.dir)
            .arg(&self.build_script);
        if let Some(baseline) = explicit_baseline {
            cmd.arg(baseline);
        }
        cmd.output().expect("scripts/check-budgets.sh must execute")
    }
}

impl Drop for ScriptFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn combined_output(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// Required acceptance test (`ratchet_rejects_excess_headroom == 0`): verifies
/// `scripts/check-budgets.sh` rejects budgets whose headroom exceeds
/// `max(4000, measured * 0.04)` for both small (<= 100 KB) and large (> 100 KB)
/// bridges, prints the exact tightened limit `ceil_500(measured + max(2000, measured * 0.02))`,
/// allows budgets right on the threshold, and accepts every built artifact in
/// `site/pkg/` against `site/pkg-budget.txt`.
#[test]
fn ratchet_rejects_excess_headroom() {
    let mut failures = 0usize;

    // 1. Small bridge (<= 100 KB): measured = 25_000, threshold = 4_000.
    //    headroom = 4_001 (budget 29_001) must fail and suggest tightened_budget(25_000) = 27_000.
    let small_excess = ScriptFixture::new(
        "ratchet-small-excess",
        &["simbiguity-alpha-wasm"],
        "# reason: stale headroom\nsimbiguity_alpha_wasm.wasm 29001\n",
        &[("simbiguity_alpha_wasm.wasm", 25_000)],
        None,
    );
    let out = small_excess.run(None);
    let msg = combined_output(&out);
    if out.status.success() || !msg.contains("excess headroom") || !msg.contains("tighten to 27000")
    {
        failures += 1;
    }

    // 2. Small bridge right at the 4_000 B boundary must pass.
    let small_boundary = ScriptFixture::new(
        "ratchet-small-ok",
        &["simbiguity-alpha-wasm"],
        "# reason: exact 4000 B headroom\nsimbiguity_alpha_wasm.wasm 29000\n",
        &[("simbiguity_alpha_wasm.wasm", 25_000)],
        None,
    );
    if !small_boundary.run(None).status.success() {
        failures += 1;
    }

    // 3. Large bridge (> 100 KB): measured = 300_000, threshold = 12_000 (4%).
    //    headroom = 12_001 (budget 312_001) must fail and suggest tightened_budget(300_000) = 306_000.
    let large_excess = ScriptFixture::new(
        "ratchet-large-excess",
        &["simbiguity-big-wasm"],
        "# reason: stale headroom\nsimbiguity_big_wasm.wasm 312001\n",
        &[("simbiguity_big_wasm.wasm", 300_000)],
        None,
    );
    let out = large_excess.run(None);
    let msg = combined_output(&out);
    if out.status.success()
        || !msg.contains("excess headroom")
        || !msg.contains("tighten to 306000")
    {
        failures += 1;
    }

    // 4. Large bridge right at 4% headroom (12_000 B) must pass.
    let large_boundary = ScriptFixture::new(
        "ratchet-large-ok",
        &["simbiguity-big-wasm"],
        "# reason: exact 4% headroom\nsimbiguity_big_wasm.wasm 312000\n",
        &[("simbiguity_big_wasm.wasm", 300_000)],
        None,
    );
    if !large_boundary.run(None).status.success() {
        failures += 1;
    }

    // 5. All built artifacts in site/pkg/ must satisfy the ratchet against site/pkg-budget/.
    let root = repo_root();
    let entries =
        load_budget_entries(&default_budget_path(&root)).expect("load site/pkg-budget entries");
    for (artifact, budget) in entries {
        let wasm_path = root.join("site/pkg").join(&artifact);
        if wasm_path.exists() {
            let measured = fs::metadata(&wasm_path).unwrap().len();
            if check_ratchet(&artifact, measured, budget).is_err() {
                failures += 1;
            }
        }
    }

    assert_eq!(
        failures, 0,
        "ratchet_rejects_excess_headroom must record 0 failures"
    );
}

/// Required acceptance test (`release_growth_cap_enforced == 0`): verifies
/// `scripts/check-budgets.sh` enforces the 10% cumulative per-release growth
/// cap per file and on the total scalar WASM sum against `pkg-baseline.txt`,
/// honors explicit reasoned `approve` entries while rejecting unreasoned or
/// exceeded approvals, and confirms live `site/pkg-budget.txt` passes against
/// `site/pkg-baseline.txt`.
#[test]
fn release_growth_cap_enforced() {
    let mut failures = 0usize;

    // 1. Per-file budget 1 byte over +10% baseline cap must fail.
    let over_file_cap = ScriptFixture::new(
        "growth-file-over",
        &["simbiguity-alpha-wasm"],
        "# reason: grew too much\nsimbiguity_alpha_wasm.wasm 110001\n",
        &[("simbiguity_alpha_wasm.wasm", 109_000)],
        Some("simbiguity_alpha_wasm.wasm 100000\n"),
    );
    let out = over_file_cap.run(None);
    let msg = combined_output(&out);
    if out.status.success() || !msg.contains("10% release growth cap") {
        failures += 1;
    }

    // 2. Per-file budget at exact +10% cap must pass.
    let exact_file_cap = ScriptFixture::new(
        "growth-file-ok",
        &["simbiguity-alpha-wasm"],
        "# reason: exact 10%\nsimbiguity_alpha_wasm.wasm 110000\n",
        &[("simbiguity_alpha_wasm.wasm", 109_000)],
        Some("simbiguity_alpha_wasm.wasm 100000\n"),
    );
    if !exact_file_cap.run(None).status.success() {
        failures += 1;
    }

    // 3. Explicit reasoned approval lifts per-file cap up to approved ceiling
    //    while total scalar sum is still enforced (here alpha approved + beta shrunk).
    let approved_ok = ScriptFixture::new(
        "growth-approved-ok",
        &["simbiguity-alpha-wasm", "simbiguity-beta-wasm"],
        "# reason: alpha\nsimbiguity_alpha_wasm.wasm 120000\n# reason: beta\nsimbiguity_beta_wasm.wasm 90000\n",
        &[
            ("simbiguity_alpha_wasm.wasm", 119_000),
            ("simbiguity_beta_wasm.wasm", 89_000),
        ],
        Some(
            "simbiguity_alpha_wasm.wasm 100000\n\
             simbiguity_beta_wasm.wasm 100000\n\
             approve simbiguity_alpha_wasm.wasm 120000 # new solver architecture\n",
        ),
    );
    if !approved_ok.run(None).status.success() {
        failures += 1;
    }

    // 4. Total scalar sum exceeding +10% fails even when per-file growth is approved.
    let total_sum_over = ScriptFixture::new(
        "growth-total-over",
        &["simbiguity-alpha-wasm", "simbiguity-beta-wasm"],
        "# reason: alpha\nsimbiguity_alpha_wasm.wasm 125000\n# reason: beta\nsimbiguity_beta_wasm.wasm 100000\n",
        &[
            ("simbiguity_alpha_wasm.wasm", 124_000),
            ("simbiguity_beta_wasm.wasm", 99_000),
        ],
        Some(
            "simbiguity_alpha_wasm.wasm 100000\n\
             simbiguity_beta_wasm.wasm 100000\n\
             # reason: approved per-file jump only\n\
             approve simbiguity_alpha_wasm.wasm 130000\n",
        ),
    );
    let out = total_sum_over.run(None);
    let msg = combined_output(&out);
    if out.status.success() || !msg.contains("total scalar WASM budget sum") {
        failures += 1;
    }

    // 5. Unreasoned approval must be rejected.
    let no_reason = ScriptFixture::new(
        "growth-no-reason",
        &["simbiguity-alpha-wasm"],
        "# reason: alpha\nsimbiguity_alpha_wasm.wasm 120000\n",
        &[("simbiguity_alpha_wasm.wasm", 119_000)],
        Some(
            "simbiguity_alpha_wasm.wasm 100000\n\
             approve simbiguity_alpha_wasm.wasm 125000\n",
        ),
    );
    let out = no_reason.run(None);
    if out.status.success() || !combined_output(&out).contains("must include a reason") {
        failures += 1;
    }

    // 6. Live site/pkg-budget/ must pass all growth caps against site/pkg-baseline.txt.
    let root = repo_root();
    let baseline_src =
        fs::read_to_string(root.join("site/pkg-baseline.txt")).expect("read site/pkg-baseline.txt");
    let budgets =
        load_budget_entries(&default_budget_path(&root)).expect("load site/pkg-budget entries");
    let baseline = parse_release_baseline(&baseline_src).expect("parse site/pkg-baseline.txt");
    if !check_release_growth_caps(&budgets, &baseline).is_empty() {
        failures += 1;
    }

    assert_eq!(
        failures, 0,
        "release_growth_cap_enforced must record 0 failures"
    );
}

/// Verifies `tightened_budget` applies `ceil_500(measured + max(2000, measured * 0.02))`
/// across small, boundary (`100_000` / `100_001`), exact-multiple, and large
/// bridge sizes without floating-point rounding drift.
#[test]
fn tightened_budget_matches_exact_ceiling_formula() {
    assert_eq!(tightened_budget(0), 2_000);
    assert_eq!(tightened_budget(1), 2_500);
    assert_eq!(tightened_budget(24_830), 27_000);
    assert_eq!(tightened_budget(99_500), 101_500);
    assert_eq!(tightened_budget(100_000), 102_000);
    assert_eq!(tightened_budget(100_001), 102_500);
    assert_eq!(tightened_budget(300_000), 306_000);
    assert_eq!(tightened_budget(682_061), 696_000);
    assert_eq!(tightened_budget(923_757), 942_500);
}

/// Verifies `has_excess_headroom` and `check_ratchet` distinguish under-budget,
/// exact-threshold, excess-headroom, and over-budget artifacts accurately.
#[test]
fn ratchet_checks_boundaries_and_regressions() {
    // At or over budget: never excess headroom, regression fails check_ratchet.
    assert!(!has_excess_headroom(50_000, 50_000));
    assert!(!has_excess_headroom(50_001, 50_000));
    let over_err = check_ratchet("a.wasm", 50_001, 50_000).unwrap_err();
    assert!(over_err.contains("exceeds budget"));

    // Small bridge: max(4000, 0.04 * measured) = 4000.
    assert!(!has_excess_headroom(50_000, 54_000));
    assert!(check_ratchet("a.wasm", 50_000, 54_000).is_ok());
    assert!(has_excess_headroom(50_000, 54_001));
    let small_err = check_ratchet("a.wasm", 50_000, 54_001).unwrap_err();
    assert!(small_err.contains("excess headroom") && small_err.contains("tighten to 52000"));

    // Crossover at 100_000 / 100_001: exact integer threshold without FP error.
    assert!(!has_excess_headroom(100_000, 104_000));
    assert!(has_excess_headroom(100_000, 104_001));
    assert!(!has_excess_headroom(100_001, 104_001));
    assert!(has_excess_headroom(100_001, 104_002));

    // Large bridge: measured = 200_000 -> 4% = 8_000.
    assert!(!has_excess_headroom(200_000, 208_000));
    assert!(has_excess_headroom(200_000, 208_001));
    let large_err = check_ratchet("big.wasm", 200_000, 208_001).unwrap_err();
    assert!(large_err.contains("tighten to 204000"));
}

/// Verifies `is_scalar_wasm` and `sum_scalar_bytes` include `.wasm` bridges
/// and exclude `.simd.wasm` and non-WASM entries.
#[test]
fn scalar_classification_and_summing_exclude_simd() {
    assert!(is_scalar_wasm("simbiguity_render_wasm.wasm"));
    assert!(!is_scalar_wasm("simbiguity_render_wasm.simd.wasm"));
    assert!(!is_scalar_wasm("simbiguity_render_wasm.js"));
    assert!(!is_scalar_wasm(""));

    let entries = [
        ("a.wasm", 10_000u64),
        ("a.simd.wasm", 9_900),
        ("b.wasm", 25_000),
        ("b.simd.wasm", 24_500),
        ("notes.txt", 999),
    ];
    assert_eq!(sum_scalar_bytes(entries), 35_000);
    assert_eq!(sum_scalar_bytes(std::iter::empty()), 0);
}

/// Verifies `is_reason_comment`, `parse_approval_entry`, and
/// `parse_baseline_entry` accept valid formats and reject malformed or
/// unreasoned entries.
#[test]
fn baseline_line_helpers_validate_syntax_and_reasons() {
    assert!(is_reason_comment("# reason: architectural expansion"));
    assert!(is_reason_comment("#   reason:   ok"));
    assert!(!is_reason_comment("# reason:   "));
    assert!(!is_reason_comment("# regular comment"));
    assert!(!is_reason_comment("reason: missing hash"));

    assert_eq!(
        parse_approval_entry(
            &["approve", "a.wasm", "120000"],
            "approve a.wasm 120000",
            true
        ),
        Ok(("a.wasm".to_string(), 120_000))
    );
    assert!(
        parse_approval_entry(&["approve", "a.wasm"], "approve a.wasm", true)
            .unwrap_err()
            .contains("Malformed approval")
    );
    assert!(
        parse_approval_entry(&["approve", "a.wasm", "12KB"], "approve a.wasm 12KB", true)
            .unwrap_err()
            .contains("Non-numeric approval cap")
    );
    assert!(parse_approval_entry(
        &["approve", "a.wasm", "120000"],
        "approve a.wasm 120000",
        false
    )
    .unwrap_err()
    .contains("must include a reason"));

    assert_eq!(
        parse_baseline_entry(&["a.wasm", "100000"], "a.wasm 100000"),
        Ok(("a.wasm".to_string(), 100_000))
    );
    assert!(parse_baseline_entry(&["a.wasm"], "a.wasm")
        .unwrap_err()
        .contains("Malformed baseline"));
    assert!(parse_baseline_entry(&["a.wasm", "abc"], "a.wasm abc")
        .unwrap_err()
        .contains("Non-numeric baseline"));
}

/// Verifies `parse_release_baseline` handles comments, blank lines, preceding
/// `# reason:` comments, inline `# ...` reasons, and rejects blank-line gaps
/// or empty baseline files.
#[test]
fn parse_release_baseline_handles_approvals_and_rejects_errors() {
    let valid = "\
# v0.2.0 baseline
a.wasm 100000
a.simd.wasm 99000

# reason: new solver pass
approve a.wasm 125000
approve total_scalar 250000 # planned expansion
";
    let parsed = parse_release_baseline(valid).expect("valid baseline should parse");
    assert_eq!(parsed.baselines.get("a.wasm"), Some(&100_000));
    assert_eq!(parsed.baselines.get("a.simd.wasm"), Some(&99_000));
    assert_eq!(parsed.approvals.get("a.wasm"), Some(&125_000));
    assert_eq!(parsed.approvals.get(TOTAL_SCALAR_TARGET), Some(&250_000));

    // Blank line clears pending # reason:.
    let blank_gap = "a.wasm 100000\n# reason: separated\n\napprove a.wasm 125000\n";
    assert!(parse_release_baseline(blank_gap)
        .unwrap_err()
        .contains("must include a reason"));

    // Non-reason comment clears pending # reason:.
    let other_comment = "a.wasm 100000\n# reason: old\n# note\napprove a.wasm 125000\n";
    assert!(parse_release_baseline(other_comment)
        .unwrap_err()
        .contains("must include a reason"));

    // Empty or comment-only file fails.
    assert!(parse_release_baseline("# comments only\n\n")
        .unwrap_err()
        .contains("No baseline entries"));
}

/// Verifies `parse_budget_entries` parses standard budget lines and rejects
/// malformed, non-numeric, or empty budget files.
#[test]
fn parse_budget_entries_parses_and_rejects_invalid_lines() {
    let valid = "# reason: test\na.wasm 100000\n\nb.simd.wasm 95000\n";
    assert_eq!(
        parse_budget_entries(valid),
        Ok(vec![
            ("a.wasm".to_string(), 100_000),
            ("b.simd.wasm".to_string(), 95_000),
        ])
    );
    assert!(parse_budget_entries("# empty\n").is_err());
    assert!(parse_budget_entries("a.wasm 100 extra\n")
        .unwrap_err()
        .contains("Malformed"));
    assert!(parse_budget_entries("a.wasm 100KB\n")
        .unwrap_err()
        .contains("Non-numeric"));
}

/// Verifies `check_release_cap` and `check_release_growth_caps` enforce exact
/// integer 10% caps, honor per-artifact and `total_scalar` approvals, exclude
/// SIMD from the scalar sum, and include newly-added scalar bridges in the sum.
#[test]
fn check_release_growth_caps_covers_exact_math_approvals_and_scalar_sum() {
    // Non-multiple-of-10 baseline: 24_830 * 1.1 = 27_313.0 exact.
    assert!(check_release_cap("c.wasm budget", 27_313, 24_830, None, "approved").is_none());
    assert!(check_release_cap("c.wasm budget", 27_314, 24_830, None, "approved").is_some());

    // Approval overrides default 10% cap, and exceeding approval fails.
    assert!(check_release_cap("c.wasm budget", 30_000, 24_830, Some(30_000), "approved").is_none());
    let over_approved = check_release_cap(
        "c.wasm budget",
        30_001,
        24_830,
        Some(30_000),
        "approved release cap",
    )
    .unwrap();
    assert!(over_approved.contains("exceeds approved release cap"));

    // SIMD growth does not trigger total_scalar cap when SIMD itself is approved.
    let baseline = parse_release_baseline(
        "a.wasm 100000\n\
         a.simd.wasm 100000\n\
         approve a.simd.wasm 150000 # simd unrolling\n",
    )
    .unwrap();
    let budgets = vec![
        ("a.wasm".to_string(), 105_000),
        ("a.simd.wasm".to_string(), 140_000),
    ];
    assert!(check_release_growth_caps(&budgets, &baseline).is_empty());

    // A brand-new scalar bridge absent from baseline still counts toward total_scalar sum.
    let with_new_bridge = vec![
        ("a.wasm".to_string(), 100_000),
        ("a.simd.wasm".to_string(), 100_000),
        ("new.wasm".to_string(), 10_001),
    ];
    let violations = check_release_growth_caps(&with_new_bridge, &baseline);
    assert_eq!(violations.len(), 1);
    assert!(violations[0].contains("total scalar WASM budget sum"));

    // Explicit total_scalar approval lifts the sum cap up to the approved ceiling.
    let approved_sum_baseline = parse_release_baseline(
        "a.wasm 100000\n\
         a.simd.wasm 100000\n\
         approve total_scalar 115000 # added new bridge\n",
    )
    .unwrap();
    assert!(check_release_growth_caps(&with_new_bridge, &approved_sum_baseline).is_empty());
}

/// Verifies `scripts/check-budgets.sh` baseline path resolution, explicit 4th
/// argument errors, multi-pass reporting (ratchet + growth cap together), and
/// Pass-1 fast-fail behavior on over-budget regressions.
#[test]
fn check_budgets_script_handles_baseline_cli_and_pass_ordering() {
    // Explicit missing 4th arg fails cleanly.
    let fixture = ScriptFixture::new(
        "explicit-missing-baseline",
        &["simbiguity-alpha-wasm"],
        "# reason: ok\nsimbiguity_alpha_wasm.wasm 100000\n",
        &[("simbiguity_alpha_wasm.wasm", 99_000)],
        None,
    );
    let missing = fixture.dir.join("does-not-exist.txt");
    let out = fixture.run(Some(&missing));
    assert!(!out.status.success());
    assert!(combined_output(&out).contains("is missing"));

    // Explicit 4th arg outside budget dir is honored.
    let custom_baseline = fixture.dir.join("custom-baseline.txt");
    fs::write(&custom_baseline, "simbiguity_alpha_wasm.wasm 80000\n").unwrap();
    let out = fixture.run(Some(&custom_baseline));
    assert!(!out.status.success());
    assert!(combined_output(&out).contains("10% release growth cap"));

    // Both ratchet (Pass 2) and growth cap (Pass 3) violations are reported together.
    let both = ScriptFixture::new(
        "both-pass2-and-pass3",
        &["simbiguity-alpha-wasm"],
        "# reason: bloated and loose\nsimbiguity_alpha_wasm.wasm 120000\n",
        &[("simbiguity_alpha_wasm.wasm", 100_000)],
        Some("simbiguity_alpha_wasm.wasm 100000\n"),
    );
    let out = both.run(None);
    let msg = combined_output(&out);
    assert!(!out.status.success());
    assert!(
        msg.contains("excess headroom") && msg.contains("10% release growth cap"),
        "expected both ratchet and growth-cap errors, got: {msg}"
    );

    // Pass 1 over-budget exits immediately without reporting ratchet noise for other files.
    let pass1_first = ScriptFixture::new(
        "pass1-short-circuit",
        &["simbiguity-alpha-wasm", "simbiguity-beta-wasm"],
        "# reason: a\nsimbiguity_alpha_wasm.wasm 50000\n# reason: b\nsimbiguity_beta_wasm.wasm 50000\n",
        &[
            ("simbiguity_alpha_wasm.wasm", 50_001),
            ("simbiguity_beta_wasm.wasm", 1),
        ],
        Some("simbiguity_alpha_wasm.wasm 10000\nsimbiguity_beta_wasm.wasm 10000\n"),
    );
    let out = pass1_first.run(None);
    let msg = combined_output(&out);
    assert!(!out.status.success());
    assert!(msg.contains("exceeds budget"));
    assert!(
        !msg.contains("excess headroom") && !msg.contains("release growth cap"),
        "Pass 1 failure should exit before Pass 2/3, got: {msg}"
    );
}

/// Verifies `site/pkg-baseline.txt` covers all 60 bridges listed in
/// `site/pkg-budget.txt` (30 scalar + 30 SIMD) with the exact recorded
/// baseline totals (`7,601,690 B` scalar, `15,131,194 B` combined, including
/// `simbiguity-wind-wasm`, `simbiguity-optics-wasm`, and `simbiguity-sky-wasm`).
#[test]
fn live_pkg_baseline_matches_all_budgeted_bridges_and_v0_2_0_totals() {
    let root = repo_root();
    let baseline_src =
        fs::read_to_string(root.join("site/pkg-baseline.txt")).expect("read site/pkg-baseline.txt");

    let budgets =
        load_budget_entries(&default_budget_path(&root)).expect("load site/pkg-budget entries");
    let baseline = parse_release_baseline(&baseline_src).expect("parse site/pkg-baseline.txt");

    assert_eq!(baseline.baselines.len(), 60);
    assert!(
        budgets.len() >= baseline.baselines.len(),
        "site/pkg-budget.txt must budget at least every v0.2.0 baseline bridge"
    );
    for artifact in baseline.baselines.keys() {
        assert!(
            budgets.iter().any(|(name, _)| name == artifact),
            "site/pkg-budget.txt is missing v0.2.0 baseline bridge {artifact}"
        );
    }

    let scalar_sum = sum_scalar_bytes(baseline.baselines.iter().map(|(k, v)| (k.as_str(), *v)));
    let total_sum: u64 = baseline.baselines.values().sum();
    assert_eq!(scalar_sum, 7_601_690);
    assert_eq!(total_sum, 15_131_194);
    assert!(
        check_release_growth_caps(&budgets, &baseline).is_empty(),
        "live site/pkg-budget.txt must pass growth caps against site/pkg-baseline.txt"
    );
}

/// `split_budget_file`, `default_budget_path`, `load_budget_source`,
/// `load_budget_entries`, and `migrate_budget_file` split legacy
/// `site/pkg-budget.txt` into per-bundle `site/pkg-budget/<bundle>.txt` files
/// preserving reason comments, load from either directory or single file, and
/// reject empty directories or malformed lines without removing legacy files.
#[test]
fn per_bundle_budget_files_split_load_and_migrate() {
    let root = std::env::temp_dir().join(format!("repo-rules-budget-files-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("site")).unwrap();

    // Without site/pkg-budget/, default_budget_path falls back to site/pkg-budget.txt.
    assert_eq!(default_budget_path(&root), root.join("site/pkg-budget.txt"));
    assert!(load_budget_source(&root.join("site/missing.txt")).is_err());
    assert!(load_budget_entries(&root.join("site/missing.txt")).is_err());

    let legacy = "\
# reason: alpha baseline
simbiguity_alpha_wasm.wasm 50000
simbiguity_alpha_wasm.simd.wasm 49000

# reason: beta baseline
simbiguity_beta_wasm.wasm 80000
";
    let split = split_budget_file(legacy).expect("split succeeds");
    assert_eq!(split.len(), 2);
    assert_eq!(split[0].0, "simbiguity_alpha_wasm");
    assert!(split[0].1.contains("# reason: alpha baseline"));
    assert!(split[0].1.contains("simbiguity_alpha_wasm.simd.wasm 49000"));
    assert_eq!(split[1].0, "simbiguity_beta_wasm");

    assert!(split_budget_file("# only comments\n").is_err());
    assert!(split_budget_file("bad_line\n").is_err());

    // Migrate writes per-bundle files and removes legacy site/pkg-budget.txt.
    fs::write(root.join("site/pkg-budget.txt"), legacy).unwrap();
    assert_eq!(
        load_budget_entries(&root.join("site/pkg-budget.txt"))
            .unwrap()
            .len(),
        3
    );
    assert_eq!(migrate_budget_file(&root).unwrap(), 2);
    assert!(!root.join("site/pkg-budget.txt").exists());
    assert_eq!(default_budget_path(&root), root.join("site/pkg-budget"));

    let combined = load_budget_source(&default_budget_path(&root)).unwrap();
    assert!(combined.contains("simbiguity_alpha_wasm.wasm 50000"));
    assert!(combined.contains("simbiguity_beta_wasm.wasm 80000"));
    let entries = load_budget_entries(&default_budget_path(&root)).unwrap();
    assert_eq!(entries.len(), 3);

    // Second migrate is a no-op returning 0.
    assert_eq!(migrate_budget_file(&root).unwrap(), 0);

    // Empty budget directory errors cleanly.
    let empty_dir = root.join("empty-budget");
    fs::create_dir_all(&empty_dir).unwrap();
    assert!(load_budget_source(&empty_dir)
        .unwrap_err()
        .contains("No budget files"));
    assert!(load_budget_entries(&empty_dir)
        .unwrap_err()
        .contains("No budget files"));

    // Malformed legacy file fails migrate_budget_file without deleting it.
    let bad_root = root.join("bad-migrate");
    fs::create_dir_all(bad_root.join("site")).unwrap();
    fs::write(bad_root.join("site/pkg-budget.txt"), "malformed\n").unwrap();
    assert!(migrate_budget_file(&bad_root).is_err());
    assert!(bad_root.join("site/pkg-budget.txt").is_file());

    let _ = fs::remove_dir_all(&root);
}

/// Required acceptance test (`allowances_sum_into_the_effective_budget == 2`):
/// two per-feature allowance files under
/// `site/pkg-budget/allowances/<wasm>/<slug>.txt` both count toward the
/// artifact's effective budget across `load_allowances`, `allowance_sum`,
/// `apply_allowances_to_entries`, `apply_allowances_to_source`,
/// `load_budget_entries`, `load_budget_source`, `format_dry_run_allowances`,
/// and effective-budget `check_ratchet`.
#[test]
fn allowances_sum_into_the_effective_budget() {
    let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "repo-rules-allowances-sum-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);

    let budget_dir = root.join("site/pkg-budget");
    let house_allow_dir = budget_dir.join("allowances/simbiguity_house_wasm.simd.wasm");
    fs::create_dir_all(&house_allow_dir).unwrap();

    fs::write(
        budget_dir.join("simbiguity_house_wasm.txt"),
        "# reason: scalar base\nsimbiguity_house_wasm.wasm 344000\n# reason: simd base\nsimbiguity_house_wasm.simd.wasm 358000\n",
    )
    .unwrap();
    fs::write(
        house_allow_dir.join("branch-a.txt"),
        "# branch A growth\n+2000 add cabinet prop generator\n",
    )
    .unwrap();
    fs::write(
        house_allow_dir.join("branch-b.txt"),
        "+3000 add skylight probe bounce\n",
    )
    .unwrap();

    let loaded = load_allowances(&budget_dir).expect("valid allowances must load");
    let house_allowances = loaded
        .get("simbiguity_house_wasm.simd.wasm")
        .expect("house SIMD allowances must exist");
    let counted_allowances = house_allowances.len();
    assert_eq!(counted_allowances, 2);
    assert_eq!(allowance_sum(house_allowances), 5_000);

    let base_entries = vec![
        ("simbiguity_house_wasm.wasm".to_string(), 344_000),
        ("simbiguity_house_wasm.simd.wasm".to_string(), 358_000),
    ];
    let effective_entries =
        apply_allowances_to_entries(base_entries, &loaded).expect("entries with allowances");
    assert_eq!(
        effective_entries,
        vec![
            ("simbiguity_house_wasm.wasm".to_string(), 344_000),
            ("simbiguity_house_wasm.simd.wasm".to_string(), 363_000),
        ]
    );

    let from_dir =
        load_budget_entries(&budget_dir).expect("load_budget_entries applies allowances");
    assert_eq!(
        from_dir,
        vec![
            ("simbiguity_house_wasm.wasm".to_string(), 344_000),
            ("simbiguity_house_wasm.simd.wasm".to_string(), 363_000),
        ]
    );

    let combined_src =
        load_budget_source(&budget_dir).expect("load_budget_source applies allowances");
    assert!(combined_src.contains("simbiguity_house_wasm.simd.wasm 363000"));
    assert!(combined_src.contains("# reason: allowance (branch-a): +2000 B"));
    assert!(combined_src.contains("# reason: allowance (branch-b): +3000 B"));

    // Binary at base + 5000 fails base budget alone, but passes effective budget.
    assert!(check_ratchet("simbiguity_house_wasm.simd.wasm", 363_000, 358_000).is_err());
    assert!(check_ratchet("simbiguity_house_wasm.simd.wasm", 363_000, 363_000).is_ok());

    // Ratchet against effective budget catches excess headroom (>4% over measured).
    let ratchet_err =
        check_ratchet("simbiguity_house_wasm.simd.wasm", 340_000, 363_000).unwrap_err();
    assert!(ratchet_err.contains("excess headroom"));

    // Dry-run summary lists both allowances; empty map returns None.
    assert_eq!(format_dry_run_allowances(&BTreeMap::new()), None);
    let dry_run = format_dry_run_allowances(&loaded).expect("non-empty dry-run summary");
    assert!(dry_run.contains("2 WASM budget allowance(s)"));
    assert!(dry_run.contains("branch-a"));
    assert!(dry_run.contains("branch-b"));

    let _ = fs::remove_dir_all(&root);
}

/// `parse_allowance_line`, `load_allowances`, `apply_allowances_to_entries`,
/// and `apply_allowances_to_source` reject malformed allowance syntax,
/// non-directory allowance stores, and orphan artifact allowances while always
/// naming the offending file path.
#[test]
fn parse_and_apply_allowances_reject_malformed_and_orphan_inputs() {
    let sample = Path::new("site/pkg-budget/allowances/foo.wasm/bad.txt");

    assert_eq!(
        parse_allowance_line("# header\n\n  +1234   add widget  \n", sample),
        Ok((1_234, "add widget".to_string()))
    );

    for (case, content) in [
        ("empty", ""),
        ("comments-only", "# only comments\n   \n"),
        ("two-lines", "+100 first\n+200 second\n"),
        ("missing-plus", "100 missing sign\n"),
        ("negative", "-100 negative delta\n"),
        ("non-numeric", "+12kb units not allowed\n"),
        ("overflow", "+999999999999999999999999999999 overflow\n"),
        ("missing-reason", "+500\n"),
        ("blank-reason", "+500    \n"),
    ] {
        let err = parse_allowance_line(content, sample)
            .expect_err(&format!("case '{case}' must be rejected"));
        assert!(
            err.contains("site/pkg-budget/allowances/foo.wasm/bad.txt"),
            "case '{case}' error must name path: {err}"
        );
    }

    let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "repo-rules-allowances-err-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();

    // Missing allowances directory yields empty map.
    assert!(load_allowances(&root).unwrap().is_empty());

    // Non-directory allowances path is rejected.
    fs::write(root.join("allowances"), "not a dir").unwrap();
    assert!(load_allowances(&root)
        .unwrap_err()
        .contains("is not a directory"));
    fs::remove_file(root.join("allowances")).unwrap();

    // Orphan allowance targeting unknown artifact is rejected by both entry and source appliers.
    let orphan_dir = root.join("allowances/simbiguity_missing_wasm.wasm");
    fs::create_dir_all(&orphan_dir).unwrap();
    let orphan_file = orphan_dir.join("feat.txt");
    fs::write(&orphan_file, "+1500 orphan feature\n").unwrap();
    let loaded = load_allowances(&root).expect("syntactically valid orphan loads");

    let entry_err = apply_allowances_to_entries(
        vec![("simbiguity_house_wasm.wasm".to_string(), 344_000)],
        &loaded,
    )
    .unwrap_err();
    assert!(entry_err.contains("simbiguity_missing_wasm.wasm"));
    assert!(entry_err.contains(&orphan_file.display().to_string()));

    let src_err = apply_allowances_to_source(
        "# reason: base\nsimbiguity_house_wasm.wasm 344000\n",
        &loaded,
    )
    .unwrap_err();
    assert!(src_err.contains("simbiguity_missing_wasm.wasm"));
    assert!(src_err.contains(&orphan_file.display().to_string()));

    let _ = fs::remove_dir_all(&root);
}

/// `fold_allowances` rewrites per-bundle files with `# reason:` lines, deletes
/// folded allowance files and empty directories, applies the downward ratchet
/// once when the built artifact has excess headroom, and leaves disk state
/// untouched if folding fails on an over-budget binary or orphan allowance.
#[test]
fn fold_allowances_rewrites_ratchets_and_preserves_disk_on_failure() {
    let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "repo-rules-fold-allowances-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);

    // No site/pkg-budget directory -> no-op.
    assert!(fold_allowances(&root).unwrap().is_empty());

    let budget_dir = root.join("site/pkg-budget");
    let pkg_dir = root.join("site/pkg");
    let allow_dir = budget_dir.join("allowances/simbiguity_alpha_wasm.wasm");
    fs::create_dir_all(&allow_dir).unwrap();
    fs::create_dir_all(&pkg_dir).unwrap();

    let bundle_path = budget_dir.join("simbiguity_alpha_wasm.txt");
    let original_bundle = "# reason: base\nsimbiguity_alpha_wasm.wasm 50000\n";
    fs::write(&bundle_path, original_bundle).unwrap();
    let a_path = allow_dir.join("feat-a.txt");
    let b_path = allow_dir.join("feat-b.txt");
    fs::write(&a_path, "+2000 feature A\n").unwrap();
    fs::write(&b_path, "+3000 feature B\n").unwrap();

    // Failure path 1: built binary exceeds effective budget (55_001 > 55_000).
    // Post-condition: neither bundle file nor allowance files are modified or deleted.
    fs::write(
        pkg_dir.join("simbiguity_alpha_wasm.wasm"),
        vec![0u8; 55_001],
    )
    .unwrap();
    let over_err = fold_allowances(&root).unwrap_err();
    assert!(over_err.contains("exceeds budget"), "{over_err}");
    assert!(over_err.contains("feat-a.txt"), "{over_err}");
    assert!(over_err.contains("feat-b.txt"), "{over_err}");
    assert_eq!(fs::read_to_string(&bundle_path).unwrap(), original_bundle);
    assert!(a_path.is_file() && b_path.is_file());

    // Failure path 2: orphan allowance for unknown artifact.
    // Post-condition: existing valid bundle and allowance files stay intact.
    fs::write(
        pkg_dir.join("simbiguity_alpha_wasm.wasm"),
        vec![0u8; 40_000],
    )
    .unwrap();
    let orphan_dir = budget_dir.join("allowances/simbiguity_ghost_wasm.wasm");
    fs::create_dir_all(&orphan_dir).unwrap();
    let orphan_path = orphan_dir.join("ghost.txt");
    fs::write(&orphan_path, "+500 ghost\n").unwrap();
    let orphan_err = fold_allowances(&root).unwrap_err();
    assert!(orphan_err.contains("simbiguity_ghost_wasm.wasm"));
    assert_eq!(fs::read_to_string(&bundle_path).unwrap(), original_bundle);
    assert!(a_path.is_file() && b_path.is_file() && orphan_path.is_file());
    fs::remove_dir_all(&orphan_dir).unwrap();

    // Success path with excess headroom (measured 40_000 vs effective 55_000 -> tightened 42_000).
    let folded = fold_allowances(&root).expect("fold succeeds and ratchets");
    assert_eq!(folded.len(), 1);
    assert_eq!(folded[0].artifact, "simbiguity_alpha_wasm.wasm");
    assert_eq!(folded[0].base_budget, 50_000);
    assert_eq!(folded[0].effective_budget, 55_000);
    assert_eq!(folded[0].final_budget, 42_000);
    assert_eq!(folded[0].allowances.len(), 2);

    let updated = fs::read_to_string(&bundle_path).unwrap();
    assert!(updated.contains("# reason: feature A (+2000 B, folded from allowance feat-a)"));
    assert!(updated.contains("# reason: feature B (+3000 B, folded from allowance feat-b)"));
    assert!(updated.contains(
        "# reason: release ratchet tightened after folding allowances (measured 40000 bytes)"
    ));
    assert!(updated.contains("simbiguity_alpha_wasm.wasm 42000\n"));
    assert!(!a_path.exists());
    assert!(!b_path.exists());
    assert!(!budget_dir.join("allowances").exists());

    // Second fold is a no-op returning empty.
    assert!(fold_allowances(&root).unwrap().is_empty());

    let _ = fs::remove_dir_all(&root);
}

/// `extract_recorded_measured_bytes` and `count_live_binary_checks_in_fn`
/// accurately parse `# reason:` comment trails and detect live binary checks
/// inside Rust test bodies while ignoring comments.
#[test]
fn history_and_live_binary_audit_helpers_cover_edge_cases() {
    let trail = "\
# reason: compact sort (measured 364063 bytes)
# reason: short unit (measured 12345 B)
simbiguity_house_wasm.wasm 370000
";
    assert_eq!(
        extract_recorded_measured_bytes(trail, "compact sort"),
        Ok(364_063)
    );
    assert_eq!(
        extract_recorded_measured_bytes(trail, "short unit"),
        Ok(12_345)
    );
    assert!(extract_recorded_measured_bytes(trail, "missing needle").is_err());
    assert!(extract_recorded_measured_bytes(trail, "simbiguity_house_wasm.wasm").is_err());

    let sample_src = r#"
fn clean_test() {
    // site/pkg and fs::metadata in comments do not count
    let budget = root.join("site/pkg-budget/simbiguity_house_wasm.txt");
    assert!(!budget.as_os_str().is_empty());
}

fn leaky_test() {
    let p = root.join("site/pkg/foo.wasm");
    let _ = fs::metadata(&p);
    let _ = read_actual_wasm_bytes(&p);
}
"#;
    assert_eq!(count_live_binary_checks_in_fn(sample_src, "clean_test"), 0);
    assert_eq!(count_live_binary_checks_in_fn(sample_src, "leaky_test"), 3);
    assert_eq!(
        count_live_binary_checks_in_fn(sample_src, "nonexistent_fn"),
        usize::MAX
    );
}
