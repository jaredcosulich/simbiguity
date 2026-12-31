//! 3D PBR river canyon and dynamic water-surface scene orchestrator composing
//! `simbiguity-rivers`, `simbiguity-render`, and `simbiguity-sky`.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    attach_layered_ground, encode_frame, ClipmapConfig, CommandBuffer, FrameBuf, Look, Maps,
    Material, Mesh, MeshId, NodeId, OrbitCamera, Scene,
};

use crate::geometry::{build_water_mesh_into, compute_render_scale, RenderScale};
pub use crate::ground::apply_valley_lighting;
use crate::ground::{ClipmapBedCache, RiversGroundHeightfield};
use crate::scenes::{RiverScene, SceneKind};
use crate::texture_bake::{bake_river_textures_into, RiverTextureCache};
use crate::textures::{create_river_textures, update_submerged_history, RiverTextures};

/// Framing [`OrbitCamera`] tailored to each river preset so the canyon walls,
/// flood bore, hydraulic jump, or rain basin fill the 4:3 viewport cleanly.
pub fn preset_camera(kind: SceneKind) -> OrbitCamera {
    let (target, yaw, pitch, distance) = match kind {
        SceneKind::Valley => (Vec3::new(0.0, 1.5, 0.0), 0.55, 0.36, 19.5),
        SceneKind::DamBreak => (Vec3::new(0.2, 1.5, 0.0), 0.62, 0.34, 19.5),
        SceneKind::Weir => (Vec3::new(0.0, 1.3, 0.0), 0.42, 0.34, 18.5),
        SceneKind::Basin => (Vec3::new(0.0, 1.6, 0.0), 0.78, 0.40, 20.0),
    };
    OrbitCamera {
        target,
        distance,
        yaw,
        pitch,
        ..OrbitCamera::default()
    }
}

/// Interactive 3D shallow-water river showcase backed by `simbiguity-render`.
pub struct RiversView {
    /// Underlying shallow-water physics scene.
    pub sim: RiverScene,
    /// 3D PBR scene graph.
    pub scene: Scene,
    /// Orbitable viewport camera.
    pub camera: OrbitCamera,
    /// Reusable frame encoder scratch buffer.
    pub buf: FrameBuf,
    /// Encoded WebGL2 draw-command buffer.
    pub cmds: CommandBuffer,
    /// Terrain bed mesh handle.
    pub bed_mesh: MeshId,
    /// Terrain bed node handle.
    pub bed_node: NodeId,
    /// Dynamic water-surface mesh handle.
    pub water_mesh: MeshId,
    /// Dynamic water-surface node handle.
    pub water_node: NodeId,
    /// Dynamic PBR texture bundle.
    pub textures: RiverTextures,
    /// World-to-render coordinate scale.
    pub scale: RenderScale,
    /// Per-cell wet-bank history (`0..=1`) for receding floodplain sheen.
    pub max_submerged: Vec<f64>,
    /// When `true`, tint water by Froude regime instead of Beer-Lambert depth.
    pub froude_overlay: bool,
    water_mesh_version: u32,
    terrain_version: u32,
    texture_version: u32,
    synced_bed_generation: u64,
    water_surf_h: Vec<f64>,
    clipmap_cache: ClipmapBedCache,
    tex_cache: RiverTextureCache,
}

impl RiversView {
    /// Constructs a 3D PBR view around `sim` using `Look::realistic()` and
    /// physical sun/sky IBL.
    #[cold]
    #[inline(never)]
    pub fn new(sim: RiverScene) -> Self {
        let mut scene = Scene::new();
        Look::realistic().apply_to_scene(&mut scene);
        apply_valley_lighting(&mut scene);

        // Register 4x2 terrain material atlas on texture IDs 0, 1, 2 first.
        let clip_cfg = ClipmapConfig {
            grid_size: 32,
            levels: 4,
            base_spacing: 0.48,
            min_height: -2.5,
            max_height: 16.0,
        };
        attach_layered_ground(&mut scene, clip_cfg, 140.0, 0.56, 64, 128, 708);

        let st = sim.field.state();
        let w = st.width();
        let h = st.height();
        let dx = st.cell_size();
        let scale = compute_render_scale(w, h, dx, st.bed());
        let textures = create_river_textures(&mut scene, w as u32, h as u32);

        // Layered clipmap terrain replaces the legacy flat bed mesh; keep an
        // empty placeholder mesh/node so public handle fields stay valid with
        // zero draw cost.
        let bed_mesh = scene.add_mesh(Mesh::default());
        let mut water_surf_h = vec![0.0; w * h];
        let mut water_m = Mesh::default();
        let _ = build_water_mesh_into(
            &mut water_m,
            &mut water_surf_h,
            w,
            h,
            dx,
            st.bed(),
            st.depth(),
            &sim.vx,
            &sim.vz,
            sim.readouts[0],
            &scale,
        );
        let water_mesh = scene.add_mesh(water_m);
        scene.dynamic_meshes.push(water_mesh);

        let bed_mat = Material::textured(
            Maps {
                albedo: Some(textures.bed_albedo),
                metal_rough: Some(textures.bed_orm),
                ..Maps::NONE
            },
            1.0,
            0.0,
        );
        let bed_node = scene.add_node(bed_mesh, Mat4::IDENTITY, bed_mat);

        let water_mat = Material::textured(
            Maps {
                albedo: Some(textures.water_albedo),
                metal_rough: Some(textures.water_orm),
                ..Maps::NONE
            },
            1.0,
            0.0,
        );
        let water_node = scene.add_node(water_mesh, Mat4::IDENTITY, water_mat);

        let mut max_submerged = vec![0.0; w * h];
        update_submerged_history(&mut max_submerged, st.depth(), 1.0);
        let mut tex_cache = RiverTextureCache::new(textures, w, h);
        let _ = bake_river_textures_into(
            &mut scene,
            textures,
            &sim,
            &max_submerged,
            false,
            true,
            false,
            &mut tex_cache,
        );

        let synced_bed_generation = sim.bed_generation;
        let camera = preset_camera(sim.kind);
        let mut view = Self {
            sim,
            scene,
            camera,
            buf: FrameBuf::new(),
            cmds: CommandBuffer::new(),
            bed_mesh,
            bed_node,
            water_mesh,
            water_node,
            textures,
            scale,
            max_submerged,
            froude_overlay: false,
            water_mesh_version: 1,
            terrain_version: 1,
            texture_version: 1,
            synced_bed_generation,
            water_surf_h,
            clipmap_cache: ClipmapBedCache::new(),
            tex_cache,
        };
        view.rebuild_clipmap_full();
        view
    }

    fn next_version(&self) -> u32 {
        self.mesh_version().wrapping_add(1).max(1)
    }

    #[cold]
    #[inline(never)]
    fn rebuild_clipmap_full(&mut self) {
        let hf = RiversGroundHeightfield {
            sim: &self.sim,
            max_submerged: &self.max_submerged,
            scale: self.scale,
        };
        if let Some(t) = self.scene.terrain.as_mut() {
            t.clipmap.invalidate();
            t.clipmap.update_layered(0.0, 0.0, &hf);
            self.clipmap_cache.rebuild(&t.clipmap, &hf);
        }
    }

    /// Rebuilds only the visual assets affected by the last simulation step or
    /// parameter edit: water surface in place, bed-gated terrain clipmap
    /// heights (with incremental layer-weight updates when the bed is
    /// unchanged), and hash-gated dynamic PBR textures.
    #[inline(never)]
    pub fn rebuild_visuals(&mut self) {
        let bed_dirty = self.sim.bed_generation != self.synced_bed_generation;
        let st = self.sim.field.state();
        let w = st.width();
        let h = st.height();
        let dx = st.cell_size();

        update_submerged_history(&mut self.max_submerged, st.depth(), 0.992);

        let water_changed =
            if let Some(slot) = self.scene.meshes.get_mut(self.water_mesh.0 as usize) {
                build_water_mesh_into(
                    slot,
                    &mut self.water_surf_h,
                    w,
                    h,
                    dx,
                    st.bed(),
                    st.depth(),
                    &self.sim.vx,
                    &self.sim.vz,
                    self.sim.readouts[0],
                    &self.scale,
                )
            } else {
                false
            };

        if bed_dirty {
            self.rebuild_clipmap_full();
            self.synced_bed_generation = self.sim.bed_generation;
        } else if let Some(t) = self.scene.terrain.as_mut() {
            let _ =
                self.clipmap_cache
                    .update_weights(&mut t.clipmap, &self.sim, &self.max_submerged);
        }

        let tex_changed = bake_river_textures_into(
            &mut self.scene,
            self.textures,
            &self.sim,
            &self.max_submerged,
            self.froude_overlay,
            bed_dirty,
            false,
            &mut self.tex_cache,
        );

        let next = self.next_version();
        if water_changed {
            self.water_mesh_version = next;
        }
        if bed_dirty {
            self.terrain_version = next;
        }
        if tex_changed {
            self.texture_version = next;
        }
    }

    /// Forces a full non-incremental visual rebuild (fresh water mesh, full
    /// clipmap invalidation + height/layer rebuild, full texture rebake, and
    /// terrain re-send). Used as the bit-identity reference baseline in tests.
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn force_full_rebuild_visuals(&mut self) {
        let st = self.sim.field.state();
        let w = st.width();
        let h = st.height();
        let dx = st.cell_size();

        update_submerged_history(&mut self.max_submerged, st.depth(), 0.992);

        let water_m = crate::geometry::build_water_mesh(
            w,
            h,
            dx,
            st.bed(),
            st.depth(),
            &self.sim.vx,
            &self.sim.vz,
            self.sim.readouts[0],
            &self.scale,
        );
        if let Some(slot) = self.scene.meshes.get_mut(self.water_mesh.0 as usize) {
            *slot = water_m;
        }
        self.rebuild_clipmap_full();
        self.buf.terrain_sent = None;
        self.synced_bed_generation = self.sim.bed_generation;

        crate::textures::bake_river_textures(
            &mut self.scene,
            self.textures,
            &self.sim,
            &self.max_submerged,
            self.froude_overlay,
        );
        let next = self.next_version();
        self.water_mesh_version = next;
        self.terrain_version = next;
        self.texture_version = next;
    }

    /// Switches between Beer-Lambert depth shading (`false`) and Froude regime
    /// shading (`true`), rebaking water textures immediately.
    pub fn set_overlay(&mut self, froude_overlay: bool) {
        if self.froude_overlay != froude_overlay {
            self.froude_overlay = froude_overlay;
            let tex_changed = bake_river_textures_into(
                &mut self.scene,
                self.textures,
                &self.sim,
                &self.max_submerged,
                self.froude_overlay,
                false,
                true,
                &mut self.tex_cache,
            );
            if tex_changed {
                self.texture_version = self.next_version();
            }
        }
    }

    /// Encodes one 3D WebGL2 command buffer frame for viewport `width × height`.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        encode_frame(
            &self.scene,
            &self.camera,
            width.max(1),
            height.max(1),
            &mut self.buf,
            &mut self.cmds,
        );
        self.cmds.words().len()
    }

    /// Monotonically increasing revision counter bumped whenever any mesh,
    /// terrain heightfield, or texture changes (the maximum of the three
    /// per-asset versions).
    pub fn mesh_version(&self) -> u32 {
        self.water_mesh_version
            .max(self.terrain_version)
            .max(self.texture_version)
    }

    /// Revision counter bumped only when the dynamic water-surface mesh bytes
    /// change.
    pub fn water_mesh_version(&self) -> u32 {
        self.water_mesh_version
    }

    /// Revision counter bumped only when terrain bed elevations change
    /// (scene creation, dam breach, or weir height edit).
    pub fn terrain_version(&self) -> u32 {
        self.terrain_version
    }

    /// Revision counter bumped only when any dynamic PBR texture's baked byte
    /// hash changes.
    pub fn texture_version(&self) -> u32 {
        self.texture_version
    }

    /// Bit-exact 64-bit FNV-1a fingerprint over bed, depth, and Froude fields
    /// for native-vs-WASM determinism checks.
    pub fn fingerprint(&self) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |acc: &mut u64, v: f64| {
            let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
            *acc ^= bits;
            *acc = acc.wrapping_mul(0x0000_0100_0000_01b3);
        };
        let st = self.sim.field.state();
        for &v in st.bed() {
            mix(&mut hash, v);
        }
        for &v in st.depth() {
            mix(&mut hash, v);
        }
        for &v in &self.sim.froude {
            mix(&mut hash, v);
        }
        hash
    }
}
