//! Euler-Bernoulli cantilever beam statics and free-vibration tests for
//! [`crate::softbody::SoftBody`].

extern crate std;

use alloc::vec::Vec;

use simbiguity_geometry::TetMesh;
use simbiguity_math::vec::Vec3;

use crate::softbody::{SoftBody, SoftBodyMaterial};

const DT: f64 = 1.0 / 60.0;

const CANTILEVER_LENGTH: f64 = 0.2;
const CANTILEVER_WIDTH: f64 = 0.01;
const CANTILEVER_E_MOD: f64 = 1.0e6;
const CANTILEVER_DENSITY: f64 = 1000.0;
const CANTILEVER_TIP_FORCE: f64 = 1.0e-3;

/// Distributes the downward tip load across the free-end face using exact
/// bilinear nodal tributary weights (interior Y nodes carry 2× edge Y nodes).
fn apply_cantilever_tip_load(beam: &mut SoftBody, tip_indices: &[usize], half_y: f64) {
    let mut weights = Vec::with_capacity(tip_indices.len());
    for &i in tip_indices {
        let p = beam.rest_positions[i];
        let on_y_edge = (p.y.abs() - half_y).abs() < 1e-9;
        let w = if on_y_edge { 1.0 } else { 2.0 };
        weights.push(w);
    }
    let w_sum: f64 = weights.iter().sum();
    for (&i, &w) in tip_indices.iter().zip(&weights) {
        beam.set_external_force(i, Vec3::new(0.0, -CANTILEVER_TIP_FORCE * (w / w_sum), 0.0))
            .unwrap();
    }
}

/// Builds the 0.2 m × 10 mm × 10 mm Euler-Bernoulli cantilever beam shared by
/// static-deflection and free-vibration tests, with its left end clamped and a
/// 1 mN downward tip load distributed by bilinear nodal tributary weights.
fn build_cantilever_beam(substeps: u32) -> (SoftBody, Vec<usize>) {
    let half = Vec3::new(
        CANTILEVER_LENGTH * 0.5,
        CANTILEVER_WIDTH * 0.5,
        CANTILEVER_WIDTH * 0.5,
    );
    // Fine axial subdivision (nx=100, dx=2mm = h/5) suppresses P1 linear-tet
    // parasitic shear locking (~(dx/h)² ≈ 4%) while ny=2, nz=1 keeps 1,000 tets.
    let mesh = TetMesh::box_grid(half, 100, 2, 1).unwrap();

    // ν = 0 matches 1D Euler-Bernoulli beam theory without anticlastic stiffening.
    // Critically damped (2 ω₁ ≈ 16 s⁻¹) settles from rest to 99.7% in 1.0 s.
    let mat = SoftBodyMaterial::new(CANTILEVER_DENSITY, CANTILEVER_E_MOD, 0.0, 0.05, None).unwrap();
    let mut beam = SoftBody::new(mesh, mat).unwrap();
    // Substep at the 2 mm acoustic CFL (dt_cfl ≈ 6.3e-5 s) so Gauss-Seidel
    // converges the full bending mode accurately.
    beam.substeps = substeps;
    beam.iterations = 2;
    beam.damping = 16.0;

    let mut tip_indices = Vec::new();
    for i in 0..beam.rest_positions.len() {
        let p = beam.rest_positions[i];
        if p.x <= -half.x + 1e-9 {
            beam.pin(i).unwrap();
        } else if p.x >= half.x - 1e-9 {
            tip_indices.push(i);
        }
    }

    apply_cantilever_tip_load(&mut beam, &tip_indices, half.y);
    (beam, tip_indices)
}

fn mean_tip_y(beam: &SoftBody, tip_indices: &[usize]) -> f64 {
    tip_indices
        .iter()
        .map(|&i| beam.positions[i].y)
        .sum::<f64>()
        / tip_indices.len() as f64
}

/// Settles the cantilever under the static tip load for 1.0 s, clears the tip
/// force and damping (plus `material.loss_factor`), and samples `(t, mean_tip_y)`
/// across `ring_steps` steps at `DT`.
fn record_cantilever_ring_samples(substeps: u32, ring_steps: usize) -> Vec<(f64, f64)> {
    let (mut beam, tip_indices) = build_cantilever_beam(substeps);

    // Settle from rest for 1.0 second (ω₁ ≈ 8 rad/s, critically damped).
    for _ in 0..60 {
        beam.step(DT, Vec3::ZERO).unwrap();
    }

    // Release from the static deflection shape with no damping.
    beam.clear_external_forces();
    beam.damping = 0.0;
    beam.material.loss_factor = 0.0;

    let mut samples = Vec::with_capacity(ring_steps + 1);
    samples.push((0.0_f64, mean_tip_y(&beam, &tip_indices)));
    for s in 1..=ring_steps {
        beam.step(DT, Vec3::ZERO).unwrap();
        samples.push((s as f64 * DT, mean_tip_y(&beam, &tip_indices)));
    }
    samples
}

/// Extracts linearly interpolated upward zero-crossing times (`y <= 0 -> y > 0`)
/// and maximum amplitudes of each completed positive lobe (`y > 0 -> y < 0`).
fn extract_upward_crossings_and_peaks(samples: &[(f64, f64)]) -> (Vec<f64>, Vec<f64>) {
    let mut upward_crossings = Vec::new();
    let mut positive_peaks = Vec::new();
    let mut in_positive_lobe = false;
    let mut current_peak = 0.0_f64;

    for w in samples.windows(2) {
        let (t0, y0) = w[0];
        let (t1, y1) = w[1];
        if y0 <= 0.0 && y1 > 0.0 {
            let frac = -y0 / (y1 - y0);
            upward_crossings.push(t0 + frac * (t1 - t0));
            in_positive_lobe = true;
            current_peak = y1;
        } else if in_positive_lobe {
            if y1 > current_peak {
                current_peak = y1;
            }
            if y0 >= 0.0 && y1 < 0.0 {
                positive_peaks.push(current_peak);
                in_positive_lobe = false;
            }
        }
    }

    (upward_crossings, positive_peaks)
}

/// Closed-form Euler-Bernoulli first-mode angular frequency
/// `ω₁ = β₁² √(E I / (ρ A L⁴))` for the shared cantilever beam (`β₁ L = 1.875104…`).
fn euler_bernoulli_first_mode_omega() -> f64 {
    let i_moment = CANTILEVER_WIDTH.powi(4) / 12.0;
    let area = CANTILEVER_WIDTH * CANTILEVER_WIDTH;
    let beta1_l = 1.875_104_068_711_961_1_f64;
    beta1_l.powi(2)
        * (CANTILEVER_E_MOD * i_moment / (CANTILEVER_DENSITY * area * CANTILEVER_LENGTH.powi(4)))
            .sqrt()
}

#[derive(Debug, Clone, Copy)]
struct CantileverRingMetrics {
    omega_1: f64,
    period: f64,
    amplitude_ratio: f64,
    amplitude_cycles: usize,
    full_cycles: usize,
}

/// Measures free-vibration period, first-mode angular frequency, and 5-cycle
/// peak amplitude retention of the plucked cantilever over 5.0 s at 60 Hz.
fn measure_cantilever_ring(substeps: u32) -> CantileverRingMetrics {
    let ring_steps = 300; // 5.0 seconds at 60 Hz (> 6 first-mode cycles)
    let samples = record_cantilever_ring_samples(substeps, ring_steps);
    let (upward_crossings, positive_peaks) = extract_upward_crossings_and_peaks(&samples);

    let full_cycles = upward_crossings.len().saturating_sub(1);
    assert!(
        full_cycles >= 1,
        "expected at least 1 full cycle in 5.0 s (substeps={substeps}), got {full_cycles}"
    );
    let periods_to_avg = full_cycles.min(5);
    let period_sum: f64 = upward_crossings[..=periods_to_avg]
        .windows(2)
        .map(|w| w[1] - w[0])
        .sum();
    let period = period_sum / periods_to_avg as f64;
    let omega_1 = core::f64::consts::TAU / period;

    assert!(
        positive_peaks.len() >= 2,
        "expected at least 2 complete positive lobes (substeps={substeps}), got {}",
        positive_peaks.len()
    );
    // Peak amplitude 5 cycles after the first peak (index 5 if available, else last lobe).
    let end_idx = (positive_peaks.len() - 1).min(5);
    let amplitude_ratio = positive_peaks[end_idx] / positive_peaks[0];

    CantileverRingMetrics {
        omega_1,
        period,
        amplitude_ratio,
        amplitude_cycles: end_idx,
        full_cycles,
    }
}

/// Verifies `extract_upward_crossings_and_peaks` on empty, constant, undamped,
/// and exponentially damped synthetic signals so period and decay measurements
/// cannot drift due to signal-processing bugs.
#[test]
fn extract_upward_crossings_and_peaks_recovers_period_and_decay() {
    // Empty and single-sample series produce no crossings or peaks.
    assert_eq!(
        extract_upward_crossings_and_peaks(&[]),
        (Vec::new(), Vec::new())
    );
    assert_eq!(
        extract_upward_crossings_and_peaks(&[(0.0, -1.0)]),
        (Vec::new(), Vec::new())
    );

    // Constant zero/negative signal never crosses upward.
    let flat = [(0.0, 0.0), (0.1, 0.0), (0.2, -0.5), (0.3, 0.0)];
    assert_eq!(
        extract_upward_crossings_and_peaks(&flat),
        (Vec::new(), Vec::new())
    );

    // Undamped negative cosine (matches a downward-plucked beam released at t=0):
    // ω = 8.024 rad/s sampled at 60 Hz over 5 s.
    let omega = euler_bernoulli_first_mode_omega();
    let expected_period = core::f64::consts::TAU / omega;
    let undamped: Vec<(f64, f64)> = (0..=300)
        .map(|s| {
            let t = s as f64 * DT;
            (t, -0.0032 * (omega * t).cos())
        })
        .collect();
    let (crossings, peaks) = extract_upward_crossings_and_peaks(&undamped);
    assert!(crossings.len() >= 6);
    assert!(peaks.len() >= 6);
    let mean_period: f64 = crossings[..=5].windows(2).map(|w| w[1] - w[0]).sum::<f64>() / 5.0;
    assert!((mean_period - expected_period).abs() / expected_period < 1e-3);
    let undamped_ratio = peaks[5] / peaks[0];
    assert!((undamped_ratio - 1.0).abs() < 1e-2);

    // Exponentially damped cosine with known 5-cycle decay factor exp(-5 * zeta * T).
    let decay_rate = 0.05;
    let damped: Vec<(f64, f64)> = (0..=300)
        .map(|s| {
            let t = s as f64 * DT;
            (t, -0.0032 * (-decay_rate * t).exp() * (omega * t).cos())
        })
        .collect();
    let (_, damped_peaks) = extract_upward_crossings_and_peaks(&damped);
    let expected_ratio = (-decay_rate * 5.0 * expected_period).exp();
    let measured_ratio = damped_peaks[5] / damped_peaks[0];
    assert!(
        (measured_ratio - expected_ratio).abs() < 1e-2,
        "measured ratio {measured_ratio:.4} vs expected {expected_ratio:.4}"
    );
}

/// Cantilever beam (`L = 0.2 m`, `10 mm × 10 mm` square cross-section,
/// `E = 1 MPa`, tip load `F = 1 mN`): Euler-Bernoulli predicts
/// `δ = F L³ / (3 E I) = 3.2 mm`. Solved with fine axial cells (`100 × 2 × 1`)
/// to avoid P1 shear locking, settled tip deflection must match 3.2 mm within ±5%.
#[test]
fn cantilever_tip_deflection() {
    let (mut beam, tip_indices) = build_cantilever_beam(260);

    // Settle from rest for 1.0 second (ω₁ ≈ 8 rad/s, critically damped).
    for _ in 0..60 {
        beam.step(DT, Vec3::ZERO).unwrap();
    }

    let tip_mean_y = mean_tip_y(&beam, &tip_indices);
    let deflection_mm = -tip_mean_y * 1000.0;
    let i_moment = CANTILEVER_WIDTH.powi(4) / 12.0;
    let formula_mm = (CANTILEVER_TIP_FORCE * CANTILEVER_LENGTH.powi(3)
        / (3.0 * CANTILEVER_E_MOD * i_moment))
        * 1000.0;
    let expected_mm = 3.2;
    assert!((formula_mm - expected_mm).abs() < 1e-6);
    let rel_err = (deflection_mm - expected_mm).abs() / expected_mm;
    assert!(
        rel_err <= 0.05,
        "cantilever deflection = {deflection_mm:.4} mm, expected {expected_mm:.4} mm (rel_err = {:.2}%)",
        rel_err * 100.0
    );
}

/// Plucked soft-body cantilever beam (`L = 0.2 m`, `10 mm × 10 mm`, `E = 1 MPa`,
/// `ρ = 1000 kg/m³`, `ν = 0`) rings at its Euler-Bernoulli first-mode frequency
/// `ω₁ = 1.8751² √(E I / (ρ A L⁴)) = 8.024 rad/s` (1.277 Hz, T = 0.783 s).
/// Reports numerical damping (5-cycle amplitude retention, advisory ≥ 0.9) and
/// substep independence (260 → 130 substep period change, advisory ≤ 2%).
#[test]
fn cantilever_rings_at_euler_bernoulli_first_mode() {
    let omega_expected = euler_bernoulli_first_mode_omega();
    assert!((omega_expected - 8.024).abs() < 0.001);

    let m260 = measure_cantilever_ring(260);
    let m130 = measure_cantilever_ring(130);

    let rel_err_260 = (m260.omega_1 - omega_expected).abs() / omega_expected;
    let rel_err_130 = (m130.omega_1 - omega_expected).abs() / omega_expected;
    let substep_period_drift = (m130.period - m260.period).abs() / m260.period;
    let advisory_min_amp_ratio = 0.9;
    let advisory_max_period_drift = 0.02;

    let _ = std::io::Write::write_fmt(
        &mut std::io::stderr(),
        format_args!(
            "cantilever free vibration: expected ω₁={omega_expected:.4} rad/s (T={:.4} s) | \
             substeps=260: ω₁={:.4} rad/s (T={:.4} s, err={:.2}%, amp_ratio_{}cyc={:.4} [advisory >= {advisory_min_amp_ratio}], cycles={}) | \
             substeps=130: ω₁={:.4} rad/s (T={:.4} s, err={:.2}%, amp_ratio_{}cyc={:.4}, cycles={}) | \
             period_drift_260_to_130={:.2}% [advisory <= {:.0}%]\n",
            core::f64::consts::TAU / omega_expected,
            m260.omega_1,
            m260.period,
            rel_err_260 * 100.0,
            m260.amplitude_cycles,
            m260.amplitude_ratio,
            m260.full_cycles,
            m130.omega_1,
            m130.period,
            rel_err_130 * 100.0,
            m130.amplitude_cycles,
            m130.amplitude_ratio,
            m130.full_cycles,
            substep_period_drift * 100.0,
            advisory_max_period_drift * 100.0,
        ),
    );

    assert!(
        m260.full_cycles >= 5,
        "expected at least 5 full cycles at substeps=260, got {} (ω₁(260)={:.4}, ω₁(130)={:.4})",
        m260.full_cycles,
        m260.omega_1,
        m130.omega_1,
    );
    assert!(
        rel_err_260 <= 0.10,
        "required ±10% missed: ω₁(260)={:.4} rad/s, ω₁(130)={:.4} rad/s, expected {omega_expected:.4} rad/s (err={:.2}%, amp_ratio={:.4}, period_drift={:.2}%)",
        m260.omega_1,
        m130.omega_1,
        rel_err_260 * 100.0,
        m260.amplitude_ratio,
        substep_period_drift * 100.0,
    );
    assert!(
        rel_err_260 <= 0.03,
        "target ±3% missed: ω₁(260)={:.4} rad/s, ω₁(130)={:.4} rad/s, expected {omega_expected:.4} rad/s (err={:.2}%, amp_ratio={:.4}, period_drift={:.2}%)",
        m260.omega_1,
        m130.omega_1,
        rel_err_260 * 100.0,
        m260.amplitude_ratio,
        substep_period_drift * 100.0,
    );
}
