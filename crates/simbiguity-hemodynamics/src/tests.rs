use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::float;

use crate::{
    build_block_design, build_event_train, convolve, deconvolve, gamma_pdf, ln_gamma, Balloon,
    BalloonInput, BalloonParams, BalloonState, CanonicalHrfParams, CardiacWave, GammaVariateParams,
    HemodynamicsError, Hrf, NeuralBlock, NeuralEvent, Windkessel, WindkesselInput,
    WindkesselParams,
};

/// Integrates the SPM canonical double-gamma HRF over 0–64 s and checks it equals 1 - 1/6 = 5/6.
#[test]
fn canonical_hrf_integral() {
    let hrf = Hrf::canonical();
    let dt = 0.01;
    let samples = hrf.sample(dt, 64.0).unwrap();
    // Trapezoidal rule over [0, 64] s
    let mut area = 0.5 * (samples[0] + samples[samples.len() - 1]);
    for &v in &samples[1..samples.len() - 1] {
        area += v;
    }
    area *= dt;
    let expected = 0.8333;
    assert!(
        (area - expected).abs() <= 1e-3,
        "expected integral {expected:.4} ± 1e-3, got {area:.6}"
    );
}

/// Verifies the SPM canonical HRF reaches its positive peak near 5.0 s (±0.3 s).
#[test]
fn canonical_hrf_peaks_near_five_seconds() {
    let hrf = Hrf::canonical();
    let dt = 0.01;
    let samples = hrf.sample(dt, 32.0).unwrap();
    let (peak_idx, &peak_val) = samples
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap();
    let peak_t = peak_idx as f64 * dt;
    assert!(
        peak_val > 0.15,
        "peak should be strongly positive, got {peak_val}"
    );
    assert!(
        (peak_t - 5.0).abs() <= 0.3,
        "expected peak near 5.0 s ± 0.3 s, got {peak_t:.3} s"
    );
}

/// Verifies the SPM canonical HRF dips into its post-stimulus undershoot near 15.5 s (±1.0 s).
#[test]
fn canonical_hrf_undershoot() {
    let hrf = Hrf::canonical();
    let dt = 0.01;
    let samples = hrf.sample(dt, 32.0).unwrap();
    let (trough_idx, &trough_val) = samples
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.total_cmp(b.1))
        .unwrap();
    let trough_t = trough_idx as f64 * dt;
    assert!(
        trough_val < -0.01,
        "undershoot should be negative, got {trough_val}"
    );
    assert!(
        (trough_t - 15.5).abs() <= 1.0,
        "expected undershoot near 15.5 s ± 1.0 s, got {trough_t:.3} s"
    );
}

/// Confirms an unstimulated Balloon-Windkessel model stays at f = v = q = 1 and BOLD = 0.
#[test]
fn balloon_rests_at_zero_bold() {
    let mut sim = Balloon::new();
    for _ in 0..400 {
        sim.try_step(Seconds(0.05)).unwrap();
    }
    let st = sim.state();
    assert!((st.flow - 1.0).abs() <= 1e-12);
    assert!((st.volume - 1.0).abs() <= 1e-12);
    assert!((st.deoxy_hb - 1.0).abs() <= 1e-12);
    assert!(st.bold.abs() <= 1e-12, "resting BOLD was {}", st.bold);
}

/// Confirms sustained flow f = 1.5 drives venous volume to Grubb's law v = f^0.32 = 1.1385.
#[test]
fn balloon_steady_volume_follows_grubb() {
    let mut sim = Balloon::new();
    // Steady state of ds/dt = eps*u - kappa*s - gamma*(f - 1) = 0 with s = 0
    // gives f = 1 + (eps / gamma) * u, so u = 0.5 * gamma / eps yields f = 1.5.
    let u_steady = 0.5 * sim.params().gamma / sim.params().neural_efficacy;
    sim.apply(BalloonInput::SetNeuralActivity(u_steady));
    for _ in 0..1600 {
        sim.try_step(Seconds(0.05)).unwrap();
    }
    let st = sim.state();
    assert!(
        (st.flow - 1.5).abs() <= 1e-4,
        "expected steady flow 1.5, got {}",
        st.flow
    );
    let expected_v = float::powf(1.5, 0.32);
    assert!(
        (expected_v - 1.1385).abs() < 1e-3,
        "Grubb reference check failed: {expected_v}"
    );
    assert!(
        (st.volume - expected_v).abs() <= 1e-3,
        "expected volume {expected_v:.5} ± 1e-3, got {:.5}",
        st.volume
    );
}

/// Verifies linear time-invariant superposition: response to two events equals sum of individual responses.
#[test]
fn linear_hrf_superposes() {
    let hrf = Hrf::canonical();
    let dt = 0.05;
    let dur = 32.0;
    let e1 = NeuralEvent {
        onset_s: 3.0,
        amplitude: 1.2,
    };
    let e2 = NeuralEvent {
        onset_s: 9.5,
        amplitude: 0.75,
    };
    let combined = hrf.convolve_events(&[e1, e2], dt, dur).unwrap();
    let y1 = hrf.convolve_events(&[e1], dt, dur).unwrap();
    let y2 = hrf.convolve_events(&[e2], dt, dur).unwrap();

    let max_diff = combined
        .iter()
        .zip(y1.iter().zip(y2.iter()))
        .map(|(&c, (&a, &b))| (c - (a + b)).abs())
        .fold(0.0_f64, f64::max);
    assert!(
        max_diff <= 1e-12,
        "expected exact superposition within 1e-12, got max diff {max_diff:e}"
    );
}

/// Verifies the two-element Windkessel with R = 1 and C = 1.5 decays to 1/e of initial pressure at tau = 1.5 s.
#[test]
fn windkessel_diastolic_decay() {
    let params = WindkesselParams::try_two_element(1.0, 1.5).unwrap();
    let p0 = 100.0;
    let target = p0 / float::exp(1.0);
    let mut sim = Windkessel::try_new(params, p0).unwrap();
    let dt = 0.005;
    let mut prev_t = 0.0;
    let mut prev_p = p0;
    let mut crossing_t = None;
    for _ in 0..1000 {
        sim.try_step(Seconds(dt)).unwrap();
        let st = sim.state();
        if st.compliance_pressure_mmhg <= target {
            // Linear interpolation between the two bracketing steps
            let frac = (prev_p - target) / (prev_p - st.compliance_pressure_mmhg);
            crossing_t = Some(prev_t + frac * dt);
            break;
        }
        prev_t = st.time_s;
        prev_p = st.compliance_pressure_mmhg;
    }
    let tau = crossing_t.expect("pressure should fall below P0 / e");
    let rel_err = (tau - 1.5).abs() / 1.5;
    assert!(
        rel_err <= 0.005,
        "expected decay time 1.5 s ± 0.5%, got {tau:.6} s (rel err {:.4}%)",
        rel_err * 100.0
    );
}

/// Verifies bit-identical determinism across repeated HRF, Balloon and Windkessel runs with the same inputs.
#[test]
fn same_inputs_same_response() {
    let hrf = Hrf::canonical();
    let events = [
        NeuralEvent {
            onset_s: 2.0,
            amplitude: 1.0,
        },
        NeuralEvent {
            onset_s: 7.5,
            amplitude: 0.6,
        },
    ];
    let h1 = hrf.convolve_events(&events, 0.05, 25.0).unwrap();
    let h2 = hrf.convolve_events(&events, 0.05, 25.0).unwrap();
    assert_eq!(h1.len(), h2.len());
    for (a, b) in h1.iter().zip(h2.iter()) {
        assert_eq!(a.to_bits(), b.to_bits());
    }

    let run_balloon = || {
        let mut b = Balloon::new();
        let mut trace = Vec::new();
        for i in 0..200 {
            let u = if (10..40).contains(&i) { 0.3 } else { 0.0 };
            b.apply(BalloonInput::SetNeuralActivity(u));
            b.step(Seconds(0.05));
            let s = b.state();
            trace.push([s.signal, s.flow, s.volume, s.deoxy_hb, s.bold]);
        }
        trace
    };
    let b1 = run_balloon();
    let b2 = run_balloon();
    for (r1, r2) in b1.iter().zip(b2.iter()) {
        for (x, y) in r1.iter().zip(r2.iter()) {
            assert_eq!(x.to_bits(), y.to_bits());
        }
    }

    let run_wk = || {
        let mut w = Windkessel::new();
        let mut trace = Vec::new();
        for _ in 0..300 {
            w.step(Seconds(0.005));
            let s = w.state();
            trace.push([
                s.compliance_pressure_mmhg,
                s.arterial_pressure_mmhg,
                s.inflow_ml_per_s,
                s.outflow_ml_per_s,
            ]);
        }
        trace
    };
    let w1 = run_wk();
    let w2 = run_wk();
    for (r1, r2) in w1.iter().zip(w2.iter()) {
        for (x, y) in r1.iter().zip(r2.iter()) {
            assert_eq!(x.to_bits(), y.to_bits());
        }
    }
}

/// Checks ln_gamma exact identities (factorials and reflection formula) and gamma_pdf normalisation.
#[test]
fn gamma_pdf_and_ln_gamma_identities() {
    assert!((ln_gamma(1.0) - 0.0).abs() < 1e-12);
    assert!((ln_gamma(6.0) - float::ln(120.0)).abs() < 1e-11);
    assert!((ln_gamma(0.5) - 0.5 * float::ln(PI)).abs() < 1e-11);
    assert!((ln_gamma(0.25) - (ln_gamma(1.25) - float::ln(0.25))).abs() < 1e-11);
    assert!(ln_gamma(0.0).is_nan());
    assert!(ln_gamma(-1.0).is_nan());
    assert!(ln_gamma(f64::NAN).is_nan());

    assert_eq!(gamma_pdf(0.0, 6.0, 1.0), 0.0);
    assert_eq!(gamma_pdf(-2.0, 6.0, 1.0), 0.0);
    assert_eq!(gamma_pdf(5.0, 0.0, 1.0), 0.0);
    assert_eq!(gamma_pdf(5.0, 6.0, -1.0), 0.0);
    assert!(gamma_pdf(5.0, 6.0, 1.0) > 0.17);
}

/// Confirms Cohen's single-lobe gamma-variate HRF stays non-negative and peaks near 4.2 s.
#[test]
fn gamma_variate_hrf_is_strictly_non_negative() {
    let hrf = Hrf::gamma_variate();
    let samples = hrf.sample(0.05, 25.0).unwrap();
    assert!(samples.iter().all(|&v| v >= 0.0));
    let (idx, &peak) = samples
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap();
    let peak_t = idx as f64 * 0.05;
    assert!(peak > 0.2);
    assert!((peak_t - 4.16).abs() < 0.3, "unexpected peak at {peak_t} s");
}

/// Demonstrates temporal blurring: events 1 s apart merge into one peak, 10 s apart resolve into two peaks.
#[test]
fn two_events_1s_apart_blur_while_10s_apart_separate() {
    let hrf = Hrf::canonical();
    let count_local_maxima = |xs: &[f64]| -> usize {
        (1..xs.len() - 1)
            .filter(|&i| xs[i] > 0.05 && xs[i] > xs[i - 1] && xs[i] >= xs[i + 1])
            .count()
    };
    let close = hrf
        .convolve_events(
            &[
                NeuralEvent {
                    onset_s: 4.0,
                    amplitude: 1.0,
                },
                NeuralEvent {
                    onset_s: 5.0,
                    amplitude: 1.0,
                },
            ],
            0.05,
            34.0,
        )
        .unwrap();
    let far = hrf
        .convolve_events(
            &[
                NeuralEvent {
                    onset_s: 4.0,
                    amplitude: 1.0,
                },
                NeuralEvent {
                    onset_s: 14.0,
                    amplitude: 1.0,
                },
            ],
            0.05,
            34.0,
        )
        .unwrap();
    assert_eq!(count_local_maxima(&close), 1);
    assert_eq!(count_local_maxima(&far), 2);
}

/// Verifies block-design convolution reaches a positive plateau and exhibits a post-block undershoot.
#[test]
fn block_design_reaches_plateau_and_undershoots() {
    let hrf = Hrf::canonical();
    let blocks = [NeuralBlock {
        onset_s: 4.0,
        duration_s: 12.0,
        amplitude: 1.0,
    }];
    let resp = hrf.convolve_blocks(&blocks, 0.1, 40.0).unwrap();
    let plateau_sample = resp[150]; // t = 15 s
    let post_min = resp[200..].iter().copied().fold(f64::INFINITY, f64::min);
    assert!(
        plateau_sample > 0.75,
        "expected positive plateau, got {plateau_sample}"
    );
    assert!(
        post_min < -0.05,
        "expected post-block undershoot, got {post_min}"
    );
}

/// Verifies ridge-regularised deconvolution recovers the onset location of a neural impulse.
#[test]
fn ridge_deconvolution_recovers_event_onset() {
    let hrf = Hrf::canonical();
    let dt = 0.5;
    let dur = 30.0;
    let observed = hrf
        .convolve_events(
            &[NeuralEvent {
                onset_s: 6.0,
                amplitude: 1.0,
            }],
            dt,
            dur,
        )
        .unwrap();
    let kernel = hrf.sample(dt, dur).unwrap();
    let recovered = deconvolve(&observed, &kernel, dt, 1e-3).unwrap();
    let (peak_idx, _) = recovered
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap();
    let peak_t = peak_idx as f64 * dt;
    assert!(
        (peak_t - 6.0).abs() <= 0.5,
        "expected deconvolved spike near 6.0 s, got {peak_t} s"
    );
}

/// Verifies Mosso's balance blood volume delta in millilitres scales with resting volume and rejects invalid volumes.
#[test]
fn balloon_mosso_volume_change_in_millilitres() {
    let mut sim = Balloon::new();
    assert_eq!(sim.volume_change_ml(50.0).unwrap(), 0.0);
    assert_eq!(
        sim.volume_change_ml(0.0),
        Err(HemodynamicsError::NonPositiveVolume(0.0))
    );
    assert_eq!(
        sim.volume_change_ml(-10.0),
        Err(HemodynamicsError::NonPositiveVolume(-10.0))
    );

    let u_steady = 0.5 * sim.params().gamma / sim.params().neural_efficacy;
    sim.apply(BalloonInput::SetNeuralActivity(u_steady));
    for _ in 0..1200 {
        sim.step(Seconds(0.05));
    }
    let dv_50 = sim.volume_change_ml(50.0).unwrap();
    let dv_100 = sim.volume_change_ml(100.0).unwrap();
    assert!(
        dv_50 > 6.5 && dv_50 < 7.3,
        "unexpected 50 mL delta: {dv_50}"
    );
    assert!((dv_100 - 2.0 * dv_50).abs() < 1e-12);
}

/// Checks Balloon snapshot/restore replay, Reset input, and 3 T vs 1.5 T BOLD scaling.
#[test]
fn balloon_field_strength_and_snapshot_replay() {
    let mut sim3 = Balloon::try_new(BalloonParams::friston_3t()).unwrap();
    let mut sim15 = Balloon::try_new(BalloonParams::friston_1_5t()).unwrap();
    sim3.apply(BalloonInput::SetNeuralActivity(0.3));
    sim15.apply(BalloonInput::SetNeuralActivity(0.3));
    for _ in 0..80 {
        sim3.step(Seconds(0.05));
        sim15.step(Seconds(0.05));
    }
    assert!(
        sim3.state().bold > sim15.state().bold,
        "3 T BOLD ({}) should exceed 1.5 T BOLD ({})",
        sim3.state().bold,
        sim15.state().bold
    );

    let snap = sim3.snapshot();
    for _ in 0..20 {
        sim3.step(Seconds(0.05));
    }
    let after_first = *sim3.state();
    sim3.restore(&snap);
    for _ in 0..20 {
        sim3.step(Seconds(0.05));
    }
    assert_eq!(after_first, *sim3.state());

    sim3.apply(BalloonInput::Reset);
    assert_eq!(*sim3.state(), BalloonState::resting());
    assert_eq!(sim3.neural_activity(), 0.0);
}

/// Verifies halving arterial compliance roughly doubles pulse pressure while preserving mean arterial pressure.
#[test]
fn windkessel_stiff_artery_doubles_pulse_pressure() {
    let wave = CardiacWave::resting_adult();
    let compliant = Windkessel::steady_pulse_summary(
        WindkesselParams::three_element_compliant(),
        wave,
        12,
        0.002,
    )
    .unwrap();
    let stiff =
        Windkessel::steady_pulse_summary(WindkesselParams::three_element_stiff(), wave, 12, 0.002)
            .unwrap();

    let pp_ratio = stiff.pulse_pressure_mmhg / compliant.pulse_pressure_mmhg;
    assert!(
        pp_ratio > 1.8 && pp_ratio < 2.6,
        "expected pulse pressure roughly doubled, ratio was {pp_ratio:.3}"
    );
    assert!(
        (stiff.mean_mmhg - compliant.mean_mmhg).abs() < 4.0,
        "MAP should remain close: compliant={} stiff={}",
        compliant.mean_mmhg,
        stiff.mean_mmhg
    );
}

/// Verifies three-element characteristic impedance contribution and Snapshot replay on Windkessel.
#[test]
fn windkessel_impedance_and_snapshot_replay() {
    let params = WindkesselParams::try_three_element(1.0, 1.5, 0.06).unwrap();
    let mut sim = Windkessel::try_new(params, 80.0).unwrap();
    sim.apply(WindkesselInput::SetInflowMlPerS(200.0));
    assert!((sim.state().arterial_pressure_mmhg - (80.0 + 0.06 * 200.0)).abs() < 1e-12);

    sim.apply(WindkesselInput::SetCardiacWave(CardiacWave::resting_adult()));
    sim.step(Seconds(0.4));
    let snap = sim.snapshot();
    sim.step(Seconds(0.5));
    let expected = *sim.state();

    sim.restore(&snap);
    sim.step(Seconds(0.5));
    assert_eq!(expected, *sim.state());

    sim.apply(WindkesselInput::SetCompliance(0.8));
    sim.apply(WindkesselInput::SetResistance(1.2));
    sim.apply(WindkesselInput::SetImpedance(0.04));
    assert!((sim.time_constant_s() - 0.96).abs() < 1e-12);
    sim.apply(WindkesselInput::Reset(90.0));
    assert_eq!(sim.state().compliance_pressure_mmhg, 90.0);
}

/// Verifies invalid time constants, volumes, steps, extraction fractions and empty/non-finite inputs return errors.
#[test]
fn invalid_parameters_and_steps_return_errors() {
    assert!(matches!(
        CanonicalHrfParams::try_new(6.0, 16.0, 0.0, 1.0, 6.0, 0.0),
        Err(HemodynamicsError::NonPositiveTimeConstant {
            name: "peak_dispersion_s",
            ..
        })
    ));
    assert!(matches!(
        GammaVariateParams::try_new(-1.0, 0.5, 0.0, 1.0),
        Err(HemodynamicsError::NonPositiveParameter { name: "shape", .. })
    ));
    assert!(matches!(
        build_event_train(
            &[NeuralEvent {
                onset_s: -1.0,
                amplitude: 1.0
            }],
            0.1,
            10.0
        ),
        Err(HemodynamicsError::NegativeParameter {
            name: "onset_s",
            ..
        })
    ));
    assert!(matches!(
        build_block_design(
            &[NeuralBlock {
                onset_s: 0.0,
                duration_s: 2.0,
                amplitude: f64::NAN
            }],
            0.1,
            10.0
        ),
        Err(HemodynamicsError::NonFiniteInput)
    ));
    assert_eq!(
        convolve(&[], &[1.0], 0.1),
        Err(HemodynamicsError::EmptySignal)
    );
    assert!(matches!(
        deconvolve(&[0.0, 0.0], &[0.0, 0.0], 0.1, 0.0),
        Err(HemodynamicsError::SingularSystem)
    ));

    let bad_e0 = BalloonParams {
        e0: 1.0,
        ..BalloonParams::friston_3t()
    };
    assert_eq!(
        Balloon::try_new(bad_e0),
        Err(HemodynamicsError::InvalidExtractionFraction(1.0))
    );

    let mut balloon = Balloon::new();
    assert!(matches!(
        balloon.try_step(Seconds(0.0)),
        Err(HemodynamicsError::NonPositiveStep(_))
    ));
    assert!(matches!(
        balloon.try_step(Seconds(1.0)),
        Err(HemodynamicsError::StepExceedsLimit { .. })
    ));

    assert!(matches!(
        WindkesselParams::try_three_element(1.0, 1.5, -0.1),
        Err(HemodynamicsError::NegativeParameter {
            name: "characteristic_impedance",
            ..
        })
    ));
    assert!(matches!(
        CardiacWave::try_new(72.0, 75.0, 1.0),
        Err(HemodynamicsError::NonPositiveParameter {
            name: "systolic_fraction",
            ..
        })
    ));
    let mut wk = Windkessel::new();
    assert!(matches!(
        wk.try_step(Seconds(10.0)),
        Err(HemodynamicsError::StepExceedsLimit { .. })
    ));

    // Verify Display formatting works cleanly under no_std
    let msg = alloc::format!("{}", HemodynamicsError::NonPositiveStep(-0.5));
    assert!(msg.contains("time step"));
    let _ = vec![0.0_f64];
}

/// Verifies public HRF presets, Balloon stability/BOLD helpers, and Windkessel cardiac-wave helpers directly.
#[test]
fn public_presets_stability_and_cardiac_wave_helpers() {
    let spm = CanonicalHrfParams::spm();
    assert_eq!(spm.peak_shape, 6.0);
    assert_eq!(spm.undershoot_shape, 16.0);
    assert_eq!(spm.ratio, 6.0);

    let cohen = GammaVariateParams::cohen();
    assert_eq!(cohen.shape, 8.6);
    assert!((cohen.dispersion_s - 0.547).abs() < 1e-12);

    let b_params = BalloonParams::friston_3t();
    let b_max_dt = b_params.max_stable_dt();
    assert!(b_max_dt.get() > 0.05 && b_max_dt.get() < 0.1);
    let (k1, k2, k3) = b_params.bold_coefficients();
    assert!(k1 > 2.0 && k2 > 0.0 && (k3 - 0.5).abs() < 1e-12);

    let balloon = Balloon::new();
    assert_eq!(balloon.max_stable_dt(), b_max_dt);
    assert!(balloon.bold_signal(1.0, 1.0).abs() <= 1e-12);
    assert!(balloon.bold_signal(1.12, 0.88) > 0.01);

    let wk_params = WindkesselParams::three_element_compliant();
    let wk_max_dt = wk_params.max_stable_dt();
    assert!((wk_max_dt.get() - 0.25 * wk_params.time_constant_s()).abs() < 1e-12);

    let wave = CardiacWave::resting_adult();
    let period = wave.period_s();
    assert!((period - (60.0 / 72.0)).abs() < 1e-12);
    assert!(wave.flow_ml_per_s(0.1 * period) > 0.0);
    assert_eq!(wave.flow_ml_per_s(0.8 * period), 0.0);

    let wk = Windkessel::try_new(wk_params, 85.0)
        .unwrap()
        .with_cardiac_wave(wave);
    assert_eq!(wk.max_stable_dt(), wk_max_dt);
    assert_eq!(wk.state().compliance_pressure_mmhg, 85.0);
}
