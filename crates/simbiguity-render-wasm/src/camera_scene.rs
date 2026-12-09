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

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{LightSource, Look, LookFlags, Material, Mesh, Scene};

/// Flux of the bulb: about a 60 W tungsten lamp, lumens.
pub const BULB_LUMENS: f64 = 800.0;
/// Radius of the bulb's glass, metres.
pub const BULB_RADIUS: f64 = 0.04;
/// Where the bulb hangs, metres.
pub const BULB_AT: Vec3 = Vec3::new(0.3, 2.1, -0.5);
/// Luminance of the sky seen through the window, cd/m² (a bright, hazy day).
pub const SKY_NITS: f64 = 6000.0;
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

/// The window opening in the left wall: centre `(y, z)` and size, metres.
const WINDOW_Y: f64 = 1.45;
const WINDOW_Z: f64 = -0.5;
const WINDOW_W: f64 = 1.2;
const WINDOW_H: f64 = 1.3;
const ROOM: f64 = 2.0;
const HEIGHT: f64 = 2.6;
const WALL: f64 = 0.08;

/// The luminance of a sphere of `radius` metres giving off `lumens` evenly:
/// its intensity `Φ / 4π` candela spread over the disc it shows, `π r²`.
pub fn bulb_nits(lumens: f64, radius: f64) -> f64 {
    let candela = lumens / (4.0 * core::f64::consts::PI);
    candela / (core::f64::consts::PI * radius * radius)
}

/// The room, exposed at `ev100`, with daylight in the window when
/// `daylight` is true, and the bloom on or off.
pub fn camera_scene(ev100: f64, daylight: bool, bloom: bool) -> Scene {
    let mut s = Scene::new();
    s.ev100 = ev100;
    s.clear = [0.0, 0.0, 0.0, 1.0];
    s.ambient_lux = if daylight {
        DAY_AMBIENT_LUX
    } else {
        BULB_AMBIENT_LUX
    };

    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let ball = s.add_mesh(Mesh::sphere(0.14, 24, 36));
    let bulb = s.add_mesh(Mesh::sphere(BULB_RADIUS, 16, 24));
    let block = |s: &mut Scene, centre: Vec3, size: Vec3, m: Material| {
        s.add_node(slab, Mat4::translation(centre) * Mat4::scale(size), m);
    };
    let plaster = Material::pbr(PLASTER, 0.9, 0.0);

    // Floor, back wall, and the left wall built around the window opening.
    block(
        &mut s,
        Vec3::new(0.0, -0.02, 0.0),
        Vec3::new(2.0 * ROOM, 0.04, 2.0 * ROOM),
        Material::pbr(OAK, 0.55, 0.0),
    );
    block(
        &mut s,
        Vec3::new(0.0, HEIGHT / 2.0, -ROOM),
        Vec3::new(2.0 * ROOM, HEIGHT, WALL),
        plaster,
    );
    let (bottom, top) = (WINDOW_Y - WINDOW_H / 2.0, WINDOW_Y + WINDOW_H / 2.0);
    let (back, front) = (WINDOW_Z - WINDOW_W / 2.0, WINDOW_Z + WINDOW_W / 2.0);
    let x = -ROOM;
    let wall = |s: &mut Scene, y0: f64, y1: f64, z0: f64, z1: f64| {
        let centre = Vec3::new(x, (y0 + y1) / 2.0, (z0 + z1) / 2.0);
        block(s, centre, Vec3::new(WALL, y1 - y0, z1 - z0), plaster);
    };
    wall(&mut s, 0.0, bottom, -ROOM, ROOM);
    wall(&mut s, top, HEIGHT, -ROOM, ROOM);
    wall(&mut s, bottom, top, -ROOM, back);
    wall(&mut s, bottom, top, front, ROOM);

    // The ceiling.
    block(
        &mut s,
        Vec3::new(0.0, HEIGHT + 0.02, 0.0),
        Vec3::new(2.0 * ROOM, 0.04, 2.0 * ROOM),
        plaster,
    );

    // The window: a pane glowing with the sky behind it. Glass reflects
    // almost nothing back into the room, so at night it is nearly black.
    let mut pane = Material::pbr(if daylight { SKY } else { [0.02, 0.025, 0.04] }, 1.0, 0.0);
    pane.emissive = (if daylight { SKY_NITS } else { NIGHT_NITS }) as f32;
    block(
        &mut s,
        Vec3::new(x - WALL / 4.0, WINDOW_Y, WINDOW_Z),
        Vec3::new(WALL / 2.0, WINDOW_H, WINDOW_W),
        pane,
    );

    // A cabinet with a brass and a plaster ball on it.
    block(
        &mut s,
        Vec3::new(0.2, 0.4, -1.4),
        Vec3::new(1.1, 0.8, 0.5),
        Material::pbr(OAK, 0.45, 0.0),
    );
    s.add_node(
        ball,
        Mat4::translation(Vec3::new(-0.05, 0.94, -1.4)),
        Material::pbr(BRASS, 0.25, 1.0),
    );
    s.add_node(
        ball,
        Mat4::translation(Vec3::new(0.45, 0.94, -1.4)),
        Material::pbr(PLASTER, 0.8, 0.0),
    );

    // The bulb on its flex, glowing with its own luminance, and its light.
    block(
        &mut s,
        Vec3::new(BULB_AT.x, (HEIGHT + BULB_AT.y) / 2.0, BULB_AT.z),
        Vec3::new(0.008, HEIGHT - BULB_AT.y, 0.008),
        Material::pbr([0.05; 3], 0.6, 0.0),
    );
    let mut glass = Material::pbr(TUNGSTEN, 0.3, 0.0);
    glass.emissive = bulb_nits(BULB_LUMENS, BULB_RADIUS) as f32;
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
    s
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
}
