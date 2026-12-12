//! Where the probes stand and how hard they work.

use simbiguity_geometry::Aabb;
use simbiguity_math::{float, Vec3};

/// Where the probes stand: a regular grid of `counts` probes, the first at
/// `origin`, `spacing` apart along each axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProbeGrid {
    /// The probe at grid position (0, 0, 0).
    pub origin: Vec3,
    /// Metres between neighbouring probes, per axis.
    pub spacing: Vec3,
    /// Probes along x, y and z (each at least 2, so there is always a
    /// pair to blend between).
    pub counts: [usize; 3],
}

impl ProbeGrid {
    /// Probes filling room `bounds`, about `spacing` metres apart: the room
    /// is cut into equal cells and a probe floats in the middle of each,
    /// so none sits on a wall.
    pub fn in_cell(bounds: &Aabb, spacing: f64) -> ProbeGrid {
        let size = bounds.size();
        let spacing = spacing.max(1e-3);
        let count = |s: f64| (float::round(s / spacing) as usize).max(2);
        let counts = [count(size.x), count(size.y), count(size.z)];
        let step = Vec3::new(
            size.x / counts[0] as f64,
            size.y / counts[1] as f64,
            size.z / counts[2] as f64,
        );
        ProbeGrid {
            origin: bounds.min + step * 0.5,
            spacing: step,
            counts,
        }
    }

    /// Probes spanning room `bounds` from wall to wall, about `spacing`
    /// metres apart, the outermost `inset` metres in from each wall.
    ///
    /// This is the placement to shade a room's walls with. A wall reads
    /// its light from the nearest layer of probes; [`Self::in_cell`] puts
    /// that layer half a cell out into the room, where it sees the lit
    /// middle of the room better than the wall does and reads too bright
    /// (about 12 % in the Cornell box). Just in front of the wall, the
    /// probes see almost exactly what the wall sees (about 4 %).
    pub fn spanning(bounds: &Aabb, spacing: f64, inset: f64) -> ProbeGrid {
        let size = bounds.size();
        let spacing = spacing.max(1e-3);
        let axis = |s: f64| {
            let inset = simbiguity_math::clamp_f64(inset, 0.0, s * 0.25);
            let span = s - 2.0 * inset;
            let n = (float::round(span / spacing) as usize + 1).max(2);
            (inset, span / (n - 1) as f64, n)
        };
        let (x, y, z) = (axis(size.x), axis(size.y), axis(size.z));
        ProbeGrid {
            origin: bounds.min + Vec3::new(x.0, y.0, z.0),
            spacing: Vec3::new(x.1, y.1, z.1),
            counts: [x.2, y.2, z.2],
        }
    }

    /// How many probes.
    pub fn len(&self) -> usize {
        self.counts[0] * self.counts[1] * self.counts[2]
    }

    /// Whether the grid has no probes.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The probe number of grid position `(x, y, z)`: x fastest, then y.
    pub fn index(&self, x: usize, y: usize, z: usize) -> usize {
        x + self.counts[0] * (y + self.counts[1] * z)
    }

    /// Where probe `i` stands.
    pub fn position(&self, i: usize) -> Vec3 {
        let [nx, ny, _] = self.counts;
        let (x, y, z) = (i % nx, (i / nx) % ny, i / (nx * ny));
        self.origin
            + Vec3::new(
                x as f64 * self.spacing.x,
                y as f64 * self.spacing.y,
                z as f64 * self.spacing.z,
            )
    }

    /// The box the probes look after: their hull grown by half a spacing,
    /// which for [`Self::in_cell`] is the room itself.
    pub fn coverage(&self) -> Aabb {
        let half = self.spacing * 0.5;
        let far = self.position(self.len().saturating_sub(1));
        Aabb {
            min: self.origin - half,
            max: far + half,
        }
    }
}

/// How hard the probes work.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProbeSettings {
    /// Rays each probe fires when it updates.
    pub rays_per_probe: usize,
    /// Rays all the probes together may fire in one frame (the budget):
    /// that many ÷ [`Self::rays_per_probe`] probes update per frame, in
    /// turn.
    pub rays_per_frame: usize,
    /// The fraction of the old estimate each update keeps (`0..1`): more
    /// is smoother and slower to follow a change. Blended against the mean
    /// of the probe's seen ray rotations, so even a low hysteresis settles
    /// to one steady value in a still scene.
    pub hysteresis: f64,
    /// How far rays look, metres.
    pub max_distance: f64,
    /// Shading points are moved this far (metres) along their normal
    /// before looking up the probes, so a surface's own probes do not see
    /// it as an occluder.
    pub normal_bias: f64,
    /// Seeds the rays' random rotations.
    pub seed: u64,
}

impl Default for ProbeSettings {
    fn default() -> ProbeSettings {
        ProbeSettings {
            rays_per_probe: 128,
            rays_per_frame: 128 * 64,
            hysteresis: 0.9,
            max_distance: 20.0,
            normal_bias: 0.15,
            seed: 0x5EED_6100,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room() -> Aabb {
        Aabb {
            min: Vec3::new(0.0, 0.0, 0.0),
            max: Vec3::new(6.0, 3.0, 4.0),
        }
    }

    /// A 6 × 3 × 4 m room with probes about 1 m apart gets 6 × 3 × 4 = 72
    /// probes, one floating in the middle of each 1 m cell — so the first
    /// stands half a metre in from the corner, never on a wall.
    #[test]
    fn in_cell_puts_a_probe_in_the_middle_of_each_cell() {
        let g = ProbeGrid::in_cell(&room(), 1.0);
        assert_eq!(g.counts, [6, 3, 4]);
        assert_eq!(g.len(), 72);
        assert!(!g.is_empty());
        assert!((g.origin - Vec3::new(0.5, 0.5, 0.5)).length() < 1e-12);
        assert!((g.spacing - Vec3::new(1.0, 1.0, 1.0)).length() < 1e-12);
    }

    /// A spacing that does not divide the room evenly is stretched so the
    /// cells still fill it exactly: 6 m at "about 1.4 m" is 4.3 cells,
    /// rounded to 4 cells of 1.5 m.
    #[test]
    fn in_cell_stretches_spacing_to_fit() {
        let g = ProbeGrid::in_cell(&room(), 1.4);
        assert_eq!(g.counts[0], 4);
        assert!(float::abs(g.spacing.x - 1.5) < 1e-12);
    }

    /// Even a room thinner than the spacing gets two probes along each
    /// axis, so there is always a pair to blend between.
    #[test]
    fn in_cell_keeps_at_least_two_per_axis() {
        let thin = Aabb {
            min: Vec3::new(0.0, 0.0, 0.0),
            max: Vec3::new(0.2, 0.2, 0.2),
        };
        assert_eq!(ProbeGrid::in_cell(&thin, 5.0).counts, [2, 2, 2]);
    }

    /// `index` numbers x fastest, then y, then z, and `position` undoes
    /// it: probe (2, 1, 3) is number 2 + 6·(1 + 3·3) = 62 and stands at
    /// the centre of that cell.
    #[test]
    fn index_and_position_agree() {
        let g = ProbeGrid::in_cell(&room(), 1.0);
        assert_eq!(g.index(2, 1, 3), 62);
        assert!((g.position(62) - Vec3::new(2.5, 1.5, 3.5)).length() < 1e-12);
        for i in 0..g.len() {
            let p = g.position(i) - g.origin;
            let (x, y, z) = (
                float::round(p.x / g.spacing.x) as usize,
                float::round(p.y / g.spacing.y) as usize,
                float::round(p.z / g.spacing.z) as usize,
            );
            assert_eq!(g.index(x, y, z), i);
        }
    }

    /// Spanning a 6 × 3 × 4 m room with probes about 1.5 m apart, 0.1 m in
    /// from the walls: 5.8 m / 1.5 ≈ 4 gaps (5 probes) along x, 2.8 / 1.5 ≈
    /// 2 gaps (3) up, 3.8 / 1.5 ≈ 3 gaps (4) along z. The first probe is
    /// 0.1 m from the corner and the last 0.1 m from the opposite one.
    #[test]
    fn spanning_runs_wall_to_wall() {
        let g = ProbeGrid::spanning(&room(), 1.5, 0.1);
        assert_eq!(g.counts, [5, 3, 4]);
        assert!((g.origin - Vec3::new(0.1, 0.1, 0.1)).length() < 1e-12);
        let last = g.position(g.len() - 1);
        assert!((last - Vec3::new(5.9, 2.9, 3.9)).length() < 1e-12);
    }

    /// An inset too big for a thin room is cut down to a quarter of the
    /// room, and there are still at least two probes along each axis.
    #[test]
    fn spanning_clamps_inset_and_keeps_two() {
        let thin = Aabb {
            min: Vec3::new(0.0, 0.0, 0.0),
            max: Vec3::new(0.4, 0.4, 0.4),
        };
        let g = ProbeGrid::spanning(&thin, 5.0, 1.0);
        assert_eq!(g.counts, [2, 2, 2]);
        assert!(float::abs(g.origin.x - 0.1) < 1e-12);
        assert!(float::abs(g.position(1).x - 0.3) < 1e-12);
    }

    /// The probes' coverage is the room they were placed in: their hull
    /// grown by half a cell on every side.
    #[test]
    fn coverage_is_the_room() {
        let c = ProbeGrid::in_cell(&room(), 1.0).coverage();
        assert!((c.min - room().min).length() < 1e-12);
        assert!((c.max - room().max).length() < 1e-12);
    }

    /// The default settings fire 128 rays a probe and budget 64 probes'
    /// worth a frame, keeping 90 % of the old estimate each update.
    #[test]
    fn default_settings() {
        let s = ProbeSettings::default();
        assert_eq!(s.rays_per_probe, 128);
        assert_eq!(s.rays_per_frame / s.rays_per_probe, 64);
        assert!((0.0..1.0).contains(&s.hysteresis));
    }
}
