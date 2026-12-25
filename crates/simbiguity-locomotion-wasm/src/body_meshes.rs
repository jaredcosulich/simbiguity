//! Procedurally sculpted, anatomically proportioned GPU-skinned organic meshes
//! and PBR coat/fabric materials for horse, human, dog, and cat rigs in the 3D
//! paddock view.
//!
//! Every creature is built in its canonical COM-local bind pose matching
//! [`simbiguity_locomotion::Animal::bind_pose_transforms`], with smooth
//! cross-section lofting and four-bone linear blend skinning weights across
//! shoulders, hips, knees/hocks, neck, head, and tail.

use std::vec;
use std::vec::Vec;

use simbiguity_locomotion::{Animal, BodyPlan, Species};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    invert_affine_mat4, BonePalette, BonePaletteId, Maps, Material, MeshId, NodeId, Scene,
    SkinVertex, TextureId,
};

use crate::quadruped_mesh::build_skinned_quadruped;
use crate::skin_builder::{LoftRing, SkinnedMeshBuilder};

/// Handles for all GPU-skinned body nodes, bind pose inverses, and bone
/// palette metadata of one animated animal in the paddock scene.
pub(crate) struct AnimalRig {
    pub(crate) leg_count: usize,
    pub(crate) upper_leg_len: f64,
    pub(crate) lower_leg_len: f64,
    pub(crate) palette_id: BonePaletteId,
    pub(crate) bind_transforms: Vec<Mat4>,
    pub(crate) inv_bind_transforms: Vec<Mat4>,
    pub(crate) live_local_transforms: Vec<Mat4>,
    pub(crate) nodes: Vec<NodeId>,
    pub(crate) foot_mesh: MeshId,
    pub(crate) foot_sole_bind_points: [Vec3; 4],
    pub(crate) foot_bone_indices: [usize; 4],
    pub(crate) leg_upper_bones: [usize; 4],
    pub(crate) leg_lower_bones: [usize; 4],
}

/// Palette of PBR coat, dark-point, hoof/shoe, and accent materials for one species.
pub(crate) struct SpeciesMaterials {
    pub(crate) coat: Material,
    pub(crate) dark: Material,
    pub(crate) foot: Material,
    pub(crate) accent: Material,
}

fn species_materials(species: Species, coat_tex: TextureId) -> SpeciesMaterials {
    let maps = Maps {
        albedo: Some(coat_tex),
        uv_scale: [2.5, 2.5],
        ..Maps::NONE
    };
    match species {
        Species::Horse => SpeciesMaterials {
            coat: Material::textured(maps, 0.46, 0.0)
                .with_tint([0.195, 0.058, 0.020])
                .with_sheen([0.52, 0.26, 0.13], 0.34),
            dark: Material::textured(maps, 0.56, 0.0)
                .with_tint([0.028, 0.020, 0.015])
                .with_sheen([0.14, 0.10, 0.08], 0.44),
            foot: Material::textured(maps, 0.28, 0.0).with_tint([0.045, 0.040, 0.036]),
            accent: Material::textured(maps, 0.58, 0.0)
                .with_tint([0.115, 0.040, 0.018])
                .with_sheen([0.30, 0.17, 0.10], 0.44),
        },
        Species::Dog => SpeciesMaterials {
            coat: Material::textured(maps, 0.62, 0.0)
                .with_tint([0.40, 0.215, 0.074])
                .with_sheen([0.68, 0.46, 0.23], 0.46),
            dark: Material::textured(maps, 0.60, 0.0)
                .with_tint([0.085, 0.048, 0.026])
                .with_sheen([0.22, 0.14, 0.09], 0.52),
            foot: Material::textured(maps, 0.54, 0.0).with_tint([0.11, 0.068, 0.038]),
            accent: Material::textured(maps, 0.60, 0.0)
                .with_tint([0.50, 0.32, 0.13])
                .with_sheen([0.72, 0.54, 0.32], 0.46),
        },
        Species::Cat => SpeciesMaterials {
            coat: Material::textured(maps, 0.60, 0.0)
                .with_tint([0.45, 0.20, 0.065])
                .with_sheen([0.70, 0.44, 0.21], 0.44),
            dark: Material::textured(maps, 0.62, 0.0)
                .with_tint([0.15, 0.065, 0.028])
                .with_sheen([0.32, 0.18, 0.10], 0.48),
            foot: Material::textured(maps, 0.54, 0.0).with_tint([0.54, 0.40, 0.26]),
            accent: Material::textured(maps, 0.58, 0.0).with_tint([0.56, 0.38, 0.22]),
        },
        Species::Human => SpeciesMaterials {
            coat: Material::textured(maps, 0.68, 0.0)
                .with_tint([0.055, 0.15, 0.38])
                .with_sheen([0.28, 0.44, 0.68], 0.50),
            dark: Material::textured(maps, 0.72, 0.0)
                .with_tint([0.068, 0.076, 0.098])
                .with_sheen([0.18, 0.20, 0.26], 0.54),
            foot: Material::textured(maps, 0.42, 0.0).with_tint([0.50, 0.072, 0.050]),
            accent: Material::textured(maps, 0.52, 0.0).with_tint([0.52, 0.31, 0.20]),
        },
    }
}

/// Builds every GPU-skinned mesh, bone palette, and scene node for `animal`
/// and registers them on `scene`.
pub(crate) fn build_animal_rig(
    scene: &mut Scene,
    animal: &Animal,
    coat_tex: TextureId,
) -> AnimalRig {
    let plan = *animal.body_plan();
    let bind_transforms = animal.bind_pose_transforms();
    let inv_bind_transforms: Vec<Mat4> = bind_transforms.iter().map(invert_affine_mat4).collect();
    let live_local_transforms = bind_transforms.clone();
    let palette_id = scene.add_bone_palette(BonePalette::identity(bind_transforms.len()));
    let mats = species_materials(plan.species, coat_tex);

    if plan.species == Species::Human {
        build_skinned_human(
            scene,
            &plan,
            &mats,
            palette_id,
            bind_transforms,
            inv_bind_transforms,
            live_local_transforms,
        )
    } else {
        build_skinned_quadruped(
            scene,
            &plan,
            &mats,
            palette_id,
            bind_transforms,
            inv_bind_transforms,
            live_local_transforms,
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn build_skinned_human(
    scene: &mut Scene,
    plan: &BodyPlan,
    mats: &SpeciesMaterials,
    palette_id: BonePaletteId,
    bind_transforms: Vec<Mat4>,
    inv_bind_transforms: Vec<Mat4>,
    live_local_transforms: Vec<Mat4>,
) -> AnimalRig {
    let half_w = plan.hip_half_width_m;
    let mut jersey = SkinnedMeshBuilder::new();
    let mut trousers = SkinnedMeshBuilder::new();
    let mut skin_b = SkinnedMeshBuilder::new();
    let mut shoes = SkinnedMeshBuilder::new();

    // 1. Athletic torso / jersey (waist -> chest -> broad shoulders -> collar).
    let torso_rings = [
        LoftRing {
            center: Vec3::new(0.0, 0.04, 0.0),
            rx: 0.145,
            ry_top: 0.105,
            ry_bot: 0.105,
            skin: SkinVertex::blend2(0, 1, 0.40),
        },
        LoftRing {
            center: Vec3::new(0.0, 0.16, 0.0),
            rx: 0.140,
            ry_top: 0.108,
            ry_bot: 0.105,
            skin: SkinVertex::blend2(0, 1, 0.80),
        },
        LoftRing {
            center: Vec3::new(0.005, 0.32, 0.0),
            rx: 0.165,
            ry_top: 0.125,
            ry_bot: 0.115,
            skin: SkinVertex::rigid(1),
        },
        LoftRing {
            center: Vec3::new(0.008, 0.46, 0.0),
            rx: 0.195,
            ry_top: 0.115,
            ry_bot: 0.110,
            skin: SkinVertex::rigid(1),
        },
        LoftRing {
            center: Vec3::new(0.010, 0.53, 0.0),
            rx: 0.110,
            ry_top: 0.075,
            ry_bot: 0.075,
            skin: SkinVertex::blend2(1, 2, 0.45),
        },
    ];
    jersey.add_loft(&torso_rings, 18, Vec3::X, 2.2);

    // 2. Pelvis + sculpted athletic legs (left: 4,5,6; right: 7,8,9).
    let pelvis_rings = [
        LoftRing {
            center: Vec3::new(0.0, -0.07, 0.0),
            rx: 0.155,
            ry_top: 0.105,
            ry_bot: 0.105,
            skin: SkinVertex::rigid(0),
        },
        LoftRing {
            center: Vec3::new(0.0, 0.00, 0.0),
            rx: 0.165,
            ry_top: 0.115,
            ry_bot: 0.115,
            skin: SkinVertex::rigid(0),
        },
        LoftRing {
            center: Vec3::new(0.0, 0.07, 0.0),
            rx: 0.150,
            ry_top: 0.105,
            ry_bot: 0.105,
            skin: SkinVertex::blend2(0, 1, 0.35),
        },
    ];
    trousers.add_loft(&pelvis_rings, 16, Vec3::X, 2.4);

    let mut foot_sole_bind_points = [Vec3::ZERO; 4];
    let mut foot_bone_indices = [0usize; 4];
    let mut leg_upper_bones = [0usize; 4];
    let mut leg_lower_bones = [0usize; 4];

    for (idx, &(z_side, up_b, lo_b, ft_b)) in
        [(-half_w, 4u16, 5u16, 6u16), (half_w, 7u16, 8u16, 9u16)]
            .iter()
            .enumerate()
    {
        let hip = Vec3::new(0.0, 0.0, z_side);
        let knee = Vec3::new(0.0, -plan.upper_leg_m, z_side);
        let foot = Vec3::new(0.0, -(plan.upper_leg_m + plan.lower_leg_m), z_side);
        foot_sole_bind_points[idx] = foot;
        foot_bone_indices[idx] = ft_b as usize;
        leg_upper_bones[idx] = up_b as usize;
        leg_lower_bones[idx] = lo_b as usize;

        let leg_rings = [
            LoftRing {
                center: hip + Vec3::new(0.0, 0.04, 0.0),
                rx: 0.088,
                ry_top: 0.095,
                ry_bot: 0.095,
                skin: SkinVertex::blend2(0, up_b, 0.50),
            },
            LoftRing {
                center: hip + Vec3::new(0.0, -0.18, 0.0),
                rx: 0.078,
                ry_top: 0.085,
                ry_bot: 0.085,
                skin: SkinVertex::rigid(up_b),
            },
            LoftRing {
                center: knee + Vec3::new(0.0, 0.05, 0.0),
                rx: 0.062,
                ry_top: 0.066,
                ry_bot: 0.064,
                skin: SkinVertex::blend2(up_b, lo_b, 0.30),
            },
            LoftRing {
                center: knee,
                rx: 0.058,
                ry_top: 0.062,
                ry_bot: 0.060,
                skin: SkinVertex::blend2(up_b, lo_b, 0.50),
            },
            LoftRing {
                center: knee + Vec3::new(0.0, -0.15, 0.0),
                rx: 0.058,
                ry_top: 0.064,
                ry_bot: 0.060,
                skin: SkinVertex::rigid(lo_b),
            },
            LoftRing {
                center: foot + Vec3::new(0.0, 0.075, 0.0),
                rx: 0.042,
                ry_top: 0.046,
                ry_bot: 0.044,
                skin: SkinVertex::blend2(lo_b, ft_b, 0.55),
            },
        ];
        trousers.add_loft(&leg_rings, 14, Vec3::X, 2.5);

        // Contoured running shoe with flat sole at exact y = foot.y.
        let shoe_skin = SkinVertex::rigid(ft_b);
        let shoe_rings = [
            LoftRing {
                center: foot + Vec3::new(-0.065, 0.040, 0.0),
                rx: 0.046,
                ry_top: 0.044,
                ry_bot: 0.040,
                skin: shoe_skin,
            },
            LoftRing {
                center: foot + Vec3::new(0.015, 0.042, 0.0),
                rx: 0.050,
                ry_top: 0.045,
                ry_bot: 0.042,
                skin: shoe_skin,
            },
            LoftRing {
                center: foot + Vec3::new(0.115, 0.032, 0.0),
                rx: 0.048,
                ry_top: 0.030,
                ry_bot: 0.032,
                skin: shoe_skin,
            },
            LoftRing {
                center: foot + Vec3::new(0.165, 0.022, 0.0),
                rx: 0.032,
                ry_top: 0.020,
                ry_bot: 0.022,
                skin: shoe_skin,
            },
        ];
        shoes.add_loft(&shoe_rings, 12, Vec3::Y, 4.0);
    }

    // 3. Neck, sculpted head, and hair crown (bones 2 & 3).
    let neck_rings = [
        LoftRing {
            center: Vec3::new(0.010, 0.49, 0.0),
            rx: 0.060,
            ry_top: 0.060,
            ry_bot: 0.060,
            skin: SkinVertex::blend2(1, 2, 0.50),
        },
        LoftRing {
            center: Vec3::new(0.015, 0.57, 0.0),
            rx: 0.054,
            ry_top: 0.056,
            ry_bot: 0.056,
            skin: SkinVertex::rigid(2),
        },
        LoftRing {
            center: Vec3::new(0.022, 0.64, 0.0),
            rx: 0.062,
            ry_top: 0.068,
            ry_bot: 0.065,
            skin: SkinVertex::blend2(2, 3, 0.65),
        },
    ];
    skin_b.add_loft(&neck_rings, 12, Vec3::X, 3.0);
    skin_b.add_ellipsoid(
        Vec3::new(0.026, 0.73, 0.0),
        0.112,
        0.125,
        0.098,
        10,
        16,
        SkinVertex::rigid(3),
    );
    trousers.add_ellipsoid(
        Vec3::new(0.005, 0.768, 0.0),
        0.114,
        0.105,
        0.102,
        8,
        14,
        SkinVertex::rigid(3),
    );

    // 4. Smoothly skinned arms (upper sleeves in jersey, forearms & hands in skin).
    for &(z_side, up_b, lo_b) in &[(-0.20, 10u16, 11u16), (0.20, 12u16, 13u16)] {
        let sh = Vec3::new(0.01, 0.48, z_side);
        let el = sh + Vec3::new(0.0, -0.30, 0.0);
        let hand = el + Vec3::new(0.0, -0.27, 0.0);

        let sleeve_rings = [
            LoftRing {
                center: sh + Vec3::new(0.0, 0.02, -z_side.signum() * 0.03),
                rx: 0.062,
                ry_top: 0.066,
                ry_bot: 0.066,
                skin: SkinVertex::blend2(1, up_b, 0.45),
            },
            LoftRing {
                center: sh + Vec3::new(0.0, -0.06, 0.0),
                rx: 0.054,
                ry_top: 0.056,
                ry_bot: 0.056,
                skin: SkinVertex::rigid(up_b),
            },
            LoftRing {
                center: sh + Vec3::new(0.0, -0.22, 0.0),
                rx: 0.046,
                ry_top: 0.048,
                ry_bot: 0.048,
                skin: SkinVertex::rigid(up_b),
            },
        ];
        jersey.add_loft(&sleeve_rings, 12, Vec3::X, 3.0);

        let arm_rings = [
            LoftRing {
                center: sh + Vec3::new(0.0, -0.20, 0.0),
                rx: 0.044,
                ry_top: 0.046,
                ry_bot: 0.046,
                skin: SkinVertex::rigid(up_b),
            },
            LoftRing {
                center: el,
                rx: 0.042,
                ry_top: 0.044,
                ry_bot: 0.044,
                skin: SkinVertex::blend2(up_b, lo_b, 0.50),
            },
            LoftRing {
                center: el + Vec3::new(0.0, -0.14, 0.0),
                rx: 0.038,
                ry_top: 0.040,
                ry_bot: 0.040,
                skin: SkinVertex::rigid(lo_b),
            },
            LoftRing {
                center: hand + Vec3::new(0.0, 0.04, 0.0),
                rx: 0.030,
                ry_top: 0.032,
                ry_bot: 0.032,
                skin: SkinVertex::rigid(lo_b),
            },
            LoftRing {
                center: hand - Vec3::new(0.0, 0.03, 0.0),
                rx: 0.034,
                ry_top: 0.024,
                ry_bot: 0.024,
                skin: SkinVertex::rigid(lo_b),
            },
        ];
        skin_b.add_loft(&arm_rings, 12, Vec3::X, 3.0);
    }

    let (j_m, j_s) = jersey.finish();
    let (t_m, t_s) = trousers.finish();
    let (s_m, s_s) = skin_b.finish();
    let (f_m, f_s) = shoes.finish();

    let j_mesh = scene.add_skinned_mesh(j_m, j_s);
    let t_mesh = scene.add_skinned_mesh(t_m, t_s);
    let s_mesh = scene.add_skinned_mesh(s_m, s_s);
    let foot_mesh = scene.add_skinned_mesh(f_m, f_s);

    let nodes = vec![
        scene.add_skinned_node(j_mesh, Mat4::IDENTITY, mats.coat, palette_id),
        scene.add_skinned_node(t_mesh, Mat4::IDENTITY, mats.dark, palette_id),
        scene.add_skinned_node(s_mesh, Mat4::IDENTITY, mats.accent, palette_id),
        scene.add_skinned_node(foot_mesh, Mat4::IDENTITY, mats.foot, palette_id),
    ];

    AnimalRig {
        leg_count: plan.leg_count(),
        upper_leg_len: plan.upper_leg_m,
        lower_leg_len: plan.lower_leg_m,
        palette_id,
        bind_transforms,
        inv_bind_transforms,
        live_local_transforms,
        nodes,
        foot_mesh,
        foot_sole_bind_points,
        foot_bone_indices,
        leg_upper_bones,
        leg_lower_bones,
    }
}
