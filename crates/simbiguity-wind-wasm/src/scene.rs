//! 3D PBR landscape wind showcase composing `simbiguity-wind`,
//! `simbiguity-plants::GrassField`, and `simbiguity-render`.

use core::cell::Cell;
use std::string::String;
use std::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::{Mat4, Vec2, Vec3};
use simbiguity_plants::{GrassBlade, GrassConfig, GrassField};
use simbiguity_render::{
    attach_layered_ground, encode_frame, ClipmapConfig, CommandBuffer, FrameBuf, Look, Material,
    MeshId, OrbitCamera, Scene, TextureId,
};
use simbiguity_wind::{WindError, WindField};

use crate::cache::{bake_terrain_texture_cached, WindSampleCache};
use crate::environment::{
    apply_wind_sky, attach_forest_stand, build_grass_layer, WindGroundHeightfield,
};
use crate::geometry::{
    build_grass_tuft_mesh, create_terrain_texture, pack_wind_field_rgba8, WIND_TEX_SIZE,
};
use crate::presets::{
    build_preset_terrain, build_wind_field, preset_camera, PresetTerrain, SceneKind,
    METRES_PER_UNIT, WORLD_SPAN_M,
};
use crate::readouts::format_readouts;
use crate::streamlines::{build_streamline_meshes, create_streamline_mesh};

/// Fixed substep (seconds) for stepping frozen turbulence and meadow grass.
pub const SUBSTEP_S: f64 = 1.0 / 30.0;

/// Running 3D wind field showcase scene.
pub struct WindView {
    /// Active scenario preset.
    pub kind: SceneKind,
    /// Core 3D mass-consistent + Kaimal turbulence wind simulation.
    pub wind_field: WindField,
    /// Configured open-terrain (or forest-zone) roughness length `z₀` (m).
    pub roughness_m: f64,
    /// Terrain heightfield and land-cover layout for the active preset.
    pub(crate) terrain: PresetTerrain,
    /// Meadow grass oscillator grid driven directly by `WindField::wind_at_cached`.
    pub(crate) grass_field: GrassField,
    grass_blades: Vec<GrassBlade>,
    pub(crate) sample_cache: WindSampleCache,
    /// The 3D PBR scene.
    pub scene: Scene,
    /// Orbitable camera.
    pub camera: OrbitCamera,
    pub(crate) terrain_tex: TextureId,
    pub(crate) stream_ambient_mesh: MeshId,
    pub(crate) stream_fast_mesh: MeshId,
    mesh_version: u32,
    buf: FrameBuf,
    out: CommandBuffer,
    text: String,
    packed_field: Vec<u8>,
}

impl WindView {
    /// Constructs one of the four showcase presets and warms the meadow grass
    /// and streamlines to an immediate readable state.
    pub fn new(kind: SceneKind) -> Result<Self, WindError> {
        let speed = kind.default_speed_m_s();
        let from_deg = kind.default_from_deg();
        let roughness_m = kind.default_roughness_m();
        let terrain = build_preset_terrain(kind, roughness_m);
        let wind_field = build_wind_field(kind, &terrain, speed, from_deg)?;

        let render_span = WORLD_SPAN_M / METRES_PER_UNIT;
        let half_r = render_span * 0.5;
        let grass_cfg = GrassConfig {
            cols: 20,
            rows: 20,
            origin_xz: Vec2::new(-half_r + 2.0, -half_r + 2.0),
            span_xz: Vec2::new(render_span - 4.0, render_span - 4.0),
            blade_frequency_hz: 2.2,
            damping_ratio: 0.36,
            drag_sensitivity: 0.016,
        };
        let grass_field = GrassField::new(grass_cfg).map_err(|_| WindError::InvalidDimensions {
            reason: "failed to construct meadow grass field",
        })?;
        let grass_blades = grass_field.generate_blades(2, kind.seed(), [0.22, 0.48, 0.14], &[]);

        let mut scene = Scene::new();
        Look::realistic().apply_to_scene(&mut scene);
        apply_wind_sky(&mut scene, kind);

        // Register 4x2 terrain material atlas on texture IDs 0, 1, 2 first.
        let clip_cfg = ClipmapConfig {
            grid_size: 32,
            levels: 5,
            base_spacing: 1.0,
            min_height: -4.0,
            max_height: 28.0,
        };
        attach_layered_ground(&mut scene, clip_cfg, 520.0, 0.35, 64, 128, 705);
        {
            let hf = WindGroundHeightfield {
                wind_field: &wind_field,
                terrain: &terrain,
                kind,
            };
            if let Some(t) = scene.terrain.as_mut() {
                t.clipmap.update_layered(0.0, 0.0, &hf);
            }
        }

        let terrain_tex = create_terrain_texture(&mut scene);
        let grass_mesh = scene.add_mesh(build_grass_tuft_mesh());
        let mut amb_mesh = create_streamline_mesh();
        let mut fast_mesh = create_streamline_mesh();
        build_streamline_meshes(&wind_field, 0.0, &mut amb_mesh, &mut fast_mesh);
        let stream_ambient_mesh = scene.add_mesh(amb_mesh);
        let stream_fast_mesh = scene.add_mesh(fast_mesh);
        scene.dynamic_meshes.push(stream_ambient_mesh);
        scene.dynamic_meshes.push(stream_fast_mesh);

        // 3D wind streamline ribbons: sky-cyan ambient, warm amber-gold crest/gust streaks.
        let ambient_ribbon_mat = Material::unlit([0.48, 0.88, 1.0]).with_emissive(1.25);
        let fast_ribbon_mat = Material::unlit([1.0, 0.78, 0.24]).with_emissive(1.65);
        scene.add_node(stream_ambient_mesh, Mat4::IDENTITY, ambient_ribbon_mat);
        scene.add_node(stream_fast_mesh, Mat4::IDENTITY, fast_ribbon_mat);

        // Optional forest canopy stand (ForestEdge preset).
        attach_forest_stand(&mut scene, &terrain);

        // GPU instanced meadow grass driven by WindField::wind_at_cached via GrassField::step_with.
        let cfg = grass_field.config();
        scene.grass = Some(build_grass_layer(
            grass_mesh,
            &grass_field,
            &grass_blades,
            &wind_field,
            &terrain,
        ));

        let sample_cache = WindSampleCache::new(&wind_field, &terrain, cfg);
        let camera = preset_camera(kind);
        let mut view = Self {
            kind,
            wind_field,
            roughness_m,
            terrain,
            grass_field,
            grass_blades,
            sample_cache,
            scene,
            camera,
            terrain_tex,
            stream_ambient_mesh,
            stream_fast_mesh,
            mesh_version: 1,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::with_capacity(1024),
            packed_field: Vec::new(),
        };

        // Warm up 0.6 s so meadow grass starts leaning naturally into the wind.
        view.advance(0.6);
        Ok(view)
    }

    /// Advances frozen turbulence, meadow grass oscillators, gust-patch texture,
    /// and animated streamlines by `seconds`.
    pub fn advance(&mut self, seconds: f64) {
        if !seconds.is_finite() || seconds <= 0.0 {
            return;
        }
        let mut rem = seconds.min(10.0);
        while rem > 1e-6 {
            let dt = rem.min(SUBSTEP_S);
            self.wind_field.step(Seconds(dt));
            step_grass_cached(
                &self.wind_field,
                &mut self.sample_cache,
                &mut self.grass_field,
                dt,
            );
            rem -= dt;
        }
        self.sync_visuals();
    }

    /// Updates regional wind speed (m/s) and meteorological direction (degrees),
    /// re-solving the mass-consistent 3D field.
    pub fn set_wind(&mut self, speed_m_s: f64, from_deg: f64) -> Result<(), WindError> {
        let clamped_speed = if speed_m_s.is_finite() {
            speed_m_s.clamp(0.0, 30.0)
        } else {
            return Err(WindError::InvalidParameter {
                name: "speed_m_s",
                value: speed_m_s,
                expected: "finite in 0..=30",
            });
        };
        let norm_deg = if from_deg.is_finite() {
            ((from_deg % 360.0) + 360.0) % 360.0
        } else {
            return Err(WindError::InvalidParameter {
                name: "from_deg",
                value: from_deg,
                expected: "finite degrees",
            });
        };
        self.wind_field
            .set_mean_wind(clamped_speed, norm_deg, 10.0)?;
        self.sample_cache
            .refresh(&self.wind_field, &self.terrain, self.grass_field.config());
        self.sync_visuals();
        Ok(())
    }

    /// Updates the aerodynamic roughness length `z₀` (m) and re-solves the
    /// boundary layer and mass-consistent field.
    pub fn set_roughness(&mut self, z0_m: f64) -> Result<(), WindError> {
        if !z0_m.is_finite() || z0_m <= 0.0 {
            return Err(WindError::InvalidParameter {
                name: "z0_m",
                value: z0_m,
                expected: "finite and > 0",
            });
        }
        let clamped = z0_m.clamp(0.0002, 2.0);
        self.roughness_m = clamped;
        self.terrain = build_preset_terrain(self.kind, clamped);
        self.wind_field
            .set_roughness_map(&self.terrain.base_z0, None)?;
        {
            let hf = WindGroundHeightfield {
                wind_field: &self.wind_field,
                terrain: &self.terrain,
                kind: self.kind,
            };
            if let Some(t) = self.scene.terrain.as_mut() {
                t.clipmap.invalidate();
                t.clipmap.update_layered(0.0, 0.0, &hf);
            }
            self.buf.terrain_sent = None;
        }
        self.sample_cache
            .refresh(&self.wind_field, &self.terrain, self.grass_field.config());
        self.sync_visuals();
        Ok(())
    }

    /// Updates dynamic terrain gust texture, grass bend texture, and 3D
    /// streamline ribbons in place without per-frame heap allocations.
    fn sync_visuals(&mut self) {
        bake_terrain_texture_cached(
            &mut self.scene,
            self.terrain_tex,
            &self.wind_field,
            &mut self.sample_cache,
            self.kind,
        );

        if let Some(grass) = self.scene.grass.as_mut() {
            self.grass_field.pack_bend_rgba8(&mut grass.bend_texels);
        }

        if let Some((amb, fast)) = split_two_mut(
            &mut self.scene.meshes,
            self.stream_ambient_mesh.0 as usize,
            self.stream_fast_mesh.0 as usize,
        ) {
            build_streamline_meshes(
                &self.wind_field,
                self.wind_field.state().elapsed_s,
                amb,
                fast,
            );
        }
        self.mesh_version = self.mesh_version.wrapping_add(1);
    }

    /// Monotonically increasing counter bumped whenever dynamic streamline
    /// meshes change.
    pub fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Encodes one WebGL2 draw-command buffer for `width × height` pixels.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        encode_frame(
            &self.scene,
            &self.camera,
            width.max(1),
            height.max(1),
            &mut self.buf,
            &mut self.out,
        );
        self.out.words()
    }

    /// Pointer to the most recently encoded draw-command buffer.
    pub fn encode_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }

    /// Formats live physical readouts and vertical wind profiles into the
    /// internal UTF-8 JSON buffer.
    pub fn write_readouts(&mut self) -> &str {
        let bend = self.grass_field.mean_bend();
        format_readouts(
            &self.wind_field,
            self.kind,
            self.roughness_m,
            bend,
            &mut self.text,
        );
        &self.text
    }

    /// Pointer to the JSON readout buffer.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    /// Packs a raw `WIND_TEX_SIZE × WIND_TEX_SIZE` RGBA8 wind-field texture at
    /// `height_agl` (m) and returns its byte slice.
    pub fn pack_field_texture(&mut self, height_agl: f64) -> &[u8] {
        let h = if height_agl.is_finite() {
            height_agl.clamp(0.5, 150.0)
        } else {
            10.0
        };
        pack_wind_field_rgba8(
            &self.wind_field,
            WIND_TEX_SIZE,
            WIND_TEX_SIZE,
            h,
            &mut self.packed_field,
        );
        &self.packed_field
    }

    /// Pointer to the packed raw wind-field texture bytes.
    pub fn packed_field_ptr(&self) -> *const u8 {
        self.packed_field.as_ptr()
    }

    /// Number of grass blade instances placed in the meadow.
    pub fn grass_blade_count(&self) -> usize {
        self.grass_blades.len()
    }
}

/// Steps the `20 × 20` meadow grass oscillators using batch-sampled cached
/// horizontal wind velocities with zero heap allocations.
pub(crate) fn step_grass_cached(
    wf: &WindField,
    cache: &mut WindSampleCache,
    grass_field: &mut GrassField,
    dt: f64,
) {
    let vels = cache.sample_grass_velocities(wf);
    let idx = Cell::new(0usize);
    grass_field.step_with(dt, |_| {
        let i = idx.get();
        idx.set(i + 1);
        let v = vels[i];
        Vec3::new(v.x, 0.0, v.y)
    });
}

/// Returns disjoint mutable references to elements `a` and `b` of `slice`.
pub(crate) fn split_two_mut<T>(slice: &mut [T], a: usize, b: usize) -> Option<(&mut T, &mut T)> {
    if a == b || a >= slice.len() || b >= slice.len() {
        return None;
    }
    if a < b {
        let (left, right) = slice.split_at_mut(b);
        Some((&mut left[a], &mut right[0]))
    } else {
        let (left, right) = slice.split_at_mut(a);
        Some((&mut right[0], &mut left[b]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `split_two_mut` handles both index orderings and rejects
    /// aliasing or out-of-bounds indices.
    #[test]
    fn split_two_mut_handles_orderings_and_invalid_indices() {
        let mut data = [10, 20, 30, 40];
        let (a, b) = split_two_mut(&mut data, 1, 3).expect("ordered pair");
        *a += 1;
        *b += 2;
        assert_eq!(data, [10, 21, 30, 42]);

        let (x, y) = split_two_mut(&mut data, 3, 0).expect("reversed pair");
        *x += 3;
        *y += 4;
        assert_eq!(data, [14, 21, 30, 45]);

        assert!(split_two_mut(&mut data, 2, 2).is_none());
        assert!(split_two_mut(&mut data, 0, 4).is_none());
        assert!(split_two_mut(&mut data, 4, 0).is_none());
    }
}
