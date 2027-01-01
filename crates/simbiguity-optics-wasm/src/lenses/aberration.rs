//! Exact edge-ray spherical-aberration evaluator for the Lenses & Mirrors
//! magnifying-glass bench. Traces five collimated Snell rays across the
//! aperture of a thick singlet (flat-first, curved-first, or best-form) and
//! packs the lens outline, marginal rays, and Seidel readout into `OUT_F64`.

use alloc::vec::Vec;
use simbiguity_math::{float, Vec2};
use simbiguity_optics::lens::magnifier;
use simbiguity_optics::trace::{axis_crossing, trace_surface};
use simbiguity_optics::{
    best_form_radii, best_form_shape_q, longitudinal_spherical_aberration,
    seidel_spherical_coefficient, ExactRay, OpticsError, Surface,
};

use super::eval::{begin_output, finish_header, push_marker, push_seg, HEADER_LEN};
use super::render::{render_magnifier_view, VIEW_H, VIEW_W};
use super::LensesSession;

const N_GLASS: f64 = 1.5;
const RAY_FRACS: [f64; 5] = [-1.0, -0.5, 0.0, 0.5, 1.0];

/// Returns the axial `z` coordinate of a spherical (or flat) surface at ray
/// height `y`, used to draw the lens cross-section outline.
fn surface_z_at(z_vertex: f64, radius: f64, y: f64) -> f64 {
    if radius.is_infinite() {
        return z_vertex;
    }
    let sag = float::abs(radius) - float::sqrt((radius * radius - y * y).max(0.0));
    if radius > 0.0 {
        z_vertex + sag
    } else {
        z_vertex - sag
    }
}

/// Builds the two refracting surfaces and Coddington shape factor `q` for the
/// selected singlet form (`0 = flat-first`, `1 = curved-first`, `2 = best-form`).
fn singlet_surfaces_and_shape(
    n: f64,
    focal_length: f64,
    thickness: f64,
    lens_form: u32,
) -> ([Surface; 2], f64) {
    let (r1, r2, shape_q) = match lens_form {
        1 => ((n - 1.0) * focal_length, f64::INFINITY, 1.0),
        2 => {
            let (br1, br2) = best_form_radii(n, focal_length);
            (br1, br2, best_form_shape_q(n))
        }
        _ => (f64::INFINITY, -(n - 1.0) * focal_length, -1.0),
    };
    let surfaces = [
        Surface {
            z: 0.0,
            radius: r1,
            n_before: 1.0,
            n_after: n,
        },
        Surface {
            z: thickness,
            radius: r2,
            n_before: n,
            n_after: 1.0,
        },
    ];
    (surfaces, shape_q)
}

/// Pushes a polygonal cross-section outline for the thick lens bounded by
/// `s0` and `s1` across `[-half_h, +half_h]`.
#[inline(never)]
fn push_lens_outline(out: &mut Vec<f64>, s0: Surface, s1: Surface, half_h: f64) {
    const STEPS: usize = 8;
    let mut prev_y = -half_h;
    let mut prev_z0 = surface_z_at(s0.z, s0.radius, prev_y);
    let mut prev_z1 = surface_z_at(s1.z, s1.radius, prev_y);
    push_seg(out, prev_z0, prev_y, prev_z1, prev_y, 1, 0);
    for i in 1..=STEPS {
        let y = -half_h + (2.0 * half_h) * (i as f64 / STEPS as f64);
        let z0 = surface_z_at(s0.z, s0.radius, y);
        let z1 = surface_z_at(s1.z, s1.radius, y);
        push_seg(out, prev_z0, prev_y, z0, y, 1, 0);
        push_seg(out, prev_z1, prev_y, z1, y, 1, 0);
        prev_y = y;
        prev_z0 = z0;
        prev_z1 = z1;
    }
    push_seg(out, prev_z0, prev_y, prev_z1, prev_y, 1, 0);
}

/// Traces one collimated ray at height `h` through `surfaces`, appends its
/// three kind-10 segments, and returns its exact axial crossing if finite.
#[inline(never)]
fn trace_edge_ray(
    out: &mut Vec<f64>,
    surfaces: &[Surface; 2],
    x_min: f64,
    x_max: f64,
    h: f64,
) -> Result<Option<f64>, OpticsError> {
    let r0 = ExactRay {
        origin: Vec2::new(x_min, h),
        direction: Vec2::new(1.0, 0.0),
    };
    let r1_ray = trace_surface(r0, &surfaces[0])?;
    let r2_ray = trace_surface(r1_ray, &surfaces[1])?;
    let y_end = if float::abs(r2_ray.direction.x) > 1e-12 {
        r2_ray.origin.y + r2_ray.direction.y * (x_max - r2_ray.origin.x) / r2_ray.direction.x
    } else {
        r2_ray.origin.y
    };
    push_seg(out, x_min, h, r1_ray.origin.x, r1_ray.origin.y, 10, 0);
    push_seg(
        out,
        r1_ray.origin.x,
        r1_ray.origin.y,
        r2_ray.origin.x,
        r2_ray.origin.y,
        10,
        0,
    );
    push_seg(out, r2_ray.origin.x, r2_ray.origin.y, x_max, y_end, 10, 0);
    Ok(axis_crossing(r2_ray))
}

/// Evaluates the exact edge-ray spherical-aberration mode of the magnifier
/// bench into `out` and `rgba`.
#[inline(never)]
pub(super) fn eval_magnifier_edge_rays(
    s: &LensesSession,
    out: &mut Vec<f64>,
    rgba: &mut Vec<u8>,
) -> Result<(), OpticsError> {
    let f = s.focal_length;
    let (mag_relaxed, mag_near) = magnifier(f)?;
    let thickness = 0.05 * f;
    let h_max = 0.10 * f;
    let (surfaces, shape_q) = singlet_surfaces_and_shape(N_GLASS, f, thickness, s.lens_form);

    let lsa_m = longitudinal_spherical_aberration(&surfaces, h_max)?;
    let seidel_coeff = seidel_spherical_coefficient(N_GLASS, f, shape_q, -1.0);
    let seidel_lsa_m = seidel_coeff * h_max * h_max;

    let x_min = -0.30 * f;
    let x_max = 1.25 * f;
    let y_span = 1.65 * h_max;

    begin_output(out);
    push_seg(out, x_min, 0.0, x_max, 0.0, 0, 0);
    push_lens_outline(out, surfaces[0], surfaces[1], 1.25 * h_max);

    let mut marginal_focus = thickness + f - lsa_m;
    for &frac in &RAY_FRACS {
        let crossing = trace_edge_ray(out, &surfaces, x_min, x_max, frac * h_max)?;
        if frac == 1.0 {
            if let Some(cross) = crossing {
                marginal_focus = cross;
            }
        }
    }

    let paraxial_focus = marginal_focus + lsa_m;
    let seg_end = out.len();
    push_marker(out, paraxial_focus, 0.0, 1, f);
    push_marker(out, 0.5 * thickness, 0.0, 2, s.lens_form as f64);
    push_marker(out, marginal_focus, 0.0, 8, seidel_coeff);

    let seg_count = ((seg_end - HEADER_LEN) / 6) as f64;
    let marker_count = ((out.len() - seg_end) / 4) as f64;
    finish_header(
        out,
        &[
            0.0,
            f,
            s.object_distance,
            paraxial_focus,
            1.0,
            1.0,
            0.0,
            0.0,
            1.0 / f,
            lsa_m,
            mag_relaxed,
            mag_near,
            h_max,
            lsa_m,
            seidel_lsa_m,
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

    let blur_px = float::clamp_f64((lsa_m / f) * 65.0, 0.0, 4.5);
    render_magnifier_view(mag_relaxed, blur_px, rgba);
    Ok(())
}
