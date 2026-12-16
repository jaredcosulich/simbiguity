//! Procedural 3D meshes and valley heightfield geometry for the earthquake scene.

use std::vec;
use std::vec::Vec;

use simbiguity_math::float::{cos, sin, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{FnHeightfield, Heightfield, Mesh};

/// World-space domain minimum X bound (km mapped 1:1 to render metres).
pub const DOMAIN_MIN_X: f64 = -20.0;
/// Maximum X extent of the 40 km valley block.
pub const DOMAIN_MAX_X: f64 = 20.0;
/// Back Z edge of the valley block.
pub const DOMAIN_MIN_Z: f64 = -24.0;
/// Front cutaway face Z plane revealing subsurface strata and fault slip.
pub const CUT_Z: f64 = 16.0;
/// Bottom of the cutaway crust block (14 km depth).
pub const CRUST_BOTTOM_Y: f64 = -14.0;

/// Evaluates the sunlit alluvial valley + surrounding foothills heightfield
/// (metres in render space) at `(x, z)`.
pub fn valley_elevation(x: f64, z: f64) -> f64 {
    let vx = ((x - 3.0) / 14.0).abs();
    let vz = (z / 10.5).abs();
    let basin = (vx.max(vz) - 0.72).clamp(0.0, 1.5);
    let hill_base = basin * basin * 2.25;
    let ridge = 0.55 * sin(x * 0.21 + 0.4) * cos(z * 0.19 - 0.2)
        + 0.28 * sin(x * 0.47 - z * 0.38)
        + 0.14 * cos(x * 0.85 + z * 0.72);
    let valley_ripple = 0.08 * sin(x * 0.25) * cos(z * 0.30);
    let h = hill_base * (0.72 + 0.38 * ridge) + valley_ripple * (1.0 - (basin * 0.7).min(1.0));
    h.max(0.0)
}

/// Returns the procedural [`FnHeightfield`] for the valley landscape.
pub fn valley_heightfield() -> FnHeightfield<fn(f64, f64) -> f64> {
    FnHeightfield(valley_elevation)
}

/// Computes surface ring radius `sqrt(R² - depth²)` where a spherical wavefront
/// of radius `wave_radius_km` centred at depth `depth_km` intersects `y = 0`.
pub fn surface_ring_radius_km(wave_radius_km: f64, depth_km: f64) -> Option<f64> {
    if !wave_radius_km.is_finite() || !depth_km.is_finite() || wave_radius_km <= depth_km.abs() {
        return None;
    }
    Some(sqrt(wave_radius_km * wave_radius_km - depth_km * depth_km))
}

/// Returns the render-space visual dimensions `(width, height, depth)` for a
/// building of `storeys` floors.
pub(crate) fn building_dims(storeys: u32) -> (f64, f64, f64) {
    if storeys <= 3 {
        (1.05, 0.75, 1.05)
    } else if storeys <= 10 {
        (1.18, 2.05, 1.18)
    } else {
        (1.32, 5.40, 1.32)
    }
}

/// Builds the valley terrain mesh from `hf` at `grid × grid` vertices.
pub(crate) fn build_terrain_mesh(hf: &impl Heightfield, grid: usize) -> Mesh {
    let n = grid.max(4);
    let mut vertices = Vec::with_capacity(n * n * 6);
    let mut surface = Vec::with_capacity(n * n * 6);
    let mut indices = Vec::with_capacity((n - 1) * (n - 1) * 6);

    let dx = (DOMAIN_MAX_X - DOMAIN_MIN_X) / (n - 1) as f64;
    let dz = (CUT_Z - DOMAIN_MIN_Z) / (n - 1) as f64;

    let mut heights = vec![0.0_f64; n * n];
    for iz in 0..n {
        let z = DOMAIN_MIN_Z + iz as f64 * dz;
        for ix in 0..n {
            let x = DOMAIN_MIN_X + ix as f64 * dx;
            heights[iz * n + ix] = hf.height_at(x, z);
        }
    }

    for iz in 0..n {
        let z = DOMAIN_MIN_Z + iz as f64 * dz;
        let v = iz as f32 / (n - 1) as f32;
        for ix in 0..n {
            let x = DOMAIN_MIN_X + ix as f64 * dx;
            let u = ix as f32 / (n - 1) as f32;
            let y = heights[iz * n + ix];

            let hl = heights[iz * n + ix.saturating_sub(1)];
            let hr = heights[iz * n + (ix + 1).min(n - 1)];
            let hb = heights[iz.saturating_sub(1) * n + ix];
            let hf_v = heights[(iz + 1).min(n - 1) * n + ix];
            let norm = Vec3::new(-(hr - hl) / (2.0 * dx), 1.0, -(hf_v - hb) / (2.0 * dz))
                .normalize()
                .unwrap_or(Vec3::Y);

            vertices.extend_from_slice(&[
                x as f32,
                y as f32,
                z as f32,
                norm.x as f32,
                norm.y as f32,
                norm.z as f32,
            ]);
            surface.extend_from_slice(&[u, v, 1.0, 0.0, 0.0, 1.0]);
        }
    }

    for iz in 0..(n - 1) {
        for ix in 0..(n - 1) {
            let a = (iz * n + ix) as u32;
            let b = a + 1;
            let c = a + n as u32;
            let d = c + 1;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }

    Mesh {
        vertices,
        indices,
        surface,
    }
}

/// Builds the 4 vertical geological cutaway side walls and bottom cap sealing
/// the crust block beneath the terrain down to `CRUST_BOTTOM_Y`.
pub(crate) fn build_crust_block_mesh(hf: &impl Heightfield, segs: usize) -> Mesh {
    let n = segs.max(8);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut surface = Vec::new();

    let mut push_wall = |p0: (f64, f64), p1: (f64, f64), normal: Vec3, tang: Vec3| {
        let base = (vertices.len() / 6) as u32;
        for i in 0..=n {
            let t = i as f64 / n as f64;
            let x = p0.0 + (p1.0 - p0.0) * t;
            let z = p0.1 + (p1.1 - p0.1) * t;
            let top_y = hf.height_at(x, z) + 0.02;
            let u = t as f32;
            vertices.extend_from_slice(&[
                x as f32,
                CRUST_BOTTOM_Y as f32,
                z as f32,
                normal.x as f32,
                normal.y as f32,
                normal.z as f32,
            ]);
            surface.extend_from_slice(&[u, 0.0, tang.x as f32, tang.y as f32, tang.z as f32, 1.0]);
            vertices.extend_from_slice(&[
                x as f32,
                top_y as f32,
                z as f32,
                normal.x as f32,
                normal.y as f32,
                normal.z as f32,
            ]);
            surface.extend_from_slice(&[u, 1.0, tang.x as f32, tang.y as f32, tang.z as f32, 1.0]);
        }
        for i in 0..n {
            let a = base + (i * 2) as u32;
            let b = a + 1;
            let c = a + 2;
            let d = a + 3;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    };

    push_wall(
        (DOMAIN_MIN_X, CUT_Z),
        (DOMAIN_MAX_X, CUT_Z),
        Vec3::Z,
        Vec3::X,
    );
    push_wall(
        (DOMAIN_MAX_X, CUT_Z),
        (DOMAIN_MAX_X, DOMAIN_MIN_Z),
        Vec3::X,
        -Vec3::Z,
    );
    push_wall(
        (DOMAIN_MAX_X, DOMAIN_MIN_Z),
        (DOMAIN_MIN_X, DOMAIN_MIN_Z),
        -Vec3::Z,
        -Vec3::X,
    );
    push_wall(
        (DOMAIN_MIN_X, DOMAIN_MIN_Z),
        (DOMAIN_MIN_X, CUT_Z),
        -Vec3::X,
        Vec3::Z,
    );

    let base = (vertices.len() / 6) as u32;
    let corners = [
        (DOMAIN_MIN_X, DOMAIN_MIN_Z, 0.0f32, 0.0f32),
        (DOMAIN_MAX_X, DOMAIN_MIN_Z, 1.0, 0.0),
        (DOMAIN_MAX_X, CUT_Z, 1.0, 1.0),
        (DOMAIN_MIN_X, CUT_Z, 0.0, 1.0),
    ];
    for &(x, z, u, v) in &corners {
        vertices.extend_from_slice(&[x as f32, CRUST_BOTTOM_Y as f32, z as f32, 0.0, -1.0, 0.0]);
        surface.extend_from_slice(&[u, v, 1.0, 0.0, 0.0, 1.0]);
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);

    Mesh {
        vertices,
        indices,
        surface,
    }
}

/// Builds a subdivided rectangular building tower anchored at local `y = 0`
/// (top at `y = height`) with horizontal shear `(sway_x, sway_z)` linear in
/// height (first lateral mode shape).
pub(crate) fn build_building_mesh(w: f64, h: f64, d: f64, sway_x: f64, sway_z: f64) -> Mesh {
    let tiers: usize = 4;
    let hw = w * 0.5;
    let hd = d * 0.5;
    let mut vertices = Vec::with_capacity((tiers + 1) * 16 * 6 + 24);
    let mut surface = Vec::with_capacity((tiers + 1) * 16 * 6 + 24);
    let mut indices = Vec::with_capacity(tiers * 24 + 6);

    let faces: [([f64; 2], [f64; 2], Vec3, Vec3); 4] = [
        ([-hw, hd], [hw, hd], Vec3::Z, Vec3::X),
        ([hw, hd], [hw, -hd], Vec3::X, -Vec3::Z),
        ([hw, -hd], [-hw, -hd], -Vec3::Z, -Vec3::X),
        ([-hw, -hd], [-hw, hd], -Vec3::X, Vec3::Z),
    ];

    for (p0, p1, norm, tang) in &faces {
        let base = (vertices.len() / 6) as u32;
        for iy in 0..=tiers {
            let frac = iy as f64 / tiers as f64;
            let y = frac * h;
            let sx = sway_x * frac;
            let sz = sway_z * frac;
            for ix in 0..=1 {
                let u = ix as f32;
                let px = if ix == 0 { p0[0] } else { p1[0] } + sx;
                let pz = if ix == 0 { p0[1] } else { p1[1] } + sz;
                vertices.extend_from_slice(&[
                    px as f32,
                    y as f32,
                    pz as f32,
                    norm.x as f32,
                    norm.y as f32,
                    norm.z as f32,
                ]);
                surface.extend_from_slice(&[
                    u,
                    frac as f32,
                    tang.x as f32,
                    tang.y as f32,
                    tang.z as f32,
                    1.0,
                ]);
            }
        }
        for iy in 0..tiers {
            let a = base + (iy * 2) as u32;
            let b = a + 1;
            let c = a + 2;
            let d_idx = a + 3;
            indices.extend_from_slice(&[a, b, d_idx, a, d_idx, c]);
        }
    }

    let base = (vertices.len() / 6) as u32;
    let roof_pts = [
        (-hw + sway_x, hd + sway_z, 0.0f32, 0.0f32),
        (hw + sway_x, hd + sway_z, 1.0, 0.0),
        (hw + sway_x, -hd + sway_z, 1.0, 1.0),
        (-hw + sway_x, -hd + sway_z, 0.0, 1.0),
    ];
    for &(px, pz, u, v) in &roof_pts {
        vertices.extend_from_slice(&[px as f32, h as f32, pz as f32, 0.0, 1.0, 0.0]);
        surface.extend_from_slice(&[u, v, 1.0, 0.0, 0.0, 1.0]);
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);

    Mesh {
        vertices,
        indices,
        surface,
    }
}

/// Builds a front-facing quad on the cutaway plane (`z = CUT_Z + 0.04`) showing
/// the OFC fault stress field and slipping rupture patches.
pub(crate) fn build_fault_cutaway_quad(
    x_min: f64,
    x_max: f64,
    y_min: f64,
    y_max: f64,
    z: f64,
) -> Mesh {
    let vertices = vec![
        x_min as f32,
        y_min as f32,
        z as f32,
        0.0,
        0.0,
        1.0,
        x_max as f32,
        y_min as f32,
        z as f32,
        0.0,
        0.0,
        1.0,
        x_max as f32,
        y_max as f32,
        z as f32,
        0.0,
        0.0,
        1.0,
        x_min as f32,
        y_max as f32,
        z as f32,
        0.0,
        0.0,
        1.0,
    ];
    let surface = vec![
        0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0,
        0.0, 1.0, 1.0, 0.0, 0.0, 1.0,
    ];
    let indices = vec![0, 1, 2, 0, 2, 3];
    Mesh {
        vertices,
        indices,
        surface,
    }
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
