//! Three- and four-cascade spectral ocean layer, persistent foam & spray
//! helpers, and clipmap draw-command encoder.
//!
//! Displaces concentric [`Clipmap`](crate::clipmap::Clipmap) rings using
//! [`crate::Program::Ocean`] (`site/js/shaders/ocean.vert` + `water.frag`) and
//! either a half-float (`RGBA16F`) `4N × 2N` cascade atlas or a legacy
//! `3N × 2N` RGBA8 displacement/normal/foam atlas bound via
//! [`crate::commands::Command::BindHeightMap`].

#[cfg(feature = "outdoor")]
use simbiguity_math::Vec3;

#[cfg(feature = "outdoor")]
use crate::commands::{CommandBuffer, Uniform};
#[cfg(feature = "outdoor")]
use crate::scene::Scene;
use crate::scene::{Material, MeshId, TextureId};

pub use crate::ocean_foam::{f16_to_f32, f32_to_f16, OceanFoamField};
pub use crate::ocean_foam_tex::generate_foam_texture;
pub use crate::ocean_spray::{OceanSprayField, OceanSprayParticle};

/// High-resolution cascade, LEAN slope-variance, foam, and coastal shoaling
/// parameters for [`OceanLayer`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OceanDetail {
    /// Optional 4th fine capillary-gravity cascade patch length (metres; `0.0` = 3 cascades).
    pub cascade4_size: f32,
    /// `true` when [`OceanLayer::atlas_texture`] stores unquantized half-float
    /// (`RGBA16F`) displacements `(Dx, h, Dz, foam)` and slopes `(sx, sz, sx²+sz², jac)`.
    pub float_atlas: bool,
    /// `true` when `material.maps.albedo` carries a multi-channel tileable foam texture.
    pub has_foam_texture: bool,
    /// Active 10 m wind speed (m/s) driving Cox–Munk horizon roughness and foam streaks.
    pub wind_speed: f32,
    /// Dominant wind direction (radians in the XZ plane).
    pub wind_dir: f32,
    /// Elapsed simulation time (seconds) for subtle capillary shimmer and foam drift.
    pub sim_time: f32,
    /// Measured per-cascade mean squared slope `E[sx² + sz²]` transferred into
    /// GGX roughness as distant cascades attenuate toward the horizon.
    pub slope_variance: [f32; 4],
    /// Subsurface scattering intensity through backlit thin wave crests (`0..=2`).
    pub crest_sss: f32,
    /// Optional coastal seabed slope (`> 0` activates spatially varying beach/shoal depth).
    pub shore_slope: f32,
    /// World-space Z coordinate where the coastal shoaling bed meets the waterline (m).
    pub shore_z: f32,
}

impl Default for OceanDetail {
    fn default() -> Self {
        OceanDetail {
            cascade4_size: 0.0,
            float_atlas: false,
            has_foam_texture: false,
            wind_speed: 0.0,
            wind_dir: 0.0,
            sim_time: 0.0,
            slope_variance: [0.0; 4],
            crest_sss: 0.65,
            shore_slope: 0.0,
            shore_z: 0.0,
        }
    }
}

/// Three- or four-cascade spectral ocean surface drawn with
/// [`crate::Program::Ocean`] (`site/js/shaders/ocean.vert` + `water.frag`) over
/// concentric clipmap rings.
#[derive(Debug, Clone, PartialEq)]
pub struct OceanLayer {
    /// Concentric clipmap rings reaching from underfoot to the horizon.
    pub clipmap: crate::clipmap::Clipmap,
    /// Center solid grid mesh built by [`crate::clipmap::build_center_mesh`].
    pub center_mesh: MeshId,
    /// Hollow ring mesh with L-trims built by [`crate::clipmap::build_ring_mesh`].
    pub ring_mesh: MeshId,
    /// Water material (IOR 1.333, optional foam albedo texture, detail maps).
    pub material: Material,
    /// Uploaded `4N × 2N` half-float (or legacy `3N × 2N` RGBA8) cascade atlas.
    pub atlas_texture: TextureId,
    /// Patch side lengths (metres) for the first three cascades `[swell, mid, detail]`.
    pub cascade_sizes: [f32; 3],
    /// Per-cascade atlas resolution `N` (texels).
    pub atlas_res: u32,
    /// Maximum horizontal displacement range (m) encoded in legacy RGBA8 atlases.
    pub max_disp_xz: f32,
    /// Maximum vertical height range (m) encoded in legacy RGBA8 atlases (and crest scale).
    pub max_height: f32,
    /// Choppiness factor `λ`.
    pub choppiness: f32,
    /// Whitecap foam visibility multiplier.
    pub foam_strength: f32,
    /// Beer–Lambert water body albedo (linear RGB) computed from water depth.
    pub water_color: [f32; 3],
    /// Water depth in metres.
    pub depth: f32,
    /// Whether the ocean is currently drawn.
    pub visible: bool,
    /// High-resolution 4th cascade, half-float atlas, LEAN variance and shore parameters.
    pub detail: OceanDetail,
}

/// Pushes ocean uniforms, atlas binding, and concentric clipmap draw calls onto
/// `out`. Caller must already have bound [`crate::Program::Ocean`] and the
/// water material.
#[cfg(feature = "outdoor")]
#[inline]
fn pos_min(v: f32) -> f32 {
    if v > 1e-3 {
        v
    } else {
        1e-3
    }
}

#[cfg(feature = "outdoor")]
pub(crate) fn encode_ocean_draws(
    out: &mut CommandBuffer,
    scene: &Scene,
    origin: Vec3,
    ocean: &OceanLayer,
) {
    out.push_op1(28, ocean.atlas_texture.0);
    let d = &ocean.detail;
    let cascade_w = if d.cascade4_size > 0.0 {
        1.0 / pos_min(d.cascade4_size)
    } else {
        ocean.atlas_res.max(1) as f32
    };
    out.push_vec4(
        Uniform::OceanCascade,
        [
            1.0 / pos_min(ocean.cascade_sizes[0]),
            1.0 / pos_min(ocean.cascade_sizes[1]),
            1.0 / pos_min(ocean.cascade_sizes[2]),
            cascade_w,
        ],
    );
    out.push_vec4(
        Uniform::OceanScale,
        [
            pos_min(ocean.max_disp_xz),
            pos_min(ocean.max_height),
            ocean.choppiness,
            ocean.foam_strength,
        ],
    );
    out.push_vec4(
        Uniform::OceanWater,
        [
            ocean.water_color[0],
            ocean.water_color[1],
            ocean.water_color[2],
            ocean.depth,
        ],
    );

    let flags = u32::from(d.float_atlas)
        | (u32::from(d.has_foam_texture) << 1)
        | (u32::from(d.shore_slope > 0.0) << 2);
    let sv = d.slope_variance;
    if flags != 0 || d.wind_speed > 0.0 || (sv[0] + sv[1] + sv[2] + sv[3]) > 0.0 {
        out.push_vec4(Uniform::WeatherSurface, sv);
        out.push_vec4(
            Uniform::WeatherSnow,
            [d.shore_slope, d.shore_z, 0.0, d.crest_sss],
        );
        out.push_vec4(
            Uniform::WeatherAnim,
            [d.wind_speed, d.sim_time, d.wind_dir, flags as f32],
        );
    }

    let cfg = &ocean.clipmap.config;
    let half_n = (cfg.validated_grid_size() / 2) as f32;
    let levels = ocean.clipmap.levels.len() as f32;
    let center_count = scene
        .meshes
        .get(ocean.center_mesh.0 as usize)
        .map_or(0, |m| m.indices.len() as u32);
    let slices = ocean.clipmap.ring_slices;

    for lv in &ocean.clipmap.levels {
        let (wx, wz) = lv.world_origin();
        let rx = (wx - origin.x) as f32;
        let rz = (wz - origin.z) as f32;
        out.push_vec4(Uniform::TerrainRing, [rx, rz, lv.spacing as f32, half_n]);
        out.push_vec4(
            Uniform::TerrainAtlas,
            [origin.x as f32, origin.z as f32, levels, lv.level as f32],
        );
        if lv.level == 0 {
            out.push_op1(7, ocean.center_mesh.0);
            out.push_op2(8, center_count, 0);
        } else {
            out.push_op1(7, ocean.ring_mesh.0);
            out.push_op2(8, slices.outer_count, 0);
            let (trim_first, trim_count) = slices.trims[lv.trim_index()];
            if trim_count > 0 {
                out.push_op2(8, trim_count, trim_first);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::OrbitCamera;
    use crate::clipmap::{
        build_center_mesh, build_ring_mesh, Clipmap, ClipmapConfig, FlatHeightfield,
    };
    use crate::commands::{Command, CommandBuffer, Program, Uniform};
    use crate::frame::{encode_frame, FrameBuf};
    use crate::scene::{Scene, Texture};

    fn test_ocean_scene(visible: bool) -> Scene {
        let mut scene = Scene::new();
        let cfg = ClipmapConfig {
            grid_size: 16,
            levels: 3,
            base_spacing: 0.5,
            min_height: -10.0,
            max_height: 10.0,
        };
        let mut clipmap = Clipmap::new(cfg);
        clipmap.update(0.0, 0.0, &FlatHeightfield::default());
        let center_mesh = scene.add_mesh(build_center_mesh(cfg.validated_grid_size()));
        let (ring_m, _) = build_ring_mesh(cfg.validated_grid_size());
        let ring_mesh = scene.add_mesh(ring_m);
        let atlas_texture = scene.add_texture(Texture {
            width: 12,
            height: 8,
            pixels: alloc::vec![128u8; 12 * 8 * 4],
            srgb: false,
        });
        scene.ocean = Some(OceanLayer {
            clipmap,
            center_mesh,
            ring_mesh,
            material: Material::pbr([0.05, 0.2, 0.3], 0.15, 0.0),
            atlas_texture,
            cascade_sizes: [250.0, 67.0, 17.0],
            atlas_res: 4,
            max_disp_xz: 3.0,
            max_height: 2.5,
            choppiness: 1.1,
            foam_strength: 1.3,
            water_color: [0.02, 0.12, 0.22],
            depth: 50.0,
            visible,
            detail: OceanDetail::default(),
        });
        scene
    }

    /// Verifies `Uniform::COUNT == 122` and that `Program::Ocean` plus the
    /// three ocean uniforms roundtrip cleanly through the draw-command codec.
    #[test]
    fn ocean_uniform_count_and_program_roundtrip() {
        assert_eq!(Uniform::COUNT, 122);
        let mut buf = CommandBuffer::new();
        buf.push(&Command::SetProgram(Program::Ocean));
        buf.push(&Command::SetUniformVec4(
            Uniform::OceanCascade,
            [0.004, 0.015, 0.058, 64.0],
        ));
        buf.push(&Command::SetUniformVec4(
            Uniform::OceanScale,
            [3.0, 2.5, 1.1, 1.3],
        ));
        buf.push(&Command::SetUniformVec4(
            Uniform::OceanWater,
            [0.02, 0.12, 0.22, 50.0],
        ));
        let cmds = CommandBuffer::decode(buf.words()).expect("ocean commands decode cleanly");
        assert_eq!(cmds.len(), 4);
        assert_eq!(cmds[0], Command::SetProgram(Program::Ocean));
    }

    /// Verifies `encode_frame` emits `Program::Ocean`, the ocean uniforms, and
    /// one `TerrainRing` draw per clipmap level when `scene.ocean` is visible.
    #[cfg(feature = "outdoor")]
    #[test]
    fn encode_frame_emits_ocean_program_uniforms_and_clipmap_rings() {
        let scene = test_ocean_scene(true);
        let cam = OrbitCamera::default();
        let mut fbuf = FrameBuf::new();
        let mut cmds = CommandBuffer::new();
        encode_frame(&scene, &cam, 320, 200, &mut fbuf, &mut cmds);
        let decoded = CommandBuffer::decode(cmds.words()).expect("frame with ocean decodes");

        assert!(decoded.contains(&Command::SetProgram(Program::Ocean)));
        assert!(decoded
            .iter()
            .any(|c| matches!(c, Command::SetUniformVec4(Uniform::OceanCascade, _))));
        assert!(decoded
            .iter()
            .any(|c| matches!(c, Command::SetUniformVec4(Uniform::OceanScale, _))));
        assert!(decoded
            .iter()
            .any(|c| matches!(c, Command::SetUniformVec4(Uniform::OceanWater, v) if (v[3] - 50.0).abs() < 1e-4)));
        let ring_count = decoded
            .iter()
            .filter(|c| matches!(c, Command::SetUniformVec4(Uniform::TerrainRing, _)))
            .count();
        assert_eq!(ring_count, 3);
    }

    /// Verifies hiding an `OceanLayer` suppresses all `Program::Ocean` draws.
    #[test]
    fn hidden_ocean_layer_emits_no_ocean_program() {
        let scene = test_ocean_scene(false);
        let cam = OrbitCamera::default();
        let mut fbuf = FrameBuf::new();
        let mut cmds = CommandBuffer::new();
        encode_frame(&scene, &cam, 320, 200, &mut fbuf, &mut cmds);
        let decoded = CommandBuffer::decode(cmds.words()).expect("frame decodes");
        assert!(!decoded.contains(&Command::SetProgram(Program::Ocean)));
    }

    /// With `feature = "outdoor"` disabled, even a visible `OceanLayer` emits
    /// zero `Program::Ocean` draws.
    #[cfg(not(feature = "outdoor"))]
    #[test]
    fn outdoor_disabled_visible_ocean_layer_emits_no_ocean_program() {
        let scene = test_ocean_scene(true);
        let cam = OrbitCamera::default();
        let mut fbuf = FrameBuf::new();
        let mut cmds = CommandBuffer::new();
        encode_frame(&scene, &cam, 320, 200, &mut fbuf, &mut cmds);
        let decoded = CommandBuffer::decode(cmds.words()).expect("frame decodes");
        assert!(!decoded.contains(&Command::SetProgram(Program::Ocean)));
    }
}
