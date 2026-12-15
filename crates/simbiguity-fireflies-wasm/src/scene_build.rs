//! Scene-graph assembly helpers for the 3D Smoky Mountains firefly meadow.

use std::vec;
use std::vec::Vec;

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    GrassLayer, InstanceSet, Instances, LightSource, LodLevel, Look, Maps, Material, Medium,
    MeshId, NodeId, Scene, Shadow,
};
use simbiguity_rhythms::{LineOccluder, Swarm};
use simbiguity_sky::night::{NightSky, NIGHT_GLOW_LUX};

use crate::foliage::{
    build_conifer_canopy_hi, build_conifer_canopy_lo, build_conifer_trunk, build_grass_instances,
    build_grass_tuft_mesh, build_treeline_instances, pack_breeze_texels, BREEZE_GRID_H,
    BREEZE_GRID_W,
};
use crate::geometry::{build_orb_mesh, build_torch_stake_mesh};
use crate::glow::{
    bin_flashes, firelight, BIN_CENTERS, MAX_FIRELIGHTS, NUM_BRIGHTNESS_BINS, PEAK_EMISSIVE,
};
use crate::presets::{PresetConfig, FIELD_SIZE};
use crate::sky::{horizontal_to_dir, MOON_COLOR};
use crate::terrain::{
    build_stone_wall_mesh, build_stone_wall_texture, build_terrain_mesh, build_terrain_texture,
    meadow_height,
};

/// Warm amber torch colour for Ermentrout entrainment beacon.
pub const TORCH_COLOR: [f32; 3] = [1.0, 0.62, 0.16];

/// Half-extent of the terrain mesh, metres.
const TERRAIN_HALF_SPAN: f64 = 42.0;

/// Scene node and instance handles returned by [`assemble_meadow_scene`].
pub(crate) struct SceneHandles {
    pub(crate) scene: Scene,
    pub(crate) wall_node: NodeId,
    pub(crate) torch_stake_node: NodeId,
    pub(crate) wall_mesh: MeshId,
    pub(crate) firefly_bin_indices: [usize; NUM_BRIGHTNESS_BINS],
    pub(crate) star_bin_indices: [usize; 3],
    pub(crate) moon_instance_idx: usize,
    pub(crate) torch_flame_idx: usize,
}

/// Configures `Look::realistic()`, physical moonlight slot 0, mesopic vision,
/// HDR dual-filter bloom, and light Smoky Mountains night mist.
#[inline]
fn configure_look_and_lighting(scene: &mut Scene, night: &NightSky) {
    scene.clear = [0.0008, 0.0014, 0.0032, 1.0];

    let moon_dir = horizontal_to_dir(night.moon.apparent_altitude, night.moon.azimuth);
    scene.lights.push(LightSource::Sun {
        direction: moon_dir,
        lux: night.moonlight.lux.max(NIGHT_GLOW_LUX),
        color: MOON_COLOR,
    });

    // Apply Look::realistic() with physical mesopic night vision enabled.
    // Only slot 0 (moonlight) is present when applying, so only the moon gets a Shadow.
    scene.post.vision = true;
    Look::realistic().apply_to_scene(scene);
    scene.post.vision = true;
    scene.post.taa = false;
    scene.post.bloom = 0.14;
    scene.post.spread = 0.78;
    scene.post.camera = simbiguity_render::pipeline::CameraPost::off();
    scene.shadows = vec![Shadow {
        light: 0,
        size: 0.01,
    }];
    // Faint Smoky Mountains ground mist so bioluminescent flashes scatter softly.
    scene.medium = Medium::fog(0.003);
    scene.medium.far = 65.0;
}

/// Adds static terrain, AABB-matched dry-stone wall, and wooden torch stake nodes.
#[inline]
fn add_static_meadow_nodes(
    scene: &mut Scene,
    wall_occluder: &LineOccluder,
    cfg: &PresetConfig,
    stake_base: Vec3,
) -> (NodeId, MeshId, NodeId) {
    let terrain_tex = scene.add_texture(build_terrain_texture(TERRAIN_HALF_SPAN));
    let terrain_mesh = scene.add_mesh(build_terrain_mesh(TERRAIN_HALF_SPAN));
    let terrain_mat = Material::textured(
        Maps {
            albedo: Some(terrain_tex),
            ..Maps::NONE
        },
        0.92,
        0.0,
    );
    scene.add_node(terrain_mesh, Mat4::IDENTITY, terrain_mat);

    let wall_tex = scene.add_texture(build_stone_wall_texture());
    let wall_mesh = scene.add_mesh(build_stone_wall_mesh(wall_occluder));
    let wall_mat = Material::textured(
        Maps {
            albedo: Some(wall_tex),
            ..Maps::NONE
        },
        0.90,
        0.0,
    );
    let wall_node = scene.add_node(wall_mesh, Mat4::IDENTITY, wall_mat);
    scene.nodes[wall_node.0].visible = cfg.occluder_enabled;

    let stake_mesh = scene.add_mesh(build_torch_stake_mesh());
    let stake_mat = Material::textured(
        Maps {
            albedo: Some(wall_tex),
            ..Maps::NONE
        },
        0.88,
        0.0,
    );
    let torch_stake_node = scene.add_node(stake_mesh, Mat4::translation(stake_base), stake_mat);
    scene.nodes[torch_stake_node.0].visible = cfg.torch_enabled;

    (wall_node, wall_mesh, torch_stake_node)
}

/// Adds the perimeter conifer treeline (`InstanceSet` with LOD) and wind-bent `GrassLayer`.
#[inline]
fn add_foliage_layers(scene: &mut Scene, grass_tufts: usize, seed: u64) {
    let (trunk_instances, canopy_instances) = build_treeline_instances(FIELD_SIZE, seed);
    let trunk_mesh = scene.add_mesh(build_conifer_trunk());
    let canopy_hi = scene.add_mesh(build_conifer_canopy_hi());
    let canopy_lo = scene.add_mesh(build_conifer_canopy_lo());
    scene.add_instance_set(InstanceSet {
        mesh: trunk_mesh,
        material: Material::textured(Maps::NONE, 0.92, 0.0),
        transforms: trunk_instances,
        lods: Vec::new(),
        impostor: None,
    });
    scene.add_instance_set(InstanceSet {
        mesh: canopy_hi,
        material: Material::textured(Maps::NONE, 0.84, 0.0),
        transforms: canopy_instances,
        lods: vec![LodLevel {
            mesh: canopy_lo,
            below_pixels: 48.0,
        }],
        impostor: None,
    });

    let grass_mesh = scene.add_mesh(build_grass_tuft_mesh());
    let grass_transforms = build_grass_instances(grass_tufts, FIELD_SIZE, seed);
    let mut bend_texels = Vec::new();
    pack_breeze_texels(0.0, BREEZE_GRID_W, BREEZE_GRID_H, &mut bend_texels);
    let half = 0.5 * FIELD_SIZE;
    scene.grass = Some(GrassLayer {
        mesh: grass_mesh,
        material: Material::textured(Maps::NONE, 0.65, 0.0).with_transmission_diffuse(0.28),
        origin_xz: [-half, -half],
        span_xz: [FIELD_SIZE, FIELD_SIZE],
        max_bend: 0.32,
        grid_width: BREEZE_GRID_W,
        grid_height: BREEZE_GRID_H,
        bend_texels,
        transforms: grass_transforms,
    });
}

/// Adds the 8 firefly brightness bins, 3 star tiers, moon disk, and torch flame `Instances`.
#[inline]
fn add_emissive_instances(
    scene: &mut Scene,
    firefly_color: [f32; 3],
) -> ([usize; NUM_BRIGHTNESS_BINS], [usize; 3], usize, usize) {
    let orb_mesh = scene.add_mesh(build_orb_mesh(5, 8));

    let mut firefly_bin_indices = [0usize; NUM_BRIGHTNESS_BINS];
    for (k, slot) in firefly_bin_indices.iter_mut().enumerate() {
        let emissive = BIN_CENTERS[k] * PEAK_EMISSIVE;
        let mat = if k == 0 {
            Material::unlit([0.04, 0.05, 0.03])
        } else {
            Material::unlit(firefly_color).with_emissive(emissive)
        };
        let scale = if k == 0 {
            0.018
        } else {
            0.044 + 0.008 * (k as f64)
        };
        *slot = scene.instances.len();
        scene.instances.push(Instances {
            mesh: orb_mesh,
            material: mat,
            scale,
            offsets: Vec::new(),
        });
    }

    let star_configs: [([f32; 3], f32, f64); 3] = [
        ([0.92, 0.96, 1.0], 2.4, 0.34),
        ([0.82, 0.88, 1.0], 1.15, 0.24),
        ([0.74, 0.82, 0.96], 0.55, 0.17),
    ];
    let mut star_bin_indices = [0usize; 3];
    for (i, (col, em, sc)) in star_configs.into_iter().enumerate() {
        star_bin_indices[i] = scene.instances.len();
        scene.instances.push(Instances {
            mesh: orb_mesh,
            material: Material::unlit(col).with_emissive(em),
            scale: sc,
            offsets: Vec::new(),
        });
    }

    let moon_instance_idx = scene.instances.len();
    scene.instances.push(Instances {
        mesh: orb_mesh,
        material: Material::unlit(MOON_COLOR).with_emissive(8.0),
        scale: 1.9,
        offsets: Vec::new(),
    });

    let torch_flame_idx = scene.instances.len();
    scene.instances.push(Instances {
        mesh: orb_mesh,
        material: Material::unlit(TORCH_COLOR).with_emissive(16.0),
        scale: 0.11,
        offsets: Vec::new(),
    });

    (
        firefly_bin_indices,
        star_bin_indices,
        moon_instance_idx,
        torch_flame_idx,
    )
}

/// Builds the complete 3D firefly meadow `Scene` and returns all dynamic handles.
#[inline]
pub(crate) fn assemble_meadow_scene(
    night: &NightSky,
    wall_occluder: &LineOccluder,
    cfg: &PresetConfig,
    stake_base: Vec3,
    grass_tufts: usize,
    firefly_color: [f32; 3],
) -> SceneHandles {
    let mut scene = Scene::new();
    configure_look_and_lighting(&mut scene, night);
    let (wall_node, wall_mesh, torch_stake_node) =
        add_static_meadow_nodes(&mut scene, wall_occluder, cfg, stake_base);
    add_foliage_layers(&mut scene, grass_tufts, cfg.seed);
    let (firefly_bin_indices, star_bin_indices, moon_instance_idx, torch_flame_idx) =
        add_emissive_instances(&mut scene, firefly_color);

    SceneHandles {
        scene,
        wall_node,
        torch_stake_node,
        wall_mesh,
        firefly_bin_indices,
        star_bin_indices,
        moon_instance_idx,
        torch_flame_idx,
    }
}

/// Synchronises the 8 firefly brightness bins, up to 7 cluster firelights,
/// torch flame, and gentle breeze bend texels from `swarm` onto `scene`.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_swarm_to_scene(
    scene: &mut Scene,
    swarm: &Swarm,
    firefly_bin_indices: [usize; NUM_BRIGHTNESS_BINS],
    firefly_color: [f32; 3],
    torch_flame_idx: usize,
    torch_pos: Vec3,
    torch_enabled: bool,
    manual_torch_glow: f64,
    time_s: f64,
) {
    let bins = bin_flashes(swarm);
    for (bin_idx, bin_positions) in bins.into_iter().enumerate() {
        let inst = &mut scene.instances[firefly_bin_indices[bin_idx]];
        inst.offsets.clear();
        inst.offsets.extend(
            bin_positions
                .into_iter()
                .map(|p| Vec3::new(p.x, p.y + meadow_height(p.x, p.z), p.z)),
        );
    }

    // Slot 0 = moonlight; slots 1..=7 = firefly cluster point lights (<= 7).
    scene.lights.truncate(1);
    let mut cluster_lights = firelight(swarm, FIELD_SIZE, firefly_color);

    let led_flash = swarm
        .leds()
        .first()
        .filter(|l| l.enabled)
        .map_or(0.0, |l| l.flash_intensity);
    let torch_intensity = led_flash.max(manual_torch_glow);
    let torch_inst = &mut scene.instances[torch_flame_idx];
    torch_inst.offsets.clear();
    if torch_enabled || manual_torch_glow > 0.02 {
        let em = (1.5 + 22.0 * torch_intensity) as f32;
        torch_inst.material = Material::unlit(TORCH_COLOR).with_emissive(em);
        torch_inst.offsets.push(torch_pos);
        if torch_intensity > 0.05 {
            if cluster_lights.len() >= MAX_FIRELIGHTS {
                cluster_lights.pop();
            }
            cluster_lights.push(LightSource::sphere(
                torch_pos,
                0.04,
                8.0 * torch_intensity,
                16.0,
                TORCH_COLOR,
            ));
        }
    }
    scene.lights.extend(cluster_lights);

    if let Some(grass) = scene.grass.as_mut() {
        pack_breeze_texels(
            time_s,
            grass.grid_width,
            grass.grid_height,
            &mut grass.bend_texels,
        );
    }
}
