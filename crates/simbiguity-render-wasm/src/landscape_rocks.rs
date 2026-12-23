//! Rock mesh synthesis, slope-weighted boulder scattering, scanned CC0 rock
//! LOD/impostor upgrades, and local terrain+rock physics colliders for
//! [`crate::landscape_scene`].

use std::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_math::float::{sin_cos, sqrt};
use simbiguity_math::{Quat, Vec3};
use simbiguity_physics::MeshCollider;
use simbiguity_render::{
    catalog_material, Finish, Heightfield, Impostor, InstanceTransform, LodLevel, MaterialCache,
    Mesh, Model, Scene,
};

use crate::landscape_scene::{COLLIDER_PATCH_HALF_M, COLLIDER_PATCH_STEP_M, WORLD_HALF_EXTENT_M};

/// Builds a faceted granite boulder mesh (LOD 0 = subdivided perturbed
/// icosphere, ~80 triangles; LOD 1 = coarse perturbed icosahedron, 20 tris).
pub fn rock_mesh(detailed: bool) -> Mesh {
    const ICO_TRIS: [[u8; 3]; 20] = [
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    let phi = 0.5 * (1.0 + sqrt(5.0));
    const RAW: [[i8; 3]; 12] = [
        [-1, 2, 0],
        [1, 2, 0],
        [-1, -2, 0],
        [1, -2, 0],
        [0, -1, 2],
        [0, 1, 2],
        [0, -1, -2],
        [0, 1, -2],
        [2, 0, -1],
        [2, 0, 1],
        [-2, 0, -1],
        [-2, 0, 1],
    ];
    let coord = |c: i8| match c {
        2 => phi,
        -2 => -phi,
        v => f64::from(v),
    };
    let mut dirs: Vec<Vec3> = RAW
        .iter()
        .map(|&[x, y, z]| {
            Vec3::new(coord(x), coord(y), coord(z))
                .normalize()
                .unwrap_or(Vec3::Y)
        })
        .collect();
    let mut tris: Vec<[u16; 3]> = ICO_TRIS
        .iter()
        .map(|&[a, b, c]| [u16::from(a), u16::from(b), u16::from(c)])
        .collect();

    if detailed {
        let mut next = Vec::with_capacity(tris.len() * 4);
        for [a, b, c] in tris {
            let (ia, ib, ic) = (a as usize, b as usize, c as usize);
            let ab = (dirs[ia] + dirs[ib]).normalize().unwrap_or(Vec3::Y);
            let bc = (dirs[ib] + dirs[ic]).normalize().unwrap_or(Vec3::Y);
            let ca = (dirs[ic] + dirs[ia]).normalize().unwrap_or(Vec3::Y);
            let iab = dirs.len() as u16;
            dirs.push(ab);
            let ibc = dirs.len() as u16;
            dirs.push(bc);
            let ica = dirs.len() as u16;
            dirs.push(ca);
            next.extend_from_slice(&[[a, iab, ica], [b, ibc, iab], [c, ica, ibc], [iab, ibc, ica]]);
        }
        tris = next;
    }

    let deform = |d: Vec3| -> Vec3 {
        let wave = 0.16 * simbiguity_math::float::sin(d.x * 4.3 + d.z * 2.9)
            + 0.12 * simbiguity_math::float::cos(d.y * 5.1 - d.x * 3.2)
            + 0.08 * simbiguity_math::float::sin(d.z * 6.7 + d.y * 2.1);
        let r = 0.88 + wave;
        Vec3::new(d.x * r * 1.15, d.y * r * 0.72, d.z * r * 1.05)
    };

    let mut vertices = Vec::with_capacity(tris.len() * 3 * 6);
    let mut indices = Vec::with_capacity(tris.len() * 3);
    for [a, b, c] in tris {
        let p0 = deform(dirs[a as usize]);
        let p1 = deform(dirs[b as usize]);
        let p2 = deform(dirs[c as usize]);
        let n = (p1 - p0).cross(p2 - p0).normalize().unwrap_or(Vec3::Y);
        let base = (vertices.len() / 6) as u32;
        for p in [p0, p1, p2] {
            vertices.extend_from_slice(&[
                p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2]);
    }
    Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    }
}

/// Evaluates the terrain's unit surface normal and slope (`tan(angle) = |∇h|`)
/// at `(x, z)` metres via central finite differences.
pub fn terrain_normal_and_slope(hf: &impl Heightfield, x: f64, z: f64) -> (Vec3, f64) {
    terrain_normal_and_slope_dyn(hf, x, z)
}

#[inline(never)]
fn terrain_normal_and_slope_dyn(hf: &dyn Heightfield, x: f64, z: f64) -> (Vec3, f64) {
    let eps = 1.5;
    let hx0 = hf.height_at(x - eps, z);
    let hx1 = hf.height_at(x + eps, z);
    let hz0 = hf.height_at(x, z - eps);
    let hz1 = hf.height_at(x, z + eps);
    let dh_dx = (hx1 - hx0) / (2.0 * eps);
    let dh_dz = (hz1 - hz0) / (2.0 * eps);
    let slope = sqrt(dh_dx * dh_dx + dh_dz * dh_dz);
    let normal = Vec3::new(-dh_dx, 1.0, -dh_dz)
        .normalize()
        .unwrap_or(Vec3::Y);
    (normal, slope)
}

/// Natural slope suitability weight in `[0.10, 1.0]` for scattering boulders
/// across alpine terrain: favours rocky hillsides and talus/scree slopes
/// (`~9°–44°`), while keeping flat valley meadows and sheer cliffs sparse.
pub fn slope_rock_weight(tan_slope: f64) -> f64 {
    if !tan_slope.is_finite() || tan_slope < 0.0 {
        return 0.15;
    }
    if tan_slope < 0.14 {
        0.18 + (tan_slope / 0.14) * 0.82
    } else if tan_slope <= 0.95 {
        1.0
    } else if tan_slope < 1.55 {
        1.0 - ((tan_slope - 0.95) / 0.60) * 0.88
    } else {
        0.12
    }
}

fn slope_seated_rotation(normal: Vec3, yaw: f64, tilt_x: f64, tilt_z: f64) -> Quat {
    let up = Vec3::Y;
    let axis = up.cross(normal);
    let axis_len = axis.length();
    let slope_q = if axis_len > 1e-6 {
        let dot = up.dot(normal).clamp(-1.0, 1.0);
        let angle = simbiguity_math::float::acos(dot) * 0.55;
        Quat::from_axis_angle(axis * (1.0 / axis_len), angle)
    } else {
        Quat::IDENTITY
    };
    let yaw_q = Quat::from_axis_angle(Vec3::Y, yaw);
    let roll_q = Quat::from_axis_angle(Vec3::X, tilt_x) * Quat::from_axis_angle(Vec3::Z, tilt_z);
    (slope_q * yaw_q * roll_q).normalize()
}

/// Deterministically scatters `count` rock instances across the 4 km terrain
/// weighted by terrain slope (talus & hillside outcrops), with slope-seated
/// unit quaternion orientations and natural stone tints.
pub fn scatter_rocks(hf: &impl Heightfield, count: usize, seed: u64) -> Vec<InstanceTransform> {
    scatter_rocks_species(hf, count, seed, 0)
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn make_rock_instance(
    hf: &dyn Heightfield,
    x: f64,
    z: f64,
    scale: f64,
    y_bias: f64,
    normal: Vec3,
    tilt_range: f64,
    base_tone: f32,
    tone_span: f32,
    warm_span: f32,
    min_c: f32,
    warm_b_scale: f32,
    rng: &mut Rng,
) -> InstanceTransform {
    let y = hf.height_at(x, z) + y_bias * scale;
    let yaw = rng.next_f64() * core::f64::consts::TAU;
    let tilt_x = (rng.next_f64() - 0.5) * tilt_range;
    let tilt_z = (rng.next_f64() - 0.5) * tilt_range;
    let rotation = slope_seated_rotation(normal, yaw, tilt_x, tilt_z);
    let tone = base_tone + tone_span * rng.next_f64() as f32;
    let warm = (rng.next_f64() as f32 - 0.5) * warm_span;
    InstanceTransform {
        translation: Vec3::new(x, y, z),
        rotation,
        scale,
        tint: [
            (tone + warm).max(min_c).min(1.15),
            tone.max(min_c).min(1.12),
            (tone - warm * warm_b_scale).max(min_c).min(1.12),
            1.0,
        ],
    }
}

#[inline(never)]
fn push_hero_boulders(
    hf: &dyn Heightfield,
    count: usize,
    species: usize,
    rng: &mut Rng,
    out: &mut Vec<InstanceTransform>,
) {
    const HERO0: &[[f32; 3]] = &[
        [-1.8, -8.2, 1.40],
        [4.1, -13.2, 1.75],
        [-6.8, -19.5, 2.05],
        [1.6, -24.0, 1.45],
        [8.5, -28.0, 2.20],
        [-11.0, -34.0, 2.40],
        [4.8, -46.0, 2.35],
        [-5.2, -62.0, 2.65],
    ];
    const HERO1: &[[f32; 3]] = &[
        [2.5, -9.4, 1.25],
        [-5.4, -15.8, 1.55],
        [6.2, -21.0, 1.85],
        [-2.1, -27.5, 1.60],
        [-9.2, -31.5, 2.15],
        [10.4, -40.0, 2.30],
        [-3.8, -54.0, 2.45],
        [7.5, -74.0, 2.75],
    ];
    let hero_specs = if species == 0 { HERO0 } else { HERO1 };
    let base_tone = if species == 0 { 0.84 } else { 0.70 };
    for &[hx, hz, hscale] in hero_specs {
        if out.len() >= count {
            break;
        }
        let (hx, hz, hscale) = (f64::from(hx), f64::from(hz), f64::from(hscale));
        let (normal, _) = terrain_normal_and_slope_dyn(hf, hx, hz);
        out.push(make_rock_instance(
            hf, hx, hz, hscale, 0.16, normal, 0.24, base_tone, 0.24, 0.08, 0.42, 0.7, rng,
        ));
    }
}

/// Deterministically scatters `count` rock instances for rock species `species`
/// (`0` = granite `boulder_01`, `1` = slate `boulder_02`) by terrain slope.
pub fn scatter_rocks_species(
    hf: &impl Heightfield,
    count: usize,
    seed: u64,
    species: usize,
) -> Vec<InstanceTransform> {
    scatter_rocks_species_dyn(hf, count, seed, species)
}

#[inline(never)]
fn scatter_rocks_species_dyn(
    hf: &dyn Heightfield,
    count: usize,
    seed: u64,
    species: usize,
) -> Vec<InstanceTransform> {
    let mut rng = Rng::new(seed);
    let mut out = Vec::with_capacity(count);
    push_hero_boulders(hf, count, species, &mut rng, &mut out);

    let near_target = count.min(340);
    let base_tone = if species == 0 { 0.76 } else { 0.62 };
    while out.len() < count {
        let i = out.len();
        let mut chosen = None;
        for _ in 0..6 {
            let (x, z, scale) = if i < near_target {
                let angle = rng.next_f64() * core::f64::consts::TAU;
                let (s, c) = sin_cos(angle);
                let dist = 12.0 + rng.next_f64() * rng.next_f64() * 210.0;
                let max_sc = if dist < 32.0 { 1.45 } else { 2.75 };
                let sc = 0.55 + rng.next_f64() * rng.next_f64() * max_sc;
                (c * dist, s * dist, sc)
            } else {
                let x = (rng.next_f64() * 2.0 - 1.0) * WORLD_HALF_EXTENT_M;
                let z = (rng.next_f64() * 2.0 - 1.0) * WORLD_HALF_EXTENT_M;
                let sc = 0.85 + rng.next_f64() * rng.next_f64() * 3.8;
                (x, z, sc)
            };
            let (normal, slope) = terrain_normal_and_slope_dyn(hf, x, z);
            let weight = slope_rock_weight(slope);
            if rng.next_f64() <= weight {
                chosen = Some((x, z, scale, normal, slope));
                break;
            }
            chosen = Some((x, z, scale, normal, slope));
        }
        let Some((x, z, mut scale, normal, slope)) = chosen else {
            continue;
        };
        if slope > 0.25 {
            scale *= 1.0 + (slope - 0.25).min(0.45) * 0.5;
        }
        out.push(make_rock_instance(
            hf, x, z, scale, 0.14, normal, 0.42, base_tone, 0.36, 0.12, 0.35, 0.8, &mut rng,
        ));
    }
    out
}

/// Replaces landscape rock `InstanceSet` `slot` (`0` = granite `boulder_01`,
/// `1` = slate `boulder_02`) with a decoded CC0 `.sbmesh` [`Model`], wiring its
/// 3-level QEM LOD chain, textured catalog stone material and re-baked
/// octahedral billboard impostor. Returns the lowest-LOD physics collider mesh.
pub fn install_scanned_rock(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    slot: usize,
    model: &Model,
) -> Option<TriMesh> {
    let set = scene.instance_sets.get(slot)?;
    let quad_mesh = set.impostor?.quad_mesh;
    let first_part = model.parts.first()?;
    if first_part.mesh.indices.is_empty() {
        return None;
    }

    let lod0_mesh = first_part.mesh.clone();
    let bounds = lod0_mesh.bounds();
    let radius = ((bounds.max - bounds.min).length() * 0.5).max(0.4);
    let lod0_id = scene.add_mesh(lod0_mesh.clone());

    let mut lods = Vec::with_capacity(model.lods.len());
    let mut lowest_mesh = lod0_mesh;
    let mut min_below = f64::INFINITY;
    for level_lod in &model.lods {
        if let Some(lod_part) = level_lod.parts.first() {
            if !lod_part.mesh.indices.is_empty() && level_lod.below_pixels > 0.0 {
                let below = f64::from(level_lod.below_pixels);
                min_below = min_below.min(below);
                lowest_mesh = lod_part.mesh.clone();
                let lod_id = scene.add_mesh(lod_part.mesh.clone());
                lods.push(LodLevel {
                    mesh: lod_id,
                    below_pixels: below,
                });
            }
        }
    }

    let cat_id = model
        .catalog_material(0)
        .unwrap_or(if slot == 0 { "granite" } else { "slate" });
    let rock_mat = materials
        .material(scene, cat_id, Finish::Raw, 0.0, (slot as u64 + 1) * 19)
        .unwrap_or_else(|_| catalog_material(cat_id, Finish::Raw, 0.0, slot as u64))
        .with_roughness(0.88);

    let impostor_mat = catalog_material(cat_id, Finish::Raw, 0.0, slot as u64).with_roughness(0.88);
    let impostor_tex = Impostor::bake_atlas_texture(&lowest_mesh, &impostor_mat, 8, 16);
    let atlas_id = scene.add_texture(impostor_tex);
    let impostor_below = if min_below.is_finite() {
        (min_below * 0.65).clamp(4.0, 9.0)
    } else {
        7.0
    };

    if let Some(set) = scene.instance_sets.get_mut(slot) {
        set.mesh = lod0_id;
        set.material = rock_mat;
        set.lods = lods;
        set.impostor = Some(Impostor {
            atlas: atlas_id,
            normal_depth_atlas: None,
            quad_mesh,
            grid: 8,
            radius,
            center_y_offset: 0.0,
            below_pixels: impostor_below,
        });
    }

    let collider = model.collider_mesh();
    (collider.triangle_count() > 0).then_some(collider)
}

/// Builds a small triangle-mesh collider patch centred on `(cx, cz)` plus
/// transformed lowest-LOD colliders for any scanned rock instances within the
/// patch, so `CharacterController` walks over terrain and around real boulders.
pub fn build_local_colliders_with_rocks(
    hf: &impl Heightfield,
    cx: f64,
    cz: f64,
    scene: &Scene,
    rock_colliders: &[Option<TriMesh>],
) -> Vec<MeshCollider> {
    build_local_colliders_with_rocks_dyn(hf, cx, cz, scene, rock_colliders)
}

#[inline(never)]
fn build_local_colliders_with_rocks_dyn(
    hf: &dyn Heightfield,
    cx: f64,
    cz: f64,
    scene: &Scene,
    rock_colliders: &[Option<TriMesh>],
) -> Vec<MeshCollider> {
    let mut out = Vec::new();
    if let Some(terrain_col) = build_local_collider_dyn(hf, cx, cz) {
        out.push(terrain_col);
    }
    let patch_r2 = (COLLIDER_PATCH_HALF_M + 3.0) * (COLLIDER_PATCH_HALF_M + 3.0);
    for (slot, maybe_col) in rock_colliders.iter().enumerate() {
        let Some(base_col) = maybe_col else {
            continue;
        };
        let Some(set) = scene.instance_sets.get(slot) else {
            continue;
        };
        for inst in &set.transforms {
            let dx = inst.translation.x - cx;
            let dz = inst.translation.z - cz;
            if dx * dx + dz * dz > patch_r2 {
                continue;
            }
            let tf = Transform {
                position: inst.translation,
                rotation: inst.rotation,
                scale: Vec3::new(inst.scale, inst.scale, inst.scale),
            };
            if let Ok(mc) = MeshCollider::new(base_col.transformed(&tf)) {
                out.push(mc);
            }
        }
    }
    out
}

/// Builds a small triangle-mesh collider patch centred on `(cx, cz)` from `hf`
/// so `CharacterController` can walk anywhere on the 4 km clipmap terrain.
pub fn build_local_collider(hf: &impl Heightfield, cx: f64, cz: f64) -> Option<MeshCollider> {
    build_local_collider_dyn(hf, cx, cz)
}

#[inline(never)]
fn build_local_collider_dyn(hf: &dyn Heightfield, cx: f64, cz: f64) -> Option<MeshCollider> {
    let step = COLLIDER_PATCH_STEP_M;
    let half_cells = (COLLIDER_PATCH_HALF_M / step) as i32;
    let side = (half_cells * 2 + 1) as usize;
    let mut vertices = Vec::with_capacity(side * side * 6);
    for iz in -half_cells..=half_cells {
        let wz = cz + f64::from(iz) * step;
        for ix in -half_cells..=half_cells {
            let wx = cx + f64::from(ix) * step;
            let wy = hf.height_at(wx, wz);
            vertices.extend_from_slice(&[wx as f32, wy as f32, wz as f32, 0.0, 1.0, 0.0]);
        }
    }
    let cells = side - 1;
    let mut indices = Vec::with_capacity(cells * cells * 6);
    for qz in 0..cells {
        for qx in 0..cells {
            let i00 = (qz * side + qx) as u32;
            let i10 = (qz * side + qx + 1) as u32;
            let i01 = ((qz + 1) * side + qx) as u32;
            let i11 = ((qz + 1) * side + qx + 1) as u32;
            indices.extend_from_slice(&[i00, i01, i11, i00, i11, i10]);
        }
    }
    let mesh = Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    };
    MeshCollider::new(mesh.to_trimesh()).ok()
}
