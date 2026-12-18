//! The indirect light demo's Foyer, built in metres, lumens and lux.
//!
//! ```text
//!            hall (lamplit, cream walls)
//!   z = −10   ┌──────┐
//!             │  ●   │  hall lamp
//!   z = −6 ┌──┘ door └──┐
//!          │            │
//!          │     ✶      ▯ window (moonlight from +x)
//!          │ chandelier │
//!   z = 0  └────────────┘
//!         x = 0        x = 6
//! ```
//!
//! Red wallpaper, a white ceiling and a dark polished floor: the three
//! things indirect light shows best. The chandelier lights the walls; the
//! walls throw red light onto the ceiling; the floor mirrors the bright
//! doorway. Switch the chandelier off and the room falls to the moonlight
//! coming through the window.

use std::vec::Vec;

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{
    catalog_material, Aabb, Finish, GiScene, LightSource, Look, Material, Mesh, MeshId, NodeId,
    ProbeGrid, ProbeSettings, Probes, ReflectionProbeSpec, ReflectionProbes, Scene, Shadow,
};

/// The Foyer's inside: 6 m square, 3.2 m to the ceiling.
pub const FOYER: Aabb = Aabb {
    min: Vec3::new(0.0, 0.0, -6.0),
    max: Vec3::new(6.0, 3.2, 0.0),
};
/// Wall thickness, metres (walls stand outside the Foyer's box).
pub const WALL: f64 = 0.15;
/// The doorway to the hall, in the north wall: x range and height.
pub const DOOR: (f64, f64, f64) = (2.4, 3.6, 2.4);
/// The window in the east wall: z range and sill/head heights.
pub const WINDOW: (f64, f64, f64, f64) = (-3.8, -2.2, 0.9, 2.5);
/// The hall beyond the doorway: x range and far end.
pub const HALL: (f64, f64, f64) = (1.8, 4.2, -10.0);
/// Combined interior box spanned by the probes: both the Foyer (`z ∈ [-6, 0]`)
/// and the lamplit hall beyond the doorway (`z ∈ [-10, -6.15]`), capped at the
/// hall's 3.0 m ceiling so the top probe layer stays in open air in both rooms
/// while `ProbeGrid::coverage()` still covers the 3.2 m Foyer ceiling.
pub const INTERIOR: Aabb = Aabb {
    min: Vec3::new(0.0, 0.0, HALL.2),
    max: Vec3::new(6.0, 3.0, 0.0),
};
/// Where the chandelier's light hangs.
pub const CHANDELIER_AT: Vec3 = Vec3::new(3.0, 2.45, -3.0);
/// The chandelier's output: six 500 lm candle bulbs.
pub const CHANDELIER_LUMENS: f64 = 3000.0;
/// The hall's ceiling lamp.
pub const HALL_LAMP_AT: Vec3 = Vec3::new(3.0, 2.6, -8.4);
/// The hall lamp's output, lumens.
pub const HALL_LAMP_LUMENS: f64 = 1500.0;
/// Moonlight through the window, lux. A real full moon gives about 0.25;
/// this one is twelve times brighter, because the demo's camera does not
/// adapt to the dark the way an eye does.
pub const MOON_LUX: f64 = 3.0;
/// The moon's colour (linear RGB): moonlight is sunlight, but the eye in
/// the dark sees it blue, and so do films.
pub const MOON_COLOR: [f32; 3] = [0.55, 0.68, 1.0];
/// Toward the moon: low in the east, so it slants in through the window.
pub const MOON_TOWARD: Vec3 = Vec3::new(0.82, 0.5, 0.28);
/// Night sky seen through the window by escaping rays, nits.
pub const NIGHT_SKY: [f64; 3] = [0.004, 0.006, 0.012];
/// Exposure for a lamplit interior.
pub const EV100: f64 = 4.0;
/// Light index of the chandelier.
pub const CHANDELIER: usize = 0;
/// About how far apart the Foyer's probes are, metres: 108 of them,
/// 6 × 3 × 6, spanning the room. An even count across keeps every probe
/// off the room's middle, where the chandelier's rod hangs: an odd count
/// would put a probe inside it.
pub const PROBE_SPACING: f64 = 1.25;
/// Rays each Foyer probe shades a frame.
pub const PROBE_RAYS: usize = 48;
/// How far in from each wall the outermost probes float, metres.
/// (Less than the 0.1 m gap between the bench and the east wall, so no
/// probe touches the bench.)
pub const PROBE_INSET: f64 = 0.08;

/// The candle bulbs' colour when lit.
pub const BULB_LIT: [f32; 3] = [1.0, 0.82, 0.55];
/// …and when dark.
pub const BULB_DARK: [f32; 3] = [0.06, 0.05, 0.04];

/// The Foyer (or Sofa studio) and what [`crate::indirect::IndirectView`] needs to animate it.
#[derive(Debug, Clone)]
pub struct Foyer {
    /// Everything drawable, with the probes.
    pub scene: Scene,
    /// The chandelier's bulbs, whose colour follows the filament.
    pub bulbs: Vec<NodeId>,
    /// Fixture nodes belonging to the primary movable lamp, paired with their
    /// original transforms so sliding the lamp moves both geometry and light.
    pub lamp_nodes: Vec<(NodeId, Mat4)>,
    /// Base world-space position of light 0 (the movable chandelier / pendant).
    pub lamp_base: Vec3,
    /// Nominal output (lumens) of light 0 when fully on.
    pub lamp_lumens: f64,
}

struct Builder {
    s: Scene,
    cube: MeshId,
}

/// A lamp's glass, drawn flat in `color`. Marked emissive so the shadow
/// maps treat it as the light itself: the chandelier's point light sits
/// among its six bulbs, and opaque bulbs would throw six round shadows up
/// the walls. (The unlit shader ignores the strength; the probes see only
/// PBR surfaces, so the glass adds no light twice.)
fn lamp_glass(color: [f32; 3]) -> Material {
    Material::unlit(color).with_emissive(1.0)
}

impl Builder {
    fn slab(&mut self, min: Vec3, max: Vec3, material: Material) -> NodeId {
        let t = Mat4::translation((min + max) * 0.5) * Mat4::scale(max - min);
        self.s.add_node(self.cube, t, material)
    }
}

/// The Foyer's probes: a grid spanning it wall to wall, about
/// [`PROBE_SPACING`] apart, each shading [`PROBE_RAYS`] rays and all of
/// them updating every frame. Each update keeps 80 % of the old light.
/// Alone that would take a change 90 % of the way in 10 updates, but the
/// bounce light feeds itself (the walls light the probes that light the
/// walls), so it takes more like 25: under half a second at 60 frames a
/// second, and with no pop.
pub fn foyer_probes() -> Probes {
    // 6 × 3 × 6 = 108 probes spanning both the Foyer and the lamplit hall
    // beyond the doorway, keeping every probe clear of the north dividing wall
    // (z ∈ [-6.15, -6.00]), hall side walls (x ∈ [1.65, 1.80] and [4.20, 4.35]),
    // hall ceiling (y ∈ [3.00, 3.10]), and Foyer furniture.
    let counts = [6, 3, 6];
    let size = INTERIOR.size();
    let inset = Vec3::new(PROBE_INSET, PROBE_INSET, PROBE_INSET);
    let span = size - inset * 2.0;
    let grid = ProbeGrid {
        origin: INTERIOR.min + inset,
        spacing: Vec3::new(
            span.x / (counts[0] - 1) as f64,
            span.y / (counts[1] - 1) as f64,
            span.z / (counts[2] - 1) as f64,
        ),
        counts,
    };
    let settings = ProbeSettings {
        rays_per_probe: PROBE_RAYS,
        rays_per_frame: PROBE_RAYS * grid.len(),
        hysteresis: 0.8,
        max_distance: 16.0,
        normal_bias: 0.2,
        ..ProbeSettings::default()
    };
    Probes::new(grid, settings)
}

/// Live local reflection probe spanning the Foyer for time-sliced
/// one-face-per-frame specular updates as the chandelier warms and cools.
pub(crate) fn foyer_reflection_probes() -> ReflectionProbes {
    let mut spec = ReflectionProbeSpec::from_bounds(&FOYER);
    spec.position = Vec3::new(3.0, 1.5, -3.0);
    ReflectionProbes::from_specs_sized(&[spec], 32, 16)
}

/// Captures one cube face of the Foyer's live reflection probe against `gi`.
pub(crate) fn step_foyer_reflection_probe(scene: &mut Scene, gi: &GiScene) -> bool {
    let Some(mut rp) = scene.reflection_probes.take() else {
        return false;
    };
    let updated = rp.capture_one_face_gi(gi, scene);
    scene.reflection_probes = Some(rp);
    updated
}

/// Parks or restores the Foyer's live irradiance and reflection probes when
/// toggling probe lighting on or off.
pub(crate) fn sync_foyer_probes(
    scene: &mut Scene,
    parked: &mut Option<Probes>,
    parked_refl: &mut Option<ReflectionProbes>,
    want_probes: bool,
) {
    if want_probes && scene.probes.is_none() {
        scene.probes = parked.take();
        scene.reflection_probes = parked_refl.take();
    } else if !want_probes && scene.probes.is_some() {
        *parked = scene.probes.take();
        *parked_refl = scene.reflection_probes.take();
    }
}

/// Builds the Foyer.
pub fn foyer() -> Foyer {
    let mut s = Scene::new();
    s.ev100 = EV100;
    // Outside the probes (the hall) a little even fill stands in for the
    // bounce light the probes would give.
    s.ambient_lux = 4.0;
    s.clear = [0.0, 0.0, 0.0, 1.0];
    let cube = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let ball = s.add_mesh(Mesh::sphere(0.09, 16, 24));
    let bulb = s.add_mesh(Mesh::sphere(0.035, 6, 8));
    let mut b = Builder { s, cube };

    let wallpaper = catalog_material("paper", Finish::Raw, 0.0, 0)
        .with_tint([0.64, 0.08, 0.07])
        .with_roughness(0.85);
    let plaster = catalog_material("lime-plaster", Finish::Raw, 0.0, 0).with_roughness(0.9);
    let floor = catalog_material("walnut", Finish::Raw, 0.0, 0)
        .with_roughness(0.12)
        .with_clearcoat(0.0, 0.0);
    let skirting = catalog_material("lime-plaster", Finish::Raw, 0.0, 0).with_roughness(0.5);
    let hall_paint = catalog_material("lime-plaster", Finish::Raw, 0.0, 0)
        .with_tint([1.0, 0.96, 0.88])
        .with_roughness(0.85);
    let oak = catalog_material("walnut", Finish::Raw, 0.0, 0)
        .with_roughness(0.4)
        .with_clearcoat(0.0, 0.0);
    let brass = catalog_material("brass", Finish::Raw, 0.0, 0).with_roughness(0.25);

    let (x0, x1) = (FOYER.min.x, FOYER.max.x);
    let (z0, z1) = (FOYER.min.z, FOYER.max.z);
    let h = FOYER.max.y;
    let w = WALL;

    // Floor and ceiling.
    b.slab(Vec3::new(x0, -0.1, z0), Vec3::new(x1, 0.0, z1), floor);
    b.slab(Vec3::new(x0, h, z0), Vec3::new(x1, h + 0.1, z1), plaster);

    // South and west walls, whole.
    b.slab(
        Vec3::new(x0 - w, 0.0, z1),
        Vec3::new(x1 + w, h, z1 + w),
        wallpaper,
    );
    b.slab(
        Vec3::new(x0 - w, 0.0, z0 - w),
        Vec3::new(x0, h, z1),
        wallpaper,
    );
    // North wall, around the doorway.
    let (dx0, dx1, dh) = DOOR;
    b.slab(
        Vec3::new(x0 - w, 0.0, z0 - w),
        Vec3::new(dx0, h, z0),
        wallpaper,
    );
    b.slab(
        Vec3::new(dx1, 0.0, z0 - w),
        Vec3::new(x1 + w, h, z0),
        wallpaper,
    );
    b.slab(Vec3::new(dx0, dh, z0 - w), Vec3::new(dx1, h, z0), wallpaper);
    // East wall, around the window.
    let (wz0, wz1, sill, head) = WINDOW;
    b.slab(
        Vec3::new(x1, 0.0, z0 - w),
        Vec3::new(x1 + w, h, wz0),
        wallpaper,
    );
    b.slab(Vec3::new(x1, 0.0, wz1), Vec3::new(x1 + w, h, z1), wallpaper);
    b.slab(
        Vec3::new(x1, 0.0, wz0),
        Vec3::new(x1 + w, sill, wz1),
        wallpaper,
    );
    b.slab(
        Vec3::new(x1, head, wz0),
        Vec3::new(x1 + w, h, wz1),
        wallpaper,
    );
    // Skirting boards along the solid walls.
    let sk = 0.14;
    b.slab(
        Vec3::new(x0, 0.0, z1 - 0.02),
        Vec3::new(x1, sk, z1),
        skirting,
    );
    b.slab(
        Vec3::new(x0, 0.0, z0),
        Vec3::new(x0 + 0.02, sk, z1),
        skirting,
    );

    // The hall: floor, ceiling, walls and its end.
    let (hx0, hx1, hz) = HALL;
    let hh = 3.0;
    b.slab(Vec3::new(hx0, -0.1, hz), Vec3::new(hx1, 0.0, z0 - w), floor);
    b.slab(
        Vec3::new(hx0, hh, hz),
        Vec3::new(hx1, hh + 0.1, z0 - w),
        plaster,
    );
    b.slab(
        Vec3::new(hx0 - w, 0.0, hz),
        Vec3::new(hx0, hh, z0 - w),
        hall_paint,
    );
    b.slab(
        Vec3::new(hx1, 0.0, hz),
        Vec3::new(hx1 + w, hh, z0 - w),
        hall_paint,
    );
    b.slab(
        Vec3::new(hx0 - w, 0.0, hz - w),
        Vec3::new(hx1 + w, hh, hz),
        hall_paint,
    );
    // Close the gap between the hall's ceiling and the Foyer's.
    b.slab(Vec3::new(hx0, hh, z0 - w), Vec3::new(hx1, h, z0), wallpaper);

    // A console table against the west wall with brass balls on it, and a
    // bench under the window.
    let t0 = Vec3::new(0.0, 0.0, -3.6);
    b.slab(
        t0 + Vec3::new(0.05, 0.82, 0.0),
        t0 + Vec3::new(0.5, 0.86, 1.4),
        oak,
    );
    for (dx, dz) in [(0.1, 0.08), (0.42, 0.08), (0.1, 1.3), (0.42, 1.3)] {
        let p = t0 + Vec3::new(dx, 0.0, dz);
        b.slab(p, p + Vec3::new(0.04, 0.82, 0.04), oak);
    }
    for dz in [0.35, 0.7, 1.05] {
        let p = t0 + Vec3::new(0.28, 0.95, dz);
        b.s.add_node(ball, Mat4::translation(p), brass);
    }
    b.slab(Vec3::new(5.4, 0.0, -3.7), Vec3::new(5.9, 0.45, -2.3), oak);
    // A brass umbrella stand by the doorway.
    b.slab(
        Vec3::new(1.7, 0.0, -5.75),
        Vec3::new(1.95, 0.6, -5.5),
        brass,
    );

    // The chandelier: a rod from the ceiling, a brass cross of arms, a
    // candle bulb at each of six points around it. The light hangs just
    // below the brass, so the arms shade the ceiling (as a real
    // chandelier's do) rather than throwing streaks across the walls.
    let c = CHANDELIER_AT;
    let mut lamp_nodes = Vec::new();
    let rod = b.slab(
        Vec3::new(c.x - 0.015, c.y + 0.12, c.z - 0.015),
        Vec3::new(c.x + 0.015, h, c.z + 0.015),
        brass,
    );
    lamp_nodes.push((rod, b.s.nodes[rod.0].transform));
    let arm_x = b.slab(
        Vec3::new(c.x - 0.45, c.y + 0.10, c.z - 0.02),
        Vec3::new(c.x + 0.45, c.y + 0.12, c.z + 0.02),
        brass,
    );
    lamp_nodes.push((arm_x, b.s.nodes[arm_x.0].transform));
    let arm_z = b.slab(
        Vec3::new(c.x - 0.02, c.y + 0.10, c.z - 0.45),
        Vec3::new(c.x + 0.02, c.y + 0.12, c.z + 0.45),
        brass,
    );
    lamp_nodes.push((arm_z, b.s.nodes[arm_z.0].transform));
    let mut bulbs = Vec::new();
    for k in 0..6 {
        let a = k as f64 * core::f64::consts::PI / 3.0;
        let (sa, ca) = simbiguity_math::float::sin_cos(a);
        let p = c + Vec3::new(0.42 * ca, 0.16, 0.42 * sa);
        let xf = Mat4::translation(p);
        let id = b.s.add_node(bulb, xf, lamp_glass(BULB_LIT));
        bulbs.push(id);
        lamp_nodes.push((id, xf));
    }
    // The hall lamp's shade.
    let hl = HALL_LAMP_AT;
    b.s.add_node(
        bulb,
        Mat4::translation(hl + Vec3::new(0.0, 0.1, 0.0)) * Mat4::scale(Vec3::new(3.0, 1.5, 3.0)),
        lamp_glass([1.0, 0.9, 0.7]),
    );

    let mut s = b.s;
    s.lights.push(LightSource::Point {
        position: CHANDELIER_AT,
        lumens: CHANDELIER_LUMENS,
        range: 0.0,
        color: [1.0, 0.78, 0.52],
    });
    s.lights.push(LightSource::Point {
        position: HALL_LAMP_AT,
        lumens: HALL_LAMP_LUMENS,
        range: 0.0,
        color: [1.0, 0.86, 0.66],
    });
    s.lights.push(LightSource::Sun {
        direction: MOON_TOWARD.normalize().unwrap_or(Vec3::Y),
        lux: MOON_LUX,
        color: MOON_COLOR,
    });
    for (light, size) in [(0, 0.05), (1, 0.06), (2, 0.0045)] {
        s.shadows.push(Shadow { light, size });
    }
    s.probes = Some(foyer_probes());
    Look::realistic().apply_to_scene(&mut s);
    Foyer {
        scene: s,
        bulbs,
        lamp_nodes,
        lamp_base: CHANDELIER_AT,
        lamp_lumens: CHANDELIER_LUMENS,
    }
}

pub use crate::indirect_sofa::sofa_studio;

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::GiScene;

    /// The Foyer + Hall interior has 108 probes, 6 × 3 × 6, spanning both rooms
    /// (`INTERIOR`, capped at 3.0 m): the first a few centimetres in from one
    /// corner, the last as far in from the opposite corner. The page's text
    /// ("a hundred and eight probes", "5,184 rays") depends on these numbers.
    #[test]
    fn foyer_has_108_probes_wall_to_wall() {
        let p = foyer_probes();
        assert_eq!(p.grid.counts, [6, 3, 6]);
        assert_eq!(p.grid.len() * p.settings.rays_per_probe, 5184);
        let first = p.grid.position(0);
        let last = p.grid.position(p.grid.len() - 1);
        assert!(
            (first - (INTERIOR.min + Vec3::new(PROBE_INSET, PROBE_INSET, PROBE_INSET))).length()
                < 1e-9
        );
        assert!(
            (last - (INTERIOR.max - Vec3::new(PROBE_INSET, PROBE_INSET, PROBE_INSET))).length()
                < 1e-9
        );
    }

    /// A probe inside (or right on the face of) a piece of furniture sees
    /// nothing but its inside and goes black. No probe may touch any
    /// surface the probes' rays can hit — the bench under the window is
    /// the one to watch, 0.1 m from the east wall.
    #[test]
    fn no_probe_is_stuck_in_furniture() {
        let f = foyer();
        let gi = GiScene::from_scene(&f.scene);
        let p = f.scene.probes.as_ref().unwrap();
        for i in 0..p.grid.len() {
            let at = p.grid.position(i);
            for b in &gi.boxes {
                assert!(
                    !b.bounds.expanded(0.01).contains(at),
                    "probe {i} at {at:?} touches {:?}",
                    b.bounds
                );
            }
        }
    }

    /// The chandelier is light 0 at full strength, with six bulbs. Its
    /// glass is unlit, so the probes' rays pass through it: only PBR
    /// surfaces bounce light, and the lamp's own light is already counted
    /// directly.
    #[test]
    fn chandelier_is_light_zero_and_its_glass_is_invisible_to_rays() {
        let f = foyer();
        assert!(matches!(
            f.scene.lights[CHANDELIER],
            LightSource::Point { lumens, .. } if lumens == CHANDELIER_LUMENS
        ));
        assert_eq!(f.bulbs.len(), 6);
        let gi = GiScene::from_scene(&f.scene);
        let glass = f.bulbs.iter().map(|&b| f.scene.world_bounds(b));
        for g in glass {
            assert!(!gi.boxes.iter().any(|b| b.bounds == g));
        }
    }

    /// Lamp glass is marked emissive so the shadow maps skip it (no round
    /// bulb shadows up the walls), but is drawn flat.
    #[test]
    fn lamp_glass_is_flat_and_emissive() {
        let m = lamp_glass([1.0, 0.5, 0.2]);
        assert_eq!(m.shading, simbiguity_render::Shading::Unlit);
        assert_eq!(m.emissive, 1.0);
    }

    /// The Foyer is drawn under the physical camera with both screen-space
    /// passes on, so the ambient occlusion and the floor's reflections
    /// show from the first frame.
    #[test]
    fn foyer_runs_the_screen_space_passes() {
        let f = foyer();
        assert!(f.scene.screen_gi.ao && f.scene.screen_gi.reflections);
        assert_eq!(f.scene.post.tone, simbiguity_render::Tone::Filmic);
    }

    /// Baking the Foyer's `ProbeGrid` against `GiScene` produces real
    /// multi-bounce irradiance inside the lamplit hallway (`z < -6.2`), far
    /// exceeding the `ambient_lux = 4.0` fallback that a Foyer-only grid left
    /// behind, while keeping probes inside the hall's 3.0 m ceiling.
    #[test]
    fn hallway_probes_receive_multi_bounce_irradiance_above_ambient() {
        let mut f = foyer();
        let gi = GiScene::from_scene(&f.scene);
        let p = f.scene.probes.as_mut().expect("foyer must have probes");
        for _ in 0..40 {
            p.update(&gi);
        }
        let hall_pos = Vec3::new(3.0, 1.4, -8.2);
        let hall_irrad = p.irradiance_or(f.scene.ambient_lux, hall_pos, Vec3::Y);
        let hall_luma = 0.2126 * hall_irrad[0] + 0.7152 * hall_irrad[1] + 0.0722 * hall_irrad[2];
        assert!(
            hall_luma > f.scene.ambient_lux * 5.0,
            "hallway probe irradiance ({hall_irrad:?}, luma={hall_luma:.1} lx) must far exceed ambient fallback ({:.1} lx)",
            f.scene.ambient_lux
        );
        // Warm hall lamp (1500 lm, [1.0, 0.86, 0.66]) + cream walls produce R > G > B bounce.
        assert!(
            hall_irrad[0] > hall_irrad[1] && hall_irrad[1] > hall_irrad[2],
            "hallway bounce should preserve warm spectrum: {hall_irrad:?}"
        );
    }
}
