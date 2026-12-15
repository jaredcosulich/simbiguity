//! JSON readout formatting and cached Newton colour strip for [`FilmsView`].

use std::fmt::Write as _;
use std::string::String;

use simbiguity_core::Simulation;
use simbiguity_films::{
    catenoid_area, catenoid_neck_radius, critical_separation_ratio, film_colour_d65,
    goldschmidt_ratio, two_discs_area, DrainingFilm, Foam2d, SoapMesh, PLATEAU_BORDER_ANGLE_DEG,
    PLATEAU_FILM_ANGLE_DEG,
};
use simbiguity_math::float;

use crate::presets::{SceneKind, BUBBLE_MAX_THICKNESS_NM, CATENOID_RING_RADIUS};
use crate::scene::FilmsView;

/// Precomputes the JSON array literal for the 31-sample Newton interference
/// colour strip (`0..=1500 nm`) once per bubble scene instead of on every step.
pub fn build_newton_strip_json() -> String {
    let mut out = String::with_capacity(512);
    out.push('[');
    for i in 0..=30usize {
        let d_nm = (i as f64 / 30.0) * BUBBLE_MAX_THICKNESS_NM;
        let rgb = film_colour_d65(d_nm, 1.0);
        let disp = |c: f64| {
            let norm = float::clamp_f64(c / 0.085, 0.0, 1.0);
            float::round(float::powf(norm, 1.0 / 2.2) * 255.0) as u8
        };
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "[{:.0},{},{},{}]",
            d_nm,
            disp(rgb[0]),
            disp(rgb[1]),
            disp(rgb[2])
        );
    }
    out.push(']');
    out
}

/// Formats a compact JSON object describing the active scene's live physical
/// readouts, cached Newton colour strip samples, and foam scaling history.
pub fn format_readouts(view: &FilmsView) -> String {
    let mut out = String::with_capacity(1024);
    let _ = write!(
        out,
        "{{\"scene\":\"{}\",\"timeS\":{:.4}",
        view.kind.slug(),
        view.sim_time_s(),
    );

    match view.kind {
        SceneKind::Bubble => {
            if let Some(film) = &view.film {
                write_bubble_readouts(&mut out, film, &view.newton_strip_json);
            }
        }
        SceneKind::Catenoid => {
            if let Some(catenoid) = &view.catenoid {
                write_catenoid_readouts(&mut out, catenoid);
            }
        }
        SceneKind::Plateau => {
            if let Some(plateau) = &view.plateau {
                write_plateau_readouts(&mut out, plateau);
            }
        }
        SceneKind::Foam => {
            if let Some(foam) = &view.foam {
                write_foam_readouts(&mut out, foam, &view.foam_history);
            }
        }
    }

    out.push('}');
    out
}

fn write_bubble_readouts(out: &mut String, film: &DrainingFilm, newton_strip_json: &str) {
    let cap_nm = film.cap_thickness_nm();
    let min_nm = film.min_thickness_nm();
    let max_nm = film.thickness().iter().copied().fold(0.0_f64, f64::max) * 1.0e9;
    let dp_pa = film.pressure_jump();
    let cap_rgb = film_colour_d65(cap_nm, 1.0);
    let t_black = film.time_to_black();
    let _ = write!(
        out,
        ",\"capThicknessNm\":{:.2},\"minThicknessNm\":{:.2},\"maxThicknessNm\":{:.2},\"laplacePressurePa\":{:.3},\"blackFilmFloorNm\":{:.1},\"evaporationNmS\":{:.2},\"isBlack\":{},\"ruptured\":{},\"capRgb\":[{:.4},{:.4},{:.4}]",
        cap_nm,
        min_nm,
        max_nm,
        dp_pa,
        film.params().black_film_nm,
        film.params().evaporation_nm_s,
        if film.time_to_black().is_some() { "true" } else { "false" },
        if film.ruptured() { "true" } else { "false" },
        cap_rgb[0],
        cap_rgb[1],
        cap_rgb[2],
    );
    if let Some(tb) = t_black {
        let _ = write!(out, ",\"timeToBlackS\":{tb:.2}");
    } else {
        out.push_str(",\"timeToBlackS\":null");
    }
    out.push_str(",\"newtonStrip\":");
    out.push_str(newton_strip_json);
}

fn write_catenoid_readouts(out: &mut String, catenoid: &SoapMesh) {
    let (r, h) = catenoid
        .ring_dimensions()
        .unwrap_or((CATENOID_RING_RADIUS, CATENOID_RING_RADIUS));
    let ratio = h / r;
    let neck_ratio = catenoid.neck_radius() / r;
    let analytic_neck = catenoid_neck_radius(r, h).map(|a| a / r);
    let area = catenoid.area();
    let discs = two_discs_area(r);
    let analytic_a = catenoid_area(r, h);
    let _ = write!(
        out,
        ",\"ratio\":{:.4},\"neckRatio\":{:.4},\"pinched\":{},\"area\":{:.4},\"twoDiscsArea\":{:.4},\"goldschmidtRatio\":{:.4},\"criticalRatio\":{:.4}",
        ratio,
        neck_ratio,
        if catenoid.pinched() { "true" } else { "false" },
        area,
        discs,
        goldschmidt_ratio(),
        critical_separation_ratio(),
    );
    if let Some(an) = analytic_neck {
        let _ = write!(out, ",\"analyticNeckRatio\":{an:.4}");
    } else {
        out.push_str(",\"analyticNeckRatio\":null");
    }
    if let Some(aa) = analytic_a {
        let _ = write!(out, ",\"analyticArea\":{aa:.4}");
    } else {
        out.push_str(",\"analyticArea\":null");
    }
}

fn write_plateau_readouts(out: &mut String, plateau: &SoapMesh) {
    let angles = plateau.plateau_angles();
    let mean_film = angles
        .as_ref()
        .map_or(PLATEAU_FILM_ANGLE_DEG, |a| a.mean_film_angle_deg());
    let mean_border = angles
        .as_ref()
        .map_or(PLATEAU_BORDER_ANGLE_DEG, |a| a.mean_border_angle_deg());
    let _ = write!(
        out,
        ",\"filmAngleDeg\":{:.2},\"borderAngleDeg\":{:.2},\"targetFilmDeg\":{:.2},\"targetBorderDeg\":{:.2},\"area\":{:.4},\"relaxSteps\":{}",
        mean_film,
        mean_border,
        PLATEAU_FILM_ANGLE_DEG,
        PLATEAU_BORDER_ANGLE_DEG,
        plateau.area(),
        plateau.state().steps,
    );
}

fn write_foam_readouts(out: &mut String, foam: &Foam2d, foam_history: &[(f64, f64)]) {
    let (mut n_lt6, mut n_eq6, mut n_gt6) = (0usize, 0usize, 0usize);
    for c in foam.cells() {
        if !c.alive {
            continue;
        }
        if c.sides < 6 {
            n_lt6 += 1;
        } else if c.sides == 6 {
            n_eq6 += 1;
        } else {
            n_gt6 += 1;
        }
    }
    let _ = write!(
        out,
        ",\"aliveCells\":{},\"meanArea\":{:.4},\"t1Swaps\":{},\"t2Vanished\":{},\"shrinkingCount\":{},\"hexCount\":{},\"growingCount\":{},\"kappa\":{:.3},\"areaHistory\":[",
        foam.alive_cell_count(),
        foam.mean_area(),
        foam.t1_count(),
        foam.t2_count(),
        n_lt6,
        n_eq6,
        n_gt6,
        foam.params().kappa,
    );
    for (i, &(t, a)) in foam_history.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "[{t:.3},{a:.4}]");
    }
    out.push(']');
}
