//! Workspace timing-test inventory and regression-guard enforcement.
//!
//! Every test in `crates/` or `xtask/` that measures wall-clock or CPU time
//! (`Instant::now`, `CpuStopwatch`, or `simbiguity_core::timing`) must be
//! classified in [`TIMING_TEST_INVENTORY`]:
//!
//! - [`TimingKind::RealtimeBudget`]: guards a real-time interactive target
//!   (such as a 16.7 ms 60 fps frame budget). Keeps its absolute threshold and
//!   must carry `#[ignore = "realtime_budget"]` so parallel workspace test runs
//!   cannot starve it; run serially via `-- --ignored --test-threads=1`.
//! - [`TimingKind::SameRunRatio`]: guards against performance regressions by
//!   comparing against a reference loop timed in the same run (or a p99/median
//!   ratio). Must never assert fixed wall-clock milliseconds.
//! - [`TimingKind::PrintOnly`]: records timings for diagnostics without a
//!   timing assertion.
//! - [`TimingKind::ClockUnitTest`]: tests a timing/clock helper itself.

use std::fs;
use std::path::{Path, PathBuf};

/// How a timing test keeps itself machine-independent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimingKind {
    /// Absolute wall-clock real-time target isolated behind `#[ignore = "realtime_budget"]`.
    RealtimeBudget,
    /// Regression guard comparing against a same-run reference loop (or p99/median ratio).
    SameRunRatio,
    /// Diagnostic timing print with no timing assertion.
    PrintOnly,
    /// Unit test for a clock or ratio-measurement helper itself.
    ClockUnitTest,
}

/// One classified timing test in the workspace inventory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InventoryEntry {
    /// Repo-relative source path with forward slashes.
    pub file: &'static str,
    /// Test function name.
    pub test: &'static str,
    /// Machine-independence category.
    pub kind: TimingKind,
    /// Short summary of what this test guards.
    pub guards: &'static str,
}

/// One timing test discovered by scanning Rust source files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedTimingTest {
    /// Repo-relative source path with forward slashes.
    pub file: String,
    /// Test function name.
    pub test: String,
    /// True if the test carries `#[ignore = "realtime_budget"]`.
    pub ignored_realtime_budget: bool,
    /// True if the test body invokes a same-run ratio helper.
    pub uses_ratio_harness: bool,
    /// True if the test body asserts directly on a fixed wall-clock duration.
    pub asserts_fixed_wall_clock: bool,
}

/// Authoritative inventory of every timing test in `crates/` and `xtask/`.
pub const TIMING_TEST_INVENTORY: &[InventoryEntry] = &[
    // Real-time interactive frame/step budgets (serial group)
    InventoryEntry {
        file: "crates/simbiguity-render-wasm/src/flagship.rs",
        test: "flagship_room_frame_max",
        kind: TimingKind::RealtimeBudget,
        guards: "1440p flagship period room raw max 16.7 ms (60 fps) CPU step+encode budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-render-wasm/src/flagship.rs",
        test: "flagship_room_frame_p99",
        kind: TimingKind::RealtimeBudget,
        guards: "1440p flagship period room raw p99 16.7 ms (60 fps) CPU step+encode budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-render-wasm/src/flagship.rs",
        test: "flagship_room_cpu_step_and_encode_pacing",
        kind: TimingKind::RealtimeBudget,
        guards: "1440p flagship period room raw p99/max 16.7 ms (60 fps) CPU step+encode budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-render-wasm/src/flagship.rs",
        test: "flagship_room_with_new_props_cpu_step_and_encode_pacing",
        kind: TimingKind::RealtimeBudget,
        guards:
            "1440p flagship room with 28 props raw p99/max 16.7 ms (60 fps) CPU step+encode budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-render-wasm/src/flagship.rs",
        test: "baked_frame_time_p99",
        kind: TimingKind::RealtimeBudget,
        guards: "1440p flagship room with baked lightmaps raw p99 16.7 ms (60 fps) CPU step+encode budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-render-wasm/src/indirect.rs",
        test: "gi_cpu_step_pacing",
        kind: TimingKind::RealtimeBudget,
        guards: "GI probe CPU step raw p99/max 250 ms unoptimised / 3 ms optimised target",
    },
    InventoryEntry {
        file: "crates/simbiguity-house-wasm/src/house.rs",
        test: "ten_room_house_cpu_step_and_encode_pacing",
        kind: TimingKind::RealtimeBudget,
        guards: "ten-room house 1440p raw p99/max 10.0 ms CPU step+encode budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-house-wasm/src/house.rs",
        test: "realistic_house_cpu_step_and_encode_pacing",
        kind: TimingKind::RealtimeBudget,
        guards: "realistic-look house 1440p raw p99/max 16.7 ms (60 fps) CPU step+encode budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-render/src/trace/tests.rs",
        test: "photo_step_respects_time_budget",
        kind: TimingKind::RealtimeBudget,
        guards: "progressive photo renderer respects 16 ms interactive frame budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-wind/src/lib.rs",
        test: "wind_field_128x128x16_step",
        kind: TimingKind::RealtimeBudget,
        guards: "128x128x16 3D wind field step + 1024 point queries within 4 ms advisory real-time budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-optics/tests/caustics_budget.rs",
        test: "caustics_256x256",
        kind: TimingKind::RealtimeBudget,
        guards: "256x256 pool-floor caustic irradiance map stays within 2 ms real-time budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-rivers/tests/realtime_budget.rs",
        test: "river_256x256_step",
        kind: TimingKind::RealtimeBudget,
        guards: "256x256 shallow-water river grid single 60 Hz step <= 4 ms budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-weather/tests/moist_acceptance.rs",
        test: "moist_air_game_scale_frame_budget",
        kind: TimingKind::RealtimeBudget,
        guards: "moist air 8-parcel + 256 point queries + 64 night tiles + 16 jars 16.7 ms (60 fps) frame budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-locomotion/tests/acceptance.rs",
        test: "hundred_animals_step",
        kind: TimingKind::RealtimeBudget,
        guards: "100 mixed animals stepping over bumpy ground raw p99/max 2.0 ms budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-plants/src/fall/tests.rs",
        test: "thousand_leaves_step",
        kind: TimingKind::RealtimeBudget,
        guards: "1000 falling leaf plates single 60 Hz step <= 1 ms advisory real-time budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-lightning/tests/realtime_budget.rs",
        test: "bolt_128x256_grow",
        kind: TimingKind::RealtimeBudget,
        guards: "128x256 full lightning bolt growth <= 16 ms advisory real-time budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-plants/tests/roots_budget.rs",
        test: "roots_game_scale_step",
        kind: TimingKind::RealtimeBudget,
        guards: "16 established root systems growth + uptake + point queries stay within 4 ms real-time budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-aeolian/tests/acceptance.rs",
        test: "dune_field_256x256_step",
        kind: TimingKind::RealtimeBudget,
        guards: "256x256 aeolian dune field step within 2 ms advisory real-time budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-plants/src/forest/tests.rs",
        test: "forest_5000_trees_year",
        kind: TimingKind::RealtimeBudget,
        guards: "5000-tree individual-based forest stand single simulated year <= 16 ms advisory real-time budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-life/tests/spatial_acceptance.rs",
        test: "spatial_256x256_step",
        kind: TimingKind::RealtimeBudget,
        guards: "256x256 spatial population reaction-diffusion step within 2 ms advisory real-time budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-lava/tests/acceptance.rs",
        test: "lava_256x256_step",
        kind: TimingKind::RealtimeBudget,
        guards: "256x256 cooling Bingham lava step within 4 ms advisory real-time budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-glaciers/tests/acceptance.rs",
        test: "glacier_256x256_year",
        kind: TimingKind::RealtimeBudget,
        guards: "256x256 shallow-ice glacier single simulated year <= 8 ms advisory real-time budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-morphogenesis/tests/acceptance.rs",
        test: "pattern_256x256_step",
        kind: TimingKind::RealtimeBudget,
        guards: "256x256 reaction-diffusion pattern step within 2 ms advisory real-time budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-stigmergy/tests/acceptance.rs",
        test: "colony_2000_ants_step",
        kind: TimingKind::RealtimeBudget,
        guards: "2000-ant foraging colony single step raw p99/max <= 2.0 ms advisory real-time budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-locomotion/tests/acceptance.rs",
        test: "hundred_swimmers_and_flyers_step",
        kind: TimingKind::RealtimeBudget,
        guards: "50 undulating swimmers + 50 flapping birds with point queries raw p99/max 2.0 ms budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-epidemics/tests/acceptance.rs",
        test: "epidemics_2000_villagers_step",
        kind: TimingKind::RealtimeBudget,
        guards: "2000-villager contact-network epidemic step + 64 point queries within 2 ms advisory real-time budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-quakes/tests/acceptance.rs",
        test: "fault_36x36_ofc_step",
        kind: TimingKind::RealtimeBudget,
        guards: "36x36 OFC fault single step + 64 shaking_at point queries raw p99/max <= 2.0 ms advisory real-time budget",
    },
    // Same-run reference ratio regression guards
    InventoryEntry {
        file: "crates/simbiguity-render/src/probes.rs",
        test: "probe_update_cost",
        kind: TimingKind::SameRunRatio,
        guards: "per-rotation probe averaging ratio vs pre-fix single-rotation update",
    },
    InventoryEntry {
        file: "crates/simbiguity-waves/src/cascades.rs",
        test: "ocean_256_step_cost",
        kind: TimingKind::SameRunRatio,
        guards: "3x256^2 ocean cascade step ratio vs 6x256^2 reference 2D IFFT loop",
    },
    InventoryEntry {
        file: "crates/simbiguity-terrain/tests/acceptance.rs",
        test: "erode_512_by_1000_steps_time",
        kind: TimingKind::SameRunRatio,
        guards: "512x512 terrain erosion throughput ratio vs reference work loop",
    },
    InventoryEntry {
        file: "crates/simbiguity-texture/src/stone.rs",
        test: "marble_512_generation_time",
        kind: TimingKind::SameRunRatio,
        guards: "512x512 marble texture bake ratio vs reference work loop",
    },
    InventoryEntry {
        file: "crates/simbiguity-flocks/src/tests.rs",
        test: "murmuration_5000_birds_step_cost",
        kind: TimingKind::SameRunRatio,
        guards: "5000-starling flock step ratio vs reference work loop",
    },
    InventoryEntry {
        file: "crates/simbiguity-physics/src/contact_tests.rs",
        test: "hundred_sleeping_bodies_step_time",
        kind: TimingKind::SameRunRatio,
        guards: "100 sleeping rigid bodies fast-path ratio vs reference work loop",
    },
    InventoryEntry {
        file: "crates/simbiguity-physics/src/softbody_tests.rs",
        test: "rubber_ball_1000_tets_frame_cost",
        kind: TimingKind::SameRunRatio,
        guards: "1080-tet XPBD softbody frame ratio vs reference work loop",
    },
    InventoryEntry {
        file: "crates/simbiguity-render/src/frame.rs",
        test: "ten_thousand_instances_encode_cost",
        kind: TimingKind::SameRunRatio,
        guards: "10000-instance culling/LOD encode ratio vs reference work loop",
    },
    InventoryEntry {
        file: "crates/simbiguity-render/src/pipeline.rs",
        test: "dof_and_blur_cost_1080p",
        kind: TimingKind::SameRunRatio,
        guards: "1080p velocity/motion-blur/DOF encode ratio vs reference work loop",
    },
    InventoryEntry {
        file: "xtask/src/walk_path.rs",
        test: "walk_path_p99_frame_ratio",
        kind: TimingKind::SameRunRatio,
        guards: "1440p Smoothness walk-path p99/median frame stability ratio",
    },
    // Print-only diagnostic timing test
    InventoryEntry {
        file: "crates/simbiguity-physics/src/character_tests.rs",
        test: "controller_step_time_room_mesh",
        kind: TimingKind::PrintOnly,
        guards: "prints 20k-triangle character step ms without asserting a wall limit",
    },
    // Clock and ratio-harness unit tests
    InventoryEntry {
        file: "xtask/src/cpu_clock.rs",
        test: "sleeping_costs_no_cpu_time",
        kind: TimingKind::ClockUnitTest,
        guards: "CpuStopwatch ignores sleep wall time",
    },
    InventoryEntry {
        file: "xtask/src/cpu_clock.rs",
        test: "busy_work_costs_cpu_time",
        kind: TimingKind::ClockUnitTest,
        guards: "CpuStopwatch counts active CPU spinning",
    },
    InventoryEntry {
        file: "crates/simbiguity-core/src/timing.rs",
        test: "measure_interleaved_ratio_sorts_samples_and_tracks_identical_work",
        kind: TimingKind::ClockUnitTest,
        guards: "shared interleaved ratio harness invariants",
    },
    InventoryEntry {
        file: "crates/simbiguity-core/src/timing.rs",
        test: "flaky_timing_failures_in_10_loaded_runs",
        kind: TimingKind::SameRunRatio,
        guards: "0 flaky failures across 5 parallel and 5 CPU-loaded ratio runs",
    },
    InventoryEntry {
        file: "crates/simbiguity-core/src/timing.rs",
        test: "frame_pacing_record_times_each_frame_and_clamps_zero",
        kind: TimingKind::ClockUnitTest,
        guards: "FramePacingStats::record clamping and ordered per-frame stats invariants",
    },
    InventoryEntry {
        file: "crates/simbiguity-waves/src/cascades.rs",
        test: "measure_step_cost_records_ordered_positive_ratios",
        kind: TimingKind::ClockUnitTest,
        guards: "ocean ratio measurement helper invariants",
    },
    InventoryEntry {
        file: "crates/simbiguity-rhythms/tests/acceptance.rs",
        test: "ten_thousand_fireflies_step",
        kind: TimingKind::RealtimeBudget,
        guards: "10,000 spatially coupled fireflies single 60 Hz step <= 1 ms advisory real-time budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-wildfire/tests/realtime_budget.rs",
        test: "wildfire_512x512_step",
        kind: TimingKind::RealtimeBudget,
        guards: "512x512 Rothermel + MTT wildfire single step <= 4 ms advisory real-time budget",
    },
    InventoryEntry {
        file: "crates/simbiguity-snow/tests/crystal_acceptance.rs",
        test: "crystal_game_scale_step",
        kind: TimingKind::RealtimeBudget,
        guards: "Reiter R=24 snow crystal step + 64 point queries within 4 ms advisory real-time budget",
    },
];

/// Collects every `.rs` file under `crates/` and `xtask/`, sorted by path,
/// returning `(repo_relative_forward_slash_path, source_text)` pairs.
pub(crate) fn collect_workspace_rs_sources(root: &Path) -> Result<Vec<(String, String)>, String> {
    let mut files = Vec::new();
    for top in ["crates", "xtask"] {
        let dir = root.join(top);
        if dir.is_dir() {
            collect_rs(&dir, &mut files)?;
        }
    }
    files.sort();

    let mut out = Vec::with_capacity(files.len());
    for path in files {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let text = fs::read_to_string(&path).map_err(|e| format!("reading {rel}: {e}"))?;
        out.push((rel, text));
    }
    Ok(out)
}

/// Visits every `#[test]` function in `text`, passing its collected attributes,
/// function name, and full function body to `visit`.
pub(crate) fn for_each_test_fn(text: &str, mut visit: impl FnMut(&[&str], String, &str)) {
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed == "#[test]" {
            let mut attrs = Vec::new();
            let mut back = i;
            while back > 0 {
                back -= 1;
                let prev = lines[back].trim();
                if prev.starts_with("#[") {
                    attrs.push(prev);
                } else {
                    break;
                }
            }
            let mut j = i + 1;
            let mut fn_name = None;
            while j < lines.len() {
                let line = lines[j].trim();
                if line.starts_with("#[") || line.is_empty() || line.starts_with("//") {
                    if line.starts_with("#[") {
                        attrs.push(line);
                    }
                    j += 1;
                    continue;
                }
                fn_name = parse_fn_name(line);
                break;
            }

            if let Some(name) = fn_name {
                let (body, end_idx) = extract_fn_body(&lines, j);
                visit(&attrs, name, &body);
                i = end_idx + 1;
                continue;
            }
        }
        i += 1;
    }
}

/// Scans every Rust file under `crates/` and `xtask/` for timing tests.
pub fn scan_workspace_timing_tests(root: &Path) -> Result<Vec<ScannedTimingTest>, String> {
    let mut out = Vec::new();
    for (rel, text) in collect_workspace_rs_sources(root)? {
        out.extend(scan_timing_tests_in_source(&rel, &text));
    }
    Ok(out)
}

/// Scans one Rust source file's text and returns every `#[test]` function that
/// invokes a wall clock, CPU stopwatch, or ratio-timing harness.
pub fn scan_timing_tests_in_source(file: &str, text: &str) -> Vec<ScannedTimingTest> {
    let mut out = Vec::new();
    for_each_test_fn(text, |attrs, name, body| {
        if body_uses_timing(body) {
            let ignored_realtime_budget = attrs
                .iter()
                .any(|a| a.contains("ignore") && a.contains("realtime_budget"));
            let uses_ratio_harness = body_uses_ratio_harness(body);
            let asserts_fixed_wall_clock = body_asserts_fixed_wall_clock(body);
            out.push(ScannedTimingTest {
                file: file.to_string(),
                test: name,
                ignored_realtime_budget,
                uses_ratio_harness,
                asserts_fixed_wall_clock,
            });
        }
    });
    out
}

/// Reports any discovered timing test missing from `inventory`, as well as any
/// stale `inventory` entry that no longer exists in `scanned`.
pub fn find_uninventoried_timing_tests(
    scanned: &[ScannedTimingTest],
    inventory: &[InventoryEntry],
) -> Vec<String> {
    let mut issues = Vec::new();
    for found in scanned {
        let matched = inventory
            .iter()
            .any(|e| e.file == found.file && e.test == found.test);
        if !matched {
            issues.push(format!(
                "uninventoried timing test: {} :: {}",
                found.file, found.test
            ));
        }
    }
    for entry in inventory {
        let present = scanned
            .iter()
            .any(|s| s.file == entry.file && s.test == entry.test);
        if !present {
            issues.push(format!(
                "stale inventory entry (no matching timing test): {} :: {}",
                entry.file, entry.test
            ));
        }
    }
    issues
}

/// Reports every regression guard that still asserts fixed wall-clock ms/s
/// instead of a same-run ratio, and every real-time budget missing its serial
/// `#[ignore = "realtime_budget"]` attribute.
pub fn find_absolute_ms_regression_guards(
    scanned: &[ScannedTimingTest],
    inventory: &[InventoryEntry],
) -> Vec<String> {
    let mut violations = Vec::new();
    for entry in inventory {
        let Some(found) = scanned
            .iter()
            .find(|s| s.file == entry.file && s.test == entry.test)
        else {
            continue;
        };
        match entry.kind {
            TimingKind::SameRunRatio => {
                if found.asserts_fixed_wall_clock {
                    violations.push(format!(
                        "{} :: {} still asserts a fixed wall-clock limit instead of a same-run ratio",
                        entry.file, entry.test
                    ));
                }
                if !found.uses_ratio_harness {
                    violations.push(format!(
                        "{} :: {} is marked SameRunRatio but does not call a ratio harness",
                        entry.file, entry.test
                    ));
                }
                if found.ignored_realtime_budget {
                    violations.push(format!(
                        "{} :: {} is a SameRunRatio regression guard and should not be #[ignore = \"realtime_budget\"]",
                        entry.file, entry.test
                    ));
                }
            }
            TimingKind::RealtimeBudget => {
                if !found.ignored_realtime_budget {
                    violations.push(format!(
                        "{} :: {} is a RealtimeBudget and must carry #[ignore = \"realtime_budget\"] for serial execution",
                        entry.file, entry.test
                    ));
                }
            }
            TimingKind::PrintOnly => {
                if found.asserts_fixed_wall_clock {
                    violations.push(format!(
                        "{} :: {} is marked PrintOnly but asserts a fixed wall-clock limit",
                        entry.file, entry.test
                    ));
                }
            }
            TimingKind::ClockUnitTest => {}
        }
    }
    violations
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("reading {}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if name == "target" || name.starts_with('.') {
                continue;
            }
            collect_rs(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn parse_fn_name(line: &str) -> Option<String> {
    let line = line.strip_prefix("pub ").unwrap_or(line);
    let line = line.strip_prefix("async ").unwrap_or(line);
    let rest = line.strip_prefix("fn ")?;
    let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_'))?;
    if end == 0 {
        return None;
    }
    Some(rest[..end].to_string())
}

fn extract_fn_body(lines: &[&str], start_line: usize) -> (String, usize) {
    let mut body = String::new();
    let mut depth = 0i32;
    let mut opened = false;
    let mut idx = start_line;
    while idx < lines.len() {
        let line = lines[idx];
        body.push_str(line);
        body.push('\n');
        let (opens, closes) = count_braces_outside_literals(line);
        if opens > 0 {
            opened = true;
        }
        depth += opens - closes;
        if opened && depth <= 0 {
            break;
        }
        idx += 1;
    }
    (body, idx)
}

fn count_braces_outside_literals(line: &str) -> (i32, i32) {
    let mut opens = 0;
    let mut closes = 0;
    let mut chars = line.chars().peekable();
    let mut in_str = false;
    while let Some(c) = chars.next() {
        if in_str {
            match c {
                '\\' => {
                    chars.next();
                }
                '"' => in_str = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '/' if chars.peek() == Some(&'/') => break,
            '\'' => {
                let mut look = chars.clone();
                let first = look.next();
                let second = look.next();
                if first == Some('\\') {
                    chars.next();
                    chars.next();
                    if chars.peek() == Some(&'\'') {
                        chars.next();
                    }
                } else if second == Some('\'') {
                    chars.next();
                    chars.next();
                }
            }
            '{' => opens += 1,
            '}' => closes += 1,
            _ => {}
        }
    }
    (opens, closes)
}

fn strip_line_comments(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    for line in body.lines() {
        let mut chars = line.chars().peekable();
        let mut in_str = false;
        while let Some(c) = chars.next() {
            if in_str {
                out.push(c);
                if c == '\\' {
                    if let Some(next) = chars.next() {
                        out.push(next);
                    }
                } else if c == '"' {
                    in_str = false;
                }
                continue;
            }
            if c == '"' {
                in_str = true;
                out.push(c);
            } else if c == '/' && chars.peek() == Some(&'/') {
                break;
            } else {
                out.push(c);
            }
        }
        out.push('\n');
    }
    out
}

/// Scans every Rust file under `crates/` and `xtask/` for frame-time or
/// step-time tests that divide an elapsed wall-clock total by a frame/step
/// count and assert on the resulting average instead of raw per-frame p99/max.
pub fn scan_workspace_averaged_frame_time_tests(root: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for (rel, text) in collect_workspace_rs_sources(root)? {
        out.extend(scan_averaged_frame_time_tests_in_source(&rel, &text));
    }
    Ok(out)
}

/// Scans one Rust source file's text and returns every `#[test]` function that
/// asserts on an averaged frame/step duration (elapsed total divided by a
/// frame or step count).
pub fn scan_averaged_frame_time_tests_in_source(file: &str, text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for_each_test_fn(text, |_attrs, name, body| {
        if body_asserts_averaged_frame_time(body) {
            out.push(format!("{file} :: {name}"));
        }
    });
    out
}

fn body_uses_timing(body: &str) -> bool {
    let code = strip_line_comments(body);
    code.contains("Instant::now(")
        || code.contains("CpuStopwatch::start(")
        || code.contains("measure_interleaved_ratio(")
        || code.contains("measure_step_cost_ratio(")
        || code.contains("FramePacingStats::record(")
        || code.contains("frame_costs(")
}

fn body_asserts_averaged_frame_time(body: &str) -> bool {
    let code = strip_line_comments(body);
    if !body_asserts_fixed_wall_clock(&code) {
        return false;
    }
    let compact: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
    let divides_elapsed = compact.contains(".elapsed()")
        && [
            "/ f64::from(frames)",
            "/ frames as f64",
            "/ (frames as f64)",
            "/ FRAMES as f64",
            "/ (FRAMES as f64)",
            "/ f64::from(steps)",
            "/ steps as f64",
            "/ (steps as f64)",
            "/ STEPS as f64",
            "/ (STEPS as f64)",
            "/ count as f64",
            "/ n as f64",
        ]
        .iter()
        .any(|pat| compact.contains(pat));
    let asserts_avg_var = compact.contains("assert!(")
        && (compact.contains("avg_ms")
            || compact.contains("mean_ms")
            || compact.contains("average_ms"));
    divides_elapsed || asserts_avg_var
}

fn body_uses_ratio_harness(body: &str) -> bool {
    let code = strip_line_comments(body);
    code.contains("measure_interleaved_ratio(")
        || code.contains("measure_step_cost_ratio(")
        || code.contains("check_ratio_budget(")
        || code.contains("check_step_cost_ratio(")
        || code.contains("p99_ratio(")
}

fn body_asserts_fixed_wall_clock(body: &str) -> bool {
    let code = strip_line_comments(body);
    if !(code.contains("Instant::now(") || code.contains(".elapsed()")) {
        return false;
    }
    // Any assertion comparing a wall-clock variable against a numeric literal
    // (rather than `> 0.0` finiteness) indicates an absolute wall-clock limit.
    let compact: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut rest = compact.as_str();
    while let Some(pos) = rest.find("assert!(") {
        let after = &rest[pos + "assert!(".len()..];
        let end = after.find(';').unwrap_or(after.len());
        let expr = &after[..end];
        let mentions_time_var = [
            "ms <=",
            "ms <",
            "elapsed_ms <=",
            "elapsed_ms <",
            "per_step_ms <=",
            "per_frame_ms <=",
            "avg_ms <=",
            "best_ms <=",
            "projected_1000_s <=",
            "elapsed <=",
            "budget_ms",
            "BUDGET_MS",
        ]
        .iter()
        .any(|pat| expr.contains(pat));
        if mentions_time_var {
            return true;
        }
        rest = after;
    }
    false
}
