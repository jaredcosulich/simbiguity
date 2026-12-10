//! Irradiance probes: indirect light that updates while you watch.
//!
//! Most of the light in a room has bounced at least once. A lamp lights
//! the ceiling; the ceiling lights the floor; red wallpaper throws a
//! pink cast onto a white ceiling. Direct lighting (the [`crate::brdf`]
//! lights and their shadow maps) leaves all of that out, and an
//! interior lit only directly looks like a stage set.
//!
//! **A probe** is a point in the air that knows how much light arrives
//! from every direction. Probes sit on a regular grid filling a room
//! from wall to wall ([`ProbeGrid::spanning`]). To shade a surface, take the eight probes
//! around it and blend what they saw in the direction of its normal.
//!
//! **Updating them live** (in the style of *dynamic diffuse global
//! illumination*, DDGI): every frame, some probes fire a few dozen rays
//! into the scene ([`GiScene`], boxes in a BVH). Each ray that hits a
//! surface asks what light leaves that surface: what it emits, plus its
//! albedo / π times the light arriving there — direct, from the lamps
//! (with a shadow ray to each), and indirect, read back from *the probes
//! themselves*. That last step is what makes the light bounce again and
//! again: each update adds one more bounce on top of the last frame's.
//!
//! **Storing a direction's worth of light**: the octahedral map
//! ([`oct_encode`]). Fold the sphere of directions onto an octahedron, then
//! flatten it into a square. Each probe keeps a small square of
//! irradiance (lux, per direction) and one of distances (how far the
//! nearest surface is, and its square), the latter so a probe on the
//! other side of a wall can tell it cannot see the point being shaded
//! (Chebyshev's inequality, [`Probes::irradiance`]).
//!
//! **Remembering the rays**: the walls do not move, so where each ray
//! lands, and how much of each lamp reaches that spot at unit strength,
//! is worked out once per probe and [`ROTATIONS`] ray rotation, then kept.
//! Dimming a lamp only rescales those numbers, so a frame's work is
//! *shading* the rays, not tracing them ([`Probes::forget_rays`] starts
//! over when the walls change).
//!
//! **Hysteresis** smooths the noise of a few dozen random rays: each
//! update blends the new estimate into the old one, keeping
//! [`ProbeSettings::hysteresis`] of the old. When a lamp switches off the
//! bounce light fades over a few updates instead of popping.
//!
//! What the probes leave out on purpose: the direct light of the scene's
//! [`LightSource`]s, which the shader computes exactly. Rays never see a
//! point lamp, only what it lit. An emissive *surface* (a glowing panel)
//! is different: rays hit it, so probes carry its light.
//!
//! The GPU reads the probes from one texture atlas ([`Probes::write_texels`])
//! and `site/js/shaders/pbr.frag` repeats [`Probes::irradiance`] line for
//! line.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_geometry::Aabb;
use simbiguity_math::{float, Vec3};

use crate::portals::Level;
use crate::scene::{LightSource, NodeId, Scene, Shading};

mod atlas;
mod blend;
mod gi_scene;
mod grid;
mod lookup;
mod octahedral;

use blend::{blend_samples, Sample};
use gi_scene::{light_key, LightKey};
use octahedral::{random_rotation, rotate};

pub use blend::DEPTH_SHARPNESS;
pub use gi_scene::{unit_light, GiBox, GiScene, SurfaceHit, EPSILON};
pub use grid::{ProbeGrid, ProbeSettings};
pub use lookup::Lookup;
pub use octahedral::{fibonacci_direction, oct_decode, oct_encode, texel_direction, INNER, TILE};

/// The ray rotations a probe cycles through, one per update. Successive
/// updates look between each other's rays, so the probes average
/// `ROTATIONS ×` [`ProbeSettings::rays_per_probe`] directions over time.
pub const ROTATIONS: usize = 4;

/// What each probe's rays hit, kept between updates.
///
/// The walls do not move, so a ray fired the same way from the same probe
/// always hits the same point; and a lamp that only dims or brightens
/// lights that point in the same proportion, shadows and all. So both are
/// worked out once: where each ray lands, and how much light each lamp
/// would give it at unit strength. An update then only multiplies by the
/// lamps' strengths now and reads the probes for the bounce, which makes
/// it cheap enough to refresh every probe every frame. Moving a lamp
/// (or changing how many there are) clears the cache; so does
/// [`Probes::forget_rays`], for when the walls themselves change.
#[derive(Debug, Clone, PartialEq, Default)]
struct RayCache {
    /// Rays per probe per rotation.
    rays: usize,
    /// Per rotation, the ray directions (`ROTATIONS × rays`).
    dirs: Vec<Vec3>,
    /// Per probe and rotation: worked out yet?
    built: Vec<bool>,
    /// Per probe, rotation and ray: what it hit.
    hits: Vec<Option<SurfaceHit>>,
    /// The lamps the cache was worked out for ([`light_key`]).
    lights: Vec<LightKey>,
    /// Per probe, rotation, ray and lamp: lux at the hit from the lamp at
    /// unit strength, shadowed.
    unit: Vec<f64>,
    /// Per probe, rotation and ray: where the hit reads its bounce light.
    bounce: Vec<Bounce>,
}

/// Where a cached ray hit gets its bounce light.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Bounce {
    /// Outside the grid: the scene's even ambient light.
    Ambient,
    /// From the probes.
    Probes(Lookup),
    /// Nowhere (no probe sees it, or the ray found nothing to light).
    #[default]
    Dark,
}

/// A grid of irradiance probes and what they have seen so far.
#[derive(Debug, Clone, PartialEq)]
pub struct Probes {
    /// Where they stand.
    pub grid: ProbeGrid,
    /// How hard they work.
    pub settings: ProbeSettings,
    /// Per probe, [`INNER`]² texels of irradiance, lux per channel.
    irradiance: Vec<[f64; 3]>,
    /// Per probe, [`INNER`]² texels of (mean distance, mean squared
    /// distance) to the nearest surface, metres.
    distance: Vec<[f64; 2]>,
    /// How many times each probe has been updated.
    updates: Vec<u32>,
    next: usize,
    frame: u64,
    version: u64,
    cache: RayCache,
    /// The atlas as of the last update ([`Self::write_texels`]), ready to
    /// send.
    texels: Vec<f32>,
}

impl Probes {
    /// Probes on `grid` that have seen nothing yet (all dark).
    pub fn new(grid: ProbeGrid, settings: ProbeSettings) -> Probes {
        let texels = grid.len() * INNER * INNER;
        Probes {
            grid,
            settings,
            irradiance: vec![[0.0; 3]; texels],
            distance: vec![[0.0; 2]; texels],
            updates: vec![0; grid.len()],
            next: 0,
            frame: 0,
            version: 0,
            cache: RayCache::default(),
            texels: Vec::new(),
        }
    }

    /// Automatically places a wall-to-wall probe grid from `scene`'s opaque
    /// PBR geometry bounds, runs a short warm-up so bounce light is ready on
    /// frame 1, and returns `None` if the scene has no bounded PBR geometry.
    pub fn auto_for(scene: &Scene) -> Option<Probes> {
        let mut bounds = Aabb::EMPTY;
        for (i, n) in scene.nodes.iter().enumerate() {
            if !n.visible || n.material.shading != Shading::Pbr || n.material.is_blended() {
                continue;
            }
            let b = scene.world_bounds(NodeId(i));
            if !b.is_empty() {
                bounds = bounds.including(b.min).including(b.max);
            }
        }
        if bounds.is_empty() {
            return None;
        }
        Self::auto_for_bounds(scene, &bounds)
    }

    /// Automatically places a probe grid spanning the portal [`Level`]'s room
    /// bounds (union of all [`crate::portals::Cell::bounds`]) and warms it up.
    /// Falls back to [`Self::auto_for`] when `level.cells` is empty.
    pub fn auto_for_level(scene: &Scene, level: &Level) -> Option<Probes> {
        if level.cells.is_empty() {
            return Self::auto_for(scene);
        }
        let mut bounds = Aabb::EMPTY;
        for cell in &level.cells {
            if !cell.bounds.is_empty() {
                bounds = bounds.including(cell.bounds.min).including(cell.bounds.max);
            }
        }
        if bounds.is_empty() {
            return Self::auto_for(scene);
        }
        Self::auto_for_bounds(scene, &bounds)
    }

    /// Automatically places a probe grid spanning `bounds` for `scene`, sizing
    /// the grid adaptively to stay fast and within WebGL2 texture limits
    /// (at most 64 probes), and runs initial bounce updates so the atlas is
    /// immediately populated.
    pub fn auto_for_bounds(scene: &Scene, bounds: &Aabb) -> Option<Probes> {
        if bounds.is_empty() {
            return None;
        }
        let size = bounds.size();
        let max_ext = size.x.max(size.y).max(size.z);
        if !max_ext.is_finite() || max_ext < 0.05 {
            return None;
        }
        // Keep probe volumes sane on multi-kilometre outdoor terrains.
        let mut fitted = *bounds;
        if max_ext > 80.0 {
            let centre = (bounds.min + bounds.max) * 0.5;
            let half = Vec3::new(
                (size.x * 0.5).min(40.0),
                (size.y * 0.5).min(20.0),
                (size.z * 0.5).min(40.0),
            );
            fitted = Aabb {
                min: centre - half,
                max: centre + half,
            };
        }
        // Ensure thin scenes (e.g. a flat ground plane) still have vertical probe height.
        let min_span = 0.4;
        if fitted.size().y < min_span {
            fitted.max.y = fitted.min.y + min_span;
        }
        if fitted.size().x < min_span {
            fitted.max.x = fitted.min.x + min_span;
        }
        if fitted.size().z < min_span {
            fitted.max.z = fitted.min.z + min_span;
        }

        let fsize = fitted.size();
        let min_dim = fsize.x.min(fsize.y).min(fsize.z);
        let inset = (min_dim * 0.08).clamp(0.05, 0.25);
        // Target at most 27 probes total so startup warm-up and atlas upload stay cheap.
        let volume = (fsize.x * fsize.y * fsize.z).max(0.1);
        let mut spacing = float::powf(volume / 16.0, 1.0 / 3.0).max(2.0);
        let mut grid = ProbeGrid::spanning(&fitted, spacing, inset);
        while grid.len() > 27 {
            spacing *= 1.25;
            grid = ProbeGrid::spanning(&fitted, spacing, inset);
        }

        let diag = fsize.length();
        let rays = 16;
        let settings = ProbeSettings {
            rays_per_probe: rays,
            rays_per_frame: rays * grid.len(),
            hysteresis: 0.75,
            max_distance: diag.clamp(4.0, 24.0),
            normal_bias: (spacing * 0.1).clamp(0.05, 0.2),
            ..ProbeSettings::default()
        };
        let mut probes = Probes::new(grid, settings);
        let mut gi = GiScene::from_scene(scene);
        if scene.ambient_lux > 0.0 {
            let sky = scene.ambient_lux * core::f64::consts::FRAC_1_PI;
            gi.sky = [sky, sky, sky];
        }
        for _ in 0..2 {
            probes.update(&gi);
        }
        Some(probes)
    }

    /// The texture atlas as of the last [`Self::update`] (empty before the
    /// first): what the frame encoder sends to the GPU, without having to
    /// pack it itself.
    pub fn texels(&self) -> &[f32] {
        &self.texels
    }

    /// Forgets what the rays hit, so the next updates trace them afresh:
    /// call it when the scene's surfaces change.
    pub fn forget_rays(&mut self) {
        self.cache = RayCache::default();
    }

    /// Makes the cache match the settings and `scene`'s lamps, clearing it
    /// if either changed.
    fn sync_cache(&mut self, scene: &GiScene) {
        let rays = self.settings.rays_per_probe.max(1);
        let keys: Vec<LightKey> = scene.lights.iter().map(light_key).collect();
        let c = &mut self.cache;
        if c.rays == rays && c.lights == keys {
            return;
        }
        let slots = self.grid.len() * ROTATIONS;
        c.rays = rays;
        c.dirs.clear();
        for r in 0..ROTATIONS {
            let mut rng = Rng::with_stream(self.settings.seed, r as u64);
            let q = random_rotation(&mut rng);
            c.dirs
                .extend((0..rays).map(|k| rotate(q, fibonacci_direction(k, rays))));
        }
        c.built = vec![false; slots];
        c.hits = vec![None; slots * rays];
        c.unit = vec![0.0; slots * rays * keys.len()];
        c.bounce = vec![Bounce::Dark; slots * rays];
        c.lights = keys;
    }

    /// Works out again where probe `p`'s rotation-`r` hits read their
    /// bounce light. The weights depend on the probes' distance maps,
    /// which settle over a probe's first updates and then only drift, so
    /// this runs on those first updates and then every 32nd.
    fn refresh_bounce(&mut self, p: usize, r: usize) {
        let u = self.updates[p] as usize;
        if u >= 2 * ROTATIONS && u % 32 >= ROTATIONS {
            return;
        }
        let rays = self.cache.rays;
        let slot = p * ROTATIONS + r;
        let coverage = self.grid.coverage().expanded(1e-6);
        let fresh: Vec<Bounce> = (0..rays)
            .map(|k| match self.cache.hits[slot * rays + k] {
                Some(h) if !h.inside => {
                    if !coverage.contains(h.point) {
                        Bounce::Ambient
                    } else {
                        self.lookup(h.point, h.normal)
                            .map_or(Bounce::Dark, Bounce::Probes)
                    }
                }
                _ => Bounce::Dark,
            })
            .collect();
        self.cache.bounce[slot * rays..(slot + 1) * rays].copy_from_slice(&fresh);
    }

    /// Traces probe `p`'s rays for rotation `r`, if not done already.
    fn build_rays(&mut self, p: usize, r: usize, scene: &GiScene) {
        let slot = p * ROTATIONS + r;
        if self.cache.built[slot] {
            return;
        }
        let origin = self.grid.position(p);
        let max = self.settings.max_distance;
        let units: Vec<LightSource> = scene.lights.iter().map(|l| unit_light(l).0).collect();
        let c = &mut self.cache;
        let (rays, lights) = (c.rays, c.lights.len());
        for k in 0..rays {
            let i = slot * rays + k;
            let hit = scene.cast(origin, c.dirs[r * rays + k], max);
            for (l, unit) in units.iter().enumerate() {
                c.unit[i * lights + l] = match hit {
                    Some(h) if !h.inside => scene.unit_direct(h.point, h.normal, unit),
                    _ => 0.0,
                };
            }
            c.hits[i] = hit;
        }
        c.built[slot] = true;
    }

    /// Bumped every time the probes change, so the frame encoder sends the
    /// atlas to the GPU only when there is something new.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Frames updated so far.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Probes updated per frame under the ray budget.
    pub fn probes_per_frame(&self) -> usize {
        (self.settings.rays_per_frame / self.settings.rays_per_probe.max(1))
            .clamp(1, self.grid.len().max(1))
    }

    /// One frame's work: the next [`Self::probes_per_frame`] probes, in
    /// turn, shade their rays (traced through `scene` the first time each
    /// rotation is used, then remembered) and blend in what they saw.
    /// Returns the number of rays shaded. Deterministic: the rotations are
    /// seeded from the settings.
    pub fn update(&mut self, scene: &GiScene) -> usize {
        let n = self.grid.len();
        if n == 0 {
            return 0;
        }
        self.sync_cache(scene);
        let count = self.probes_per_frame();
        let mut samples = Vec::with_capacity(self.settings.rays_per_probe);
        let mut fresh_irr = vec![[0.0; 3]; INNER * INNER];
        let mut fresh_dist = vec![[0.0; 2]; INNER * INNER];
        let strengths: Vec<([f64; 3], f64)> = scene
            .lights
            .iter()
            .map(|l| {
                let (_, s, c) = unit_light(l);
                (c.map(f64::from), s)
            })
            .collect();
        for k in 0..count {
            let p = (self.next + k) % n;
            let r = self.updates[p] as usize % ROTATIONS;
            self.build_rays(p, r, scene);
            self.refresh_bounce(p, r);
            self.shade(p, r, scene, &strengths, &mut samples);
            blend_samples(&samples, &mut fresh_irr, &mut fresh_dist);
            let first = self.updates[p] == 0;
            let h = if first { 0.0 } else { self.settings.hysteresis };
            let base = p * INNER * INNER;
            for t in 0..INNER * INNER {
                let old = &mut self.irradiance[base + t];
                for c in 0..3 {
                    old[c] = h * old[c] + (1.0 - h) * fresh_irr[t][c];
                }
                let od = &mut self.distance[base + t];
                for c in 0..2 {
                    od[c] = h * od[c] + (1.0 - h) * fresh_dist[t][c];
                }
            }
            self.updates[p] = self.updates[p].saturating_add(1);
        }
        self.next = (self.next + count) % n;
        self.frame += 1;
        self.version += 1;
        let mut texels = core::mem::take(&mut self.texels);
        self.write_texels(&mut texels);
        self.texels = texels;
        count * self.settings.rays_per_probe
    }

    /// Probe `p`'s rays of rotation `r` (already traced): the radiance
    /// coming back along each. A ray that escapes sees the sky; one that
    /// starts inside a box sees black; any other sees its surface's glow
    /// plus albedo / π × the light arriving there — each lamp's cached
    /// share times its `strengths` now, plus the probes' own indirect
    /// light (the next bounce).
    fn shade(
        &self,
        p: usize,
        r: usize,
        scene: &GiScene,
        strengths: &[([f64; 3], f64)],
        out: &mut Vec<Sample>,
    ) {
        out.clear();
        let c = &self.cache;
        let (rays, lights) = (c.rays, c.lights.len());
        let slot = p * ROTATIONS + r;
        for k in 0..rays {
            let i = slot * rays + k;
            let dir = c.dirs[r * rays + k];
            let (radiance, distance) = match c.hits[i] {
                None => (scene.sky, self.settings.max_distance),
                Some(h) if h.inside => ([0.0; 3], 0.0),
                Some(h) => {
                    let b = &scene.boxes[h.index];
                    let mut e = match &c.bounce[i] {
                        Bounce::Ambient => [scene.ambient_lux; 3],
                        Bounce::Probes(l) => self.read(l),
                        Bounce::Dark => [0.0; 3],
                    };
                    for (l, (color, strength)) in strengths.iter().enumerate().take(lights) {
                        let lux = c.unit[i * lights + l] * strength;
                        for ch in 0..3 {
                            e[ch] += lux * color[ch];
                        }
                    }
                    let mut out = [0.0; 3];
                    for ch in 0..3 {
                        out[ch] = b.emission[ch] + b.albedo[ch] / core::f64::consts::PI * e[ch];
                    }
                    (out, h.distance)
                }
            };
            out.push(Sample {
                dir,
                radiance,
                distance,
            });
        }
    }

    /// How many probes have been updated at least once.
    pub fn updated_count(&self) -> usize {
        self.updates.iter().filter(|&&u| u > 0).count()
    }
}

/// Closed test rooms shared by the probe and path tracer tests.
#[cfg(test)]
pub(crate) mod rooms {
    use super::{GiBox, GiScene};
    use crate::scene::LightSource;
    use alloc::vec::Vec;
    use simbiguity_geometry::Aabb;
    use simbiguity_math::Vec3;

    /// Wall thickness, metres.
    const T: f64 = 0.2;

    /// The inside of the test rooms: a 2 m cube.
    pub(crate) const INSIDE: Aabb = Aabb {
        min: Vec3::new(0.0, 0.0, 0.0),
        max: Vec3::new(2.0, 2.0, 2.0),
    };

    /// Six slabs closing [`INSIDE`], in the order −x, +x, −y (floor), +y
    /// (ceiling), −z, +z, with the given albedos and one emission for all.
    pub(crate) fn closed(
        albedo: [[f64; 3]; 6],
        emission: [f64; 3],
        lights: Vec<LightSource>,
    ) -> GiScene {
        let arr = |v: Vec3| [v.x, v.y, v.z];
        let (lo, hi) = (arr(INSIDE.min), arr(INSIDE.max));
        let slab = |axis: usize, at_max: bool| {
            let mut mn = lo.map(|x| x - T);
            let mut mx = hi.map(|x| x + T);
            if at_max {
                mn[axis] = hi[axis];
            } else {
                mx[axis] = lo[axis];
            }
            Aabb {
                min: Vec3::new(mn[0], mn[1], mn[2]),
                max: Vec3::new(mx[0], mx[1], mx[2]),
            }
        };
        let walls = [
            slab(0, false),
            slab(0, true),
            slab(1, false),
            slab(1, true),
            slab(2, false),
            slab(2, true),
        ];
        let boxes = walls
            .iter()
            .zip(albedo)
            .map(|(&bounds, albedo)| GiBox {
                bounds,
                albedo,
                emission,
            })
            .collect();
        GiScene::new(boxes, lights)
    }

    /// The Cornell box: red wall on the left (−x), green on the right
    /// (+x), the rest white, lit by a 1000 lm bulb just under the ceiling.
    pub(crate) fn cornell() -> GiScene {
        let (red, green, white) = ([0.63, 0.065, 0.05], [0.14, 0.45, 0.091], [0.725; 3]);
        let lamp = LightSource::Point {
            position: Vec3::new(1.0, 1.8, 1.0),
            lumens: 1000.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        };
        closed(
            [red, green, white, white, white, white],
            [0.0; 3],
            alloc::vec![lamp],
        )
    }

    /// Points on every wall of [`INSIDE`] (a 3 × 3 grid on each, away from
    /// the edges) with the normal facing into the room.
    pub(crate) fn wall_points() -> Vec<(Vec3, Vec3)> {
        let mut out = Vec::new();
        for axis in 0..3 {
            for side in [false, true] {
                for i in 0..3 {
                    for j in 0..3 {
                        let (s, t) = (0.5 + 0.5 * i as f64, 0.5 + 0.5 * j as f64);
                        let mut p = [0.0; 3];
                        p[axis] = if side { 2.0 } else { 0.0 };
                        p[(axis + 1) % 3] = s;
                        p[(axis + 2) % 3] = t;
                        let mut n = [0.0; 3];
                        n[axis] = if side { -1.0 } else { 1.0 };
                        out.push((Vec3::new(p[0], p[1], p[2]), Vec3::new(n[0], n[1], n[2])));
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::rooms::{closed, cornell, wall_points, INSIDE};
    use super::*;
    use simbiguity_math::float;

    fn settled(scene: &GiScene, spacing: f64, updates: usize) -> Probes {
        let grid = ProbeGrid::spanning(&INSIDE, spacing, 0.1);
        let settings = ProbeSettings {
            rays_per_probe: 128,
            rays_per_frame: 128 * grid.len(),
            hysteresis: 0.8,
            ..ProbeSettings::default()
        };
        let mut p = Probes::new(grid, settings);
        for _ in 0..updates {
            p.update(scene);
        }
        p
    }

    fn sum(e: [f64; 3]) -> f64 {
        e[0] + e[1] + e[2]
    }

    /// The white furnace test. In a closed room whose walls all glow with
    /// radiance E = 1 nit and reflect half the light that reaches them,
    /// the light everywhere settles at L = E / (1 − ½) = 2 nits — glow,
    /// plus half of it bounced, plus a quarter bounced twice, and so on.
    /// A surface facing any way then receives irradiance π·L = 2π lux.
    /// The probes, which add one bounce per update, must arrive at that
    /// exact answer (to 2 %) at every wall.
    #[test]
    fn white_furnace_probe_returns_one() {
        let scene = closed([[0.5; 3]; 6], [1.0; 3], Vec::new());
        let p = settled(&scene, 0.5, 120);
        let truth = 2.0 * core::f64::consts::PI;
        for (point, normal) in wall_points() {
            let e = p.irradiance(point, normal);
            for c in e {
                let ratio = c / truth;
                assert!(float::abs(ratio - 1.0) <= 0.02, "{ratio} at {point:?}");
            }
        }
    }

    /// The Cornell box, checked against the slow right answer. A reference
    /// path tracer ([`crate::pathtrace`]) follows thousands of random light
    /// paths from points on every wall; the probes, with a few hundred
    /// rays each and one bounce per update, must agree with it to within
    /// 10 % on average over the walls (the plan's acceptance value). Only
    /// the indirect light is compared: the direct light from the bulb is
    /// computed exactly by the shader, not the probes.
    #[test]
    fn cornell_box_probe_irradiance_matches_path_tracer() {
        let scene = cornell();
        let p = settled(&scene, 0.5, 80);
        let points = wall_points();
        let mut err = 0.0;
        for (k, &(point, normal)) in points.iter().enumerate() {
            let probe = sum(p.irradiance(point, normal));
            let truth = sum(crate::pathtrace::indirect_irradiance(
                &scene,
                point,
                normal,
                4000,
                k as u64 + 1,
            ));
            err += float::abs(probe - truth) / truth;
        }
        let mean = err / points.len() as f64;
        assert!(mean <= 0.10, "mean relative error {mean}");
    }

    /// Why the probes span the room from wall to wall: the same Cornell
    /// box with the probes floating in the middle of their cells
    /// ([`ProbeGrid::in_cell`], the outer layer a quarter-metre out from
    /// each wall) reads the walls too bright — those probes see more of
    /// the lit room than the walls do. Spanning ([`ProbeGrid::spanning`])
    /// must beat it.
    #[test]
    fn spanning_probes_beat_cell_centred_probes_on_the_walls() {
        let scene = cornell();
        let error = |grid: ProbeGrid| {
            let settings = ProbeSettings {
                rays_per_probe: 128,
                rays_per_frame: 128 * grid.len(),
                hysteresis: 0.8,
                ..ProbeSettings::default()
            };
            let mut p = Probes::new(grid, settings);
            for _ in 0..60 {
                p.update(&scene);
            }
            let points = wall_points();
            let mut err = 0.0;
            for (k, &(point, normal)) in points.iter().enumerate().step_by(4) {
                let probe = sum(p.irradiance(point, normal));
                let truth = sum(crate::pathtrace::indirect_irradiance(
                    &scene,
                    point,
                    normal,
                    1000,
                    k as u64 + 1,
                ));
                err += float::abs(probe - truth) / truth;
            }
            err
        };
        let centred = error(ProbeGrid::in_cell(&INSIDE, 0.5));
        let spanning = error(ProbeGrid::spanning(&INSIDE, 0.5, 0.1));
        assert!(spanning < centred, "{spanning} vs {centred}");
    }

    /// Light that bounced off the red wall is redder than light that
    /// bounced off the green one: the ceiling beside the red wall gets
    /// more red than green, and beside the green wall the reverse. This is
    /// the colour bleeding the demo shows on the Foyer's ceiling.
    #[test]
    fn red_wall_bleeds_red_onto_the_ceiling() {
        let p = settled(&cornell(), 0.5, 60);
        let near_red = p.irradiance(Vec3::new(0.25, 2.0, 1.0), -Vec3::Y);
        let near_green = p.irradiance(Vec3::new(1.75, 2.0, 1.0), -Vec3::Y);
        assert!(near_red[0] / near_red[1] > near_green[0] / near_green[1]);
    }

    /// Without any light at all the probes stay dark, and before their
    /// first update they report nothing.
    #[test]
    fn dark_room_gives_dark_probes() {
        let scene = closed([[0.7; 3]; 6], [0.0; 3], Vec::new());
        let mut p = settled(&scene, 1.0, 0);
        assert_eq!(p.updated_count(), 0);
        assert!(p.texels().is_empty());
        p.update(&scene);
        assert_eq!(p.irradiance(Vec3::new(1.0, 0.0, 1.0), Vec3::Y), [0.0; 3]);
    }

    /// The ray budget decides how many probes update a frame: 256 rays a
    /// frame at 64 a probe is 4 probes, taken in turn, so after 2 frames 8
    /// probes have been updated and `update` reports 256 rays each time.
    #[test]
    fn update_follows_the_ray_budget() {
        let scene = cornell();
        let grid = ProbeGrid::in_cell(&INSIDE, 0.5);
        let settings = ProbeSettings {
            rays_per_probe: 64,
            rays_per_frame: 256,
            ..ProbeSettings::default()
        };
        let mut p = Probes::new(grid, settings);
        assert_eq!(p.probes_per_frame(), 4);
        assert_eq!(p.update(&scene), 256);
        assert_eq!(p.update(&scene), 256);
        assert_eq!(p.updated_count(), 8);
        assert_eq!(p.frame(), 2);
    }

    /// Determinism: two sets of probes with the same seed, updated the same
    /// way, hold bit-identical light. Replays and puzzle checks depend on it.
    #[test]
    fn updates_are_deterministic() {
        let a = settled(&cornell(), 0.5, 10);
        let b = settled(&cornell(), 0.5, 10);
        assert_eq!(a, b);
        assert_eq!(a.texels(), b.texels());
    }

    /// Each update bumps `version` and repacks the atlas, so the frame
    /// encoder can tell when there is something new to send.
    #[test]
    fn update_bumps_version_and_repacks_atlas() {
        let scene = cornell();
        let mut p = settled(&scene, 1.0, 0);
        assert_eq!(p.version(), 0);
        p.update(&scene);
        assert_eq!(p.version(), 1);
        let (w, h) = p.atlas_size();
        assert_eq!(p.texels().len(), (w * h * 4) as usize);
    }

    /// Dimming a lamp keeps the cached rays (only strengths changed), and
    /// the probes follow: halve the bulb and, once settled, the bounce
    /// light halves too — light is linear.
    #[test]
    fn dimming_a_lamp_scales_the_bounce_light() {
        let mut scene = cornell();
        let mut p = settled(&scene, 0.5, 60);
        let at = (Vec3::new(1.0, 2.0, 1.0), -Vec3::Y);
        let full = sum(p.irradiance(at.0, at.1));
        if let LightSource::Point { lumens, .. } = &mut scene.lights[0] {
            *lumens *= 0.5;
        }
        for _ in 0..80 {
            p.update(&scene);
        }
        let half = sum(p.irradiance(at.0, at.1));
        assert!(float::abs(half / full - 0.5) < 0.01, "{}", half / full);
    }

    /// Forgetting the rays and tracing them again changes nothing in a
    /// static room: the cache is only a shortcut.
    #[test]
    fn forget_rays_retraces_the_same_answer() {
        let scene = cornell();
        let mut a = settled(&scene, 1.0, 3);
        let mut b = a.clone();
        b.forget_rays();
        a.update(&scene);
        b.update(&scene);
        assert_eq!(a.texels(), b.texels());
    }

    /// Automatic probe placement sizes a bounded grid (≤ 64 probes) around the
    /// scene's opaque PBR geometry and warms it up so bounce light is ready on
    /// frame 1.
    #[test]
    fn auto_for_places_and_warms_probes_from_scene_bounds() {
        let mut s = Scene::new();
        s.ambient_lux = 10.0;
        let m = s.add_mesh(crate::mesh::Mesh::cuboid(Vec3::new(6.0, 3.0, 6.0)));
        s.add_node(
            m,
            simbiguity_math::Mat4::translation(Vec3::new(0.0, 1.5, 0.0)),
            crate::scene::Material::pbr([0.7, 0.6, 0.5], 0.8, 0.0),
        );
        s.lights.push(LightSource::Point {
            position: Vec3::new(0.0, 2.5, 0.0),
            lumens: 1200.0,
            range: 12.0,
            color: [1.0; 3],
        });
        let probes = Probes::auto_for(&s).expect("bounded PBR scene gets auto probes");
        assert!(!probes.grid.is_empty() && probes.grid.len() <= 64);
        assert!(probes.updated_count() > 0);
        assert!(!probes.texels().is_empty());
        assert!(probes.version() > 0);
    }

    /// Portal-based levels place automatic probes across the union of all cell
    /// bounds, falling back to scene bounds when a level has no cells.
    #[test]
    fn auto_for_level_uses_portal_cell_bounds() {
        let mut s = Scene::new();
        s.ambient_lux = 8.0;
        let m = s.add_mesh(crate::mesh::Mesh::cuboid(Vec3::new(2.0, 2.0, 2.0)));
        s.add_node(
            m,
            simbiguity_math::Mat4::IDENTITY,
            crate::scene::Material::pbr([0.6; 3], 0.7, 0.0),
        );
        let mut level = Level::new();
        level.add_cell(Aabb {
            min: Vec3::new(-4.0, 0.0, -4.0),
            max: Vec3::new(4.0, 3.0, 4.0),
        });
        let from_level = Probes::auto_for_level(&s, &level).expect("level gets probes");
        assert!(from_level.grid.len() <= 64);
        assert!(from_level.updated_count() > 0);

        let empty_level = Level::new();
        let fallback = Probes::auto_for_level(&s, &empty_level).expect("falls back to scene");
        assert!(fallback.updated_count() > 0);
    }

    /// Empty or degenerate scenes return `None` instead of building a bogus
    /// probe grid.
    #[test]
    fn auto_for_returns_none_for_empty_or_degenerate_scenes() {
        let empty = Scene::new();
        assert!(Probes::auto_for(&empty).is_none());
        let tiny = Aabb {
            min: Vec3::ZERO,
            max: Vec3::new(0.01, 0.01, 0.01),
        };
        assert!(Probes::auto_for_bounds(&empty, &tiny).is_none());
    }
}
