//! Three-cascade spectral ocean layer and clipmap draw-command encoder.
//!
//! Displaces concentric [`Clipmap`](crate::clipmap::Clipmap) rings using
//! [`crate::Program::Ocean`] (`site/js/shaders/ocean.vert` + `pbr.frag`) and a packed
//! `3N × 2N` RGBA8 displacement/normal/foam atlas bound to
//! [`Command::BindHeightMap`].

#[cfg(feature = "outdoor")]
use simbiguity_math::Vec3;

#[cfg(feature = "outdoor")]
use crate::commands::{Command, CommandBuffer, Uniform};
#[cfg(feature = "outdoor")]
use crate::scene::Scene;
use crate::scene::{Material, MeshId, TextureId};

/// Three-cascade spectral ocean surface drawn with [`crate::Program::Ocean`]
/// (`site/js/shaders/ocean.vert` + `pbr.frag`) over concentric clipmap rings.
#[derive(Debug, Clone, PartialEq)]
pub struct OceanLayer {
    /// Concentric clipmap rings reaching from underfoot to the horizon.
    pub clipmap: crate::clipmap::Clipmap,
    /// Center solid grid mesh built by [`crate::clipmap::build_center_mesh`].
    pub center_mesh: MeshId,
    /// Hollow ring mesh with L-trims built by [`crate::clipmap::build_ring_mesh`].
    pub ring_mesh: MeshId,
    /// Water PBR material (IOR 1.333, roughness map, detail normal map).
    pub material: Material,
    /// Uploaded `3N × 2N` RGBA8 displacement + normal + foam cascade atlas.
    pub atlas_texture: TextureId,
    /// Patch side lengths (metres) for the three cascades `[swell, mid, detail]`.
    pub cascade_sizes: [f32; 3],
    /// Per-cascade atlas resolution `N` (texels).
    pub atlas_res: u32,
    /// Maximum horizontal displacement range (m) encoded in the atlas.
    pub max_disp_xz: f32,
    /// Maximum vertical height range (m) encoded in the atlas.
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
}

/// Pushes ocean uniforms, atlas binding, and concentric clipmap draw calls onto
/// `out`. Caller must already have bound [`crate::Program::Ocean`] and the
/// water PBR material.
#[cfg(feature = "outdoor")]
pub(crate) fn encode_ocean_draws(
    out: &mut CommandBuffer,
    scene: &Scene,
    origin: Vec3,
    ocean: &OceanLayer,
) {
    out.push(&Command::BindHeightMap(ocean.atlas_texture.0));
    out.push(&Command::SetUniformVec4(
        Uniform::OceanCascade,
        [
            1.0 / ocean.cascade_sizes[0].max(1e-3),
            1.0 / ocean.cascade_sizes[1].max(1e-3),
            1.0 / ocean.cascade_sizes[2].max(1e-3),
            ocean.atlas_res.max(1) as f32,
        ],
    ));
    out.push(&Command::SetUniformVec4(
        Uniform::OceanScale,
        [
            ocean.max_disp_xz.max(1e-3),
            ocean.max_height.max(1e-3),
            ocean.choppiness,
            ocean.foam_strength,
        ],
    ));
    out.push(&Command::SetUniformVec4(
        Uniform::OceanWater,
        [
            ocean.water_color[0],
            ocean.water_color[1],
            ocean.water_color[2],
            ocean.depth,
        ],
    ));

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
        out.push(&Command::SetUniformVec4(
            Uniform::TerrainRing,
            [rx, rz, lv.spacing as f32, half_n],
        ));
        out.push(&Command::SetUniformVec4(
            Uniform::TerrainAtlas,
            [origin.x as f32, origin.z as f32, levels, lv.level as f32],
        ));
        if lv.level == 0 {
            out.push(&Command::BindMesh(ocean.center_mesh.0));
            out.push(&Command::DrawIndexed {
                count: center_count,
                first: 0,
            });
        } else {
            out.push(&Command::BindMesh(ocean.ring_mesh.0));
            out.push(&Command::DrawIndexed {
                count: slices.outer_count,
                first: 0,
            });
            let (trim_first, trim_count) = slices.trims[lv.trim_index()];
            if trim_count > 0 {
                out.push(&Command::DrawIndexed {
                    count: trim_count,
                    first: trim_first,
                });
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
        });
        scene
    }

    /// Verifies `Uniform::COUNT == 102` and that `Program::Ocean` plus the
    /// three ocean uniforms roundtrip cleanly through the draw-command codec.
    #[test]
    fn ocean_uniform_count_and_program_roundtrip() {
        assert_eq!(Uniform::COUNT, 102);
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
