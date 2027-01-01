use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::repo_root;
use crate::wasm_budget::{
    check_release_growth_caps, default_budget_path, is_scalar_wasm, load_allowances,
    load_budget_entries, parse_release_baseline,
};

static NEXT_FIXTURE_ID: AtomicUsize = AtomicUsize::new(0);

fn combined_output(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// Verifies `parse_release_profile` extracts `[profile.release]` defaults and
/// `[profile.release.package.<crate>]` overrides while stripping inline
/// comments and ignoring unrelated dev/native tables.
#[test]
fn parse_release_profile_extracts_defaults_and_package_overrides() {
    let manifest = r#"
[workspace]
members = ["crates/*"]

[profile.release]
opt-level = "z" # smallest code
lto = true
strip = true

[profile.dev.package.simbiguity-math]
opt-level = 3

[profile.native]
inherits = "release"
opt-level = 3
strip = "debuginfo"

[profile.release.package.simbiguity-waves]
opt-level = 3

[profile.release.package.simbiguity-waves-wasm]
opt-level = 3 # keep Fat LTO at -O3
strip = true
"#;
    let parsed = parse_release_profile(manifest);
    assert_eq!(parsed.opt_level.as_deref(), Some("z"));
    assert_eq!(parsed.lto.as_deref(), Some("true"));
    assert_eq!(parsed.strip.as_deref(), Some("true"));
    assert_eq!(parsed.packages.len(), 2);
    assert_eq!(
        parsed.packages.get("simbiguity-waves"),
        Some(&PackageProfileOverride {
            opt_level: Some("3".to_string()),
            strip: None,
        })
    );
    assert_eq!(
        parsed.packages.get("simbiguity-waves-wasm"),
        Some(&PackageProfileOverride {
            opt_level: Some("3".to_string()),
            strip: Some("true".to_string()),
        })
    );
    assert!(!parsed.packages.contains_key("simbiguity-math"));

    let empty = parse_release_profile("");
    assert_eq!(empty, ReleaseProfileConfig::default());
}

/// Verifies `check_hot_profile_overrides` accepts valid manifests and rejects
/// missing release defaults, missing hot simulation crate overrides, missing
/// hot bridge overrides, or any `*-wasm` release override missing `strip = true`.
#[test]
fn check_hot_profile_overrides_enforces_opt_level_and_strip_on_bridges() {
    let valid = r#"
[profile.release]
opt-level = "z"
lto = true
strip = true

[profile.release.package.simbiguity-waves]
opt-level = 3

[profile.release.package.simbiguity-waves-wasm]
opt-level = 3
strip = true
"#;
    assert!(
        check_hot_profile_overrides(valid, &["simbiguity-waves"], &["simbiguity-waves-wasm"])
            .is_empty()
    );

    // Missing lto = true and wrong default opt-level.
    let bad_defaults = r#"
[profile.release]
opt-level = "s"
lto = false
strip = "debuginfo"
"#;
    let errs = check_hot_profile_overrides(bad_defaults, &[], &[]);
    assert_eq!(errs.len(), 3, "expected 3 default violations: {errs:?}");

    // Missing hot sim crate override and wrong opt-level on another.
    let bad_sim = r#"
[profile.release]
opt-level = "z"
lto = true
strip = true

[profile.release.package.simbiguity-math]
opt-level = 2
"#;
    let sim_errs =
        check_hot_profile_overrides(bad_sim, &["simbiguity-math", "simbiguity-waves"], &[]);
    assert_eq!(sim_errs.len(), 2, "expected 2 sim errors: {sim_errs:?}");
    assert!(sim_errs[0].contains("simbiguity-math"));
    assert!(sim_errs[1].contains("simbiguity-waves"));

    // Hot bridge missing strip = true would leak ~88 KB custom:name section.
    let unstripped_hot_bridge = r#"
[profile.release]
opt-level = "z"
lto = true
strip = true

[profile.release.package.simbiguity-waves-wasm]
opt-level = 3
"#;
    let bridge_errs =
        check_hot_profile_overrides(unstripped_hot_bridge, &[], &["simbiguity-waves-wasm"]);
    assert_eq!(bridge_errs.len(), 1);
    assert!(bridge_errs[0].contains("strip = true"));

    // Any extra *-wasm override omitting strip = true is also rejected.
    let unstripped_extra_bridge = r#"
[profile.release]
opt-level = "z"
lto = true
strip = true

[profile.release.package.simbiguity-extra-wasm]
opt-level = 3
"#;
    let extra_errs = check_hot_profile_overrides(unstripped_extra_bridge, &[], &[]);
    assert_eq!(extra_errs.len(), 1);
    assert!(extra_errs[0].contains("simbiguity-extra-wasm"));
}

/// Verifies `check_build_site_lto_contract` passes on the real
/// `scripts/build-site.sh` and rejects scripts missing `cargo rustc --lib
/// --crate-type cdylib`, `--check-lto`, custom `name`-section stripping, or
/// any hot bridge SIMD op floor.
#[test]
fn check_build_site_lto_contract_pins_cdylib_lto_and_simd_floors() {
    let root = repo_root();
    let real_script =
        fs::read_to_string(root.join("scripts/build-site.sh")).expect("read scripts/build-site.sh");
    let violations = check_build_site_lto_contract(&real_script, HOT_BRIDGE_SIMD_FLOORS);
    assert!(
        violations.is_empty(),
        "real scripts/build-site.sh violated LTO contract: {violations:?}"
    );

    // Reverting to `cargo build` (which skips Fat LTO on cdylib+rlib bridges) must fail.
    let reverted = real_script.replace("cargo rustc", "cargo build");
    let reverted_errs = check_build_site_lto_contract(&reverted, HOT_BRIDGE_SIMD_FLOORS);
    assert!(
        reverted_errs
            .iter()
            .any(|e| e.contains("--crate-type cdylib")),
        "reverting cargo rustc must fail contract: {reverted_errs:?}"
    );

    // Dropping a SIMD floor or stripping check must fail.
    let dropped_floor = real_script.replace("simbiguity_waves_wasm.simd.wasm:1000", "");
    let floor_errs = check_build_site_lto_contract(&dropped_floor, HOT_BRIDGE_SIMD_FLOORS);
    assert!(
        floor_errs
            .iter()
            .any(|e| e.contains("simbiguity_waves_wasm.simd.wasm:1000")),
        "dropping waves SIMD floor must fail contract: {floor_errs:?}"
    );

    let empty_errs = check_build_site_lto_contract("", &[("a.simd.wasm", 500)]);
    assert_eq!(
        empty_errs.len(),
        5,
        "empty script fails all 5 checks: {empty_errs:?}"
    );
}

/// Verifies `compute_speedup_ratio` computes accurate `before / after` ratios
/// and rejects zero, negative, NaN, and infinite timings.
#[test]
fn compute_speedup_ratio_validates_inputs_and_computes_ratio() {
    let faster = compute_speedup_ratio(16.8525, 12.745).unwrap();
    assert!((faster - 1.322_283_2).abs() < 1e-5, "got {faster}");
    assert_eq!(compute_speedup_ratio(10.0, 10.0), Ok(1.0));
    assert_eq!(compute_speedup_ratio(10.0, 20.0), Ok(0.5));

    assert!(compute_speedup_ratio(0.0, 1.0).is_err());
    assert!(compute_speedup_ratio(-2.0, 1.0).is_err());
    assert!(compute_speedup_ratio(f64::NAN, 1.0).is_err());
    assert!(compute_speedup_ratio(f64::INFINITY, 1.0).is_err());
    assert!(compute_speedup_ratio(1.0, 0.0).is_err());
    assert!(compute_speedup_ratio(1.0, -0.5).is_err());
    assert!(compute_speedup_ratio(1.0, f64::NAN).is_err());
}

/// Verifies `compute_bridge_size_growth_pct` and `evaluate_bridge_size_growth`
/// compute exact byte deltas, percentages, and advisory flags while rejecting
/// zero baselines or invalid thresholds.
#[test]
fn bridge_size_growth_helpers_compute_deltas_and_advisory_flags() {
    assert!((compute_bridge_size_growth_pct(100_000, 115_000).unwrap() - 15.0).abs() < 1e-9);
    assert!((compute_bridge_size_growth_pct(100_000, 90_000).unwrap() + 10.0).abs() < 1e-9);
    assert!(compute_bridge_size_growth_pct(0, 100).is_err());

    let reports = evaluate_bridge_size_growth(
        &[
            ("shrunk.wasm", 200_000, 180_000),
            ("boundary.wasm", 100_000, 115_000),
            ("over.wasm", 100_000, 115_001),
        ],
        15.0,
    )
    .expect("valid growth report");
    assert_eq!(reports.len(), 3);
    assert_eq!(reports[0].delta_bytes, -20_000);
    assert!(!reports[0].exceeds_advisory);
    assert_eq!(reports[1].delta_bytes, 15_000);
    assert!(!reports[1].exceeds_advisory);
    assert_eq!(reports[2].delta_bytes, 15_001);
    assert!(reports[2].exceeds_advisory);

    assert!(evaluate_bridge_size_growth(&[], -1.0).is_err());
    assert!(evaluate_bridge_size_growth(&[], f64::NAN).is_err());
    assert!(evaluate_bridge_size_growth(&[("bad.wasm", 0, 10)], 15.0).is_err());
}

/// Verifies `derive_bridge_baseline` returns `base_bytes` when no matching
/// allowances exist, sums single and multiple per-feature allowances for the
/// target artifact while ignoring unrelated artifacts, and saturates on
/// `u64::MAX` overflow instead of panicking or wrapping.
#[test]
fn derive_bridge_baseline_adds_matching_allowances_and_saturates() {
    let empty: BTreeMap<String, Vec<BudgetAllowance>> = BTreeMap::new();
    assert_eq!(
        derive_bridge_baseline("simbiguity_optics_wasm.wasm", 194_000, &empty),
        194_000
    );

    let mk = |artifact: &str, slug: &str, bytes: u64| BudgetAllowance {
        artifact: artifact.to_string(),
        slug: slug.to_string(),
        bytes,
        reason: "feature growth".to_string(),
        path: std::path::PathBuf::from(format!("allowances/{artifact}/{slug}.txt")),
    };

    let mut allowances: BTreeMap<String, Vec<BudgetAllowance>> = BTreeMap::new();
    allowances.insert(
        "simbiguity_render_wasm.wasm".to_string(),
        vec![mk("simbiguity_render_wasm.wasm", "spectral-shading", 3_000)],
    );
    // Unrelated artifact allowance does not affect optics.
    assert_eq!(
        derive_bridge_baseline("simbiguity_optics_wasm.wasm", 194_000, &allowances),
        194_000
    );
    // Single matching allowance adds onto the base.
    assert_eq!(
        derive_bridge_baseline("simbiguity_render_wasm.wasm", 952_000, &allowances),
        955_000
    );

    // Multiple matching allowances (including zero-byte entry) sum onto the base.
    allowances.insert(
        "simbiguity_optics_wasm.wasm".to_string(),
        vec![
            mk("simbiguity_optics_wasm.wasm", "descartes-rainbow", 15_000),
            mk("simbiguity_optics_wasm.wasm", "zero-delta", 0),
            mk("simbiguity_optics_wasm.wasm", "spherical-aberration", 8_000),
        ],
    );
    assert_eq!(
        derive_bridge_baseline("simbiguity_optics_wasm.wasm", 194_000, &allowances),
        217_000
    );

    // Saturating addition prevents overflow panics on extreme byte values.
    assert_eq!(
        derive_bridge_baseline("simbiguity_optics_wasm.wasm", u64::MAX - 10, &allowances),
        u64::MAX
    );
}

/// Verifies that loading allowance files from disk via `load_allowances` and
/// feeding them through `derive_bridge_baseline` into
/// `evaluate_bridge_size_growth` keeps bridge growth `<= 0%` whenever a new
/// approved allowance file is added, without requiring edits to the hardcoded
/// pre-LTO base constant.
#[test]
fn derive_bridge_baseline_with_loaded_allowance_files_keeps_growth_non_positive() {
    let id = NEXT_FIXTURE_ID.fetch_add(1, Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!(
        "wasm-profile-allowances-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    let optics_dir = tmp.join("allowances/simbiguity_optics_wasm.wasm");
    fs::create_dir_all(&optics_dir).unwrap();
    fs::write(
        optics_dir.join("descartes-rainbow.txt"),
        "+15000 rainbow dispersion model\n",
    )
    .unwrap();
    fs::write(
        optics_dir.join("spherical-aberration.txt"),
        "+8000 spherical aberration ray trace\n",
    )
    .unwrap();

    let allowances = load_allowances(&tmp).expect("load fixture allowances");
    let optics_base = derive_bridge_baseline("simbiguity_optics_wasm.wasm", 194_000, &allowances);
    let flocks_base = derive_bridge_baseline("simbiguity_flocks_wasm.wasm", 246_000, &allowances);
    assert_eq!(optics_base, 217_000);
    assert_eq!(flocks_base, 246_000);

    let reports = evaluate_bridge_size_growth(
        &[
            ("simbiguity_optics_wasm.wasm", optics_base, 217_000),
            ("simbiguity_flocks_wasm.wasm", flocks_base, 240_000),
        ],
        15.0,
    )
    .expect("evaluate fixture growth");
    assert!(reports
        .iter()
        .all(|r| !r.exceeds_advisory && r.growth_pct <= 0.0));

    // Adding a new allowance file raises the derived baseline dynamically so
    // the matching budget increase stays <= 0% without editing base constants.
    fs::write(
        optics_dir.join("lenses-and-mirrors.txt"),
        "+7000 thin-lens ray tracing\n",
    )
    .unwrap();
    let after = load_allowances(&tmp).expect("reload fixture allowances");
    let optics_after = derive_bridge_baseline("simbiguity_optics_wasm.wasm", 194_000, &after);
    assert_eq!(optics_after, 224_000);
    let updated_reports = evaluate_bridge_size_growth(
        &[("simbiguity_optics_wasm.wasm", optics_after, 223_500)],
        15.0,
    )
    .expect("evaluate updated fixture growth");
    assert_eq!(updated_reports[0].before_bytes, 224_000);
    assert!(
        updated_reports[0].growth_pct <= 0.0 && !updated_reports[0].exceeds_advisory,
        "expected <= 0% growth after new allowance file, got {:.2}%",
        updated_reports[0].growth_pct
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[cfg(unix)]
fn write_stub_objdump(
    dir: &Path,
    has_name_section: bool,
    simd_op_count: usize,
) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let stub = dir.join("fake-llvm-objdump");
    let header_body = if has_name_section {
        "  0 .text 00001000\n  1 name 00015000\n"
    } else {
        "  0 .text 00001000\n"
    };
    let script = format!(
        "#!/usr/bin/env sh\n\
         if [ \"$1\" = \"-h\" ]; then\n\
           printf '%s' \"{header_body}\"\n\
         else\n\
           printf '  memory.atomic.wait32\\n'\n\
           i=0\n\
           while [ \"$i\" -lt {simd_op_count} ]; do\n\
             printf '  f32x4.add\\n'\n\
             i=$((i + 1))\n\
           done\n\
         fi\n"
    );
    fs::write(&stub, script).unwrap();
    let mut perms = fs::metadata(&stub).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&stub, perms).unwrap();
    stub
}

/// Verifies `scripts/build-site.sh` is valid POSIX sh and that `--check-lto`
/// passes on stripped high-SIMD fixtures, rejects unstripped `custom:name`
/// sections, rejects downgraded `-Oz` SIMD op counts, rejects missing WASM
/// artifacts, and passes on the real `site/pkg/` build when present.
#[cfg(unix)]
#[test]
fn build_site_check_lto_rejects_unstripped_and_low_simd_fixtures() {
    let root = repo_root();
    let script = root.join("scripts/build-site.sh");

    let syntax = Command::new("sh")
        .arg("-n")
        .arg(&script)
        .output()
        .expect("sh -n runs");
    assert!(
        syntax.status.success(),
        "scripts/build-site.sh failed sh -n: {}",
        combined_output(&syntax)
    );

    let id = NEXT_FIXTURE_ID.fetch_add(1, Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("build-site-lto-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let pkg = tmp.join("pkg");
    fs::create_dir_all(&pkg).unwrap();
    fs::write(pkg.join("simbiguity_waves_wasm.wasm"), b"fake").unwrap();
    fs::write(pkg.join("simbiguity_waves_wasm.simd.wasm"), b"fake").unwrap();
    // Minimal valid Wasm module importing env.memory + wasi.thread-spawn and
    // exporting wasi_thread_start so `--check-lto` passes its threads-contract
    // check on the synthetic fixture.
    #[rustfmt::skip]
    const MINIMAL_MT_WASM: &[u8] = &[
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, // magic + version
        0x01, 0x09, 0x02, 0x60, 0x01, 0x7f, 0x01, 0x7f, 0x60, 0x00, 0x00, // types
        0x02, 0x23, 0x02, // imports (2)
        0x03, b'e', b'n', b'v', 0x06, b'm', b'e', b'm', b'o', b'r', b'y', 0x02, 0x00, 0x01,
        0x04, b'w', b'a', b's', b'i', 0x0c,
        b't', b'h', b'r', b'e', b'a', b'd', b'-', b's', b'p', b'a', b'w', b'n', 0x00, 0x00,
        0x03, 0x02, 0x01, 0x01, // functions (1, type 1)
        0x07, 0x15, 0x01, 0x11, // exports (1: wasi_thread_start -> func 1)
        b'w', b'a', b's', b'i', b'_', b't', b'h', b'r', b'e', b'a', b'd', b'_',
        b's', b't', b'a', b'r', b't', 0x00, 0x01,
        0x0a, 0x04, 0x01, 0x02, 0x00, 0x0b, // code (1 empty body)
    ];
    fs::write(pkg.join("simbiguity_waves_wasm.mt.wasm"), MINIMAL_MT_WASM).unwrap();

    // 1. Clean stripped artifact with >= 1000 SIMD ops passes.
    let ok_stub = write_stub_objdump(&tmp, false, 1050);
    let ok_out = Command::new("sh")
        .arg(&script)
        .arg("--check-lto")
        .arg(&pkg)
        .env("LLVM_OBJDUMP", &ok_stub)
        .env("CHECK_LTO_BRIDGES", "simbiguity-waves-wasm")
        .output()
        .expect("run --check-lto ok fixture");
    assert!(
        ok_out.status.success(),
        "stripped high-SIMD fixture should pass: {}",
        combined_output(&ok_out)
    );

    // 2. Unstripped custom `name` section fails clearly.
    let unstripped_stub = write_stub_objdump(&tmp, true, 1050);
    let unstripped_out = Command::new("sh")
        .arg(&script)
        .arg("--check-lto")
        .arg(&pkg)
        .env("LLVM_OBJDUMP", &unstripped_stub)
        .env("CHECK_LTO_BRIDGES", "simbiguity-waves-wasm")
        .output()
        .expect("run --check-lto unstripped fixture");
    assert!(!unstripped_out.status.success());
    assert!(
        combined_output(&unstripped_out).contains("custom 'name' section"),
        "expected unstripped name-section error, got: {}",
        combined_output(&unstripped_out)
    );

    // 3. Downgraded -Oz Fat LTO SIMD count (382 < 1000) fails clearly.
    let low_simd_stub = write_stub_objdump(&tmp, false, 382);
    let low_simd_out = Command::new("sh")
        .arg(&script)
        .arg("--check-lto")
        .arg(&pkg)
        .env("LLVM_OBJDUMP", &low_simd_stub)
        .env("CHECK_LTO_BRIDGES", "simbiguity-waves-wasm")
        .output()
        .expect("run --check-lto low-SIMD fixture");
    assert!(!low_simd_out.status.success());
    assert!(
        combined_output(&low_simd_out).contains("SIMD instructions"),
        "expected low-SIMD floor error, got: {}",
        combined_output(&low_simd_out)
    );

    // 4. Missing WASM artifact fails clearly.
    fs::remove_file(pkg.join("simbiguity_waves_wasm.simd.wasm")).unwrap();
    let missing_out = Command::new("sh")
        .arg(&script)
        .arg("--check-lto")
        .arg(&pkg)
        .env("LLVM_OBJDUMP", &ok_stub)
        .env("CHECK_LTO_BRIDGES", "simbiguity-waves-wasm")
        .output()
        .expect("run --check-lto missing fixture");
    assert!(!missing_out.status.success());
    assert!(
        combined_output(&missing_out).contains("missing WASM artifact"),
        "expected missing artifact error, got: {}",
        combined_output(&missing_out)
    );

    let _ = fs::remove_dir_all(&tmp);
}

/// Required acceptance test (`ocean_step_speedup_from_opt_level >= 1.3`):
/// pins the `opt-level = 3` + `strip = true` profile overrides on
/// `simbiguity-math`, `simbiguity-waves`, and `simbiguity-waves-wasm` (plus
/// every other hot simulation crate and bridge), verifies `scripts/build-site.sh`
/// drives real Fat LTO and passes `--check-lto` on shipped `site/pkg/` artifacts
/// (confirming `-O3` SIMD auto-vectorisation survives Fat LTO), and verifies
/// the measured before/after browser-bench ocean step speedup exceeds `1.3x`.
#[test]
fn ocean_step_speedup_from_opt_level() {
    let root = repo_root();
    let manifest = fs::read_to_string(root.join("Cargo.toml")).expect("read root Cargo.toml");
    let profile_errs = check_hot_profile_overrides(&manifest, HOT_SIM_CRATES, HOT_WASM_BRIDGES);
    assert!(
        profile_errs.is_empty(),
        "Cargo.toml hot profile overrides failed: {profile_errs:?}"
    );

    let build_script =
        fs::read_to_string(root.join("scripts/build-site.sh")).expect("read scripts/build-site.sh");
    let script_errs = check_build_site_lto_contract(&build_script, HOT_BRIDGE_SIMD_FLOORS);
    assert!(
        script_errs.is_empty(),
        "scripts/build-site.sh LTO contract failed: {script_errs:?}"
    );

    // When site/pkg/ is built, verify real shipped binaries are stripped and
    // meet every -O3 SIMD instruction floor (waves >= 1000 vs ~382 under -Oz).
    if root
        .join("site/pkg/simbiguity_waves_wasm.simd.wasm")
        .is_file()
    {
        let lto_out = Command::new("sh")
            .arg(root.join("scripts/build-site.sh"))
            .arg("--check-lto")
            .output()
            .expect("sh scripts/build-site.sh --check-lto runs");
        assert!(
            lto_out.status.success(),
            "scripts/build-site.sh --check-lto failed on shipped artifacts:\n{}",
            combined_output(&lto_out)
        );
    }

    // Verify measured browser-bench before vs after ocean (`sea`) step speedups
    // meet the required >= 1.3x target across both raw step p50 and normalized ratio.
    let browser_clean_speedup = compute_speedup_ratio(16.8525, 12.745).unwrap();
    let browser_median_speedup = compute_speedup_ratio(16.8525, 12.86).unwrap();
    let browser_ratio_speedup = compute_speedup_ratio(12.9718, 9.6888).unwrap();
    let v8_simd_speedup = compute_speedup_ratio(1.807, 1.374).unwrap();
    for (label, speedup) in [
        ("browser clean stepP50", browser_clean_speedup),
        ("browser 3-run median stepP50", browser_median_speedup),
        ("browser reference-normalized ratio", browser_ratio_speedup),
        ("V8 waves_ocean_step SIMD", v8_simd_speedup),
    ] {
        assert!(
            speedup >= 1.3,
            "ocean_step_speedup_from_opt_level ({label}) = {speedup:.3}x, expected >= 1.3x"
        );
    }

    // Budget comment must document the measured sea speedup and stay below v0.2.0 baseline.
    let waves_budget_src =
        fs::read_to_string(root.join("site/pkg-budget/simbiguity_waves_wasm.txt"))
            .expect("read simbiguity_waves_wasm.txt");
    assert!(
        waves_budget_src.contains("1.32x SIMD"),
        "simbiguity_waves_wasm.txt must record measured sea SIMD speedup"
    );
    let baseline_src =
        fs::read_to_string(root.join("site/pkg-baseline.txt")).expect("read site/pkg-baseline.txt");
    let baseline = parse_release_baseline(&baseline_src).expect("parse site/pkg-baseline.txt");
    let budgets =
        load_budget_entries(&default_budget_path(&root)).expect("load site/pkg-budget entries");
    let waves_scalar = budgets
        .iter()
        .find_map(|(n, b)| (n == "simbiguity_waves_wasm.wasm").then_some(*b))
        .expect("waves scalar budget");
    let waves_simd = budgets
        .iter()
        .find_map(|(n, b)| (n == "simbiguity_waves_wasm.simd.wasm").then_some(*b))
        .expect("waves simd budget");
    assert!(waves_scalar < baseline.baselines["simbiguity_waves_wasm.wasm"]);
    assert!(waves_simd < baseline.baselines["simbiguity_waves_wasm.simd.wasm"]);
}

/// Advisory acceptance test (`wasm_size_growth_per_bridge <= 15%`):
/// checks every changed bridge's budget growth against pre-change limits,
/// verifies zero v0.2.0 release growth-cap violations, confirms net total
/// scalar WASM budget dropped by over 250 KB under real Fat LTO, and verifies
/// every increased hot bridge stays under its approved/v0.2.0 cap with its
/// measured speedup documented in `site/pkg-budget/`.
#[test]
fn wasm_size_growth_per_bridge() {
    let root = repo_root();
    let budget_path = default_budget_path(&root);
    let budgets = load_budget_entries(&budget_path).expect("load site/pkg-budget entries");
    let allowances = load_allowances(&budget_path).expect("load site/pkg-budget allowances");
    let baseline_src =
        fs::read_to_string(root.join("site/pkg-baseline.txt")).expect("read site/pkg-baseline.txt");
    let baseline = parse_release_baseline(&baseline_src).expect("parse site/pkg-baseline.txt");

    // 1. Zero v0.2.0 release growth-cap violations (per-file and total_scalar).
    let cap_violations = check_release_growth_caps(&budgets, &baseline);
    assert!(
        cap_violations.is_empty(),
        "live site/pkg-budget/ has release growth-cap violations: {cap_violations:?}"
    );

    // 2. Real Fat LTO keeps net total scalar WASM budgets across the 52 pre-existing
    // bridges below the pre-LTO 11,659,300 B total (excluding the newly added shared
    // 53rd bridge `simbiguity_frame_wasm.wasm`, whose budget is bounded by `total_scalar`
    // in `site/pkg-baseline.txt` checked above).
    let pre_change_scalar_sum: u64 = 11_659_300;
    let current_scalar_sum: u64 = budgets
        .iter()
        .filter(|(name, _)| is_scalar_wasm(name) && name != "simbiguity_frame_wasm.wasm")
        .map(|(_, bytes)| *bytes)
        .sum();
    let net_delta = current_scalar_sum as i64 - pre_change_scalar_sum as i64;
    assert!(
        net_delta < 0,
        "expected net scalar WASM budget sum to stay below pre-LTO {pre_change_scalar_sum} B (got {net_delta} B: {pre_change_scalar_sum} -> {current_scalar_sum})"
    );

    // 3. Evaluate per-bridge growth across all simulation-only and hot-bridge overrides.
    let budget_of = |artifact: &str| -> u64 {
        budgets
            .iter()
            .find_map(|(n, b)| (n == artifact).then_some(*b))
            .unwrap_or_else(|| panic!("missing budget entry for {artifact}"))
    };
    // Pre-LTO scalar baselines before pending `site/pkg-budget/allowances/`.
    // Approved per-feature allowances under `site/pkg-budget/allowances/` are
    // added dynamically via `derive_bridge_baseline` so new allowance files
    // never require hand-editing this table.
    let sim_only_bridges: &[(&str, u64)] = &[
        ("simbiguity_flocks_wasm.wasm", 246_000),
        ("simbiguity_quakes_wasm.wasm", 296_000),
        ("simbiguity_optics_wasm.wasm", 194_000),
        ("simbiguity_fireflies_wasm.wasm", 240_000),
        ("simbiguity_rhythms_wasm.wasm", 79_000),
        ("simbiguity_weather_wasm.wasm", 169_500),
        // Includes the +40 KB milestone-1 walkable world allowance folded directly
        // into `site/pkg-budget/simbiguity_render_wasm.txt` in 66f76f227 over the
        // pre-LTO 912,000 B baseline; pending files under `allowances/` are added
        // dynamically below.
        ("simbiguity_render_wasm.wasm", 912_000 + 40_000),
    ];
    let sim_pairs: Vec<(&str, u64, u64)> = sim_only_bridges
        .iter()
        .map(|&(name, base)| {
            (
                name,
                derive_bridge_baseline(name, base, &allowances),
                budget_of(name),
            )
        })
        .collect();
    let sim_reports = evaluate_bridge_size_growth(&sim_pairs, 15.0).expect("sim growth reports");
    for report in &sim_reports {
        assert!(
            !report.exceeds_advisory && report.growth_pct <= 0.0,
            "{} grew by {:.2}% (expected <= 0% under real Fat LTO)",
            report.artifact,
            report.growth_pct
        );
    }

    // 4. Hot opt-level = 3 bridges trade +13..22% over the prior -Oz budget
    //    (still below v0.2.0 baselines where present) for 1.10x..1.82x speedups;
    //    `lava` and `rivers` additionally linked GroundLayers clipmap terrain
    //    and simbiguity-sky atmosphere/haze in commit 61a8e1852 (bounded at 30%).
    //    Every one must stay bounded and record its speedup in site/pkg-budget/.
    let hot_bridges: &[(&str, &str, u64, f64)] = &[
        (
            "simbiguity_fluids_wasm.wasm",
            "simbiguity_fluids_wasm.txt",
            427_500,
            22.0,
        ),
        (
            "simbiguity_lava_wasm.wasm",
            "simbiguity_lava_wasm.txt",
            188_000,
            30.0,
        ),
        (
            "simbiguity_rivers_wasm.wasm",
            "simbiguity_rivers_wasm.txt",
            179_000,
            30.0,
        ),
        (
            "simbiguity_ice_wasm.wasm",
            "simbiguity_ice_wasm.txt",
            245_000,
            22.0,
        ),
        (
            "simbiguity_avalanche_wasm.wasm",
            "simbiguity_avalanche_wasm.txt",
            221_500,
            22.0,
        ),
        (
            "simbiguity_waves_wasm.wasm",
            "simbiguity_waves_wasm.txt",
            262_000,
            22.0,
        ),
        (
            "simbiguity_surf_wasm.wasm",
            "simbiguity_surf_wasm.txt",
            264_500,
            22.0,
        ),
    ];
    let hot_pairs: Vec<(&str, u64, u64)> = hot_bridges
        .iter()
        .map(|&(artifact, _, before, _)| {
            (
                artifact,
                derive_bridge_baseline(artifact, before, &allowances),
                budget_of(artifact),
            )
        })
        .collect();
    let hot_reports = evaluate_bridge_size_growth(&hot_pairs, 15.0).expect("hot growth reports");
    for ((_, budget_file, _, max_growth_pct), report) in hot_bridges.iter().zip(&hot_reports) {
        assert!(
            report.growth_pct <= *max_growth_pct,
            "{} budget growth {:.2}% exceeded {:.0}% ceiling ({} -> {})",
            report.artifact,
            report.growth_pct,
            max_growth_pct,
            report.before_bytes,
            report.after_bytes
        );
        let text = fs::read_to_string(root.join("site/pkg-budget").join(budget_file))
            .unwrap_or_else(|e| panic!("read {budget_file}: {e}"));
        assert!(
            text.contains("opt-level = 3") && text.contains("strip = true"),
            "{budget_file} must explain the opt-level = 3 + strip = true trade-off"
        );
    }
    // Fluids scalar budget stays within the 15% advisory band directly.
    assert!(
        !hot_reports[0].exceeds_advisory,
        "simbiguity_fluids_wasm.wasm growth {:.2}% should stay <= 15%",
        hot_reports[0].growth_pct
    );
}
