//! Rain as the renderer sees it: wet surfaces and drops running down glass.
//!
//! The renderer does not simulate weather. It is handed one number, the
//! rain rate in mm/h (from a weather engine, or a slider), and turns it
//! into two looks:
//!
//! - **Wet surfaces.** Water fills the tiny pores and bumps of a rough
//!   surface. Light that would have bounced straight back out is trapped
//!   and bounced around inside the film, so more of it is absorbed: the
//!   surface looks *darker*. And the film's top is a smooth sheet of water,
//!   so the surface turns *glossy*. Porous, rough surfaces (stone, wood,
//!   soil) darken a lot; smooth ones (glazed tile, metal) barely at all.
//!   [`wet_material`] follows the recipe in Lagarde's *Water drop 2b –
//!   Dynamic rain and its effects* (2013), which fits measured wet and dry
//!   albedos (Lekner & Dorf, 1988).
//! - **Drops on glass.** [`RainOnGlass`] lays thin streaks on a window
//!   pane that slide down the glass, more of them the harder it rains.
//!   Each is a little quad rebuilt every frame from the time, so it is
//!   deterministic: the same time always shows the same drops.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::{exp, floor};
use simbiguity_math::Vec3;

use crate::mesh::{Mesh, VERTEX_STRIDE};
use crate::scene::{Material, NodeId, Scene};

/// How wet a surface is, `0..=1`, after a while in rain falling at
/// `rain_mm_per_h`.
///
/// A surface soaks up the first fraction of a millimetre and then stays
/// saturated, so wetness rises fast and levels off:
/// `1 − exp(−rate / 1 mm/h)`. Drizzle at 0.5 mm/h makes it 39% wet, steady
/// rain at 3 mm/h 95%. Zero (or negative) rain is dry.
pub fn wetness(rain_mm_per_h: f64) -> f64 {
    if rain_mm_per_h > 0.0 {
        1.0 - exp(-rain_mm_per_h)
    } else {
        0.0
    }
}

/// How porous a surface with this `roughness` is, `0..=1`: rough surfaces
/// (stone, wood, soil) soak water in, smooth ones (glazed, polished,
/// metal) shed it. Lagarde treats perceptual roughness above about 0.5 as
/// porous; metals are never porous.
fn porosity(m: &Material) -> f64 {
    let rough = f64::from(m.roughness);
    let p = ((rough - 0.3) / 0.5).clamp(0.0, 1.0);
    p * (1.0 - f64::from(m.metallic))
}

/// `dry` as it looks at `wetness` (`0..=1`; see [`wetness`]).
///
/// Following Lagarde (2013):
/// - the albedo darkens toward `0.2 ×` its dry value in proportion to
///   wetness × porosity (soaked soil is about a fifth as bright);
/// - the roughness falls toward that of a water film (`0.1`) in
///   proportion to wetness, so every wet surface gains a sheen.
///
/// At wetness 0 the material is returned unchanged.
pub fn wet_material(dry: Material, wetness: f64) -> Material {
    let w = wetness.clamp(0.0, 1.0);
    if w == 0.0 {
        return dry;
    }
    let dark = 1.0 - 0.8 * w * porosity(&dry);
    let mut m = dry;
    for c in &mut m.color {
        *c = (f64::from(*c) * dark) as f32;
    }
    let rough = f64::from(dry.roughness);
    m.roughness = (rough + (0.1f64.min(rough) - rough) * w) as f32;
    m
}

/// The rectangle of glass that rain runs down, in world space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pane {
    /// The pane's bottom-left corner as seen from the side the streaks are
    /// drawn on.
    pub origin: Vec3,
    /// Unit vector along the bottom edge, left to right.
    pub right: Vec3,
    /// Unit vector up the glass (straight up for an ordinary window).
    pub up: Vec3,
    /// Width along `right`, metres.
    pub width: f64,
    /// Height along `up`, metres.
    pub height: f64,
    /// How far in front of the glass to draw, metres (a few millimetres, so
    /// the streaks do not flicker against the glass).
    pub lift: f64,
}

/// Drops sliding down a window pane. See the module docs.
#[derive(Debug, Clone, PartialEq)]
pub struct RainOnGlass {
    /// The glass.
    pub pane: Pane,
    /// Most drops ever shown at once. The mesh always has room for this
    /// many, so its size never changes; drops not in use shrink to nothing.
    pub max_drops: usize,
    /// Drops per square metre of glass for each mm/h of rain.
    pub drops_per_mm_h: f64,
    seeds: Vec<[f64; 4]>,
}

/// Width of a drop's trail, metres.
const TRAIL_WIDTH: f64 = 0.01;

/// A fraction in `0..1` from `i` and `k` (a fixed integer hash, so the
/// drops are the same on every platform and every run).
fn hash01(i: u32, k: u32) -> f64 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    f64::from(x) / 4_294_967_296.0
}

impl RainOnGlass {
    /// Up to `max_drops` drops on `pane`, placed by `seed`.
    pub fn new(pane: Pane, max_drops: usize, seed: u32) -> RainOnGlass {
        let seeds = (0..max_drops as u32)
            .map(|i| {
                let j = i.wrapping_add(seed.wrapping_mul(7919));
                [
                    hash01(j, 1), // across the pane
                    hash01(j, 2), // start phase
                    hash01(j, 3), // speed
                    hash01(j, 4), // trail length
                ]
            })
            .collect();
        RainOnGlass {
            pane,
            max_drops,
            drops_per_mm_h: 10.0,
            seeds,
        }
    }

    /// How many drops show at `rain_mm_per_h`: proportional to the rate
    /// and the pane's area, capped at [`Self::max_drops`].
    pub fn active_drops(&self, rain_mm_per_h: f64) -> usize {
        if rain_mm_per_h.is_nan() || rain_mm_per_h <= 0.0 {
            return 0;
        }
        let area = self.pane.width * self.pane.height;
        let n = -floor(-(rain_mm_per_h * self.drops_per_mm_h * area));
        (n as usize).min(self.max_drops)
    }

    /// A mesh with room for every drop, all hidden. Register it with the
    /// scene, list it in `dynamic_meshes`, and call [`Self::update`] each
    /// frame.
    pub fn mesh(&self) -> Mesh {
        let n = self.max_drops;
        let mut indices = Vec::with_capacity(n * 6);
        for d in 0..n as u32 {
            let b = d * 4;
            indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
        }
        let mut m = Mesh {
            vertices: vec![0.0; n * 4 * VERTEX_STRIDE],
            indices,
            surface: Vec::new(),
        };
        self.update(&mut m, 0.0, 0.0, 0.0);
        m
    }

    /// Rewrites `mesh` (from [`Self::mesh`]) for `time_s` seconds into the
    /// rain at `rain_mm_per_h`. `drift` (−1..=1) slants the trails as wind
    /// pushes the water sideways across the glass.
    ///
    /// Drops on glass do not fall freely: surface tension holds them until
    /// they gather enough water, then they slide at a few centimetres a
    /// second, leaving a trail. Each drop here slides at 4–16 cm/s with a
    /// 6–24 cm trail, and starts again at the top when it reaches the sill.
    pub fn update(&self, mesh: &mut Mesh, rain_mm_per_h: f64, time_s: f64, drift: f64) {
        let p = &self.pane;
        let normal = p.right.cross(p.up);
        let lift = normal * p.lift;
        let active = self.active_drops(rain_mm_per_h);
        let drift = drift.clamp(-1.0, 1.0) * 0.4;
        for (d, s) in self.seeds.iter().enumerate() {
            let base = d * 4 * VERTEX_STRIDE;
            if base + 4 * VERTEX_STRIDE > mesh.vertices.len() {
                break;
            }
            let corners = if d < active {
                let speed = 0.04 + 0.12 * s[2];
                let trail = (0.06 + 0.18 * s[3]).min(p.height);
                let travel = p.height + trail;
                let fallen = (s[1] * travel + speed * time_s) % travel;
                let head = simbiguity_math::clamp_f64(p.height - fallen, 0.0, p.height);
                let tail = simbiguity_math::clamp_f64(p.height - fallen + trail, 0.0, p.height);
                let x = s[0] * p.width;
                let half = TRAIL_WIDTH * 0.5;
                let at = |along: f64, h: f64| {
                    let xs =
                        simbiguity_math::clamp_f64(along + drift * (p.height - h), 0.0, p.width);
                    p.origin + p.right * xs + p.up * h + lift
                };
                [
                    at(x - half, head),
                    at(x + half, head),
                    at(x + half * 0.4, tail),
                    at(x - half * 0.4, tail),
                ]
            } else {
                [p.origin + lift; 4]
            };
            for (k, c) in corners.iter().enumerate() {
                let v =
                    &mut mesh.vertices[base + k * VERTEX_STRIDE..base + (k + 1) * VERTEX_STRIDE];
                v[0] = c.x as f32;
                v[1] = c.y as f32;
                v[2] = c.z as f32;
                v[3] = normal.x as f32;
                v[4] = normal.y as f32;
                v[5] = normal.z as f32;
            }
        }
    }
}

/// Rain on a whole [`Scene`]: the scene remembers which nodes are out in
/// the weather and their dry materials, so one rain rate can wet them all
/// and a rate of 0 can dry them exactly back.
impl Scene {
    /// Marks node `id` as out in the weather: [`Scene::set_rain`] will wet
    /// it. Its current material is remembered as the dry one. Marking a
    /// node twice keeps the first dry material.
    pub fn mark_outdoor(&mut self, id: NodeId) {
        if self.outdoor.iter().any(|(n, _)| *n == id) {
            return;
        }
        if let Some(node) = self.nodes.get(id.0) {
            self.outdoor.push((id, node.material));
        }
    }

    /// Rain at `rain_mm_per_h` (a plain number, from a weather engine or a
    /// slider): every node marked with [`Scene::mark_outdoor`] takes its dry
    /// material made as wet as that rain makes it ([`wetness`],
    /// [`wet_material`]). Rain 0 dries them all exactly back.
    pub fn set_rain(&mut self, rain_mm_per_h: f64) {
        let rate = if rain_mm_per_h.is_finite() {
            rain_mm_per_h.max(0.0)
        } else {
            0.0
        };
        self.rain_mm_per_h = rate;
        let w = wetness(rate);
        for (id, dry) in &self.outdoor {
            if let Some(node) = self.nodes.get_mut(id.0) {
                node.material = wet_material(*dry, w);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::Mat4;

    /// A scene with one stone slab outdoors and one stone floor indoors.
    fn slab_and_floor() -> (Scene, NodeId, NodeId, Material) {
        let mut s = Scene::new();
        let m = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 0.1, 1.0)));
        let stone = Material::pbr([0.5, 0.5, 0.5], 0.9, 0.0);
        let slab = s.add_node(m, Mat4::IDENTITY, stone);
        let floor = s.add_node(m, Mat4::IDENTITY, stone);
        s.mark_outdoor(slab);
        (s, slab, floor, stone)
    }

    /// Rain wets only the nodes marked outdoor: a rough paving slab darkens
    /// and turns glossy while the indoor floor is untouched, and setting
    /// the rain back to 0 restores the dry slab exactly.
    #[test]
    fn rain_wets_outdoor_nodes_and_dries_them_again() {
        let (mut s, slab, floor, stone) = slab_and_floor();
        s.mark_outdoor(slab);
        assert_eq!(s.outdoor.len(), 1);
        s.set_rain(5.0);
        assert!(s.node(slab).material.color[0] < 0.2);
        assert!(s.node(slab).material.roughness < 0.2);
        assert_eq!(s.node(floor).material, stone);
        s.set_rain(0.0);
        assert_eq!(s.node(slab).material, stone);
        assert_eq!(s.rain_mm_per_h, 0.0);
    }

    /// A broken rain number (negative, or not a number at all) is treated
    /// as no rain, so a glitch upstream can never leave the stone wet.
    #[test]
    fn nonsense_rain_rates_mean_dry() {
        let (mut s, slab, _, stone) = slab_and_floor();
        s.set_rain(f64::NAN);
        assert_eq!(s.rain_mm_per_h, 0.0);
        assert_eq!(s.node(slab).material, stone);
        s.set_rain(-3.0);
        assert_eq!(s.rain_mm_per_h, 0.0);
        assert_eq!(s.node(slab).material, stone);
    }

    /// Marking a node that does not exist does nothing, rather than
    /// remembering a material for a node that is not there.
    #[test]
    fn marking_a_missing_node_is_ignored() {
        let (mut s, _, _, _) = slab_and_floor();
        s.mark_outdoor(NodeId(99));
        assert_eq!(s.outdoor.len(), 1);
    }

    /// The dry material is remembered once: wetting, then marking again,
    /// then drying still returns the original dry stone, not the wet one.
    #[test]
    fn remarking_a_wet_node_keeps_its_dry_material() {
        let (mut s, slab, _, stone) = slab_and_floor();
        s.set_rain(8.0);
        s.mark_outdoor(slab);
        s.set_rain(0.0);
        assert_eq!(s.node(slab).material, stone);
    }

    fn pane() -> Pane {
        Pane {
            origin: Vec3::new(0.0, 1.0, 0.0),
            right: Vec3::X,
            up: Vec3::Y,
            width: 1.0,
            height: 1.2,
            lift: 0.004,
        }
    }

    /// Dry is dry, drizzle (0.5 mm/h) wets a surface about 39%, and steady
    /// rain (3 mm/h) all but soaks it (95%).
    #[test]
    fn wetness_rises_fast_then_levels_off() {
        assert_eq!(wetness(0.0), 0.0);
        assert!((wetness(0.5) - 0.3935).abs() < 1e-3);
        assert!((wetness(3.0) - 0.9502).abs() < 1e-3);
    }

    /// Soaked rough stone darkens to a fifth of its dry albedo and turns
    /// glossy; polished metal keeps its colour (it is not porous) but still
    /// gains the water film's sheen only as far as its own smoothness.
    #[test]
    fn rough_surfaces_darken_and_shine_when_wet() {
        let stone = Material::pbr([0.5, 0.5, 0.5], 0.9, 0.0);
        let wet = wet_material(stone, 1.0);
        assert!((wet.color[0] - 0.1).abs() < 1e-6);
        assert!((wet.roughness - 0.1).abs() < 1e-6);
        let steel = Material::pbr([0.6, 0.6, 0.6], 0.05, 1.0);
        let wet = wet_material(steel, 1.0);
        assert_eq!(wet.color, steel.color);
        assert!((wet.roughness - 0.05).abs() < 1e-6);
        assert_eq!(wet_material(stone, 0.0), stone);
    }

    /// No rain, no drops; harder rain, more drops, never more than the
    /// mesh has room for.
    #[test]
    fn harder_rain_puts_more_drops_on_the_glass() {
        let r = RainOnGlass::new(pane(), 60, 1);
        assert_eq!(r.active_drops(0.0), 0);
        assert!(r.active_drops(1.0) < r.active_drops(5.0));
        assert_eq!(r.active_drops(500.0), 60);
    }

    /// The streak mesh never changes size (so the GPU copy can be updated
    /// in place), every drop stays on the glass, and the same time always
    /// gives the same drops.
    #[test]
    fn drops_stay_on_the_pane_and_replay_exactly() {
        let r = RainOnGlass::new(pane(), 40, 3);
        let mut m = r.mesh();
        let len = m.vertices.len();
        r.update(&mut m, 6.0, 12.5, 0.3);
        assert_eq!(m.vertices.len(), len);
        for i in 0..m.vertex_count() {
            let p = m.position(i);
            assert!((-1e-6..=1.0 + 1e-6).contains(&p.x));
            assert!((1.0 - 1e-6..=2.2 + 1e-6).contains(&p.y));
        }
        let mut again = r.mesh();
        r.update(&mut again, 6.0, 12.5, 0.3);
        assert_eq!(again, m);
    }

    /// Drops slide *down*: a moment later each active drop's head is lower
    /// on the glass (or has wrapped round to the top).
    #[test]
    fn drops_slide_down_the_glass() {
        let r = RainOnGlass::new(pane(), 10, 5);
        let (mut a, mut b) = (r.mesh(), r.mesh());
        r.update(&mut a, 50.0, 3.0, 0.0);
        r.update(&mut b, 50.0, 3.1, 0.0);
        let mut lower = 0;
        for d in 0..10 {
            if b.position(d * 4).y < a.position(d * 4).y {
                lower += 1;
            }
        }
        assert!(lower >= 8, "only {lower} of 10 drops moved down");
    }
}
