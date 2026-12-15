//! 3D PBR landscape wind showcase composing `simbiguity-wind`,
//! `simbiguity-plants::GrassField`, and `simbiguity-render`.

use std::string::String;
use std::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::{Mat4, Vec2, Vec3};
use simbiguity_plants::{GrassBlade, GrassConfig, GrassField};
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, GrassLayer, InstanceSet, LightSource, Look, LookFlags,
    Maps, Material, MeshId, OrbitCamera, Scene, TextureId,
};
use simbiguity_wind::{WindError, WindField};

use crate::geometry::{
    bake_terrain_texture, build_grass_tuft_mesh, build_streamline_meshes, build_terrain_mesh,
    build_tree_canopy_mesh, build_tree_trunk_mesh, collect_forest_instances,
    create_terrain_texture, pack_wind_field_rgba8, project_grass_instances, WIND_TEX_SIZE,
};
use crate::presets::{
    build_preset_terrain, build_wind_field, preset_camera, render_xz_to_world, PresetTerrain,
    SceneKind, METRES_PER_UNIT, WORLD_SPAN_M,
};
use crate::readouts::format_readouts;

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
    terrain: PresetTerrain,
    /// Meadow grass oscillator grid driven directly by `WindField::wind_at`.
    grass_field: GrassField,
    grass_blades: Vec<GrassBlade>,
    grass_bend_texels: Vec<u32>,
    /// The 3D PBR scene.
    pub scene: Scene,
    /// Orbitable camera.
    pub camera: OrbitCamera,
    terrain_tex: TextureId,
    stream_ambient_mesh: MeshId,
    stream_fast_mesh: MeshId,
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
        scene.ev100 = 13.4;
        scene.ambient_lux = 5_200.0;
        scene.clear = match kind {
            SceneKind::CalmMorning => [0.76, 0.86, 0.96, 1.0],
            SceneKind::GustyAfternoon => [0.62, 0.77, 0.92, 1.0],
            SceneKind::WindOverRidge => [0.58, 0.74, 0.90, 1.0],
            SceneKind::ForestEdge => [0.68, 0.81, 0.92, 1.0],
        };
        Look::teaching(LookFlags::ALL.without_probes()).apply_to_scene(&mut scene);

        // Warm daylight directional sun + cool sky bounce.
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(0.55, 0.72, 0.42).normalize().unwrap_or(Vec3::Y),
            color: [1.0, 0.96, 0.88],
            lux: 48_000.0,
        });
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(-0.45, 0.50, -0.65).normalize().unwrap_or(Vec3::Y),
            color: [0.68, 0.82, 1.0],
            lux: 12_000.0,
        });

        let terrain_tex = create_terrain_texture(&mut scene);
        let terrain_mesh = scene.add_mesh(build_terrain_mesh(&terrain.heights));
        let grass_mesh = scene.add_mesh(build_grass_tuft_mesh());
        let (amb_mesh, fast_mesh) = build_streamline_meshes(&wind_field, 0.0);
        let stream_ambient_mesh = scene.add_mesh(amb_mesh);
        let stream_fast_mesh = scene.add_mesh(fast_mesh);
        scene.dynamic_meshes.push(stream_ambient_mesh);
        scene.dynamic_meshes.push(stream_fast_mesh);

        // Terrain node textured with live biome + gust/speed-up map.
        let terrain_maps = Maps {
            albedo: Some(terrain_tex),
            ..Maps::NONE
        };
        let terrain_mat = Material::textured(terrain_maps, 0.88, 0.0);
        scene.add_node(terrain_mesh, Mat4::IDENTITY, terrain_mat);

        // 3D wind streamline ribbons: sky-cyan ambient, warm amber-gold crest/gust streaks.
        let ambient_ribbon_mat = Material::unlit([0.48, 0.88, 1.0]).with_emissive(1.25);
        let fast_ribbon_mat = Material::unlit([1.0, 0.78, 0.24]).with_emissive(1.65);
        scene.add_node(stream_ambient_mesh, Mat4::IDENTITY, ambient_ribbon_mat);
        scene.add_node(stream_fast_mesh, Mat4::IDENTITY, fast_ribbon_mat);

        // Optional forest canopy stand (ForestEdge preset).
        let forest_instances = collect_forest_instances(&terrain);
        if !forest_instances.is_empty() {
            let canopy_mesh = scene.add_mesh(build_tree_canopy_mesh());
            let trunk_mesh = scene.add_mesh(build_tree_trunk_mesh());
            let trunk_instances: Vec<_> = forest_instances
                .iter()
                .map(|t| simbiguity_render::InstanceTransform {
                    tint: [0.24, 0.16, 0.10, 1.0],
                    ..*t
                })
                .collect();
            scene.add_instance_set(InstanceSet {
                mesh: trunk_mesh,
                material: Material::textured(Maps::NONE, 0.90, 0.0),
                transforms: trunk_instances,
                lods: Vec::new(),
                impostor: None,
                casts_shadow: false,
            });
            scene.add_instance_set(InstanceSet {
                mesh: canopy_mesh,
                material: Material::textured(Maps::NONE, 0.78, 0.0),
                transforms: forest_instances,
                lods: Vec::new(),
                impostor: None,
                casts_shadow: false,
            });
        }

        // GPU instanced meadow grass driven by WindField::wind_at via GrassField::step_with.
        let grass_transforms = project_grass_instances(&grass_blades, &wind_field, &terrain);
        let cfg = grass_field.config();
        let mut grass_bend_texels = Vec::new();
        grass_field.pack_bend_rgba8(&mut grass_bend_texels);
        scene.grass = Some(GrassLayer {
            mesh: grass_mesh,
            material: Material::textured(Maps::NONE, 0.60, 0.0).with_transmission_diffuse(0.32),
            origin_xz: [cfg.origin_xz.x, cfg.origin_xz.y],
            span_xz: [cfg.span_xz.x, cfg.span_xz.y],
            max_bend: 0.92,
            grid_width: cfg.cols as u32,
            grid_height: cfg.rows as u32,
            bend_texels: grass_bend_texels.clone(),
            transforms: grass_transforms,
        });

        let camera = preset_camera(kind);
        let mut view = Self {
            kind,
            wind_field,
            roughness_m,
            terrain,
            grass_field,
            grass_blades,
            grass_bend_texels,
            scene,
            camera,
            terrain_tex,
            stream_ambient_mesh,
            stream_fast_mesh,
            mesh_version: 1,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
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
            let wf = &self.wind_field;
            self.grass_field.step_with(dt, |render_pos| {
                let (wx, wz) = render_xz_to_world(render_pos.x, render_pos.z);
                let ground = wf.terrain_height_at(wx, wz);
                wf.wind_at(Vec3::new(wx, ground + 2.0, wz))
            });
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
        self.sync_visuals();
        Ok(())
    }

    /// Updates dynamic terrain gust texture, grass bend texture, and 3D
    /// streamline ribbons.
    fn sync_visuals(&mut self) {
        bake_terrain_texture(
            &mut self.scene,
            self.terrain_tex,
            &self.wind_field,
            &self.terrain,
            self.kind,
        );

        self.grass_field
            .pack_bend_rgba8(&mut self.grass_bend_texels);
        if let Some(grass) = self.scene.grass.as_mut() {
            grass.bend_texels.clone_from(&self.grass_bend_texels);
        }

        let (amb_mesh, fast_mesh) =
            build_streamline_meshes(&self.wind_field, self.wind_field.state().elapsed_s);
        if let Some(slot) = self
            .scene
            .meshes
            .get_mut(self.stream_ambient_mesh.0 as usize)
        {
            *slot = amb_mesh;
        }
        if let Some(slot) = self.scene.meshes.get_mut(self.stream_fast_mesh.0 as usize) {
            *slot = fast_mesh;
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
        self.packed_field =
            pack_wind_field_rgba8(&self.wind_field, WIND_TEX_SIZE, WIND_TEX_SIZE, h);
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
