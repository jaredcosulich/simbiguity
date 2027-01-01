//! 3D PBR alpine avalanche showcase scene composing `simbiguity-avalanche`,
//! `simbiguity-render` (`Look::realistic()`, cascaded `Shadow`, `SkyIbl`,
//! `Medium::fog` + `DensityVolume`), and `simbiguity-sky`.

use std::string::String;

use simbiguity_avalanche::{AvalancheError, AvalancheField, AvalancheInput};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float::clamp_f64;
use simbiguity_math::Mat4;
use simbiguity_render::{
    attach_layered_ground, encode_frame, ClipmapConfig, CommandBuffer, FrameBuf, Look, Maps,
    Material, MeshId, OrbitCamera, Scene, TextureId,
};

use crate::geometry::{build_chalets_mesh, build_chalets_mesh_into};
use crate::ground::AvalancheGroundHeightfield;
use crate::lighting::{apply_alpine_lighting, update_powder_medium};
use crate::pick::pick_terrain;
use crate::powder_mesh::{build_powder_cloud_mesh, build_powder_cloud_mesh_into};
use crate::presets::{apply_field_params, build_preset_field, preset_camera, PresetKind};
use crate::readouts::{format_readouts, BlockTracker};
use crate::terrain_tex_cache::TerrainTextureCache;
use crate::textures::create_scene_textures;
use crate::visual_cache::{VisualDiff, VisualInputCache};

/// Advances both the avalanche field and Coulomb block tracker in 0.25 s chunks.
fn step_field_and_tracker(field: &mut AvalancheField, tracker: &mut BlockTracker, total_s: f64) {
    let mut rem = total_s;
    while rem > 1.0e-6 {
        let chunk = rem.min(0.25);
        field.step(Seconds(chunk));
        tracker.step(field, chunk);
        rem -= chunk;
    }
}
#[cold]
#[inline(never)]
fn init_scene_meshes(
    scene: &mut Scene,
    field: &AvalancheField,
    powder_tex: TextureId,
    chalet_tex: TextureId,
) -> (MeshId, MeshId) {
    let powder_mesh = scene.add_mesh(build_powder_cloud_mesh(field));
    let chalets_mesh = scene.add_mesh(build_chalets_mesh(field));
    scene.dynamic_meshes.push(powder_mesh);
    scene.dynamic_meshes.push(chalets_mesh);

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

    (powder_mesh, chalets_mesh)
}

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
    pub(crate) terrain_tex: TextureId,
    pub(crate) powder_mesh: MeshId,
    pub(crate) chalets_mesh: MeshId,
    pub(crate) mesh_version: u32,
    pub(crate) texture_version: u32,
    pub(crate) visual_cache: VisualInputCache,
    pub(crate) tex_cache: TerrainTextureCache,
    pub(crate) block_tracker: BlockTracker,
    pub(crate) buf: FrameBuf,
    out: CommandBuffer,
    text: String,
}

impl AvalancheView {
    /// Constructs a preset showcase scene warmed to its default showcase time.
    pub fn new(kind: PresetKind) -> Result<Self, AvalancheError> {
        let slab_depth_m = kind.default_slab_depth();
        Self::build_view(
            kind,
            slab_depth_m,
            None,
            kind.default_warmup_s(),
            45.0,
            false,
        )
    }

    /// Constructs a preset showcase scene at a custom initial warmup time `warmup_s`
    /// and slab thickness `slab_depth_m`.
    pub fn with_initial(
        kind: PresetKind,
        slab_depth_m: f64,
        warmup_s: f64,
    ) -> Result<Self, AvalancheError> {
        let slab = clamp_f64(slab_depth_m, 0.5, 6.0);
        Self::build_view(kind, slab, None, warmup_s.max(0.0), 45.0, false)
    }

    /// Constructs a preset showcase scene with custom rheology (`mu`, `xi`,
    /// `entrainment_on`) and initial `slab_depth_m`, warming the field by up to
    /// `20.0` seconds before performing a single visual bake.
    #[cold]
    #[inline(never)]
    pub fn warmed(
        kind: PresetKind,
        slab_depth_m: f64,
        mu: f64,
        xi: f64,
        entrainment_on: bool,
        warmup_s: f64,
    ) -> Result<Self, AvalancheError> {
        let slab = clamp_f64(slab_depth_m, 0.5, 6.0);
        Self::build_view(
            kind,
            slab,
            Some((mu, xi, entrainment_on)),
            warmup_s,
            20.0,
            true,
        )
    }

    #[cold]
    #[inline(never)]
    fn build_view(
        kind: PresetKind,
        slab_depth_m: f64,
        custom_params: Option<(f64, f64, bool)>,
        warmup_s: f64,
        max_warmup_s: f64,
        freeze_if_arrested: bool,
    ) -> Result<Self, AvalancheError> {
        let (mut field, berm_count) = build_preset_field(kind, slab_depth_m, 0.0)?;
        let mut block_tracker = BlockTracker::from_field(&field);
        if let Some((mu, xi, entrainment_on)) = custom_params {
            apply_field_params(&mut field, kind, mu, xi, entrainment_on)?;
        }
        let stepped = warmup_s.is_finite() && warmup_s > 0.0;
        if stepped {
            step_field_and_tracker(&mut field, &mut block_tracker, warmup_s.min(max_warmup_s));
        }
        let clump_time_s = if freeze_if_arrested && stepped && field.state().is_arrested {
            0.0
        } else {
            field.state().elapsed_s
        };
        Self::from_field(
            kind,
            field,
            slab_depth_m,
            berm_count,
            block_tracker,
            clump_time_s,
        )
    }

    #[cold]
    #[inline(never)]
    fn from_field(
        kind: PresetKind,
        field: AvalancheField,
        slab_depth_m: f64,
        berm_count: usize,
        block_tracker: BlockTracker,
        initial_clump_time_s: f64,
    ) -> Result<Self, AvalancheError> {
        let mut scene = Scene::new();
        Look::realistic().apply_to_scene(&mut scene);

        // Register 4x2 terrain material atlas on texture IDs 0, 1, 2 first.
        let clip_cfg = ClipmapConfig {
            grid_size: 36,
            levels: 5,
            base_spacing: 0.44,
            min_height: -4.0,
            max_height: 28.0,
        };
        attach_layered_ground(&mut scene, clip_cfg, 260.0, 0.50, 64, 128, 703);

        let (terrain_tex, powder_tex, chalet_tex) = create_scene_textures(&mut scene);
        let (powder_mesh, chalets_mesh) =
            init_scene_meshes(&mut scene, &field, powder_tex, chalet_tex);

        {
            let hf = AvalancheGroundHeightfield {
                field: &field,
                kind,
                clump_time_s: initial_clump_time_s,
            };
            if let Some(t) = scene.terrain.as_mut() {
                t.clipmap.update_layered(0.0, 0.0, &hf);
            }
        }

        let tex_cache = TerrainTextureCache::build(kind, &field);
        tex_cache.bake_full(&mut scene, terrain_tex, kind, &field, initial_clump_time_s);
        apply_alpine_lighting(&mut scene);
        update_powder_medium(&mut scene, &field);
        let visual_cache = VisualInputCache::capture_with_clump_time(&field, initial_clump_time_s);

        let mut view = Self {
            kind,
            field,
            slab_depth_m,
            berm_count,
            scene,
            camera: preset_camera(kind),
            terrain_tex,
            powder_mesh,
            chalets_mesh,
            mesh_version: 1,
            texture_version: 1,
            visual_cache,
            tex_cache,
            block_tracker,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
        };
        view.refresh_readouts();
        Ok(view)
    }

    /// Advances only the underlying avalanche field by `dt_s` seconds in 0.25 s
    /// chunks without refreshing visual caches or scene artifacts.
    pub(crate) fn step_field_only(&mut self, dt_s: f64) -> bool {
        if !(dt_s.is_finite() && dt_s > 0.0) {
            return false;
        }
        step_field_and_tracker(&mut self.field, &mut self.block_tracker, dt_s.min(20.0));
        true
    }

    /// Steps the avalanche simulation forward by `dt_s` seconds and refreshes
    /// only the dynamic meshes, terrain clipmap regions, terrain texture pixels,
    /// volumetric fog bounds, and readouts whose inputs changed.
    pub fn step_seconds(&mut self, dt_s: f64) {
        if !self.step_field_only(dt_s) {
            return;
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
        apply_field_params(&mut self.field, self.kind, mu, xi, entrainment_on)?;
        self.slab_depth_m = clamp_f64(slab_depth_m, 0.5, 6.0);
        self.refresh_readouts();
        Ok(())
    }

    /// Triggers a fresh slab fracture release at world coordinates `(x_m, z_m)`.
    #[cfg_attr(target_arch = "wasm32", cold)]
    #[inline(never)]
    pub fn trigger_slab_at(&mut self, x_m: f64, z_m: f64) {
        self.field.apply(AvalancheInput::ReleaseSlab {
            center_x: x_m,
            center_z: z_m,
            radius_x: 38.0,
            radius_z: 56.0,
            depth_m: self.slab_depth_m,
        });
        self.block_tracker.reset_to_field(&self.field);
        self.visual_cache.invalidate();
        self.rebuild_visuals();
    }

    /// Raises a V-shaped earth deflection berm pointing upslope at `(x_m, z_m)`.
    #[cfg_attr(target_arch = "wasm32", cold)]
    #[inline(never)]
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
        self.block_tracker.reset_to_field(&self.field);
        self.visual_cache.invalidate();
        self.rebuild_visuals();
    }

    /// Handles a 3D viewport click at pixel `(px, py)` via ray-picking:
    /// `mode == 0` triggers a fresh slab fracture; `mode == 1` places a V-shaped
    /// deflection berm. Returns `true` if the ray intersected the terrain.
    #[cfg_attr(target_arch = "wasm32", cold)]
    #[inline(never)]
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
    #[cfg_attr(target_arch = "wasm32", cold)]
    #[inline(never)]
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

    fn sync_dynamic_meshes(&mut self, diff: &VisualDiff) -> bool {
        let mut mesh_changed = false;
        if diff.powder_mesh_changed {
            if let Some(slot) = self.scene.meshes.get_mut(self.powder_mesh.0 as usize) {
                build_powder_cloud_mesh_into(&self.field, slot);
                mesh_changed = true;
            }
        }
        if diff.chalets_mesh_changed {
            if let Some(slot) = self.scene.meshes.get_mut(self.chalets_mesh.0 as usize) {
                build_chalets_mesh_into(&self.field, slot);
                mesh_changed = true;
            }
        }
        mesh_changed
    }

    fn sync_terrain_clipmap(&mut self, diff: &VisualDiff, clump_time_s: f64) {
        if !diff.terrain_changed {
            return;
        }
        let hf = AvalancheGroundHeightfield {
            field: &self.field,
            kind: self.kind,
            clump_time_s,
        };
        if let Some(t) = self.scene.terrain.as_mut() {
            if diff.terrain_full_rebuild {
                t.clipmap.invalidate();
                t.clipmap.update_layered(0.0, 0.0, &hf);
                self.buf.terrain_sent = None;
            } else {
                let (r_min_x, r_min_z, r_max_x, r_max_z) = diff.render_dirty_rect();
                t.clipmap
                    .update_layered_region(r_min_x, r_min_z, r_max_x, r_max_z, &hf);
            }
        }
    }

    fn sync_terrain_texture(&mut self, diff: &VisualDiff, clump_time_s: f64) -> bool {
        if diff.tex_full_rebuild {
            self.tex_cache.rebuild(self.kind, &self.field);
            self.tex_cache.bake_full(
                &mut self.scene,
                self.terrain_tex,
                self.kind,
                &self.field,
                clump_time_s,
            )
        } else if diff.tex_changed {
            self.tex_cache.bake_dirty(
                &mut self.scene,
                self.terrain_tex,
                self.kind,
                &self.field,
                clump_time_s,
                self.visual_cache.dirty_tex_cells(),
                diff.t_bounds,
            )
        } else {
            false
        }
    }

    fn rebuild_visuals(&mut self) {
        let diff = self.visual_cache.diff_and_update(&self.field);
        let clump_time_s = self.visual_cache.clump_time_s();

        let mesh_changed = self.sync_dynamic_meshes(&diff);
        self.sync_terrain_clipmap(&diff, clump_time_s);
        let tex_changed = self.sync_terrain_texture(&diff, clump_time_s);
        if diff.powder_medium_changed {
            update_powder_medium(&mut self.scene, &self.field);
        }
        if mesh_changed {
            self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
        }
        if tex_changed {
            self.texture_version = self.texture_version.wrapping_add(1).max(1);
        }
        self.refresh_readouts();
    }

    pub(crate) fn refresh_readouts(&mut self) {
        format_readouts(
            self.kind,
            &self.field,
            self.slab_depth_m,
            self.berm_count,
            &self.block_tracker,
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

    /// Monotonically increasing revision counter bumped when dynamic meshes rebuild.
    pub fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Monotonically increasing revision counter bumped when the terrain texture changes.
    pub fn texture_version(&self) -> u32 {
        self.texture_version
    }

    /// Bit-exact 64-bit FNV-1a state fingerprint from [`AvalancheField::fingerprint`].
    pub fn fingerprint(&self) -> u64 {
        self.field.fingerprint()
    }
}
