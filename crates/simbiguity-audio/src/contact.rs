//! How a contact drives the modes: struck, rolling and scraping.
//!
//! ## Struck: Hertz contact sets the brightness
//!
//! When a steel ball hits an oak table they touch for a fraction of a
//! millisecond. Hertz worked out in 1882 how two curved elastic bodies
//! squash into each other: the force grows as the dent `δ` to the power
//! 3/2, `F = (4/3)·E*·√R·δ^(3/2)`, where `R` is the radius of the ball and
//! `E*` combines the two materials' stiffness,
//!
//! `1/E* = (1 − ν₁²)/E₁ + (1 − ν₂²)/E₂`.
//!
//! Solving the bounce gives the deepest dent and the contact time:
//!
//! `δₘₐₓ = (15·m·v² / (16·E*·√R))^(2/5)`,  `τ = 2.94·δₘₐₓ / v`.
//!
//! The softer of the two wins: steel on felt has an `E*` some fifty
//! thousand times smaller than steel on oak, and touches for about eighty
//! times longer.
//!
//! The contact time decides which modes ring. A force pulse that lasts `τ`
//! carries frequencies up to about `1/τ` and almost nothing above, so a
//! short, hard hit excites the high modes too (a bright *tink*) and a long,
//! soft one only the low ones (a dull *tunk*). [`contact_spectrum`] is that
//! filter for a half-sine pulse, which Hertz's force curve closely follows.
//!
//! ## Rolling and scraping: the surface's bumps
//!
//! A surface is never flat: under a microscope even sanded oak is hills
//! and valleys a few micrometres high. Drag a point across it at speed `v`
//! and it is pushed up and down as fast as the bumps pass, `v` divided by
//! their spacing. So the faster it moves the higher and louder the
//! noise, and the rougher the surface the louder again. That noise pushes on the
//! object's modes, which colour it: this is the *scraping* model of
//! van den Doel, Kry and Pai (*FoleyAutomatic*, SIGGRAPH 2001).
//!
//! A rolling ball is the same idea with one difference: it touches the
//! surface over a small patch, not a point, so it rides over bumps narrower
//! than the patch and feels only their average. Rolling is a smoother,
//! lower rumble than scraping, and a ball on soft felt, whose patch is
//! wide, hears almost nothing.
//!
//! Everything here takes plain numbers: the physics engine reports a
//! contact's impulse, speed, mass and radius, and the program passes them
//! on. Noise comes from an explicitly seeded [`Rng`], so the same contact
//! sounds identical every replay.

use alloc::vec::Vec;
use simbiguity_core::rng::Rng;
use simbiguity_math::float::{cos, powf, sqrt};

use crate::error::{positive, within, AudioError};
use crate::modal::{drive, ring, Mode, Solid};
use simbiguity_materials::derived::{
    effective_modulus as materials_effective_modulus, hertz_contact_time, hertz_max_indentation,
    hertz_peak_force,
};

const PI: f64 = core::f64::consts::PI;

/// Standard gravity, m/s².
pub const GRAVITY: f64 = 9.81;

/// The strike impulse, in N·s, that [`strike`] maps to mode amplitudes of
/// 1: a 100 g object dropped about half a metre.
pub const REFERENCE_IMPULSE: f64 = 0.3;

/// The surface speed, in m/s, of bumps that [`slide`] maps to a drive
/// of 1, for a [`Slide::roughness`] of [`REFERENCE_ROUGHNESS`].
pub const REFERENCE_SPEED: f64 = 1.0;

/// The roughness, in metres RMS, of a sanded, unfinished wooden surface.
pub const REFERENCE_ROUGHNESS: f64 = 10.0e-6;

/// The spacing, in metres, of the random surface profile a sliding
/// contact feels: 20 µm, about the grain of fine sandpaper.
pub const PROFILE_SPACING: f64 = 20.0e-6;

/// The combined contact stiffness `E*` of two solids, Pa:
/// `1/E* = (1 − ν₁²)/E₁ + (1 − ν₂²)/E₂`. The softer one dominates.
pub fn effective_modulus(a: &Solid, b: &Solid) -> Result<f64, AudioError> {
    let a = a.checked()?;
    let b = b.checked()?;
    materials_effective_modulus(
        a.youngs_modulus,
        a.poisson_ratio,
        b.youngs_modulus,
        b.poisson_ratio,
    )
    .map_err(|_| AudioError::InvalidParameter("elastic constant"))
}

/// A curved body striking another: what the physics engine knows at the
/// moment of impact.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Collision {
    /// Effective mass `m₁m₂/(m₁+m₂)`, kg. For something dropped on a floor
    /// or a heavy table, just the falling object's mass.
    pub mass: f64,
    /// Radius of curvature `R` where they touch, m: the ball's radius, or
    /// the rounded edge or corner of a key or coin (a millimetre or so).
    pub radius: f64,
    /// Speed of approach along the contact normal, m/s.
    pub speed: f64,
    /// What the striking body is made of.
    pub striker: Solid,
    /// What it hits.
    pub struck: Solid,
}

impl Collision {
    /// The deepest dent, m: `δₘₐₓ = (15·m·v²/(16·E*·√R))^(2/5)`.
    pub fn max_indentation(&self) -> Result<f64, AudioError> {
        let m = positive(self.mass, "mass")?;
        let r = positive(self.radius, "contact radius")?;
        let v = positive(self.speed, "impact speed")?;
        let e = effective_modulus(&self.striker, &self.struck)?;
        hertz_max_indentation(m, r, v, e).map_err(|_| AudioError::InvalidParameter("collision"))
    }

    /// How long they touch, s: `τ = 2.94·δₘₐₓ/v` (Hertz).
    pub fn contact_time(&self) -> Result<f64, AudioError> {
        let m = positive(self.mass, "mass")?;
        let r = positive(self.radius, "contact radius")?;
        let v = positive(self.speed, "impact speed")?;
        let e = effective_modulus(&self.striker, &self.struck)?;
        hertz_contact_time(m, r, v, e).map_err(|_| AudioError::InvalidParameter("collision"))
    }

    /// The peak force, N: `(4/3)·E*·√R·δₘₐₓ^(3/2)`.
    pub fn peak_force(&self) -> Result<f64, AudioError> {
        let m = positive(self.mass, "mass")?;
        let r = positive(self.radius, "contact radius")?;
        let v = positive(self.speed, "impact speed")?;
        let e = effective_modulus(&self.striker, &self.struck)?;
        hertz_peak_force(m, r, v, e).map_err(|_| AudioError::InvalidParameter("collision"))
    }
}

/// How strongly a half-sine force pulse lasting `contact_time` s pushes at
/// `frequency` Hz, relative to its push at 0 Hz:
///
/// `|cos(π·f·τ) / (1 − (2·f·τ)²)|`.
///
/// It is 1 for slow frequencies, π/4 at `f = 1/(2τ)`, first falls to zero
/// at `f = 3/(2τ)` and stays small above. A short contact passes high
/// modes; a long one filters them out.
pub fn contact_spectrum(frequency: f64, contact_time: f64) -> f64 {
    let x = 2.0 * frequency * contact_time;
    let denom = 1.0 - x * x;
    if denom.abs() < 1e-9 {
        return PI / 4.0;
    }
    (cos(PI * frequency * contact_time) / denom).abs()
}

/// One strike, as the physics engine reports it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// The impulse `∫F dt`, N·s: the change in momentum, about
    /// `m·v·(1 + e)` for restitution `e`.
    pub impulse: f64,
    /// How long the contact lasted, s, e.g. from [`Collision::contact_time`].
    pub contact_time: f64,
}

/// The sound, `seconds` long at `sample_rate`, of `hit` exciting `modes`:
/// mode `k` starts with amplitude
/// `gainₖ · contact_spectrum(fₖ, τ) · impulse / REFERENCE_IMPULSE`.
///
/// Call it once for each body that rings (the key and the floor it lands
/// on) and add the results.
pub fn strike(
    modes: &[Mode],
    hit: &Hit,
    seconds: f64,
    sample_rate: f64,
) -> Result<Vec<f32>, AudioError> {
    let j = positive(hit.impulse, "impulse")?;
    let tau = positive(hit.contact_time, "contact time")?;
    let amps: Vec<f64> = modes
        .iter()
        .map(|m| m.gain * contact_spectrum(m.frequency, tau) * j / REFERENCE_IMPULSE)
        .collect();
    ring(modes, &amps, seconds, sample_rate)
}

/// The width, m, of the patch where a ball of `mass` kg and `radius` m
/// rests on a flat surface: `2a`, with Hertz's `a = (3·F·R/(4·E*))^(1/3)`
/// for the load `F = m·g`. A 30 g steel ball on oak touches across about
/// a tenth of a millimetre; on felt, across several millimetres.
pub fn rolling_contact_width(
    mass: f64,
    radius: f64,
    ball: &Solid,
    surface: &Solid,
) -> Result<f64, AudioError> {
    let m = positive(mass, "mass")?;
    let r = positive(radius, "ball radius")?;
    let e = effective_modulus(ball, surface)?;
    Ok(2.0 * powf(3.0 * m * GRAVITY * r / (4.0 * e), 1.0 / 3.0))
}

/// Something sliding or rolling across a surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slide {
    /// Speed across the surface, m/s.
    pub speed: f64,
    /// RMS height of the surface's bumps, m. Glass is well under a
    /// micrometre, planed wood a few, sanded wood about 10
    /// ([`REFERENCE_ROUGHNESS`]), slate and brick tens.
    pub roughness: f64,
    /// Width of the contact patch, m. Zero for a sharp scraping point (a
    /// key's edge, a book's corner); [`rolling_contact_width`] for a ball.
    pub contact_width: f64,
    /// Seed for the surface's random profile. The same seed is the same
    /// surface, so replays sound identical.
    pub seed: u64,
}

/// The up-and-down speed, one value per sample, that `slide` feels for
/// `seconds` at `sample_rate`, scaled so a point scraping sanded wood
/// ([`REFERENCE_ROUGHNESS`]) at [`REFERENCE_SPEED`] gives about 1.
///
/// The surface is a random height every [`PROFILE_SPACING`], gently
/// smoothed, scaled to `roughness` RMS. The contact sees the average height
/// over its width (a point sees one value; a wide ball sees a long average
/// and so far smaller bumps), and the drive is how fast that height
/// changes as the contact moves.
pub fn surface_drive(
    slide: &Slide,
    seconds: f64,
    sample_rate: f64,
) -> Result<Vec<f64>, AudioError> {
    let v = within(slide.speed, 0.0, 100.0, "slide speed")?;
    let secs = positive(seconds, "duration")?;
    let sr = positive(sample_rate, "sample rate")?;
    let speeds = alloc::vec![v; (secs * sr) as usize];
    surface_drive_along(&speeds, slide, sr)
}

/// Like [`surface_drive`], but the speed changes every sample: `speeds[i]`
/// is the speed during sample `i` (`slide.speed` is ignored). For a book
/// slowing to a stop, or a ball rolling back and forth in a box.
pub fn surface_drive_along(
    speeds: &[f64],
    slide: &Slide,
    sample_rate: f64,
) -> Result<Vec<f64>, AudioError> {
    let rough = within(slide.roughness, 0.0, 1.0e-2, "roughness")?;
    let width = within(slide.contact_width, 0.0, 1.0, "contact width")?;
    let sr = positive(sample_rate, "sample rate")?;
    let travel = total_travel(speeds, sr)?;
    // Enough profile for the whole travel plus one contact width.
    let window = 1 + (width / PROFILE_SPACING) as usize;
    let cells = (travel / PROFILE_SPACING) as usize + window + 2;
    let heights = random_profile(slide.seed, cells, rough);
    let seen = contact_average(&heights, window);
    let scale = REFERENCE_SPEED * REFERENCE_ROUGHNESS / PROFILE_SPACING;
    let mut out = Vec::with_capacity(speeds.len());
    let mut x = 0.0;
    let mut prev = profile_height(&seen, 0.0);
    for &v in speeds {
        x += v / sr;
        let here = profile_height(&seen, x);
        out.push((here - prev) * sr / scale);
        prev = here;
    }
    Ok(out)
}

/// How far, m, a contact moving at `speeds[i]` during sample `i` travels
/// in total, refusing any speed outside `0..=100` m/s.
fn total_travel(speeds: &[f64], sample_rate: f64) -> Result<f64, AudioError> {
    let mut travel = 0.0;
    for &v in speeds {
        travel += within(v, 0.0, 100.0, "slide speed")? / sample_rate;
    }
    Ok(travel)
}

/// `cells` random surface heights, one every [`PROFILE_SPACING`], with RMS
/// `roughness`, from `seed`. A one-pole smoothing (`h ← k·h + noise`,
/// `k = 0.5`) gives neighbouring bumps some correlation, like real
/// surfaces; multiplying by `√(1−k²)` keeps the RMS at `roughness`.
fn random_profile(seed: u64, cells: usize, roughness: f64) -> Vec<f64> {
    let mut rng = Rng::new(seed);
    let k = 0.5;
    let norm = sqrt(1.0 - k * k);
    let mut h = 0.0;
    (0..cells)
        .map(|_| {
            h = k * h + rng.normal();
            h * norm * roughness
        })
        .collect()
}

/// What a contact `window` cells wide feels: the running mean of every
/// `window` neighbouring `heights`. A point (`window = 1`) feels every bump;
/// a wide ball rides over them and feels a much smaller average.
fn contact_average(heights: &[f64], window: usize) -> Vec<f64> {
    if window == 0 || heights.len() < window {
        return Vec::new();
    }
    let mut seen = Vec::with_capacity(heights.len() - window + 1);
    let mut sum: f64 = heights[..window].iter().sum();
    seen.push(sum / window as f64);
    for i in window..heights.len() {
        sum += heights[i] - heights[i - window];
        seen.push(sum / window as f64);
    }
    seen
}

/// The height of profile `seen` at distance `x` m, interpolated linearly
/// between cells; past the end of the profile it is 0.
fn profile_height(seen: &[f64], x: f64) -> f64 {
    let pos = x / PROFILE_SPACING;
    let i = pos as usize;
    let t = pos - i as f64;
    let a = seen.get(i).copied().unwrap_or(0.0);
    let b = seen.get(i + 1).copied().unwrap_or(a);
    a + (b - a) * t
}

/// The sound, `seconds` long at `sample_rate`, of `slide` across a body
/// whose modes (at the contact point) are `modes`: the surface drive
/// passed through the modes' resonators (see [`crate::modal::drive`]).
pub fn slide(
    modes: &[Mode],
    slide: &Slide,
    seconds: f64,
    sample_rate: f64,
) -> Result<Vec<f32>, AudioError> {
    let input = surface_drive(slide, seconds, sample_rate)?;
    drive(modes, &input, seconds, sample_rate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modal::{audible_samples, modes, Shape};

    const SR: f64 = 44_100.0;

    fn solid(id: &str) -> Solid {
        Solid::from_catalog(id).unwrap()
    }

    fn oak_table() -> Vec<Mode> {
        let shape = Shape::Plate {
            width: 1.2,
            depth: 0.8,
            thickness: 0.03,
        };
        modes(&shape, &solid("oak"), [0.37, 0.41], 24).unwrap()
    }

    fn rms_db(s: &[f32]) -> f64 {
        let mean = s.iter().map(|&x| f64::from(x) * f64::from(x)).sum::<f64>() / s.len() as f64;
        10.0 * mean.log10()
    }

    fn ball_on(surface: &str, speed: f64) -> Collision {
        Collision {
            mass: 0.033,
            radius: 0.01,
            speed,
            striker: solid("steel"),
            struck: solid(surface),
        }
    }

    /// Two identical solids share the squeeze equally:
    /// `E* = E/(2(1 − ν²))`. For steel (E = 200 GPa, ν = 0.3) that is
    /// 200/(2 × 0.91) = 109.9 GPa.
    #[test]
    fn effective_modulus_of_two_equal_solids() {
        let s = Solid {
            density: 7850.0,
            youngs_modulus: 200.0e9,
            poisson_ratio: 0.3,
            loss_factor: 0.0002,
        };
        let e = effective_modulus(&s, &s).unwrap();
        assert!((e - 109.89e9).abs() < 0.01e9, "{e}");
    }

    /// Steel on rubber is as soft as the rubber alone: the stiff body barely
    /// dents, so the soft one sets `E*`.
    #[test]
    fn the_softer_solid_sets_the_contact_stiffness() {
        let rubber = solid("rubber");
        let e = effective_modulus(&solid("steel"), &rubber).unwrap();
        let rubber_alone = rubber.youngs_modulus / (1.0 - rubber.poisson_ratio.powi(2));
        assert!((e / rubber_alone - 1.0).abs() < 0.001);
    }

    /// At the deepest dent all the ball's kinetic energy `½mv²` is stored
    /// in the squeezed contact, `(8/15)·E*·√R·δ^(5/2)`: checking that
    /// balance by hand confirms the indentation formula.
    #[test]
    fn deepest_dent_stores_all_the_kinetic_energy() {
        let c = ball_on("oak", 1.2);
        let d = c.max_indentation().unwrap();
        let e = effective_modulus(&c.striker, &c.struck).unwrap();
        let stored = 8.0 / 15.0 * e * sqrt(c.radius) * powf(d, 2.5);
        let kinetic = 0.5 * c.mass * c.speed * c.speed;
        assert!((stored / kinetic - 1.0).abs() < 1e-9);
        assert!((c.contact_time().unwrap() - 2.94 * d / 1.2).abs() < 1e-15);
        let f = c.peak_force().unwrap();
        assert!((f - 4.0 / 3.0 * e * sqrt(c.radius) * powf(d, 1.5)).abs() < 1e-9 * f);
    }

    /// A steel ball touches soft wool pile for far longer than hard oak
    /// (about 84 times here), which is why it lands with a thud on a rug and
    /// a click on a table. The target is at least 3 times.
    #[test]
    fn harder_contact_is_shorter() {
        let on_oak = ball_on("oak", 1.0).contact_time().unwrap();
        let on_felt = ball_on("wool-carpet", 1.0).contact_time().unwrap();
        assert!(on_felt / on_oak >= 3.0, "ratio {}", on_felt / on_oak);
    }

    /// A collision needs a mass, a curvature and a closing speed; zero for
    /// any of them is refused rather than giving an infinite contact time.
    #[test]
    fn collision_refuses_zero_speed_or_mass() {
        assert!(ball_on("oak", 0.0).contact_time().is_err());
        let mut c = ball_on("oak", 1.0);
        c.mass = 0.0;
        assert!(c.max_indentation().is_err());
    }

    /// A half-sine pulse of length τ passes slow frequencies whole (1 at
    /// 0 Hz), is π/4 at `1/(2τ)` (the formula's removable 0/0, handled
    /// exactly) and first goes silent at `3/(2τ)`.
    #[test]
    fn contact_spectrum_of_a_half_sine_pulse() {
        let tau = 1.0e-3;
        assert_eq!(contact_spectrum(0.0, tau), 1.0);
        assert!((contact_spectrum(500.0, tau) - PI / 4.0).abs() < 1e-12);
        assert!(contact_spectrum(1500.0, tau) < 1e-12);
        assert!(contact_spectrum(5000.0, tau) < 0.05);
    }

    /// Doubling the impulse doubles every mode's amplitude: the strike is
    /// linear, so a harder drop is the same sound, louder.
    #[test]
    fn strike_is_linear_in_the_impulse() {
        let table = oak_table();
        let soft = Hit {
            impulse: 0.1,
            contact_time: 2.0e-4,
        };
        let hard = Hit {
            impulse: 0.2,
            ..soft
        };
        let a = strike(&table, &soft, 0.05, SR).unwrap();
        let b = strike(&table, &hard, 0.05, SR).unwrap();
        for (x, y) in a.iter().zip(&b).skip(1).step_by(97) {
            assert!((2.0 * x - y).abs() <= 1e-6 * y.abs().max(1e-6), "{x} {y}");
        }
        assert!(strike(
            &table,
            &Hit {
                impulse: 0.0,
                ..soft
            },
            0.05,
            SR
        )
        .is_err());
    }

    /// A 30 g steel ball resting on oak touches across about a tenth of a
    /// millimetre; on wool pile its patch is far wider, so it rides over
    /// the small bumps that make rolling noisy.
    #[test]
    fn a_ball_rests_on_a_wider_patch_of_soft_surface() {
        let steel = solid("steel");
        let on_oak = rolling_contact_width(0.033, 0.01, &steel, &solid("oak")).unwrap();
        let on_rug = rolling_contact_width(0.033, 0.01, &steel, &solid("wool-carpet")).unwrap();
        assert!(on_oak > 2.0e-5 && on_oak < 3.0e-4, "{on_oak}");
        assert!(on_rug > 20.0 * on_oak);
    }

    /// A ball rolling at 0.5 m/s across oak rumbles at least 6 dB louder
    /// than at 0.1 m/s: five times faster over the same bumps pushes the
    /// table five times harder.
    #[test]
    fn faster_rolling_is_louder() {
        let table = oak_table();
        let width = rolling_contact_width(0.033, 0.01, &solid("steel"), &solid("oak")).unwrap();
        let roll = |speed| Slide {
            speed,
            roughness: REFERENCE_ROUGHNESS,
            contact_width: width,
            seed: 7,
        };
        let slow = slide(&table, &roll(0.1), 0.5, SR).unwrap();
        let fast = slide(&table, &roll(0.5), 0.5, SR).unwrap();
        let gain = rms_db(&fast) - rms_db(&slow);
        assert!(gain >= 6.0, "{gain} dB");
    }

    /// The same contact with the same seed gives the very same samples, bit
    /// for bit, so a replay or an undo sounds identical; a different seed is
    /// a different stretch of surface.
    #[test]
    fn sound_buffers_replay_bit_identical() {
        let table = oak_table();
        let scrape = |seed| Slide {
            speed: 0.4,
            roughness: REFERENCE_ROUGHNESS,
            contact_width: 0.0,
            seed,
        };
        let a = slide(&table, &scrape(3), 0.2, SR).unwrap();
        let b = slide(&table, &scrape(3), 0.2, SR).unwrap();
        let differing = a
            .iter()
            .zip(&b)
            .filter(|(x, y)| x.to_bits() != y.to_bits())
            .count();
        assert_eq!(differing, 0);
        let hit = Hit {
            impulse: 0.1,
            contact_time: 1.0e-4,
        };
        assert_eq!(
            strike(&table, &hit, 0.2, SR).unwrap(),
            strike(&table, &hit, 0.2, SR).unwrap()
        );
        assert_ne!(a, slide(&table, &scrape(4), 0.2, SR).unwrap());
    }

    /// Each mode stops at two T60s, so a struck oak table (whose modes die
    /// in tenths of a second) computes under a third of the steps of running
    /// every mode for the whole 1.5 s buffer.
    #[test]
    fn audible_tail_cuts_resonator_steps() {
        let table = oak_table();
        let n = (1.5 * SR) as usize;
        let steps: usize = table.iter().map(|m| audible_samples(m, SR).min(n)).sum();
        assert!(
            steps * 3 < table.len() * n,
            "{steps} of {}",
            table.len() * n
        );
    }

    /// Real-time budget check (`contact_sound_synthesis_cost`): synthesizing a
    /// modal impact on the oak table stays at or below 0.2 ms per impact
    /// natively (p99 across individual strikes, run serially under
    /// `realtime_budget`).
    #[test]
    #[ignore = "realtime_budget"]
    fn contact_sound_synthesis_cost() {
        let table = oak_table();
        let tau = ball_on("oak", 1.0).contact_time().unwrap();
        let hit = Hit {
            impulse: 0.1,
            contact_time: tau,
        };
        // Warm up instruction caches and allocator before timing.
        for _ in 0..8 {
            core::hint::black_box(strike(&table, &hit, 1.5, SR).unwrap().len());
        }

        let strikes = 300usize;
        let mut strike_ms = Vec::with_capacity(strikes);
        for _ in 0..strikes {
            let t0 = std::time::Instant::now();
            let samples = strike(&table, &hit, 1.5, SR).unwrap();
            core::hint::black_box(samples.len());
            strike_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        strike_ms.sort_by(f64::total_cmp);
        let p99_ms = strike_ms[(strike_ms.len() * 99) / 100];
        assert!(
            p99_ms <= 0.2,
            "contact_sound_synthesis_cost p99 {p99_ms:.4} ms exceeded 0.2 ms budget"
        );
    }

    /// Distance travelled is the sum of speed × sample time: 44 100 samples
    /// at 2 m/s is 2 m. A negative speed is refused.
    #[test]
    fn total_travel_sums_speed_times_time() {
        let speeds = alloc::vec![2.0; 44_100];
        assert!((total_travel(&speeds, SR).unwrap() - 2.0).abs() < 1e-9);
        assert!(total_travel(&[-1.0], SR).is_err());
        assert_eq!(total_travel(&[], SR).unwrap(), 0.0);
    }

    /// The random surface has the RMS roughness asked for (within a few
    /// percent over 20 000 bumps), and the same seed is the same surface.
    #[test]
    fn random_profile_has_the_requested_roughness() {
        let h = random_profile(9, 20_000, 1.0e-5);
        let rms = sqrt(h.iter().map(|x| x * x).sum::<f64>() / h.len() as f64);
        assert!((rms / 1.0e-5 - 1.0).abs() < 0.05, "{rms}");
        assert_eq!(h, random_profile(9, 20_000, 1.0e-5));
    }

    /// A point contact (window 1) feels every bump as it is; a 3-wide one
    /// feels the mean of each three neighbours: (1+2+3)/3 = 2,
    /// (2+3+10)/3 = 5.
    #[test]
    fn contact_average_is_a_running_mean() {
        let h = [1.0, 2.0, 3.0, 10.0];
        assert_eq!(contact_average(&h, 1), h);
        assert_eq!(contact_average(&h, 3), [2.0, 5.0]);
        assert!(contact_average(&h, 5).is_empty());
    }

    /// Halfway between two profile cells the height is halfway between
    /// their values; past the end of the profile it is flat zero.
    #[test]
    fn profile_height_interpolates_between_cells() {
        let seen = [0.0, 4.0, 8.0];
        assert_eq!(profile_height(&seen, 0.5 * PROFILE_SPACING), 2.0);
        assert_eq!(profile_height(&seen, 2.0 * PROFILE_SPACING), 8.0);
        assert_eq!(profile_height(&seen, 10.0 * PROFILE_SPACING), 0.0);
    }

    fn point_scrape(speed: f64) -> Slide {
        Slide {
            speed,
            roughness: REFERENCE_ROUGHNESS,
            contact_width: 0.0,
            seed: 5,
        }
    }

    fn rms(x: &[f64]) -> f64 {
        sqrt(x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64)
    }

    /// A point scraping sanded wood at 1 m/s is the reference drive: one
    /// value per sample (0.1 s is 4410 of them) of size about 1. Standing
    /// still, nothing moves, so the drive is exactly zero.
    #[test]
    fn surface_drive_is_about_one_at_the_reference_scrape() {
        let d = surface_drive(&point_scrape(REFERENCE_SPEED), 0.1, SR).unwrap();
        assert_eq!(d.len(), 4410);
        let size = rms(&d);
        assert!(size > 0.3 && size < 3.0, "{size}");
        let still = surface_drive(&point_scrape(0.0), 0.1, SR).unwrap();
        assert!(still.iter().all(|&x| x == 0.0));
        assert!(surface_drive(&point_scrape(-1.0), 0.1, SR).is_err());
    }

    /// With a speed for every sample, the drive is as long as the speeds;
    /// a contact a millimetre wide feels far smaller bumps than a point on
    /// the same surface, because it averages fifty cells at once.
    #[test]
    fn surface_drive_along_is_smoothed_by_a_wide_contact() {
        let speeds = alloc::vec![0.5; 2000];
        let point = surface_drive_along(&speeds, &point_scrape(0.0), SR).unwrap();
        assert_eq!(point.len(), 2000);
        let wide = Slide {
            contact_width: 1.0e-3,
            ..point_scrape(0.0)
        };
        let ball = surface_drive_along(&speeds, &wide, SR).unwrap();
        assert!(
            rms(&ball) < 0.3 * rms(&point),
            "{} vs {}",
            rms(&ball),
            rms(&point)
        );
        assert!(surface_drive_along(&[0.5, -0.5], &wide, SR).is_err());
    }
}
