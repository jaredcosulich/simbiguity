//! The camera demo's scene: a dark room lit by one bulb, with a window that
//! can let daylight in, built in metres, lumens, lux and cd/m².
//!
//! Its point is the range of brightness. The plaster under the bulb has a
//! luminance of a few cd/m²; the bulb itself about 12 700 cd/m²; the sky in
//! the window 6 000 cd/m² and the patch of sunlight on the floor several
//! thousand more. No single exposure holds all of that: expose for the room
//! and the window blows out to white, expose for the window and the room
//! sinks into black. That is not a flaw of the renderer, it is what any
//! camera (and, less so, an eye) does.

use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_render::{
    catalog_material, CameraPost, Finish, GradingPreset, LightSource, Look, LookFlags, Material,
    Mesh, NodeId, PhysicalCamera, Scene,
};

/// Flux of the bulb: about a 60 W tungsten lamp, lumens.
pub const BULB_LUMENS: f64 = 800.0;
/// Radius of the bulb's glass, metres.
pub const BULB_RADIUS: f64 = 0.04;
/// Where the bulb hangs, metres.
pub const BULB_AT: Vec3 = Vec3::new(0.3, 2.1, -0.5);
/// Luminance of the sky seen through the window, cd/m² (a bright, hazy day).
pub const SKY_NITS: f64 = 6000.0;
/// Luminance of the solar disc framed in the window by day, cd/m² — bright
/// enough to trigger clear lens starbursts and internal coating ghosts.
pub const SUN_DISC_NITS: f64 = 3_500_000.0;
/// Luminance of the window at night, cd/m².
pub const NIGHT_NITS: f64 = 0.02;
/// Illuminance of the sunbeam on the floor, where it lands, lux.
pub const SUNBEAM_LUX: f64 = 25_000.0;
/// Light bounced around the room by its walls with only the bulb on, lux.
pub const BULB_AMBIENT_LUX: f64 = 3.0;
/// Daylight bounced around the room when the window is lit, lux.
pub const DAY_AMBIENT_LUX: f64 = 80.0;

/// Warm tungsten light, normalised so its brightest channel is 1.
pub const TUNGSTEN: [f32; 3] = [1.0, 0.8, 0.58];
/// Daylight from a blue sky.
pub const SKY: [f32; 3] = [0.82, 0.9, 1.0];
/// Direct sunlight, slightly warm.
pub const SUN: [f32; 3] = [1.0, 0.96, 0.9];
/// Lime plaster walls.
pub const PLASTER: [f32; 3] = [0.82, 0.8, 0.75];
/// An oak floor.
pub const OAK: [f32; 3] = [0.45, 0.3, 0.18];
/// A brass ball.
pub const BRASS: [f32; 3] = [0.91, 0.78, 0.42];
/// Glazed ceramic foreground sphere (deep vermilion).
pub const CERAMIC_RED: [f32; 3] = [0.76, 0.17, 0.14];
/// Cobalt blue fan blades (high contrast against pale plaster and window).
pub const FAN_BLADE: [f32; 3] = [0.16, 0.34, 0.62];
/// Warm cream stripe tips on the fan blades so spinning motion reads clearly.
pub const FAN_TIP: [f32; 3] = [0.94, 0.88, 0.72];
/// Dark brushed iron for the fan stand and motor housing.
pub const FAN_IRON: [f32; 3] = [0.14, 0.15, 0.17];
/// World centre of the spinning fan's rotor hub, metres.
pub const FAN_HUB: Vec3 = Vec3::new(-0.55, 1.15, -0.35);
/// Fan angular velocity, rad/s (freezes crisp at 1/1000 s, smears into a disc at 1/15 s).
pub const FAN_OMEGA: f64 = 13.5;
/// Number of rotor blades on the desk fan.
pub const FAN_BLADE_COUNT: usize = 4;
/// Fixed reference frame duration (seconds) for shutter-to-velocity scaling.
pub const CAMERA_FRAME_DT: f64 = 1.0 / 60.0;

/// Node handles for the spinning fan's moving parts so [`crate::camera::CameraView`]
/// can rotate them and update `prev_transform` every frame without rebuilding
/// the scene.
#[derive(Debug, Clone, Default)]
pub struct CameraRig {
    /// Blade and tip nodes paired with their blade index (`0..FAN_BLADE_COUNT`)
    /// and radial offset from [`FAN_HUB`] (metres).
    pub fan_blades: std::vec::Vec<(NodeId, usize, f64)>,
}

/// Computes the world transform for a fan blade/tip piece at rotor angle `angle`
/// (radians), facing roughly toward the camera so tangential velocity lies in
/// the image plane.
pub fn fan_blade_transform(angle: f64, blade_index: usize, radius: f64, size: Vec3) -> Mat4 {
    let theta = angle + (blade_index as f64) * (core::f64::consts::TAU / FAN_BLADE_COUNT as f64);
    let hub_yaw = 38f64.to_radians();
    let base = Mat4::translation(FAN_HUB) * Mat4::rotation(Quat::from_axis_angle(Vec3::Y, hub_yaw));
    let spin = Mat4::rotation(Quat::from_axis_angle(Vec3::Z, theta));
    let pitch = Mat4::rotation(Quat::from_axis_angle(Vec3::Y, 18f64.to_radians()));
    base * spin * Mat4::translation(Vec3::new(0.0, radius, 0.0)) * pitch * Mat4::scale(size)
}

/// Updates every spinning fan blade's current and previous-frame transforms
/// for instantaneous rotor angle `angle` (radians) and angular velocity
/// [`FAN_OMEGA`].
pub fn pose_fan(scene: &mut Scene, rig: &CameraRig, angle: f64) {
    let prev_angle = angle - FAN_OMEGA * CAMERA_FRAME_DT;
    for &(node_id, idx, radius) in &rig.fan_blades {
        let size = if radius > 0.22 {
            Vec3::new(0.075, 0.085, 0.012)
        } else {
            Vec3::new(0.075, 0.19, 0.012)
        };
        let n = scene.node_mut(node_id);
        n.transform = fan_blade_transform(angle, idx, radius, size);
        n.prev_transform = Some(fan_blade_transform(prev_angle, idx, radius, size));
        n.velocity_scale = 1.0;
    }
}

/// The window's z-centre and room dimensions, metres.
const WINDOW_Z: f64 = -0.5;
const ROOM: f64 = 2.0;
const HEIGHT: f64 = 2.6;

/// The luminance of a sphere of `radius` metres giving off `lumens` evenly:
/// its intensity `Φ / 4π` candela spread over the disc it shows, `π r²`.
pub fn bulb_nits(lumens: f64, radius: f64) -> f64 {
    let candela = lumens / (4.0 * core::f64::consts::PI);
    candela / (core::f64::consts::PI * radius * radius)
}

/// The room, exposed at `ev100`, with daylight in the window when
/// `daylight` is true, and the bloom on or off.
pub fn camera_scene(ev100: f64, daylight: bool, bloom: bool) -> Scene {
    let lens = PhysicalCamera {
        focal_length_mm: 35.0,
        focus_m: 3.2,
        ..PhysicalCamera::default()
    };
    let (mut scene, _) =
        camera_scene_with_rig(ev100, daylight, bloom, lens, GradingPreset::Neutral, 0.35);
    scene.ev100 = ev100;
    scene
}

use crate::surface_weather_scenes::{add_block, add_boxes};

#[inline(never)]
fn cat_mat(name: &str, fin: Finish, seed: u64, rough: f32) -> Material {
    catalog_material(name, fin, 0.0, seed).with_roughness(rough)
}

#[inline(never)]
fn add_room_shell(s: &mut Scene, slab: simbiguity_render::MeshId, daylight: bool) {
    let oak = cat_mat("oak", Finish::Raw, 0, 0.55);
    let plaster = cat_mat("lime-plaster", Finish::Raw, 0, 0.9);
    let pane = Material::emissive(
        if daylight { SKY } else { [0.02, 0.025, 0.04] },
        1.0,
        (if daylight { SKY_NITS } else { NIGHT_NITS }) as f32,
    );
    // ROOM = 2.0, HEIGHT = 2.6, WALL = 0.08, WINDOW_Y = 1.45, WINDOW_Z = -0.5, W = 1.2, H = 1.3
    // bottom = 0.8, top = 2.1, back = -1.1, front = 0.1
    const SHELL: &[([f32; 3], [f32; 3], u8)] = &[
        ([0.0, -0.02, 0.0], [4.0, 0.04, 4.0], 0),
        ([0.0, 1.3, -2.0], [4.0, 2.6, 0.08], 1),
        ([-2.0, 0.4, 0.0], [0.08, 0.8, 4.0], 1),
        ([-2.0, 2.35, 0.0], [0.08, 0.5, 4.0], 1),
        ([-2.0, 1.45, -1.55], [0.08, 1.3, 0.9], 1),
        ([-2.0, 1.45, 1.05], [0.08, 1.3, 1.9], 1),
        ([0.0, 2.62, 0.0], [4.0, 0.04, 4.0], 1),
        ([-2.02, 1.45, -0.5], [0.04, 1.3, 1.2], 2),
    ];
    add_boxes(s, slab, &[oak, plaster, pane], SHELL);
}

#[inline(never)]
fn add_depth_props(
    s: &mut Scene,
    slab: simbiguity_render::MeshId,
    ball: simbiguity_render::MeshId,
) {
    let mats = [
        cat_mat("oak", Finish::Raw, 1, 0.42),
        cat_mat("oak", Finish::Raw, 0, 0.45),
        cat_mat("oak", Finish::Raw, 3, 0.5),
        cat_mat("linen", Finish::Raw, 4, 0.65).with_tint([0.18, 0.46, 0.32]),
        cat_mat("linen", Finish::Raw, 5, 0.65).with_tint([0.78, 0.55, 0.16]),
        cat_mat("linen", Finish::Raw, 6, 0.65).with_tint([0.22, 0.32, 0.62]),
    ];
    const PROPS: &[([f32; 3], [f32; 3], u8)] = &[
        ([0.32, 0.44, 0.85], [0.32, 0.88, 0.32], 0),
        ([0.2, 0.4, -1.4], [1.1, 0.8, 0.5], 1),
        ([-0.85, 1.48, -1.84], [0.85, 0.04, 0.24], 2),
        ([-1.12, 1.63, -1.84], [0.085, 0.26, 0.18], 3),
        ([-0.98, 1.61, -1.84], [0.085, 0.22, 0.18], 4),
        ([-0.84, 1.64, -1.84], [0.085, 0.28, 0.18], 5),
    ];
    add_boxes(s, slab, &mats, PROPS);
    let spheres = [
        (
            Vec3::new(0.32, 1.02, 0.85),
            cat_mat("porcelain", Finish::Polished, 2, 0.18).with_tint(CERAMIC_RED),
        ),
        (
            Vec3::new(-0.05, 0.94, -1.4),
            cat_mat("brass", Finish::Raw, 0, 0.25),
        ),
        (
            Vec3::new(0.45, 0.94, -1.4),
            cat_mat("lime-plaster", Finish::Raw, 0, 0.8),
        ),
    ];
    for (pos, mat) in spheres {
        s.add_node(ball, Mat4::translation(pos), mat);
    }
}

#[inline(never)]
fn add_spinning_fan(
    s: &mut Scene,
    slab: simbiguity_render::MeshId,
    ball: simbiguity_render::MeshId,
    fan_angle: f64,
) -> CameraRig {
    let iron = cat_mat("cast-iron", Finish::Raw, 7, 0.32).with_metallic(0.85);
    add_block(
        s,
        slab,
        Vec3::new(FAN_HUB.x, 0.025, FAN_HUB.z),
        Vec3::new(0.36, 0.05, 0.36),
        iron,
    );
    add_block(
        s,
        slab,
        Vec3::new(FAN_HUB.x, FAN_HUB.y * 0.5, FAN_HUB.z),
        Vec3::new(0.05, FAN_HUB.y, 0.05),
        iron,
    );
    let hub_yaw = 38f64.to_radians();
    s.add_node(
        slab,
        Mat4::translation(FAN_HUB - Vec3::new(0.07 * hub_yaw.sin(), 0.0, 0.07 * hub_yaw.cos()))
            * Mat4::rotation(Quat::from_axis_angle(Vec3::Y, hub_yaw))
            * Mat4::scale(Vec3::new(0.14, 0.14, 0.16)),
        iron,
    );
    s.add_node(
        ball,
        Mat4::translation(FAN_HUB) * Mat4::scale(Vec3::new(0.42, 0.42, 0.42)),
        cat_mat("brass", Finish::Polished, 8, 0.22),
    );
    let mut rig = CameraRig::default();
    let blade_mat = cat_mat("lacquer", Finish::Raw, 9, 0.35)
        .with_tint(FAN_BLADE)
        .with_metallic(0.15);
    let tip_mat = cat_mat("lacquer", Finish::Raw, 10, 0.4).with_tint(FAN_TIP);
    for idx in 0..FAN_BLADE_COUNT {
        let inner = s.add_node(slab, Mat4::IDENTITY, blade_mat);
        let tip = s.add_node(slab, Mat4::IDENTITY, tip_mat);
        rig.fan_blades.push((inner, idx, 0.14));
        rig.fan_blades.push((tip, idx, 0.275));
    }
    pose_fan(s, &rig, fan_angle);
    rig
}

/// Builds the full physical-camera room (foreground subject, spinning midground
/// fan, oak cabinet with brass/plaster balls, background wall shelf, hanging
/// bulb, and day/night window) together with its [`CameraRig`].
#[inline(never)]
pub fn camera_scene_with_rig(
    ev100: f64,
    daylight: bool,
    bloom: bool,
    lens: PhysicalCamera,
    grading: GradingPreset,
    fan_angle: f64,
) -> (Scene, CameraRig) {
    let mut s = Scene::new();
    s.ev100 = ev100;
    s.clear = [0.0, 0.0, 0.0, 1.0];
    s.ambient_lux = if daylight {
        DAY_AMBIENT_LUX
    } else {
        BULB_AMBIENT_LUX
    };

    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let ball = s.add_mesh(Mesh::sphere(0.14, 16, 24));
    let bulb = s.add_mesh(Mesh::sphere(BULB_RADIUS, 12, 18));

    add_room_shell(&mut s, slab, daylight);
    add_depth_props(&mut s, slab, ball);
    let rig = add_spinning_fan(&mut s, slab, ball, fan_angle);

    // The bulb on its flex, glowing with its own luminance, and its light.
    add_block(
        &mut s,
        slab,
        Vec3::new(BULB_AT.x, (HEIGHT + BULB_AT.y) / 2.0, BULB_AT.z),
        Vec3::new(0.008, HEIGHT - BULB_AT.y, 0.008),
        cat_mat("rubber", Finish::Raw, 0, 0.6).with_tint([0.5, 0.5, 0.5]),
    );
    let glass = Material::emissive(TUNGSTEN, 0.3, bulb_nits(BULB_LUMENS, BULB_RADIUS) as f32);
    s.add_node(bulb, Mat4::translation(BULB_AT), glass);
    s.lights.push(LightSource::Point {
        position: BULB_AT,
        lumens: BULB_LUMENS,
        range: f64::INFINITY,
        color: TUNGSTEN,
    });

    if daylight {
        s.lights.push(sunbeam());
    }
    Look::teaching(LookFlags::ALL.with_bloom(bloom).without_auto_exposure()).apply_to_scene(&mut s);
    // Add the solar disc after automatic irradiance probes are baked so its
    // multi-million-nit surface drives lens glare without flooding room bounce.
    if daylight {
        let sun_disc = Material::emissive(SUN, 1.0, SUN_DISC_NITS as f32);
        s.add_node(
            ball,
            Mat4::translation(Vec3::new(-1.97, 1.82, -0.68))
                * Mat4::scale(Vec3::new(0.45, 0.45, 0.45)),
            sun_disc,
        );
    }
    let mut cam = CameraPost::realistic();
    cam.lens = lens;
    cam.glare_share = if bloom && lens.blades > 0 {
        if lens.blades >= 9 {
            0.20
        } else {
            0.50
        }
    } else {
        0.0
    };
    cam.chromatic_aberration = 0.001;
    cam.grading = grading;
    cam.frame_dt_s = CAMERA_FRAME_DT;
    s.post.camera = cam;
    (s, rig)
}

/// Sunlight through the window: a spot light just outside it, aimed down
/// into the room so it lands as a bright patch on the floor. Its flux is
/// set so the patch receives [`SUNBEAM_LUX`]: intensity `E · d²` candela,
/// times the cone's solid angle `2π(1 − cos θ)`.
pub fn sunbeam() -> LightSource {
    let position = Vec3::new(-ROOM - 0.6, 2.9, WINDOW_Z);
    let landing = Vec3::new(-0.3, 0.0, WINDOW_Z + 0.3);
    let to = landing - position;
    let d = to.length();
    let outer = 16f64.to_radians();
    let candela = SUNBEAM_LUX * d * d;
    let solid_angle = 2.0 * core::f64::consts::PI * (1.0 - outer.cos());
    LightSource::Spot {
        position,
        direction: to * (1.0 / d),
        lumens: candela * solid_angle,
        inner: 11f64.to_radians(),
        outer,
        range: f64::INFINITY,
        color: SUN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::brdf::illuminance;
    use simbiguity_render::Tone;

    /// An 800 lumen bulb with a glass 4 cm in radius. Spread evenly, 800 lm
    /// is 800 / 4π ≈ 63.66 candela; the bulb shows a disc of π·0.04² ≈
    /// 0.005027 m², so its luminance is 63.66 / 0.005027 ≈ 12 665 cd/m², the
    /// "about 12 700" the demo's page quotes.
    #[test]
    fn an_800_lumen_bulb_glows_at_about_12_700_nits() {
        let nits = bulb_nits(800.0, 0.04);
        assert!((nits - 12_665.15).abs() < 0.5, "{nits}");
    }

    /// The bulb's luminance falls with the square of its size: the same
    /// light from a bulb twice as wide is spread over four times the area.
    #[test]
    fn a_wider_bulb_is_dimmer_by_the_square() {
        let ratio = bulb_nits(800.0, 0.04) / bulb_nits(800.0, 0.08);
        assert!((ratio - 4.0).abs() < 1e-12, "{ratio}");
    }

    /// The sunbeam's flux is chosen so the patch where it lands receives
    /// exactly `SUNBEAM_LUX` on a surface facing it: intensity E·d² over
    /// distance d² gives back E.
    #[test]
    fn the_sunbeam_lands_with_its_stated_lux() {
        let sun = sunbeam();
        let LightSource::Spot { direction, .. } = sun else {
            panic!("the sunbeam is a spot light");
        };
        let landing = Vec3::new(-0.3, 0.0, WINDOW_Z + 0.3);
        let lux = illuminance(&sun, landing, -direction);
        assert!((lux / SUNBEAM_LUX - 1.0).abs() < 1e-6, "{lux}");
    }

    /// Opening the window to daylight adds the sun as a second light and
    /// raises the bounced light from 3 to 80 lux; at night only the bulb
    /// lights the room.
    #[test]
    fn daylight_adds_the_sun() {
        let night = camera_scene(5.0, false, true);
        let day = camera_scene(5.0, true, true);
        assert_eq!(night.lights.len(), 1);
        assert_eq!(day.lights.len(), 2);
        assert_eq!(night.ambient_lux, BULB_AMBIENT_LUX);
        assert_eq!(day.ambient_lux, DAY_AMBIENT_LUX);
    }

    /// The room is always drawn with the filmic look at the camera's EV;
    /// switching the bloom off sets the scattered fraction to zero and
    /// leaves the tone curve alone.
    #[test]
    fn bloom_switch_only_changes_the_scatter() {
        let on = camera_scene(7.0, false, true);
        let off = camera_scene(7.0, false, false);
        assert_eq!(on.ev100, 7.0);
        assert_eq!(on.post.tone, Tone::Filmic);
        assert_eq!(off.post.tone, Tone::Filmic);
        assert!(on.post.bloom > 0.0);
        assert_eq!(off.post.bloom, 0.0);
    }

    /// `camera_scene_with_rig` creates all four fan blades (inner + tip = 8 nodes)
    /// with non-identical `prev_transform` so frame 1 already carries tangential
    /// velocity, and `pose_fan` updates both transforms cleanly as the angle advances.
    #[test]
    fn fan_rig_carries_motion_velocity_and_poses_cleanly() {
        let (mut scene, rig) = camera_scene_with_rig(
            6.0,
            true,
            true,
            PhysicalCamera::default(),
            GradingPreset::DaylightFilm,
            0.2,
        );
        assert_eq!(rig.fan_blades.len(), FAN_BLADE_COUNT * 2);
        assert!(scene.post.camera.enabled);
        assert_eq!(scene.post.camera.grading, GradingPreset::DaylightFilm);
        let first = rig.fan_blades[0].0;
        let x0 = scene.node(first).transform;
        let expected_x0 =
            fan_blade_transform(0.2, 0, rig.fan_blades[0].2, Vec3::new(0.075, 0.19, 0.012));
        assert_eq!(x0, expected_x0);
        assert_ne!(scene.node(first).prev_transform, Some(x0));
        pose_fan(&mut scene, &rig, 0.7);
        assert_ne!(scene.node(first).transform, x0);
        assert_eq!(scene.node(first).velocity_scale, 1.0);
    }
}
