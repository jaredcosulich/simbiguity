//! Live zero-crossing readout trackers for `simbiguity-physics-wasm` sessions
//! (tennis-racket intermediate-axis flips and hanging-chain swing periods).

use simbiguity_physics::cloth_scenes::bernoulli_hanging_chain_period;
use simbiguity_physics::World;

/// Tracks linearly interpolated sign changes of a scalar signal and records
/// the elapsed time between consecutive crossings.
pub(crate) struct ZeroCrossingTracker {
    prev_value: f64,
    prev_time: f64,
    last_cross: f64,
    last_interval: f64,
}

impl ZeroCrossingTracker {
    /// Starts tracking from `(initial_value, initial_time)` with no crossing
    /// recorded yet.
    pub(crate) fn new(initial_value: f64, initial_time: f64) -> Self {
        Self {
            prev_value: initial_value,
            prev_time: initial_time,
            last_cross: f64::NAN,
            last_interval: f64::NAN,
        }
    }

    /// Feeds `(curr, time)` and updates the last crossing interval whenever
    /// the signal changes sign. Returns the updated interval if a crossing
    /// closed a pair.
    pub(crate) fn record(&mut self, curr: f64, time: f64) -> Option<f64> {
        let prev = self.prev_value;
        let mut interval = None;
        if (prev > 0.0 && curr <= 0.0) || (prev < 0.0 && curr >= 0.0) {
            let frac = prev / (prev - curr);
            let t_cross = self.prev_time + frac * (time - self.prev_time);
            if self.last_cross.is_finite() {
                let dt = t_cross - self.last_cross;
                self.last_interval = dt;
                interval = Some(dt);
            }
            self.last_cross = t_cross;
        }
        self.prev_value = curr;
        self.prev_time = time;
        interval
    }

    /// Time between the most recent two zero crossings, or `NaN` before two
    /// crossings have been observed.
    pub(crate) fn last_interval(&self) -> f64 {
        self.last_interval
    }
}

/// Returns the index (`0`, `1`, or `2`) of the intermediate principal moment
/// of inertia in `inertia`.
pub(crate) fn intermediate_axis_index(inertia: [f64; 3]) -> usize {
    let mut idx = [0usize, 1, 2];
    if inertia[idx[0]] > inertia[idx[1]] {
        idx.swap(0, 1);
    }
    if inertia[idx[1]] > inertia[idx[2]] {
        idx.swap(1, 2);
    }
    if inertia[idx[0]] > inertia[idx[1]] {
        idx.swap(0, 1);
    }
    idx[1]
}

/// Tracks intermediate-axis body-frame spin sign changes on `world.bodies[0]`
/// alongside Landau's elliptic-function flip interval.
pub(crate) struct FlipTracker {
    axis: usize,
    crossings: ZeroCrossingTracker,
    landau_interval: f64,
}

impl FlipTracker {
    /// Builds a tracker for `world.bodies[0]`, or `None` if no rigid body
    /// with positive principal moments is present.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn from_world(world: &World) -> Option<Self> {
        let b = world.bodies.first()?;
        let inv = b.inv_inertia_body;
        if !(inv.x > 0.0 && inv.y > 0.0 && inv.z > 0.0) {
            return None;
        }
        let inertia = [1.0 / inv.x, 1.0 / inv.y, 1.0 / inv.z];
        let axis = intermediate_axis_index(inertia);
        let w = b.orientation.conjugate().rotate(b.angular_velocity);
        let w_arr = [w.x, w.y, w.z];
        let landau_interval = simbiguity_physics::rigid::free_top_flip_interval(inertia, w_arr);
        Some(Self {
            axis,
            crossings: ZeroCrossingTracker::new(w_arr[axis], world.time()),
            landau_interval,
        })
    }

    /// Samples the tracked body's intermediate-axis body-frame spin after a
    /// world step.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn update(&mut self, world: &World) {
        let Some(b) = world.bodies.first() else {
            return;
        };
        let w = b.orientation.conjugate().rotate(b.angular_velocity);
        let curr = [w.x, w.y, w.z][self.axis];
        self.crossings.record(curr, world.time());
    }

    /// Live interval between the last two intermediate-axis sign changes.
    pub(crate) fn live_interval(&self) -> f64 {
        self.crossings.last_interval()
    }

    /// Landau closed-form flip interval in seconds.
    pub(crate) fn landau_interval(&self) -> f64 {
        self.landau_interval
    }
}

/// Tracks free-end zero crossings of `world.cloths[0]` alongside Bernoulli's
/// hanging-chain fundamental period `4π √(L/g) / j₀,₁`.
pub(crate) struct ChainTracker {
    crossings: ZeroCrossingTracker,
    bernoulli_period: f64,
}

impl ChainTracker {
    /// Builds a tracker for `world.cloths[0]`, or `None` if no cloth with a
    /// positive length and nonzero gravity is present.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn from_world(world: &World) -> Option<Self> {
        let cloth = world.cloths.first()?;
        let tip = cloth.positions.last()?;
        let length = cloth.polyline_length();
        let g = world.gravity.acceleration.length();
        let bernoulli_period = bernoulli_hanging_chain_period(length, g);
        if !bernoulli_period.is_finite() {
            return None;
        }
        Some(Self {
            crossings: ZeroCrossingTracker::new(tip.x, world.time()),
            bernoulli_period,
        })
    }

    /// Samples the hanging chain's free-end horizontal position after a step.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn update(&mut self, world: &World) {
        let Some(curr) = world
            .cloths
            .first()
            .and_then(|c| c.positions.last())
            .map(|p| p.x)
        else {
            return;
        };
        self.crossings.record(curr, world.time());
    }

    /// Live swing period (twice the half-period between consecutive zero
    /// crossings), or `NaN` before two crossings occur.
    pub(crate) fn live_period(&self) -> f64 {
        2.0 * self.crossings.last_interval()
    }

    /// Bernoulli closed-form mode-1 period in seconds.
    pub(crate) fn bernoulli_period(&self) -> f64 {
        self.bernoulli_period
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_physics::cloth_scenes::ClothScene;

    /// `ZeroCrossingTracker` linearly interpolates sign-change times across
    /// positive-to-negative and negative-to-positive transitions and stays
    /// `NaN` until two crossings occur.
    #[test]
    fn zero_crossing_tracker_interpolates_intervals_across_sign_changes() {
        let mut z = ZeroCrossingTracker::new(1.0, 0.0);
        assert!(z.last_interval().is_nan());
        // No sign change yet.
        assert_eq!(z.record(0.5, 0.5), None);
        assert!(z.last_interval().is_nan());
        // Crosses zero at t = 0.5 + (0.5 / 1.5) * 0.6 = 0.7.
        assert_eq!(z.record(-1.0, 1.1), None);
        assert!(z.last_interval().is_nan());
        // Crosses zero at t = 1.1 + (-1.0 / -2.0) * 0.8 = 1.5 -> interval 0.8.
        let dt = z.record(1.0, 1.9).expect("second crossing closes interval");
        assert!((dt - 0.8).abs() < 1e-12, "dt={dt}");
        assert!((z.last_interval() - 0.8).abs() < 1e-12);
    }

    /// `intermediate_axis_index` selects the middle principal moment across
    /// all axis orderings.
    #[test]
    fn intermediate_axis_index_finds_middle_principal_moment() {
        assert_eq!(intermediate_axis_index([1.0, 2.0, 3.0]), 1);
        assert_eq!(intermediate_axis_index([3.0, 1.0, 2.0]), 2);
        assert_eq!(intermediate_axis_index([2.0, 3.0, 1.0]), 0);
        assert_eq!(intermediate_axis_index([3.01, 0.35, 3.33]), 0);
    }

    /// `ChainTracker` computes Bernoulli's 1.668368 s period immediately,
    /// returns `None` for worlds without a cloth or without gravity, and
    /// measures the live swing period once two zero crossings occur.
    #[test]
    fn chain_tracker_measures_live_and_bernoulli_periods() {
        assert!(ChainTracker::from_world(&World::new()).is_none());

        let mut world = ClothScene::HangingChain.build().expect("hanging chain");
        let mut tracker = ChainTracker::from_world(&world).expect("tracker builds");
        assert!(tracker.live_period().is_nan());
        assert!(
            (tracker.bernoulli_period() - 1.668_368).abs() < 1e-5,
            "bernoulli={}",
            tracker.bernoulli_period()
        );

        let dt = 1.0 / 60.0;
        for _ in 0..120 {
            world.step(dt).expect("step");
            tracker.update(&world);
        }
        let live = tracker.live_period();
        assert!(live.is_finite(), "expected finite live period after 2 s");
        assert!(
            (live - tracker.bernoulli_period()).abs() / tracker.bernoulli_period() < 0.005,
            "live={live} vs bernoulli={}",
            tracker.bernoulli_period()
        );
    }
}
