//! Physical ground-truth calibration CLI (`xtask ground-truth`) and
//! `site/realism-floor.txt` `deltaE` floor evaluation for the Cornell box and
//! Macbeth ColorChecker Classic benchmarks.

use std::fmt::Write as _;

use simbiguity_reference::{
    evaluate_colorchecker, evaluate_colorchecker_vs_xrite_2014, evaluate_cornell_box,
    evaluate_measured_brdf, measured_brdf_index_by_name, ColorCheckerReport, ColorCheckerRun,
    CornellBoxReport, Illuminant, MeasuredBrdfReport, MEASURED_BRDF_COUNT,
};

use crate::realism_demos::{parse_samples_arg, DemoFloor};
pub use crate::realism_ground_truth_validation::ground_truth_validation_reports;

/// Evaluates a ground-truth calibration target slug from
/// `site/realism-floor.txt`, returning its measured mean CIEDE2000 (ΔE₀₀)
/// error or `None` if `slug` is a regular 3D demo.
pub fn evaluate_ground_truth_target(slug: &str) -> Option<f64> {
    match slug {
        "cornell-box" => {
            let report = evaluate_cornell_box(256, 1);
            Some(report.walls_mean_delta_e)
        }
        "cornell-box-rgbe" => {
            let report = evaluate_cornell_box(256, 1);
            Some(report.walls_mean_delta_e_vs_rgbe)
        }
        "colorchecker-A" => {
            let report = evaluate_colorchecker(Illuminant::A, 16, 1);
            Some(report.pathtrace_spectral.mean_delta_e)
        }
        "colorchecker-D65" => {
            let report = evaluate_colorchecker(Illuminant::D65, 16, 1);
            Some(report.pathtrace_spectral.mean_delta_e)
        }
        "colorchecker-D50-xrite2014" => {
            let report = evaluate_colorchecker_vs_xrite_2014(16, 1);
            Some(report.pathtrace_vs_xrite_2014.mean_delta_e)
        }
        other => {
            let mat_name = other.strip_prefix("measured-brdf-")?;
            let idx = measured_brdf_index_by_name(mat_name)?;
            Some(evaluate_measured_brdf(idx).delta_e_45_0)
        }
    }
}

/// Evaluates a measured-gloss target slug (`measured-brdf-<name>`) and returns
/// its full [`MeasuredBrdfReport`], or `None` for other slugs.
pub fn evaluate_measured_brdf_target(slug: &str) -> Option<MeasuredBrdfReport> {
    let mat_name = slug.strip_prefix("measured-brdf-")?;
    let idx = measured_brdf_index_by_name(mat_name)?;
    Some(evaluate_measured_brdf(idx))
}

/// Checks one `site/realism-floor.txt` entry if `slug` is a ground-truth
/// calibration target, returning `None` for regular 3D demos.
pub fn check_ground_truth_floor(slug: &str, floor: &DemoFloor) -> Option<Result<(), String>> {
    if let Some(report) = evaluate_measured_brdf_target(slug) {
        let mut errs = Vec::new();
        if let Some(limit) = floor.max_log_rmse {
            if report.log_rmse > limit {
                errs.push(format!(
                    "{slug}: log_rmse {:.4} exceeds floor {limit:.4}",
                    report.log_rmse
                ));
            }
        }
        if let Some(limit) = floor.max_delta_e {
            if report.delta_e_45_0 > limit {
                errs.push(format!(
                    "{slug}: deltaE {:.4} exceeds floor {limit:.4}",
                    report.delta_e_45_0
                ));
            }
        }
        return Some(if errs.is_empty() {
            Ok(())
        } else {
            Err(errs.join("\n"))
        });
    }
    let measured_de = evaluate_ground_truth_target(slug)?;
    if let Some(limit) = floor.max_delta_e {
        if measured_de > limit {
            return Some(Err(format!(
                "{slug}: deltaE {measured_de:.4} exceeds floor {limit:.4}"
            )));
        }
    }
    Some(Ok(()))
}

/// Formats a [`CornellBoxReport`] as a human-readable CLI summary.
pub fn format_cornell_report(cb: &CornellBoxReport) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== Cornell Box (published data.html, {} samples/ray × 9 rays/region) ===",
        cb.samples_per_ray
    );
    let _ = writeln!(
        out,
        "Primary surfaces (walls/floor/ceiling) 8-band vs 4nm: mean ΔE00={:.3}, max ΔE00={:.3}, mean rad_err={:.4}, max rad_err={:.4}",
        cb.walls_mean_delta_e,
        cb.walls_max_delta_e,
        cb.walls_mean_radiance_rel_err,
        cb.walls_max_radiance_rel_err,
    );
    let _ = writeln!(
        out,
        "Primary surfaces shade_spectral vs 4nm: mean ΔE00={:.3}, max ΔE00={:.3}; linear-sRGB vs 4nm: mean ΔE00={:.3}, max ΔE00={:.3}",
        cb.walls_shade_spectral_mean_delta_e,
        cb.walls_shade_spectral_max_delta_e,
        cb.walls_linear_srgb_mean_delta_e,
        cb.walls_linear_srgb_max_delta_e
    );
    let _ = writeln!(
        out,
        "Direct vs published box.rgbe (all 5 walls): mean ΔE00={:.3}, max ΔE00={:.3}; primary white surfaces: mean ΔE00={:.3}, max ΔE00={:.3}, rad_err={:.4}",
        cb.walls_mean_delta_e_vs_rgbe,
        cb.walls_max_delta_e_vs_rgbe,
        cb.white_surfaces_mean_delta_e_vs_rgbe,
        cb.white_surfaces_max_delta_e_vs_rgbe,
        cb.white_surfaces_rgbe_rel_err
    );
    let _ = writeln!(
        out,
        "All 11 regions 8-band vs 4nm: mean ΔE00={:.3}, max ΔE00={:.3}",
        cb.all_mean_delta_e, cb.all_max_delta_e
    );
    let _ = writeln!(
        out,
        "Colour bleeding (back wall): near-red ΔE00={:.3} (Δa*={:+.2}, 4nm={:+.2}, box.rgbe={:+.2}); near-green ΔE00={:.3} (Δa*={:+.2}, 4nm={:+.2}, box.rgbe={:+.2})",
        cb.color_bleed.back_wall_red_delta_e,
        cb.color_bleed.back_wall_red_da,
        cb.color_bleed.full_back_wall_red_da,
        cb.color_bleed.rgbe_back_wall_red_da,
        cb.color_bleed.back_wall_green_delta_e,
        cb.color_bleed.back_wall_green_da,
        cb.color_bleed.full_back_wall_green_da,
        cb.color_bleed.rgbe_back_wall_green_da,
    );
    let _ = writeln!(
        out,
        "Colour bleeding (ceiling/floor Δa*): ceiling red={:+.2} green={:+.2}; floor red={:+.2} green={:+.2}",
        cb.color_bleed.ceiling_red_da,
        cb.color_bleed.ceiling_green_da,
        cb.color_bleed.floor_red_da,
        cb.color_bleed.floor_green_da,
    );
    for r in &cb.regions {
        let _ = writeln!(
            out,
            "  {:<22} ΔE8={:6.3} ΔEsh={:6.3} ΔErgb={:6.3} ΔErgbe={:6.3} rad8={:.4} rad_rgbe={:.4} lab8=({:5.1},{:+5.1},{:+5.1})",
            r.name,
            r.delta_e_8band_vs_full,
            r.delta_e_shade_vs_full,
            r.delta_e_rgb_vs_full,
            r.delta_e_8band_vs_rgbe,
            r.radiance_rel_err_8band,
            r.radiance_rel_err_vs_rgbe,
            r.lab_8band.l,
            r.lab_8band.a,
            r.lab_8band.b,
        );
    }
    out
}

fn append_colorchecker_run_line(out: &mut String, label: &str, run: &ColorCheckerRun) {
    let _ = writeln!(
        out,
        "  {label:<30}: mean ΔE00={:.3}, max={:.3} ({}), sat_mean={:.3}, neutral_mean={:.3}",
        run.mean_delta_e,
        run.max_delta_e,
        run.worst_patch,
        run.saturated_mean_delta_e,
        run.neutral_mean_delta_e,
    );
}

/// Formats a [`ColorCheckerReport`] as a human-readable CLI summary.
pub fn format_colorchecker_report(cc: &ColorCheckerReport) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "=== Macbeth ColorChecker Classic (Ohta 1997 / ISO 17321-1) under CIE {} ===",
        cc.illuminant.name()
    );
    append_colorchecker_run_line(
        &mut out,
        "Path tracer (8-band transport)",
        &cc.pathtrace_spectral,
    );
    append_colorchecker_run_line(
        &mut out,
        "Path tracer (shade_spectral)",
        &cc.pathtrace_shade_spectral,
    );
    append_colorchecker_run_line(
        &mut out,
        "Path tracer (linear sRGB)",
        &cc.pathtrace_linear_srgb,
    );
    append_colorchecker_run_line(&mut out, "Live PBR   (shade_spectral)", &cc.live_spectral);
    append_colorchecker_run_line(&mut out, "Live PBR   (linear sRGB)", &cc.live_linear_srgb);
    let _ = writeln!(
        out,
        "  8-band improvement on 12 saturated patches: transport={:+.3} ΔE00, shade_spectral={:+.3} ΔE00, live={:+.3} ΔE00",
        cc.pathtrace_saturated_improvement,
        cc.pathtrace_shade_saturated_improvement,
        cc.live_saturated_improvement
    );
    out
}

/// CLI handler for `cargo run -p xtask -- ground-truth [--samples <n>]`.
///
/// Runs the Cornell box and Macbeth ColorChecker (CIE A and D65) ground-truth
/// validation benchmarks and prints detailed ΔE₀₀, radiance error, and colour
/// bleeding reports.
pub fn ground_truth_cmd(args: &[String]) -> Result<(), String> {
    let mut cornell_samples = 256usize;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--samples" => {
                i += 1;
                cornell_samples = parse_samples_arg(args, i)? as usize;
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }

    let cb = evaluate_cornell_box(cornell_samples, 1);
    print!("{}", format_cornell_report(&cb));

    for ill in [Illuminant::A, Illuminant::D65] {
        let cc = evaluate_colorchecker(ill, 16, 1);
        println!();
        print!("{}", format_colorchecker_report(&cc));
    }

    let xrite = evaluate_colorchecker_vs_xrite_2014(16, 1);
    println!();
    println!("=== X-Rite ColorChecker Classic (post-Nov 2014, CIE D50) ===");
    println!(
        "  Path tracer (8-band vs X-Rite 2014): mean ΔE00={:.3}, max={:.3} ({}), Ohta-vs-X-Rite spread={:.3}",
        xrite.pathtrace_vs_xrite_2014.mean_delta_e,
        xrite.pathtrace_vs_xrite_2014.max_delta_e,
        xrite.pathtrace_vs_xrite_2014.worst_patch,
        xrite.ohta_vs_xrite_2014_spread,
    );

    println!();
    println!("=== Measured Gloss (EPFL RGL isotropic BRDFs vs GGX) ===");
    for i in 0..MEASURED_BRDF_COUNT {
        let r = evaluate_measured_brdf(i);
        println!(
            "  {:<22} ({:<6}): log_rmse={:.4}, deltaE_45_0={:.3}, peak_err={:.1} deg, fit=(rgb=[{:.3},{:.3},{:.3}], rough={:.3}, metal={:.3})",
            r.material_name,
            r.category,
            r.log_rmse,
            r.delta_e_45_0,
            r.peak_angle_error_deg,
            r.fitted_base_color[0],
            r.fitted_base_color[1],
            r.fitted_base_color[2],
            r.fitted_roughness,
            r.fitted_metallic,
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `evaluate_ground_truth_target` returns `None` for non-ground-truth slugs
    /// and finite positive ΔE₀₀ values for ColorChecker calibration targets.
    #[test]
    fn evaluate_ground_truth_target_dispatches_known_and_unknown_slugs() {
        assert_eq!(evaluate_ground_truth_target("flagship-room"), None);
        assert_eq!(evaluate_ground_truth_target("nonexistent"), None);

        let de_a = evaluate_ground_truth_target("colorchecker-A").expect("CIE A target");
        let de_d65 = evaluate_ground_truth_target("colorchecker-D65").expect("CIE D65 target");
        let d50 = evaluate_ground_truth_target("colorchecker-D50-xrite2014").expect("D50");
        let de_gloss = evaluate_ground_truth_target("measured-brdf-ilm-l3-37-dark-green")
            .expect("measured gloss target");
        assert!(de_a > 0.0 && de_a <= 1.50, "unexpected CIE A ΔE00: {de_a}");
        assert!(
            de_d65 > 0.0 && de_d65 <= 1.50,
            "unexpected CIE D65 ΔE00: {de_d65}"
        );
        assert!(
            d50 > 0.0 && d50 <= 2.00,
            "unexpected CIE D50 X-Rite ΔE00: {d50}"
        );
        assert!(
            (0.0..=2.50).contains(&de_gloss),
            "unexpected measured gloss ΔE00: {de_gloss}"
        );
        assert!(evaluate_measured_brdf_target("measured-brdf-laika-ceiling-paint").is_some());
        assert!(evaluate_measured_brdf_target("colorchecker-A").is_none());
    }

    /// `check_ground_truth_floor` ignores regular 3D demos, passes when measured
    /// ΔE₀₀ / `log_rmse` are within their floors, and reports clear failures when exceeded.
    #[test]
    fn check_ground_truth_floor_enforces_delta_e_ceiling() {
        let floor_ok = DemoFloor {
            max_delta_e: Some(2.0),
            ..DemoFloor::default()
        };
        assert!(check_ground_truth_floor("walk", &floor_ok).is_none());
        assert!(matches!(
            check_ground_truth_floor("colorchecker-D65", &floor_ok),
            Some(Ok(()))
        ));

        let floor_tight = DemoFloor {
            max_delta_e: Some(0.01),
            ..DemoFloor::default()
        };
        let err = check_ground_truth_floor("colorchecker-D65", &floor_tight)
            .expect("ground truth slug")
            .expect_err("tight floor must fail");
        assert!(err.contains("colorchecker-D65: deltaE"));
        assert!(err.contains("exceeds floor 0.0100"));

        let brdf_ok = DemoFloor {
            max_log_rmse: Some(0.20),
            max_delta_e: Some(2.50),
            ..DemoFloor::default()
        };
        assert!(matches!(
            check_ground_truth_floor("measured-brdf-ilm-l3-37-dark-green", &brdf_ok),
            Some(Ok(()))
        ));

        let brdf_tight = DemoFloor {
            max_log_rmse: Some(0.01),
            max_delta_e: Some(0.01),
            ..DemoFloor::default()
        };
        let brdf_err = check_ground_truth_floor("measured-brdf-ilm-l3-37-dark-green", &brdf_tight)
            .expect("brdf target")
            .expect_err("tight brdf floor must fail");
        assert!(brdf_err.contains("log_rmse"));
        assert!(brdf_err.contains("deltaE"));
    }

    /// `format_cornell_report` and `format_colorchecker_report` include primary
    /// surface ΔE₀₀, colour bleeding, and saturated-patch improvement lines.
    #[test]
    fn formatters_emit_expected_ground_truth_sections() {
        let cb = evaluate_cornell_box(4, 1);
        let cb_text = format_cornell_report(&cb);
        assert!(cb_text.contains("=== Cornell Box"));
        assert!(cb_text.contains("Colour bleeding (back wall)"));
        assert!(cb_text.contains("left_red_wall"));
        assert!(cb_text.contains("right_green_wall"));

        let cc = evaluate_colorchecker(Illuminant::A, 4, 1);
        let cc_text = format_colorchecker_report(&cc);
        assert!(cc_text.contains("CIE A"));
        assert!(cc_text.contains("Path tracer (8-band transport)"));
        assert!(cc_text.contains("Live PBR   (shade_spectral)"));
        assert!(cc_text.contains("8-band improvement on 12 saturated patches"));
    }

    /// `ground_truth_cmd` rejects unknown flags, missing `--samples` values,
    /// and zero sample counts before running benchmarks.
    #[test]
    fn ground_truth_cmd_rejects_invalid_args() {
        assert!(ground_truth_cmd(&["--unknown".into()]).is_err());
        assert!(ground_truth_cmd(&["--samples".into()]).is_err());
        assert!(ground_truth_cmd(&["--samples".into(), "0".into()]).is_err());
        assert!(ground_truth_cmd(&["--samples".into(), "abc".into()]).is_err());
    }
}
