//! 3D PBR alpine avalanche showcase scene composing `simbiguity-avalanche`,
//! `simbiguity-render` (`Look::realistic()`, cascaded `Shadow`, `SkyIbl`,
//! `Medium::fog` + `DensityVolume`), and `simbiguity-sky`.

use std::string::String;

use simbiguity_avalanche::{AvalancheError, AvalancheField, AvalancheInput};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float::clamp_f64;
use simbiguity_math::Mat4;
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, Look, Maps, Material, MeshId, OrbitCamera, Scene,
    TextureId,
};

use crate::geometry::{build_chalets_mesh, build_terrain_mesh};
use crate::lighting::{apply_alpine_lighting, update_powder_medium};
use crate::pick::pick_terrain;
use crate::powder_mesh::build_powder_cloud_mesh;
use crate::presets::{build_preset_field, preset_camera, PresetKind};
use crate::readouts::format_readouts;
use crate::textures::{bake_terrain_texture, create_scene_textures};

/// Interactive 3D alpine snow avalanche & debris flow showcase scene.
pub struct AvalancheView {
    /// Active showcase preset (`Dry`, `Wet`, `Berm`, or `Rock`).
    pub kind: PresetKind,
    /// Underlying Voellmy-Salm / Savage-Hutter granular avalanche engine.
    pub field: AvalancheField,
    /// Configured initial released slab thickness, metres.
    pub slab_depth_m: f64,
    /// Number of placed V-shaped deflection berms.
    pub berm_count: usize,
    /// 3D PBR scene configured with `Look::realistic()`.
    pub scene: Scene,
    /// Orbitable alpine camera.
    pub camera: OrbitCamera,
    terrain_tex: TextureId,
    terrain_mesh: MeshId,
    powder_mesh: MeshId,
    chalets_mesh: MeshId,
    mesh_version: u32,
    buf: FrameBuf,
    out: CommandBuffer,
    text: String,
}

impl AvalancheView {
    /// Constructs a preset showcase scene warmed to its default showcase time.
    pub fn new(kind: PresetKind) -> Result<Self, AvalancheError> {
        let slab_depth_m = kind.default_slab_depth();
        let (field, berm_count) = build_preset_field(kind, slab_depth_m, kind.default_warmup_s())?;
        Self::from_field(kind, field, slab_depth_m, berm_count)
    }

    /// Constructs a preset showcase scene at a custom initial warmup time `warmup_s`
    /// and slab thickness `slab_depth_m`.
    pub fn with_initial(
        kind: PresetKind,
        slab_depth_m: f64,
        warmup_s: f64,
    ) -> Result<Self, AvalancheError> {
        let slab = clamp_f64(slab_depth_m, 0.5, 6.0);
        let (field, berm_count) = build_preset_field(kind, slab, warmup_s.max(0.0))?;
        Self::from_field(kind, field, slab, berm_count)
    }

    fn from_field(
        kind: PresetKind,
        field: AvalancheField,
        slab_depth_m: f64,
        berm_count: usize,
    ) -> Result<Self, AvalancheError> {
        let mut scene = Scene::new();
        Look::realistic().apply_to_scene(&mut scene);

        let (terrain_tex, powder_tex, chalet_tex) = create_scene_textures(&mut scene);

        let terrain_mesh = scene.add_mesh(build_terrain_mesh(&field, kind));
        let powder_mesh = scene.add_mesh(build_powder_cloud_mesh(&field));
        let chalets_mesh = scene.add_mesh(build_chalets_mesh(&field));
        scene.dynamic_meshes.push(terrain_mesh);
        scene.dynamic_meshes.push(powder_mesh);
        scene.dynamic_meshes.push(chalets_mesh);

        let terrain_mat = Material::textured(
            Maps {
                albedo: Some(terrain_tex),
                ..Maps::NONE
            },
            0.82,
            0.0,
        );
        scene.add_node(terrain_mesh, Mat4::IDENTITY, terrain_mat);

        let mut powder_mat = Material::textured(
            Maps {
                albedo: Some(powder_tex),
                ..Maps::NONE
            },
            0.94,
            0.0,
        );
        // Backlit snow aerosol scattering glow through thin suspended snow edges.
        powder_mat.transmission_diffuse = 0.65;
        scene.add_node(powder_mesh, Mat4::IDENTITY, powder_mat);

        let chalet_mat = Material::textured(
            Maps {
                albedo: Some(chalet_tex),
                ..Maps::NONE
            },
            0.78,
            0.0,
        );
        scene.add_node(chalets_mesh, Mat4::IDENTITY, chalet_mat);

        bake_terrain_texture(&mut scene, terrain_tex, kind, &field);
        apply_alpine_lighting(&mut scene);
        update_powder_medium(&mut scene, &field);

        let mut view = Self {
            kind,
            field,
            slab_depth_m,
            berm_count,
            scene,
            camera: preset_camera(kind),
            terrain_tex,
            terrain_mesh,
            powder_mesh,
            chalets_mesh,
            mesh_version: 1,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
        };
        view.refresh_readouts();
        Ok(view)
    }

    /// Steps the avalanche simulation forward by `dt_s` seconds and refreshes
    /// dynamic meshes, terrain texture, volumetric fog bounds, and readouts.
    pub fn step_seconds(&mut self, dt_s: f64) {
        if !(dt_s.is_finite() && dt_s > 0.0) {
            return;
        }
        let mut rem = dt_s.min(20.0);
        while rem > 1.0e-6 {
            let chunk = rem.min(0.25);
            self.field.step(Seconds(chunk));
            rem -= chunk;
        }
        self.rebuild_visuals();
    }

    /// Updates Voellmy friction `mu`, turbulent drag `xi`, slab depth, and
    /// basal entrainment toggle.
    pub fn set_params(
        &mut self,
        mu: f64,
        xi: f64,
        slab_depth_m: f64,
        entrainment_on: bool,
    ) -> Result<(), AvalancheError> {
        let mut p = self.field.state().params;
        p.mu = clamp_f64(mu, 0.05, 0.85);
        p.xi = clamp_f64(xi, 120.0, 4000.0);
        p.entrainment_rate = if entrainment_on {
            self.kind.default_params().entrainment_rate.max(0.014)
        } else {
            0.0
        };
        // Low-friction dry snow generates strong powder clouds; high-friction wet/rock/berm suppress them.
        p.powder_entrainment = match self.kind {
            PresetKind::Rock | PresetKind::Berm => 0.0,
            _ => clamp_f64((0.32 - p.mu) * 1.45, 0.0, 0.28),
        };
        self.field.set_params(p)?;
        self.slab_depth_m = clamp_f64(slab_depth_m, 0.5, 6.0);
        self.refresh_readouts();
        Ok(())
    }

    /// Triggers a fresh slab fracture release at world coordinates `(x_m, z_m)`.
    pub fn trigger_slab_at(&mut self, x_m: f64, z_m: f64) {
        self.field.apply(AvalancheInput::ReleaseSlab {
            center_x: x_m,
            center_z: z_m,
            radius_x: 38.0,
            radius_z: 56.0,
            depth_m: self.slab_depth_m,
        });
        self.rebuild_visuals();
    }

    /// Raises a V-shaped earth deflection berm pointing upslope at `(x_m, z_m)`.
    pub fn place_berm_at(&mut self, x_m: f64, z_m: f64) {
        self.field.apply(AvalancheInput::AddBerm {
            apex_x: x_m,
            apex_z: z_m,
            height_m: 32.0,
            arm_length_m: 112.0,
            half_angle_rad: 0.56,
            width_m: 13.5,
        });
        self.berm_count += 1;
        self.rebuild_visuals();
    }

    /// Handles a 3D viewport click at pixel `(px, py)` via ray-picking:
    /// `mode == 0` triggers a fresh slab fracture; `mode == 1` places a V-shaped
    /// deflection berm. Returns `true` if the ray intersected the terrain.
    pub fn handle_click(&mut self, px: f64, py: f64, width: f64, height: f64, mode: u32) -> bool {
        let Some((wx, wz)) = pick_terrain(&self.camera, &self.field, px, py, width, height) else {
            return false;
        };
        if mode == 1 {
            self.place_berm_at(wx, wz);
        } else {
            self.trigger_slab_at(wx, wz);
        }
        true
    }

    /// Sets orbit camera angles (radians) and distance.
    pub fn set_camera(&mut self, yaw: f64, pitch: f64, distance: f64) {
        if yaw.is_finite() {
            self.camera.yaw = yaw;
        }
        if pitch.is_finite() {
            self.camera.pitch = clamp_f64(pitch, 0.12, 1.38);
        }
        if distance.is_finite() && distance > 2.0 {
            self.camera.distance = clamp_f64(distance, 6.0, 42.0);
        }
    }

    fn rebuild_visuals(&mut self) {
        if let Some(slot) = self.scene.meshes.get_mut(self.terrain_mesh.0 as usize) {
            *slot = build_terrain_mesh(&self.field, self.kind);
        }
        if let Some(slot) = self.scene.meshes.get_mut(self.powder_mesh.0 as usize) {
            *slot = build_powder_cloud_mesh(&self.field);
        }
        if let Some(slot) = self.scene.meshes.get_mut(self.chalets_mesh.0 as usize) {
            *slot = build_chalets_mesh(&self.field);
        }
        bake_terrain_texture(&mut self.scene, self.terrain_tex, self.kind, &self.field);
        update_powder_medium(&mut self.scene, &self.field);
        self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
        self.refresh_readouts();
    }

    fn refresh_readouts(&mut self) {
        format_readouts(
            self.kind,
            &self.field,
            self.slab_depth_m,
            self.berm_count,
            &mut self.text,
        );
    }

    /// Encodes one WebGL2 draw-command buffer frame for viewport `width × height`.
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

    /// Pointer to the encoded command buffer words.
    pub fn commands_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }

    /// Pointer to the UTF-8 JSON readout buffer.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    /// Byte length of the UTF-8 JSON readout buffer.
    pub fn text_len(&self) -> usize {
        self.text.len()
    }

    /// Monotonically increasing revision counter bumped on every mesh/texture rebuild.
    pub fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Bit-exact 64-bit FNV-1a state fingerprint from [`AvalancheField::fingerprint`].
    pub fn fingerprint(&self) -> u64 {
        self.field.fingerprint()
    }
}
