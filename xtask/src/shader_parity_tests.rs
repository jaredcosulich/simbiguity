use repo_rules::json;

use super::*;

fn s(args: &[&str]) -> Vec<String> {
    args.iter().map(|v| (*v).to_string()).collect()
}

/// `parse_frames_csv` splits comma-separated TAA frame integers and rejects
/// empty strings or non-numeric entries.
#[test]
fn parse_frames_csv_parses_valid_lists_and_rejects_bad_input() {
    assert_eq!(parse_frames_csv("0,7,16").unwrap(), vec![0, 7, 16]);
    assert_eq!(parse_frames_csv(" 3 , 12 ").unwrap(), vec![3, 12]);
    assert!(parse_frames_csv("").is_err());
    assert!(parse_frames_csv("   ").is_err());
    assert!(parse_frames_csv("0,nope").is_err());
}

/// `parse_shadow_filter_args` applies defaults, parses every supported flag,
/// and rejects missing values, out-of-range numbers, or unknown flags.
#[test]
fn parse_shadow_filter_args_handles_defaults_flags_and_errors() {
    assert_eq!(
        parse_shadow_filter_args(&[]).unwrap(),
        ShadowFilterRefConfig::default()
    );
    let parsed = parse_shadow_filter_args(&s(&[
        "--size",
        "32",
        "--angle",
        "45",
        "--frames",
        "0,5,16",
        "--soft-radius",
        "4.5",
        "--sun-light-size",
        "0.01",
    ]))
    .unwrap();
    assert_eq!(parsed.size, 32);
    assert_eq!(parsed.edge_angle_deg, 45.0);
    assert_eq!(parsed.frames, vec![0, 5, 16]);
    assert_eq!(parsed.soft_radius, 4.5);
    assert_eq!(parsed.sun_light_size, 0.01);

    for bad in [
        &["--size", "0"][..],
        &["--size"][..],
        &["--angle", "NaN"][..],
        &["--frames", ""][..],
        &["--soft-radius", "-1"][..],
        &["--sun-light-size", "-0.1"][..],
        &["--bogus"][..],
    ] {
        assert!(
            parse_shadow_filter_args(&s(bad)).is_err(),
            "expected error for {bad:?}"
        );
    }
}

/// `parse_shadow_cascades_args` defaults to `DEFAULT_CASCADE_ATLAS_SIZE`,
/// accepts even sizes >= 32, and rejects odd, too-small, or unknown flags.
#[test]
fn parse_shadow_cascades_args_validates_atlas_size() {
    assert_eq!(
        parse_shadow_cascades_args(&[]).unwrap(),
        DEFAULT_CASCADE_ATLAS_SIZE
    );
    assert_eq!(
        parse_shadow_cascades_args(&s(&["--atlas-size", "64"])).unwrap(),
        64
    );
    for bad in [
        &["--atlas-size", "16"][..],
        &["--atlas-size", "63"][..],
        &["--atlas-size"][..],
        &["--unknown"][..],
    ] {
        assert!(
            parse_shadow_cascades_args(&s(bad)).is_err(),
            "expected error for {bad:?}"
        );
    }
}

/// `tilted_edge_map` builds a balanced two-value distance map (`1.0` vs `FAR`)
/// and handles `size == 0` without panicking.
#[test]
fn tilted_edge_map_splits_blocker_and_far_regions() {
    assert!(tilted_edge_map(0, 0.0).is_empty());
    let map = tilted_edge_map(16, DEFAULT_EDGE_ANGLE_DEG.to_radians());
    assert_eq!(map.len(), 16 * 16);
    let blockers = map.iter().filter(|&&d| d == 1.0).count();
    let open = map.iter().filter(|&&d| d == FAR).count();
    assert_eq!(blockers + open, map.len());
    assert!(blockers > 64 && open > 64);
}

/// `compute_shadow_filter_ref` computes exact Rust `filter_lit_fraction` grids
/// where frame `16` wraps identically to frame `0` and the all-dark interior
/// evaluates to `0.0`.
#[test]
fn compute_shadow_filter_ref_matches_rust_reference_and_wraps_frame_16() {
    let cfg = ShadowFilterRefConfig {
        size: 16,
        frames: vec![0, 7, 16],
        ..ShadowFilterRefConfig::default()
    };
    let data = compute_shadow_filter_ref(&cfg);
    assert_eq!(data.edge_map.len(), 16 * 16);
    assert_eq!(data.all_dark_map, vec![1.0f32; 16 * 16]);
    assert_eq!(data.soft_grids.len(), 3);
    assert_eq!(data.soft_grids[0].0, 0);
    assert_eq!(data.soft_grids[2].0, 16);
    assert_eq!(data.soft_grids[0].1, data.soft_grids[2].1);
    assert_ne!(data.soft_grids[0].1, data.soft_grids[1].1);

    let center_idx = 8 * 16 + 8;
    assert_eq!(data.all_dark_grid[center_idx], 0.0);
    let direct_grid = evaluate_shadow_filter_grid(
        &data.edge_map,
        16,
        cfg.soft_radius,
        7,
        cfg.receiver_distance,
    );
    assert_eq!(direct_grid, data.soft_grids[1].1);
    let expected_center = filter_lit_fraction(
        &data.edge_map,
        16,
        [8.5 / 16.0, 8.5 / 16.0],
        cfg.soft_radius,
        shadow_rotation_angle(8.5, 8.5, 7),
        cfg.receiver_distance,
        true,
    );
    assert!((data.soft_grids[1].1[center_idx] - expected_center).abs() <= 1e-12);
}

/// `format_shadow_filter_json` and `run_to_json` emit valid JSON containing
/// the expected metadata, maps, and frame grids.
#[test]
fn format_shadow_filter_json_emits_valid_json_payload() {
    let raw = run_to_json(&s(&["shadow-filter", "--size", "8", "--frames", "0,16"])).unwrap();
    let cfg = ShadowFilterRefConfig {
        size: 8,
        frames: vec![0, 16],
        ..ShadowFilterRefConfig::default()
    };
    assert_eq!(raw, shadow_filter_reference_json(&cfg));
    let parsed = json::parse(&raw).expect("shadow-filter output must be valid JSON");
    assert_eq!(
        parsed.get("target").and_then(json::Json::as_str),
        Some("shadow-filter")
    );
    assert_eq!(
        parsed.get("source").and_then(json::Json::as_str),
        Some("crates/simbiguity-render/src/shadow_filter.rs")
    );
    assert_eq!(parsed.get("size").and_then(json::Json::as_f64), Some(8.0));
    let soft0 = parsed
        .get("grids")
        .and_then(|g| g.get("soft"))
        .and_then(|s| s.get("0"))
        .map(json::Json::items)
        .expect("soft frame 0 grid");
    assert_eq!(soft0.len(), 64);
}

/// `compute_shadow_cascades_ref` and `format_shadow_cascades_json` emit 3
/// cascades with distinct probes mapping to quadrants 0, 1, and 2, and
/// `select_cascade_for_point` returns `None` outside every cascade.
#[test]
fn shadow_cascades_ref_selects_all_three_cascades_and_formats_json() {
    let data = compute_shadow_cascades_ref(128);
    assert_eq!(data.atlas_size, 128);
    assert_eq!(data.quadrant_size, 64);
    assert_eq!(data.probes.len(), CASCADE_COUNT);
    for (k, probe) in data.probes.iter().enumerate() {
        assert_eq!(probe.expected_cascade, k);
        assert_eq!(find_cascade_probe(&data.cascades, k), probe.point);
        assert_eq!(
            select_cascade_for_point(&data.cascades, probe.point),
            Some(k)
        );
    }
    assert_eq!(
        select_cascade_for_point(&data.cascades, Vec3::new(10_000.0, 2.0, 10_000.0)),
        None
    );

    let raw = format_shadow_cascades_json(&data);
    assert_eq!(raw, shadow_cascades_reference_json(128));
    let parsed = json::parse(&raw).expect("shadow-cascades output must be valid JSON");
    assert_eq!(
        parsed.get("target").and_then(json::Json::as_str),
        Some("shadow-cascades")
    );
    assert_eq!(
        parsed
            .get("matrices")
            .map(json::Json::items)
            .map(<[json::Json]>::len),
        Some(3)
    );
    assert_eq!(
        parsed
            .get("probes")
            .map(json::Json::items)
            .map(<[json::Json]>::len),
        Some(3)
    );
}

/// `run_to_json` returns actionable usage/error messages when the target is
/// omitted or unrecognized.
#[test]
fn run_to_json_rejects_missing_or_unknown_target() {
    assert!(run_to_json(&[]).unwrap_err().contains("usage:"));
    assert!(run_to_json(&s(&["bogus"]))
        .unwrap_err()
        .contains("unknown shader-parity-ref target `bogus`"));
}
