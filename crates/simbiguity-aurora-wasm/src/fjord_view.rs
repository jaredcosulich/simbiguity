//! Scene assembly and per-frame visual synchronization for the 3D nocturnal
//! arctic fjord & HDR spectral aurora curtain presets.

use std::vec::Vec;

use simbiguity_aurora::AuroraCurtainSim;
use simbiguity_core::Simulation;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    Instances, Maps, Material, Mesh, MeshId, NodeId, Scene, Texture, TextureId,
};

use crate::curtain_mesh::{rebuild_curtain_mesh_into, CurtainPlacement};
use crate::curtain_texture::{
    bake_curtain_texture, CurtainBakeCache, CURTAIN_TEX_H, CURTAIN_TEX_W,
};
use crate::dipole_mesh::build_uv_sphere;
use crate::fjord::{
    bake_fjord_terrain_texture, build_fjord_terrain_mesh, build_starfield_positions,
};
use crate::presets::{apply_fjord_lighting, preset_curtain_placements, PresetKind};
use crate::spectral::SpectralPrimaries;
use crate::water::{
    bake_water_normal_map, bake_water_reflection_texture, build_fjord_water_mesh, WaterBakeScratch,
    WATER_TEX_SIZE,
};

/// Fingerprint of the inputs that trigger a water-reflection texture re-bake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WaterBakeKey {
    eye_bits: [u64; 3],
    tint_bits: [u32; 3],
    kp_bits: u64,
    e0_bits: u64,
}

impl WaterBakeKey {
    fn eye_bits(eye: Vec3) -> [u64; 3] {
        [eye.x.to_bits(), eye.y.to_bits(), eye.z.to_bits()]
    }

    fn new(eye: Vec3, tint: [f32; 3], kp: f64, e0: f64) -> Self {
        Self {
            eye_bits: Self::eye_bits(eye),
            tint_bits: [tint[0].to_bits(), tint[1].to_bits(), tint[2].to_bits()],
            kp_bits: kp.to_bits(),
            e0_bits: e0.to_bits(),
        }
    }
}

/// Dirty flags reported by [`refresh_fjord_visuals`] so `AuroraView` bumps
/// versions only on meshes and textures that actually changed.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct FjordRefreshDirty {
    pub curtain_meshes: bool,
    pub curtain_tex: bool,
    pub water_tex: bool,
}

/// Dynamic scene handles owned by a fjord preset.
#[derive(Default)]
pub(crate) struct FjordHandles {
    pub curtain_meshes: Vec<(MeshId, CurtainPlacement)>,
    pub curtain_nodes: Vec<NodeId>,
    pub curtain_tex: Option<TextureId>,
    pub water_tex: Option<TextureId>,
    pub base_pos_scratch: Vec<f64>,
    pub curtain_cache: CurtainBakeCache,
    pub water_scratch: WaterBakeScratch,
    pub last_water_key: Option<WaterBakeKey>,
}

/// Allocates an RGBA8 sRGB texture filled with `fill` bytes.
#[inline(never)]
pub(crate) fn solid_srgb_texture(width: u32, height: u32, fill: u8) -> Texture {
    Texture {
        width,
        height,
        pixels: std::vec![fill; (width * height * 4) as usize],
        srgb: true,
    }
}

/// Builds an albedo-mapped PBR material with roughness `roughness` and zero metallic.
#[inline(never)]
pub(crate) fn albedo_material(albedo: TextureId, roughness: f32) -> Material {
    Material::textured(
        Maps {
            albedo: Some(albedo),
            ..Maps::NONE
        },
        roughness,
        0.0,
    )
}

/// Populates `scene` with snowy fjord terrain, icy reflective water, nocturnal
/// starfield, and translucent HDR spectral aurora curtains.
pub(crate) fn build_fjord_scene(
    scene: &mut Scene,
    kind: PresetKind,
    sim: &AuroraCurtainSim,
    primaries: &SpectralPrimaries,
) -> FjordHandles {
    // 1. Snow-capped nocturnal arctic fjord mountains.
    let terrain_tex = scene.add_texture(bake_fjord_terrain_texture(primaries));
    let terrain_mesh = scene.add_mesh(build_fjord_terrain_mesh());
    let mut terrain_mat = albedo_material(terrain_tex, 0.84);
    terrain_mat.snow = [0.55, 0.85, 0.03, 0.0];
    scene.add_node(terrain_mesh, Mat4::IDENTITY, terrain_mat);

    // 2. Calm icy fjord water with ripple normal map + live Fresnel aurora reflection.
    let water_tex = scene.add_texture(solid_srgb_texture(WATER_TEX_SIZE, WATER_TEX_SIZE, 12));
    let water_norm = scene.add_texture(bake_water_normal_map());
    let water_mesh = scene.add_mesh(build_fjord_water_mesh());
    let mut water_maps = Maps {
        albedo: Some(water_tex),
        normal: Some(water_norm),
        ..Maps::NONE
    };
    water_maps.uv_scale = [1.0, 1.0];
    water_maps.normal_strength = 0.32;
    let mut water_mat = Material::textured(water_maps, 0.045, 0.0);
    water_mat.clearcoat = 0.95;
    water_mat.clearcoat_roughness = 0.025;
    water_mat.emissive = 2.85;
    scene.add_node(water_mesh, Mat4::IDENTITY, water_mat);

    // 3. Starry arctic night sky dome (additive instanced stars).
    add_fjord_starfield(scene);

    // 4. Layered translucent HDR spectral aurora curtains overhead.
    let curtain_tex = scene.add_texture(solid_srgb_texture(CURTAIN_TEX_W, CURTAIN_TEX_H, 0));

    let mut curtain_meshes = Vec::new();
    let mut curtain_nodes = Vec::new();
    for (idx, &placement) in preset_curtain_placements(kind).iter().enumerate() {
        let mesh = scene.add_mesh(Mesh::default());
        scene.dynamic_meshes.push(mesh);
        let mut mat = albedo_material(curtain_tex, 0.95);
        mat.alpha = if idx == 0 { 0.24 } else { 0.18 };
        mat.emissive = if idx == 0 { 26.0 } else { 19.0 };
        let node = scene.add_node(mesh, Mat4::IDENTITY, mat);
        curtain_meshes.push((mesh, placement));
        curtain_nodes.push(node);
    }

    let n_rays = sim.state().rays.len();
    FjordHandles {
        curtain_meshes,
        curtain_nodes,
        curtain_tex: Some(curtain_tex),
        water_tex: Some(water_tex),
        base_pos_scratch: Vec::with_capacity(n_rays * 3),
        curtain_cache: CurtainBakeCache::default(),
        water_scratch: WaterBakeScratch::with_capacity(n_rays),
        last_water_key: None,
    }
}

/// Appends an emissive glow `Instances` batch to `scene` and returns its index.
#[inline(never)]
pub(crate) fn add_glow_instances(
    scene: &mut Scene,
    mesh: MeshId,
    rgb: [f32; 3],
    emissive: f32,
    scale: f64,
    offsets: Vec<Vec3>,
) -> usize {
    let mut mat = Material::glow(rgb, emissive);
    mat.emissive = emissive;
    let idx = scene.instances.len();
    scene.instances.push(Instances {
        mesh,
        material: mat,
        scale,
        offsets,
    });
    idx
}

fn add_fjord_starfield(scene: &mut Scene) {
    let star_mesh = scene.add_mesh(build_uv_sphere(1.0, 6, 4));
    add_glow_instances(
        scene,
        star_mesh,
        [0.85, 0.92, 1.0],
        2.8,
        0.32,
        build_starfield_positions(0x57A8_F1E1, 360, 195.0),
    );
    add_glow_instances(
        scene,
        star_mesh,
        [1.0, 0.96, 0.88],
        5.5,
        0.48,
        build_starfield_positions(0x57A8_B817, 65, 190.0),
    );
}

/// Re-bakes curtain meshes in place, updates the spectral emission texture,
/// conditionally re-bakes the water reflection texture only when `eye` or the
/// curtain tint/emission parameters changed, and refreshes fjord lighting.
pub(crate) fn refresh_fjord_visuals(
    scene: &mut Scene,
    handles: &mut FjordHandles,
    sim: &AuroraCurtainSim,
    primaries: &SpectralPrimaries,
    eye: Vec3,
) -> FjordRefreshDirty {
    let mut dirty = FjordRefreshDirty::default();
    let mut aurora_tint = [0.22_f32, 0.96, 0.34];
    if let Some(tex_id) = handles.curtain_tex {
        if let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) {
            aurora_tint = bake_curtain_texture(tex, sim, primaries, &mut handles.curtain_cache);
            dirty.curtain_tex = true;
        }
    }
    for &(mesh_id, placement) in &handles.curtain_meshes {
        if let Some(slot) = scene.meshes.get_mut(mesh_id.0 as usize) {
            rebuild_curtain_mesh_into(slot, sim, placement, &mut handles.base_pos_scratch);
            dirty.curtain_meshes = true;
        }
    }
    let state = sim.state();
    let kp = state.kp_index;
    let e0 = state.electron_energy_kev;
    let pulse = state.substorm_pulse;
    let base_emissive = (16.0 + 2.8 * kp + 9.0 * pulse).min(46.0) as f32;
    for (idx, &node_id) in handles.curtain_nodes.iter().enumerate() {
        if let Some(node) = scene.nodes.get_mut(node_id.0) {
            node.material.emissive = if idx == 0 {
                base_emissive
            } else {
                base_emissive * 0.72
            };
        }
    }
    let key = WaterBakeKey::new(eye, aurora_tint, kp, e0);
    if handles.last_water_key != Some(key) {
        if let Some(tex_id) = handles.water_tex {
            if let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) {
                bake_water_reflection_texture(tex, sim, primaries, eye, &mut handles.water_scratch);
                handles.last_water_key = Some(key);
                dirty.water_tex = true;
            }
        }
    }
    apply_fjord_lighting(scene, aurora_tint, kp, pulse);
    dirty
}

/// Re-bakes only the view-dependent Fresnel water reflection texture when
/// `eye` has moved since the last bake. Returns `true` iff the texture changed.
pub(crate) fn refresh_fjord_water(
    scene: &mut Scene,
    handles: &mut FjordHandles,
    sim: &AuroraCurtainSim,
    primaries: &SpectralPrimaries,
    eye: Vec3,
) -> bool {
    let Some(tex_id) = handles.water_tex else {
        return false;
    };
    let eye_bits = WaterBakeKey::eye_bits(eye);
    if let Some(prev) = handles.last_water_key {
        if prev.eye_bits == eye_bits {
            return false;
        }
    }
    if let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) {
        bake_water_reflection_texture(tex, sim, primaries, eye, &mut handles.water_scratch);
        let state = sim.state();
        let tint_bits = handles.last_water_key.map_or([0; 3], |prev| prev.tint_bits);
        handles.last_water_key = Some(WaterBakeKey {
            eye_bits,
            tint_bits,
            kp_bits: state.kp_index.to_bits(),
            e0_bits: state.electron_energy_kev.to_bits(),
        });
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use simbiguity_aurora::{AuroraConfig, AuroraCurtainSim, AuroraInput};
    use simbiguity_core::{Seconds, Simulation};

    use super::*;

    fn test_fjord() -> (Scene, FjordHandles, AuroraCurtainSim, SpectralPrimaries) {
        let mut sim = AuroraCurtainSim::new(AuroraConfig {
            ray_count: 32,
            kp_index: 3.0,
            electron_energy_kev: 2.5,
            shear_rate: 1.2,
            span: 112.0,
            seed: 17,
        })
        .expect("valid aurora config");
        sim.step(Seconds(0.2));
        let mut scene = Scene::new();
        let primaries = SpectralPrimaries::compute();
        let handles = build_fjord_scene(&mut scene, PresetKind::Quiet, &sim, &primaries);
        (scene, handles, sim, primaries)
    }

    /// `refresh_fjord_visuals` marks water dirty on the first bake and on
    /// parameter changes, but skips water re-baking on warm steps with fixed eye.
    #[test]
    fn refresh_fjord_visuals_skips_water_rebake_when_eye_and_params_unchanged() {
        let (mut scene, mut handles, mut sim, primaries) = test_fjord();
        let eye = Vec3::new(0.0, 12.0, 38.0);

        let first = refresh_fjord_visuals(&mut scene, &mut handles, &sim, &primaries, eye);
        assert!(first.curtain_meshes && first.curtain_tex && first.water_tex);

        sim.step(Seconds(0.16));
        let second = refresh_fjord_visuals(&mut scene, &mut handles, &sim, &primaries, eye);
        assert!(second.curtain_meshes && second.curtain_tex && !second.water_tex);

        sim.apply(AuroraInput::SetKp(7.5));
        let changed = refresh_fjord_visuals(&mut scene, &mut handles, &sim, &primaries, eye);
        assert!(changed.curtain_meshes && changed.curtain_tex && changed.water_tex);
    }

    /// `refresh_fjord_water` skips no-op camera calls with the same eye and
    /// re-bakes only when `eye` actually moves.
    #[test]
    fn refresh_fjord_water_rebakes_only_on_eye_motion() {
        let (mut scene, mut handles, sim, primaries) = test_fjord();
        let eye1 = Vec3::new(0.0, 12.0, 38.0);
        let eye2 = Vec3::new(15.0, 14.0, 32.0);

        let _ = refresh_fjord_visuals(&mut scene, &mut handles, &sim, &primaries, eye1);
        assert!(!refresh_fjord_water(
            &mut scene,
            &mut handles,
            &sim,
            &primaries,
            eye1
        ));
        assert!(refresh_fjord_water(
            &mut scene,
            &mut handles,
            &sim,
            &primaries,
            eye2
        ));
        assert!(!refresh_fjord_water(
            &mut scene,
            &mut handles,
            &sim,
            &primaries,
            eye2
        ));
    }
}
