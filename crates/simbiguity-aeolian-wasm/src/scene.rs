//! 3D PBR aeolian dunes showcase composing `simbiguity-aeolian`,
//! `simbiguity-wind`, and `simbiguity-render`.

use std::string::String;

use simbiguity_aeolian::{AeolianError, DuneField};
use simbiguity_core::Simulation;
use simbiguity_math::float::{clamp_f64, cos, sin, sin_cos, sqrt};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    apply_outdoor_atmosphere, attach_layered_ground, encode_frame, eval_ground_layers,
    ClipmapConfig, CommandBuffer, FrameBuf, GroundFieldSample, GroundLayerWeights, Heightfield,
    LightSource, Look, Maps, Material, MeshId, NodeId, OrbitCamera, Scene, TextureId,
};
use simbiguity_sky::atmosphere::{aerosol_depth, rayleigh_depth, sunlight, WAVELENGTHS};
use simbiguity_sky::sun::solar_position;
use simbiguity_sky::{Place, UtcDateTime};

use crate::geometry::{
    bake_dune_texture, build_saltation_ribbons, build_snow_fence_mesh, create_dune_texture,
    create_fence_wood_texture,
};
use crate::presets::{
    build_preset_field, preset_camera, wind_dir_from_deg, MaterialKind, SceneKind, GRID_N,
    METRES_PER_UNIT, VERTICAL_EXAGGERATION, WORLD_SPAN_M,
};
use crate::readouts::format_readouts;

struct DunesGroundHeightfield<'a> {
    field: &'a DuneField,
    material_kind: MaterialKind,
}

impl DunesGroundHeightfield<'_> {
    fn sample_grid(arr: &[f64], u: f64, v: f64) -> f64 {
        let gx = clamp_f64(u * (GRID_N - 1) as f64, 0.0, (GRID_N - 1) as f64);
        let gz = clamp_f64(v * (GRID_N - 1) as f64, 0.0, (GRID_N - 1) as f64);
        let x0 = (gx as usize).min(GRID_N - 1);
        let z0 = (gz as usize).min(GRID_N - 1);
        let x1 = (x0 + 1).min(GRID_N - 1);
        let z1 = (z0 + 1).min(GRID_N - 1);
        let tx = gx - x0 as f64;
        let tz = gz - z0 as f64;
        let a = arr[z0 * GRID_N + x0];
        let b = arr[z0 * GRID_N + x1];
        let c = arr[z1 * GRID_N + x0];
        let d = arr[z1 * GRID_N + x1];
        (a + (b - a) * tx) * (1.0 - tz) + (c + (d - c) * tx) * tz
    }

    fn sample_state(&self, rx: f64, rz: f64) -> (f64, f64, bool) {
        let half = 0.5 * WORLD_SPAN_M;
        let wx = rx * METRES_PER_UNIT + half;
        let wz = rz * METRES_PER_UNIT + half;
        let inside = (0.0..=WORLD_SPAN_M).contains(&wx) && (0.0..=WORLD_SPAN_M).contains(&wz);
        let u = clamp_f64(wx / WORLD_SPAN_M, 0.0, 1.0);
        let v = clamp_f64(wz / WORLD_SPAN_M, 0.0, 1.0);
        let bed = Self::sample_grid(self.field.bedrock(), u, v);
        let sand = Self::sample_grid(self.field.sand_depths(), u, v);
        let base_y = ((bed + sand) * VERTICAL_EXAGGERATION) / METRES_PER_UNIT;
        if !inside {
            let cx = clamp_f64(wx, 0.0, WORLD_SPAN_M);
            let cz = clamp_f64(wz, 0.0, WORLD_SPAN_M);
            let ox = (wx - cx) / METRES_PER_UNIT;
            let oz = (wz - cz) / METRES_PER_UNIT;
            let dist = sqrt(ox * ox + oz * oz);
            let fade = clamp_f64(dist / 6.0, 0.0, 1.0);
            let swells =
                (0.55 * sin(rx * 0.14 + rz * 0.09) + 0.35 * cos(rx * 0.23 - rz * 0.16)) * fade;
            return ((base_y + swells).clamp(-1.5, 10.0), sand.max(0.25), false);
        }
        (base_y, sand, true)
    }
}

impl Heightfield for DunesGroundHeightfield<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        self.sample_state(x, z).0
    }

    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        let s = spacing.max(0.05);
        let (y, depth, _inside) = self.sample_state(x, z);
        let hx = (self.height_at(x + s, z) - self.height_at(x - s, z)) / (2.0 * s);
        let hz = (self.height_at(x, z + s) - self.height_at(x, z - s)) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;

        if self.material_kind.is_snow() {
            Some(eval_ground_layers(&GroundFieldSample {
                elevation: (y as f32) * 20.0 + 180.0,
                slope: (slope * 0.85).clamp(0.0, 0.72),
                moisture: 0.35,
                snow_depth_m: (depth as f32 * 2.2).max(0.0),
                sediment: 0.35,
                ..GroundFieldSample::default()
            }))
        } else {
            let sand_cover = clamp_f64(depth / 0.10, 0.18, 1.0) as f32;
            Some(eval_ground_layers(&GroundFieldSample {
                elevation: (y as f32) * 18.0 + 125.0,
                slope: (slope * 0.65).clamp(0.0, 0.55),
                moisture: 0.06,
                sand_cover,
                sediment: 0.75,
                ..GroundFieldSample::default()
            }))
        }
    }
}

/// Running 3D aeolian sand/snow showcase scene.
pub struct AeolianView {
    /// Active scenario preset.
    pub kind: SceneKind,
    /// Active grain material selector.
    pub material_kind: MaterialKind,
    /// Current uniform friction velocity `u*` (m/s).
    pub u_star: f64,
    /// Current meteorological wind-from direction (degrees clockwise from North).
    pub from_deg: f64,
    /// Core Bagnold + Werner dune field simulation.
    pub field: DuneField,
    /// Conserved initial volume recorded right after preset setup (m³).
    initial_volume_m3: f64,
    /// Visual animation phase for blowing grain ribbons.
    ribbon_phase: f64,
    /// The 3D PBR scene.
    pub scene: Scene,
    /// Orbitable camera.
    pub camera: OrbitCamera,
    dune_tex: TextureId,
    ribbon_mesh: MeshId,
    ribbon_node: NodeId,
    mesh_version: u32,
    buf: FrameBuf,
    out: CommandBuffer,
    text: String,
}

impl AeolianView {
    /// Constructs one of the four aeolian presets and warms it into a readable
    /// initial state.
    pub fn new(kind: SceneKind) -> Result<Self, AeolianError> {
        let material_kind = kind.default_material_kind();
        let u_star = kind.default_u_star();
        let from_deg = kind.default_from_deg();
        let (field, obstacles) = build_preset_field(kind, material_kind, u_star, from_deg)?;
        let initial_volume_m3 = field.total_volume_m3();

        let mut scene = Scene::new();
        apply_sky_and_lights(&mut scene, material_kind, 1);
        Look::realistic().apply_to_scene(&mut scene);

        // Register 4x2 terrain material atlas on texture IDs 0, 1, 2 first.
        let clip_cfg = ClipmapConfig {
            grid_size: 36,
            levels: 5,
            base_spacing: 0.48,
            min_height: -2.0,
            max_height: 12.0,
        };
        attach_layered_ground(&mut scene, clip_cfg, 280.0, 0.58, 64, 128, 707);

        let dune_tex = create_dune_texture(&mut scene);
        let ribbon_mesh = scene.add_mesh(build_saltation_ribbons(&field, 0.0));
        scene.dynamic_meshes.push(ribbon_mesh);

        let ribbon_mat = ribbon_material(material_kind);
        let ribbon_node = scene.add_node(ribbon_mesh, Mat4::IDENTITY, ribbon_mat);

        if kind.has_fence() {
            let fence_tex = create_fence_wood_texture(&mut scene);
            let fence_mesh = scene.add_mesh(build_snow_fence_mesh(&obstacles));
            let fence_maps = Maps {
                albedo: Some(fence_tex),
                ..Maps::NONE
            };
            let fence_mat = Material::textured(fence_maps, 0.85, 0.0);
            scene.add_node(fence_mesh, Mat4::IDENTITY, fence_mat);
        }

        {
            let hf = DunesGroundHeightfield {
                field: &field,
                material_kind,
            };
            if let Some(t) = scene.terrain.as_mut() {
                t.clipmap.update_layered(0.0, 0.0, &hf);
            }
        }

        bake_dune_texture(&mut scene, dune_tex, &field, material_kind);

        let mut view = Self {
            kind,
            material_kind,
            u_star,
            from_deg,
            field,
            initial_volume_m3,
            ribbon_phase: 0.0,
            scene,
            camera: preset_camera(kind),
            dune_tex,
            ribbon_mesh,
            ribbon_node,
            mesh_version: 1,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
        };
        view.refresh_readouts();
        Ok(view)
    }

    /// Advances the dune heightfield by `hours` simulated hours in fast-forward
    /// and updates dynamic meshes, shadow textures, and readouts.
    pub fn advance_hours(&mut self, hours: f64) {
        if !hours.is_finite() || hours <= 0.0 {
            return;
        }
        let dt_s = hours * 3600.0;
        self.field.advance(dt_s);
        self.ribbon_phase += hours * 0.45;
        self.sync_visuals();
    }

    /// Updates uniform wind friction velocity `u*` (m/s) and meteorological
    /// wind-from direction (`from_deg`, degrees clockwise from North).
    pub fn set_wind(&mut self, u_star: f64, from_deg: f64) -> Result<(), AeolianError> {
        let clamped_u = u_star.clamp(0.0, 0.90);
        let wrapped_deg = from_deg.rem_euclid(360.0);
        self.field.set_uniform_friction_velocity(clamped_u)?;
        self.field
            .set_wind_direction(wind_dir_from_deg(wrapped_deg))?;
        self.u_star = clamped_u;
        self.from_deg = wrapped_deg;
        self.sync_visuals();
        Ok(())
    }

    /// Reverses the wind direction by 180° so dune crests and lee slip faces flip.
    pub fn flip_wind(&mut self) -> Result<(), AeolianError> {
        let flipped = (self.from_deg + 180.0).rem_euclid(360.0);
        self.set_wind(self.u_star, flipped)
    }

    /// Switches the active grain material preset (`Sand`, `FineSand`, `FreshSnow`, `OldSnow`).
    pub fn set_material(&mut self, mat_kind: MaterialKind) -> Result<(), AeolianError> {
        self.field.set_material(mat_kind.to_grain_material())?;
        self.material_kind = mat_kind;
        apply_sky_and_lights(&mut self.scene, mat_kind, u64::from(self.mesh_version) + 2);
        Look::realistic().apply_to_scene(&mut self.scene);
        if let Some(node) = self.scene.nodes.get_mut(self.ribbon_node.0) {
            node.material = ribbon_material(mat_kind);
        }
        self.sync_visuals();
        Ok(())
    }

    /// Rebuilds the dynamic layered dune clipmap, saltation ribbons, and texture.
    fn sync_visuals(&mut self) {
        if let Some(slot) = self.scene.meshes.get_mut(self.ribbon_mesh.0 as usize) {
            *slot = build_saltation_ribbons(&self.field, self.ribbon_phase);
        }
        {
            let hf = DunesGroundHeightfield {
                field: &self.field,
                material_kind: self.material_kind,
            };
            if let Some(t) = self.scene.terrain.as_mut() {
                t.clipmap.invalidate();
                t.clipmap.update_layered(0.0, 0.0, &hf);
            }
            self.buf.terrain_sent = None;
        }
        bake_dune_texture(
            &mut self.scene,
            self.dune_tex,
            &self.field,
            self.material_kind,
        );
        self.mesh_version = self.mesh_version.wrapping_add(1);
        self.refresh_readouts();
    }

    /// Current dynamic mesh version counter.
    pub const fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Encodes a 3D frame into the command buffer and returns its word count.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        encode_frame(
            &self.scene,
            &self.camera,
            width.max(1),
            height.max(1),
            &mut self.buf,
            &mut self.out,
        );
        self.out.words().len()
    }

    /// Pointer to the encoded command words.
    pub fn commands_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }

    /// Recomputes and returns the byte length of the JSON readout string.
    pub fn refresh_readouts(&mut self) -> usize {
        format_readouts(
            &mut self.text,
            self.kind,
            self.material_kind,
            self.u_star,
            self.from_deg,
            self.initial_volume_m3,
            &self.field,
        );
        self.text.len()
    }

    /// Pointer to the UTF-8 JSON readout buffer.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    /// Returns a deterministic 64-bit FNV-1a fingerprint over the full dune
    /// heightfield and elapsed time for bit-exact native-vs-WASM checks.
    pub fn fingerprint(&self) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, bits: u64| {
            *h ^= bits;
            *h = h.wrapping_mul(0x0000_0100_0000_01b3);
        };
        mix(&mut hash, self.field.state().elapsed_s.to_bits());
        mix(&mut hash, self.u_star.to_bits());
        mix(&mut hash, self.from_deg.to_bits());
        for &d in self.field.sand_depths() {
            mix(&mut hash, d.to_bits());
        }
        hash
    }
}

fn ribbon_material(mat_kind: MaterialKind) -> Material {
    if mat_kind.is_snow() {
        Material::unlit([0.85, 0.95, 1.0]).with_emissive(1.45)
    } else {
        Material::unlit([1.0, 0.84, 0.44]).with_emissive(1.35)
    }
}

fn apply_sky_and_lights(scene: &mut Scene, mat_kind: MaterialKind, ibl_version: u64) {
    let (lat, hour, turb, sky_col, ev100) = if mat_kind.is_snow() {
        (58.0, 11.2, 1.9, [0.30f32, 0.56, 0.96], 13.6)
    } else {
        // Low golden desert afternoon sun raking across dune crests so 33° slip faces pop.
        (24.0, 16.3, 3.1, [0.58f32, 0.56, 0.62], 13.45)
    };
    let (elev, azim) = match (Place::new(lat, 0.0), UtcDateTime::new(2025, 3, 20, hour)) {
        (Ok(place), Ok(dt)) => match solar_position(&dt, &place) {
            Ok(p) => (p.elevation.clamp(20.0, 48.0), p.azimuth),
            Err(_) => (26.0, 245.0),
        },
        _ => (26.0, 245.0),
    };
    let (se, ce) = sin_cos(elev.to_radians());
    let (sa, ca) = sin_cos((azim - 160.0).to_radians());
    let sun_dir = Vec3::new(ce * sa, se, ce * ca)
        .normalize()
        .unwrap_or(Vec3::Y);
    let sun = sunlight(elev, turb).ok();
    let sun_color = sun.map_or([1.0, 0.92, 0.78], |s| {
        [s.color[0] as f32, s.color[1] as f32, s.color[2] as f32]
    });
    let sun_lux = sun.map_or(58_000.0, |s| s.lux.clamp(42_000.0, 86_000.0));
    let sky_lux = if mat_kind.is_snow() { 7_800.0 } else { 6_400.0 };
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
        scene,
        sun_dir,
        sun_lux,
        sun_color,
        sky_lux,
        sky_col,
        tau_r,
        tau_a,
        turb,
        ev100,
        ibl_version,
    );
    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(-sun_dir.x, 0.50, -sun_dir.z)
            .normalize()
            .unwrap_or(Vec3::Y),
        color: [0.64, 0.78, 0.98],
        lux: 10_500.0,
    });
}
