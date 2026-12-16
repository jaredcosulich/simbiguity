//! Per-species rigid-segment meshes, sheen-PBR coat/fabric materials, and
//! scene-graph rig builders for the 3D paddock view.

use simbiguity_locomotion::{BodyPlan, Species};
use simbiguity_math::float::clamp_f64;
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_render::{Maps, Material, Mesh, MeshId, NodeId, Scene, TextureId};

use crate::paddock_assets::shift_mesh;

/// Handles for one leg's rigid-segment scene nodes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LegNodes {
    pub(crate) hip_joint: NodeId,
    pub(crate) upper: NodeId,
    pub(crate) knee_joint: NodeId,
    pub(crate) lower: NodeId,
    pub(crate) foot: NodeId,
}

/// Handles for a human's counter-phase swinging arms.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ArmNodes {
    pub(crate) left_shoulder: NodeId,
    pub(crate) left_upper: NodeId,
    pub(crate) left_elbow: NodeId,
    pub(crate) left_lower: NodeId,
    pub(crate) right_shoulder: NodeId,
    pub(crate) right_upper: NodeId,
    pub(crate) right_elbow: NodeId,
    pub(crate) right_lower: NodeId,
}

/// Handles for all rigid-segment body nodes and meshes of one animal.
pub(crate) struct AnimalRig {
    pub(crate) leg_count: usize,
    pub(crate) upper_leg_mesh: MeshId,
    pub(crate) lower_leg_mesh: MeshId,
    pub(crate) foot_mesh: MeshId,
    pub(crate) upper_leg_len: f64,
    pub(crate) lower_leg_len: f64,
    pub(crate) legs: [LegNodes; 4],
    pub(crate) torso: NodeId,
    pub(crate) chest: Option<NodeId>,
    pub(crate) croup: Option<NodeId>,
    pub(crate) neck: NodeId,
    pub(crate) head: NodeId,
    pub(crate) muzzle: Option<NodeId>,
    pub(crate) ear_l: Option<NodeId>,
    pub(crate) ear_r: Option<NodeId>,
    pub(crate) mane: Option<NodeId>,
    pub(crate) tail_upper: Option<NodeId>,
    pub(crate) tail_lower: Option<NodeId>,
    pub(crate) arms: Option<ArmNodes>,
}

/// Builds a `+Y`-aligned capsule whose total pole-to-pole height is **exact**
/// `total_length` (`y ∈ [-0.5 * total_length, +0.5 * total_length]`), matching
/// `BodyPlan::upper_leg_m` and `lower_leg_m` to `< 1e-6 m`.
pub(crate) fn build_exact_capsule(radius: f64, total_length: f64, rings: u32, segs: u32) -> Mesh {
    let safe_len = total_length.max(1e-3);
    let r = radius.min(0.45 * safe_len).max(1e-4);
    let shaft = (safe_len - 2.0 * r).max(0.0);
    Mesh::capsule(r, shaft, rings, segs)
}

/// Builds a `+X`-aligned capsule of `total_length` and `radius` (rotated from `+Y`
/// into `+X` in local mesh coordinates).
pub(crate) fn build_x_capsule(radius: f64, total_length: f64, rings: u32, segs: u32) -> Mesh {
    let mut m = build_exact_capsule(radius, total_length, rings, segs);
    // Rotate +Y -> +X: (x, y, z) -> (y, -x, z).
    for v in m.vertices.chunks_exact_mut(6) {
        let (px, py, nx, ny) = (v[0], v[1], v[3], v[4]);
        v[0] = py;
        v[1] = -px;
        v[3] = ny;
        v[4] = -nx;
    }
    if m.has_surface() {
        for s in m.surface.chunks_exact_mut(6) {
            let (tx, ty) = (s[2], s[3]);
            s[2] = ty;
            s[3] = -tx;
        }
    }
    m
}

/// Scales every vertex position of `mesh` by `(sx, sy, sz)` and renormalizes normals.
fn scale_mesh(mesh: &mut Mesh, sx: f64, sy: f64, sz: f64) {
    let (fx, fy, fz) = (sx as f32, sy as f32, sz as f32);
    let (ix, iy, iz) = (1.0 / fx, 1.0 / fy, 1.0 / fz);
    for v in mesh.vertices.chunks_exact_mut(6) {
        v[0] *= fx;
        v[1] *= fy;
        v[2] *= fz;
        let nx = v[3] * ix;
        let ny = v[4] * iy;
        let nz = v[5] * iz;
        let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-6);
        v[3] = nx / len;
        v[4] = ny / len;
        v[5] = nz / len;
    }
}

/// Builds a foot/hoof/paw/shoe mesh whose bottom sole sits at **exact** `y = 0.0`
/// and extends upward into `+Y` to wrap the lower limb cleanly.
fn build_foot_mesh(species: Species, l0: f64) -> Mesh {
    let mut m = match species {
        Species::Horse => {
            let size = Vec3::new(0.125, 0.095, 0.115);
            let mut hoof = Mesh::rounded_cuboid(size, 0.024, 3);
            shift_mesh(&mut hoof, Vec3::new(0.015, 0.5 * size.y, 0.0));
            hoof
        }
        Species::Human => {
            let size = Vec3::new(0.24, 0.085, 0.10);
            let mut shoe = Mesh::rounded_cuboid(size, 0.025, 3);
            shift_mesh(&mut shoe, Vec3::new(0.055, 0.5 * size.y, 0.0));
            shoe
        }
        Species::Dog => {
            let size = Vec3::new(0.088, 0.048, 0.068);
            let mut paw = Mesh::rounded_cuboid(size, 0.018, 3);
            shift_mesh(&mut paw, Vec3::new(0.018, 0.5 * size.y, 0.0));
            paw
        }
        Species::Cat => {
            let s = l0 / 0.45;
            let size = Vec3::new(0.075 * s, 0.040 * s, 0.058 * s);
            let mut paw = Mesh::rounded_cuboid(size, 0.014 * s, 3);
            shift_mesh(&mut paw, Vec3::new(0.012 * s, 0.5 * size.y, 0.0));
            paw
        }
    };
    // Snap exact minimum Y vertex to 0.0 so sole height equals node translation.y.
    let min_y = m.bounds().min.y;
    if min_y.abs() > 1e-9 {
        shift_mesh(&mut m, Vec3::new(0.0, -min_y, 0.0));
    }
    m
}

/// Palette of PBR coat, dark-point, hoof/shoe, and accent materials for one species.
struct SpeciesMaterials {
    coat: Material,
    dark: Material,
    foot: Material,
    accent: Material,
}

fn species_materials(species: Species, coat_tex: TextureId) -> SpeciesMaterials {
    let maps = Maps {
        albedo: Some(coat_tex),
        uv_scale: [2.0, 2.0],
        ..Maps::NONE
    };
    match species {
        Species::Horse => SpeciesMaterials {
            coat: Material::textured(maps, 0.52, 0.0)
                .with_tint([0.175, 0.052, 0.018])
                .with_sheen([0.45, 0.22, 0.11], 0.38),
            dark: Material::textured(maps, 0.60, 0.0)
                .with_tint([0.032, 0.022, 0.016])
                .with_sheen([0.12, 0.09, 0.07], 0.45),
            foot: Material::textured(maps, 0.30, 0.0).with_tint([0.048, 0.042, 0.038]),
            accent: Material::textured(maps, 0.62, 0.0)
                .with_tint([0.105, 0.038, 0.018])
                .with_sheen([0.28, 0.16, 0.10], 0.46),
        },
        Species::Dog => SpeciesMaterials {
            coat: Material::textured(maps, 0.64, 0.0)
                .with_tint([0.38, 0.20, 0.068])
                .with_sheen([0.66, 0.45, 0.22], 0.48),
            dark: Material::textured(maps, 0.64, 0.0)
                .with_tint([0.09, 0.052, 0.028])
                .with_sheen([0.22, 0.14, 0.09], 0.54),
            foot: Material::textured(maps, 0.56, 0.0).with_tint([0.10, 0.062, 0.036]),
            accent: Material::textured(maps, 0.62, 0.0)
                .with_tint([0.48, 0.30, 0.12])
                .with_sheen([0.70, 0.52, 0.30], 0.48),
        },
        Species::Cat => SpeciesMaterials {
            coat: Material::textured(maps, 0.62, 0.0)
                .with_tint([0.44, 0.19, 0.06])
                .with_sheen([0.68, 0.42, 0.20], 0.46),
            dark: Material::textured(maps, 0.64, 0.0)
                .with_tint([0.16, 0.07, 0.03])
                .with_sheen([0.32, 0.18, 0.10], 0.50),
            foot: Material::textured(maps, 0.56, 0.0).with_tint([0.52, 0.38, 0.25]),
            accent: Material::textured(maps, 0.60, 0.0).with_tint([0.54, 0.36, 0.20]),
        },
        Species::Human => SpeciesMaterials {
            coat: Material::textured(maps, 0.70, 0.0)
                .with_tint([0.055, 0.14, 0.36])
                .with_sheen([0.26, 0.42, 0.66], 0.52),
            dark: Material::textured(maps, 0.74, 0.0)
                .with_tint([0.068, 0.075, 0.095])
                .with_sheen([0.18, 0.20, 0.26], 0.56),
            foot: Material::textured(maps, 0.44, 0.0).with_tint([0.48, 0.068, 0.048]),
            accent: Material::textured(maps, 0.54, 0.0).with_tint([0.48, 0.28, 0.18]),
        },
    }
}

/// Builds a unit quaternion rotating `+Y` onto unit direction `dir`.
pub(crate) fn quat_from_unit_y(dir: Vec3) -> Quat {
    let d = clamp_f64(dir.y, -1.0, 1.0);
    if d > 0.999_999_999 {
        return Quat::IDENTITY;
    }
    if d < -0.999_999_999 {
        return Quat::from_axis_angle(Vec3::Z, core::f64::consts::PI);
    }
    let axis = Vec3::Y.cross(dir);
    Quat::new(1.0 + d, axis.x, axis.y, axis.z).normalize()
}

/// Computes a rigid transform placing a `+Y`-aligned segment from endpoint `a`
/// (top, `+0.5 * seg_len`) to endpoint `b` (bottom, `-0.5 * seg_len`).
pub(crate) fn segment_transform(a: Vec3, b: Vec3) -> Mat4 {
    let mid = (a + b) * 0.5;
    let axis = a - b;
    let rot = match axis.normalize() {
        Some(dir) => quat_from_unit_y(dir),
        None => Quat::IDENTITY,
    };
    Mat4::translation(mid) * Mat4::rotation(rot)
}

/// Builds every mesh and scene node for `plan` and adds them to `scene`.
pub(crate) fn build_animal_rig(
    scene: &mut Scene,
    plan: &BodyPlan,
    coat_tex: TextureId,
) -> AnimalRig {
    let l0 = plan.leg_length_m;
    let mats = species_materials(plan.species, coat_tex);

    let (r_upper, r_lower) = match plan.species {
        Species::Horse => (0.095, 0.052),
        Species::Human => (0.078, 0.056),
        Species::Dog => (0.044, 0.028),
        Species::Cat => (0.026, 0.018),
    };

    let upper_leg_mesh = scene.add_mesh(build_exact_capsule(r_upper, plan.upper_leg_m, 6, 12));
    let lower_leg_mesh = scene.add_mesh(build_exact_capsule(r_lower, plan.lower_leg_m, 6, 12));
    let knee_mesh = scene.add_mesh(Mesh::sphere(r_upper * 0.88, 7, 12));
    let hip_mesh = scene.add_mesh(Mesh::sphere(r_upper * 1.18, 7, 12));
    let foot_mesh = scene.add_mesh(build_foot_mesh(plan.species, l0));

    let upper_mat = match plan.species {
        Species::Human => mats.dark,
        _ => mats.coat,
    };
    let lower_mat = match plan.species {
        Species::Horse => mats.dark,
        Species::Human => mats.accent,
        _ => mats.coat,
    };

    let mut legs = [LegNodes {
        hip_joint: NodeId(0),
        upper: NodeId(0),
        knee_joint: NodeId(0),
        lower: NodeId(0),
        foot: NodeId(0),
    }; 4];
    let leg_count = plan.leg_count();
    for slot in legs.iter_mut().take(leg_count) {
        let hip_joint = scene.add_node(hip_mesh, Mat4::IDENTITY, upper_mat);
        let upper = scene.add_node(upper_leg_mesh, Mat4::IDENTITY, upper_mat);
        let knee_joint = scene.add_node(knee_mesh, Mat4::IDENTITY, lower_mat);
        let lower = scene.add_node(lower_leg_mesh, Mat4::IDENTITY, lower_mat);
        let foot = scene.add_node(foot_mesh, Mat4::IDENTITY, mats.foot);
        *slot = LegNodes {
            hip_joint,
            upper,
            knee_joint,
            lower,
            foot,
        };
    }

    let leg_meshes = (upper_leg_mesh, lower_leg_mesh, foot_mesh);
    if plan.species == Species::Human {
        build_human_upper_body(scene, plan, &mats, leg_meshes, legs)
    } else {
        build_quadruped_upper_body(scene, plan, &mats, leg_meshes, legs)
    }
}

fn build_human_upper_body(
    scene: &mut Scene,
    plan: &BodyPlan,
    mats: &SpeciesMaterials,
    leg_meshes: (MeshId, MeshId, MeshId),
    legs: [LegNodes; 4],
) -> AnimalRig {
    let (upper_leg_mesh, lower_leg_mesh, foot_mesh) = leg_meshes;
    let mut torso_m = Mesh::rounded_cuboid(Vec3::new(0.22, 0.54, 0.34), 0.08, 4);
    shift_mesh(&mut torso_m, Vec3::new(0.0, 0.28, 0.0));
    let torso_mesh = scene.add_mesh(torso_m);
    let torso = scene.add_node(torso_mesh, Mat4::IDENTITY, mats.coat);

    let pelvis_m = Mesh::rounded_cuboid(Vec3::new(0.20, 0.16, 0.32), 0.06, 3);
    let pelvis_mesh = scene.add_mesh(pelvis_m);
    let chest = Some(scene.add_node(pelvis_mesh, Mat4::IDENTITY, mats.dark));

    let neck_mesh = scene.add_mesh(build_exact_capsule(0.055, 0.14, 5, 10));
    let neck = scene.add_node(neck_mesh, Mat4::IDENTITY, mats.accent);

    let mut head_m = Mesh::sphere(0.115, 9, 14);
    scale_mesh(&mut head_m, 1.04, 1.12, 0.94);
    let head_mesh = scene.add_mesh(head_m);
    let head = scene.add_node(head_mesh, Mat4::IDENTITY, mats.accent);

    let hair_m = Mesh::sphere(0.118, 7, 12);
    let hair_mesh = scene.add_mesh(hair_m);
    let mane = Some(scene.add_node(hair_mesh, Mat4::IDENTITY, mats.dark));

    let upper_arm_mesh = scene.add_mesh(build_exact_capsule(0.046, 0.30, 5, 10));
    let lower_arm_mesh = scene.add_mesh(build_exact_capsule(0.038, 0.27, 5, 10));
    let shoulder_mesh = scene.add_mesh(Mesh::sphere(0.056, 6, 10));
    let elbow_mesh = scene.add_mesh(Mesh::sphere(0.044, 6, 10));

    let arms = Some(ArmNodes {
        left_shoulder: scene.add_node(shoulder_mesh, Mat4::IDENTITY, mats.coat),
        left_upper: scene.add_node(upper_arm_mesh, Mat4::IDENTITY, mats.coat),
        left_elbow: scene.add_node(elbow_mesh, Mat4::IDENTITY, mats.accent),
        left_lower: scene.add_node(lower_arm_mesh, Mat4::IDENTITY, mats.accent),
        right_shoulder: scene.add_node(shoulder_mesh, Mat4::IDENTITY, mats.coat),
        right_upper: scene.add_node(upper_arm_mesh, Mat4::IDENTITY, mats.coat),
        right_elbow: scene.add_node(elbow_mesh, Mat4::IDENTITY, mats.accent),
        right_lower: scene.add_node(lower_arm_mesh, Mat4::IDENTITY, mats.accent),
    });

    AnimalRig {
        leg_count: plan.leg_count(),
        upper_leg_mesh,
        lower_leg_mesh,
        foot_mesh,
        upper_leg_len: plan.upper_leg_m,
        lower_leg_len: plan.lower_leg_m,
        legs,
        torso,
        chest,
        croup: None,
        neck,
        head,
        muzzle: None,
        ear_l: None,
        ear_r: None,
        mane,
        tail_upper: None,
        tail_lower: None,
        arms,
    }
}

fn build_quadruped_upper_body(
    scene: &mut Scene,
    plan: &BodyPlan,
    mats: &SpeciesMaterials,
    leg_meshes: (MeshId, MeshId, MeshId),
    legs: [LegNodes; 4],
) -> AnimalRig {
    let (upper_leg_mesh, lower_leg_mesh, foot_mesh) = leg_meshes;
    let l0 = plan.leg_length_m;
    let torso_len = plan.torso_length_m;
    let is_horse = plan.species == Species::Horse;

    let barrel_r = 0.24 * l0;
    let mut torso_m = build_x_capsule(barrel_r, torso_len + 0.30 * l0, 8, 16);
    scale_mesh(&mut torso_m, 1.0, 1.08, 0.84);
    let torso_mesh = scene.add_mesh(torso_m);
    let torso = scene.add_node(torso_mesh, Mat4::IDENTITY, mats.coat);

    let mut chest_m = Mesh::sphere(barrel_r * 1.02, 8, 14);
    scale_mesh(&mut chest_m, 1.15, 1.10, 0.88);
    let chest_mesh = scene.add_mesh(chest_m);
    let chest = Some(scene.add_node(chest_mesh, Mat4::IDENTITY, mats.coat));

    let mut croup_m = Mesh::sphere(barrel_r * 1.04, 8, 14);
    scale_mesh(&mut croup_m, 1.18, 1.08, 0.90);
    let croup_mesh = scene.add_mesh(croup_m);
    let croup = Some(scene.add_node(croup_mesh, Mat4::IDENTITY, mats.coat));

    let neck_r = if is_horse { 0.135 * l0 } else { 0.145 * l0 };
    let neck_len = if is_horse { 0.68 * l0 } else { 0.44 * l0 };
    let mut neck_m = build_exact_capsule(neck_r, neck_len, 7, 12);
    scale_mesh(&mut neck_m, 1.05, 1.0, 0.78);
    let neck_mesh = scene.add_mesh(neck_m);
    let neck = scene.add_node(neck_mesh, Mat4::IDENTITY, mats.coat);

    let head_r = if is_horse { 0.115 * l0 } else { 0.155 * l0 };
    let mut head_m = Mesh::sphere(head_r, 8, 12);
    scale_mesh(&mut head_m, 1.25, 1.05, 0.86);
    let head_mesh = scene.add_mesh(head_m);
    let head = scene.add_node(head_mesh, Mat4::IDENTITY, mats.coat);

    let muzzle_r = if is_horse { 0.072 * l0 } else { 0.088 * l0 };
    let muzzle_len = if is_horse { 0.36 * l0 } else { 0.30 * l0 };
    let mut muzzle_m = build_exact_capsule(muzzle_r, muzzle_len, 6, 10);
    scale_mesh(&mut muzzle_m, 1.0, 1.0, 0.88);
    let muzzle_mesh = scene.add_mesh(muzzle_m);
    let muzzle = Some(scene.add_node(muzzle_mesh, Mat4::IDENTITY, mats.accent));

    let ear_mesh = scene.add_mesh(build_exact_capsule(0.030 * l0, 0.155 * l0, 5, 8));
    let ear_l = Some(scene.add_node(ear_mesh, Mat4::IDENTITY, mats.dark));
    let ear_r = Some(scene.add_node(ear_mesh, Mat4::IDENTITY, mats.dark));

    let mane = if is_horse {
        let mut mane_m = build_exact_capsule(0.048 * l0, 0.58 * l0, 5, 10);
        scale_mesh(&mut mane_m, 1.15, 1.0, 0.45);
        let mane_mesh = scene.add_mesh(mane_m);
        Some(scene.add_node(mane_mesh, Mat4::IDENTITY, mats.dark))
    } else {
        None
    };

    let tail_r = if is_horse { 0.055 * l0 } else { 0.046 * l0 };
    let tail_len_1 = if is_horse { 0.42 * l0 } else { 0.34 * l0 };
    let tail_len_2 = if is_horse { 0.46 * l0 } else { 0.28 * l0 };
    let tail_m1 = scene.add_mesh(build_exact_capsule(tail_r, tail_len_1, 5, 10));
    let tail_m2 = scene.add_mesh(build_exact_capsule(tail_r * 0.82, tail_len_2, 5, 10));
    let tail_mat = if is_horse { mats.dark } else { mats.coat };
    let tail_upper = Some(scene.add_node(tail_m1, Mat4::IDENTITY, tail_mat));
    let tail_lower = Some(scene.add_node(tail_m2, Mat4::IDENTITY, tail_mat));

    AnimalRig {
        leg_count: plan.leg_count(),
        upper_leg_mesh,
        lower_leg_mesh,
        foot_mesh,
        upper_leg_len: plan.upper_leg_m,
        lower_leg_len: plan.lower_leg_m,
        legs,
        torso,
        chest,
        croup,
        neck,
        head,
        muzzle,
        ear_l,
        ear_r,
        mane,
        tail_upper,
        tail_lower,
        arms: None,
    }
}
