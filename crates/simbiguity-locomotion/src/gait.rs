//! Froude-number gait selection, duty factors, target phase offsets, and stride
//! frequency scaling for legged locomotion.

use core::f64::consts::TAU;

use simbiguity_math::float::{clamp_f64, sqrt};

use crate::allometry::LimbArrangement;

/// Legged locomotion gait pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Gait {
    /// Inverted-pendulum walk (duty factor > 0.5; lateral sequence in quadrupeds).
    Walk,
    /// Bipedal spring-mass run (duty factor < 0.5 with aerial flight phases).
    Run,
    /// Symmetrical quadruped trot: diagonal pairs (FL+HR, FR+HL) move in phase.
    Trot,
    /// Symmetrical quadruped pace: lateral pairs (FL+HL, FR+HR) move in phase.
    Pace,
    /// Asymmetrical three-beat quadruped canter with one diagonal pair.
    Canter,
    /// Asymmetrical four-beat transverse gallop with a gathered suspension phase.
    Gallop,
}

/// Selects the bipedal gait with hysteresis around the Fr = 0.50 walk/run boundary.
fn select_biped_gait(fr: f64, current: Gait) -> Gait {
    match current {
        Gait::Walk => {
            if fr >= 0.50 {
                Gait::Run
            } else {
                Gait::Walk
            }
        }
        _ => {
            if fr < 0.46 {
                Gait::Walk
            } else {
                Gait::Run
            }
        }
    }
}

/// Selects the quadrupedal gait with hysteresis across walk, trot/pace, canter, and gallop.
fn select_quadruped_gait(fr: f64, current: Gait, prefers_pace: bool) -> Gait {
    let mid_gait = if prefers_pace { Gait::Pace } else { Gait::Trot };
    match current {
        Gait::Walk => {
            if fr >= 2.80 {
                Gait::Gallop
            } else if fr >= 1.80 {
                Gait::Canter
            } else if fr >= 0.50 {
                mid_gait
            } else {
                Gait::Walk
            }
        }
        Gait::Trot | Gait::Pace => {
            if fr >= 2.80 {
                Gait::Gallop
            } else if fr >= 1.80 {
                Gait::Canter
            } else if fr < 0.46 {
                Gait::Walk
            } else {
                mid_gait
            }
        }
        Gait::Canter => {
            if fr >= 2.80 {
                Gait::Gallop
            } else if fr < 0.46 {
                Gait::Walk
            } else if fr < 1.65 {
                mid_gait
            } else {
                Gait::Canter
            }
        }
        Gait::Gallop => {
            if fr < 0.46 {
                Gait::Walk
            } else if fr < 1.65 {
                mid_gait
            } else if fr < 2.60 {
                Gait::Canter
            } else {
                Gait::Gallop
            }
        }
        Gait::Run => {
            if fr < 0.50 {
                Gait::Walk
            } else if fr < 1.80 {
                mid_gait
            } else if fr < 2.80 {
                Gait::Canter
            } else {
                Gait::Gallop
            }
        }
    }
}

impl Gait {
    /// Returns `true` if `self` is physically valid for `arrangement`.
    pub const fn is_valid_for(self, arrangement: LimbArrangement) -> bool {
        match arrangement {
            LimbArrangement::Biped => matches!(self, Gait::Walk | Gait::Run),
            LimbArrangement::Quadruped => {
                matches!(
                    self,
                    Gait::Walk | Gait::Trot | Gait::Pace | Gait::Canter | Gait::Gallop
                )
            }
        }
    }

    /// Returns `true` for bouncing spring-mass gaits (everything except [`Gait::Walk`]).
    pub const fn is_running(self) -> bool {
        !matches!(self, Gait::Walk)
    }

    /// Selects the natural gait from the dimensionless Froude number
    /// $\mathrm{Fr} = v^2 / (g L)$ (Alexander 1989), with mild hysteresis around
    /// each boundary so speed fluctuations near a threshold do not chatter.
    pub fn select_by_froude(
        arrangement: LimbArrangement,
        froude: f64,
        current: Gait,
        prefers_pace: bool,
    ) -> Gait {
        let fr = if froude.is_finite() && froude > 0.0 {
            froude
        } else {
            0.0
        };
        match arrangement {
            LimbArrangement::Biped => select_biped_gait(fr, current),
            LimbArrangement::Quadruped => select_quadruped_gait(fr, current, prefers_pace),
        }
    }

    /// Target relative phase offsets in stride cycles `[0, 1)` for up to 4 legs.
    ///
    /// - Biped order: `[Left, Right, _, _]`
    /// - Quadruped order: `[FrontLeft, FrontRight, HindLeft, HindRight]`
    pub const fn target_phase_offsets(self, arrangement: LimbArrangement) -> [f64; 4] {
        match arrangement {
            LimbArrangement::Biped => [0.0, 0.5, 0.0, 0.0],
            LimbArrangement::Quadruped => match self {
                // Lateral-sequence walk: HL (0.00) -> FL (0.25) -> HR (0.50) -> FR (0.75)
                Gait::Walk => [0.25, 0.75, 0.0, 0.50],
                // Diagonal pairs: FL+HR (0.00) and FR+HL (0.50)
                Gait::Trot | Gait::Run => [0.0, 0.50, 0.50, 0.0],
                // Lateral pairs: FL+HL (0.00) and FR+HR (0.50)
                Gait::Pace => [0.0, 0.50, 0.0, 0.50],
                // Three-beat asymmetric canter: HL (0.00) -> HR+FL (0.34) -> FR (0.66)
                Gait::Canter => [0.34, 0.66, 0.0, 0.34],
                // Transverse four-beat gallop: HL (0.00) -> HR (0.17) -> FL (0.45) -> FR (0.63)
                Gait::Gallop => [0.45, 0.63, 0.0, 0.17],
            },
        }
    }

    /// Duty factor $\beta$ (fraction of each stride cycle a foot spends on the
    /// ground) as a function of Froude number.
    ///
    /// Walking strictly obeys $\beta > 0.5$; running, trotting, pacing,
    /// cantering and galloping strictly obey $\beta < 0.5$.
    pub fn duty_factor(self, froude: f64) -> f64 {
        let fr = if froude.is_finite() && froude > 0.0 {
            froude
        } else {
            0.0
        };
        match self {
            Gait::Walk => clamp_f64(0.70 - 0.24 * (fr / 0.50).min(1.0), 0.56, 0.72),
            Gait::Run => clamp_f64(0.44 - 0.06 * (fr - 0.50).max(0.0), 0.26, 0.44),
            Gait::Trot | Gait::Pace => clamp_f64(0.46 - 0.06 * (fr - 0.50).max(0.0), 0.30, 0.46),
            Gait::Canter => clamp_f64(0.36 - 0.03 * (fr - 1.80).max(0.0), 0.26, 0.36),
            Gait::Gallop => clamp_f64(0.30 - 0.015 * (fr - 2.80).max(0.0), 0.20, 0.30),
        }
    }

    /// Computes a realistic stride frequency in Hz from speed, leg length and
    /// gravity (Alexander & Jayes 1983; Heglund & Taylor 1988).
    pub fn stride_frequency_hz(self, speed_m_s: f64, leg_length_m: f64, gravity: f64) -> f64 {
        if !speed_m_s.is_finite()
            || speed_m_s <= 1e-4
            || !leg_length_m.is_finite()
            || leg_length_m <= 0.0
            || !gravity.is_finite()
            || gravity <= 0.0
        {
            return 0.0;
        }
        let fr = (speed_m_s * speed_m_s) / (gravity * leg_length_m);
        let natural_hz = sqrt(gravity / leg_length_m) / TAU;
        // Dimensionless stride frequency scales gently with Fr^0.35 and shifts
        // upward slightly across running gaits.
        let base_mult = match self {
            Gait::Walk => 1.35 + 1.10 * sqrt(fr.min(1.0)),
            Gait::Run => 1.70 + 0.85 * sqrt(fr.min(6.0)),
            Gait::Trot | Gait::Pace => 1.80 + 0.80 * sqrt(fr.min(6.0)),
            Gait::Canter => 2.10 + 0.55 * sqrt(fr.min(8.0)),
            Gait::Gallop => 2.35 + 0.45 * sqrt(fr.min(12.0)),
        };
        clamp_f64(natural_hz * base_mult, 0.35, 6.5)
    }
}

#[cfg(test)]
mod tests {
    use super::{select_biped_gait, select_quadruped_gait, Gait};
    use crate::allometry::LimbArrangement;

    /// Verifies bipedal Froude hysteresis prevents chatter between Walk and Run near Fr = 0.50.
    #[test]
    fn select_biped_gait_applies_walk_run_hysteresis() {
        assert_eq!(select_biped_gait(0.49, Gait::Walk), Gait::Walk);
        assert_eq!(select_biped_gait(0.50, Gait::Walk), Gait::Run);
        assert_eq!(select_biped_gait(0.48, Gait::Run), Gait::Run);
        assert_eq!(select_biped_gait(0.45, Gait::Run), Gait::Walk);
    }

    /// Verifies quadrupedal Froude selection respects hysteresis and the pace preference flag.
    #[test]
    fn select_quadruped_gait_respects_hysteresis_and_pace() {
        assert_eq!(select_quadruped_gait(0.55, Gait::Walk, false), Gait::Trot);
        assert_eq!(select_quadruped_gait(0.55, Gait::Walk, true), Gait::Pace);
        assert_eq!(
            select_quadruped_gait(1.70, Gait::Canter, false),
            Gait::Canter
        );
        assert_eq!(select_quadruped_gait(1.60, Gait::Canter, false), Gait::Trot);
        assert_eq!(select_quadruped_gait(2.85, Gait::Trot, false), Gait::Gallop);
        assert_eq!(
            select_quadruped_gait(2.65, Gait::Gallop, false),
            Gait::Gallop
        );
        assert_eq!(
            select_quadruped_gait(2.50, Gait::Gallop, false),
            Gait::Canter
        );
        assert_eq!(select_quadruped_gait(0.40, Gait::Gallop, false), Gait::Walk);
    }

    /// Verifies non-finite or negative Froude numbers clamp safely to Walk.
    #[test]
    fn select_by_froude_sanitizes_non_finite_and_negative_inputs() {
        assert_eq!(
            Gait::select_by_froude(LimbArrangement::Biped, f64::NAN, Gait::Run, false),
            Gait::Walk
        );
        assert_eq!(
            Gait::select_by_froude(LimbArrangement::Quadruped, -1.0, Gait::Gallop, false),
            Gait::Walk
        );
    }
}
