//! Descartes' rainbow evaluator for the Lenses & Mirrors demo's **Raindrop**
//! bench. Traces a meridional fan of red, green, and blue sunlight rays through
//! a spherical water drop using [`simbiguity_optics::droplet`], finds the
//! minimum-deviation rainbow angles directly from the tracer, and renders a sky
//! strip + histogram plot via [`super::raindrop_sky`].

use alloc::vec::Vec;
use core::f64::consts::TAU;
use simbiguity_math::float;
use simbiguity_optics::droplet::{
    antisolar_angle_deg, rainbow_angle, trace_droplet, trace_droplet_ray,
};
use simbiguity_optics::{OpticsError, WATER_DISPERSION_RGB};

use super::eval::{begin_output, finish_header, push_marker, push_seg, HEADER_LEN};
use super::raindrop_sky::{build_rgb_histograms, render_sky_strip};
use super::render::{VIEW_H, VIEW_W};
use super::LensesSession;

const PRIMARY_IMPACTS: [f64; 7] = [0.25, 0.45, 0.62, 0.76, 0.8598, 0.92, 0.965];
const SECONDARY_IMPACTS: [f64; 7] = [0.55, 0.72, 0.84, 0.91, 0.9499, 0.975, 0.99];
const CAUSTIC_INDEX: usize = 4;

/// Traced primary/secondary RGB rainbow angles and Descartes comparison metrics.
struct RaindropMetrics {
    primary_r: f64,
    primary_g: f64,
    primary_b: f64,
    secondary_r: f64,
    secondary_g: f64,
    secondary_b: f64,
    alexander_band: f64,
    descartes_primary_g: f64,
    descartes_secondary_g: f64,
    imp1_g: f64,
    imp2_g: f64,
    textbook_primary: f64,
}

/// Finds `(impact, min_deviation_deg)` of `trace_droplet(b, n, k)` on `(0, 1)`
/// via golden-section search without consulting the closed-form formula.
fn trace_min_deviation(n: f64, k: u32) -> Result<(f64, f64), OpticsError> {
    let inv_phi = 0.5 * (float::sqrt(5.0) - 1.0);
    let mut a = 0.05;
    let mut b = 0.999;
    let mut c = b - inv_phi * (b - a);
    let mut d = a + inv_phi * (b - a);
    let mut fc = trace_droplet(c, n, k)?;
    let mut fd = trace_droplet(d, n, k)?;
    for _ in 0..72 {
        if fc < fd {
            b = d;
            d = c;
            fd = fc;
            c = b - inv_phi * (b - a);
            fc = trace_droplet(c, n, k)?;
        } else {
            a = c;
            c = d;
            fc = fd;
            d = a + inv_phi * (b - a);
            fd = trace_droplet(d, n, k)?;
        }
    }
    let mid = 0.5 * (a + b);
    let dev = trace_droplet(mid, n, k)?;
    Ok((mid, dev))
}

/// Computes traced primary and secondary RGB rainbow metrics plus Descartes
/// closed-form checks for green light (`546 nm`).
fn compute_raindrop_metrics() -> Result<RaindropMetrics, OpticsError> {
    let [n_r, n_g, n_b] = WATER_DISPERSION_RGB;

    let (_, dev1_r) = trace_min_deviation(n_r, 1)?;
    let (imp1_g, dev1_g) = trace_min_deviation(n_g, 1)?;
    let (_, dev1_b) = trace_min_deviation(n_b, 1)?;
    let (_, dev2_r) = trace_min_deviation(n_r, 2)?;
    let (imp2_g, dev2_g) = trace_min_deviation(n_g, 2)?;
    let (_, dev2_b) = trace_min_deviation(n_b, 2)?;
    let (_, dev_textbook) = trace_min_deviation(4.0 / 3.0, 1)?;

    let primary_g = antisolar_angle_deg(dev1_g);
    let secondary_g = antisolar_angle_deg(dev2_g);

    Ok(RaindropMetrics {
        primary_r: antisolar_angle_deg(dev1_r),
        primary_g,
        primary_b: antisolar_angle_deg(dev1_b),
        secondary_r: antisolar_angle_deg(dev2_r),
        secondary_g,
        secondary_b: antisolar_angle_deg(dev2_b),
        alexander_band: secondary_g - primary_g,
        descartes_primary_g: rainbow_angle(n_g, 1)?,
        descartes_secondary_g: rainbow_angle(n_g, 2)?,
        imp1_g,
        imp2_g,
        textbook_primary: antisolar_angle_deg(dev_textbook),
    })
}

/// Pushes a 48-segment polygonal circle outline for the unit droplet.
#[inline(never)]
fn push_droplet_outline(out: &mut Vec<f64>) {
    const STEPS: usize = 48;
    let mut prev_x = 1.0;
    let mut prev_y = 0.0;
    for i in 1..=STEPS {
        let ang = TAU * (i as f64 / STEPS as f64);
        let (s, c) = float::sin_cos(ang);
        push_seg(out, prev_x, prev_y, c, s, 1, 0);
        prev_x = c;
        prev_y = s;
    }
}

/// Traces and pushes the incoming white sunlight fan and RGB internal + exit
/// segments for `k` internal reflections.
#[inline(never)]
fn push_raindrop_fan(out: &mut Vec<f64>, k: u32, x_min: f64) -> Result<(), OpticsError> {
    let impacts = if k == 1 {
        &PRIMARY_IMPACTS
    } else {
        &SECONDARY_IMPACTS
    };

    for (idx, &impact) in impacts.iter().enumerate() {
        let entry_x = -float::sqrt((1.0 - impact * impact).max(0.0));
        push_seg(out, x_min + 0.1, impact, entry_x, impact, 14, 0);

        let style = if idx == CAUSTIC_INDEX { 2 } else { 0 };
        for (c, &n_c) in WATER_DISPERSION_RGB.iter().enumerate() {
            let ray = trace_droplet_ray(impact, n_c, k)?;
            let kind = 11 + c as u32;
            for pair in ray.vertices.windows(2) {
                if let [p0, p1] = pair {
                    push_seg(out, p0.x, p0.y, p1.x, p1.y, kind, 0);
                }
            }
            if let Some(&p_exit) = ray.vertices.last() {
                let end = p_exit + ray.exit_direction * 1.55;
                push_seg(out, p_exit.x, p_exit.y, end.x, end.y, kind, style);
            }
        }
    }
    Ok(())
}

/// Evaluates Descartes' rainbow raindrop bench into `out` and `rgba`.
#[inline(never)]
pub(super) fn eval_raindrop(
    s: &LensesSession,
    out: &mut Vec<f64>,
    rgba: &mut Vec<u8>,
) -> Result<(), OpticsError> {
    let k = s.raindrop_reflections.clamp(1, 2);
    let m = compute_raindrop_metrics()?;

    let x_min = -2.45;
    let x_max = 1.45;
    let y_span = 1.45;

    begin_output(out);
    push_seg(out, x_min + 0.08, 0.0, x_max - 0.08, 0.0, 0, 0);
    push_droplet_outline(out);
    push_raindrop_fan(out, k, x_min)?;

    let seg_end = out.len();
    push_marker(out, 0.0, 0.0, 2, k as f64);
    let label_y = if k == 1 { -1.18 } else { 1.18 };
    let active_angle = if k == 1 { m.primary_g } else { m.secondary_g };
    push_marker(out, -1.65, label_y, 9, active_angle);

    let seg_count = ((seg_end - HEADER_LEN) / 6) as f64;
    let marker_count = ((out.len() - seg_end) / 4) as f64;
    finish_header(
        out,
        &[
            3.0,
            m.primary_r,
            m.primary_g,
            m.primary_b,
            m.secondary_r,
            m.secondary_g,
            m.secondary_b,
            m.alexander_band,
            m.descartes_primary_g,
            m.descartes_secondary_g,
            m.imp1_g,
            m.imp2_g,
            m.textbook_primary,
            k as f64,
            m.primary_r - m.primary_b,
            x_min,
            x_max,
            -y_span,
            y_span,
            VIEW_W as f64,
            VIEW_H as f64,
            1.0,
            seg_count,
            marker_count,
        ],
    );

    let hist1 = build_rgb_histograms(1)?;
    let hist2 = build_rgb_histograms(2)?;
    render_sky_strip(&hist1, &hist2, rgba);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `compute_raindrop_metrics` reproduces Descartes' primary, secondary,
    /// textbook, and Alexander's band angles directly from ray tracing.
    #[test]
    fn compute_raindrop_metrics_matches_descartes_values() {
        let m = compute_raindrop_metrics().unwrap();
        assert!((m.textbook_primary - 42.0297).abs() <= 1e-3);
        assert!((m.primary_r - 42.3698).abs() <= 1e-3);
        assert!((m.primary_g - 41.7882).abs() <= 1e-3);
        assert!((m.primary_b - 41.0710).abs() <= 1e-3);
        assert!((m.secondary_g - 51.4136).abs() <= 1e-3);
        assert!((m.alexander_band - 9.6255).abs() <= 1e-3);
        assert!((m.primary_g - m.descartes_primary_g).abs() <= 1e-6);
        assert!((m.secondary_g - m.descartes_secondary_g).abs() <= 1e-6);
        assert!((m.imp1_g - 0.859801).abs() <= 1e-4);
    }

    /// `push_raindrop_fan` emits incoming white rays plus `k + 2` segments per
    /// RGB ray for each of the 7 impact heights.
    #[test]
    fn push_raindrop_fan_emits_expected_segment_counts_for_primary_and_secondary() {
        for k in [1u32, 2u32] {
            let mut buf = Vec::new();
            push_raindrop_fan(&mut buf, k, -2.45).unwrap();
            let segs = buf.len() / 6;
            // 7 incoming + 7 * 3 * ((k + 1) internal chords + 1 exit ray)
            let expected = 7 + 7 * 3 * (k as usize + 2);
            assert_eq!(segs, expected, "segment count mismatch for k={k}");
        }
    }
}
