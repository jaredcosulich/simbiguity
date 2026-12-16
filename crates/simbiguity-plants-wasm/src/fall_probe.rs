//! Single-drop trajectory probe solver and light/heavy leaf plate presets for
//! the Botanical Garden 2D trajectory panel.

use std::vec::Vec;

use simbiguity_math::float::abs;
use simbiguity_math::Vec3;
use simbiguity_plants::{FallingPlate, FallingRegime, Samara, SpeciesKind};

/// Which specimen is dropped in the single-drop trajectory panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeKind {
    /// Light, thin dry leaf that flutters side to side (`I* < I*_c`).
    LightLeaf = 0,
    /// Thick, heavy leaf plate that tumbles end over end (`I* > I*_c`).
    HeavyLeaf = 1,
    /// Autorotating maple samara spinning down at ~1.0 m/s.
    Samara = 2,
    /// Both light fluttering and heavy tumbling leaves dropped together.
    Compare = 3,
}

impl ProbeKind {
    /// Decodes a numeric WASM probe kind (`0..=3`).
    pub const fn from_code(code: u32) -> Option<ProbeKind> {
        match code {
            0 => Some(ProbeKind::LightLeaf),
            1 => Some(ProbeKind::HeavyLeaf),
            2 => Some(ProbeKind::Samara),
            3 => Some(ProbeKind::Compare),
            _ => None,
        }
    }

    /// Stable lowercase slug for UI readouts.
    pub const fn slug(self) -> &'static str {
        match self {
            ProbeKind::LightLeaf => "light-leaf",
            ProbeKind::HeavyLeaf => "heavy-leaf",
            ProbeKind::Samara => "samara",
            ProbeKind::Compare => "compare",
        }
    }
}

/// Summary metrics produced by a single-drop trajectory computation.
pub(crate) struct ProbeSummary {
    pub regime_slug: &'static str,
    pub i_star: f64,
    pub descent_m_s: f64,
    pub drift_m: f64,
    pub revolutions: f64,
    pub compare_regime_slug: &'static str,
    pub compare_i_star: f64,
    pub compare_revolutions: f64,
}

impl Default for ProbeSummary {
    fn default() -> Self {
        Self {
            regime_slug: "flutter",
            i_star: 0.14,
            descent_m_s: 0.9,
            drift_m: 0.0,
            revolutions: 0.0,
            compare_regime_slug: "tumble",
            compare_i_star: 1.5,
            compare_revolutions: 0.0,
        }
    }
}

pub(crate) fn make_light_flutter_plate(seed: u64) -> FallingPlate {
    let mut p = FallingPlate::custom(
        0.088,
        0.000_075,
        0.075,
        480.0,
        Vec3::new(0.0, 6.0, 0.0),
        seed,
    )
    .unwrap_or_else(|_| FallingPlate::leaf(SpeciesKind::Birch, seed));
    p.set_color([0.96, 0.74, 0.14]);
    p
}

pub(crate) fn make_heavy_tumble_plate(seed: u64) -> FallingPlate {
    let mut p = FallingPlate::custom(
        0.070,
        0.000_320,
        0.055,
        760.0,
        Vec3::new(0.0, 6.0, 0.0),
        seed,
    )
    .unwrap_or_else(|_| FallingPlate::leaf(SpeciesKind::Oak, seed));
    p.set_color([0.78, 0.18, 0.08]);
    p
}

fn regime_slug(r: FallingRegime) -> &'static str {
    match r {
        FallingRegime::Flutter => "flutter",
        FallingRegime::Tumble => "tumble",
    }
}

fn trace_plate(
    plate: &mut FallingPlate,
    wind: Vec3,
    dt: f64,
    max_steps: usize,
    series_id: f32,
    out: &mut Vec<f32>,
) -> (f64, f64, f64) {
    let mut elapsed = 0.0;
    let p0 = plate.position();
    out.extend_from_slice(&[
        p0.x as f32,
        p0.y as f32,
        plate.angle_rad() as f32,
        series_id,
    ]);
    for step_i in 0..max_steps {
        plate.step(dt, |_| wind);
        elapsed += dt;
        if (step_i & 1) == 0 || plate.is_landed() {
            let pos = plate.position();
            out.extend_from_slice(&[
                pos.x as f32,
                pos.y as f32,
                plate.angle_rad() as f32,
                series_id,
            ]);
        }
        if plate.is_landed() {
            break;
        }
    }
    let drift = plate.position().x - p0.x;
    let revs = plate.net_rotation_rad() / core::f64::consts::TAU;
    (elapsed, drift, revs)
}

/// Drops one specimen (or light-vs-heavy pair) from 4 m height, writing
/// `[x, y, angle_rad, series_id]` samples into `trajectory` and returning
/// summary telemetry.
pub(crate) fn compute_probe(
    kind: ProbeKind,
    wind_speed_m_s: f64,
    trajectory: &mut Vec<f32>,
) -> ProbeSummary {
    trajectory.clear();
    let drop_h = 4.0;
    let wind = Vec3::new(wind_speed_m_s * 0.45, 0.0, 0.0);
    let dt = 0.025;
    let max_steps = 800usize;

    match kind {
        ProbeKind::LightLeaf => {
            let mut p = make_light_flutter_plate(101);
            p.set_position(Vec3::new(0.0, drop_h, 0.0));
            p.set_heading(0.0);
            p.set_angle(0.45);
            let (elapsed, drift, revs) = trace_plate(&mut p, wind, dt, max_steps, 0.0, trajectory);
            ProbeSummary {
                i_star: p.dimensionless_inertia(),
                regime_slug: regime_slug(p.regime()),
                descent_m_s: if elapsed > 1e-6 {
                    drop_h / elapsed
                } else {
                    0.0
                },
                drift_m: drift,
                revolutions: revs,
                compare_i_star: 0.0,
                compare_regime_slug: "",
                compare_revolutions: 0.0,
            }
        }
        ProbeKind::HeavyLeaf => {
            let mut p = make_heavy_tumble_plate(202);
            p.set_position(Vec3::new(0.0, drop_h, 0.0));
            p.set_heading(0.0);
            p.set_angle(0.55);
            let (elapsed, drift, revs) = trace_plate(&mut p, wind, dt, max_steps, 0.0, trajectory);
            ProbeSummary {
                i_star: p.dimensionless_inertia(),
                regime_slug: regime_slug(p.regime()),
                descent_m_s: if elapsed > 1e-6 {
                    drop_h / elapsed
                } else {
                    0.0
                },
                drift_m: drift,
                revolutions: revs,
                compare_i_star: 0.0,
                compare_regime_slug: "",
                compare_revolutions: 0.0,
            }
        }
        ProbeKind::Samara => {
            let mut s = Samara::maple();
            s.set_position(Vec3::new(0.0, drop_h, 0.0));
            trajectory.extend_from_slice(&[0.0, drop_h as f32, 0.0, 2.0]);
            for step_i in 0..max_steps {
                s.step(dt, |_| wind);
                if (step_i & 1) == 0 || s.is_landed() {
                    let pos = s.position();
                    trajectory.extend_from_slice(&[
                        pos.x as f32,
                        pos.y as f32,
                        s.azimuth_rad() as f32,
                        2.0,
                    ]);
                }
                if s.is_landed() {
                    break;
                }
            }
            ProbeSummary {
                i_star: 0.0,
                regime_slug: "autorotate",
                descent_m_s: s.descent_speed(),
                drift_m: s.position().x,
                revolutions: abs(s.azimuth_rad()) / core::f64::consts::TAU,
                compare_i_star: 0.0,
                compare_regime_slug: "",
                compare_revolutions: 0.0,
            }
        }
        ProbeKind::Compare => {
            let mut light = make_light_flutter_plate(101);
            light.set_position(Vec3::new(0.0, drop_h, 0.0));
            light.set_heading(0.0);
            light.set_angle(0.45);
            let (e_l, d_l, r_l) = trace_plate(&mut light, wind, dt, max_steps, 0.0, trajectory);

            let mut heavy = make_heavy_tumble_plate(202);
            heavy.set_position(Vec3::new(0.0, drop_h, 0.0));
            heavy.set_heading(0.0);
            heavy.set_angle(0.55);
            let (_, _, r_h) = trace_plate(&mut heavy, wind, dt, max_steps, 1.0, trajectory);

            ProbeSummary {
                i_star: light.dimensionless_inertia(),
                regime_slug: regime_slug(light.regime()),
                descent_m_s: if e_l > 1e-6 { drop_h / e_l } else { 0.0 },
                drift_m: d_l,
                revolutions: r_l,
                compare_i_star: heavy.dimensionless_inertia(),
                compare_regime_slug: regime_slug(heavy.regime()),
                compare_revolutions: r_h,
            }
        }
    }
}
