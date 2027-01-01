//! 3D free-surface liquid rendering: extracts a watertight iso-surface mesh
//! (positions, outward normals, and dynamic triangle indices) from a 3D
//! [`Liquid`] via [`simbiguity_fluids::marching_tetrahedra`] and feeds it into
//! [`simbiguity_render::Scene`] via [`Scene::variable_meshes`] so each frame
//! emits [`simbiguity_render::Command::ReplaceMesh`] before drawing.

use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_fluids::{
    Drain, FluidError, Liquid, LiquidInput, LiquidParams, Preconditioner, Splash, Tap, GRAVITY,
};
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf, Mesh, MeshId, OrbitCamera, Scene};

use crate::pool::{PoolKind, POOL_READOUT_COUNT};
use crate::surface_scene::{build_surface_scene, default_surface_camera};

/// Default horizontal cell count for the 3D liquid surface tank.
pub const SURFACE_NX: usize = 12;
/// Default vertical cell count for the 3D liquid surface tank.
pub const SURFACE_NY: usize = 10;
/// Default depth cell count for the 3D liquid surface tank.
pub const SURFACE_NZ: usize = 12;
/// Default cell size (metres): a 48 cm × 40 cm × 48 cm 3D tank.
pub const SURFACE_CELL: f64 = 0.04;
/// Default fixed time step (seconds).
pub const SURFACE_DT: f64 = 1.0 / 120.0;
/// Default iso-surface density threshold.
pub const SURFACE_ISO: f64 = 0.5;

/// Seconds between automatic pebbles in the 3D pond.
const SURFACE_PEBBLE_EVERY: f64 = 3.0;
/// Fixed `(fx, fz)` fractions where automatic pebbles land in the 3D pond.
const SURFACE_PEBBLE_SPOTS: [[f64; 2]; 4] =
    [[0.32, 0.36], [0.68, 0.64], [0.42, 0.70], [0.60, 0.30]];
/// Fraction of tank width where the drain divider wall sits.
pub(crate) const DRAIN_WALL_FRAC: f64 = 0.5833333333333334; // 7 / 12 cells
/// Opening height under the drain divider wall (in cells).
pub(crate) const DRAIN_HOLE_CELLS: f64 = 1.5;
/// Still pond depth as a fraction of tank height.
pub(crate) const POND_DEPTH_FRAC: f64 = 0.45;

/// A 3D [`Liquid`] scene whose extracted free surface is uploaded each frame
/// through [`simbiguity_render::Command::ReplaceMesh`].
pub struct LiquidSurfaceView {
    /// Which liquid scene this is (`Fill`, `Drain`, or `Ripple`).
    pub kind: PoolKind,
    /// The 3D FLIP/PIC liquid simulation.
    pub liquid: Liquid,
    /// The 3D render scene containing the basin and the variable-topology water mesh.
    pub scene: Scene,
    /// Orbiting camera viewing the 3D tank.
    pub camera: OrbitCamera,
    /// The readouts, refreshed by [`LiquidSurfaceView::measure`].
    pub readouts: [f64; POOL_READOUT_COUNT],
    /// Mesh id of the extracted water surface (listed in `scene.variable_meshes`).
    water_mesh: MeshId,
    /// Density samples per grid cell along each axis for surface extraction.
    samples_per_cell: usize,
    /// Whether `scene.meshes[water_mesh]` needs re-extraction before encoding.
    surface_dirty: bool,
    buf: FrameBuf,
    out: CommandBuffer,
}

/// Builds the 3D FLIP/PIC liquid simulation configured for `kind`.
#[inline(never)]
fn build_liquid(kind: PoolKind, preconditioner: Preconditioner) -> Result<Liquid, FluidError> {
    let mut params =
        LiquidParams::water(SURFACE_NX, SURFACE_NY, SURFACE_NZ, SURFACE_CELL, SURFACE_DT);
    params.pressure_tolerance = 1e-4;
    params.max_iterations = 150;
    params.preconditioner = preconditioner;
    params.narrow_band_cells = 3;
    params.seed = 31 + kind as u64;
    let mut liquid = Liquid::new(params)?;
    let size = liquid.grid().size();
    let floor = SURFACE_CELL;
    match kind {
        PoolKind::Fill => {
            liquid.add_solid_box([0.0, 0.0, 0.0], [size[0], floor, size[2]]);
            liquid.apply(LiquidInput::AddTap(Tap {
                centre: [size[0] * 0.5, size[1] * 0.84, size[2] * 0.5],
                radius: SURFACE_CELL * 0.65,
                velocity: [0.0, -0.75, 0.0],
                rate: 5.5e-3,
            }));
        }
        PoolKind::Drain => {
            let wall_x = size[0] * DRAIN_WALL_FRAC;
            let hole_h = SURFACE_CELL * DRAIN_HOLE_CELLS;
            liquid.add_solid_box([0.0, 0.0, 0.0], [wall_x + SURFACE_CELL, floor, size[2]]);
            liquid.add_solid_box(
                [wall_x, floor + hole_h, 0.0],
                [wall_x + SURFACE_CELL, size[1], size[2]],
            );
            liquid.fill_box([0.0, floor, 0.0], [wall_x, size[1] * 0.82, size[2]]);
            liquid.apply(LiquidInput::AddDrain(Drain {
                lo: [wall_x + SURFACE_CELL, 0.0, 0.0],
                hi: [size[0], floor * 0.75, size[2]],
            }));
        }
        PoolKind::Ripple => {
            liquid.fill_box(
                [0.0, 0.0, 0.0],
                [size[0], size[1] * POND_DEPTH_FRAC, size[2]],
            );
            liquid.apply(LiquidInput::Splash(Splash {
                centre: [size[0] * 0.5, size[1] * POND_DEPTH_FRAC, size[2] * 0.5],
                radius: SURFACE_CELL * 2.2,
                velocity: [0.0, -2.0, 0.0],
            }));
        }
    }
    Ok(liquid)
}

impl LiquidSurfaceView {
    /// Builds a 3D liquid surface scene of `kind` with default grid dimensions.
    pub fn new(kind: PoolKind) -> Result<LiquidSurfaceView, FluidError> {
        LiquidSurfaceView::new_with(kind, 1, Preconditioner::Multigrid)
    }

    /// Builds a 3D liquid surface scene of `kind` with surface mesh sampling
    /// `scale` (`1` = standard, `2` = fine) and pressure `preconditioner`.
    #[inline(never)]
    pub fn new_with(
        kind: PoolKind,
        scale: usize,
        preconditioner: Preconditioner,
    ) -> Result<LiquidSurfaceView, FluidError> {
        if !(1..=2).contains(&scale) {
            return Err(FluidError::InvalidParameter("surface scale (1 or 2)"));
        }
        let liquid = build_liquid(kind, preconditioner)?;
        let size = liquid.grid().size();
        let (scene, water_mesh) = build_surface_scene(kind, size);
        let mut view = LiquidSurfaceView {
            kind,
            liquid,
            scene,
            camera: default_surface_camera(kind, size[1]),
            readouts: [0.0; POOL_READOUT_COUNT],
            water_mesh,
            samples_per_cell: scale,
            surface_dirty: true,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
        };
        view.refresh_surface();
        view.measure();
        Ok(view)
    }

    /// Mesh id of the extracted water surface in [`Self::scene`].
    pub fn water_mesh_id(&self) -> MeshId {
        self.water_mesh
    }

    /// Grid dimensions `[nx, ny, nz]` of the 3D liquid simulation.
    pub fn grid_dims(&self) -> [usize; 3] {
        self.liquid.grid().dims()
    }

    /// Number of triangles currently in the extracted water surface mesh.
    pub fn triangle_count(&self) -> usize {
        self.scene
            .meshes
            .get(self.water_mesh.0 as usize)
            .map_or(0, Mesh::triangle_count)
    }

    /// Number of vertices currently in the extracted water surface mesh.
    pub fn vertex_count(&self) -> usize {
        self.scene
            .meshes
            .get(self.water_mesh.0 as usize)
            .map_or(0, Mesh::vertex_count)
    }

    /// Drops a pebble into the 3D pond at fractions `(fx, fz)` across the tank.
    #[inline(never)]
    pub fn drop_pebble(&mut self, fx: f64, fz: f64) {
        let size = self.liquid.grid().size();
        let x = fx.clamp(0.08, 0.92) * size[0];
        let z = fz.clamp(0.08, 0.92) * size[2];
        let cell = self.liquid.grid().spacing();
        let [nx, _, nz] = self.liquid.grid().dims();
        let ci = ((x / cell) as usize).min(nx - 1);
        let ck = ((z / cell) as usize).min(nz - 1);
        let top = self.liquid.column_depth(ci, ck).max(size[1] * 0.15);
        self.liquid.apply(LiquidInput::Splash(Splash {
            centre: [x, top, z],
            radius: SURFACE_CELL * 2.2,
            velocity: [0.0, -2.0, 0.0],
        }));
        self.surface_dirty = true;
    }

    /// Steps the 3D liquid `steps` fixed steps and marks the surface mesh dirty.
    pub fn advance(&mut self, steps: u32) {
        let every =
            simbiguity_math::float::round(SURFACE_PEBBLE_EVERY / self.liquid.params().dt) as u64;
        for _ in 0..steps {
            self.liquid.advance();
            if self.kind == PoolKind::Ripple && every > 0 {
                let step = self.liquid.fields().steps;
                if step % every == 0 {
                    let spot = SURFACE_PEBBLE_SPOTS
                        [((step / every) as usize) % SURFACE_PEBBLE_SPOTS.len()];
                    self.drop_pebble(spot[0], spot[1]);
                }
            }
        }
        self.surface_dirty = true;
        self.measure();
    }

    /// Refreshes the six liquid readouts (time, litres, level, jet, Torricelli, fastest).
    #[inline(never)]
    pub fn measure(&mut self) {
        let f = self.liquid.fields();
        let size = self.liquid.grid().size();
        let [nx, _, nz] = self.liquid.grid().dims();
        let litres = self.liquid.volume() * 1000.0;
        let (level, jet) = match self.kind {
            PoolKind::Fill => {
                let mut sum = 0.0;
                for k in 0..nz {
                    for i in 0..nx {
                        sum += self.liquid.column_depth(i, k);
                    }
                }
                (sum / (nx * nz) as f64, 0.0)
            }
            PoolKind::Drain => {
                let wall_cols = ((size[0] * DRAIN_WALL_FRAC) / SURFACE_CELL) as usize;
                let cols = 1..wall_cols.saturating_sub(1).max(2);
                let mut sum = 0.0;
                let mut count = 0usize;
                for k in 0..nz {
                    for i in cols.clone() {
                        sum += self.liquid.column_depth(i, k);
                        count += 1;
                    }
                }
                let depth = if count > 0 { sum / count as f64 } else { 0.0 };
                let head = (depth - 0.5 * SURFACE_CELL * DRAIN_HOLE_CELLS).max(0.0);
                (head, self.jet_speed())
            }
            PoolKind::Ripple => {
                let pond_depth = size[1] * POND_DEPTH_FRAC;
                (self.liquid.column_depth(nx / 2, nz / 2) - pond_depth, 0.0)
            }
        };
        let torricelli = if self.kind == PoolKind::Drain {
            simbiguity_math::float::sqrt(2.0 * GRAVITY * level)
        } else {
            0.0
        };
        self.readouts = [
            f.time,
            litres,
            level,
            jet,
            torricelli,
            self.liquid.max_speed(),
        ];
    }

    /// Core horizontal speed of the jet leaving the drain opening (m/s).
    pub fn jet_speed(&self) -> f64 {
        let size = self.liquid.grid().size();
        let x0 = size[0] * DRAIN_WALL_FRAC + SURFACE_CELL;
        let mut vx: Vec<f64> = self
            .liquid
            .particles()
            .iter()
            .filter(|p| p.position[0] > x0 && p.position[0] < size[0])
            .filter(|p| p.velocity[0] > 0.0)
            .map(|p| p.velocity[0])
            .collect();
        if vx.len() < 5 {
            return 0.0;
        }
        vx.sort_by(f64::total_cmp);
        vx[vx.len() * 9 / 10]
    }

    /// Re-extracts the water iso-surface from the current liquid particles and
    /// writes positions, outward normals, and triangle indices into the scene's
    /// variable-topology water mesh.
    #[inline(never)]
    pub fn refresh_surface(&mut self) {
        let radius = self.liquid.grid().spacing() * 1.65;
        let extracted = self
            .liquid
            .surface_mesh(self.samples_per_cell, radius, SURFACE_ISO);
        if let Some(mesh) = self.scene.meshes.get_mut(self.water_mesh.0 as usize) {
            extracted.write_into(&mut mesh.vertices, &mut mesh.indices);
        }
        self.surface_dirty = false;
    }

    /// Encodes one 3D frame at `width × height`, refreshing the extracted water
    /// surface if the liquid advanced and emitting [`simbiguity_render::Command::ReplaceMesh`]
    /// for the water mesh before drawing.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        if self.surface_dirty {
            self.refresh_surface();
        }
        self.out.clear();
        encode_frame(
            &self.scene,
            &self.camera,
            width,
            height,
            &mut self.buf,
            &mut self.out,
        );
        self.out.words()
    }

    /// Words produced by the last [`Self::encode`] call.
    pub fn encode_words(&self) -> &[u32] {
        self.out.words()
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_render::{Command, CommandBuffer};

    use super::*;

    /// `LiquidSurfaceView` builds a 3D basin for Ripple, Drain, and Fill modes,
    /// extracts a non-empty free-surface mesh, emits `Command::ReplaceMesh`
    /// before draws, and updates the mesh topology after stepping.
    #[test]
    fn liquid_surface_view_extracts_and_encodes_replace_mesh() {
        let mut ripple = LiquidSurfaceView::new(PoolKind::Ripple).expect("ripple view");
        let water_id = ripple.water_mesh_id();
        assert!(
            ripple.triangle_count() > 0,
            "ripple initial surface triangles"
        );
        assert!(ripple.vertex_count() > 0, "ripple initial surface vertices");
        assert!(ripple.scene.variable_meshes.contains(&water_id));
        assert_eq!(ripple.grid_dims(), [SURFACE_NX, SURFACE_NY, SURFACE_NZ]);

        let words0 = ripple.encode(160, 120).to_vec();
        assert_eq!(ripple.encode_words(), &words0[..]);
        let cmds0 = CommandBuffer::decode(&words0).expect("valid command buffer");
        let rep0 = cmds0
            .iter()
            .find_map(|c| match c {
                Command::ReplaceMesh {
                    mesh,
                    vertices,
                    indices,
                } if *mesh == water_id.0 => Some((vertices.clone(), indices.clone())),
                _ => None,
            })
            .expect("ReplaceMesh emitted for water mesh");
        assert_eq!(rep0.0.len(), ripple.vertex_count() * 6);
        assert_eq!(rep0.1.len(), ripple.triangle_count() * 3);

        ripple.advance(4);
        let words1 = ripple.encode(160, 120).to_vec();
        let cmds1 = CommandBuffer::decode(&words1).expect("valid stepped command buffer");
        let rep1 = cmds1
            .iter()
            .find_map(|c| match c {
                Command::ReplaceMesh {
                    mesh,
                    vertices,
                    indices,
                } if *mesh == water_id.0 => Some((vertices.clone(), indices.clone())),
                _ => None,
            })
            .expect("ReplaceMesh emitted after step");
        assert_ne!(rep0, rep1, "stepping liquid must update extracted surface");

        // Drain starts filled; Fill starts empty until the tap pours water.
        let drain = LiquidSurfaceView::new(PoolKind::Drain).expect("drain view");
        assert!(
            drain.triangle_count() > 0,
            "drain initial surface triangles"
        );
        assert!(
            drain.readouts[1] > 0.0,
            "drain reports positive water litres"
        );
        assert!(drain.readouts[4] > 0.0, "drain reports Torricelli speed");

        let mut fill = LiquidSurfaceView::new(PoolKind::Fill).expect("fill view");
        assert_eq!(fill.triangle_count(), 0);
        fill.advance(6);
        fill.refresh_surface();
        assert!(fill.triangle_count() > 0, "fill tap spawns water surface");
        assert!(fill.readouts[1] > 0.0, "fill tap increases water volume");
    }
}
