//! Acceptance tests for equatorial grad-B azimuthal drift in Earth's magnetic
//! dipole field (`DipoleField`) under the symplectic Boris pusher
//! (`ChargedParticle::step_boris`).
//!
//! For an equatorially mirroring non-relativistic particle (pitch angle `90°`),
//! the drift is pure grad-B with exact guiding-centre drift period
//! `T_d = 2 * pi * q * B_0 * R_E^2 / (3 * L * W)` (Hamlin et al. 1961;
//! Schulz & Lanzerotti 1974, §1.4), westward (`d(lon)/dt < 0`) for positive
//! charges and eastward (`d(lon)/dt > 0`) for negative charges.

use std::f64::consts::{FRAC_PI_2, PI};

use simbiguity_aurora::{ChargedParticle, DipoleField, ELEMENTARY_CHARGE_C};

/// Proton rest mass in kilograms (CODATA 2018: `1.67262192369 × 10⁻²⁷ kg`).
const PROTON_MASS_KG: f64 = 1.672_621_923_69e-27;

/// Exact non-relativistic equatorial grad-B drift period (seconds) for a
/// singly-charged particle with kinetic energy `energy_kev` mirroring at
/// pitch angle `90°` on McIlwain shell `l_shell` in `dipole`:
/// `T_d = 2 * pi * q * B_0 * R_E^2 / (3 * L * W)`.
fn grad_b_drift_period_s(dipole: &DipoleField, l_shell: f64, energy_kev: f64) -> f64 {
    let energy_j = energy_kev * 1000.0 * ELEMENTARY_CHARGE_C;
    (2.0 * PI * ELEMENTARY_CHARGE_C * dipole.b0_t * dipole.radius_m * dipole.radius_m)
        / (3.0 * l_shell * energy_j)
}

/// Online Welford / Chan accumulator for ordinary least-squares slope
/// `cov(t, y) / var(t)`, avoiding catastrophic cancellation over ~10^6 steps
/// without heap allocations.
struct OnlineSlope {
    count: f64,
    mean_t: f64,
    mean_y: f64,
    m2_t: f64,
    c_t_y: f64,
}

impl OnlineSlope {
    /// Initializes the accumulator with the first sample `(t0, y0)`.
    fn new(t0: f64, y0: f64) -> Self {
        Self {
            count: 1.0,
            mean_t: t0,
            mean_y: y0,
            m2_t: 0.0,
            c_t_y: 0.0,
        }
    }

    /// Incorporates a new sample `(t, y)` into the running covariance and variance.
    fn push(&mut self, t: f64, y: f64) {
        self.count += 1.0;
        let dt = t - self.mean_t;
        self.mean_t += dt / self.count;
        let dy = y - self.mean_y;
        self.mean_y += dy / self.count;
        self.m2_t += dt * (t - self.mean_t);
        self.c_t_y += dt * (y - self.mean_y);
    }

    /// Returns the ordinary least-squares slope `dy / dt`.
    fn slope(&self) -> f64 {
        self.c_t_y / self.m2_t
    }
}

/// Wraps the raw azimuthal difference `curr_rad - prev_rad` into `(-pi, pi]`
/// so successive `atan2(y, x)` longitudes accumulate continuously across `±pi`.
fn unwrap_angle_delta(prev_rad: f64, curr_rad: f64) -> f64 {
    let mut dlon = curr_rad - prev_rad;
    if dlon > PI {
        dlon -= 2.0 * PI;
    } else if dlon < -PI {
        dlon += 2.0 * PI;
    }
    dlon
}

/// Launches an equatorially mirroring (`pitch = 90°`) proton-mass particle on
/// `l_shell` at longitude `0` with kinetic energy `energy_kev` and signed
/// elementary charge `charge_sign * e`.
fn equatorial_proton_mass_particle(
    dipole: &DipoleField,
    l_shell: f64,
    energy_kev: f64,
    charge_sign: f64,
) -> ChargedParticle {
    let energy_j = energy_kev * 1000.0 * ELEMENTARY_CHARGE_C;
    let speed_m_s = (2.0 * energy_j / PROTON_MASS_KG).sqrt();
    let charge_over_mass = charge_sign * (ELEMENTARY_CHARGE_C / PROTON_MASS_KG);

    ChargedParticle::custom_at_equator(
        dipole,
        l_shell,
        0.0,
        speed_m_s,
        FRAC_PI_2,
        charge_over_mass,
        PROTON_MASS_KG,
    )
    .expect("valid equatorial particle")
}

/// Steps an equatorially mirroring proton-mass particle through `revolutions`
/// complete azimuthal drift revolutions around `dipole` at fixed step
/// `dt = T_g / steps_per_gyro`, fits the ordinary least-squares slope of
/// unwrapped longitude `atan2(y, x)` against time across every step, and
/// returns `(period_s, slope_rad_s)` where `period_s = 2 * pi / |slope_rad_s|`
/// and the sign of `slope_rad_s` gives the drift sense (negative = westward,
/// positive = eastward).
fn measure_drift_period_s(
    dipole: &DipoleField,
    l_shell: f64,
    energy_kev: f64,
    charge_sign: f64,
    steps_per_gyro: usize,
    revolutions: usize,
) -> (f64, f64) {
    let mut particle = equatorial_proton_mass_particle(dipole, l_shell, energy_kev, charge_sign);

    let t_g = (2.0 * PI) / particle.gyrofrequency_rad_s(dipole);
    let dt = t_g / steps_per_gyro as f64;

    let theory_period_s = grad_b_drift_period_s(dipole, l_shell, energy_kev);
    let target_angle_rad = revolutions as f64 * 2.0 * PI;
    let max_steps = ((3.0 * revolutions as f64 * theory_period_s / dt) as usize).max(10_000);

    let mut prev_lon = particle.pos_m.y.atan2(particle.pos_m.x);
    let mut unwrapped_lon = prev_lon;
    let mut slope_fit = OnlineSlope::new(0.0, unwrapped_lon);

    let mut completed = false;
    for step in 1..=max_steps {
        particle.step_boris(dipole, dt);

        let lon = particle.pos_m.y.atan2(particle.pos_m.x);
        unwrapped_lon += unwrap_angle_delta(prev_lon, lon);
        prev_lon = lon;
        slope_fit.push(step as f64 * dt, unwrapped_lon);

        if unwrapped_lon.abs() >= target_angle_rad {
            completed = true;
            break;
        }
    }

    assert!(
        completed,
        "particle on L = {l_shell} at {energy_kev} keV did not complete {revolutions} drift revolutions within {max_steps} steps (reached {:.3} rad)",
        unwrapped_lon
    );

    let slope_rad_s = slope_fit.slope();
    let period_s = (2.0 * PI) / slope_rad_s.abs();
    (period_s, slope_rad_s)
}

/// Verifies that an equatorial proton at `(l_shell, energy_kev)` has the
/// expected analytic grad-B drift period, drifts westward (`d(lon)/dt < 0`),
/// and matches `grad_b_drift_period_s` within `±max_rel_err` over 2 revolutions
/// at 40 steps per gyration.
fn assert_westward_grad_b_period(
    dipole: &DipoleField,
    l_shell: f64,
    energy_kev: f64,
    expected_theory_s: f64,
    max_rel_err: f64,
) {
    let theory_s = grad_b_drift_period_s(dipole, l_shell, energy_kev);
    assert!(
        (theory_s - expected_theory_s).abs() < 0.01,
        "analytic drift period at L={l_shell}, {energy_kev} keV should be {expected_theory_s:.2} s (got {theory_s:.4} s)"
    );

    let (measured_s, slope_rad_s) = measure_drift_period_s(dipole, l_shell, energy_kev, 1.0, 40, 2);
    assert!(
        slope_rad_s < 0.0,
        "{energy_kev} keV proton at L={l_shell} must drift westward (d(lon)/dt < 0), got {slope_rad_s:.6e} rad/s"
    );

    let rel_err = (measured_s - theory_s).abs() / theory_s;
    assert!(
        rel_err <= max_rel_err,
        "{energy_kev} keV proton drift period at L={l_shell}: measured {measured_s:.4} s vs theory {theory_s:.4} s (rel err {:.4}% > {:.2}%)",
        rel_err * 100.0,
        max_rel_err * 100.0
    );
}

/// A trapped 1 MeV equatorial proton at `L = 4` in Earth's magnetic dipole
/// drifts westward round the Earth with the exact grad-B drift period
/// `T_d = 2 * pi * q * B_0 * R_E^2 / (3 * L * W) = 663.08 s` within `±0.5%`.
#[test]
fn proton_drift_period_at_l4_matches_grad_b_theory() {
    let dipole = DipoleField::earth();
    assert_westward_grad_b_period(&dipole, 4.0, 1000.0, 663.08, 0.005);
}

/// Moving the same 1 MeV equatorial proton inward from `L = 4` to `L = 3`
/// scales the grad-B drift period inversely with `L` (`T_d ∝ 1/L`) to
/// `884.11 s` within `±0.5%`.
#[test]
fn proton_drift_period_scales_inversely_with_l() {
    let dipole = DipoleField::earth();
    assert_westward_grad_b_period(&dipole, 3.0, 1000.0, 884.11, 0.005);
}

/// Doubling the proton kinetic energy to 2 MeV at `L = 4` halves the grad-B
/// drift period (`T_d ∝ 1/W`) to `331.54 s` within `±0.5%`.
#[test]
fn proton_drift_period_scales_inversely_with_energy() {
    let dipole = DipoleField::earth();
    assert_westward_grad_b_period(&dipole, 4.0, 2000.0, 331.54, 0.005);
}

/// Positive charges (`+e/m_p`) drift westward (`d(lon)/dt < 0`) while equal-mass
/// negative charges (`-e/m_p`) drift eastward (`d(lon)/dt > 0`) at the exact
/// mirror rate: `(d(lon)/dt for +e) / (d(lon)/dt for -e) = -1.000 ± 1e-3`.
#[test]
fn proton_drifts_west_and_negative_charge_drifts_east() {
    let dipole = DipoleField::earth();
    let (_, slope_pos) = measure_drift_period_s(&dipole, 4.0, 1000.0, 1.0, 40, 2);
    let (_, slope_neg) = measure_drift_period_s(&dipole, 4.0, 1000.0, -1.0, 40, 2);

    assert!(
        slope_pos < 0.0,
        "positive charge must drift westward (d(lon)/dt < 0), got {slope_pos:.6e} rad/s"
    );
    assert!(
        slope_neg > 0.0,
        "negative charge must drift eastward (d(lon)/dt > 0), got {slope_neg:.6e} rad/s"
    );

    let ratio = slope_pos / slope_neg;
    assert!(
        (ratio - (-1.0)).abs() <= 1e-3,
        "charge-reversal drift-rate ratio (d(lon)/dt for +e)/(d(lon)/dt for -e) = {ratio:.6} differed from -1.000 by {:.3e} (> 1e-3)",
        (ratio + 1.0).abs()
    );
}

/// Halving the gyro-step size from 20 to 40 steps per gyration does not grow
/// the grad-B drift-period error (`error(40) / error(20) <= 1.0`).
#[test]
fn drift_period_error_shrinks_with_finer_steps() {
    let dipole = DipoleField::earth();
    let theory_s = grad_b_drift_period_s(&dipole, 4.0, 1000.0);

    let (period_20, _) = measure_drift_period_s(&dipole, 4.0, 1000.0, 1.0, 20, 2);
    let (period_40, _) = measure_drift_period_s(&dipole, 4.0, 1000.0, 1.0, 40, 2);

    let err_20 = (period_20 - theory_s).abs();
    let err_40 = (period_40 - theory_s).abs();
    let ratio = err_40 / err_20;

    assert!(
        ratio <= 1.0,
        "drift-period error grew with finer steps: err(40)={err_40:.4} s vs err(20)={err_20:.4} s (ratio {ratio:.4} > 1.0)"
    );
}
