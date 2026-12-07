//! Why a flame flickers, and how it bends in a draught.
//!
//! A flame is a column of hot, light gas rising through cold, heavy air.
//! That column is unstable: a ring of swirling air forms at the flame's
//! base, rolls up its sides and pinches the top off, over and over. The
//! rate is set by buoyancy and size alone, so it is predictable: for a pool
//! or wick flame of base diameter `D`, Cetegen and Ahmed (1993) found the
//! puffing frequency
//!
//! ```text
//! f ≈ 1.5 / √D        (f in Hz, D in metres)
//! ```
//!
//! over flames from a few millimetres to tens of metres. A candle flame
//! about 2 cm across gives about 10 Hz, which is what high-speed cameras
//! show; a log fire 30 cm across puffs at under 3 Hz.
//!
//! A draught pushes the rising gas sideways. The gas rises at roughly the
//! buoyant speed `w = √(g·H·ΔT/T)` for a flame `H` tall whose gas is `ΔT`
//! hotter than the air, and drifts with the wind `u`, so the flame leans
//! by `θ = atan(u / w)`. A draught is never smooth: its gusts (about 15 %
//! of its speed, a typical indoor turbulence intensity) shake the flame and
//! make the flicker deeper — the flame **gutters**. Too strong a draught
//! blows it out.
//!
//! [`Flicker`] turns those rules into a brightness, a lean and a tip
//! position each step. Its only randomness is the gusts, drawn from a seeded
//! [`Rng`], so the same seed and the same air give the same flicker.

use core::f64::consts::TAU;

use simbiguity_core::Rng;
use simbiguity_math::float::{atan, cos, exp, sin, sqrt};

/// Standard gravity, m/s².
pub const GRAVITY: f64 = 9.806_65;

/// Room temperature used for buoyancy, K (20 °C).
pub const ROOM_KELVIN: f64 = 293.15;

/// Coefficient in the puffing law `f = C / √D` (Hz·m^½), from Cetegen and
/// Ahmed's fit across pool fires and burner flames.
pub const PUFFING_COEFFICIENT: f64 = 1.5;

/// How deep the flicker is in still air, as a fraction of the mean
/// brightness. An assumption: a candle in a quiet room looks steady, so the
/// oscillation is a few percent at most.
pub const STILL_AIR_DEPTH: f64 = 0.02;

/// How much deeper the flicker gets as the draught nears the blow-out
/// speed: depth = `STILL_AIR_DEPTH + DRAUGHT_DEPTH · u / u_blow-out`.
/// An assumption chosen so a flame on the edge of going out swings by
/// about half its brightness.
pub const DRAUGHT_DEPTH: f64 = 0.5;

/// Gusts as a share of the draught's speed (turbulence intensity). Indoor
/// draughts through doors and windows run at 10–20 %.
pub const TURBULENCE_INTENSITY: f64 = 0.15;

/// Gusts in still air, m/s: the slow convection of any room.
pub const STILL_AIR_GUST: f64 = 0.005;

/// How long a gust lasts, s (the gust's correlation time).
pub const GUST_TIME: f64 = 0.3;

/// The puffing frequency, Hz, of a flame whose base is `diameter` metres
/// across: `1.5 / √D`. A 2.25 cm candle flame gives 10 Hz.
pub fn puffing_frequency(diameter: f64) -> f64 {
    PUFFING_COEFFICIENT / sqrt(diameter)
}

/// How fast a flame's hot gas rises, m/s: `√(g·H·(T − T_room)/T)` for a
/// flame `height` metres tall at `kelvin`. A 4 cm candle flame at 1900 K
/// rises at about 0.58 m/s.
pub fn buoyant_speed(height: f64, kelvin: f64) -> f64 {
    if kelvin <= ROOM_KELVIN {
        return 0.0;
    }
    sqrt(GRAVITY * height * (kelvin - ROOM_KELVIN) / kelvin)
}

/// The angle, radians from upright, a flame leans in a steady draught of
/// `air_speed` m/s when its gas rises at `rise_speed`: `atan(u / w)`.
/// A positive speed leans it toward positive x.
pub fn lean_angle(air_speed: f64, rise_speed: f64) -> f64 {
    if rise_speed <= 0.0 {
        return 0.0;
    }
    atan(air_speed / rise_speed)
}

/// What the flame looks like this step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Brightness relative to the steady flame (1 = average).
    pub brightness: f64,
    /// Lean from upright, radians; positive leans toward +x (downwind).
    pub lean: f64,
    /// The tip of the flame relative to the wick, metres: `[sideways, up]`.
    pub tip: [f64; 2],
    /// The air the flame actually felt, gusts included, m/s.
    pub felt_air: f64,
}

/// The flicker and lean of one flame: an oscillator at the puffing
/// frequency, a gusty draught and a flame that follows it with a lag.
#[derive(Debug, Clone, PartialEq)]
pub struct Flicker {
    rng: Rng,
    phase: f64,
    gust: f64,
    lean: f64,
}

impl Flicker {
    /// A steady, upright flame whose gusts are drawn from `seed`.
    pub fn new(seed: u64) -> Flicker {
        Flicker {
            rng: Rng::new(seed),
            phase: 0.0,
            gust: 0.0,
            lean: 0.0,
        }
    }

    /// The current lean, radians.
    pub fn lean(&self) -> f64 {
        self.lean
    }

    /// Moves the flicker on by `dt` seconds for a flame of the given shape
    /// in air moving at `air_speed` m/s (signed; already reduced by any glass
    /// chimney), and returns how it looks.
    ///
    /// - The oscillation advances by `2π·f·dt`. If the step is too long to
    ///   see it (more than half a period, the Nyquist limit) the brightness
    ///   is its average, 1, rather than a misleading slow beat.
    /// - Gusts follow an Ornstein–Uhlenbeck process: they fade over
    ///   [`GUST_TIME`] and are renewed by seeded normal draws, sized by the
    ///   draught.
    /// - The lean relaxes toward `atan(u/w)` over the time the gas takes to
    ///   rise through the flame, `H / w`, exactly for any step.
    pub fn step(&mut self, dt: f64, air_speed: f64, shape: Shape) -> Look {
        let felt = air_speed + self.gust_step(dt, air_speed);
        self.follow_lean(dt, felt, shape);
        let f = shape.frequency;
        self.phase = (self.phase + TAU * f * dt) % TAU;
        let depth = flicker_depth(f, dt, felt, shape.blow_out_speed);
        let wave = sin(self.phase);
        let brightness = (1.0 + depth * wave).max(0.0);
        let length = shape.height * (1.0 + 0.5 * depth * wave);
        Look {
            brightness,
            lean: self.lean,
            tip: [length * sin(self.lean), length * cos(self.lean)],
            felt_air: felt,
        }
    }

    /// Moves the gust on by `dt` (an Ornstein–Uhlenbeck step: the old gust
    /// fades by `e^(−dt/τ)` and a seeded normal draw tops it up so its
    /// spread stays at the draught's turbulence) and returns it, m/s.
    fn gust_step(&mut self, dt: f64, air_speed: f64) -> f64 {
        let sigma = gust_spread(air_speed);
        let keep = exp(-dt / GUST_TIME);
        let fresh = sigma * sqrt(1.0 - keep * keep);
        self.gust = self.gust * keep + fresh * self.rng.normal();
        self.gust
    }

    /// Lets the lean relax toward `atan(felt / w)` over the time the gas
    /// takes to rise through the flame, exactly for any step.
    fn follow_lean(&mut self, dt: f64, felt: f64, shape: Shape) {
        let rise = buoyant_speed(shape.height, shape.kelvin);
        let target = lean_angle(felt, rise);
        let lag = if rise > 0.0 { shape.height / rise } else { 0.0 };
        let follow = if lag > 0.0 { 1.0 - exp(-dt / lag) } else { 1.0 };
        self.lean += (target - self.lean) * follow;
    }
}

/// The typical size of the gusts in a draught of `air_speed` m/s: the
/// turbulence intensity times its speed, plus a room's slow convection.
/// A 0.5 m/s doorway draught gusts by about 0.08 m/s.
pub fn gust_spread(air_speed: f64) -> f64 {
    TURBULENCE_INTENSITY * air_speed.abs() + STILL_AIR_GUST
}

/// How deep the flicker is, as a share of the mean brightness, for a flame
/// puffing at `frequency` Hz seen in steps of `dt` seconds, feeling `felt`
/// m/s of air against a blow-out speed of `blow_out_speed`.
///
/// If a step is longer than half a flicker period (the Nyquist limit) the
/// flicker cannot be seen, so the depth is 0 rather than a false slow beat.
/// Otherwise it grows from [`STILL_AIR_DEPTH`] in still air by
/// [`DRAUGHT_DEPTH`] as the draught nears the blow-out speed.
pub fn flicker_depth(frequency: f64, dt: f64, felt: f64, blow_out_speed: f64) -> f64 {
    if frequency * dt > 0.5 {
        return 0.0;
    }
    let ratio = (felt.abs() / blow_out_speed).min(1.0);
    STILL_AIR_DEPTH + DRAUGHT_DEPTH * ratio
}

/// The few numbers about a flame that the flicker needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    /// Puffing frequency, Hz.
    pub frequency: f64,
    /// Visible flame height, m.
    pub height: f64,
    /// Flame temperature, K.
    pub kelvin: f64,
    /// Air speed, m/s, that blows the flame out.
    pub blow_out_speed: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    const CANDLE: Shape = Shape {
        frequency: 10.0,
        height: 0.04,
        kelvin: 1900.0,
        blow_out_speed: 2.0,
    };

    /// Cetegen and Ahmed's law f = 1.5/√D: a 2.25 cm candle flame puffs at
    /// 10 Hz, a 1 m pool fire at 1.5 Hz.
    #[test]
    fn puffing_frequency_follows_one_over_root_diameter() {
        assert!(close(puffing_frequency(0.0225), 10.0, 1e-9));
        assert!(close(puffing_frequency(1.0), 1.5, 1e-12));
        assert!(close(puffing_frequency(0.09), 5.0, 1e-9));
    }

    /// A 4 cm flame at 1900 K rises at √(9.81 × 0.04 × 1606.85/1900) ≈
    /// 0.58 m/s; gas no hotter than the room does not rise at all.
    #[test]
    fn buoyant_speed_of_a_candle_flame() {
        assert!(close(buoyant_speed(0.04, 1900.0), 0.576, 0.005));
        assert_eq!(buoyant_speed(0.04, ROOM_KELVIN), 0.0);
        assert_eq!(buoyant_speed(0.04, 250.0), 0.0);
    }

    /// atan(u/w): wind as fast as the rising gas leans the flame 45°, the
    /// other way for a negative wind; with no rise it stays upright.
    #[test]
    fn lean_angle_is_atan_of_wind_over_rise() {
        assert!(close(lean_angle(0.5, 0.5).to_degrees(), 45.0, 1e-9));
        assert!(close(lean_angle(-0.5, 0.5).to_degrees(), -45.0, 1e-9));
        assert_eq!(lean_angle(0.0, 0.5), 0.0);
        assert_eq!(lean_angle(1.0, 0.0), 0.0);
    }

    /// Gusts are 15 % of the draught plus a room's 5 mm/s: 0.08 m/s at a
    /// 0.5 m/s doorway, whichever way the air blows.
    #[test]
    fn gust_spread_scales_with_the_draught() {
        assert!(close(gust_spread(0.0), STILL_AIR_GUST, 1e-12));
        assert!(close(gust_spread(0.5), 0.08, 1e-12));
        assert_eq!(gust_spread(-0.5), gust_spread(0.5));
    }

    /// At 200 steps a second a 10 Hz flicker is visible: 2 % deep in still
    /// air, deeper in a draught, capped once the draught reaches the
    /// blow-out speed. At one step a second it is invisible, so 0.
    #[test]
    fn flicker_depth_grows_with_draught_and_respects_nyquist() {
        assert!(close(flicker_depth(10.0, 0.005, 0.0, 2.0), 0.02, 1e-12));
        assert!(close(flicker_depth(10.0, 0.005, 1.0, 2.0), 0.27, 1e-12));
        assert!(close(flicker_depth(10.0, 0.005, -5.0, 2.0), 0.52, 1e-12));
        assert_eq!(flicker_depth(10.0, 1.0, 1.0, 2.0), 0.0);
        assert!(flicker_depth(10.0, 0.05, 0.0, 2.0) > 0.0);
    }

    /// Stepped finely in still air the brightness crosses its average
    /// about 20 times a second: twice per cycle of a 10 Hz flicker.
    #[test]
    fn still_air_flicker_runs_at_the_puffing_frequency() {
        let mut f = Flicker::new(1);
        let mut above = false;
        let mut crossings = 0;
        for _ in 0..2000 {
            let look = f.step(0.005, 0.0, CANDLE);
            let now = look.brightness > 1.0;
            if now != above {
                crossings += 1;
            }
            above = now;
        }
        let hz = crossings as f64 / 2.0 / 10.0;
        assert!(close(hz, 10.0, 2.0), "{hz}");
    }

    /// In a steady 0.5 m/s draught the flame settles to lean downwind by
    /// roughly atan(0.5/0.58) ≈ 41°, gusts aside, its tip moving downwind.
    #[test]
    fn the_lean_settles_toward_the_steady_angle() {
        let mut f = Flicker::new(2);
        let mut look = f.step(0.005, 0.5, CANDLE);
        for _ in 0..400 {
            look = f.step(0.005, 0.5, CANDLE);
        }
        assert!(
            close(look.lean.to_degrees(), 41.0, 12.0),
            "{}",
            look.lean.to_degrees()
        );
        assert_eq!(f.lean(), look.lean);
        assert!(look.tip[0] > 0.0 && look.tip[1] > 0.0);
    }

    /// The same seed and the same air give exactly the same flicker; a
    /// different seed gives different gusts.
    #[test]
    fn flicker_is_seeded() {
        let run = |seed| {
            let mut f = Flicker::new(seed);
            (0..100)
                .map(|_| f.step(0.005, 0.5, CANDLE).felt_air.to_bits())
                .fold(0u64, |a, b| a.rotate_left(5) ^ b)
        };
        assert_eq!(run(9), run(9));
        assert_ne!(run(9), run(10));
    }
}
