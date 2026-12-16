//! 3D mesh builders for `simbiguity-groundwater-wasm`.
//!
//! Builds extruded limestone hillside blocks, translucent water-table sheets,
//! Thiem well drawdown cones, carved karst conduit tubes, arched cave chambers,
//! lathe-revolved speleothems (`TriMesh::lathe` -> `Mesh::from_trimesh`), and
//! glistening water drip spheres.

use simbiguity_geometry::TriMesh;
use simbiguity_groundwater::{Aquifer, KarstNetwork, SpeleothemSite};
use simbiguity_math::float::{clamp_f64, ln, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;

use crate::chamber_geometry::{
    build_chamber_cavern, build_chamber_drips_and_pool, build_chamber_speleothems,
};
use crate::mesh_ops::{
    append_box, append_cylinder_segment, append_trimesh, empty_sentinel_mesh, push_quad, push_v,
    push_wall_strip,
};
use crate::presets::{PresetKind, HILL_NX, HILL_NY, WELL_N};

const BLOCK_HALF_X: f64 = 6.5;
const BLOCK_HALF_Z: f64 = 3.2;
const ELEV_SCALE: f64 = 0.095;

#[inline]
fn hill_x(c: usize) -> f64 {
    let u = c as f64 / (HILL_NX - 1) as f64;
    -BLOCK_HALF_X + 2.0 * BLOCK_HALF_X * u
}

#[inline]
fn hill_z(r: usize) -> f64 {
    let v = r as f64 / (HILL_NY - 1) as f64;
    -BLOCK_HALF_Z + 2.0 * BLOCK_HALF_Z * v
}

/// Builds the extruded limestone hillside top, sides, and base mesh (textured
/// with stratified limestone + grassy mantle).
pub(crate) fn build_hillside_body(surface_elev: &[f64]) -> Mesh {
    let mut m = TriMesh::default();
    let nx = HILL_NX;
    let ny = HILL_NY;

    // 1. Top hill surface.
    let top_base = m.vertex_count() as u32;
    for r in 0..ny {
        let v = r as f64 / (ny - 1) as f64;
        for c in 0..nx {
            let u = c as f64 / (nx - 1) as f64;
            let x = hill_x(c);
            let z = hill_z(r);
            let y = surface_elev[r * nx + c] * ELEV_SCALE;

            // Central-difference normal.
            let c_l = c.saturating_sub(1);
            let c_r = (c + 1).min(nx - 1);
            let r_d = r.saturating_sub(1);
            let r_u = (r + 1).min(ny - 1);
            let dydx = (surface_elev[r * nx + c_r] - surface_elev[r * nx + c_l]) * ELEV_SCALE
                / (hill_x(c_r) - hill_x(c_l)).max(1e-6);
            let dydz = (surface_elev[r_u * nx + c] - surface_elev[r_d * nx + c]) * ELEV_SCALE
                / (hill_z(r_u) - hill_z(r_d)).max(1e-6);
            let n = Vec3::new(-dydx, 1.0, -dydz).normalize().unwrap_or(Vec3::Y);
            push_v(&mut m, Vec3::new(x, y, z), n, [u, v], Vec3::X, 1.0);
        }
    }
    for r in 0..(ny - 1) {
        for c in 0..(nx - 1) {
            let a = top_base + (r * nx + c) as u32;
            let b = a + 1;
            let d = a + nx as u32;
            let e = d + 1;
            push_quad(&mut m, a, d, e, b);
        }
    }

    // 2. Back wall (`r = 0`, normal `-Z`).
    push_wall_strip(
        &mut m,
        nx,
        |c| (hill_x(c), surface_elev[c] * ELEV_SCALE, hill_z(0)),
        Vec3::new(0.0, 0.0, -1.0),
        true,
    );
    // 3. Left wall (`c = 0`, normal `-X`).
    push_wall_strip(
        &mut m,
        ny,
        |r| (hill_x(0), surface_elev[r * nx] * ELEV_SCALE, hill_z(r)),
        Vec3::new(-1.0, 0.0, 0.0),
        false,
    );
    // 4. Right wall (`c = nx - 1`, normal `+X`).
    push_wall_strip(
        &mut m,
        ny,
        |r| {
            (
                hill_x(nx - 1),
                surface_elev[r * nx + (nx - 1)] * ELEV_SCALE,
                hill_z(r),
            )
        },
        Vec3::new(1.0, 0.0, 0.0),
        true,
    );

    // 5. Base slab (`y = 0`, normal `-Y`).
    let b0 = m.vertex_count() as u32;
    let n_dn = Vec3::new(0.0, -1.0, 0.0);
    push_v(
        &mut m,
        Vec3::new(-BLOCK_HALF_X, 0.0, -BLOCK_HALF_Z),
        n_dn,
        [0.0, 0.0],
        Vec3::X,
        1.0,
    );
    push_v(
        &mut m,
        Vec3::new(BLOCK_HALF_X, 0.0, -BLOCK_HALF_Z),
        n_dn,
        [1.0, 0.0],
        Vec3::X,
        1.0,
    );
    push_v(
        &mut m,
        Vec3::new(BLOCK_HALF_X, 0.0, BLOCK_HALF_Z),
        n_dn,
        [1.0, 1.0],
        Vec3::X,
        1.0,
    );
    push_v(
        &mut m,
        Vec3::new(-BLOCK_HALF_X, 0.0, BLOCK_HALF_Z),
        n_dn,
        [0.0, 1.0],
        Vec3::X,
        1.0,
    );
    push_quad(&mut m, b0, b0 + 1, b0 + 2, b0 + 3);

    Mesh::from_trimesh(&m)
}

/// Builds the front cutaway face (`z = +BLOCK_HALF_Z`) UV-mapped directly to
/// the dynamic head/water-table/karst-conduit texture (`u` along x, `v = 1 - z/52`).
pub(crate) fn build_hillside_cutface(surface_elev: &[f64]) -> Mesh {
    let mut m = TriMesh::default();
    let nx = HILL_NX;
    let r = HILL_NY - 1;
    let z = BLOCK_HALF_Z;
    let n = Vec3::new(0.0, 0.0, 1.0);
    let max_z = 52.0;

    let base = m.vertex_count() as u32;
    for c in 0..nx {
        let u = c as f64 / (nx - 1) as f64;
        let x = hill_x(c);
        let elev = surface_elev[r * nx + c];
        let y_top = elev * ELEV_SCALE;
        let v_top = 1.0 - clamp_f64(elev / max_z, 0.0, 1.0);
        push_v(&mut m, Vec3::new(x, 0.0, z), n, [u, 1.0], Vec3::X, 1.0);
        push_v(&mut m, Vec3::new(x, y_top, z), n, [u, v_top], Vec3::X, 1.0);
    }
    for c in 0..(nx - 1) {
        let i0 = base + (c * 2) as u32;
        push_quad(&mut m, i0, i0 + 2, i0 + 3, i0 + 1);
    }
    Mesh::from_trimesh(&m)
}

/// Builds the translucent 3D water-table sheet hovering inside the hillside block
/// (extending slightly past the front cut face so the water table reads vividly
/// as a glowing ribbon, plus hill-foot spring pools where springs emerge).
pub(crate) fn build_water_table_sheet(aquifer: &Aquifer, surface_elev: &[f64]) -> Mesh {
    let mut m = TriMesh::default();
    let nx = HILL_NX;
    let ny = HILL_NY;
    let base = m.vertex_count() as u32;

    for r in 0..ny {
        let v = r as f64 / (ny - 1) as f64;
        let z = -BLOCK_HALF_Z * 0.98 + (BLOCK_HALF_Z * 2.02) * v;
        for c in 0..nx {
            let u = c as f64 / (nx - 1) as f64;
            let x = hill_x(c);
            let wt = aquifer.water_table_at(c, r).unwrap_or(12.0);
            let surf = surface_elev[r * nx + c];
            // Raise active spring sheet slightly above ground so spring flow gleams on the slope.
            let is_spring = (surf - wt).abs() < 0.05 && c < nx - 1;
            let y = (wt + if is_spring { 0.45 } else { 0.05 }) * ELEV_SCALE;
            push_v(&mut m, Vec3::new(x, y, z), Vec3::Y, [u, v], Vec3::X, 1.0);
        }
    }
    for r in 0..(ny - 1) {
        for c in 0..(nx - 1) {
            let a = base + (r * nx + c) as u32;
            push_quad(&mut m, a, a + nx as u32, a + nx as u32 + 1, a + 1);
        }
    }

    // Add a visible hill-foot spring stream ribbon along the right valley floor.
    let spring_q = aquifer.total_spring_discharge();
    if spring_q > 1e-6 {
        let stream_w = clamp_f64(0.18 + 0.85 * sqrt(spring_q * 40.0), 0.18, 1.35);
        let y_stream = 12.2 * ELEV_SCALE;
        let sb = m.vertex_count() as u32;
        push_v(
            &mut m,
            Vec3::new(BLOCK_HALF_X - 1.8, y_stream, -stream_w),
            Vec3::Y,
            [0.0, 0.0],
            Vec3::X,
            1.0,
        );
        push_v(
            &mut m,
            Vec3::new(BLOCK_HALF_X + 0.15, y_stream, -stream_w),
            Vec3::Y,
            [1.0, 0.0],
            Vec3::X,
            1.0,
        );
        push_v(
            &mut m,
            Vec3::new(BLOCK_HALF_X + 0.15, y_stream, stream_w),
            Vec3::Y,
            [1.0, 1.0],
            Vec3::X,
            1.0,
        );
        push_v(
            &mut m,
            Vec3::new(BLOCK_HALF_X - 1.8, y_stream, stream_w),
            Vec3::Y,
            [0.0, 1.0],
            Vec3::X,
            1.0,
        );
        push_quad(&mut m, sb, sb + 3, sb + 2, sb + 1);
    }

    Mesh::from_trimesh(&m)
}

/// Builds 3D carved karst conduit tubes protruding/recessed along the front
/// cutaway face for every fracture segment in `karst`, visually turning the
/// winning breakthrough path into a bold cave passage.
pub(crate) fn build_karst_conduit_tubes(karst: &KarstNetwork) -> Mesh {
    let mut m = TriMesh::default();
    let nx = karst.nx();
    let ny = karst.ny();
    let z_front = BLOCK_HALF_Z + 0.03;

    for e in karst.edges() {
        let log_ap = clamp_f64(
            (ln(e.aperture_m.max(1e-5)) - ln(1.0e-4)) / (ln(0.36) - ln(1.0e-4)),
            0.0,
            1.0,
        );
        if log_ap < 0.25 {
            continue;
        }
        let ca = (e.a % nx) as f64 / (nx - 1) as f64;
        let ra = (e.a / nx) as f64 / (ny.saturating_sub(1).max(1)) as f64;
        let cb = (e.b % nx) as f64 / (nx - 1) as f64;
        let rb = (e.b / nx) as f64 / (ny.saturating_sub(1).max(1)) as f64;

        let x0 = -BLOCK_HALF_X + 2.0 * BLOCK_HALF_X * (0.08 + 0.84 * ca);
        let y0 = (6.0 + 18.0 * ra) * ELEV_SCALE;
        let x1 = -BLOCK_HALF_X + 2.0 * BLOCK_HALF_X * (0.08 + 0.84 * cb);
        let y1 = (6.0 + 18.0 * rb) * ELEV_SCALE;

        let radius = 0.02 + 0.16 * log_ap * log_ap * log_ap;
        append_cylinder_segment(
            &mut m,
            Vec3::new(x0, y0, z_front),
            Vec3::new(x1, y1, z_front),
            radius,
            8,
        );
    }

    if m.vertex_count() == 0 {
        // Return a tiny degenerate triangle inside the block so MeshId stays valid.
        append_cylinder_segment(
            &mut m,
            Vec3::new(0.0, 0.2, 0.0),
            Vec3::new(0.05, 0.2, 0.0),
            0.01,
            4,
        );
    }
    Mesh::from_trimesh(&m)
}

/// Builds the plan-view Thiem cone-of-depression water-table surface (`WELL_N × WELL_N`)
/// and base limestone pedestal for `PresetKind::Well`.
pub(crate) fn build_well_cone_surface(aquifer: &Aquifer) -> Mesh {
    let mut m = TriMesh::default();
    let n = WELL_N;
    let span = 11.6;
    let half = 0.5 * span;
    let base_head = 16.0;
    let head_scale = 0.34;

    let base = m.vertex_count() as u32;
    for r in 0..n {
        let v = r as f64 / (n - 1) as f64;
        let z = -half + span * v;
        for c in 0..n {
            let u = c as f64 / (n - 1) as f64;
            let x = -half + span * u;
            let h = aquifer.head_at(c, r).unwrap_or(28.0);
            let y = ((h - base_head) * head_scale).clamp(0.15, 5.2);

            let cl = c.saturating_sub(1);
            let cr = (c + 1).min(n - 1);
            let rd = r.saturating_sub(1);
            let ru = (r + 1).min(n - 1);
            let hl = aquifer.head_at(cl, r).unwrap_or(h);
            let hr = aquifer.head_at(cr, r).unwrap_or(h);
            let hd = aquifer.head_at(c, rd).unwrap_or(h);
            let hu = aquifer.head_at(c, ru).unwrap_or(h);
            let step = span / (n - 1) as f64;
            let dydx = (hr - hl) * head_scale / (step * (cr - cl).max(1) as f64);
            let dydz = (hu - hd) * head_scale / (step * (ru - rd).max(1) as f64);
            let norm = Vec3::new(-dydx, 1.0, -dydz).normalize().unwrap_or(Vec3::Y);
            push_v(&mut m, Vec3::new(x, y, z), norm, [u, v], Vec3::X, 1.0);
        }
    }
    for r in 0..(n - 1) {
        for c in 0..(n - 1) {
            let a = base + (r * n + c) as u32;
            push_quad(&mut m, a, a + n as u32, a + n as u32 + 1, a + 1);
        }
    }
    Mesh::from_trimesh(&m)
}

/// Builds the limestone pedestal block + central borehole casing pipe for `PresetKind::Well`.
pub(crate) fn build_well_pedestal_and_casing() -> Mesh {
    let mut m = TriMesh::default();
    let half = 5.85;
    let y_bot = 0.0;
    let y_top = 0.45;
    // Flat limestone aquifer base slab.
    append_box(
        &mut m,
        Vec3::new(-half, y_bot, -half),
        Vec3::new(half, y_top, half),
    );

    // Central vertical wellhead casing built via `TriMesh::lathe`.
    let casing_profile = [
        [0.0, 0.2],
        [0.24, 0.2],
        [0.24, 4.9],
        [0.36, 4.9],
        [0.36, 5.25],
        [0.0, 5.25],
    ];
    let casing = TriMesh::lathe(&casing_profile, 20);
    append_trimesh(&mut m, &casing, Vec3::ZERO);

    Mesh::from_trimesh(&m)
}

/// Builds the eastern spring outflow ribbon for `PresetKind::Well` (scales with
/// remaining spring discharge so drying up is immediately visible).
pub(crate) fn build_well_spring_ribbon(aquifer: &Aquifer) -> Mesh {
    let mut m = TriMesh::default();
    let q = aquifer.total_spring_discharge();
    if q > 1e-6 {
        let half_w = clamp_f64(0.35 + 4.0 * sqrt(q), 0.35, 3.6);
        let y = 3.25;
        let x0 = 5.75;
        let x1 = 6.95;
        let b = m.vertex_count() as u32;
        push_v(
            &mut m,
            Vec3::new(x0, y, -half_w),
            Vec3::Y,
            [0.0, 0.0],
            Vec3::X,
            1.0,
        );
        push_v(
            &mut m,
            Vec3::new(x1, y - 0.35, -half_w),
            Vec3::Y,
            [1.0, 0.0],
            Vec3::X,
            1.0,
        );
        push_v(
            &mut m,
            Vec3::new(x1, y - 0.35, half_w),
            Vec3::Y,
            [1.0, 1.0],
            Vec3::X,
            1.0,
        );
        push_v(
            &mut m,
            Vec3::new(x0, y, half_w),
            Vec3::Y,
            [0.0, 1.0],
            Vec3::X,
            1.0,
        );
        push_quad(&mut m, b, b + 3, b + 2, b + 1);
    } else {
        append_box(
            &mut m,
            Vec3::new(5.8, 0.05, -0.02),
            Vec3::new(5.82, 0.07, 0.02),
        );
    }
    Mesh::from_trimesh(&m)
}

/// Returns the primary mesh set `(body, overlay, water)` appropriate for `kind`.
pub(crate) fn build_preset_meshes(
    kind: PresetKind,
    aquifer: &Aquifer,
    karst: &KarstNetwork,
    speleothems: &[SpeleothemSite],
    surface_elev: &[f64],
    drip_phase: f64,
) -> (Mesh, Mesh, Mesh, Mesh) {
    match kind {
        PresetKind::Hillside => (
            build_hillside_body(surface_elev),
            build_hillside_cutface(surface_elev),
            build_water_table_sheet(aquifer, surface_elev),
            empty_sentinel_mesh(),
        ),
        PresetKind::Karst => (
            build_hillside_body(surface_elev),
            build_hillside_cutface(surface_elev),
            build_water_table_sheet(aquifer, surface_elev),
            build_karst_conduit_tubes(karst),
        ),
        PresetKind::Well => (
            build_well_pedestal_and_casing(),
            build_well_cone_surface(aquifer),
            build_well_spring_ribbon(aquifer),
            empty_sentinel_mesh(),
        ),
        PresetKind::Chamber => (
            build_chamber_cavern(),
            build_chamber_speleothems(speleothems),
            build_chamber_drips_and_pool(speleothems, drip_phase),
            empty_sentinel_mesh(),
        ),
    }
}
