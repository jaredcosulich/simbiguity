//! The "camera obscura" demo's room: a dark room with a hole in its front
//! wall, and the sunlit garden outside painted upside down on a white
//! screen that slides back and forth.
//!
//! The optics engine (`simbiguity-optics`) works out the picture from the
//! hole and the screen distance: how bright it is (`E = L·A/f²`) and how
//! blurred (the hole's size and its Airy disc). The renderer only receives
//! those numbers and the garden picture, through a
//! [`LightSource::Projector`] at the hole. Rendering stays a consumer of
//! the optics, never the other way round.

use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_optics::{CameraObscura, ObscuraImage, GREEN};
use simbiguity_render::{
    catalog_material, Finish, LightSource, Look, LookFlags, Material, Mesh, MeshId, OrbitCamera,
    Scene, TextureId,
};

use crate::obscura_garden::{picture, HALF_HEIGHT, HALF_WIDTH};

/// The garden's light, from bright sun to moonlight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sky {
    /// A sunny afternoon.
    Sunny = 0,
    /// A bright overcast day.
    Overcast = 1,
    /// Just after sunset.
    Dusk = 2,
    /// A full moon.
    Moonlight = 3,
}

impl Sky {
    /// The sky numbered `n` (as the bridge passes it), if there is one.
    pub fn from_index(n: u32) -> Option<Sky> {
        match n {
            0 => Some(Sky::Sunny),
            1 => Some(Sky::Overcast),
            2 => Some(Sky::Dusk),
            3 => Some(Sky::Moonlight),
            _ => None,
        }
    }

    /// The luminance of a white wall in the garden, cd/m²: white paint
    /// (reflectance 0.85) under 37 000 lux of sun and sky, 7 400 lux of
    /// overcast, 370 lux of dusk and 0.04 lux of full moon (E·ρ/π).
    pub fn white_luminance(self) -> f64 {
        match self {
            Sky::Sunny => 10_000.0,
            Sky::Overcast => 2_000.0,
            Sky::Dusk => 100.0,
            Sky::Moonlight => 0.01,
        }
    }
}

/// How far the garden is from the hole, metres (the shed and the tree).
pub const GARDEN_DISTANCE: f64 = 20.0;

/// The hole's height above the floor, metres.
pub const HOLE_HEIGHT: f64 = 1.5;

/// The slider ranges: hole diameter in metres, screen distance in metres.
pub const HOLE_MIN: f64 = 0.2e-3;
/// The widest hole, metres.
pub const HOLE_MAX: f64 = 50e-3;
/// The nearest the screen comes to the hole, metres.
pub const SCREEN_MIN: f64 = 1.0;
/// The farthest, metres.
pub const SCREEN_MAX: f64 = 4.0;

/// The room's camera exposure (EV₁₀₀) for a viewer who has just walked
/// in. Fixed, so a wider hole really looks brighter.
pub const EV100: f64 = -5.0;

/// The dimmest white screen (cd/m²) eyes fully adjusted to the dark can
/// still make out: around the absolute threshold of rod vision for a large
/// surface (10⁻⁵ cd/m²). Dimmer than this, adjusted eyes see nothing.
pub const DARKEST_VISIBLE: f64 = 1e-5;

/// The exposure (EV₁₀₀) of eyes adjusted to a screen of `nits` cd/m²:
/// the screen's white lands at 0.6 of full scale, `EV = log₂(L / (1.2 ·
/// 0.6))`, never adjusting past [`DARKEST_VISIBLE`].
pub fn adjusted_ev100(nits: f64) -> f64 {
    let l = nits.max(DARKEST_VISIBLE);
    float::ln(l / (1.2 * 0.6)) / core::f64::consts::LN_2
}

/// The screen's reflectance (white matte board).
pub const SCREEN_ALBEDO: f32 = 0.85;

/// The room's width and height, metres.
const ROOM: (f64, f64) = (4.0, 2.6);

/// The optics of a room with a `hole` metres across and the screen
/// `screen` metres away (both clamped to the sliders' ranges), looking at
/// the garden under `sky`.
pub fn optics(hole: f64, screen: f64, sky: Sky) -> ObscuraImage {
    let hole = clamp_or(hole, HOLE_MIN, HOLE_MAX, 2.44e-3);
    let screen = clamp_or(screen, SCREEN_MIN, SCREEN_MAX, 3.0);
    // Both are within range, so the optics cannot refuse them; fall back
    // to a dark picture rather than panic if that ever changed.
    CameraObscura::new(hole, screen, GREEN)
        .and_then(|room| room.image(sky.white_luminance(), GARDEN_DISTANCE))
        .unwrap_or(ObscuraImage {
            illuminance: 0.0,
            blur: 0.0,
            optimum_hole: 0.0,
            f_number: 0.0,
            magnification: 0.0,
        })
}

/// `v` clamped to `lo..=hi`, or `fallback` if it is not a number.
pub fn clamp_or(v: f64, lo: f64, hi: f64, fallback: f64) -> f64 {
    if v.is_finite() {
        simbiguity_math::clamp_f64(v, lo, hi)
    } else {
        fallback
    }
}

fn block(s: &mut Scene, slab: MeshId, centre: Vec3, size: Vec3, m: Material) {
    s.add_node(slab, Mat4::translation(centre) * Mat4::scale(size), m);
}

/// The room with its hole `hole` metres across and the screen `screen`
/// metres from it, under `sky`, seen by eyes that have just walked in
/// (fixed exposure) or that have `adjusted` to the picture. The garden
/// picture is texture 0.
pub fn obscura_scene(hole: f64, screen: f64, sky: Sky, adjusted: bool) -> Scene {
    let hole = clamp_or(hole, HOLE_MIN, HOLE_MAX, 2.44e-3);
    let screen = clamp_or(screen, SCREEN_MIN, SCREEN_MAX, 3.0);
    let img = optics(hole, screen, sky);
    let mut s = Scene::new();
    s.clear = [0.0, 0.0, 0.0, 1.0];
    s.ev100 = if adjusted {
        adjusted_ev100(img.illuminance * f64::from(SCREEN_ALBEDO) / core::f64::consts::PI)
    } else {
        EV100
    };
    s.ambient_lux = 0.0;
    let picture: TextureId = s.add_texture(picture());
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let dark = catalog_material("concrete", Finish::Raw, 0.0, 0)
        .with_tint([0.75, 0.72, 0.66])
        .with_roughness(0.9);
    let floor = catalog_material("walnut", Finish::Raw, 0.0, 0).with_roughness(0.7);
    let white = Material::debug_pbr([SCREEN_ALBEDO; 3], 0.95, 0.0);
    let (w, h) = ROOM;
    let depth = SCREEN_MAX + 0.5;
    // Floor, ceiling, side walls and the front wall with the hole.
    block(
        &mut s,
        slab,
        Vec3::new(0.0, -0.02, -depth / 2.0),
        Vec3::new(w, 0.04, depth),
        floor,
    );
    block(
        &mut s,
        slab,
        Vec3::new(0.0, h + 0.02, -depth / 2.0),
        Vec3::new(w, 0.04, depth),
        dark,
    );
    for x in [-w / 2.0 - 0.02, w / 2.0 + 0.02] {
        block(
            &mut s,
            slab,
            Vec3::new(x, h / 2.0, -depth / 2.0),
            Vec3::new(0.04, h, depth),
            dark,
        );
    }
    block(
        &mut s,
        slab,
        Vec3::new(0.0, h / 2.0, 0.04),
        Vec3::new(w, h, 0.08),
        dark,
    );
    // The screen: a white board filling the room, slid to `screen`.
    block(
        &mut s,
        slab,
        Vec3::new(0.0, h / 2.0, -screen - 0.02),
        Vec3::new(w, h, 0.04),
        white,
    );
    // The hole, throwing the garden into the room.
    s.lights.push(LightSource::Projector {
        position: Vec3::new(0.0, HOLE_HEIGHT, -0.001),
        direction: Vec3::new(0.0, 0.0, -1.0),
        lux: img.illuminance,
        throw: screen,
        half_width: HALF_WIDTH,
        half_height: HALF_HEIGHT,
        image: picture,
        // The blur disc's radius over the picture's width on the screen.
        blur: (img.blur / 2.0) / (2.0 * HALF_WIDTH * screen),
        range: f64::INFINITY,
        color: [1.0, 1.0, 1.0],
    });
    Look::teaching(LookFlags::ALL.without_probes().without_auto_exposure()).apply_to_scene(&mut s);
    s
}

/// Where the viewer stands: inside the room, off to one side of the hole,
/// looking at the screen.
pub fn obscura_camera(screen: f64) -> OrbitCamera {
    let screen = clamp_or(screen, SCREEN_MIN, SCREEN_MAX, 3.0);
    let far = (screen - 0.25).max(0.6);
    OrbitCamera {
        target: Vec3::new(0.0, 1.3, -screen),
        yaw: 0.3,
        pitch: 0.05,
        distance: far.min(2.8),
        min_distance: 0.3,
        max_distance: far,
        ..OrbitCamera::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The room hands the optics' numbers to the renderer unchanged: the
    /// projector carries the illuminance the optics engine computed for
    /// the hole and the screen, measured at the screen.
    #[test]
    fn the_projector_carries_the_optics() {
        let s = obscura_scene(10e-3, 3.0, Sky::Sunny, false);
        let img = optics(10e-3, 3.0, Sky::Sunny);
        match s.lights[0] {
            LightSource::Projector { lux, throw, .. } => {
                assert_eq!(lux, img.illuminance);
                assert_eq!(throw, 3.0);
            }
            other => panic!("expected a projector, got {other:?}"),
        }
        // 10 000 cd/m² through a 10 mm hole onto a wall 3 m away.
        let expect = 10_000.0 * core::f64::consts::PI * 25e-6 / 9.0;
        assert!((img.illuminance - expect).abs() < 1e-12);
    }

    /// A wider hole gives a brighter, blurrier picture; moonlight gives a
    /// picture a million times dimmer than sun.
    #[test]
    fn hole_and_sky_change_the_picture() {
        let small = optics(2e-3, 3.0, Sky::Sunny);
        let big = optics(20e-3, 3.0, Sky::Sunny);
        assert!(big.illuminance > 90.0 * small.illuminance);
        assert!(big.blur > small.blur);
        let moon = optics(2e-3, 3.0, Sky::Moonlight);
        assert!(moon.illuminance < small.illuminance * 1e-5);
    }

    /// Adjusted eyes expose for the picture, so a dim picture is drawn as
    /// bright as a lit one, but only down to the threshold of vision: by
    /// moonlight they settle at the same exposure as for a picture right
    /// at that threshold, and see (next to) nothing.
    #[test]
    fn adjusted_eyes_stop_at_the_threshold_of_vision() {
        let lit = obscura_scene(20e-3, 3.0, Sky::Sunny, true).ev100;
        let dim = obscura_scene(2e-3, 3.0, Sky::Sunny, true).ev100;
        assert!((lit - dim - 100f64.log2()).abs() < 1e-9, "{lit} {dim}");
        let moon = obscura_scene(2e-3, 3.0, Sky::Moonlight, true).ev100;
        assert_eq!(moon, adjusted_ev100(DARKEST_VISIBLE));
        assert_eq!(obscura_scene(2e-3, 3.0, Sky::Sunny, false).ev100, EV100);
    }

    /// The garden's white wall is a million times brighter in sun than by
    /// full moon (10 000 against 0.01 cd/m²), and each sky is dimmer than
    /// the one before it. Sky numbers from the bridge map back to skies.
    #[test]
    fn skies_get_dimmer_from_sun_to_moon() {
        let l: [f64; 4] = [0, 1, 2, 3].map(|n| Sky::from_index(n).unwrap().white_luminance());
        assert_eq!(l, [10_000.0, 2_000.0, 100.0, 0.01]);
        assert!(l.windows(2).all(|w| w[0] > w[1]));
        assert_eq!(
            Sky::Sunny.white_luminance() / Sky::Moonlight.white_luminance(),
            1e6
        );
    }

    /// Out-of-range and nonsense inputs are clamped, not refused: the
    /// sliders can never build an impossible room.
    #[test]
    fn inputs_are_clamped() {
        assert_eq!(clamp_or(9.0, 1.0, 4.0, 3.0), 4.0);
        assert_eq!(clamp_or(f64::NAN, 1.0, 4.0, 3.0), 3.0);
        assert_eq!(Sky::from_index(9), None);
        assert!(obscura_camera(1.0).max_distance >= 0.6);
    }
}
