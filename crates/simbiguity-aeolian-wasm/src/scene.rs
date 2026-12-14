//! 3D PBR aeolian dunes showcase composing `simbiguity-aeolian`,
//! `simbiguity-wind`, and `simbiguity-render`.

use std::string::String;

use simbiguity_aeolian::{AeolianError, DuneField};
use simbiguity_core::Simulation;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, LightSource, Look, LookFlags, Maps, Material, MeshId,
    NodeId, OrbitCamera, Scene, TextureId,
};

use crate::geometry::{
    bake_dune_texture, build_dune_mesh, build_saltation_ribbons, build_snow_fence_mesh,
    create_dune_texture, create_fence_wood_texture,
};
use crate::presets::{
    build_preset_field, preset_camera, wind_dir_from_deg, MaterialKind, SceneKind,
};
use crate::readouts::format_readouts;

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
    dune_mesh: MeshId,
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
        apply_sky_and_lights(&mut scene, material_kind);
        Look::teaching(LookFlags::ALL.without_probes()).apply_to_scene(&mut scene);

        let dune_tex = create_dune_texture(&mut scene);
        let dune_mesh = scene.add_mesh(build_dune_mesh(&field));
        let ribbon_mesh = scene.add_mesh(build_saltation_ribbons(&field, 0.0));
        scene.dynamic_meshes.push(dune_mesh);
        scene.dynamic_meshes.push(ribbon_mesh);

        let dune_maps = Maps {
            albedo: Some(dune_tex),
            ..Maps::NONE
        };
        let dune_mat = Material::textured(dune_maps, 0.90, 0.0);
        scene.add_node(dune_mesh, Mat4::IDENTITY, dune_mat);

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
            dune_mesh,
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
        apply_sky_and_lights(&mut self.scene, mat_kind);
        if let Some(node) = self.scene.nodes.get_mut(self.ribbon_node.0) {
            node.material = ribbon_material(mat_kind);
        }
        self.sync_visuals();
        Ok(())
    }

    /// Rebuilds the dynamic dune heightfield mesh, saltation ribbons, and texture.
    fn sync_visuals(&mut self) {
        if let Some(slot) = self.scene.meshes.get_mut(self.dune_mesh.0 as usize) {
            *slot = build_dune_mesh(&self.field);
        }
        if let Some(slot) = self.scene.meshes.get_mut(self.ribbon_mesh.0 as usize) {
            *slot = build_saltation_ribbons(&self.field, self.ribbon_phase);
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

fn apply_sky_and_lights(scene: &mut Scene, mat_kind: MaterialKind) {
    scene.lights.clear();
    if mat_kind.is_snow() {
        scene.ev100 = 13.5;
        scene.ambient_lux = 5_800.0;
        scene.clear = [0.68, 0.80, 0.93, 1.0];
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(0.45, 0.52, 0.72).normalize().unwrap_or(Vec3::Y),
            color: [0.96, 0.98, 1.0],
            lux: 44_000.0,
        });
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(-0.55, 0.48, -0.58).normalize().unwrap_or(Vec3::Y),
            color: [0.62, 0.78, 1.0],
            lux: 14_000.0,
        });
    } else {
        // Low golden desert sun raking across dune crests so 33° slip faces pop.
        scene.ev100 = 13.4;
        scene.ambient_lux = 4_800.0;
        scene.clear = [0.74, 0.83, 0.93, 1.0];
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(-0.62, 0.44, 0.56).normalize().unwrap_or(Vec3::Y),
            color: [1.0, 0.92, 0.76],
            lux: 52_000.0,
        });
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(0.48, 0.55, -0.62).normalize().unwrap_or(Vec3::Y),
            color: [0.64, 0.78, 0.98],
            lux: 11_000.0,
        });
    }
}
