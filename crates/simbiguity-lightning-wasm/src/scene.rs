//! Photorealistic 3D nocturnal storm lightning scene orchestrator for `simbiguity-lightning-wasm`.
//!
//! Couples `simbiguity-lightning`'s 3D dielectric breakdown solver (`LaplaceGrid3d`)
//! and `box_counting_dimension_3d` directly to `simbiguity-render`'s HDR dual-filter
//! bloom, rain-wet PBR surfaces (`wet_material`), volumetric storm clouds
//! (`CloudLayer` + `CloudNoiseVolume`), atmospheric rain haze (`Medium::fog`),
//! soft shadows, and CIE mesopic night adaptation.

use alloc::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_lightning::{box_counting_dimension_3d, Discharge, LightningError};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::clouds::{CloudLayer, CloudNoiseVolume, CLOUD_VOLUME_SIZE};
use simbiguity_render::rain::wetness;
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, LensPreset, Look, LookFlags, Material, MeshId, NodeId,
    OrbitCamera, Scene, TextureId,
};

pub use crate::bolt::{
    build_3d_bolt_geometry, build_3d_discharge, build_3d_discharge_initial, BoltGeometry, GRID3D_D,
    GRID3D_H, GRID3D_W,
};
pub use crate::geometry::valley_elevation;
pub use crate::lighting::{flash_envelope, plasma_core_color, STORM_CLOUD_BASE_M};

use crate::bolt::build_lichtenberg_bolt_geometry;
use crate::geometry::build_copper_ring_mesh;
use crate::lighting::{
    apply_storm_lighting, apply_workshop_lighting, build_night_ibl, default_camera,
};
use crate::scene_growth::attach_bolt_nodes;
use crate::scenes::{LightningScene, SceneKind};
use crate::stages::{
    populate_eta_stage, populate_lichtenberg_table, populate_rod_scene, populate_storm_village,
};
use crate::textures::build_potential_texture;

/// Deterministic seed for the 3D Perlin–Worley thundercloud volume.
const STORM_CLOUD_SEED: u64 = 0x570A_1168_7001;

/// Interactive 3D photorealistic nocturnal storm lightning renderer backed by
/// `simbiguity-render` and `simbiguity-lightning`'s 3D `LaplaceGrid3d` solver.
pub struct LightningRender {
    /// Active 3D PBR + volumetric cloud + HDR bloom scene.
    pub scene: Scene,
    /// Orbitable perspective camera.
    pub camera: OrbitCamera,
    /// Active preset kind.
    pub kind: SceneKind,
    /// 3D dielectric breakdown discharge (`LaplaceGrid3d`) for `Storm`, `Rod`, and `Eta`.
    pub discharge_3d: Option<Discharge>,
    /// 3D box-counting fractal dimension of `discharge_3d`.
    pub fractal_dim_3d: f64,
    /// Coefficient of determination `R²` of the 3D box-counting fit.
    pub fractal_r2_3d: f64,
    /// Deterministic 3D Perlin–Worley volumetric storm cloud noise volume.
    pub cloud_volume: CloudNoiseVolume,
    /// Active volumetric cumulonimbus storm cloud layer.
    pub cloud_layer: CloudLayer,
    bolt_core_node: NodeId,
    bolt_branch_node: NodeId,
    bolt_halo_node: NodeId,
    pub(crate) bolt_core_mesh: MeshId,
    pub(crate) bolt_branch_mesh: MeshId,
    pub(crate) bolt_halo_mesh: MeshId,
    pub(crate) growth_3d_max_steps: usize,
    /// Whether the 3D discharge has completed incremental growth.
    pub growth_3d_done: bool,
    thunder_ring_node: Option<NodeId>,
    bolt_top_y: f64,
    pub(crate) field_tex: TextureId,
    field_node: Option<NodeId>,
    pub(crate) light_anchors: Vec<Vec3>,
    /// Number of 3D bolt segments in the active bolt mesh.
    pub bolt_segment_count: usize,
    /// Number of dynamic return-stroke point lights active in `scene.lights`.
    pub active_flash_lights: usize,
    /// Elapsed time (seconds) since the return stroke ignited.
    pub flash_time_s: f64,
    /// Current flash intensity scalar (`0..=1`) applied to lights, clouds, and plasma.
    pub flash_intensity: f64,
    /// Whether the rolling-sphere 3D envelope is displayed.
    pub show_sphere: bool,
    /// Whether the electrostatic potential `φ` curtain is displayed.
    pub show_field: bool,
    pub(crate) sustain_floor: f64,
    time_s: f64,
    frame_index: u32,
    ibl_version: u64,
    pub(crate) mesh_version: u32,
    pub(crate) texture_version: u32,
    /// Reusable frame scratch buffer.
    pub buf: FrameBuf,
    /// Encoded WebGL2 draw-command buffer.
    pub out: CommandBuffer,
}

impl LightningRender {
    /// Constructs a full photorealistic 3D scene from `ls` and the current view flags.
    pub fn build(
        ls: &LightningScene,
        show_sphere: bool,
        show_field: bool,
    ) -> Result<Self, LightningError> {
        let cloud_volume = CloudNoiseVolume::generate(STORM_CLOUD_SEED, CLOUD_VOLUME_SIZE);
        let mut render = Self {
            scene: Scene::new(),
            camera: default_camera(ls.kind),
            kind: ls.kind,
            discharge_3d: None,
            fractal_dim_3d: 1.75,
            fractal_r2_3d: 0.99,
            cloud_volume,
            cloud_layer: CloudLayer::clear(),
            bolt_core_node: NodeId(0),
            bolt_branch_node: NodeId(0),
            bolt_halo_node: NodeId(0),
            bolt_core_mesh: MeshId(0),
            bolt_branch_mesh: MeshId(0),
            bolt_halo_mesh: MeshId(0),
            growth_3d_max_steps: 1500,
            growth_3d_done: true,
            thunder_ring_node: None,
            bolt_top_y: 132.0,
            field_tex: TextureId(0),
            field_node: None,
            light_anchors: Vec::new(),
            bolt_segment_count: 0,
            active_flash_lights: 0,
            flash_time_s: 0.015,
            flash_intensity: 1.0,
            show_sphere,
            show_field,
            sustain_floor: 0.72,
            time_s: 0.0,
            frame_index: 0,
            ibl_version: 1,
            mesh_version: 1,
            texture_version: 1,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
        };
        render.rebuild_scene(ls, true)?;
        Ok(render)
    }

    /// Rebuilds the 3D scene geometry, 3D `LaplaceGrid3d` bolt, materials, and lighting.
    pub fn rebuild_scene(
        &mut self,
        ls: &LightningScene,
        reset_camera: bool,
    ) -> Result<(), LightningError> {
        self.kind = ls.kind;
        if reset_camera {
            self.camera = default_camera(ls.kind);
            self.buf.taa.reset();
        }

        let (bolt, field_tex_data) = if ls.kind == SceneKind::Lichtenberg {
            self.discharge_3d = None;
            self.growth_3d_max_steps = 0;
            self.growth_3d_done = ls.growth_done;
            let st = ls.discharge.state();
            let world_span = (st.width.saturating_sub(1) as f64) * st.cell_size;
            let bolt = build_lichtenberg_bolt_geometry(&st.segments, world_span, ls.seed);
            let tex = build_potential_texture(&ls.discharge);
            (bolt, tex)
        } else if !ls.growth_done {
            let (d3, max_steps) =
                build_3d_discharge_initial(ls.kind, ls.eta, ls.seed, ls.rod_height)?;
            self.growth_3d_max_steps = max_steps;
            self.growth_3d_done = false;
            self.fractal_dim_3d = 1.75;
            self.fractal_r2_3d = 0.0;
            let bolt = build_3d_bolt_geometry(&d3, ls.kind, ls.seed);
            let tex = build_potential_texture(&d3);
            self.discharge_3d = Some(d3);
            (bolt, tex)
        } else {
            let d3 = build_3d_discharge(ls.kind, ls.eta, ls.seed, ls.rod_height)?;
            let cells = d3.discharge_cells_3d();
            let (dim, r2) = match box_counting_dimension_3d(&cells) {
                Ok(res) => (res.dimension, res.r_squared),
                Err(_) => (1.75, 0.0),
            };
            self.fractal_dim_3d = dim;
            self.fractal_r2_3d = r2;
            self.growth_3d_max_steps = 0;
            self.growth_3d_done = true;
            let bolt = build_3d_bolt_geometry(&d3, ls.kind, ls.seed);
            let tex = build_potential_texture(&d3);
            self.discharge_3d = Some(d3);
            (bolt, tex)
        };

        let mut scene = Scene::new();
        Look::teaching(
            LookFlags::ALL
                .without_probes()
                .without_camera_effects()
                .without_ao()
                .without_reflections()
                .without_contact_shadows(),
        )
        .apply_to_scene(&mut scene);
        LensPreset::NightFast.apply(&mut scene.post);
        scene.post.glow = 0.24;
        scene.post.vision = ls.kind != SceneKind::Lichtenberg;
        scene.post.taa = false;

        let storm_wet = wetness(14.0);
        let field_tex = scene.add_texture(field_tex_data);
        self.field_tex = field_tex;

        self.field_node = match ls.kind {
            SceneKind::Storm => populate_storm_village(
                &mut scene,
                ls,
                storm_wet,
                self.show_sphere,
                self.show_field,
                field_tex,
            ),
            SceneKind::Rod => populate_rod_scene(
                &mut scene,
                ls,
                storm_wet,
                self.show_sphere,
                self.show_field,
                field_tex,
            ),
            SceneKind::Eta => populate_eta_stage(&mut scene, storm_wet, self.show_field, field_tex),
            SceneKind::Lichtenberg => {
                populate_lichtenberg_table(&mut scene, self.show_field, field_tex)
            }
        };

        self.bolt_segment_count = bolt.segment_count;
        self.light_anchors = bolt.light_anchors;
        let ((core_node, branch_node, halo_node), (core_mesh, branch_mesh, halo_mesh)) =
            attach_bolt_nodes(&mut scene, bolt.core, bolt.branches, bolt.halo, ls.kind);

        // Translucent 3D acoustic thunder propagation ring on the valley ground for Storm.
        let thunder_ring_node = if ls.kind == SceneKind::Storm {
            let ring_mesh = scene.add_mesh(build_copper_ring_mesh(1.0, 0.035, 0.0));
            Some(scene.add_node(
                ring_mesh,
                Mat4::translation(Vec3::new(0.0, -500.0, 0.0)),
                Material::glow([0.42, 0.72, 1.0], 0.0),
            ))
        } else {
            None
        };

        self.scene = scene;
        self.bolt_core_node = core_node;
        self.bolt_branch_node = branch_node;
        self.bolt_halo_node = halo_node;
        self.bolt_core_mesh = core_mesh;
        self.bolt_branch_mesh = branch_mesh;
        self.bolt_halo_mesh = halo_mesh;
        self.thunder_ring_node = thunder_ring_node;
        self.bolt_top_y = match ls.kind {
            SceneKind::Storm => 132.0,
            SceneKind::Rod => 96.0,
            SceneKind::Eta => 94.5,
            SceneKind::Lichtenberg => 0.0238,
        };

        if !self.growth_3d_done || !ls.growth_done {
            self.flash_time_s = -0.18;
            self.sustain_floor = 0.0;
            self.apply_flash_lighting(0.25);
        } else {
            self.flash_time_s = 0.015;
            self.sustain_floor = 0.72;
            self.apply_flash_lighting(1.0);
        }

        self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
        self.texture_version = self.texture_version.wrapping_add(1).max(1);
        Ok(())
    }

    /// Updates dynamic return-stroke point lights, bolt plasma emissive strength,
    /// overhead storm cloud flash illumination, and atmospheric mist for `flash` (`0..=1`).
    pub fn apply_flash_lighting(&mut self, flash: f64) {
        let f = flash.clamp(0.0, 1.0);
        self.flash_intensity = f;
        let is_wood = self.kind == SceneKind::Lichtenberg;

        let core_scale = if is_wood { 10.0 } else { 13.5 };
        let branch_scale = if is_wood { 5.2 } else { 5.6 };
        let halo_scale = if is_wood { 1.1 } else { 1.15 };
        let emissive_floor = if is_wood { 0.35 } else { 0.08 };
        let ef = emissive_floor + (1.0 - emissive_floor) * f;

        let is_leader = self.flash_time_s < 0.0;
        let bolt_xform = if is_leader && self.growth_3d_done {
            let frac = ((self.flash_time_s + 0.18) / 0.18).clamp(0.08, 1.0);
            if is_wood {
                Mat4::scale(Vec3::new(frac, 1.0, frac))
            } else {
                Mat4::translation(Vec3::new(0.0, self.bolt_top_y * (1.0 - frac), 0.0))
                    * Mat4::scale(Vec3::new(1.0, frac, 1.0))
            }
        } else {
            Mat4::IDENTITY
        };

        if let Some(node) = self.scene.nodes.get_mut(self.bolt_core_node.0) {
            node.transform = bolt_xform;
            node.material.emissive = if is_leader {
                3.5
            } else {
                (core_scale * ef) as f32
            };
        }
        if let Some(node) = self.scene.nodes.get_mut(self.bolt_branch_node.0) {
            node.transform = bolt_xform;
            node.material.emissive = if is_leader {
                2.4
            } else {
                (branch_scale * ef) as f32
            };
        }
        if let Some(node) = self.scene.nodes.get_mut(self.bolt_halo_node.0) {
            node.transform = bolt_xform;
            node.material.emissive = if is_leader {
                0.45
            } else {
                (halo_scale * ef) as f32
            };
        }

        // Update 3D acoustic thunder propagation ring expanding at c = 343 m/s.
        if let Some(ring_id) = self.thunder_ring_node {
            if let Some(node) = self.scene.nodes.get_mut(ring_id.0) {
                if self.flash_time_s > 0.025 && self.flash_time_s < 1.25 {
                    let radius = (self.flash_time_s * 343.0).clamp(2.0, 260.0);
                    let fade = (1.0 - self.flash_time_s / 1.25).clamp(0.0, 1.0);
                    node.transform = Mat4::translation(Vec3::new(0.0, 1.4, 0.0))
                        * Mat4::scale(Vec3::new(radius, 1.0, radius));
                    node.material.emissive = (1.4 * fade) as f32;
                } else {
                    node.transform = Mat4::translation(Vec3::new(0.0, -500.0, 0.0));
                    node.material.emissive = 0.0;
                }
            }
        }

        self.scene.lights.clear();
        self.scene.shadows.clear();
        let flash_light_count = if is_wood {
            apply_workshop_lighting(&mut self.scene, &self.light_anchors, f)
        } else {
            let (cloud_layer, count) = apply_storm_lighting(
                &mut self.scene,
                self.kind,
                &self.light_anchors,
                f,
                self.time_s,
                self.frame_index,
            );
            self.cloud_layer = cloud_layer;
            count
        };

        self.active_flash_lights = flash_light_count;
        self.ibl_version = self.ibl_version.wrapping_add(1).max(1);
        self.scene.sky_ibl = Some(build_night_ibl(f, is_wood, self.ibl_version));
    }

    /// Sets the explicit elapsed return-stroke flash time (seconds) and evaluates
    /// the raw physical flash decay curve (negative values `[-0.18, 0)` drive
    /// stepped-leader descent before return-stroke contact at `t = 0`).
    pub fn set_flash_time(&mut self, time_s: f64) {
        self.flash_time_s = if time_s.is_finite() {
            time_s.clamp(-0.18, 1.0e6)
        } else {
            0.0
        };
        self.sustain_floor = 0.0;
        let f = flash_envelope(self.flash_time_s);
        self.apply_flash_lighting(f);
    }

    /// Advances cloud wind drift, stepped-leader descent, return-stroke decay,
    /// and 3D thunder-ring propagation by `dt_s` seconds.
    pub fn tick(&mut self, dt_s: f64) {
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        let dt = dt_s.min(0.25);
        self.time_s += dt;
        self.flash_time_s += dt;
        let level = if self.flash_time_s < 0.0 {
            0.0
        } else {
            flash_envelope(self.flash_time_s).max(self.sustain_floor)
        };
        self.apply_flash_lighting(level);
    }

    /// Updates rolling-sphere and potential-field overlay flags and rebuilds if changed.
    pub fn set_view_flags(
        &mut self,
        ls: &LightningScene,
        show_sphere: bool,
        show_field: bool,
    ) -> Result<(), LightningError> {
        if self.show_sphere == show_sphere && self.show_field == show_field {
            return Ok(());
        }
        self.show_sphere = show_sphere;
        self.show_field = show_field;
        self.rebuild_scene(ls, false)
    }

    /// Current monotonically increasing mesh version counter.
    pub const fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Current monotonically increasing texture version counter.
    pub const fn texture_version(&self) -> u32 {
        self.texture_version
    }

    /// Encodes one WebGL2 draw-command buffer frame for viewport `width × height`.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        self.frame_index = self.frame_index.wrapping_add(1);
        self.cloud_layer.frame_index = self.frame_index;
        if let Some(c) = self.scene.clouds.as_mut() {
            c.frame_index = self.frame_index;
        }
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
}
