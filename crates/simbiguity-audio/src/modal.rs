//! What a struck object sounds like: its *modes*.
//!
//! Tap a wine glass, a ruler on the edge of a desk or a wooden box, and it
//! rings at a handful of pitches at once. Each is a *mode*: a pattern of
//! vibration the object can hold on its own, with its own frequency. After
//! the tap every mode rings as a sine wave that dies away, so the sound is
//!
//! `p(t) = Σ aₖ · e^(−π·fₖ·η·t) · sin(2π·fₖ·t)`
//!
//! This is *modal synthesis*. Three things set the numbers:
//!
//! - **Frequencies** `fₖ` come from the shape and the material. For a thin
//!   bar bending (a key, a ruler, a xylophone bar) Euler–Bernoulli beam
//!   theory gives `fₖ = (βₖL)²/(2π·L²) · √(E·I/(ρ·A))`, where `βₖL` are fixed
//!   numbers (4.730, 7.853, … for a bar free at both ends). Stiffer
//!   material (larger `E`) and shorter, thicker bars ring higher. Flat panels
//!   follow Kirchhoff plate theory and thin rings (a cup's rim, a bell's
//!   lip) follow ring theory: see [`Shape`].
//! - **Decay** comes from the material's *loss factor* `η`: the amplitude
//!   falls as `e^(−π·f·η·t)`, so it has dropped 60 dB (to a thousandth)
//!   after `T60 = ln(1000)/(π·f·η) = 6.908/(π·f·η)`. Steel's tiny `η` lets a
//!   bar ring for seconds; oak's is fifty times larger and it knocks.
//! - **Amplitudes** `aₖ` depend on *where* it is struck. Each mode has a
//!   shape along the object; hitting a point where a mode does not move (a
//!   *node*) leaves that mode silent. Tap a ruler in its middle and the
//!   second mode, whose middle stays still, disappears.
//!
//! The model is linear: no rattles, buzzes or pitch glides, and real
//! objects are simplified to a bar, a plate or a ring. A game can skip the
//! formulas and hand in measured modes for a hero object as a list of
//! [`Mode`]s.
//!
//! Synthesis is a bank of two-pole resonators, one per mode, each computed
//! with plain additions and multiplications, so the same modes and hit give
//! bit-identical samples on every machine.

use alloc::vec::Vec;
use simbiguity_math::float::{cosh, exp, sin_cos, sinh, sqrt};

use crate::error::{positive, within, AudioError};

const PI: f64 = core::f64::consts::PI;
const TAU: f64 = core::f64::consts::TAU;

/// `ln(1000)`: the number of e-foldings in a 60 dB fall of amplitude.
const LN_1000: f64 = 6.907_755_278_982_137;

/// Modes above this frequency, in hertz, are dropped: nobody hears them.
pub const MAX_AUDIBLE_HZ: f64 = 20_000.0;

/// The material a struck object is made of, as the four numbers modal
/// synthesis needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Solid {
    /// Density ρ, kg/m³.
    pub density: f64,
    /// Young's modulus `E`, Pa.
    pub youngs_modulus: f64,
    /// Poisson's ratio `ν`, `0..0.5`.
    pub poisson_ratio: f64,
    /// Loss factor `η` (internal damping).
    pub loss_factor: f64,
}

impl Solid {
    /// The solid named `id` in the shared [`simbiguity_materials`] catalog,
    /// e.g. `Solid::from_catalog("oak")`. Fluids and cloth have no elastic
    /// data and are refused with [`AudioError::Material`].
    pub fn from_catalog(id: &str) -> Result<Solid, AudioError> {
        let m = simbiguity_materials::find(id)
            .map_err(|_| AudioError::Material("no material has that id"))?;
        let el = m.mechanics.elastic.ok_or(AudioError::Material(
            "no elastic data: fluids and cloth do not ring",
        ))?;
        Ok(Solid {
            density: m.mechanics.density.value,
            youngs_modulus: el.youngs_modulus.value,
            poisson_ratio: el.poisson_ratio.value,
            loss_factor: el.loss_factor.value,
        })
    }

    /// The same solid after checking every number is in its physical range.
    pub fn checked(&self) -> Result<Solid, AudioError> {
        positive(self.density, "density")?;
        positive(self.youngs_modulus, "Young's modulus")?;
        within(self.poisson_ratio, 0.0, 0.4999, "Poisson's ratio")?;
        positive(self.loss_factor, "loss factor")?;
        Ok(*self)
    }

    /// `√(E/ρ)`, m/s: how fast a push travels along a thin bar of it. Steel
    /// is about 5000 m/s, oak about 4200 m/s, rubber about 200 m/s.
    pub fn bar_wave_speed(&self) -> f64 {
        sqrt(self.youngs_modulus / self.density)
    }
}

/// The time, in seconds, for a mode at `frequency` Hz in a material with
/// loss factor `loss_factor` to fade by 60 dB: `T60 = 6.908/(π·f·η)`.
///
/// A 1 kHz mode in oak (η = 0.01) is gone in 0.22 s; in steel (η = 0.0002)
/// it rings for 11 s. Higher modes always die first.
pub fn t60(frequency: f64, loss_factor: f64) -> Result<f64, AudioError> {
    let f = positive(frequency, "frequency")?;
    let eta = positive(loss_factor, "loss factor")?;
    Ok(LN_1000 / (PI * f * eta))
}

/// One mode: a frequency that rings, how fast it dies away and how loudly
/// this strike excites it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mode {
    /// Frequency `f`, Hz.
    pub frequency: f64,
    /// Loss factor `η`: the amplitude decays as `e^(−π·f·η·t)`.
    pub loss_factor: f64,
    /// Relative amplitude, signed: the mode's shape at the strike point,
    /// `−1..=1`. Zero at a node.
    pub gain: f64,
}

impl Mode {
    /// Its 60 dB decay time, s (see [`t60`]).
    pub fn t60(&self) -> Result<f64, AudioError> {
        t60(self.frequency, self.loss_factor)
    }
}

/// How a bar is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ends {
    /// Free at both ends: a key or a ruler lying loose, a xylophone bar on
    /// its soft supports.
    Free,
    /// Clamped at one end, free at the other: a ruler held over the edge of
    /// a desk, a latch spring, a tuning-fork tine.
    Clamped,
}

/// The simplified shape of a struck object. Every length is in metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// A thin bar bending (Euler–Bernoulli): keys, rulers, latches, chopsticks.
    /// `thickness` is measured in the direction it bends.
    Bar {
        /// Length `L`.
        length: f64,
        /// Thickness `h` in the bending direction.
        thickness: f64,
        /// How it is held.
        ends: Ends,
    },
    /// A thin rectangular plate with simply supported edges (Kirchhoff): a
    /// table top, a box lid or floor, a slate tile. Strike point `[u, v]`
    /// is the fraction of the way across `width` and `depth`.
    Plate {
        /// Width `a`.
        width: f64,
        /// Depth `b`.
        depth: f64,
        /// Thickness `h`.
        thickness: f64,
    },
    /// A thin circular ring bending in its own plane: the rim of a cup, a
    /// bowl, a bell's lip or a tin can, the simplest stand-in for a shell.
    /// Wherever it is struck, it is struck at an antinode, so the strike
    /// point is ignored.
    Ring {
        /// Radius `R` to the middle of the wall.
        radius: f64,
        /// Wall thickness `h`.
        thickness: f64,
    },
}

/// `βL` for the first modes of a bar free at both ends: the roots of
/// `cos(βL)·cosh(βL) = 1`.
const FREE_FREE_BETA_L: [f64; 8] = [
    4.730_040_745,
    7.853_204_624,
    10.995_607_84,
    14.137_165_49,
    17.278_759_66,
    20.420_352_25,
    23.561_944_90,
    26.703_537_56,
];

/// `βL` for the first modes of a bar clamped at one end: the roots of
/// `cos(βL)·cosh(βL) = −1`.
const CLAMPED_FREE_BETA_L: [f64; 8] = [
    1.875_104_069,
    4.694_091_133,
    7.854_757_438,
    10.995_540_73,
    14.137_168_39,
    17.278_759_53,
    20.420_352_25,
    23.561_944_90,
];

/// The `βL` table for a bar held at `ends`.
fn bar_roots(ends: Ends) -> &'static [f64; 8] {
    match ends {
        Ends::Free => &FREE_FREE_BETA_L,
        Ends::Clamped => &CLAMPED_FREE_BETA_L,
    }
}

/// The shape of bar mode `βL` at fraction `s` of the length, scaled so the
/// free end moves by 1.
fn bar_mode_shape(beta_l: f64, ends: Ends, s: f64) -> f64 {
    let b = beta_l;
    let x = b * s;
    let (sx, cx) = sin_cos(x);
    let (sb, cb) = sin_cos(b);
    match ends {
        Ends::Free => {
            let sigma = (cosh(b) - cb) / (sinh(b) - sb);
            0.5 * (cosh(x) + cx - sigma * (sinh(x) + sx))
        }
        Ends::Clamped => {
            let sigma = (cosh(b) + cb) / (sinh(b) + sb);
            0.5 * (cosh(x) - cx - sigma * (sinh(x) - sx))
        }
    }
}

/// The modes of `shape` made of `solid`, struck at `strike` (fractions
/// `0..=1` along its length, or across its width and depth for a plate),
/// lowest first, at most `max_modes` of them and none above
/// [`MAX_AUDIBLE_HZ`].
///
/// A free 10 cm steel bar 6 mm thick rings first at 3113 Hz; struck at its
/// end it sounds every mode, struck at its middle only the symmetric ones.
pub fn modes(
    shape: &Shape,
    solid: &Solid,
    strike: [f64; 2],
    max_modes: usize,
) -> Result<Vec<Mode>, AudioError> {
    let solid = solid.checked()?;
    let u = within(strike[0], 0.0, 1.0, "strike position")?;
    let v = within(strike[1], 0.0, 1.0, "strike position")?;
    let mut out = match *shape {
        Shape::Bar {
            length,
            thickness,
            ends,
        } => bar_modes(length, thickness, ends, &solid, u)?,
        Shape::Plate {
            width,
            depth,
            thickness,
        } => plate_modes(width, depth, thickness, &solid, [u, v])?,
        Shape::Ring { radius, thickness } => ring_modes(radius, thickness, &solid)?,
    };
    out.retain(|m| m.frequency <= MAX_AUDIBLE_HZ);
    out.truncate(max_modes);
    Ok(out)
}

/// The first eight bending modes of a bar (Euler–Bernoulli), struck at
/// fraction `u` of its length:
/// `fₖ = (βₖL)²/(2π·L²) · c · h/√12`, with `c = √(E/ρ)`.
fn bar_modes(
    length: f64,
    thickness: f64,
    ends: Ends,
    solid: &Solid,
    u: f64,
) -> Result<Vec<Mode>, AudioError> {
    let l = positive(length, "bar length")?;
    let h = positive(thickness, "bar thickness")?;
    // √(I/A) for a rectangle bending across its thickness is h/√12.
    let radius_of_gyration = h / sqrt(12.0);
    let c = solid.bar_wave_speed();
    Ok(bar_roots(ends)
        .iter()
        .map(|&bl| Mode {
            frequency: bl * bl / (TAU * l * l) * c * radius_of_gyration,
            loss_factor: solid.loss_factor,
            gain: bar_mode_shape(bl, ends, u),
        })
        .collect())
}

/// The first 12 × 12 modes of a simply supported plate (Kirchhoff), lowest
/// first, struck at `[u, v]`:
/// `f_mn = (π/2)·√(D/(ρh)) · ((m/a)² + (n/b)²)`, with bending stiffness
/// `D = E·h³/(12(1−ν²))`, and gain `sin(mπu)·sin(nπv)`.
fn plate_modes(
    width: f64,
    depth: f64,
    thickness: f64,
    solid: &Solid,
    [u, v]: [f64; 2],
) -> Result<Vec<Mode>, AudioError> {
    let a = positive(width, "plate width")?;
    let b = positive(depth, "plate depth")?;
    let h = positive(thickness, "plate thickness")?;
    let nu = solid.poisson_ratio;
    let d = solid.youngs_modulus * h * h * h / (12.0 * (1.0 - nu * nu));
    let k = PI / 2.0 * sqrt(d / (solid.density * h));
    let n_max = 12;
    let mut out = Vec::with_capacity(n_max * n_max);
    for m in 1..=n_max {
        for n in 1..=n_max {
            let (mf, nf) = (m as f64, n as f64);
            out.push(Mode {
                frequency: k * ((mf / a) * (mf / a) + (nf / b) * (nf / b)),
                loss_factor: solid.loss_factor,
                gain: sin_cos(mf * PI * u).0 * sin_cos(nf * PI * v).0,
            });
        }
    }
    out.sort_by(|x, y| x.frequency.total_cmp(&y.frequency));
    Ok(out)
}

/// The in-plane bending modes `n = 2..=16` of a thin ring:
/// `fₙ = c·h/(2π·√12·R²) · n(n²−1)/√(n²+1)`, all at full gain.
fn ring_modes(radius: f64, thickness: f64, solid: &Solid) -> Result<Vec<Mode>, AudioError> {
    let r = positive(radius, "ring radius")?;
    let h = positive(thickness, "ring thickness")?;
    let k = solid.bar_wave_speed() * h / (sqrt(12.0) * r * r) / TAU;
    Ok((2..=16)
        .map(|n| {
            let nf = n as f64;
            Mode {
                frequency: k * nf * (nf * nf - 1.0) / sqrt(nf * nf + 1.0),
                loss_factor: solid.loss_factor,
                gain: 1.0,
            }
        })
        .collect())
}

/// One resonator per mode, ringing from rest.
struct Resonator {
    a1: f64,
    a2: f64,
    y1: f64,
    y2: f64,
}

impl Resonator {
    /// A resonator for `mode` at `sample_rate`: `y[n] = a1·y[n−1] − a2·y[n−2]`
    /// with `a1 = 2r·cos θ`, `a2 = r²`, `r = e^(−π·f·η/sr)`, `θ = 2π·f/sr`.
    fn new(mode: &Mode, sample_rate: f64) -> (Resonator, f64, f64) {
        let r = exp(-PI * mode.frequency * mode.loss_factor / sample_rate);
        let (s, c) = sin_cos(TAU * mode.frequency / sample_rate);
        (
            Resonator {
                a1: 2.0 * r * c,
                a2: r * r,
                y1: 0.0,
                y2: 0.0,
            },
            r,
            s,
        )
    }

    fn step(&mut self, input: f64) -> f64 {
        let y = self.a1 * self.y1 - self.a2 * self.y2 + input;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// `seconds` of `modes` ringing after an ideal tap that gives mode `k` the
/// starting amplitude `amplitudes[k]`, at `sample_rate`.
///
/// Mode `k` contributes `amplitudes[k] · e^(−π·f·η·t) · sin(2π·f·t)`; modes
/// at or above 45% of the sample rate are skipped because they cannot be
/// represented (they would alias to a wrong, lower pitch).
pub fn ring(
    modes: &[Mode],
    amplitudes: &[f64],
    seconds: f64,
    sample_rate: f64,
) -> Result<Vec<f32>, AudioError> {
    let sr = positive(sample_rate, "sample rate")?;
    let secs = positive(seconds, "duration")?;
    if amplitudes.len() != modes.len() {
        return Err(AudioError::InvalidParameter("one amplitude per mode"));
    }
    let n = (secs * sr) as usize;
    let mut acc = alloc::vec![0.0_f64; n];
    for (mode, &amp) in modes.iter().zip(amplitudes) {
        if aliases(mode, sr) || amp == 0.0 {
            continue;
        }
        let (mut res, r, s) = Resonator::new(mode, sr);
        // Sample 0 is sin(0) = 0; seeding y[1] = A·r·sin θ starts the
        // decaying sine A·rⁿ·sin(nθ) exactly.
        for (i, slot) in acc.iter_mut().enumerate().take(audible_samples(mode, sr)) {
            let kick = if i == 1 { amp * r * s } else { 0.0 };
            *slot += res.step(kick);
        }
    }
    Ok(to_f32(acc))
}

/// Whether `mode` is too high to represent at `sample_rate`: at or above
/// 45% of it, just under the Nyquist limit of half, it would alias to a
/// wrong, lower pitch.
fn aliases(mode: &Mode, sample_rate: f64) -> bool {
    mode.frequency >= 0.45 * sample_rate
}

/// How many samples `mode` needs before it is inaudible: two T60s, 120 dB
/// down, and never fewer than 2 (so the starting kick at sample 1 lands).
/// A mode that never decays (zero loss) rings for the whole buffer.
pub(crate) fn audible_samples(mode: &Mode, sample_rate: f64) -> usize {
    match mode.t60() {
        Ok(t) => ((2.0 * t * sample_rate) as usize).max(2),
        Err(_) => usize::MAX,
    }
}

/// The mixed `f64` accumulator as the `f32` samples the page plays.
fn to_f32(acc: Vec<f64>) -> Vec<f32> {
    acc.into_iter().map(|x| x as f32).collect()
}

/// `input` copied into a buffer of exactly `n` samples, zero-padded or cut.
fn zero_padded(input: &[f64], n: usize) -> Vec<f64> {
    let mut padded = alloc::vec![0.0; n];
    for (slot, &x) in padded.iter_mut().zip(input) {
        *slot = x;
    }
    padded
}

/// `seconds` of `modes` driven by an arbitrary `input` signal (one sample
/// per output sample; it is treated as zero once it runs out) at
/// `sample_rate`. Each mode is a resonator whose input is scaled by its
/// gain times `2·(1 − r)·sin θ`, so every mode's peak response to a steady
/// sine at its own frequency is roughly its gain, however high it is and
/// however long it rings. Used for rolling and scraping, where the surface
/// keeps pushing.
pub fn drive(
    modes: &[Mode],
    input: &[f64],
    seconds: f64,
    sample_rate: f64,
) -> Result<Vec<f32>, AudioError> {
    let secs = positive(seconds, "duration")?;
    let n = (secs * positive(sample_rate, "sample rate")?) as usize;
    drive_moving(
        modes,
        &zero_padded(input, n),
        |k, _| modes[k].gain,
        sample_rate,
    )
}

/// Like [`drive`], but the contact moves while it pushes, so each mode's
/// gain changes over time: `gain_at(k, i)` is mode `k`'s shape at the
/// contact point during sample `i`. The output is as long as `input`.
///
/// A ball rolling across a box floor drives the box's modes most strongly
/// near their antinodes and not at all over their nodes, so the colour of
/// the rumble follows the ball.
pub fn drive_moving(
    modes: &[Mode],
    input: &[f64],
    gain_at: impl Fn(usize, usize) -> f64,
    sample_rate: f64,
) -> Result<Vec<f32>, AudioError> {
    let sr = positive(sample_rate, "sample rate")?;
    let mut acc = alloc::vec![0.0_f64; input.len()];
    for (k, mode) in modes.iter().enumerate() {
        if aliases(mode, sr) {
            continue;
        }
        let (mut res, r, s) = Resonator::new(mode, sr);
        let scale = 2.0 * (1.0 - r) * s;
        for (i, (slot, &x)) in acc.iter_mut().zip(input).enumerate() {
            *slot += res.step(gain_at(k, i) * scale * x);
        }
    }
    Ok(to_f32(acc))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 44_100.0;

    /// Textbook structural steel: E = 200 GPa, ρ = 7850 kg/m³.
    fn steel() -> Solid {
        Solid {
            density: 7850.0,
            youngs_modulus: 200.0e9,
            poisson_ratio: 0.3,
            loss_factor: 0.0002,
        }
    }

    fn bar(length: f64, thickness: f64, ends: Ends) -> Shape {
        Shape::Bar {
            length,
            thickness,
            ends,
        }
    }

    /// A free steel bar 10 cm long and 6 mm thick rings first at
    /// `4.730²/(2π·0.1²) · √(200e9/7850) · 0.006/√12` = 356.1 × 5047.5 ×
    /// 0.001732 ≈ 3113 Hz: Euler–Bernoulli beam theory, worked by hand.
    #[test]
    fn steel_bar_first_free_mode() {
        let m = modes(&bar(0.1, 0.006, Ends::Free), &steel(), [0.0, 0.0], 8).unwrap();
        assert!(
            (m[0].frequency - 3113.0).abs() < 0.01 * 3113.0,
            "{}",
            m[0].frequency
        );
    }

    /// Oak's loss factor η = 0.01 lets a 1 kHz mode fall 60 dB in
    /// `6.908/(π·1000·0.01)` = 0.220 s: the knock of wood, not the ring of
    /// metal.
    #[test]
    fn oak_decay_time_from_loss_factor() {
        let t = t60(1000.0, 0.01).unwrap();
        assert!((t - 0.220).abs() < 0.002, "{t}");
    }

    /// A mode with no loss would ring forever, and a zero frequency is not a
    /// vibration: both are refused rather than dividing by zero.
    #[test]
    fn t60_refuses_zero_frequency_or_loss() {
        assert!(t60(0.0, 0.01).is_err());
        assert!(t60(1000.0, 0.0).is_err());
    }

    /// Steel in the shared catalog has elastic data and comes back as a
    /// [`Solid`]; water and an unknown id are refused, because a liquid
    /// cannot ring and a typo should not.
    #[test]
    fn solids_come_from_the_catalog() {
        let s = Solid::from_catalog("steel").unwrap();
        assert!(s.youngs_modulus > 1.0e11);
        assert!(Solid::from_catalog("water").is_err());
        assert!(Solid::from_catalog("unobtainium").is_err());
    }

    /// Poisson's ratio of 0.5 or more is impossible for a stable solid (and
    /// would make a plate's stiffness divide by zero), so `checked` refuses it.
    #[test]
    fn checked_refuses_impossible_poisson_ratio() {
        let mut s = steel();
        s.poisson_ratio = 0.5;
        assert!(s.checked().is_err());
        assert!(steel().checked().is_ok());
    }

    /// The speed of a push along a steel bar is `√(E/ρ)` = √(200e9/7850)
    /// ≈ 5048 m/s, about fifteen times the speed of sound in air.
    #[test]
    fn bar_wave_speed_of_steel() {
        assert!((steel().bar_wave_speed() - 5047.5).abs() < 1.0);
    }

    /// Tap a free ruler in its exact middle and the second mode (which
    /// twists about that point and so does not move there) is silent, while
    /// the first rings: strike position picks which modes you hear.
    #[test]
    fn striking_a_bar_at_its_middle_silences_the_second_mode() {
        let m = modes(&bar(0.3, 0.003, Ends::Free), &steel(), [0.5, 0.0], 8).unwrap();
        assert!(m[0].gain.abs() > 0.3);
        assert!(m[1].gain.abs() < 1e-6, "{}", m[1].gain);
    }

    /// Clamping one end makes a bar much floppier: its first mode drops by
    /// `(1.875/4.730)²` ≈ 0.157, which is why a ruler twanged over a desk
    /// edge buzzes low.
    #[test]
    fn clamping_one_end_lowers_the_first_mode() {
        let free = modes(&bar(0.3, 0.003, Ends::Free), &steel(), [1.0, 0.0], 1).unwrap();
        let held = modes(&bar(0.3, 0.003, Ends::Clamped), &steel(), [1.0, 0.0], 1).unwrap();
        let ratio = held[0].frequency / free[0].frequency;
        assert!((ratio - 0.15715).abs() < 1e-4, "{ratio}");
    }

    /// A square plate's modes come back lowest first, starting with the
    /// (1,1) mode `f = (π/2)·√(D/(ρh))·2/a²`; modes (1,2) and (2,1) share
    /// a pitch at 5/2 of it.
    #[test]
    fn square_plate_modes_are_sorted_from_the_lowest() {
        let s = steel();
        let shape = Shape::Plate {
            width: 0.4,
            depth: 0.4,
            thickness: 0.01,
        };
        let m = modes(&shape, &s, [0.3, 0.2], 24).unwrap();
        let d = s.youngs_modulus * 1.0e-6 / (12.0 * (1.0 - 0.09));
        let f11 = PI / 2.0 * sqrt(d / (s.density * 0.01)) * 2.0 / 0.16;
        assert!((m[0].frequency - f11).abs() < 1e-9 * f11);
        assert!((m[1].frequency / f11 - 2.5).abs() < 1e-9);
        assert!(m.windows(2).all(|w| w[0].frequency <= w[1].frequency));
    }

    /// A ring's in-plane modes follow `n(n²−1)/√(n²+1)`, so the second one
    /// sits `(3·8/√10)/(2·3/√5)` ≈ 2.828 times above the first: the
    /// clangy, inharmonic ring of a bell's lip.
    #[test]
    fn ring_modes_follow_ring_theory() {
        let shape = Shape::Ring {
            radius: 0.04,
            thickness: 0.003,
        };
        let m = modes(&shape, &steel(), [0.0, 0.0], 4).unwrap();
        assert!((m[1].frequency / m[0].frequency - 2.828_427).abs() < 1e-5);
        assert!(m.iter().all(|x| x.gain == 1.0));
    }

    /// `modes` never returns more than asked for, nor anything above
    /// 20 kHz that nobody could hear.
    #[test]
    fn modes_are_capped_by_count_and_hearing() {
        let few = modes(&bar(0.3, 0.003, Ends::Free), &steel(), [0.1, 0.0], 3).unwrap();
        assert_eq!(few.len(), 3);
        let tiny = modes(&bar(0.01, 0.003, Ends::Free), &steel(), [0.1, 0.0], 8).unwrap();
        assert!(tiny.iter().all(|m| m.frequency <= MAX_AUDIBLE_HZ));
        assert!(tiny.len() < 8);
    }

    /// A strike point is a fraction along the object, so 1.5 (off its end)
    /// or a negative length are refused instead of giving nonsense gains.
    #[test]
    fn modes_refuse_bad_strike_or_size() {
        assert!(modes(&bar(0.1, 0.006, Ends::Free), &steel(), [1.5, 0.0], 8).is_err());
        assert!(modes(&bar(-0.1, 0.006, Ends::Free), &steel(), [0.5, 0.0], 8).is_err());
    }

    /// One mode rung with amplitude 1 is exactly the decaying sine
    /// `e^(−π·f·η·t)·sin(2π·f·t)`: the resonator reproduces the formula in
    /// the module docs sample by sample.
    #[test]
    fn ring_reproduces_a_decaying_sine() {
        let mode = Mode {
            frequency: 440.0,
            loss_factor: 0.01,
            gain: 1.0,
        };
        let out = ring(&[mode], &[1.0], 0.1, SR).unwrap();
        for i in [1usize, 37, 500, 3000] {
            let t = i as f64 / SR;
            let want = exp(-PI * 440.0 * 0.01 * t) * sin_cos(TAU * 440.0 * t).0;
            assert!((f64::from(out[i]) - want).abs() < 1e-5, "sample {i}");
        }
    }

    /// Every mode needs its own amplitude; a mismatched list is refused.
    #[test]
    fn ring_needs_one_amplitude_per_mode() {
        let mode = Mode {
            frequency: 440.0,
            loss_factor: 0.01,
            gain: 1.0,
        };
        assert!(ring(&[mode], &[1.0, 2.0], 0.1, SR).is_err());
    }

    /// A 20 kHz mode cannot be drawn with 44.1k samples a second (it is
    /// above 45% of the rate), so it is skipped rather than aliasing to a
    /// false low pitch.
    #[test]
    fn modes_too_high_to_sample_are_skipped() {
        let high = Mode {
            frequency: 20_000.0,
            loss_factor: 0.01,
            gain: 1.0,
        };
        assert!(aliases(&high, SR));
        let out = ring(&[high], &[1.0], 0.01, SR).unwrap();
        assert!(out.iter().all(|&x| x == 0.0));
    }

    /// A mode is synthesized for two T60s (120 dB down) and then stopped;
    /// a 1 kHz oak mode needs 2 × 0.21988 s × 44100 ≈ 19 393 samples.
    #[test]
    fn audible_samples_is_two_decay_times() {
        let oak = Mode {
            frequency: 1000.0,
            loss_factor: 0.01,
            gain: 1.0,
        };
        let n = audible_samples(&oak, SR);
        assert!((n as f64 - 19_393.0).abs() < 2.0, "{n}");
        let lossless = Mode {
            loss_factor: 0.0,
            ..oak
        };
        assert_eq!(audible_samples(&lossless, SR), usize::MAX);
    }

    /// The input of `drive` is padded with silence (or cut) to exactly the
    /// requested length.
    #[test]
    fn zero_padded_pads_and_cuts() {
        assert_eq!(zero_padded(&[1.0, 2.0], 4), [1.0, 2.0, 0.0, 0.0]);
        assert_eq!(zero_padded(&[1.0, 2.0, 3.0], 2), [1.0, 2.0]);
        assert_eq!(to_f32(alloc::vec![0.5, -0.25]), [0.5_f32, -0.25]);
    }

    /// Pushing a mode with a steady sine at its own frequency builds it up
    /// to roughly its gain, whatever its pitch: that normalisation lets
    /// scraping noise colour the sound without the lowest modes swamping it.
    #[test]
    fn steady_drive_at_resonance_peaks_near_the_gain() {
        for f in [300.0, 3000.0] {
            let mode = Mode {
                frequency: f,
                loss_factor: 0.02,
                gain: 0.5,
            };
            let n = (0.5 * SR) as usize;
            let input: Vec<f64> = (0..n).map(|i| sin_cos(TAU * f * i as f64 / SR).0).collect();
            let out = drive(&[mode], &input, 0.5, SR).unwrap();
            let peak = out.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
            assert!((f64::from(peak) - 0.5).abs() < 0.1, "{f} Hz peak {peak}");
        }
    }

    /// When the contact sits on a node of every mode (gain 0 throughout),
    /// `drive_moving` is silent however hard the surface pushes.
    #[test]
    fn drive_moving_over_a_node_is_silent() {
        let mode = Mode {
            frequency: 500.0,
            loss_factor: 0.02,
            gain: 1.0,
        };
        let out = drive_moving(&[mode], &[1.0; 100], |_, _| 0.0, SR).unwrap();
        assert!(out.iter().all(|&x| x == 0.0));
    }
}
