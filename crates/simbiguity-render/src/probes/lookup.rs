//! Reading the probes: which eight probes and four texels light a point,
//! and how much each counts.

use simbiguity_math::{float, Vec3};

use super::octahedral::{bilinear, bilinear_taps, oct_encode, INNER};
use super::{Probes, ROTATIONS};

/// Number of [`ROTATIONS`]-frame stagger buckets across the 32-update bounce
/// lookup refresh cycle (`8 × 4 = 32`).
pub(super) const BOUNCE_REFRESH_BUCKETS: usize = 32 / ROTATIONS;

/// Decides whether probe `probe` refreshes its cached bounce-lookup weights on
/// its `updates`-th update. Every probe refreshes throughout its first
/// `2 * ROTATIONS` updates while distance maps settle, stays quiet through the
/// rest of the first 32-update window (preserving warm-up determinism for
/// short-warm-up scenes), and from update 32 onward refreshes all `ROTATIONS`
/// rotations once every 32 updates on a probe-staggered bucket so an all-probe
/// grid never refreshes every probe in lockstep on the same frame.
pub(super) fn should_refresh_bounce(probe: usize, updates: usize) -> bool {
    if updates < 2 * ROTATIONS {
        return true;
    }
    const CYCLE: usize = BOUNCE_REFRESH_BUCKETS * ROTATIONS;
    if updates < CYCLE {
        return false;
    }
    ((updates - CYCLE) / ROTATIONS) % BOUNCE_REFRESH_BUCKETS == probe % BOUNCE_REFRESH_BUCKETS
}

/// Where to read the probes' light for one point and normal
/// ([`Probes::lookup`]): eight probes with weights summing to 1, and the
/// four texels (with bilinear weights) of the normal's direction, which
/// are the same in every probe's square.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Lookup {
    /// The probes.
    pub probes: [u32; 8],
    /// Their weights.
    pub weights: [f64; 8],
    /// The texels, within each probe's square.
    pub texels: [u8; 4],
    /// The texels' weights.
    pub taps: [f64; 4],
}

impl Probes {
    /// [`Self::irradiance`] where the grid covers `point`; elsewhere the
    /// even `ambient` glow.
    pub fn irradiance_or(&self, ambient: f64, point: Vec3, normal: Vec3) -> [f64; 3] {
        if self.grid.coverage().expanded(1e-6).contains(point) {
            self.irradiance(point, normal)
        } else {
            [ambient; 3]
        }
    }

    /// Indirect light arriving at `point` on a surface facing `normal`,
    /// lux per channel: the eight probes around it, each weighted by
    ///
    /// - **trilinear** closeness;
    /// - **facing**: a probe behind the surface counts less
    ///   (`((cos + 1) / 2)² + 0.2`);
    /// - **visibility**: if the probe's distance map says something nearer
    ///   than the point lies that way, Chebyshev's inequality bounds the
    ///   chance it can see the point anyway, `σ² / (σ² + (d − μ)²)`, cubed
    ///   to sharpen it.
    ///
    /// `site/js/shaders/pbr.frag` (`probe_irradiance`) is a port.
    pub fn irradiance(&self, point: Vec3, normal: Vec3) -> [f64; 3] {
        self.lookup(point, normal)
            .map_or([0.0; 3], |l| self.read(&l))
    }

    /// The light a [`Lookup`] points at: its probes' irradiance in its
    /// direction, blended by its weights. Lux per channel.
    pub fn read(&self, l: &Lookup) -> [f64; 3] {
        let mut sum = [0.0; 3];
        for (&p, &w) in l.probes.iter().zip(&l.weights) {
            let base = p as usize * INNER * INNER;
            for (&t, &b) in l.texels.iter().zip(&l.taps) {
                let e = self
                    .irradiance
                    .get(base + t as usize)
                    .copied()
                    .unwrap_or([0.0; 3]);
                let wb = w * b;
                for c in 0..3 {
                    sum[c] += wb * e[c];
                }
            }
        }
        sum
    }

    /// Where [`Self::irradiance`] reads for `point` and `normal` (see
    /// there for the weights), without reading it: `None` when no probe
    /// can see the point at all.
    pub fn lookup(&self, point: Vec3, normal: Vec3) -> Option<Lookup> {
        let g = &self.grid;
        let biased = point + normal * self.settings.normal_bias;
        let rel = biased - g.origin;
        let coord = [
            rel.x / g.spacing.x,
            rel.y / g.spacing.y,
            rel.z / g.spacing.z,
        ];
        let mut base = [0usize; 3];
        let mut alpha = [0.0; 3];
        for a in 0..3 {
            let top = (g.counts[a] - 1) as f64;
            let c = simbiguity_math::clamp_f64(coord[a], 0.0, top);
            let b = float::floor(c).min(top - 1.0).max(0.0);
            base[a] = b as usize;
            alpha[a] = (c - b).clamp(0.0, 1.0);
        }
        let mut out = Lookup::default();
        let (texels, taps) = bilinear_taps(oct_encode(normal));
        out.texels = texels.map(|t| t as u8);
        out.taps = taps;
        let mut total = 0.0;
        for corner in 0..8 {
            let off = [corner & 1, (corner >> 1) & 1, (corner >> 2) & 1];
            let idx = g.index(base[0] + off[0], base[1] + off[1], base[2] + off[2]);
            let probe = g.position(idx);
            let mut trilinear = 1.0;
            for a in 0..3 {
                trilinear *= if off[a] == 1 {
                    alpha[a]
                } else {
                    1.0 - alpha[a]
                };
            }
            let to_probe = (probe - point).normalize().unwrap_or(normal);
            let facing = (to_probe.dot(normal) + 1.0) * 0.5;
            let mut w = facing * facing + 0.2;
            let from_probe = biased - probe;
            let d = from_probe.length();
            if d > 1e-9 {
                let [mean, mean2] = self.sample_distance(idx, from_probe * (1.0 / d));
                if d > mean {
                    let variance = float::abs(mean2 - mean * mean);
                    let gap = d - mean;
                    let cheb = variance / (variance + gap * gap).max(1e-12);
                    w *= (cheb * cheb * cheb).max(0.05);
                }
            }
            // Crush tiny weights, so a probe that barely counts cannot
            // smear light where it should be dark.
            let w = if w < 0.2 { w * w * w / (0.2 * 0.2) } else { w };
            let w = (w * trilinear).max(0.0);
            out.probes[corner] = idx as u32;
            out.weights[corner] = w;
            total += w;
        }
        if total <= 1e-12 {
            return None;
        }
        for w in out.weights.iter_mut() {
            *w /= total;
        }
        Some(out)
    }

    /// Probe `p`'s irradiance toward `dir`, bilinear between texels.
    pub fn sample_irradiance(&self, p: usize, dir: Vec3) -> [f64; 3] {
        let base = p * INNER * INNER;
        bilinear(oct_encode(dir), |t| {
            self.irradiance.get(base + t).copied().unwrap_or([0.0; 3])
        })
    }

    /// Probe `p`'s (mean, mean squared) distance toward `dir`.
    pub fn sample_distance(&self, p: usize, dir: Vec3) -> [f64; 2] {
        let base = p * INNER * INNER;
        bilinear(oct_encode(dir), |t| {
            self.distance.get(base + t).copied().unwrap_or([0.0; 2])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ProbeGrid, ProbeSettings};
    use super::*;
    use simbiguity_geometry::Aabb;

    /// 2 × 2 × 2 probes in a 2 m room, every texel holding `irr` and
    /// seeing walls `far` metres away (no variance).
    fn uniform(irr: [f64; 3], far: f64) -> Probes {
        let room = Aabb {
            min: Vec3::new(0.0, 0.0, 0.0),
            max: Vec3::new(2.0, 2.0, 2.0),
        };
        let mut p = Probes::new(ProbeGrid::in_cell(&room, 1.0), ProbeSettings::default());
        p.irradiance.iter_mut().for_each(|e| *e = irr);
        p.distance.iter_mut().for_each(|d| *d = [far, far * far]);
        p
    }

    /// The eight weights of a lookup always add up to 1, so blending eight
    /// probes that agree gives back exactly what they agree on.
    #[test]
    fn weights_sum_to_one_and_agreeing_probes_read_back() {
        let p = uniform([3.0, 2.0, 1.0], 10.0);
        let l = p.lookup(Vec3::new(0.7, 0.3, 1.2), Vec3::Y).unwrap();
        let total: f64 = l.weights.iter().sum();
        assert!(float::abs(total - 1.0) < 1e-12);
        let e = p.irradiance(Vec3::new(0.7, 0.3, 1.2), Vec3::Y);
        for (a, b) in e.iter().zip([3.0, 2.0, 1.0]) {
            assert!(float::abs(a - b) < 1e-9);
        }
    }

    /// A point right beside one probe, on a surface facing it, leans on
    /// that probe most: trilinear weights favour the nearest corner of the
    /// cell. (Facing matters too: a probe *behind* the surface would count
    /// less however close it was.)
    #[test]
    fn nearest_probe_counts_most() {
        let p = uniform([1.0; 3], 10.0);
        let at = p.grid.position(0) + Vec3::new(0.05, 0.05, 0.05);
        let toward = Vec3::new(-1.0, -1.0, -1.0).normalize().unwrap();
        let l = p.lookup(at, toward).unwrap();
        let best = (0..8)
            .max_by(|&a, &b| l.weights[a].total_cmp(&l.weights[b]))
            .unwrap();
        assert_eq!(l.probes[best], 0);
    }

    /// Chebyshev visibility: a probe whose distance map says a wall stands
    /// 0.1 m away in every direction cannot see a point a metre off, so
    /// its weight is cut to almost nothing compared with an open grid.
    #[test]
    fn walled_in_probes_lose_weight() {
        let open = uniform([1.0; 3], 10.0);
        let mut walled = uniform([1.0; 3], 10.0);
        let base = 0;
        for t in 0..INNER * INNER {
            walled.distance[base + t] = [0.1, 0.01];
        }
        let at = Vec3::new(1.0, 1.0, 1.0);
        let wo = open.lookup(at, Vec3::Y).unwrap();
        let ww = walled.lookup(at, Vec3::Y).unwrap();
        let w0 = |l: &Lookup| {
            *l.probes
                .iter()
                .zip(&l.weights)
                .find(|(p, _)| **p == 0)
                .unwrap()
                .1
        };
        assert!(w0(&ww) < 0.1 * w0(&wo), "{} vs {}", w0(&ww), w0(&wo));
    }

    /// Outside the room the probes look after, `irradiance_or` gives the
    /// even ambient glow instead of stretching the nearest probes.
    #[test]
    fn irradiance_or_falls_back_outside_coverage() {
        let p = uniform([5.0; 3], 10.0);
        assert_eq!(
            p.irradiance_or(0.25, Vec3::new(9.0, 1.0, 1.0), Vec3::Y),
            [0.25; 3]
        );
        let inside = p.irradiance_or(0.25, Vec3::new(1.0, 1.0, 1.0), Vec3::Y);
        assert!(float::abs(inside[0] - 5.0) < 1e-9);
    }

    /// Reading one probe in a direction between texels blends the texels
    /// bilinearly: a probe whose texels hold their column number reads a
    /// value between 0 and 5, never outside.
    #[test]
    fn sample_irradiance_stays_within_the_texels() {
        let mut p = uniform([0.0; 3], 10.0);
        for t in 0..INNER * INNER {
            p.irradiance[t] = [(t % INNER) as f64; 3];
        }
        for d in [Vec3::X, -Vec3::Y, Vec3::Z, Vec3::new(0.3, 0.4, -0.5)] {
            let e = p.sample_irradiance(0, d.normalize().unwrap())[0];
            assert!((0.0..=(INNER - 1) as f64).contains(&e));
        }
        assert_eq!(p.sample_distance(1, Vec3::Z), [10.0, 100.0]);
    }

    /// Every probe refreshes bounce lookups throughout its first
    /// `2 * ROTATIONS` updates while probe distance maps are still settling.
    #[test]
    fn should_refresh_bounce_always_true_during_initial_warmup() {
        for p in 0..16 {
            for u in 0..(2 * ROTATIONS) {
                assert!(
                    should_refresh_bounce(p, u),
                    "probe {p} update {u} must refresh during warm-up"
                );
            }
        }
    }

    /// After the initial `2 * ROTATIONS` warm-up, no probe refreshes during
    /// the remainder of the first 32-update cycle (`8..32`), and from update
    /// 32 onward every probe refreshes each of its `ROTATIONS` ray rotations
    /// exactly once per 32-update cycle with at most `ceil(N / 8)` probes
    /// refreshing on any single frame (never all probes in lockstep).
    #[test]
    fn should_refresh_bounce_staggers_probes_and_covers_all_rotations() {
        let n = 108;
        let cycle = BOUNCE_REFRESH_BUCKETS * ROTATIONS;
        for p in 0..n {
            for u in (2 * ROTATIONS)..cycle {
                assert!(
                    !should_refresh_bounce(p, u),
                    "probe {p} update {u} must stay quiet until the first full cycle"
                );
            }
            let mut seen_rotations = [0usize; ROTATIONS];
            for u in cycle..(2 * cycle) {
                if should_refresh_bounce(p, u) {
                    seen_rotations[u % ROTATIONS] += 1;
                }
            }
            assert_eq!(
                seen_rotations, [1; ROTATIONS],
                "probe {p} must refresh every rotation once per {cycle}-update cycle"
            );
        }
        let max_per_frame = n.div_ceil(BOUNCE_REFRESH_BUCKETS);
        for u in cycle..(2 * cycle) {
            let active = (0..n).filter(|&p| should_refresh_bounce(p, u)).count();
            assert!(
                active <= max_per_frame,
                "frame update {u} refreshed {active} probes, exceeding staggered cap {max_per_frame}"
            );
        }
    }
}
