//! 3D PBR aeolian dunes showcase composing `simbiguity-aeolian`,
//! `simbiguity-wind`, and `simbiguity-render`.

use std::string::String;
use std::sync::OnceLock;

use simbiguity_aeolian::{AeolianError, DuneField};
use simbiguity_core::Simulation;
use simbiguity_math::float::sin_cos;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    apply_outdoor_atmosphere, bake_terrain_material_atlas, encode_frame, ClipmapConfig,
    CommandBuffer, FrameBuf, LightSource, Look, Maps, Material, MeshId, NodeId, OrbitCamera, Scene,
    Texture, TextureId,
};
use simbiguity_sky::atmosphere::{aerosol_depth, rayleigh_depth, sunlight, WAVELENGTHS};
use simbiguity_sky::sun::solar_position;
use simbiguity_sky::{Place, UtcDateTime};

use crate::geometry::{
    bake_dune_texture, build_saltation_ribbons, build_snow_fence_mesh, create_dune_texture,
    create_fence_wood_texture,
};
use crate::ground::DunesGroundHeightfield;
use crate::presets::{
    build_preset_field, preset_camera, wind_dir_from_deg, MaterialKind, SceneKind,
};
use crate::readouts::format_readouts;

/// Attaches the deterministic `4 × 2` terrain material atlas and layered
/// clipmap to `scene`, caching the immutable `(64, 128, 707)` atlas textures
/// across preset constructions and restarts.
pub(crate) fn attach_dunes_ground(scene: &mut Scene, cfg: ClipmapConfig) {
    static ATLAS: OnceLock<(Texture, Texture, Texture)> = OnceLock::new();
    let (alb, nra, det) = ATLAS.get_or_init(|| bake_terrain_material_atlas(64, 128, 707));
    let alb_id = scene.add_texture(alb.clone());
    let nra_id = scene.add_texture(nra.clone());
    let det_id = scene.add_texture(det.clone());
    let maps = Maps {
        albedo: Some(alb_id),
        metal_rough: Some(nra_id),
        normal: Some(det_id),
        triplanar: true,
        triplanar_scale: 0.58,
        normal_strength: 1.20,
        parallax_scale: 0.045,
        detail_scale: 3.2,
        detail_strength: 0.65,
        macro_variation: 0.16,
        terrain_splat: true,
        ..Maps::NONE
    };
    let mat = Material::textured(maps, 1.0, 0.0);
    let terrain = scene.add_terrain(cfg, mat);
    terrain.world_size = 280.0;
    terrain.clipmap.set_layered_splat(true);
}

/// Refreshes the layered ground clipmap from `field`, optionally invalidating
/// cached rings first.
pub(crate) fn update_scene_clipmap(
    scene: &mut Scene,
    field: &DuneField,
    material_kind: MaterialKind,
    invalidate: bool,
) {
    let hf = DunesGroundHeightfield::new(field, material_kind);
    if let Some(t) = scene.terrain.as_mut() {
        if invalidate {
            t.clipmap.invalidate();
        }
        t.clipmap.update_layered(0.0, 0.0, &hf);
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
        attach_dunes_ground(&mut scene, clip_cfg);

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

        update_scene_clipmap(&mut scene, &field, material_kind, false);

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
        update_scene_clipmap(&mut self.scene, &self.field, self.material_kind, true);
        self.buf.terrain_sent = None;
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

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_boot_parts(
        kind: SceneKind,
        material_kind: MaterialKind,
        u_star: f64,
        from_deg: f64,
        field: DuneField,
        initial_volume_m3: f64,
        scene: Scene,
        dune_tex: TextureId,
        ribbon_mesh: MeshId,
        ribbon_node: NodeId,
    ) -> Self {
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
        view
    }

    #[cfg(test)]
    pub(crate) fn encoded_words(&self) -> &[u32] {
        self.out.words()
    }

    #[cfg(test)]
    pub(crate) fn readout_text(&self) -> &str {
        &self.text
    }

    #[cfg(test)]
    pub(crate) fn dune_tex_id(&self) -> TextureId {
        self.dune_tex
    }

    #[cfg(test)]
    pub(crate) fn ribbon_mesh_id(&self) -> MeshId {
        self.ribbon_mesh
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

pub(crate) fn ribbon_material(mat_kind: MaterialKind) -> Material {
    if mat_kind.is_snow() {
        Material::unlit([0.85, 0.95, 1.0]).with_emissive(1.45)
    } else {
        Material::unlit([1.0, 0.84, 0.44]).with_emissive(1.35)
    }
}

pub(crate) fn apply_sky_and_lights(scene: &mut Scene, mat_kind: MaterialKind, ibl_version: u64) {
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
