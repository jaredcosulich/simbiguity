//! The "night vision" demo's room, in metres, lumens and lux: a colour
//! chart (the 24 patches of the classic photographer's chart) on the back
//! wall of a small room, a red armchair, a blue rug and a green plant, lit
//! by moonlight from the window side and, optionally, one small lamp.
//!
//! Three ways to look at it ([`NightMode`]):
//!
//! - **chart**: the chart under one light dimmed from 500 lux (an office)
//!   to 0.01 lux (a starlit night). Colour drains as it dims, reds first.
//! - **lamp**: the room by moonlight with a lamp beside the chart. Where
//!   the lamplight falls, colour comes back.
//! - **hall**: walking in from a lamplit hall. The eye is still adapted to
//!   the hall, so the room starts black and slowly opens up.

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::vision::{mesopic, photopic_luminance, scotopic_luminance};
use simbiguity_render::{
    catalog_material, Finish, LightSource, Look, Material, Mesh, MeshId, Scene,
};

use crate::camera_scene::{bulb_nits, TUNGSTEN};

/// Which view of the room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NightMode {
    /// The chart under a dimmer.
    Chart = 0,
    /// Moonlight and a lamp.
    Lamp = 1,
    /// Walking in from a lit hall.
    Hall = 2,
}

impl NightMode {
    /// The mode numbered `n` (as the bridge passes it), if there is one.
    pub fn from_index(n: u32) -> Option<NightMode> {
        match n {
            0 => Some(NightMode::Chart),
            1 => Some(NightMode::Lamp),
            2 => Some(NightMode::Hall),
            _ => None,
        }
    }
}

/// The colour chart's 24 patches, row by row from the top left, as linear
/// sRGB reflectances: the published sRGB values of the classic
/// photographer's colour chart, decoded to linear light.
pub const CHART: [[f32; 3]; 24] = [
    [0.171, 0.084, 0.058], // dark skin
    [0.539, 0.305, 0.223], // light skin
    [0.122, 0.195, 0.337], // blue sky
    [0.095, 0.150, 0.056], // foliage
    [0.235, 0.216, 0.440], // blue flower
    [0.136, 0.508, 0.402], // bluish green
    [0.672, 0.209, 0.025], // orange
    [0.080, 0.104, 0.381], // purplish blue
    [0.533, 0.103, 0.125], // moderate red
    [0.112, 0.045, 0.150], // purple
    [0.337, 0.503, 0.052], // yellow green
    [0.745, 0.366, 0.027], // orange yellow
    [0.040, 0.047, 0.305], // blue
    [0.061, 0.296, 0.067], // green
    [0.429, 0.037, 0.045], // red
    [0.799, 0.571, 0.014], // yellow
    [0.497, 0.093, 0.301], // magenta
    [0.002, 0.235, 0.356], // cyan
    [0.896, 0.896, 0.888], // white
    [0.578, 0.578, 0.578], // neutral 8
    [0.352, 0.352, 0.352], // neutral 6.5
    [0.195, 0.195, 0.191], // neutral 5
    [0.091, 0.091, 0.091], // neutral 3.5
    [0.034, 0.034, 0.034], // black
];

/// The chart's red patch (row 3), the one the page reports colour for.
pub const RED_PATCH: usize = 14;

/// Moonlight's colour: sunlight reflected off grey rock, a little warmer
/// than daylight (about 4100 K). Brightness comes from the lux.
pub const MOON: [f32; 3] = [1.0, 0.93, 0.84];

/// A full moon high in a clear sky, lux.
pub const MOONLIGHT_LUX: f64 = 0.1;

/// The lamp's flux, lumens (a small 10 W-equivalent bulb).
pub const LAMP_LUMENS: f64 = 100.0;

/// Where the lamp's bulb is, metres: in front of the chart's left half.
pub const LAMP_AT: Vec3 = Vec3::new(-0.75, 1.55, -1.3);

/// The hall the eye arrives from: a lamplit corridor, cd/m².
pub const HALL_NITS: f64 = 50.0;

/// The room's reflecting surfaces (walls, floor and furniture), m², over
/// which the lamp's lumens spread for the eye's average.
pub const ROOM_AREA_M2: f64 = 30.0;

/// The average reflectance of the room, for the eye's average luminance
/// (a typical interior is mid-grey).
pub const AVERAGE_REFLECTANCE: f64 = 0.18;

/// The slider's range, lux: an office down to a starlit night.
pub const LUX_MIN: f64 = 0.01;
/// The slider's top, lux.
pub const LUX_MAX: f64 = 500.0;

/// The scene's average luminance (cd/m²) the eye adapts to with `lux` of
/// moonlight and the lamp on or off: average illuminance times
/// [`AVERAGE_REFLECTANCE`] over π (a matte surface), weighted the mesopic
/// way so rods count at night.
pub fn average_luminance(lux: f64, lamp: bool) -> f64 {
    let lamp_lux = if lamp {
        LAMP_LUMENS / ROOM_AREA_M2
    } else {
        0.0
    };
    let tint = |c: [f32; 3], e: f64| {
        c.map(|v| f64::from(v) * e * AVERAGE_REFLECTANCE / core::f64::consts::PI)
    };
    let moon = tint(MOON, lux);
    let warm = tint(TUNGSTEN, lamp_lux);
    let rgb = [0, 1, 2].map(|i| moon[i] + warm[i]);
    mesopic(photopic_luminance(rgb), scotopic_luminance(rgb)).luminance
}

fn block(s: &mut Scene, slab: MeshId, centre: Vec3, size: Vec3, m: Material) {
    s.add_node(slab, Mat4::translation(centre) * Mat4::scale(size), m);
}

/// The room with `lux` of moonlight and the lamp on or off, its night
/// vision on or off, exposed at `ev100`.
pub fn night_scene(lux: f64, lamp: bool, vision: bool, ev100: f64) -> Scene {
    let mut s = Scene::new();
    s.post.vision = vision;
    s.clear = [0.0, 0.0, 0.0, 1.0];
    s.ev100 = ev100;
    // Light bounced around the room fills the shadows.
    s.ambient_lux = 0.25 * lux;
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let plaster = catalog_material("lime-plaster", Finish::Raw, 0.0, 0).with_roughness(0.9);
    let oak = catalog_material("oak", Finish::Raw, 0.0, 0).with_roughness(0.55);
    let (r, h) = (2.2, 2.6);
    block(
        &mut s,
        slab,
        Vec3::new(0.0, -0.02, 0.0),
        Vec3::new(2.0 * r, 0.04, 2.0 * r),
        oak,
    );
    block(
        &mut s,
        slab,
        Vec3::new(0.0, h / 2.0, -2.0),
        Vec3::new(2.0 * r, h, 0.08),
        plaster,
    );
    block(
        &mut s,
        slab,
        Vec3::new(-r, h / 2.0, 0.0),
        Vec3::new(0.08, h, 2.0 * r),
        plaster,
    );
    block(
        &mut s,
        slab,
        Vec3::new(r, h / 2.0, 0.0),
        Vec3::new(0.08, h, 2.0 * r),
        plaster,
    );

    // The chart: a dark board and 6 × 4 patches.
    let board = catalog_material("slate", Finish::Raw, 0.0, 0)
        .with_tint([0.2, 0.2, 0.2])
        .with_roughness(0.8);
    block(
        &mut s,
        slab,
        Vec3::new(0.0, 1.35, -1.95),
        Vec3::new(1.12, 0.76, 0.02),
        board,
    );
    let patch = 0.16;
    for (i, c) in CHART.iter().enumerate() {
        let (col, row) = ((i % 6) as f64, (i / 6) as f64);
        let x = -0.45 + col * (patch + 0.02);
        let y = 1.62 - row * (patch + 0.02);
        block(
            &mut s,
            slab,
            Vec3::new(x, y, -1.935),
            Vec3::new(patch, patch, 0.01),
            // Calibration target: Macbeth ColorChecker swatch.
            Material::debug_pbr(*c, 0.85, 0.0),
        );
    }

    // A red armchair, a blue rug and a green plant in a pot.
    let red = catalog_material("velvet", Finish::Raw, 0.0, 1)
        .with_tint(CHART[RED_PATCH])
        .with_roughness(0.7);
    block(
        &mut s,
        slab,
        Vec3::new(1.3, 0.25, -1.0),
        Vec3::new(0.8, 0.5, 0.8),
        red,
    );
    block(
        &mut s,
        slab,
        Vec3::new(1.3, 0.7, -1.33),
        Vec3::new(0.8, 0.5, 0.14),
        red,
    );
    let blue = catalog_material("wool-carpet", Finish::Raw, 0.0, 2)
        .with_tint(CHART[12])
        .with_roughness(0.95);
    block(
        &mut s,
        slab,
        Vec3::new(0.0, 0.005, -0.4),
        Vec3::new(1.6, 0.01, 1.1),
        blue,
    );
    let pot = catalog_material("brick", Finish::Raw, 0.0, 0).with_roughness(0.6);
    block(
        &mut s,
        slab,
        Vec3::new(-1.5, 0.2, -1.4),
        Vec3::new(0.35, 0.4, 0.35),
        pot,
    );
    let leaf = catalog_material("linen", Finish::Raw, 0.0, 3)
        .with_tint(CHART[13])
        .with_roughness(0.6);
    let bush = s.add_mesh(Mesh::sphere(0.35, 10, 14));
    s.add_node(bush, Mat4::translation(Vec3::new(-1.5, 0.75, -1.4)), leaf);

    s.lights.push(LightSource::Sun {
        direction: Vec3::new(0.35, 0.7, 1.0).normalize().unwrap_or(Vec3::Y),
        lux,
        color: MOON,
    });
    if lamp {
        let glass = Material::emissive(TUNGSTEN, 1.0, bulb_nits(LAMP_LUMENS, 0.03) as f32);
        let ball = s.add_mesh(Mesh::sphere(0.03, 10, 14));
        s.add_node(ball, Mat4::translation(LAMP_AT), glass);
        s.lights.push(LightSource::Point {
            position: LAMP_AT,
            lumens: LAMP_LUMENS,
            range: f64::INFINITY,
            color: TUNGSTEN,
        });
    }
    Look::realistic().apply_to_scene(&mut s);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bridge numbers the modes 0, 1, 2; anything else is refused
    /// rather than silently becoming the chart.
    #[test]
    fn modes_come_from_their_numbers() {
        assert_eq!(NightMode::from_index(0), Some(NightMode::Chart));
        assert_eq!(NightMode::from_index(1), Some(NightMode::Lamp));
        assert_eq!(NightMode::from_index(2), Some(NightMode::Hall));
        assert_eq!(NightMode::from_index(3), None);
    }

    /// Every chart patch is a real reflectance, between 0 and 1, and the
    /// red patch is red: its red channel beats the other two.
    #[test]
    fn chart_patches_are_reflectances_and_red_is_red() {
        for c in CHART {
            assert!(c.iter().all(|v| (0.0..=1.0).contains(v)));
        }
        let r = CHART[RED_PATCH];
        assert!(r[0] > 5.0 * r[1] && r[0] > 5.0 * r[2]);
    }

    /// More light, more luminance: the room under the office dimmer is far
    /// brighter than by moonlight, and turning the lamp on brightens a
    /// moonlit room.
    #[test]
    fn average_luminance_rises_with_light() {
        let moon = average_luminance(MOONLIGHT_LUX, false);
        assert!(average_luminance(LUX_MAX, false) > 1000.0 * moon);
        assert!(average_luminance(MOONLIGHT_LUX, true) > moon);
    }

    /// A worked value in daylight, where mesopic luminance is photopic: an
    /// 18 % grey room under 500 lux of moon-coloured light has a luminance
    /// of about 0.18 × 500 / π × Y(moon) ≈ 27 cd/m².
    #[test]
    fn average_luminance_of_an_office() {
        let y = photopic_luminance(MOON.map(f64::from));
        let expected = AVERAGE_REFLECTANCE * LUX_MAX / core::f64::consts::PI * y;
        let l = average_luminance(LUX_MAX, false);
        assert!((l - expected).abs() < 1e-9, "{l} vs {expected}");
    }

    /// The scene carries the settings it was asked for: the vision stage on
    /// or off, the exposure, the moonlight's lux, and a second (point) light
    /// only when the lamp is on.
    #[test]
    fn scene_carries_its_settings() {
        let s = night_scene(0.5, false, true, -3.0);
        assert!(s.post.vision);
        assert_eq!(s.ev100, -3.0);
        assert_eq!(s.lights.len(), 1);
        assert!(matches!(s.lights[0], LightSource::Sun { lux, .. } if lux == 0.5));
        let lit = night_scene(0.5, true, false, -3.0);
        assert!(!lit.post.vision);
        assert_eq!(lit.lights.len(), 2);
        assert!(
            matches!(lit.lights[1], LightSource::Point { lumens, .. } if lumens == LAMP_LUMENS)
        );
    }

    /// The chart is all there: one node per patch, plus the room, the board
    /// and the furniture, and the lamp adds its glowing bulb.
    #[test]
    fn scene_has_every_patch() {
        let dark = night_scene(0.5, false, true, 0.0);
        assert!(dark.nodes.len() >= CHART.len() + 6);
        let lit = night_scene(0.5, true, true, 0.0);
        assert_eq!(lit.nodes.len(), dark.nodes.len() + 1);
    }
}
