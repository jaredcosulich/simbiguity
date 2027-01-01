//! 3D free-surface liquid rendering: extracts a watertight iso-surface mesh
//! (positions, outward normals, and dynamic triangle indices) from a 3D
//! [`Liquid`] via [`simbiguity_fluids::marching_tetrahedra`] and feeds it into
//! [`simbiguity_render::Scene`] via [`Scene::variable_meshes`] so each frame
//! emits [`simbiguity_render::Command::ReplaceMesh`] before drawing.

use simbiguity_core::Simulation;
use simbiguity_fluids::{
    Drain, FluidError, Liquid, LiquidInput, LiquidParams, Preconditioner, Splash, Tap,
};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    catalog_material, encode_frame, CommandBuffer, Finish, FrameBuf, LightSource, Look, Mesh,
    MeshId, OrbitCamera, Scene,
};

use crate::pool::PoolKind;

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
fn build_liquid(kind: PoolKind) -> Result<Liquid, FluidError> {
    let mut params =
        LiquidParams::water(SURFACE_NX, SURFACE_NY, SURFACE_NZ, SURFACE_CELL, SURFACE_DT);
    params.pressure_tolerance = 1e-4;
    params.max_iterations = 150;
    params.preconditioner = Preconditioner::Multigrid;
    params.narrow_band_cells = 3;
    params.seed = 31 + kind as u64;
    let mut liquid = Liquid::new(params)?;
    let size = liquid.grid().size();
    let floor = SURFACE_CELL;
    match kind {
        PoolKind::Fill => {
            liquid.add_solid_box([0.0, 0.0, 0.0], [size[0], floor, size[2]]);
            liquid.apply(LiquidInput::AddTap(Tap {
                centre: [size[0] * 0.5, size[1] * 0.82, size[2] * 0.5],
                radius: SURFACE_CELL * 0.6,
                velocity: [0.0, -0.7, 0.0],
                rate: 4.5e-3,
            }));
        }
        PoolKind::Drain => {
            let wall_x = size[0] * 0.6;
            liquid.add_solid_box([0.0, 0.0, 0.0], [wall_x + SURFACE_CELL, floor, size[2]]);
            liquid.add_solid_box(
                [wall_x, floor + SURFACE_CELL, 0.0],
                [wall_x + SURFACE_CELL, size[1], size[2]],
            );
            liquid.fill_box([0.0, floor, 0.0], [wall_x, size[1] * 0.78, size[2]]);
            liquid.apply(LiquidInput::AddDrain(Drain {
                lo: [wall_x + SURFACE_CELL, 0.0, 0.0],
                hi: [size[0], floor * 0.75, size[2]],
            }));
        }
        PoolKind::Ripple => {
            liquid.fill_box([0.0, 0.0, 0.0], [size[0], size[1] * 0.45, size[2]]);
            liquid.apply(LiquidInput::Splash(Splash {
                centre: [size[0] * 0.5, size[1] * 0.45, size[2] * 0.5],
                radius: SURFACE_CELL * 2.0,
                velocity: [0.0, -1.8, 0.0],
            }));
        }
    }
    Ok(liquid)
}

/// Builds the 3D render scene with the basin floor and variable-topology water mesh.
fn build_scene(size: [f64; 3]) -> (Scene, MeshId) {
    let mut scene = Scene::new();
    scene.clear = [0.08, 0.1, 0.13, 1.0];
    scene.ev100 = 4.0;
    scene.ambient_lux = 18.0;
    scene.lights.push(LightSource::Point {
        position: Vec3::new(0.6, 1.1, 0.7),
        lumens: 900.0,
        range: 6.0,
        color: [1.0, 0.96, 0.9],
    });

    let floor_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(size[0], 0.02, size[2])));
    scene.add_node(
        floor_mesh,
        Mat4::translation(Vec3::new(0.0, -0.01, 0.0)),
        catalog_material("slate", Finish::Raw, 0.0, 1),
    );

    let water_mesh = scene.add_mesh(Mesh::default());
    scene.variable_meshes.push(water_mesh);
    let water_origin = Vec3::new(-size[0] * 0.5, 0.0, -size[2] * 0.5);
    scene.add_node(
        water_mesh,
        Mat4::translation(water_origin),
        catalog_material("water", Finish::Polished, 0.0, 2),
    );
    Look::realistic().apply_to_scene(&mut scene);
    (scene, water_mesh)
}

/// Constructs the default orbiting camera framing a tank of `height` metres.
fn default_camera(height: f64) -> OrbitCamera {
    OrbitCamera {
        target: Vec3::new(0.0, height * 0.4, 0.0),
        yaw: 0.6,
        pitch: 0.35,
        distance: 1.1,
        min_distance: 0.5,
        max_distance: 3.0,
        min_pitch: 0.05,
        max_pitch: 1.3,
        ..OrbitCamera::default()
    }
}

impl LiquidSurfaceView {
    /// Builds a 3D liquid surface scene of `kind` with default grid dimensions.
    pub fn new(kind: PoolKind) -> Result<LiquidSurfaceView, FluidError> {
        let liquid = build_liquid(kind)?;
        let size = liquid.grid().size();
        let (scene, water_mesh) = build_scene(size);
        let mut view = LiquidSurfaceView {
            kind,
            liquid,
            scene,
            camera: default_camera(size[1]),
            water_mesh,
            samples_per_cell: 1,
            surface_dirty: true,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
        };
        view.refresh_surface();
        Ok(view)
    }

    /// Mesh id of the extracted water surface in [`Self::scene`].
    pub fn water_mesh_id(&self) -> MeshId {
        self.water_mesh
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

    /// Steps the 3D liquid `steps` fixed steps and marks the surface mesh dirty.
    pub fn advance(&mut self, steps: u32) {
        for _ in 0..steps {
            self.liquid.advance();
        }
        self.surface_dirty = true;
    }

    /// Re-extracts the water iso-surface from the current liquid particles and
    /// writes positions, outward normals, and triangle indices into the scene's
    /// variable-topology water mesh.
    pub fn refresh_surface(&mut self) {
        let radius = self.liquid.grid().spacing() * 1.6;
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

        let words0 = ripple.encode(160, 120);
        let cmds0 = CommandBuffer::decode(words0).expect("valid command buffer");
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
        let words1 = ripple.encode(160, 120);
        let cmds1 = CommandBuffer::decode(words1).expect("valid stepped command buffer");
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

        let mut fill = LiquidSurfaceView::new(PoolKind::Fill).expect("fill view");
        assert_eq!(fill.triangle_count(), 0);
        fill.advance(6);
        fill.refresh_surface();
        assert!(fill.triangle_count() > 0, "fill tap spawns water surface");
    }
}
