//! Smoke and steam in 3D: a candle in still air, the same candle in a
//! draught, and a kettle on the boil.
//!
//! Each scene is a [`Fluid`] box sitting on a table, plus a few meshes (the
//! table, the candle or kettle) for the renderer. A frame is the ordinary
//! scene frame from [`encode_frame`] with the smoke drawn last: the box's
//! cube with [`Program::Volume`], which ray-marches the density texture the
//! page uploads from [`RoomView::volume`].

use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_fluids::{
    Boundary, Emitter, Fluid, FluidError, FluidInput, FluidParams, Preconditioner,
};
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_render::{
    encode_frame, Blend, Command, CommandBuffer, FrameBuf, LightSource, Look, Material, Mesh,
    OrbitCamera, Program, Scene, Uniform,
};

/// Which scene to build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomKind {
    /// A candle in still air: smoke rises, narrows, then wavers and curls.
    Candle = 0,
    /// The same candle with air blowing in from an open window on the left.
    Draught = 1,
    /// Steam pouring from a kettle's spout.
    Kettle = 2,
}

impl RoomKind {
    /// The kind numbered `n` (as the page sends it).
    pub fn from_u32(n: u32) -> Option<RoomKind> {
        match n {
            0 => Some(RoomKind::Candle),
            1 => Some(RoomKind::Draught),
            2 => Some(RoomKind::Kettle),
            _ => None,
        }
    }
}

/// Cells across x and z.
pub const ROOM_NX: usize = 24;
/// Cells up y.
pub const ROOM_NY: usize = 40;
/// Cell size, metres (so the box is 48 cm × 80 cm × 48 cm).
pub const ROOM_CELL: f64 = 0.02;
/// The fixed step: 30 per simulated second.
pub const ROOM_DT: f64 = 1.0 / 30.0;
/// How fast the window draught blows, m/s (a gentle breeze).
pub const DRAUGHT_SPEED: f64 = 0.25;

/// Where the fluid box's corner sits in the world (it is centred over the
/// origin, standing on the table at y = 0).
fn box_origin() -> Vec3 {
    let half = ROOM_NX as f64 * ROOM_CELL * 0.5;
    Vec3::new(-half, 0.0, -half)
}

/// Vertical cell count for a room of `nx` horizontal cells (`cell` metres wide):
/// preserves `24 × 40 × 24` at default `nx = 24`, uses a `64³` cube at `nx = 64`,
/// and scales proportionally to the 80 cm box height elsewhere.
fn room_ny(nx: usize, cell: f64) -> usize {
    if nx == ROOM_NX {
        ROOM_NY
    } else if nx == 64 {
        64
    } else {
        (simbiguity_math::float::round(0.80 / cell) as usize).clamp(8, 64)
    }
}

/// One scene: the fluid, what the renderer draws, and the camera.
pub struct RoomView {
    /// The scene kind.
    pub kind: RoomKind,
    /// The air in the box.
    pub fluid: Fluid,
    /// Table, candle or kettle; the last mesh is the smoke's unit cube.
    pub scene: Scene,
    /// The orbiting camera.
    pub camera: OrbitCamera,
    cube: u32,
    bytes: Vec<u8>,
    buf: FrameBuf,
    out: CommandBuffer,
}

impl RoomView {
    /// Builds scene `kind` at the default 24 × 40 × 24 resolution using
    /// multigrid preconditioning.
    pub fn new(kind: RoomKind) -> Result<RoomView, FluidError> {
        RoomView::new_with(kind, ROOM_NX, Preconditioner::Multigrid)
    }

    /// Builds scene `kind` at `nx` cells across x and z (`8..=64`) with the
    /// requested pressure [`Preconditioner`]. At `nx == 64`, uses a 64 × 64 × 64
    /// cube so the smoke rises at full 64³ resolution.
    pub fn new_with(
        kind: RoomKind,
        nx: usize,
        preconditioner: Preconditioner,
    ) -> Result<RoomView, FluidError> {
        if !(8..=64).contains(&nx) {
            return Err(FluidError::InvalidParameter("room resolution (8 to 64)"));
        }
        let width_m = ROOM_NX as f64 * ROOM_CELL;
        let cell = width_m / nx as f64;
        let ny = room_ny(nx, cell);
        let mut params = FluidParams::air(nx, ny, nx, cell, ROOM_DT);
        // The ceiling of the box is open: smoke leaves the top as it would
        // carry on rising into the room.
        params.boundaries.y[1] = Boundary::Open;
        params.cooling_rate = 1.2;
        params.vorticity = 2.5;
        params.pressure_tolerance = 1e-4;
        params.max_iterations = 120;
        params.preconditioner = preconditioner;
        params.seed = 7;
        let half = width_m * 0.5;
        let mut scene = Scene::new();
        scene.clear = [0.06, 0.07, 0.09, 1.0];
        scene.ev100 = 4.0;
        scene.ambient_lux = 14.0;
        scene.lights.push(LightSource::Point {
            position: Vec3::new(0.4, 0.9, 0.5),
            lumens: 600.0,
            range: 6.0,
            color: [1.0, 0.94, 0.85],
        });
        let table = scene.add_mesh(Mesh::rounded_cuboid(Vec3::new(1.1, 0.04, 0.8), 0.004, 2));
        scene.add_node(
            table,
            Mat4::translation(Vec3::new(0.0, -0.02, 0.0)),
            simbiguity_render::catalog_material("oak", simbiguity_render::Finish::Raw, 0.0, 1)
                .with_roughness(0.65),
        );
        let emitter = match kind {
            RoomKind::Candle | RoomKind::Draught => {
                if kind == RoomKind::Draught {
                    params.boundaries.x = [Boundary::Inflow(DRAUGHT_SPEED), Boundary::Open];
                }
                params.smoke_decay = 0.25;
                params.smoke_weight = 0.0;
                let wax = scene.add_mesh(Mesh::bevelled_cylinder(0.018, 0.1, 0.003, 20, 2));
                scene.add_node(
                    wax,
                    Mat4::translation(Vec3::new(0.0, 0.05, 0.0)),
                    simbiguity_render::catalog_material(
                        "candle-wax",
                        simbiguity_render::Finish::Raw,
                        0.0,
                        2,
                    )
                    .with_roughness(0.45),
                );
                let flame = scene.add_mesh(Mesh::sphere(0.008, 8, 12));
                scene.add_node(
                    flame,
                    Mat4::translation(Vec3::new(0.0, 0.112, 0.0))
                        * Mat4::scale(Vec3::new(1.0, 1.8, 1.0)),
                    Material::unlit([1.0, 0.78, 0.3]).with_emissive(1.0),
                );
                scene.lights.push(LightSource::Point {
                    position: Vec3::new(0.0, 0.12, 0.0),
                    lumens: 15.0,
                    range: 2.0,
                    color: [1.0, 0.72, 0.35],
                });
                Emitter {
                    centre: [half, 0.125, half],
                    radius: 0.022,
                    smoke_rate: 6.0,
                    temperature: 220.0,
                    velocity: [0.0, 0.25, 0.0],
                    jitter: 0.08,
                }
            }
            RoomKind::Kettle => {
                params.smoke_decay = 0.7;
                // Water vapour is lighter than air as well as hot.
                params.smoke_weight = -0.4;
                let body = scene.add_mesh(Mesh::bevelled_cylinder(0.08, 0.13, 0.004, 28, 2));
                let steel = simbiguity_render::catalog_material(
                    "steel",
                    simbiguity_render::Finish::Polished,
                    0.0,
                    3,
                )
                .with_roughness(0.3);
                scene.add_node(body, Mat4::translation(Vec3::new(-0.1, 0.065, 0.0)), steel);
                let lid = scene.add_mesh(Mesh::bevelled_cylinder(0.05, 0.02, 0.003, 24, 2));
                scene.add_node(
                    lid,
                    Mat4::translation(Vec3::new(-0.1, 0.14, 0.0)),
                    simbiguity_render::catalog_material(
                        "cast-iron",
                        simbiguity_render::Finish::Raw,
                        0.0,
                        4,
                    )
                    .with_roughness(0.5)
                    .with_metallic(0.2),
                );
                let spout = scene.add_mesh(Mesh::cuboid(Vec3::new(0.09, 0.022, 0.022)));
                scene.add_node(
                    spout,
                    Mat4::translation(Vec3::new(0.0, 0.11, 0.0))
                        * Mat4::rotation(Quat::from_axis_angle(Vec3::Z, 0.6)),
                    steel,
                );
                Emitter {
                    centre: [half + 0.05, 0.14, half],
                    radius: 0.022,
                    smoke_rate: 8.0,
                    temperature: 100.0,
                    velocity: [0.35, 0.45, 0.0],
                    jitter: 0.06,
                }
            }
        };
        Look::realistic().apply_to_scene(&mut scene);
        let mut fluid = Fluid::new(params)?;
        // The candle or kettle body is solid: air flows around it.
        let o = box_origin();
        match kind {
            RoomKind::Candle | RoomKind::Draught => {
                fluid.add_solid_box(
                    [half - 0.018, 0.0, half - 0.018],
                    [half + 0.018, 0.1, half + 0.018],
                );
            }
            RoomKind::Kettle => {
                let c = -0.1 - o.x;
                fluid.add_solid_box([c - 0.07, 0.0, half - 0.07], [c + 0.07, 0.13, half + 0.07]);
            }
        }
        fluid.apply(FluidInput::AddEmitter(emitter));
        let cube = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        Ok(RoomView {
            kind,
            fluid,
            cube: cube.0,
            scene,
            camera: OrbitCamera {
                target: Vec3::new(0.0, 0.3, 0.0),
                yaw: 0.5,
                pitch: 0.25,
                distance: 1.5,
                min_distance: 0.9,
                max_distance: 3.0,
                min_pitch: -0.1,
                max_pitch: 1.2,
                ..OrbitCamera::default()
            },
            bytes: Vec::new(),
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
        })
    }

    /// Steps the air `steps` fixed steps.
    pub fn advance(&mut self, steps: u32) {
        for _ in 0..steps {
            self.fluid.advance();
        }
    }

    /// The smoke as bytes for a 3D texture (x fastest, then y, then z).
    pub fn volume(&mut self) -> &[u8] {
        let scale = if self.kind == RoomKind::Kettle {
            0.6
        } else {
            0.5
        };
        self.fluid.smoke_bytes(scale, &mut self.bytes);
        &self.bytes
    }

    /// Encodes one frame: the scene, then the smoke over it.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        encode_frame(
            &self.scene,
            &self.camera,
            width,
            height,
            &mut self.buf,
            &mut self.out,
        );
        let aspect = f64::from(width.max(1)) / f64::from(height.max(1));
        let size = self.fluid.grid().size();
        let o = box_origin();
        let centre = Vec3::new(
            o.x + size[0] * 0.5,
            o.y + size[1] * 0.5,
            o.z + size[2] * 0.5,
        );
        let model = Mat4::translation(centre) * Mat4::scale(Vec3::new(size[0], size[1], size[2]));
        let eye = self.camera.eye();
        let (color, extinction) = match self.kind {
            RoomKind::Kettle => ([0.95, 0.96, 0.98, 1.0], 70.0),
            _ => ([0.72, 0.73, 0.76, 1.0], 90.0),
        };
        for c in [
            Command::SetProgram(Program::Volume),
            Command::SetUniformMat4(
                Uniform::ViewProj,
                f32s(&self.camera.view_projection(aspect)),
            ),
            Command::SetUniformMat4(Uniform::Model, f32s(&model)),
            Command::SetUniformVec4(
                Uniform::Eye,
                [eye.x as f32, eye.y as f32, eye.z as f32, 1.0],
            ),
            Command::SetUniformVec4(Uniform::Color, color),
            Command::SetUniformF32(Uniform::Scale, extinction),
            Command::BindVolume(0),
            Command::SetBlend(Blend::Alpha),
            Command::SetDepth {
                test: true,
                write: false,
            },
            Command::BindMesh(self.cube),
            Command::DrawIndexed {
                count: self.scene.meshes[self.cube as usize].indices.len() as u32,
                first: 0,
            },
            Command::SetDepth {
                test: true,
                write: true,
            },
            Command::SetBlend(Blend::Off),
        ] {
            self.out.push(&c);
        }
        self.out.words()
    }

    /// The words of the last frame [`RoomView::encode`] wrote.
    pub fn encode_words(&self) -> &[u32] {
        self.out.words()
    }
}

/// A matrix as the `f32`s a uniform takes.
fn f32s(m: &Mat4) -> [f32; 16] {
    let mut out = [0.0; 16];
    for (o, v) in out.iter_mut().zip(m.m.iter()) {
        *o = *v as f32;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page names scenes by number; only 0, 1 and 2 exist.
    #[test]
    fn scene_numbers_map_to_kinds() {
        assert_eq!(RoomKind::from_u32(0), Some(RoomKind::Candle));
        assert_eq!(RoomKind::from_u32(1), Some(RoomKind::Draught));
        assert_eq!(RoomKind::from_u32(2), Some(RoomKind::Kettle));
        assert_eq!(RoomKind::from_u32(3), None);
    }

    /// The draught scene blows in from the left at 25 cm/s and lets air
    /// out on the right; the still candle's sides are walls.
    #[test]
    fn the_draught_blows_through_the_box() {
        let still = RoomView::new(RoomKind::Candle).expect("valid scene");
        let draught = RoomView::new(RoomKind::Draught).expect("valid scene");
        assert_eq!(still.fluid.params().boundaries.x, [Boundary::Wall; 2]);
        assert_eq!(
            draught.fluid.params().boundaries.x,
            [Boundary::Inflow(DRAUGHT_SPEED), Boundary::Open]
        );
    }

    /// A lit candle makes smoke: after a third of a second the volume
    /// texture has some non-zero bytes, and the air has started to rise.
    #[test]
    fn a_candle_starts_smoking() {
        let mut r = RoomView::new(RoomKind::Candle).expect("valid scene");
        assert!(r.volume().iter().all(|&b| b == 0));
        r.advance(10);
        assert!(r.volume().iter().any(|&b| b > 0));
        assert!(r.fluid.fields().u[1].iter().any(|&v| v > 0.0));
    }

    /// A frame draws the scene and then the smoke: its commands decode,
    /// and the last draw uses the volume program with volume 0 bound.
    #[test]
    fn a_frame_ends_by_drawing_the_smoke_volume() {
        let mut r = RoomView::new(RoomKind::Kettle).expect("valid scene");
        let words = r.encode(640, 480).to_vec();
        let cmds = CommandBuffer::decode(&words).expect("valid buffer");
        let volume_at = cmds
            .iter()
            .rposition(|c| *c == Command::SetProgram(Program::Volume))
            .expect("volume program");
        let tail = &cmds[volume_at..];
        assert!(tail.contains(&Command::BindVolume(0)));
        assert!(tail
            .iter()
            .any(|c| matches!(c, Command::DrawIndexed { .. })));
        assert_eq!(r.encode_words(), &words[..]);
    }

    /// `room_ny` preserves 24x40x24 at standard resolution, picks a 64^3 cube
    /// at nx=64, and `new_with` rejects out-of-range sizes while propagating
    /// the chosen preconditioner.
    #[test]
    fn room_new_with_scales_grid_and_selects_preconditioner() {
        assert_eq!(room_ny(24, 0.02), 40);
        assert_eq!(room_ny(64, 0.48 / 64.0), 64);
        assert_eq!(room_ny(12, 0.04), 20);
        assert!(RoomView::new_with(RoomKind::Candle, 4, Preconditioner::Multigrid).is_err());
        assert!(RoomView::new_with(RoomKind::Candle, 96, Preconditioner::Multigrid).is_err());

        let r = RoomView::new_with(RoomKind::Candle, 16, Preconditioner::Mic0).expect("valid");
        assert_eq!(r.fluid.grid().dims()[0], 16);
        assert_eq!(r.fluid.params().preconditioner, Preconditioner::Mic0);
    }
}
