//! Procedural wavefront surface-ring and cutaway-arc geometry.

use std::vec;
use std::vec::Vec;

use simbiguity_math::float::{cos, sin, sqrt};
use simbiguity_render::{Heightfield, Mesh};

use crate::scene3d::geometry::{
    valley_elevation, CRUST_BOTTOM_Y, CUT_Z, DOMAIN_MAX_X, DOMAIN_MIN_X, DOMAIN_MIN_Z,
};

/// Computes surface ring radius `sqrt(R² - depth²)` where a spherical wavefront
/// of radius `wave_radius_km` centred at depth `depth_km` intersects `y = 0`.
pub fn surface_ring_radius_km(wave_radius_km: f64, depth_km: f64) -> Option<f64> {
    if !wave_radius_km.is_finite() || !depth_km.is_finite() || wave_radius_km <= depth_km.abs() {
        return None;
    }
    Some(sqrt(wave_radius_km * wave_radius_km - depth_km * depth_km))
}

/// Builds a terrain-hugging glowing wavefront ring at radius `radius` around
/// `(cx, cz)`, clipped to the valley domain.
pub(crate) fn build_surface_ring_mesh(
    hf: &impl Heightfield,
    cx: f64,
    cz: f64,
    radius: f64,
    half_width: f64,
    lift: f64,
) -> Mesh {
    if !radius.is_finite() || radius < 0.3 {
        return Mesh::default();
    }
    let segs: usize = 72;
    let r_in = (radius - half_width).max(0.05);
    let r_out = radius + half_width;
    let dx_max = (cx - DOMAIN_MIN_X).abs().max((DOMAIN_MAX_X - cx).abs());
    let dz_max = (cz - DOMAIN_MIN_Z).abs().max((CUT_Z - cz).abs());
    if r_out * r_out > dx_max * dx_max + dz_max * dz_max + 1e-9 {
        return Mesh::default();
    }
    let mut vertices = Vec::with_capacity((segs + 1) * 2 * 6);
    let mut surface = Vec::with_capacity((segs + 1) * 2 * 6);
    let mut indices = Vec::new();

    let mut inside = vec![false; segs + 1];
    for (i, slot) in inside.iter_mut().enumerate() {
        let ang = (i as f64 / segs as f64) * core::f64::consts::TAU;
        let (sa, ca) = (sin(ang), cos(ang));
        let xi = cx + ca * r_in;
        let zi = cz + sa * r_in;
        let xo = cx + ca * r_out;
        let zo = cz + sa * r_out;
        *slot = (DOMAIN_MIN_X..=DOMAIN_MAX_X).contains(&xi)
            && (DOMAIN_MIN_Z..=CUT_Z).contains(&zi)
            && (DOMAIN_MIN_X..=DOMAIN_MAX_X).contains(&xo)
            && (DOMAIN_MIN_Z..=CUT_Z).contains(&zo);

        let cxi = xi.clamp(DOMAIN_MIN_X, DOMAIN_MAX_X);
        let czi = zi.clamp(DOMAIN_MIN_Z, CUT_Z);
        let cxo = xo.clamp(DOMAIN_MIN_X, DOMAIN_MAX_X);
        let czo = zo.clamp(DOMAIN_MIN_Z, CUT_Z);

        let yi = hf.height_at(cxi, czi) + lift;
        let yo = hf.height_at(cxo, czo) + lift;
        let u = i as f32 / segs as f32;

        vertices.extend_from_slice(&[cxi as f32, yi as f32, czi as f32, 0.0, 1.0, 0.0]);
        surface.extend_from_slice(&[u, 0.0, 1.0, 0.0, 0.0, 1.0]);
        vertices.extend_from_slice(&[cxo as f32, yo as f32, czo as f32, 0.0, 1.0, 0.0]);
        surface.extend_from_slice(&[u, 1.0, 1.0, 0.0, 0.0, 1.0]);
    }

    for i in 0..segs {
        if inside[i] || inside[i + 1] {
            let a = (i * 2) as u32;
            let b = a + 1;
            let c = a + 2;
            let d = a + 3;
            indices.extend_from_slice(&[a, c, b, b, c, d, a, b, c, b, d, c]);
        }
    }

    if indices.is_empty() {
        return Mesh::default();
    }
    Mesh {
        vertices,
        indices,
        surface,
    }
}

/// Builds a translucent hemispherical wavefront cross-section arc right on the
/// front cutaway face (`z = CUT_Z + lift`) showing P/S wave expansion from the
/// hypocentre through the layered crust.
pub(crate) fn build_cutaway_arc_mesh(
    cx: f64,
    cy: f64,
    radius: f64,
    half_width: f64,
    z: f64,
) -> Mesh {
    if !radius.is_finite() || radius < 0.25 {
        return Mesh::default();
    }
    let segs: usize = 64;
    let r_in = (radius - half_width).max(0.05);
    let r_out = radius + half_width;
    let dx_max = (cx - DOMAIN_MIN_X).abs().max((DOMAIN_MAX_X - cx).abs());
    let dy_max = (cy - CRUST_BOTTOM_Y).abs().max((10.0 - cy).abs());
    if r_out * r_out > dx_max * dx_max + dy_max * dy_max + 1e-9 {
        return Mesh::default();
    }
    let mut vertices = Vec::with_capacity((segs + 1) * 2 * 6);
    let mut surface = Vec::with_capacity((segs + 1) * 2 * 6);
    let mut indices = Vec::new();
    let mut inside = vec![false; segs + 1];

    for (i, slot) in inside.iter_mut().enumerate() {
        let ang = (i as f64 / segs as f64) * core::f64::consts::TAU;
        let (sa, ca) = (sin(ang), cos(ang));
        let xi = cx + ca * r_in;
        let yi = cy + sa * r_in;
        let xo = cx + ca * r_out;
        let yo = cy + sa * r_out;
        let top_limit = valley_elevation(xo.clamp(DOMAIN_MIN_X, DOMAIN_MAX_X), CUT_Z);
        *slot = (DOMAIN_MIN_X..=DOMAIN_MAX_X).contains(&xo)
            && (CRUST_BOTTOM_Y..=top_limit).contains(&yo);

        let u = i as f32 / segs as f32;
        vertices.extend_from_slice(&[
            xi.clamp(DOMAIN_MIN_X, DOMAIN_MAX_X) as f32,
            yi.clamp(CRUST_BOTTOM_Y, top_limit) as f32,
            z as f32,
            0.0,
            0.0,
            1.0,
        ]);
        surface.extend_from_slice(&[u, 0.0, 1.0, 0.0, 0.0, 1.0]);
        vertices.extend_from_slice(&[
            xo.clamp(DOMAIN_MIN_X, DOMAIN_MAX_X) as f32,
            yo.clamp(CRUST_BOTTOM_Y, top_limit) as f32,
            z as f32,
            0.0,
            0.0,
            1.0,
        ]);
        surface.extend_from_slice(&[u, 1.0, 1.0, 0.0, 0.0, 1.0]);
    }

    for i in 0..segs {
        if inside[i] && inside[i + 1] {
            let a = (i * 2) as u32;
            let b = a + 1;
            let c = a + 2;
            let d = a + 3;
            indices.extend_from_slice(&[a, c, b, b, c, d, a, b, c, b, d, c]);
        }
    }

    if indices.is_empty() {
        return Mesh::default();
    }
    Mesh {
        vertices,
        indices,
        surface,
    }
}
