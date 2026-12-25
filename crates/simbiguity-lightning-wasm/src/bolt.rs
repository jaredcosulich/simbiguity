//! 3D `LaplaceGrid3d` dielectric breakdown driver and tapered bolt tube builder.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Simulation};
use simbiguity_lightning::{BranchSegment, Discharge, GridConfig, LightningError};
use simbiguity_math::float::sqrt;
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;

use crate::geometry::{empty_hidden_mesh, hash_u64, push_tapered_tube};
use crate::scenes::SceneKind;

/// 3D Laplace grid width (X) for the stepped-leader dielectric breakdown solver.
pub const GRID3D_W: usize = 28;
/// 3D Laplace grid height (Y) from ground to thundercloud base.
pub const GRID3D_H: usize = 36;
/// 3D Laplace grid depth (Z) for the stepped-leader dielectric breakdown solver.
pub const GRID3D_D: usize = 28;

/// Output meshes and key return-stroke anchor positions built from a 3D discharge.
pub struct BoltGeometry {
    /// Bright main return-stroke channel mesh (high HDR core).
    pub core: Mesh,
    /// Secondary side branches decaying in radius and brightness.
    pub branches: Mesh,
    /// Wide additive corona halo sheath around the main return stroke.
    pub halo: Mesh,
    /// 3–4 anchor positions along the main return-stroke channel for dynamic point lights.
    pub light_anchors: Vec<Vec3>,
    /// Number of segments incorporated into the 3D bolt mesh.
    pub segment_count: usize,
}

/// Builds a step-0 warm-started 3D `Discharge` driven by `LaplaceGrid3d` for
/// `kind` (`Storm`, `Rod`, or `Eta`) along with its growth step cap.
pub fn build_3d_discharge_initial(
    kind: SceneKind,
    eta: f64,
    seed: u64,
    rod_height: f64,
) -> Result<(Discharge, usize), LightningError> {
    let w = GRID3D_W;
    let h = GRID3D_H;
    let d = GRID3D_D;
    let cell = match kind {
        SceneKind::Storm => 5.5,
        SceneKind::Rod => 3.2,
        SceneKind::Eta | SceneKind::Lichtenberg => 3.0,
    };

    let mut cfg = GridConfig::cloud_to_ground_3d(w, h, d, cell);
    let cx = w / 2;
    let cz = d / 2;
    let mut rng = Rng::new(seed ^ 0xD1B5_4A32_D192_ED03);

    match kind {
        SceneKind::Storm => {
            let spire_top = ((40.5 / cell) as usize).min(h - 4);
            for y in 0..=spire_top {
                cfg.target_cells.push([cx, y, cz]);
            }
            for x in cx.saturating_sub(2)..=cx.saturating_sub(1) {
                for z in cz.saturating_sub(1)..=(cz + 1).min(d - 1) {
                    for y in 0..=4 {
                        cfg.target_cells.push([x, y, z]);
                    }
                }
            }
            for (tx, tz, th) in [(6usize, cz, 3usize), (19, cz, 3), (21, cz - 2, 4)] {
                if tx < w && tz < d {
                    for y in 0..=th {
                        cfg.target_cells.push([tx, y, tz]);
                    }
                }
            }
            let sx = rng.range_u32((cx - 4) as u32, (cx + 5) as u32) as usize;
            let sz = rng.range_u32((cz - 3) as u32, (cz + 4) as u32) as usize;
            cfg.seed_cells = vec![[sx, h - 1, sz]];
        }
        SceneKind::Rod => {
            let rod_x = cx.saturating_sub(2);
            let rod_top = ((rod_height / cell) as usize).clamp(1, h - 5);
            for y in 0..=rod_top {
                cfg.target_cells.push([rod_x, y, cz]);
            }
            let house_top = ((8.5 / cell) as usize).max(2);
            for x in (cx + 1)..=(cx + 3).min(w - 1) {
                for z in cz.saturating_sub(1)..=(cz + 1).min(d - 1) {
                    for y in 0..=house_top {
                        cfg.target_cells.push([x, y, z]);
                    }
                }
            }
            let sx = rng.range_u32((cx - 3) as u32, (cx + 4) as u32) as usize;
            let sz = rng.range_u32((cz - 2) as u32, (cz + 3) as u32) as usize;
            cfg.seed_cells = vec![[sx, h - 1, sz]];
        }
        SceneKind::Eta | SceneKind::Lichtenberg => {
            cfg.seed_cells = vec![[cx, h - 1, cz]];
        }
    }

    // Replace the infinite conducting ceiling plane with a localized thundercloud
    // charge pocket so the 3D Laplace field has realistic radial + vertical divergence
    // and stepped leaders develop full 3D branching (D ≈ 1.65–1.85 at η = 2).
    cfg.cloud_cells.clear();
    let seed_center = cfg.seed_cells[0];
    let (sx, sy, sz) = (seed_center[0], seed_center[1], seed_center[2]);
    let mut seeds = vec![[sx, sy, sz]];
    if sy >= 2 {
        for (dx, dz) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
            let nx = (sx as isize + dx).clamp(1, (w - 2) as isize) as usize;
            let nz = (sz as isize + dz).clamp(1, (d - 2) as isize) as usize;
            seeds.push([nx, sy - 1, nz]);
        }
    }
    cfg.seed_cells = seeds;

    let discharge = Discharge::new(cfg, eta, seed)?;
    let max_steps = if eta < 0.8 { 900 } else { 1500 };
    Ok((discharge, max_steps))
}

/// Builds a fully grown 3D `Discharge` driven by `LaplaceGrid3d` for `kind` (`Storm`, `Rod`, or `Eta`).
pub fn build_3d_discharge(
    kind: SceneKind,
    eta: f64,
    seed: u64,
    rod_height: f64,
) -> Result<Discharge, LightningError> {
    let (mut discharge, max_steps) = build_3d_discharge_initial(kind, eta, seed, rod_height)?;
    discharge.step_growth(max_steps);
    Ok(discharge)
}

#[allow(clippy::too_many_arguments)]
fn map_bolt_point(
    pos: Vec3,
    cell: [usize; 3],
    kind: SceneKind,
    w: usize,
    h: usize,
    d: usize,
    cell_size: f64,
    seed: u64,
    is_endpoint: bool,
) -> Vec3 {
    let cx = (w as f64 * 0.5) * cell_size;
    let cz = (d as f64 * 0.5) * cell_size;
    let mut p = Vec3::new(pos.x - cx, pos.y, pos.z - cz);

    match kind {
        SceneKind::Storm => {
            let max_y = (h.saturating_sub(1) as f64) * cell_size;
            let scale_y = if max_y > 1.0 { 132.0 / max_y } else { 1.0 };
            p.y *= scale_y;
        }
        SceneKind::Rod => {
            let max_y = (h.saturating_sub(1) as f64) * cell_size;
            let scale_y = if max_y > 1.0 { 96.0 / max_y } else { 1.0 };
            p.y *= scale_y;
        }
        SceneKind::Eta => {
            p.y += 1.5;
        }
        SceneKind::Lichtenberg => {}
    }

    if !is_endpoint {
        let key = ((cell[0] as u64) << 20) ^ ((cell[1] as u64) << 10) ^ (cell[2] as u64);
        let amp = cell_size * 0.42;
        p.x += hash_u64(seed, key ^ 0x11) * amp;
        p.y += hash_u64(seed, key ^ 0x22) * amp * 0.38;
        p.z += hash_u64(seed, key ^ 0x33) * amp;
    }
    p
}

/// Builds 3D tapered-tube bolt meshes (`core`, `branches`, `halo`) and dynamic
/// light anchor positions from a 3D `Discharge`.
pub fn build_3d_bolt_geometry(discharge: &Discharge, kind: SceneKind, seed: u64) -> BoltGeometry {
    let st = discharge.state();
    let segments = &st.segments;
    let mut core = Mesh::default();
    let mut branches = Mesh::default();
    let mut halo = Mesh::default();
    let mut main_pts: Vec<Vec3> = Vec::new();

    let (base_core_r, base_branch_r, halo_mult) = match kind {
        SceneKind::Storm => (0.36, 0.19, 2.5),
        SceneKind::Rod => (0.28, 0.15, 2.4),
        SceneKind::Eta => (0.28, 0.16, 2.2),
        SceneKind::Lichtenberg => (0.0030, 0.0017, 2.2),
    };

    for (idx, seg) in segments.iter().enumerate() {
        let is_root = seg.parent.is_none();
        let is_tip = st.contacted && idx + 1 == segments.len();
        let p0 = map_bolt_point(
            seg.from,
            seg.from_cell,
            kind,
            st.width,
            st.height,
            st.depth,
            st.cell_size,
            seed,
            is_root,
        );
        let p1 = map_bolt_point(
            seg.to,
            seg.to_cell,
            kind,
            st.width,
            st.height,
            st.depth,
            st.cell_size,
            seed,
            is_tip,
        );

        let cur = seg.current.clamp(0.08, 1.0);
        if seg.is_main_channel || (!st.contacted && cur > 0.68) {
            main_pts.push(p0);
            if is_tip {
                main_pts.push(p1);
            }
            let mid_kink = Vec3::new(
                hash_u64(seed ^ 0x77, idx as u64),
                0.0,
                hash_u64(seed ^ 0x99, idx as u64),
            ) * (st.cell_size * 0.18);
            let mid = (p0 + p1) * 0.5 + mid_kink;
            let r_top = base_core_r * (0.78 + 0.28 * cur);
            let r_bot = base_core_r * (0.70 + 0.24 * cur);
            push_tapered_tube(&mut core, p0, mid, r_top, 0.5 * (r_top + r_bot), 6);
            push_tapered_tube(&mut core, mid, p1, 0.5 * (r_top + r_bot), r_bot, 6);
            push_tapered_tube(&mut halo, p0, mid, r_top * halo_mult, r_bot * halo_mult, 6);
            push_tapered_tube(
                &mut halo,
                mid,
                p1,
                r_bot * halo_mult,
                r_bot * halo_mult * 0.92,
                6,
            );
        } else {
            let r0 = (base_branch_r * sqrt(cur)).max(base_branch_r * 0.26);
            let r1 = (r0 * 0.72).max(base_branch_r * 0.18);
            push_tapered_tube(&mut branches, p0, p1, r0, r1, 5);
        }
    }

    if core.indices.is_empty() {
        core = empty_hidden_mesh();
    }
    if branches.indices.is_empty() {
        branches = empty_hidden_mesh();
    }
    if halo.indices.is_empty() {
        halo = empty_hidden_mesh();
    }

    let light_anchors = select_light_anchors(
        &main_pts,
        segments,
        kind,
        (st.width, st.height, st.depth, st.cell_size),
        seed,
    );

    BoltGeometry {
        core,
        branches,
        halo,
        light_anchors,
        segment_count: segments.len(),
    }
}

fn select_light_anchors(
    main_pts: &[Vec3],
    segments: &[BranchSegment],
    kind: SceneKind,
    grid: (usize, usize, usize, f64),
    seed: u64,
) -> Vec<Vec3> {
    let (w, h, d, cell_size) = grid;
    let mut light_anchors = Vec::with_capacity(4);
    if !main_pts.is_empty() {
        let n = main_pts.len();
        for k in 0..4 {
            let idx = (k * (n - 1)) / 3;
            let mut anchor = main_pts[idx];
            anchor.y = anchor.y.max(4.0);
            light_anchors.push(anchor);
        }
    } else if !segments.is_empty() {
        let n = segments.len();
        for k in 0..4 {
            let seg = &segments[(k * (n - 1)) / 3];
            let mut anchor =
                map_bolt_point(seg.to, seg.to_cell, kind, w, h, d, cell_size, seed, false);
            anchor.y = anchor.y.max(4.0);
            light_anchors.push(anchor);
        }
    } else {
        light_anchors.push(Vec3::new(0.0, 95.0, 0.0));
        light_anchors.push(Vec3::new(0.0, 48.0, 0.0));
        light_anchors.push(Vec3::new(0.0, 18.0, 0.0));
    }
    light_anchors
}

/// Builds 3D Lichtenberg glowing wood-burn discharge tubes lying across the top
/// face of the `0.60 m × 0.044 m × 0.60 m` oak timber plank from the 2D radial `Discharge`.
pub(crate) fn build_lichtenberg_bolt_geometry(
    segments: &[BranchSegment],
    world_span: f64,
    seed: u64,
) -> BoltGeometry {
    let mut core = Mesh::default();
    let mut branches = Mesh::default();
    let mut halo = Mesh::default();
    let scale = 0.54 / world_span.max(1e-4);
    let half = world_span * 0.5;
    let y_surf = 0.0238;
    let jitter = 0.0020;

    let pt = |pos: Vec3, cell: [usize; 3], pin: bool| -> Vec3 {
        let mut x = (pos.x - half) * scale;
        let mut z = (pos.y - half) * scale;
        if !pin {
            let key = ((cell[0] as u64) << 16) ^ (cell[1] as u64);
            x += hash_u64(seed, key ^ 0x51) * jitter;
            z += hash_u64(seed, key ^ 0x62) * jitter;
        }
        Vec3::new(x, y_surf, z)
    };

    for seg in segments {
        let is_root = seg.parent.is_none();
        let p0 = pt(seg.from, seg.from_cell, is_root);
        let p1 = pt(seg.to, seg.to_cell, false);
        let cur = seg.current.clamp(0.08, 1.0);
        if seg.is_main_channel || cur > 0.50 {
            let r = 0.0024 + 0.0032 * cur;
            push_tapered_tube(&mut core, p0, p1, r, r * 0.85, 5);
            push_tapered_tube(&mut halo, p0, p1, r * 2.5, r * 2.1, 5);
        } else {
            let r = 0.0011 + 0.0020 * sqrt(cur);
            push_tapered_tube(&mut branches, p0, p1, r, r * 0.72, 4);
        }
    }

    if core.indices.is_empty() {
        core = empty_hidden_mesh();
    }
    if branches.indices.is_empty() {
        branches = empty_hidden_mesh();
    }
    if halo.indices.is_empty() {
        halo = empty_hidden_mesh();
    }

    let light_anchors = vec![
        Vec3::new(0.0, 0.14, 0.0),
        Vec3::new(0.11, 0.10, 0.06),
        Vec3::new(-0.11, 0.10, -0.06),
    ];

    BoltGeometry {
        core,
        branches,
        halo,
        light_anchors,
        segment_count: segments.len(),
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_core::Simulation;

    use super::{build_3d_discharge, build_3d_discharge_initial};
    use crate::scenes::SceneKind;

    /// Verifies `build_3d_discharge_initial` starts at step 0 and converges to
    /// the exact same 3D discharge cells as `build_3d_discharge` when stepped.
    #[test]
    fn build_3d_discharge_initial_grows_to_match_full_discharge() {
        let full = build_3d_discharge(SceneKind::Storm, 2.0, 42, 18.0).expect("full 3d");
        let (mut inc, max_steps) =
            build_3d_discharge_initial(SceneKind::Storm, 2.0, 42, 18.0).expect("initial 3d");
        assert_eq!(inc.state().steps_grown, 0);
        assert!(max_steps > 0);
        while !inc.is_contacted() && inc.state().steps_grown < max_steps {
            let rem = max_steps - inc.state().steps_grown;
            if inc.step_growth(16.min(rem)) == 0 {
                break;
            }
        }
        assert_eq!(inc.discharge_cells_3d(), full.discharge_cells_3d());
    }
}
