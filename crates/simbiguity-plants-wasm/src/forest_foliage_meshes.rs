//! Botanical alpha-tested leaf-card crown and paired woody branch-skeleton
//! archetype builders grown from [`simbiguity_plants::Plant`].

use std::vec::Vec;

use simbiguity_geometry::TriMesh;
use simbiguity_math::{float, Vec3};
use simbiguity_plants::{BranchSegment, Leaf, Plant, SpeciesKind};
use simbiguity_render::Mesh;

use crate::forest_meshes::{append_limb, build_fallback_bare, normalize_vertical_bounds};
use crate::forest_textures::hash_unit;

/// Appends one gently cupped alpha-tested leaf-sprig card centred at `center`,
/// spanning `[right, up]`, with outward-blended botanical normals so neighbouring
/// leaf clusters shade cohesively like a real volumetric crown.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn append_leaf_card(
    m: &mut TriMesh,
    center: Vec3,
    right: Vec3,
    up: Vec3,
    face_n: Vec3,
    half_w: f64,
    half_h: f64,
    cup: f64,
) {
    let base = m.positions.len() as u32;
    let pts: [(f64, f64, f64, f64); 6] = [
        (-1.0, -1.0, 0.0, 0.0),
        (0.0, -1.0, 0.5, 0.0),
        (1.0, -1.0, 1.0, 0.0),
        (-1.0, 1.0, 0.0, 1.0),
        (0.0, 1.0, 0.5, 1.0),
        (1.0, 1.0, 1.0, 1.0),
    ];
    for (sx, sy, u, v) in pts {
        let arch = if sx == 0.0 { cup } else { -cup * 0.45 };
        let droop = if sy > 0.0 { -cup * 0.35 } else { 0.0 };
        let pos = center + right * (sx * half_w) + up * (sy * half_h) + face_n * (arch + droop);
        let crown_n = Vec3::new(pos.x, (pos.y - 0.44) * 0.85, pos.z)
            .normalize()
            .unwrap_or(Vec3::Y);
        let n = (face_n * 0.34 + crown_n * 0.66)
            .normalize()
            .unwrap_or(crown_n);
        m.positions.push(pos);
        m.normals.push(n);
        m.uvs.push([u, v]);
        m.tangents.push([right.x, right.y, right.z, 1.0]);
    }
    m.indices.extend_from_slice(&[
        base,
        base + 1,
        base + 4,
        base,
        base + 4,
        base + 3,
        base + 1,
        base + 2,
        base + 5,
        base + 1,
        base + 5,
        base + 4,
    ]);
}

/// Appends a crossed 2-card botanical sprig cluster at `pos` oriented along
/// outward bough direction `dir` so leaves never vanish edge-on from any angle.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn append_leaf_cluster(
    m: &mut TriMesh,
    pos: Vec3,
    dir: Vec3,
    card_w: f64,
    card_h: f64,
    roll: f64,
    conifer: bool,
    crossed: bool,
) {
    let up_ref = if float::abs(dir.y) < 0.92 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let right0 = dir.cross(up_ref).normalize().unwrap_or(Vec3::X);
    let ortho0 = right0.cross(dir).normalize().unwrap_or(Vec3::Y);
    let (sr, cr) = float::sin_cos(roll);
    let right = (right0 * cr + ortho0 * sr).normalize().unwrap_or(right0);
    let face = (ortho0 * cr - right0 * sr).normalize().unwrap_or(ortho0);

    let cup = card_w * if conifer { 0.14 } else { 0.22 };
    append_leaf_card(m, pos, right, dir, face, card_w * 0.5, card_h * 0.5, cup);

    if crossed {
        let tilt = if conifer { 0.92 } else { 1.12 };
        let (st, ct) = float::sin_cos(tilt);
        let right2 = (right * ct + face * st).normalize().unwrap_or(face);
        let face2 = (face * ct - right * st).normalize().unwrap_or(right);
        append_leaf_card(
            m,
            pos,
            right2,
            dir,
            face2,
            card_w * 0.48,
            card_h * 0.48,
            cup * 0.8,
        );
    }
}

/// Computes normalized crown coordinate scaling `(y_min, y_span, r_scale)` from
/// a grown plant's branches and leaves.
fn compute_crown_bounds(
    branches: &[BranchSegment],
    leaves: &[Leaf],
    target_radius: f64,
) -> (f64, f64, f64) {
    let mut y_min = f64::INFINITY;
    let mut y_max = f64::NEG_INFINITY;
    let mut max_r = 0.25_f64;
    for l in leaves {
        y_min = y_min.min(l.position.y);
        y_max = y_max.max(l.position.y);
        max_r = max_r.max(float::sqrt(
            l.position.x * l.position.x + l.position.z * l.position.z,
        ));
    }
    for b in branches {
        y_max = y_max.max(b.end.y);
        if b.order > 0 {
            y_min = y_min.min(b.start.y);
            max_r = max_r.max(float::sqrt(b.end.x * b.end.x + b.end.z * b.end.z));
        }
    }
    if !y_min.is_finite() || y_max <= y_min + 0.1 {
        y_min = 0.0;
        y_max = 1.0;
    }
    let y_span = (y_max - y_min).max(0.25);
    let r_scale = target_radius / max_r.max(0.25);
    (y_min, y_span, r_scale)
}

/// Builds paired LOD0/LOD1 woody crown branch skeletons and appends outer twig
/// anchors into `anchors` (flat `[px, py, pz, dx, dy, dz, id]` strides to reuse
/// `Vec<f64>` without extra monomorphizations).
fn build_wood_skeletons(
    branches: &[BranchSegment],
    y_min: f64,
    y_span: f64,
    r_scale: f64,
    twig_anchors: &mut Vec<f64>,
) -> (TriMesh, TriMesh) {
    let map_pt = |p: Vec3| Vec3::new(p.x * r_scale, (p.y - y_min) / y_span, p.z * r_scale);
    let mut wood0 = TriMesh::default();
    let mut wood1 = TriMesh::default();
    append_limb(
        &mut wood0,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(0.0, 0.68, 0.0),
        0.011,
        0.004,
        5,
    );
    append_limb(
        &mut wood1,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(0.0, 0.64, 0.0),
        0.011,
        0.005,
        4,
    );

    for (bi, b) in branches.iter().enumerate() {
        if b.end.y < y_min - 0.04 * y_span {
            continue;
        }
        let mut p0 = map_pt(b.start);
        let mut p1 = map_pt(b.end);
        p0.y = p0.y.clamp(0.02, 0.94);
        p1.y = p1.y.clamp(0.04, 0.96);
        let r0 = (b.radius_start * r_scale * 0.48).clamp(0.003, 0.012);
        let r1 = (b.radius * r_scale * 0.48).clamp(0.0025, 0.010);
        if b.order <= 2 {
            let segs = if b.order == 0 { 5 } else { 4 };
            append_limb(&mut wood0, p0, p1, r0, r1, segs);
        }
        if b.order <= 1 {
            append_limb(&mut wood1, p0, p1, r0, r1, 4);
        }
        if b.order >= 1 {
            let dir = (p1 - p0).normalize().unwrap_or(Vec3::Y);
            twig_anchors.extend_from_slice(&[p1.x, p1.y, p1.z, dir.x, dir.y, dir.z, bi as f64]);
        }
    }
    (wood0, wood1)
}

fn push_anchor(out: &mut Vec<f64>, p: Vec3, dir: Vec3, id: u32) {
    out.extend_from_slice(&[p.x, p.y, p.z, dir.x, dir.y, dir.z, f64::from(id)]);
}

/// Collects botanical leaf-cluster anchor positions and orientations from leaves,
/// outer twig tips, crown apex, and lower canopy skirt as flat 7-`f64` records.
#[allow(clippy::too_many_arguments)]
fn collect_species_anchors(
    leaves: &[Leaf],
    twig_anchors: &[f64],
    y_min: f64,
    y_span: f64,
    r_scale: f64,
    target_radius: f64,
    seed: u64,
    conifer: bool,
) -> Vec<f64> {
    let map_pt = |p: Vec3| Vec3::new(p.x * r_scale, (p.y - y_min) / y_span, p.z * r_scale);
    let mut anchors = Vec::new();
    let target_lod0 = if conifer { 64usize } else { 60usize };
    if !leaves.is_empty() {
        let step = (leaves.len() / target_lod0).max(1);
        for (li, l) in leaves.iter().step_by(step).enumerate() {
            if anchors.len() / 7 >= target_lod0 {
                break;
            }
            let p = map_pt(l.position);
            let out_dir = Vec3::new(p.x, (p.y - 0.35) * 0.55 + 0.18, p.z)
                .normalize()
                .unwrap_or(Vec3::Y);
            let leaf_dir = l.rotation.rotate(Vec3::Z);
            let dir = if conifer {
                Vec3::new(out_dir.x, 0.22 + 0.25 * p.y, out_dir.z)
                    .normalize()
                    .unwrap_or(out_dir)
            } else {
                (out_dir * 0.65 + leaf_dir * 0.35)
                    .normalize()
                    .unwrap_or(out_dir)
            };
            push_anchor(&mut anchors, p, dir, (li as u32).wrapping_add(seed as u32));
        }
    }
    for rec in twig_anchors.chunks_exact(7) {
        if anchors.len() / 7 >= target_lod0 + 16 {
            break;
        }
        push_anchor(
            &mut anchors,
            Vec3::new(rec[0], rec[1], rec[2]),
            Vec3::new(rec[3], rec[4], rec[5]),
            (rec[6] as u32) ^ 0xA511,
        );
    }
    push_anchor(
        &mut anchors,
        Vec3::new(0.0, 0.90, 0.0),
        Vec3::new(0.08, 0.98, 0.06).normalize().unwrap_or(Vec3::Y),
        seed as u32 ^ 0x7001,
    );
    for i in 0..4u32 {
        let ang = f64::from(i) * core::f64::consts::FRAC_PI_2 + 0.4;
        let (sa, ca) = float::sin_cos(ang);
        let r = target_radius * 0.62;
        push_anchor(
            &mut anchors,
            Vec3::new(r * ca, 0.14, r * sa),
            Vec3::new(ca, 0.18, sa).normalize().unwrap_or(Vec3::Y),
            (seed as u32) ^ (i * 97 + 13),
        );
    }
    anchors
}

/// Populates paired LOD0/LOD1 alpha-tested leaf-card crown meshes from `anchors`.
fn build_leaf_card_lods(anchors: &[f64], target_radius: f64, conifer: bool) -> (TriMesh, TriMesh) {
    let mut leaf0 = TriMesh::default();
    let mut leaf1 = TriMesh::default();
    let base_w = (target_radius * if conifer { 0.80 } else { 0.62 }).clamp(0.20, 0.30);
    let base_h = base_w * if conifer { 1.08 } else { 1.04 };

    for (idx, rec) in anchors.chunks_exact(7).enumerate() {
        let pos = Vec3::new(rec[0], rec[1], rec[2]);
        let dir = Vec3::new(rec[3], rec[4], rec[5]);
        let id = rec[6] as u32;
        let jit = 0.86 + 0.28 * hash_unit(id.wrapping_mul(2_654_435_761));
        let roll = hash_unit(id.wrapping_mul(1_597_334_677)) * core::f64::consts::TAU;
        let tier_scale = if conifer {
            (1.12 - 0.42 * pos.y.clamp(0.0, 1.0)).clamp(0.60, 1.15)
        } else {
            1.0
        };
        let cw = base_w * jit * tier_scale;
        let ch = base_h * jit * tier_scale;
        append_leaf_cluster(&mut leaf0, pos, dir, cw, ch, roll, conifer, true);
        if idx % 3 == 0 {
            append_leaf_cluster(
                &mut leaf1,
                pos,
                dir,
                cw * 1.48,
                ch * 1.44,
                roll,
                conifer,
                true,
            );
        }
    }
    normalize_vertical_bounds(&mut leaf0);
    normalize_vertical_bounds(&mut leaf1);
    (leaf0, leaf1)
}

/// Grows one representative `simbiguity_plants::Plant` for `kind` and extracts
/// paired `(leaf_lod0, leaf_lod1)` alpha-tested leaf-card crowns plus
/// `(wood_lod0, wood_lod1)` woody branch skeletons in normalized crown coordinates.
#[inline(never)]
pub(crate) fn build_species_archetype(
    kind: SpeciesKind,
    seed: u64,
    target_radius: f64,
    conifer: bool,
) -> ((Mesh, Mesh), (Mesh, Mesh)) {
    let mut plant = match Plant::new(kind.species(), seed) {
        Ok(p) => p,
        Err(_) => {
            let fallback = build_fallback_bare(true);
            return (
                (fallback.clone(), fallback.clone()),
                (fallback.clone(), fallback),
            );
        }
    };
    let _ = plant.grow_years(18, Vec3::Y, &[]);
    let branches = plant.branches();
    let leaves = plant.leaves();

    let (y_min, y_span, r_scale) = compute_crown_bounds(branches, leaves, target_radius);
    let mut twig_anchors = Vec::new();
    let (wood0, wood1) = build_wood_skeletons(branches, y_min, y_span, r_scale, &mut twig_anchors);
    let anchors = collect_species_anchors(
        leaves,
        &twig_anchors,
        y_min,
        y_span,
        r_scale,
        target_radius,
        seed,
        conifer,
    );
    let (leaf0, leaf1) = build_leaf_card_lods(&anchors, target_radius, conifer);

    (
        (Mesh::from_trimesh(&leaf0), Mesh::from_trimesh(&leaf1)),
        (Mesh::from_trimesh(&wood0), Mesh::from_trimesh(&wood1)),
    )
}
