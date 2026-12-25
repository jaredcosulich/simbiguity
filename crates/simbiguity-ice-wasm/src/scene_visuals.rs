//! Ice PBR material builder, Gold safe-load 3D marker placement, and polar
//! open-lead sea-smoke fog updates for [`crate::IceView`].

use simbiguity_core::Simulation;
use simbiguity_ice::{gold_safe_load_kg, IceColumn, IcePack, LoadClass, GOLD_RECOMMENDED_A};
use simbiguity_locomotion::Animal;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::catalog_material::{catalog_material, Finish};
use simbiguity_render::{BonePalette, BonePaletteId, DensityVolume, Maps, Material, Medium, Scene};

use crate::geometry::{lake_ice_top_y, HALF_D, HALF_W};
use crate::props::{
    build_car_mesh, build_skinned_winter_walker, build_snowmobile_mesh, build_status_ring_mesh,
};
use crate::textures::IceTextures;

/// Green PBR/emissive colour for safe load indicators.
pub(crate) const SAFE_COLOR: [f32; 3] = [0.14, 0.80, 0.36];

/// Red PBR/emissive colour for unsafe load indicators.
pub(crate) const UNSAFE_COLOR: [f32; 3] = [0.90, 0.22, 0.18];

/// Builds and attaches the GPU-skinned winter walker, snowmobile, car, and
/// Gold safe-load status beacon ring nodes to `scene`.
#[cold]
#[inline(never)]
pub(crate) fn add_ice_load_nodes(
    scene: &mut Scene,
    walker_animal: &Animal,
    walker_palette: BonePaletteId,
) -> LoadNodes {
    let walker_meshes = build_skinned_winter_walker(walker_animal.body_plan());
    let walker_parka_mesh = scene.add_skinned_mesh(walker_meshes.parka.0, walker_meshes.parka.1);
    let walker_pants_mesh =
        scene.add_skinned_mesh(walker_meshes.pants_boots.0, walker_meshes.pants_boots.1);
    let walker_head_mesh =
        scene.add_skinned_mesh(walker_meshes.head_hat.0, walker_meshes.head_hat.1);
    let walker_ring_mesh = scene.add_mesh(build_status_ring_mesh(0.32, 0.56));
    let sled_mesh = scene.add_mesh(build_snowmobile_mesh());
    let sled_ring_mesh = scene.add_mesh(build_status_ring_mesh(0.88, 1.16));
    let car_mesh = scene.add_mesh(build_car_mesh());
    let car_ring_mesh = scene.add_mesh(build_status_ring_mesh(1.38, 1.68));

    let mut walker_parka_mat =
        catalog_material("cotton", Finish::Raw, 0.0, 0).with_sheen([0.28, 0.52, 0.68], 0.45);
    walker_parka_mat.color = [0.08, 0.36, 0.52];
    walker_parka_mat.roughness = 0.62;
    let mut walker_pants_mat = catalog_material("cotton", Finish::Raw, 0.0, 0);
    walker_pants_mat.color = [0.09, 0.10, 0.13];
    walker_pants_mat.roughness = 0.68;
    let mut walker_head_mat = catalog_material("wool", Finish::Raw, 0.0, 0);
    walker_head_mat.color = [0.62, 0.24, 0.14];
    walker_head_mat.roughness = 0.65;

    let walker = scene
        .add_skinned_node(
            walker_parka_mesh,
            Mat4::IDENTITY,
            walker_parka_mat,
            walker_palette,
        )
        .0;
    let walker_pants = scene
        .add_skinned_node(
            walker_pants_mesh,
            Mat4::IDENTITY,
            walker_pants_mat,
            walker_palette,
        )
        .0;
    let walker_head = scene
        .add_skinned_node(
            walker_head_mesh,
            Mat4::IDENTITY,
            walker_head_mat,
            walker_palette,
        )
        .0;
    let walker_ring = scene.nodes.len();
    scene.add_node(
        walker_ring_mesh,
        Mat4::IDENTITY,
        Material::emissive(SAFE_COLOR, 0.3, 4.5),
    );

    let sled = scene.nodes.len();
    let mut sled_mat = catalog_material("painted-metal", Finish::Polished, 0.0, 0);
    sled_mat.color = [0.16, 0.24, 0.34];
    sled_mat.roughness = 0.32;
    sled_mat.metallic = 0.25;
    scene.add_node(sled_mesh, Mat4::IDENTITY, sled_mat);
    let sled_ring = scene.nodes.len();
    scene.add_node(
        sled_ring_mesh,
        Mat4::IDENTITY,
        Material::emissive(SAFE_COLOR, 0.3, 4.5),
    );

    let car = scene.nodes.len();
    let mut car_mat = catalog_material("painted-metal", Finish::Polished, 0.0, 0);
    car_mat.color = [0.52, 0.14, 0.12];
    car_mat.roughness = 0.24;
    car_mat.metallic = 0.35;
    scene.add_node(car_mesh, Mat4::IDENTITY, car_mat);
    let car_ring = scene.nodes.len();
    scene.add_node(
        car_ring_mesh,
        Mat4::IDENTITY,
        Material::emissive(UNSAFE_COLOR, 0.3, 4.5),
    );

    LoadNodes {
        walker,
        walker_pants,
        walker_head,
        walker_ring,
        sled,
        sled_ring,
        car,
        car_ring,
    }
}

/// Scene node indices for the three Gold safe-load models and their beacon rings.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LoadNodes {
    pub walker: usize,
    pub walker_pants: usize,
    pub walker_head: usize,
    pub walker_ring: usize,
    pub sled: usize,
    pub sled_ring: usize,
    pub car: usize,
    pub car_ring: usize,
}

/// Builds the PBR ice material: glossy transmissive black ice (`IOR = 1.31`)
/// with Beer-Lambert blue attenuation when clear, transitioning smoothly to
/// frosted snow-ice / polar pack roughness as snow-ice accumulates.
#[cold]
#[inline(never)]
pub(crate) fn build_ice_material(
    textures: IceTextures,
    col: &IceColumn,
    is_polar: bool,
) -> Material {
    let s = col.state();
    let maps = Maps {
        albedo: Some(textures.ice_albedo),
        normal: Some(textures.ice_normal),
        normal_strength: 0.75,
        ..Maps::NONE
    };
    if is_polar {
        Material::textured(maps, 0.36, 0.0)
            .with_ior(1.31)
            .with_snow(0.32, 0.88, 0.42, false)
    } else {
        let total = s.total_ice_m();
        let si_frac = if total > 1e-4 {
            (s.snow_ice_m / total).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let roughness = (0.09 + 0.38 * si_frac).clamp(0.08, 0.55);
        let transmission = if total > 0.004 {
            (0.62 * (1.0 - si_frac * 0.85)).clamp(0.0, 0.72)
        } else {
            0.0
        };
        let mut mat = Material::textured(maps, roughness, 0.0)
            .with_ior(1.31)
            .with_attenuation([0.64, 0.86, 0.96], 0.95);
        if transmission > 0.05 {
            mat = mat.with_transmission(transmission);
        }
        mat
    }
}

#[inline(never)]
fn place_load_pair(
    scene: &mut Scene,
    body_idx: usize,
    ring_idx: usize,
    pos: Vec3,
    is_safe: bool,
    visible: bool,
) {
    let xform = if visible {
        Mat4::translation(pos)
    } else {
        Mat4::translation(Vec3::new(0.0, -30.0, 0.0))
    };
    let col = if is_safe { SAFE_COLOR } else { UNSAFE_COLOR };
    if let Some(n) = scene.nodes.get_mut(body_idx) {
        n.transform = xform;
    }
    if let Some(n) = scene.nodes.get_mut(ring_idx) {
        n.transform = xform;
        n.material.color = col;
    }
}

/// Updates the positions, GPU skinning palette of the walking hiker, and
/// green/red Gold safety beacon rings on the lake ice.
#[cold]
#[inline(never)]
pub(crate) fn update_safe_load_nodes(
    scene: &mut Scene,
    nodes: LoadNodes,
    col: &IceColumn,
    is_polar: bool,
    walker_animal: &Animal,
    walker_inv_bind: &[Mat4],
    walker_palette: BonePaletteId,
) {
    let s = col.state();
    let show_loads = !is_polar && s.total_ice_m() >= 0.015;
    let safe_kg = gold_safe_load_kg(s.black_ice_m, s.snow_ice_m, GOLD_RECOMMENDED_A);
    let y_ice = lake_ice_top_y(col) + (s.snow_depth_m * 0.45).min(0.18);

    let walker_ok = safe_kg >= LoadClass::Person.reference_mass_kg();
    let sled_ok = safe_kg >= LoadClass::Snowmobile.reference_mass_kg();
    let car_ok = safe_kg >= LoadClass::Car.reference_mass_kg();

    // Update GPU-skinned winter walker bone palette & stride position across the ice.
    let st = <Animal as Simulation>::state(walker_animal);
    let live_local = walker_animal.bone_local_transforms();
    scene.set_bone_palette(
        walker_palette,
        BonePalette::from_world_and_inv_bind(&live_local, walker_inv_bind),
    );
    let walk_x = -3.1 + (st.position.x % 1.4);
    let walker_ground = Vec3::new(walk_x, y_ice, 1.1);
    let walker_com_world = if show_loads {
        Mat4::translation(Vec3::new(walk_x, y_ice + st.position.y, 1.1))
    } else {
        Mat4::translation(Vec3::new(0.0, -30.0, 0.0))
    };
    let ring_xform = if show_loads {
        Mat4::translation(walker_ground)
    } else {
        Mat4::translation(Vec3::new(0.0, -30.0, 0.0))
    };
    let walker_ring_col = if walker_ok { SAFE_COLOR } else { UNSAFE_COLOR };
    for idx in [nodes.walker, nodes.walker_pants, nodes.walker_head] {
        if let Some(n) = scene.nodes.get_mut(idx) {
            n.transform = walker_com_world;
        }
    }
    if let Some(n) = scene.nodes.get_mut(nodes.walker_ring) {
        n.transform = ring_xform;
        n.material.color = walker_ring_col;
    }

    place_load_pair(
        scene,
        nodes.sled,
        nodes.sled_ring,
        Vec3::new(-0.2, y_ice, 0.6),
        sled_ok,
        show_loads,
    );
    place_load_pair(
        scene,
        nodes.car,
        nodes.car_ring,
        Vec3::new(2.7, y_ice, 0.8),
        car_ok,
        show_loads,
    );
}

/// Updates volumetric sea-smoke steam fog above open polar leads in cold air.
#[inline(never)]
pub(crate) fn update_lead_steam_medium(
    scene: &mut Scene,
    pack: &IcePack,
    air_temp_c: f64,
    is_polar: bool,
) {
    let open_frac = pack.state().open_water_fraction();
    if is_polar && open_frac > 0.02 && air_temp_c < -5.0 {
        let mut med = Medium::fog(0.08);
        med.density = 0.0;
        med.far = 28.0;
        let steam_strength = (open_frac * 2.1 * ((-air_temp_c) / 18.0)).clamp(0.25, 0.85);
        med.volumes.push(DensityVolume {
            min: Vec3::new(-HALF_W, -0.05, -HALF_D * 0.85),
            max: Vec3::new(-HALF_W * 0.15, 0.95, HALF_D * 0.85),
            density: steam_strength,
        });
        scene.medium = med;
    } else {
        scene.medium = Medium::default();
    }
}
