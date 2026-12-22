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

use crate::geometry::{build_water_mesh, compute_render_scale, RenderScale};
pub use crate::ground::apply_valley_lighting;
use crate::ground::RiversGroundHeightfield;
use crate::scenes::{RiverScene, SceneKind};
use crate::textures::{
    bake_river_textures, create_river_textures, update_submerged_history, RiverTextures,
};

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
    mesh_version: u32,
}

impl RiversView {
    /// Constructs a 3D PBR view around `sim` using `Look::realistic()` and
    /// physical sun/sky IBL.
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
        let water_mesh = scene.add_mesh(build_water_mesh(
            w,
            h,
            dx,
            st.bed(),
            st.depth(),
            &sim.vx,
            &sim.vz,
            sim.readouts[0],
            &scale,
        ));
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
        {
            let hf = RiversGroundHeightfield {
                sim: &sim,
                max_submerged: &max_submerged,
                scale,
            };
            if let Some(t) = scene.terrain.as_mut() {
                t.clipmap.update_layered(0.0, 0.0, &hf);
            }
        }
        bake_river_textures(&mut scene, textures, &sim, &max_submerged, false);

        let camera = preset_camera(sim.kind);
        Self {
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
            mesh_version: 1,
        }
    }

    /// Rebuilds terrain/water meshes and dynamic wet-bank/foam textures after
    /// a simulation step or parameter edit.
    pub fn rebuild_visuals(&mut self) {
        let st = self.sim.field.state();
        let w = st.width();
        let h = st.height();
        let dx = st.cell_size();

        update_submerged_history(&mut self.max_submerged, st.depth(), 0.992);

        let water_m = build_water_mesh(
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
        {
            let hf = RiversGroundHeightfield {
                sim: &self.sim,
                max_submerged: &self.max_submerged,
                scale: self.scale,
            };
            if let Some(t) = self.scene.terrain.as_mut() {
                t.clipmap.invalidate();
                t.clipmap.update_layered(0.0, 0.0, &hf);
            }
            self.buf.terrain_sent = None;
        }

        bake_river_textures(
            &mut self.scene,
            self.textures,
            &self.sim,
            &self.max_submerged,
            self.froude_overlay,
        );
        self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
    }

    /// Switches between Beer-Lambert depth shading (`false`) and Froude regime
    /// shading (`true`), rebaking water textures immediately.
    pub fn set_overlay(&mut self, froude_overlay: bool) {
        if self.froude_overlay != froude_overlay {
            self.froude_overlay = froude_overlay;
            bake_river_textures(
                &mut self.scene,
                self.textures,
                &self.sim,
                &self.max_submerged,
                self.froude_overlay,
            );
            self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
        }
    }

    /// Ray-picks the terrain bed at screen pixel `(px, py)` inside a
    /// `width × height` viewport, returning the intersected grid cell `(ix, iz)`.
    pub fn pick_terrain_cell(
        &self,
        px: f64,
        py: f64,
        width: f64,
        height: f64,
    ) -> Option<(usize, usize)> {
        let ray = self.camera.ray(px, py, width.max(1.0), height.max(1.0));
        let st = self.sim.field.state();
        let w = st.width();
        let h = st.height();
        let dx = st.cell_size();
        let bed = st.bed();

        // March along the ray through the bounding slab and find first crossing below bed.
        let mut best: Option<(usize, usize)> = None;
        let max_t = self.camera.distance * 2.5 + 30.0;
        let steps = 160;
        for step in 1..=steps {
            let t = (step as f64 / steps as f64) * max_t;
            let p = ray.origin + ray.dir * t;
            let wx = p.x / self.scale.horiz_scale + self.scale.half_x;
            let wz = p.z / self.scale.horiz_scale + self.scale.half_z;
            let fx = wx / dx;
            let fz = wz / dx;
            if fx >= 0.0 && fx <= (w - 1) as f64 && fz >= 0.0 && fz <= (h - 1) as f64 {
                let ix = (fx + 0.5) as usize;
                let iz = (fz + 0.5) as usize;
                if ix < w && iz < h {
                    let bed_y = (bed[iz * w + ix] - self.scale.base_y) * self.scale.vert_scale;
                    if p.y <= bed_y + 0.15 {
                        best = Some((ix, iz));
                        break;
                    }
                }
            }
        }
        best
    }

    /// Handles a 3D viewport click at `(px, py)` by breaching the dam (if intact
    /// in `DamBreak`) or injecting a local flood pulse at the picked terrain cell.
    pub fn interact_screen(&mut self, px: f64, py: f64, width: f64, height: f64) -> bool {
        let Some((ix, iz)) = self.pick_terrain_cell(px, py, width, height) else {
            return false;
        };
        if self.sim.kind == SceneKind::DamBreak && !self.sim.dam_broken {
            if self.sim.breach_dam().is_ok() {
                self.rebuild_visuals();
                return true;
            }
            return false;
        }
        let st = self.sim.field.state();
        let w = st.width();
        let h = st.height();
        let cur_depth = st.depth().to_vec();
        let mut updated = false;
        for dz in -2isize..=2 {
            for dx in -2isize..=2 {
                let x = ix as isize + dx;
                let z = iz as isize + dz;
                if x >= 1 && x < (w as isize - 1) && z >= 1 && z < (h as isize - 1) {
                    let r2 = (dx * dx + dz * dz) as f64;
                    if r2 <= 5.0 {
                        let xu = x as usize;
                        let zu = z as usize;
                        let next = cur_depth[zu * w + xu] + 0.45 * (1.0 - r2 / 6.0);
                        if self.sim.field.set_depth(xu, zu, next).is_ok() {
                            updated = true;
                        }
                    }
                }
            }
        }
        if updated {
            let _ = self.sim.step(1, 0.01);
            self.rebuild_visuals();
        }
        updated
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

    /// Monotonically increasing revision counter bumped whenever meshes or
    /// textures change.
    pub fn mesh_version(&self) -> u32 {
        self.mesh_version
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
