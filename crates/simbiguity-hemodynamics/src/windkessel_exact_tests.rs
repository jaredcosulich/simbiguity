use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float;

use crate::{
    half_sine_steady_state, input_impedance, CardiacWave, Windkessel, WindkesselInput,
    WindkesselParams,
};

/// Drives `Windkessel` with a pure sinusoidal inflow at `frequency_hz`, warms up
/// for at least `12 * tau`, and extracts `(magnitude, phase_rad)` of `P_a / Q`
/// by orthogonal sine/cosine projection over an integer number of periods.
fn measure_sinusoidal_impedance(params: WindkesselParams, frequency_hz: f64) -> (f64, f64) {
    let mean_q = 90.0;
    let amp_q = 40.0;
    let initial_p = params.venous_pressure_mmhg + params.resistance * mean_q;
    let mut sim = Windkessel::try_new(params, initial_p).unwrap();
    sim.apply(WindkesselInput::SetSinusoidalInflow {
        mean_ml_per_s: mean_q,
        amplitude_ml_per_s: amp_q,
        frequency_hz,
    });

    let period = 1.0 / frequency_hz;
    let tau = params.time_constant_s();
    let target_dt = 0.0005_f64.min(0.1 * params.max_stable_dt().get());
    let steps_per_period = ((period / target_dt).ceil() as usize).max(256);
    let dt = period / steps_per_period as f64;

    let warmup_periods = ((12.0 * tau / period).ceil() as usize).max(4);
    for _ in 0..(warmup_periods * steps_per_period) {
        sim.try_step(Seconds(dt)).unwrap();
    }

    let measure_periods = 4usize;
    let total_samples = measure_periods * steps_per_period;
    let mut samples = Vec::with_capacity(total_samples);
    let mut sum_p = 0.0;
    for _ in 0..total_samples {
        sim.try_step(Seconds(dt)).unwrap();
        let st = sim.state();
        samples.push((st.time_s, st.arterial_pressure_mmhg));
        sum_p += st.arterial_pressure_mmhg;
    }

    let mean_p = sum_p / total_samples as f64;
    let omega = 2.0 * PI * frequency_hz;
    let mut sum_sin = 0.0;
    let mut sum_cos = 0.0;
    for &(t, p) in &samples {
        let dp = p - mean_p;
        let (s, c) = float::sin_cos(omega * t);
        sum_sin += dp * s;
        sum_cos += dp * c;
    }

    let scale = 2.0 / total_samples as f64;
    let c_sin = scale * sum_sin;
    let c_cos = scale * sum_cos;
    let mag = float::sqrt(c_sin * c_sin + c_cos * c_cos) / amp_q;
    let phase_rad = float::atan2(c_cos, c_sin);
    (mag, phase_rad)
}

/// Verifies the compliant three-element Windkessel input impedance magnitude at 1.2 Hz matches Westerhof's closed form (0.104892 mmHg·s/mL ± 0.5%).
#[test]
fn windkessel_impedance_matches_westerhof_at_heart_rate() {
    let params = WindkesselParams::three_element_compliant();
    let f = 1.2;
    let (analytic_mag, _) = input_impedance(params, f);
    let (measured_mag, _) = measure_sinusoidal_impedance(params, f);

    let expected = 0.104892;
    assert!(
        (analytic_mag - expected).abs() <= 1e-5,
        "analytic |Z(1.2 Hz)| expected {expected}, got {analytic_mag:.6}"
    );
    let rel_err = (measured_mag - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "measured |Z(1.2 Hz)| expected {expected} ± 0.5%, got {measured_mag:.6} (rel err {:.4}%)",
        rel_err * 100.0
    );
    assert!(
        (measured_mag - analytic_mag).abs() / analytic_mag <= 0.005,
        "measured {measured_mag:.6} diverged from analytic {analytic_mag:.6}"
    );
}

/// Verifies the compliant three-element Windkessel input impedance phase at 1.2 Hz matches Westerhof's closed form (-56.827° ± 0.3°).
#[test]
fn windkessel_impedance_phase_matches_westerhof_at_heart_rate() {
    let params = WindkesselParams::three_element_compliant();
    let f = 1.2;
    let (_, analytic_rad) = input_impedance(params, f);
    let (_, measured_rad) = measure_sinusoidal_impedance(params, f);

    let analytic_deg = analytic_rad.to_degrees();
    let measured_deg = measured_rad.to_degrees();
    let expected_deg = -56.827;
    assert!(
        (analytic_deg - expected_deg).abs() <= 0.01,
        "analytic phase(1.2 Hz) expected {expected_deg}°, got {analytic_deg:.4}°"
    );
    assert!(
        (measured_deg - expected_deg).abs() <= 0.3,
        "measured phase(1.2 Hz) expected {expected_deg}° ± 0.3°, got {measured_deg:.4}°"
    );
}

/// Verifies the compliant three-element Windkessel input impedance at low frequency (0.2 Hz) matches Westerhof's closed form (0.49806 mmHg·s/mL ± 0.5%).
#[test]
fn windkessel_impedance_matches_westerhof_at_low_frequency() {
    let params = WindkesselParams::three_element_compliant();
    let f = 0.2;
    let (analytic_mag, analytic_rad) = input_impedance(params, f);
    let (measured_mag, measured_rad) = measure_sinusoidal_impedance(params, f);

    let expected_mag = 0.49806;
    assert!(
        (analytic_mag - expected_mag).abs() <= 1e-4,
        "analytic |Z(0.2 Hz)| expected {expected_mag}, got {analytic_mag:.6}"
    );
    let rel_err = (measured_mag - expected_mag).abs() / expected_mag;
    assert!(
        rel_err <= 0.005,
        "measured |Z(0.2 Hz)| expected {expected_mag} ± 0.5%, got {measured_mag:.6} (rel err {:.4}%)",
        rel_err * 100.0
    );
    assert!(
        (measured_rad.to_degrees() - analytic_rad.to_degrees()).abs() <= 0.3,
        "phase(0.2 Hz) mismatch: measured {:.4}°, analytic {:.4}°",
        measured_rad.to_degrees(),
        analytic_rad.to_degrees()
    );
}

/// Verifies the compliant three-element Windkessel input impedance at the second harmonic (2.4 Hz) matches Westerhof's closed form (0.068094 mmHg·s/mL ± 0.5%).
#[test]
fn windkessel_impedance_matches_westerhof_at_second_harmonic() {
    let params = WindkesselParams::three_element_compliant();
    let f = 2.4;
    let (analytic_mag, analytic_rad) = input_impedance(params, f);
    let (measured_mag, measured_rad) = measure_sinusoidal_impedance(params, f);

    let expected_mag = 0.068094;
    assert!(
        (analytic_mag - expected_mag).abs() <= 1e-5,
        "analytic |Z(2.4 Hz)| expected {expected_mag}, got {analytic_mag:.6}"
    );
    let rel_err = (measured_mag - expected_mag).abs() / expected_mag;
    assert!(
        rel_err <= 0.005,
        "measured |Z(2.4 Hz)| expected {expected_mag} ± 0.5%, got {measured_mag:.6} (rel err {:.4}%)",
        rel_err * 100.0
    );
    assert!(
        (measured_rad.to_degrees() - analytic_rad.to_degrees()).abs() <= 0.3,
        "phase(2.4 Hz) mismatch: measured {:.4}°, analytic {:.4}°",
        measured_rad.to_degrees(),
        analytic_rad.to_degrees()
    );
}

/// Verifies periodic mean arterial pressure equals P_v + (R + Z_c) * SV / T for both compliant (99.000 mmHg) and stiff (101.700 mmHg) presets within 0.05 mmHg.
#[test]
fn windkessel_mean_pressure_is_r_plus_zc_times_mean_flow() {
    let wave = CardiacWave::resting_adult();
    let compliant = WindkesselParams::three_element_compliant();
    let stiff = WindkesselParams::three_element_stiff();

    let exact_compliant = half_sine_steady_state(compliant, wave);
    let exact_stiff = half_sine_steady_state(stiff, wave);
    assert!(
        (exact_compliant.mean_mmhg - 99.0).abs() <= 1e-9,
        "exact compliant MAP expected 99.0, got {:.6}",
        exact_compliant.mean_mmhg
    );
    assert!(
        (exact_stiff.mean_mmhg - 101.7).abs() <= 1e-9,
        "exact stiff MAP expected 101.7, got {:.6}",
        exact_stiff.mean_mmhg
    );

    let sim_compliant = Windkessel::steady_pulse_summary(compliant, wave, 25, 0.0005).unwrap();
    let sim_stiff = Windkessel::steady_pulse_summary(stiff, wave, 25, 0.0005).unwrap();
    assert!(
        (sim_compliant.mean_mmhg - 99.0).abs() <= 0.05,
        "simulated compliant MAP expected 99.000 ± 0.05, got {:.6}",
        sim_compliant.mean_mmhg
    );
    assert!(
        (sim_stiff.mean_mmhg - 101.7).abs() <= 0.05,
        "simulated stiff MAP expected 101.700 ± 0.05, got {:.6}",
        sim_stiff.mean_mmhg
    );
}

/// Verifies compliant half-sine steady-state systolic pressure matches the exact closed form (123.2649 mmHg ± 0.05 mmHg).
#[test]
fn windkessel_half_sine_systolic_matches_closed_form() {
    let params = WindkesselParams::three_element_compliant();
    let wave = CardiacWave::resting_adult();
    let exact = half_sine_steady_state(params, wave);
    let sim = Windkessel::steady_pulse_summary(params, wave, 25, 0.0005).unwrap();

    let expected = 123.2649;
    assert!(
        (exact.systolic_mmhg - expected).abs() <= 1e-3,
        "exact systolic expected {expected}, got {:.6}",
        exact.systolic_mmhg
    );
    assert!(
        (sim.systolic_mmhg - expected).abs() <= 0.05,
        "simulated systolic expected {expected} ± 0.05, got {:.6}",
        sim.systolic_mmhg
    );
    assert!(
        (sim.systolic_mmhg - exact.systolic_mmhg).abs() <= 0.05,
        "simulated systolic {:.6} differed from exact {:.6}",
        sim.systolic_mmhg,
        exact.systolic_mmhg
    );
}

/// Verifies compliant half-sine steady-state diastolic pressure matches the exact closed form (78.7137 mmHg ± 0.05 mmHg).
#[test]
fn windkessel_half_sine_diastolic_matches_closed_form() {
    let params = WindkesselParams::three_element_compliant();
    let wave = CardiacWave::resting_adult();
    let exact = half_sine_steady_state(params, wave);
    let sim = Windkessel::steady_pulse_summary(params, wave, 25, 0.0005).unwrap();

    let expected = 78.7137;
    assert!(
        (exact.diastolic_mmhg - expected).abs() <= 1e-3,
        "exact diastolic expected {expected}, got {:.6}",
        exact.diastolic_mmhg
    );
    assert!(
        (sim.diastolic_mmhg - expected).abs() <= 0.05,
        "simulated diastolic expected {expected} ± 0.05, got {:.6}",
        sim.diastolic_mmhg
    );
    assert!(
        (sim.diastolic_mmhg - exact.diastolic_mmhg).abs() <= 0.05,
        "simulated diastolic {:.6} differed from exact {:.6}",
        sim.diastolic_mmhg,
        exact.diastolic_mmhg
    );
}

/// Verifies stiff-to-compliant pulse pressure ratio matches the exact half-sine closed form (1.9751 ± 0.002).
#[test]
fn windkessel_stiff_pulse_pressure_ratio_matches_closed_form() {
    let wave = CardiacWave::resting_adult();
    let compliant = WindkesselParams::three_element_compliant();
    let stiff = WindkesselParams::three_element_stiff();

    let exact_c = half_sine_steady_state(compliant, wave);
    let exact_s = half_sine_steady_state(stiff, wave);
    assert!(
        (exact_s.systolic_mmhg - 150.2214).abs() <= 1e-3,
        "exact stiff systolic expected 150.2214, got {:.6}",
        exact_s.systolic_mmhg
    );
    assert!(
        (exact_s.diastolic_mmhg - 62.2306).abs() <= 1e-3,
        "exact stiff diastolic expected 62.2306, got {:.6}",
        exact_s.diastolic_mmhg
    );

    let exact_ratio = exact_s.pulse_pressure_mmhg / exact_c.pulse_pressure_mmhg;
    let expected_ratio = 1.9751;
    assert!(
        (exact_ratio - expected_ratio).abs() <= 1e-3,
        "exact PP ratio expected {expected_ratio}, got {exact_ratio:.6}"
    );

    let sim_c = Windkessel::steady_pulse_summary(compliant, wave, 25, 0.0005).unwrap();
    let sim_s = Windkessel::steady_pulse_summary(stiff, wave, 25, 0.0005).unwrap();
    let sim_ratio = sim_s.pulse_pressure_mmhg / sim_c.pulse_pressure_mmhg;
    assert!(
        (sim_ratio - expected_ratio).abs() <= 0.002,
        "simulated PP ratio expected {expected_ratio} ± 0.002, got {sim_ratio:.6}"
    );
}

/// Verifies DC/high-frequency limits of input_impedance and that SetSinusoidalInflow ignores non-finite or non-positive parameters without mutating the active inflow source.
#[test]
fn windkessel_sinusoidal_inflow_validation_and_dc_impedance() {
    let params = WindkesselParams::three_element_compliant();

    // DC limit: |Z(0)| = R + Z_c with zero phase.
    let (z_dc, phase_dc) = input_impedance(params, 0.0);
    assert!((z_dc - (params.resistance + params.characteristic_impedance)).abs() <= 1e-12);
    assert_eq!(phase_dc, 0.0);

    // High-frequency limit: |Z(inf)| -> Z_c with phase -> 0.
    let (z_hi, phase_hi) = input_impedance(params, 1e6);
    assert!((z_hi - params.characteristic_impedance).abs() <= 1e-6);
    assert!(phase_hi.abs() <= 1e-4);

    // Valid sinusoidal inflow sets inflow immediately and updates arterial pressure.
    let mut sim = Windkessel::try_new(params, 80.0).unwrap();
    sim.apply(WindkesselInput::SetInflowMlPerS(50.0));
    assert!((sim.state().inflow_ml_per_s - 50.0).abs() <= 1e-12);

    // Invalid inputs must be ignored, preserving the previous inflow source.
    sim.apply(WindkesselInput::SetSinusoidalInflow {
        mean_ml_per_s: f64::NAN,
        amplitude_ml_per_s: 20.0,
        frequency_hz: 1.0,
    });
    sim.apply(WindkesselInput::SetSinusoidalInflow {
        mean_ml_per_s: 80.0,
        amplitude_ml_per_s: 0.0,
        frequency_hz: 1.0,
    });
    sim.apply(WindkesselInput::SetSinusoidalInflow {
        mean_ml_per_s: 80.0,
        amplitude_ml_per_s: -10.0,
        frequency_hz: 1.0,
    });
    sim.apply(WindkesselInput::SetSinusoidalInflow {
        mean_ml_per_s: 80.0,
        amplitude_ml_per_s: 20.0,
        frequency_hz: 0.0,
    });
    sim.apply(WindkesselInput::SetSinusoidalInflow {
        mean_ml_per_s: 80.0,
        amplitude_ml_per_s: 20.0,
        frequency_hz: -1.0,
    });
    assert!((sim.state().inflow_ml_per_s - 50.0).abs() <= 1e-12);

    // Valid sinusoidal inflow replaces constant source and evaluates Q(t) = mean + A*sin(2*pi*f*t).
    sim.apply(WindkesselInput::SetSinusoidalInflow {
        mean_ml_per_s: 100.0,
        amplitude_ml_per_s: 30.0,
        frequency_hz: 1.0,
    });
    assert!((sim.state().inflow_ml_per_s - 100.0).abs() <= 1e-12);
    sim.try_step(Seconds(0.25)).unwrap();
    assert!((sim.state().inflow_ml_per_s - 130.0).abs() <= 1e-10);
}
