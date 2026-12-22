//! Incremental 3D leader growth and in-place dynamic bolt mesh replacement
//! for [`LightningRender`].

use simbiguity_core::Simulation;
use simbiguity_lightning::{box_counting_dimension_3d, LightningError};
use simbiguity_math::Mat4;
use simbiguity_render::{Material, Mesh, MeshId, NodeId, Scene};

use crate::bolt::{
    build_3d_bolt_geometry, build_3d_discharge_initial, build_lichtenberg_bolt_geometry,
    BoltGeometry,
};
use crate::lighting::plasma_core_color;
use crate::scene::LightningRender;
use crate::scenes::{LightningScene, SceneKind};
use crate::textures::build_potential_texture;

impl LightningRender {
    /// Replaces only the 3 dynamic bolt meshes in place without rebuilding the
    /// static village/house/table meshes or PBR textures.
    pub(crate) fn replace_bolt_meshes(&mut self, bolt: BoltGeometry) {
        self.bolt_segment_count = bolt.segment_count;
        self.light_anchors = bolt.light_anchors;
        if let Some(m) = self.scene.meshes.get_mut(self.bolt_core_mesh.0 as usize) {
            *m = bolt.core;
        }
        if let Some(m) = self.scene.meshes.get_mut(self.bolt_branch_mesh.0 as usize) {
            *m = bolt.branches;
        }
        if let Some(m) = self.scene.meshes.get_mut(self.bolt_halo_mesh.0 as usize) {
            *m = bolt.halo;
        }
        self.mesh_version = self.mesh_version.wrapping_add(1).max(1);
    }

    /// Starts a fresh incremental 3D leader strike in place while keeping static
    /// stage meshes and PBR textures intact.
    pub fn begin_incremental_strike(&mut self, ls: &LightningScene) -> Result<(), LightningError> {
        if self.kind != ls.kind {
            return self.rebuild_scene(ls, false);
        }
        let bolt = if ls.kind == SceneKind::Lichtenberg {
            self.discharge_3d = None;
            self.growth_3d_max_steps = 0;
            self.growth_3d_done = false;
            let st = ls.discharge.state();
            let world_span = (st.width.saturating_sub(1) as f64) * st.cell_size;
            build_lichtenberg_bolt_geometry(&st.segments, world_span, ls.seed)
        } else {
            let (d3, max_steps) =
                build_3d_discharge_initial(ls.kind, ls.eta, ls.seed, ls.rod_height)?;
            self.growth_3d_max_steps = max_steps;
            self.growth_3d_done = false;
            let bolt = build_3d_bolt_geometry(&d3, ls.kind, ls.seed);
            self.discharge_3d = Some(d3);
            bolt
        };
        self.replace_bolt_meshes(bolt);
        self.flash_time_s = -0.18;
        self.sustain_floor = 0.0;
        self.apply_flash_lighting(0.25);
        Ok(())
    }

    /// Advances incremental 3D leader growth by up to `steps` cells and updates
    /// only the 3 dynamic bolt meshes in place. Returns `true` when 3D growth
    /// has finished.
    pub fn step_growth_render(
        &mut self,
        ls: &LightningScene,
        steps: u32,
    ) -> Result<bool, LightningError> {
        if ls.kind == SceneKind::Lichtenberg {
            let st = ls.discharge.state();
            let world_span = (st.width.saturating_sub(1) as f64) * st.cell_size;
            let bolt = build_lichtenberg_bolt_geometry(&st.segments, world_span, ls.seed);
            self.replace_bolt_meshes(bolt);
            self.growth_3d_done = ls.growth_done;
            if self.growth_3d_done {
                if self.show_field {
                    if let Some(t) = self.scene.textures.get_mut(self.field_tex.0 as usize) {
                        *t = build_potential_texture(&ls.discharge);
                        self.texture_version = self.texture_version.wrapping_add(1).max(1);
                    }
                }
                self.flash_time_s = 0.015;
                self.sustain_floor = 0.72;
                self.apply_flash_lighting(1.0);
            } else {
                self.apply_flash_lighting(0.30);
            }
            return Ok(self.growth_3d_done);
        }

        if let Some(d3) = self.discharge_3d.as_mut() {
            if !self.growth_3d_done && steps > 0 {
                let grown = d3.state().steps_grown;
                let rem = self.growth_3d_max_steps.saturating_sub(grown);
                let n = (steps as usize).min(rem);
                let added = if n > 0 { d3.step_growth(n) } else { 0 };
                let done = d3.is_contacted()
                    || d3.state().steps_grown >= self.growth_3d_max_steps
                    || added == 0;
                if done {
                    let cells = d3.discharge_cells_3d();
                    let (dim, r2) = match box_counting_dimension_3d(&cells) {
                        Ok(res) => (res.dimension, res.r_squared),
                        Err(_) => (1.75, 0.0),
                    };
                    self.fractal_dim_3d = dim;
                    self.fractal_r2_3d = r2;
                    self.growth_3d_done = true;
                    if self.show_field {
                        if let Some(t) = self.scene.textures.get_mut(self.field_tex.0 as usize) {
                            *t = build_potential_texture(d3);
                            self.texture_version = self.texture_version.wrapping_add(1).max(1);
                        }
                    }
                }
                let bolt = build_3d_bolt_geometry(d3, ls.kind, ls.seed);
                self.replace_bolt_meshes(bolt);
                if self.growth_3d_done {
                    self.flash_time_s = 0.015;
                    self.sustain_floor = 0.72;
                    self.apply_flash_lighting(1.0);
                } else {
                    self.apply_flash_lighting(0.28);
                }
            }
        } else {
            self.growth_3d_done = true;
        }
        Ok(self.growth_3d_done)
    }
}

pub(crate) fn attach_bolt_nodes(
    scene: &mut Scene,
    core: Mesh,
    branches: Mesh,
    halo: Mesh,
    kind: SceneKind,
) -> ((NodeId, NodeId, NodeId), (MeshId, MeshId, MeshId)) {
    let core_mesh: MeshId = scene.add_mesh(core);
    let branch_mesh: MeshId = scene.add_mesh(branches);
    let halo_mesh: MeshId = scene.add_mesh(halo);
    scene.dynamic_meshes.push(core_mesh);
    scene.dynamic_meshes.push(branch_mesh);
    scene.dynamic_meshes.push(halo_mesh);

    let is_wood = kind == SceneKind::Lichtenberg;
    let core_rgb = if is_wood {
        [1.0, 0.72, 0.28]
    } else {
        plasma_core_color()
    };
    let branch_rgb = if is_wood {
        [0.95, 0.36, 0.08]
    } else {
        [0.52, 0.74, 1.0]
    };
    let halo_rgb = if is_wood {
        [1.0, 0.45, 0.12]
    } else {
        [0.36, 0.64, 1.0]
    };

    let core_node = scene.add_node(
        core_mesh,
        Mat4::IDENTITY,
        Material::emissive(core_rgb, 0.15, 20.0),
    );
    let branch_node = scene.add_node(
        branch_mesh,
        Mat4::IDENTITY,
        Material::emissive(branch_rgb, 0.25, 7.5),
    );
    let halo_node = scene.add_node(halo_mesh, Mat4::IDENTITY, Material::glow(halo_rgb, 2.2));
    (
        (core_node, branch_node, halo_node),
        (core_mesh, branch_mesh, halo_mesh),
    )
}
