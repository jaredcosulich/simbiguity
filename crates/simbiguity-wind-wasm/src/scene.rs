//! 3D PBR landscape wind showcase composing `simbiguity-wind`,
//! `simbiguity-plants::GrassField`, and `simbiguity-render`.

use std::string::String;
use std::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float::{clamp_f64, cos, sin, sin_cos, sqrt};
use simbiguity_math::{Mat4, Vec2, Vec3};
use simbiguity_plants::{GrassBlade, GrassConfig, GrassField};
use simbiguity_render::{
    apply_outdoor_atmosphere, attach_layered_ground, encode_frame, eval_ground_layers,
    ClipmapConfig, CommandBuffer, FrameBuf, GrassLayer, GroundFieldSample, GroundLayerWeights,
    Heightfield, InstanceSet, Look, Maps, Material, MeshId, OrbitCamera, Scene, TextureId,
};
use simbiguity_sky::atmosphere::{aerosol_depth, rayleigh_depth, sunlight, WAVELENGTHS};
use simbiguity_sky::sun::solar_position;
use simbiguity_sky::{Place, UtcDateTime};
use simbiguity_wind::{WindError, WindField};

use crate::geometry::{
    bake_terrain_texture, build_grass_tuft_mesh, build_streamline_meshes, build_tree_canopy_mesh,
    build_tree_trunk_mesh, collect_forest_instances, create_terrain_texture, pack_wind_field_rgba8,
    project_grass_instances, WIND_TEX_SIZE,
};
use crate::presets::{
    build_preset_terrain, build_wind_field, preset_camera, render_xz_to_world, PresetTerrain,
    SceneKind, CELL_SIZE_M, GRID_N, METRES_PER_UNIT, VERTICAL_EXAGGERATION, WORLD_SPAN_M,
};
use crate::readouts::format_readouts;

struct WindGroundHeightfield<'a> {
    wind_field: &'a WindField,
    terrain: &'a PresetTerrain,
    kind: SceneKind,
}

impl WindGroundHeightfield<'_> {
    fn sample_world(&self, rx: f64, rz: f64) -> (f64, f32, bool) {
        let (wx, wz) = render_xz_to_world(rx, rz);
        let inside = (0.0..=WORLD_SPAN_M).contains(&wx) && (0.0..=WORLD_SPAN_M).contains(&wz);
        let cx = clamp_f64(wx, 0.0, WORLD_SPAN_M);
        let cz = clamp_f64(wz, 0.0, WORLD_SPAN_M);
        let h_m = self.wind_field.terrain_height_at(cx, cz);
        let base_y = (h_m * VERTICAL_EXAGGERATION) / METRES_PER_UNIT;
        if !inside {
            let ox = (wx - cx) / METRES_PER_UNIT;
            let oz = (wz - cz) / METRES_PER_UNIT;
            let dist = sqrt(ox * ox + oz * oz);
            let fade = clamp_f64(dist / 8.0, 0.0, 1.0);
            let hills =
                (1.8 * sin(rx * 0.032 + rz * 0.025) + 1.1 * cos(rx * 0.058 - rz * 0.044)) * fade;
            return ((base_y + hills).clamp(-3.0, 22.0), 0.44, false);
        }
        let ix = clamp_f64(cx / CELL_SIZE_M - 0.5, 0.0, (GRID_N - 1) as f64) as usize;
        let iz = clamp_f64(cz / CELL_SIZE_M - 0.5, 0.0, (GRID_N - 1) as f64) as usize;
        let z0 = self.terrain.base_z0[iz * GRID_N + ix];
        let forest_floor = if z0 > 0.25 { 0.62 } else { 0.46 };
        (base_y, forest_floor, true)
    }
}

impl Heightfield for WindGroundHeightfield<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        self.sample_world(x, z).0
    }

    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        let s = spacing.max(0.1);
        let (y, moist, _inside) = self.sample_world(x, z);
        let hx = (self.height_at(x + s, z) - self.height_at(x - s, z)) / (2.0 * s);
        let hz = (self.height_at(x, z + s) - self.height_at(x, z - s)) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;
        let elev_m = (y as f32) * 24.0 + 38.0;
        let ridge_dry = if self.kind == SceneKind::WindOverRidge && elev_m > 95.0 {
            0.22
        } else {
            moist
        };
        Some(eval_ground_layers(&GroundFieldSample {
            elevation: elev_m,
            slope: (slope * 1.4).clamp(0.0, 1.0),
            moisture: ridge_dry,
            ..GroundFieldSample::default()
        }))
    }
}

fn apply_wind_sky(scene: &mut Scene, kind: SceneKind) {
    let (hour, turb, sky_col) = match kind {
        SceneKind::CalmMorning => (8.8, 2.0, [0.34f32, 0.58, 0.96]),
        SceneKind::GustyAfternoon => (14.4, 2.5, [0.28f32, 0.54, 0.95]),
        SceneKind::WindOverRidge => (15.6, 2.3, [0.30f32, 0.54, 0.94]),
        SceneKind::ForestEdge => (10.5, 2.1, [0.26f32, 0.55, 0.96]),
    };
    let (elev, azim) = match (Place::new(45.0, 0.0), UtcDateTime::new(2025, 4, 15, hour)) {
        (Ok(place), Ok(dt)) => match solar_position(&dt, &place) {
            Ok(p) => (p.elevation.max(18.0), p.azimuth),
            Err(_) => (38.0, 165.0),
        },
        _ => (38.0, 165.0),
    };
    let (se, ce) = sin_cos(elev.to_radians());
    let (sa, ca) = sin_cos((azim - 125.0).to_radians());
    let sun_dir = Vec3::new(ce * sa, se, ce * ca)
        .normalize()
        .unwrap_or(Vec3::Y);
    let sun = sunlight(elev, turb).ok();
    let sun_color = sun.map_or([1.0, 0.96, 0.88], |s| {
        [s.color[0] as f32, s.color[1] as f32, s.color[2] as f32]
    });
    let sun_lux = sun.map_or(62_000.0, |s| s.lux.clamp(42_000.0, 88_000.0));
    let sky_lux = 8_400.0;
    let tau_r = [
        rayleigh_depth(WAVELENGTHS[0]),
        rayleigh_depth(WAVELENGTHS[1]),
        rayleigh_depth(WAVELENGTHS[2]),
    ];
    let tau_a = [
        aerosol_depth(WAVELENGTHS[0], turb),
        aerosol_depth(WAVELENGTHS[1], turb),
        aerosol_depth(WAVELENGTHS[2], turb),
    ];
    apply_outdoor_atmosphere(
        scene, sun_dir, sun_lux, sun_color, sky_lux, sky_col, tau_r, tau_a, turb, 13.45, 1,
    );
}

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
        let (amb_mesh, fast_mesh) = build_streamline_meshes(&wind_field, 0.0);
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
            thin_start: 28.0,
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
