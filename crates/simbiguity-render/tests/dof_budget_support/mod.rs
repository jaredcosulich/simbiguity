//! Scene builder and animation helpers for the 1080p physical-camera depth of
//! field and motion blur performance budget test (`dof_and_blur_cost_1080p`).

mod room;
mod uniforms;
mod verify;

use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_render::pipeline::VELOCITY_TILE_SIZE;
use simbiguity_render::tonemap::ev100;
use simbiguity_render::{
    CameraPost, GradingPreset, Material, Mesh, MeshId, NodeId, OrbitCamera, PhysicalCamera, Post,
    Scene,
};

use room::{add_depth_props, add_room_lights, add_room_shell};

pub use verify::{
    assert_camera_off_skips_dof_and_blur, assert_valid_1080p_dof_frame, DofPassExpectation,
};

pub const WIDTH: u32 = 1920;
pub const HEIGHT: u32 = 1080;
pub const HALF_WIDTH: u32 = WIDTH / 2;
pub const HALF_HEIGHT: u32 = HEIGHT / 2;
pub const TILE_WIDTH: u32 = WIDTH.div_ceil(VELOCITY_TILE_SIZE);
pub const TILE_HEIGHT: u32 = HEIGHT.div_ceil(VELOCITY_TILE_SIZE);

pub const FRAME_DT: f64 = 1.0 / 60.0;
pub const FAN_BLADE_COUNT: usize = 4;
pub const FAN_MOVING_NODE_COUNT: usize = FAN_BLADE_COUNT * 2;
pub const FAN_OMEGA: f64 = 13.5;

const FAN_HUB: Vec3 = Vec3::new(-0.55, 1.15, -0.35);

/// Physical-camera room scene containing foreground, midground, and background
/// props at distinct depths, a four-blade spinning desk fan with per-frame
/// `prev_transform` motion vectors, a tungsten bulb, and a sunlit window.
pub struct CameraRigScene {
    pub scene: Scene,
    fan_blades: Vec<(NodeId, usize, f64)>,
    fan_angle: f64,
}

/// Computes the world transform for one fan blade segment (`radius` from the
/// hub) at rotor angle `angle` (radians).
fn fan_blade_transform(angle: f64, blade_index: usize, radius: f64, size: Vec3) -> Mat4 {
    let theta = angle + (blade_index as f64) * (core::f64::consts::TAU / FAN_BLADE_COUNT as f64);
    let base = Mat4::translation(FAN_HUB)
        * Mat4::rotation(Quat::from_axis_angle(Vec3::Y, 38f64.to_radians()));
    let spin = Mat4::rotation(Quat::from_axis_angle(Vec3::Z, theta));
    let pitch = Mat4::rotation(Quat::from_axis_angle(Vec3::Y, 18f64.to_radians()));
    base * spin * Mat4::translation(Vec3::new(0.0, radius, 0.0)) * pitch * Mat4::scale(size)
}

/// Adds the static fan stand plus 8 moving blade/tip nodes whose transforms
/// advance every frame so `Program::Velocity` and McGuire motion blur run.
fn add_spinning_fan(
    scene: &mut Scene,
    slab: MeshId,
    ball: MeshId,
    initial_angle: f64,
) -> Vec<(NodeId, usize, f64)> {
    let iron = Material::pbr([0.14, 0.15, 0.17], 0.32, 0.85);
    let hub = Material::pbr([0.91, 0.78, 0.42], 0.22, 1.0);
    let blade_mat = Material::pbr([0.16, 0.34, 0.62], 0.35, 0.15);
    let tip_mat = Material::pbr([0.94, 0.88, 0.72], 0.40, 0.0);

    scene.add_node(
        slab,
        Mat4::translation(Vec3::new(FAN_HUB.x, 0.025, FAN_HUB.z))
            * Mat4::scale(Vec3::new(0.36, 0.05, 0.36)),
        iron,
    );
    scene.add_node(
        slab,
        Mat4::translation(Vec3::new(FAN_HUB.x, 0.575, FAN_HUB.z))
            * Mat4::scale(Vec3::new(0.05, 1.15, 0.05)),
        iron,
    );
    scene.add_node(
        ball,
        Mat4::translation(FAN_HUB) * Mat4::scale(Vec3::new(0.42, 0.42, 0.42)),
        hub,
    );

    let mut blades = Vec::with_capacity(FAN_MOVING_NODE_COUNT);
    for idx in 0..FAN_BLADE_COUNT {
        let inner = scene.add_node(slab, Mat4::IDENTITY, blade_mat);
        let tip = scene.add_node(slab, Mat4::IDENTITY, tip_mat);
        blades.push((inner, idx, 0.14));
        blades.push((tip, idx, 0.275));
    }
    pose_fan_nodes(scene, &blades, initial_angle, FRAME_DT);
    blades
}

/// Updates every moving blade node's current and previous-frame transforms.
fn pose_fan_nodes(scene: &mut Scene, blades: &[(NodeId, usize, f64)], angle: f64, dt: f64) {
    let prev_angle = angle - FAN_OMEGA * dt;
    for &(node_id, idx, radius) in blades {
        let size = if radius > 0.22 {
            Vec3::new(0.075, 0.085, 0.012)
        } else {
            Vec3::new(0.075, 0.19, 0.012)
        };
        let node = scene.node_mut(node_id);
        node.transform = fan_blade_transform(angle, idx, radius, size);
        node.prev_transform = Some(fan_blade_transform(prev_angle, idx, radius, size));
        node.velocity_scale = 1.0;
    }
}

/// Builds the initial portrait-style physical camera: 50 mm full-frame lens at
/// f/1.8 focused at 2.0 m, 1/30 s shutter (2× frame time for visible fan motion
/// blur), ISO 400 grain, and `DaylightFilm` 32³ colour grading LUT.
fn initial_camera_post() -> CameraPost {
    let mut cam = CameraPost::realistic();
    cam.lens = PhysicalCamera {
        focal_length_mm: 50.0,
        f_number: 1.8,
        shutter_s: 1.0 / 30.0,
        iso: 400.0,
        focus_m: 2.0,
        ..PhysicalCamera::default()
    };
    cam.chromatic_aberration = 0.001;
    cam.grading = GradingPreset::DaylightFilm;
    cam.frame_dt_s = FRAME_DT;
    cam.frame_index = 0;
    cam
}

impl CameraRigScene {
    /// Builds the 1080p physical-camera room scene with HDR filmic + TAA post,
    /// wide-aperture DOF, shutter motion blur, vignetting, ISO grain, and a
    /// 32³ `DaylightFilm` grading LUT.
    pub fn new() -> Self {
        let mut scene = Scene::new();
        scene.ambient_lux = 80.0;
        scene.clear = [0.0, 0.0, 0.0, 1.0];

        let slab = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let ball = scene.add_mesh(Mesh::sphere(0.14, 16, 24));
        let bulb = scene.add_mesh(Mesh::sphere(0.04, 12, 18));

        add_room_shell(&mut scene, slab);
        add_depth_props(&mut scene, slab, ball);
        let fan_angle = 0.35;
        let fan_blades = add_spinning_fan(&mut scene, slab, ball, fan_angle);
        add_room_lights(&mut scene, bulb);

        let cam = initial_camera_post();
        scene.ev100 = ev100(cam.lens.f_number, cam.lens.shutter_s, cam.lens.iso);
        scene.post = Post::filmic().with_taa(true);
        scene.post.camera = cam;

        Self {
            scene,
            fan_blades,
            fan_angle,
        }
    }

    /// Advances the spinning fan by `dt` seconds, updates `transform` and
    /// `prev_transform` on all moving blade nodes, and increments `frame_index`.
    pub fn step_fan_and_frame(&mut self, dt: f64) {
        self.fan_angle += FAN_OMEGA * dt;
        pose_fan_nodes(&mut self.scene, &self.fan_blades, self.fan_angle, dt);
        self.scene.post.camera.frame_index = self.scene.post.camera.frame_index.wrapping_add(1);
    }

    /// Switches mid-sequence to a slower shutter (`1/15 s`), slightly stopped-down
    /// aperture (`f/2.8`), deeper focus (`3.0 m`), and higher sensor sensitivity
    /// (`ISO 1600`) so DOF, motion-blur, vignette, and grain uniforms all update.
    pub fn switch_to_slow_shutter_low_light(&mut self) {
        let lens = &mut self.scene.post.camera.lens;
        lens.f_number = 2.8;
        lens.shutter_s = 1.0 / 15.0;
        lens.iso = 1600.0;
        lens.focus_m = 3.0;
        self.scene.ev100 = ev100(lens.f_number, lens.shutter_s, lens.iso);
    }

    /// Switches the active 32³ colour-grading LUT preset.
    pub fn switch_grading(&mut self, preset: GradingPreset) {
        self.scene.post.camera.grading = preset;
    }

    /// Enables or disables the physical-camera post-processing stage.
    pub fn set_camera_post_enabled(&mut self, enabled: bool) {
        self.scene.post.camera.enabled = enabled;
    }

    /// Returns a copy of the active [`CameraPost`].
    pub fn camera_post(&self) -> CameraPost {
        self.scene.post.camera
    }

    /// Returns the number of moving fan-blade nodes carrying `prev_transform`.
    pub fn moving_node_count(&self) -> usize {
        self.fan_blades.len()
    }
}

/// Default 50 mm orbit camera framing the foreground ceramic sphere, spinning
/// midground desk fan, and background wall shelf.
pub fn default_camera() -> OrbitCamera {
    let lens = initial_camera_post().lens;
    OrbitCamera {
        target: Vec3::new(-0.15, 1.05, -0.35),
        yaw: 0.22,
        pitch: 6f64.to_radians(),
        distance: 2.35,
        fov_y: lens.fov_y(f64::from(WIDTH) / f64::from(HEIGHT)),
        near: 0.1,
        far: 40.0,
        ..OrbitCamera::default()
    }
}
