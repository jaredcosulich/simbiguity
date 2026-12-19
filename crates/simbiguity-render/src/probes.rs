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
//! probe stores the latest irradiance and distance estimate from each of
//! its [`ROTATIONS`] ray rotations (four times the probe texels in memory)
//! and blends the mean of the seen rotations into the displayed texels,
//! keeping [`ProbeSettings::hysteresis`] of the old. Averaging the
//! rotations before smoothing means a still scene settles to one steady
//! value instead of pulsing every four updates, while switching a lamp off
//! still fades the bounce light smoothly instead of popping.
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
mod gpu_probes;
mod grid;
mod lookup;
mod octahedral;

use blend::{blend_rotation_mean, blend_samples, Sample};
use gi_scene::{light_key, LightKey};
use octahedral::{random_rotation, rotate};

pub use blend::DEPTH_SHARPNESS;
pub use gi_scene::{unit_light, GiBox, GiScene, SurfaceHit, EPSILON};
pub use gpu_probes::{GiGeometryMode, GpuProbeGridParams};
pub use grid::{ProbeGrid, ProbeSettings};
pub use lookup::Lookup;
pub use octahedral::{fibonacci_direction, oct_decode, oct_encode, texel_direction, INNER, TILE};

/// FNV-1a fingerprint of the scene's current light `(color, strength)` values
/// so `Probes::update` can detect lamp dimming or switching without storing a
/// separate vector.
fn strengths_hash(strengths: &[([f64; 3], f64)]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    let mix = |h: &mut u64, bits: u64| {
        *h ^= bits;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    mix(&mut h, strengths.len() as u64);
    for &(color, strength) in strengths {
        for c in color {
            mix(&mut h, c.to_bits());
        }
        mix(&mut h, strength.to_bits());
    }
    h
}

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
///
/// Alongside the displayed irradiance and distance texels, each probe keeps
/// the latest estimate from each of its [`ROTATIONS`] ray rotations — four
/// times the probe texels (`ROTATIONS × INNER²` irradiance and distance
/// texels per probe). Blending the mean of those rotation slots with
/// hysteresis stops still scenes from pulsing with a four-update period.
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
    /// Per probe and rotation (`grid.len() × ROTATIONS × INNER²`), the latest
    /// irradiance estimate for that rotation (4× the probe texels).
    rotation_irradiance: Vec<[f64; 3]>,
    /// Per probe and rotation (`grid.len() × ROTATIONS × INNER²`), the latest
    /// distance estimate for that rotation (4× the probe texels).
    rotation_distance: Vec<[f64; 2]>,
    /// Per probe, bitmask of which rotations (`0..ROTATIONS`) have a stored
    /// estimate.
    rotation_seen: Vec<u8>,
    /// Fingerprint of the light `(color, strength)` values used during the
    /// most recent update; when a lamp dims or switches, stale rotation slots
    /// shaded under the old strengths are cleared so hysteresis responds
    /// immediately without averaging across mismatched lamp strengths.
    last_strengths_hash: u64,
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
        let rot_texels = texels * ROTATIONS;
        Probes {
            grid,
            settings,
            irradiance: vec![[0.0; 3]; texels],
            distance: vec![[0.0; 2]; texels],
            rotation_irradiance: vec![[0.0; 3]; rot_texels],
            rotation_distance: vec![[0.0; 2]; rot_texels],
            rotation_seen: vec![0; grid.len()],
            last_strengths_hash: 0,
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
    /// Multi-room levels use cell-centred placement aligned to the room grid so
    /// no probe lands inside an interior dividing wall. Falls back to
    /// [`Self::auto_for`] when `level.cells` is empty.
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
        if level.cells.len() <= 1 {
            return Self::auto_for_bounds(scene, &bounds);
        }

        let size = bounds.size();
        let lo = [bounds.min.x, bounds.min.y, bounds.min.z];
        let hi = [bounds.max.x, bounds.max.y, bounds.max.z];
        let dims = [size.x, size.y, size.z];

        // Check whether interior dividing wall planes partition each axis into
        // equal-width rooms. When they do, cell-centred placement with an
        // even multiple of probes per room puts symmetric probes inside every
        // room well clear of both exterior and interior walls (and skirting or
        // wall-hugging furniture).
        let mut rooms = [0usize; 3];
        let mut regular = true;
        let mut planes: Vec<f64> = Vec::new();
        for axis in 0..3 {
            planes.clear();
            for cell in &level.cells {
                let v = match axis {
                    0 => cell.bounds.min.x,
                    1 => cell.bounds.min.y,
                    _ => cell.bounds.min.z,
                };
                if v > lo[axis] + 0.1
                    && v < hi[axis] - 0.1
                    && !planes.iter().any(|&p| float::abs(p - v) <= 0.05)
                {
                    planes.push(v);
                }
            }
            let r = planes.len() + 1;
            let span = dims[axis] / r as f64;
            if span <= 0.2
                || planes.iter().any(|&w| {
                    float::abs((w - lo[axis]) / span - float::round((w - lo[axis]) / span)) > 0.08
                })
            {
                regular = false;
                break;
            }
            rooms[axis] = r;
        }

        let grid = if regular {
            // Target 3 probes per room along each axis within a 270-probe
            // multi-room atlas budget (still <= 360×48 px, ~17K texels) so
            // corner walls and under-lamp centres resolve indoor bounce
            // gradients cleanly without bleeding across dividing walls.
            let mut per = [3usize, if rooms[1] > 1 { 2 } else { 3 }, 3];
            while (rooms[0] * per[0]) * (rooms[1] * per[1]) * (rooms[2] * per[2]) > 270 {
                let mut best: Option<(usize, f64)> = None;
                for a in 0..3 {
                    if per[a] > 1 && rooms[a] * (per[a] - 1) >= 2 {
                        let s = dims[a] / (rooms[a] * per[a]) as f64;
                        if !best.is_some_and(|(_, bs)| s >= bs) {
                            best = Some((a, s));
                        }
                    }
                }
                match best {
                    Some((a, _)) => per[a] -= 1,
                    None => break,
                }
            }
            let counts = [
                (rooms[0] * per[0]).max(2),
                (rooms[1] * per[1]).max(2),
                (rooms[2] * per[2]).max(2),
            ];
            let step = Vec3::new(
                dims[0] / counts[0] as f64,
                dims[1] / counts[1] as f64,
                dims[2] / counts[2] as f64,
            );
            ProbeGrid {
                origin: bounds.min + step * 0.5,
                spacing: step,
                counts,
            }
        } else {
            return Self::auto_for_bounds(scene, &bounds);
        };
        let step = grid.spacing;
        let max_step = step.x.max(step.y).max(step.z);
        let diag = size.length();
        // 48 rays × 4 rotations = 192 directions per probe; 8 warm-up updates
        // (two full rotation cycles; updates 4..7 reuse the ray cache for
        // multi-bounce convergence) keep startup responsive in WebAssembly.
        let rays = 48;
        let settings = ProbeSettings {
            rays_per_probe: rays,
            rays_per_frame: rays * grid.len(),
            hysteresis: 0.15,
            max_distance: simbiguity_math::clamp_f64(diag, 4.0, 24.0),
            normal_bias: simbiguity_math::clamp_f64(max_step * 0.08, 0.05, 0.16),
            ..ProbeSettings::default()
        };
        let mut probes = Probes::new(grid, settings);
        let mut gi = GiScene::from_scene_multi_room(scene);
        if scene.ambient_lux > 0.0 {
            let sky = scene.ambient_lux * core::f64::consts::FRAC_1_PI;
            gi.sky = [sky, sky, sky];
        }
        for _ in 0..8 {
            probes.update(&gi);
        }
        probes.settings.hysteresis = 0.75;
        probes.settings.rays_per_frame = rays * grid.len().min(16);
        Some(probes)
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
        fitted.max = Vec3::new(
            fitted.max.x.max(fitted.min.x + min_span),
            fitted.max.y.max(fitted.min.y + min_span),
            fitted.max.z.max(fitted.min.z + min_span),
        );

        let fsize = fitted.size();
        let min_dim = fsize.x.min(fsize.y).min(fsize.z);
        let inset = (min_dim * 0.08).clamp(0.05, 0.22);
        // Target at most 48 probes total (within the 64-probe WebGL2 atlas limit)
        // so rooms get fine horizontal and mid-height coverage without inflating
        // startup warm-up.
        let volume = (fsize.x * fsize.y * fsize.z).max(0.1);
        let mut spacing = float::powf(volume / 48.0, 1.0 / 3.0).max(1.0);
        let mut grid = ProbeGrid::spanning(&fitted, spacing, inset);
        while grid.len() > 48 {
            spacing *= 1.1;
            grid = ProbeGrid::spanning(&fitted, spacing, inset);
        }

        let diag = fsize.length();
        let rays = 48;
        let settings = ProbeSettings {
            rays_per_probe: rays,
            rays_per_frame: rays * grid.len(),
            hysteresis: 0.25,
            max_distance: diag.clamp(4.0, 24.0),
            normal_bias: (spacing * 0.1).clamp(0.05, 0.18),
            ..ProbeSettings::default()
        };
        let mut probes = Probes::new(grid, settings);
        let mut gi = GiScene::from_scene(scene);
        if scene.ambient_lux > 0.0 {
            let sky = scene.ambient_lux * core::f64::consts::FRAC_1_PI;
            gi.sky = [sky, sky, sky];
        }
        // Warm up across three full 4-rotation cycles with low hysteresis so
        // multi-bounce indoor indirect light converges before frame 1, then
        // restore smooth runtime hysteresis.
        for _ in 0..12 {
            probes.update(&gi);
        }
        probes.settings.hysteresis = 0.75;
        Some(probes)
    }

    /// The texture atlas as of the last [`Self::update`] (empty before the
    /// first): what the frame encoder sends to the GPU, without having to
    /// pack it itself.
    pub fn texels(&self) -> &[f32] {
        &self.texels
    }

    /// Clears every probe's per-rotation estimate slots so stale geometry or
    /// light layouts are not averaged into subsequent updates.
    fn clear_rotation_slots(&mut self) {
        self.rotation_irradiance.fill([0.0; 3]);
        self.rotation_distance.fill([0.0; 2]);
        self.rotation_seen.fill(0);
    }

    /// Forgets what the rays hit and clears the per-rotation estimates, so
    /// the next updates trace them afresh: call it when the scene's surfaces
    /// change.
    pub fn forget_rays(&mut self) {
        self.cache = RayCache::default();
        self.clear_rotation_slots();
    }

    /// Makes the cache match the settings and `scene`'s lamps, clearing it
    /// (along with the per-rotation estimates) if either changed.
    fn sync_cache(&mut self, scene: &GiScene) {
        let rays = self.settings.rays_per_probe.max(1);
        let keys: Vec<LightKey> = scene.lights.iter().map(light_key).collect();
        if self.cache.rays == rays && self.cache.lights == keys {
            return;
        }
        self.clear_rotation_slots();
        let slots = self.grid.len() * ROTATIONS;
        let c = &mut self.cache;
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

    /// Stores probe `p`'s freshly shaded rotation-`r` estimate in its slot
    /// and blends the mean of all seen rotations into the displayed texels.
    fn record_rotation(&mut self, p: usize, r: usize, samples: &[Sample]) {
        const TEXELS: usize = INNER * INNER;
        let slot_base = (p * ROTATIONS + r) * TEXELS;
        blend_samples(
            samples,
            &mut self.rotation_irradiance[slot_base..slot_base + TEXELS],
            &mut self.rotation_distance[slot_base..slot_base + TEXELS],
        );
        let mask = self.rotation_seen[p] | (1u8 << r);
        self.rotation_seen[p] = mask;
        let h = if self.updates[p] == 0 {
            0.0
        } else {
            self.settings.hysteresis
        };
        let base = p * TEXELS;
        let rot_base = p * ROTATIONS * TEXELS;
        blend_rotation_mean(
            &self.rotation_irradiance[rot_base..rot_base + ROTATIONS * TEXELS],
            &self.rotation_distance[rot_base..rot_base + ROTATIONS * TEXELS],
            mask,
            h,
            &mut self.irradiance[base..base + TEXELS],
            &mut self.distance[base..base + TEXELS],
        );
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
        let strengths: Vec<([f64; 3], f64)> = scene
            .lights
            .iter()
            .map(|l| {
                let (_, s, c) = unit_light(l);
                (c.map(f64::from), s)
            })
            .collect();
        let s_hash = strengths_hash(&strengths);
        if self.last_strengths_hash != s_hash {
            self.clear_rotation_slots();
            self.last_strengths_hash = s_hash;
        }
        for k in 0..count {
            let p = (self.next + k) % n;
            let r = self.updates[p] as usize % ROTATIONS;
            self.build_rays(p, r, scene);
            self.refresh_bounce(p, r);
            self.shade(p, r, scene, &strengths, &mut samples);
            self.record_rotation(p, r, &samples);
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

    /// Number of probes in the grid (test helper).
    #[cfg(test)]
    pub(crate) fn grid_len(&self) -> usize {
        self.grid.len()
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

    /// A closed room lit by a single point lamp near the −x wall, paired with
    /// probes at `hysteresis`. The lamp creates a bright hotspot near the −x
    /// wall and ceiling while the opposite surfaces rely on bounced light, so
    /// the four ray rotations have noticeably different estimates.
    pub(crate) fn lamp_room_with_hysteresis(hysteresis: f64) -> (GiScene, super::Probes) {
        let (red, green, white) = ([0.63, 0.065, 0.05], [0.14, 0.45, 0.091], [0.725; 3]);
        let lamp = LightSource::Point {
            position: Vec3::new(0.15, 1.85, 1.0),
            lumens: 1000.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        };
        let scene = closed(
            [red, green, white, white, white, white],
            [0.0; 3],
            alloc::vec![lamp],
        );
        let grid = super::ProbeGrid::spanning(&INSIDE, 1.0, 0.1);
        let rays = 16;
        let settings = super::ProbeSettings {
            rays_per_probe: rays,
            rays_per_frame: rays * grid.len(),
            hysteresis,
            ..super::ProbeSettings::default()
        };
        let probes = super::Probes::new(grid, settings);
        (scene, probes)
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

    /// Forgetting the rays drops both the ray-hit cache and the per-rotation
    /// estimate slots: retracing a previously cached rotation produces the
    /// exact same rotation-slot estimate in a static room, clears stale seen
    /// slots immediately, and converges back to the same settled irradiance.
    #[test]
    fn forget_rays_retraces_the_same_answer() {
        let scene = cornell();
        let mut a = settled(&scene, 1.0, ROTATIONS);
        let mut b = a.clone();
        b.forget_rays();
        assert!(b.rotation_seen.iter().all(|&m| m == 0));
        a.update(&scene);
        b.update(&scene);
        // Rotation 0 was cached in `a` and retraced afresh in `b`: every
        // probe's retraced ray hits and unit direct light match bit-for-bit,
        // probe 0's rotation-0 slot (shaded before probe 0's irradiance
        // diverges from `a`) matches bit-for-bit, and every probe's seen mask
        // records only rotation 0 (stale slots were cleared).
        const TEXELS: usize = INNER * INNER;
        let rays = a.cache.rays;
        let lights = a.cache.lights.len();
        for p in 0..a.grid_len() {
            assert_eq!(b.rotation_seen[p], 1u8);
            let ray_slot = (p * ROTATIONS) * rays;
            assert_eq!(
                a.cache.hits[ray_slot..ray_slot + rays],
                b.cache.hits[ray_slot..ray_slot + rays]
            );
            assert_eq!(
                a.cache.unit[ray_slot * lights..(ray_slot + rays) * lights],
                b.cache.unit[ray_slot * lights..(ray_slot + rays) * lights]
            );
        }
        assert_eq!(
            a.rotation_irradiance[0..TEXELS],
            b.rotation_irradiance[0..TEXELS]
        );
        assert_eq!(
            a.rotation_distance[0..TEXELS],
            b.rotation_distance[0..TEXELS]
        );
        // Continuing in the static room settles both to the same irradiance.
        for _ in 0..200 {
            a.update(&scene);
            b.update(&scene);
        }
        let at = (Vec3::new(1.0, 2.0, 1.0), -Vec3::Y);
        let ea = sum(a.irradiance(at.0, at.1));
        let eb = sum(b.irradiance(at.0, at.1));
        assert!(
            float::abs(ea - eb) / ea < 1e-6,
            "settled irradiance diverged after forget_rays: {ea} vs {eb}"
        );
    }

    /// Bounced light in a scene where nothing changes is one fixed amount, so
    /// once the probes have seen every ray rotation it must stop changing. With
    /// four fixed rotations blended by a moving average, it used to cycle
    /// every four updates instead: a wall lit by bounced light visibly pulsed.
    #[test]
    fn still_scene_bounce_light_settles() {
        // A closed room lit by one lamp; read a wall the lamp barely sees
        // directly, so its probe light is mostly bounce. Low hysteresis, as
        // the house uses, makes the cycle large.
        let (scene, mut probes) = rooms::lamp_room_with_hysteresis(0.6);
        for _ in 0..(40 * ROTATIONS) {
            probes.update(&scene);
        }
        let point = Vec3::new(0.05, 1.0, 1.0);
        let normal = Vec3::X;
        let mut lo = f64::MAX;
        let mut hi = f64::MIN;
        for _ in 0..(2 * ROTATIONS * probes.grid_len()) {
            probes.update(&scene);
            let g = probes.irradiance(point, normal)[1];
            lo = lo.min(g);
            hi = hi.max(g);
        }
        assert!(hi / lo <= 1.001, "bounce light still cycles: {lo} to {hi}");
    }

    /// Once settled in a still scene, every probe's displayed irradiance
    /// equals the arithmetic mean of its four per-rotation estimates within
    /// 1e-9 (the plan's acceptance tolerance).
    #[test]
    fn settled_value_is_the_mean_of_the_rotations() {
        let (scene, mut probes) = rooms::lamp_room_with_hysteresis(0.6);
        for _ in 0..(80 * ROTATIONS) {
            probes.update(&scene);
        }
        const TEXELS: usize = INNER * INNER;
        let all_mask = (1u8 << ROTATIONS) - 1;
        let mut max_diff = 0.0_f64;
        for p in 0..probes.grid_len() {
            assert_eq!(probes.rotation_seen[p], all_mask);
            let base = p * TEXELS;
            let rot_base = p * ROTATIONS * TEXELS;
            for t in 0..TEXELS {
                for c in 0..3 {
                    let mean = (0..ROTATIONS)
                        .map(|s| probes.rotation_irradiance[rot_base + s * TEXELS + t][c])
                        .sum::<f64>()
                        / ROTATIONS as f64;
                    let diff = float::abs(probes.irradiance[base + t][c] - mean);
                    max_diff = max_diff.max(diff);
                }
            }
        }
        assert!(
            max_diff <= 1e-9,
            "settled irradiance differs from mean of rotations by {max_diff}"
        );
    }

    /// Switching a lamp on still fades bounce light in across multiple
    /// updates at hysteresis 0.6 instead of popping in one frame: crossing
    /// 90% of the new settled bounce light takes at least 2 updates.
    #[test]
    fn lamp_switch_still_fades_in() {
        let (mut scene, mut probes) = rooms::lamp_room_with_hysteresis(0.6);
        let original_lumens = match scene.lights[0] {
            LightSource::Point { lumens, .. } => lumens,
            _ => unreachable!(),
        };
        // Start with the lamp dimmed off so all rays are cached and probes are dark.
        if let LightSource::Point { lumens, .. } = &mut scene.lights[0] {
            *lumens = 0.0;
        }
        for _ in 0..(2 * ROTATIONS) {
            probes.update(&scene);
        }
        let point = Vec3::new(0.05, 1.0, 1.0);
        let normal = Vec3::X;
        assert_eq!(sum(probes.irradiance(point, normal)), 0.0);

        // Find the settled target irradiance once the lamp is switched on.
        if let LightSource::Point { lumens, .. } = &mut scene.lights[0] {
            *lumens = original_lumens;
        }
        let mut target_probes = probes.clone();
        for _ in 0..(40 * ROTATIONS) {
            target_probes.update(&scene);
        }
        let target = sum(target_probes.irradiance(point, normal));
        assert!(target > 0.0);

        // Count updates needed to cross 90% of the settled bounce light.
        let mut updates_to_90 = None;
        for step in 1..=(20 * ROTATIONS) {
            probes.update(&scene);
            let current = sum(probes.irradiance(point, normal));
            if current >= 0.9 * target {
                updates_to_90 = Some(step);
                break;
            }
        }
        let crossed = updates_to_90.expect("bounce light must reach 90% of settled target");
        assert!(
            crossed >= 2,
            "lamp switch popped in {crossed} update(s) instead of fading in"
        );
    }

    /// Pre-fix single-rotation EMA update using the exact same warm cache and
    /// ray budget, without per-rotation averaging, used as the same-run
    /// reference loop for [`probe_update_cost`].
    fn baseline_probe_update(p_state: &mut Probes, sc: &GiScene) -> usize {
        let n = p_state.grid.len();
        p_state.sync_cache(sc);
        let count = p_state.probes_per_frame();
        let mut samples = Vec::with_capacity(p_state.settings.rays_per_probe);
        const TEXELS: usize = INNER * INNER;
        let mut fresh_irr = [[0.0; 3]; TEXELS];
        let mut fresh_dist = [[0.0; 2]; TEXELS];
        let strengths: Vec<([f64; 3], f64)> = sc
            .lights
            .iter()
            .map(|l| {
                let (_, s, c) = unit_light(l);
                (c.map(f64::from), s)
            })
            .collect();
        for k in 0..count {
            let p = (p_state.next + k) % n;
            let r = p_state.updates[p] as usize % ROTATIONS;
            p_state.build_rays(p, r, sc);
            p_state.refresh_bounce(p, r);
            p_state.shade(p, r, sc, &strengths, &mut samples);
            blend_samples(&samples, &mut fresh_irr, &mut fresh_dist);
            let h = if p_state.updates[p] == 0 {
                0.0
            } else {
                p_state.settings.hysteresis
            };
            let base = p * TEXELS;
            for t in 0..TEXELS {
                let old = &mut p_state.irradiance[base + t];
                for c in 0..3 {
                    old[c] = h * old[c] + (1.0 - h) * fresh_irr[t][c];
                }
                let od = &mut p_state.distance[base + t];
                for c in 0..2 {
                    od[c] = h * od[c] + (1.0 - h) * fresh_dist[t][c];
                }
            }
            p_state.updates[p] = p_state.updates[p].saturating_add(1);
        }
        p_state.next = (p_state.next + count) % n;
        p_state.frame += 1;
        p_state.version += 1;
        let mut texels = core::mem::take(&mut p_state.texels);
        p_state.write_texels(&mut texels);
        p_state.texels = texels;
        count * p_state.settings.rays_per_probe
    }

    /// Maximum allowed median ratio of per-rotation-averaged probe update over
    /// the pre-fix single-rotation baseline loop. Raised from `1.1x` to `1.5x`
    /// with 7 order-alternating interleaved rounds so OS scheduler jitter
    /// during parallel `cargo test --workspace` runs does not cause false
    /// failures while still catching algorithmic regressions.
    const MAX_PROBE_UPDATE_RATIO: f64 = 1.5;

    /// Updating probes with per-rotation averaging fires the exact same ray
    /// budget per frame (no extra ray tracing or shading) and keeps warm-cache
    /// update time within [`MAX_PROBE_UPDATE_RATIO`] of the pre-fix
    /// single-rotation update timed in the same run.
    #[test]
    fn probe_update_cost() {
        let scene = cornell();
        let grid = ProbeGrid::spanning(&INSIDE, 1.0, 0.1);
        let rays = ProbeSettings::default().rays_per_probe;
        let settings = ProbeSettings {
            rays_per_probe: rays,
            rays_per_frame: rays * grid.len(),
            hysteresis: 0.6,
            ..ProbeSettings::default()
        };
        let mut after = Probes::new(grid, settings);
        let expected_rays = after.probes_per_frame() * rays;
        // Warm the ray cache so all ROTATIONS are cached.
        for _ in 0..(2 * ROTATIONS) {
            assert_eq!(after.update(&scene), expected_rays);
        }
        let mut before = after.clone();

        let iters = 20;
        let measurement = simbiguity_core::timing::measure_interleaved_ratio(
            7,
            || {
                for _ in 0..iters {
                    assert_eq!(after.update(&scene), expected_rays);
                }
            },
            || {
                for _ in 0..iters {
                    assert_eq!(baseline_probe_update(&mut before, &scene), expected_rays);
                }
            },
        );
        if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
            &measurement,
            MAX_PROBE_UPDATE_RATIO,
            cfg!(not(coverage)),
            "probe_update_cost",
        ) {
            panic!("{msg}");
        }
    }

    /// Cache invalidation via `sync_cache` (when a lamp moves or
    /// `rays_per_probe` changes) clears the per-rotation slots so stale
    /// geometry or lamp layouts never dilute subsequent updates.
    #[test]
    fn clear_rotation_slots_resets_seen_mask_and_slot_buffers() {
        let (mut scene, mut probes) = rooms::lamp_room_with_hysteresis(0.6);
        for _ in 0..ROTATIONS {
            probes.update(&scene);
        }
        let all_mask = (1u8 << ROTATIONS) - 1;
        assert!(probes.rotation_seen.iter().all(|&m| m == all_mask));

        // Moving a lamp invalidates the cache inside `sync_cache` and clears
        // prior rotation slots before storing the newly shaded rotation.
        if let LightSource::Point { position, .. } = &mut scene.lights[0] {
            position.x += 0.5;
        }
        probes.update(&scene);
        // After one update (rotation 0), only bit 0 is set and slots 1..4 are zeroed.
        const TEXELS: usize = INNER * INNER;
        for p in 0..probes.grid_len() {
            assert_eq!(probes.rotation_seen[p], 1u8);
            for s in 1..ROTATIONS {
                let slot = (p * ROTATIONS + s) * TEXELS;
                assert!(probes.rotation_irradiance[slot..slot + TEXELS]
                    .iter()
                    .all(|&v| v == [0.0; 3]));
                assert!(probes.rotation_distance[slot..slot + TEXELS]
                    .iter()
                    .all(|&v| v == [0.0; 2]));
            }
        }
    }

    /// `record_rotation` applies zero hysteresis on a probe's first update,
    /// records the rotation bit, and blends the mean of seen rotations on
    /// subsequent updates.
    #[test]
    fn record_rotation_uses_zero_hysteresis_on_first_update_and_averages_seen_slots() {
        let (_, mut probes) = rooms::lamp_room_with_hysteresis(0.6);
        let dir_samples = |radiance: [f64; 3], distance: f64| -> Vec<Sample> {
            (0..64)
                .map(|k| Sample {
                    dir: fibonacci_direction(k, 64),
                    radiance,
                    distance,
                })
                .collect()
        };
        // First update (updates[0] == 0): hysteresis is bypassed (h = 0).
        let s0 = dir_samples([1.0, 0.0, 0.0], 2.0);
        probes.record_rotation(0, 0, &s0);
        probes.updates[0] = 1;
        assert_eq!(probes.rotation_seen[0], 0b0001);
        let pi = core::f64::consts::PI;
        assert!(float::abs(probes.irradiance[0][0] - pi) < 1e-6);

        // Second update (updates[0] == 1): mean of slots {0, 1} is 2*pi,
        // blended with h = 0.6 gives 0.6 * pi + 0.4 * 2*pi = 1.4 * pi.
        let s1 = dir_samples([3.0, 0.0, 0.0], 2.0);
        probes.record_rotation(0, 1, &s1);
        assert_eq!(probes.rotation_seen[0], 0b0011);
        assert!(float::abs(probes.irradiance[0][0] - 1.4 * pi) < 1e-5);
    }

    /// Dimming a lamp clears stale rotation slots shaded under the old lamp
    /// strength so hysteresis immediately targets the new brightness, then
    /// refills all four rotation slots once the lamp holds steady.
    #[test]
    fn dimming_lamp_clears_stale_rotation_slots_for_immediate_response() {
        let (mut scene, mut probes) = rooms::lamp_room_with_hysteresis(0.6);
        for _ in 0..ROTATIONS {
            probes.update(&scene);
        }
        let all_mask = (1u8 << ROTATIONS) - 1;
        assert!(probes.rotation_seen.iter().all(|&m| m == all_mask));

        if let LightSource::Point { lumens, .. } = &mut scene.lights[0] {
            *lumens *= 0.5;
        }
        probes.update(&scene);
        assert!(probes.rotation_seen.iter().all(|&m| m == 1u8));

        for _ in 1..ROTATIONS {
            probes.update(&scene);
        }
        assert!(probes.rotation_seen.iter().all(|&m| m == all_mask));
    }

    /// `strengths_hash` is deterministic for identical light lists and
    /// changes when any lamp's strength, colour, or count changes.
    #[test]
    fn strengths_hash_distinguishes_strength_colour_and_count() {
        let a = [([1.0, 1.0, 1.0], 1000.0)];
        let b = [([1.0, 1.0, 1.0], 1000.0)];
        let dimmed = [([1.0, 1.0, 1.0], 500.0)];
        let tinted = [([1.0, 0.8, 0.6], 1000.0)];
        let two = [([1.0, 1.0, 1.0], 1000.0), ([1.0, 1.0, 1.0], 1000.0)];
        assert_eq!(strengths_hash(&a), strengths_hash(&b));
        assert_ne!(strengths_hash(&a), strengths_hash(&dimmed));
        assert_ne!(strengths_hash(&a), strengths_hash(&tinted));
        assert_ne!(strengths_hash(&a), strengths_hash(&two));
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

    /// Multi-room levels place a cell-aligned probe grid that keeps every probe
    /// cleanly out of interior dividing wall planes so no probe is trapped in
    /// solid geometry.
    #[test]
    fn auto_for_level_multi_room_clears_interior_dividing_walls() {
        let mut s = Scene::new();
        s.ambient_lux = 10.0;
        let floor = s.add_mesh(crate::mesh::Mesh::cuboid(Vec3::new(8.0, 0.1, 8.0)));
        s.add_node(
            floor,
            simbiguity_math::Mat4::translation(Vec3::new(4.0, -0.05, -4.0)),
            crate::scene::Material::pbr([0.6; 3], 0.8, 0.0),
        );
        // 2×2 multi-room layout with dividing walls at x = 4.0 and z = -4.0.
        let mut level = Level::new();
        for row in 0..2 {
            for col in 0..2 {
                let x0 = f64::from(col) * 4.0;
                let z0 = -f64::from(row + 1) * 4.0;
                level.add_cell(Aabb {
                    min: Vec3::new(x0, 0.0, z0),
                    max: Vec3::new(x0 + 4.0, 2.6, z0 + 4.0),
                });
            }
        }
        let probes = Probes::auto_for_level(&s, &level).expect("multi-room level gets probes");
        assert!(probes.grid.len() >= 16);
        for i in 0..probes.grid.len() {
            let p = probes.grid.position(i);
            assert!(
                float::abs(p.x - 4.0) >= 0.15,
                "probe {i} at {p:?} landed inside x = 4.0 dividing wall"
            );
            assert!(
                float::abs(p.z - (-4.0)) >= 0.15,
                "probe {i} at {p:?} landed inside z = -4.0 dividing wall"
            );
        }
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
