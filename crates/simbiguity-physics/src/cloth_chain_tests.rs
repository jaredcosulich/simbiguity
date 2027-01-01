//! Daniel Bernoulli's hanging chain (1732) acceptance tests for the XPBD
//! rope ([`crate::cloth::Cloth::rope`]).
//!
//! A uniform rope of length `L` pinned at the top and free at the bottom
//! swings in Bessel normal modes `u(z, t) = J₀(2ω√(z/g)) cos(ωt)` with
//! natural frequencies `ωₙ = (j₀,ₙ / 2) √(g/L)` and non-harmonic period
//! ratio `T₁ / T₂ = j₀,₂ / j₀,₁ ≈ 2.295417`.

use crate::cloth::Cloth;
use crate::cloth_scenes::{bernoulli_hanging_chain_period, bessel_j0, seed_hanging_chain_mode};
use simbiguity_math::vec::Vec3;

/// First three positive zeros of the Bessel function `J₀` (Abramowitz &
/// Stegun, Table 9.5).
const J01: f64 = 2.404_825_557_695_773;
const J02: f64 = 5.520_078_110_286_311;
const J03: f64 = 8.653_727_912_911_012;

const G_MAG: f64 = 9.81;
const G: Vec3 = Vec3::new(0.0, -G_MAG, 0.0);
const DT: f64 = 1.0 / 60.0;
const SEED_AMP: f64 = 0.005;

/// Builds a vertical 1D XPBD rope pinned only at the top particle (`0`),
/// with its bottom particle (`segments`) unpinned and zero damping/drag.
fn hanging_chain(segments: usize, length: f64, mass: f64) -> Cloth {
    let mut c = Cloth::rope(
        Vec3::new(0.0, 2.0, 0.0),
        Vec3::new(0.0, 2.0 - length, 0.0),
        length,
        segments,
        mass,
    )
    .expect("vertical rope builds");
    c.unpin(segments).expect("bottom particle unpins");
    c
}

/// Projects the chain's horizontal displacements onto the Bessel mode shape
/// `J₀(bessel_zero · √(z/L))` using the chain's particle masses as weights,
/// isolating the target mode cleanly for higher overtones.
fn mode_projection(cloth: &Cloth, bessel_zero: f64) -> f64 {
    let segments = cloth.constraints.len();
    let mut sum = 0.0;
    for i in 1..=segments {
        let z_frac = (segments - i) as f64 / segments as f64;
        let shape = bessel_j0(bessel_zero * simbiguity_math::float::sqrt(z_frac));
        sum += cloth.masses[i] * cloth.positions[i].x * shape;
    }
    sum
}

/// Steps `cloth` at `DT` until `periods + 1` upward zero crossings of
/// `observable` have been recorded, returning `(mean_period, peak_end_amp)`
/// where `peak_end_amp` is the maximum `|x|` of the free end during the
/// final measured period.
fn measure_period_and_final_amplitude(
    cloth: &mut Cloth,
    periods: usize,
    mut observable: impl FnMut(&Cloth) -> f64,
) -> (f64, f64) {
    let tip = cloth.positions.len() - 1;
    let mut prev_val = observable(cloth);
    let mut prev_t = 0.0;
    let mut crossings = alloc::vec::Vec::with_capacity(periods + 1);
    let mut last_period_peak = 0.0_f64;

    let max_steps = 60 * 30;
    for step in 1..=max_steps {
        cloth.step(DT, G).expect("chain step succeeds");
        let t = step as f64 * DT;
        let val = observable(cloth);
        if crossings.len() == periods {
            let amp = cloth.positions[tip].x.abs();
            if amp > last_period_peak {
                last_period_peak = amp;
            }
        }
        if prev_val < 0.0 && val >= 0.0 {
            let frac = -prev_val / (val - prev_val);
            crossings.push(prev_t + frac * DT);
            if crossings.len() == periods + 1 {
                break;
            }
        }
        prev_val = val;
        prev_t = t;
    }
    assert_eq!(
        crossings.len(),
        periods + 1,
        "expected {} upward crossings, found {}",
        periods + 1,
        crossings.len()
    );
    let mean_period = (crossings[periods] - crossings[0]) / periods as f64;
    (mean_period, last_period_peak)
}

/// Runs a 1 m, 64-link, 1 kg hanging chain seeded in mode 1 (`A = 5 mm`)
/// with `substeps` XPBD substeps per 1/60 s frame over 8 periods, returning
/// `(mean_period, final_tip_amplitude)`.
fn run_mode_1(substeps: u32) -> (f64, f64) {
    let mut c = hanging_chain(64, 1.0, 1.0);
    c.substeps = substeps;
    seed_hanging_chain_mode(&mut c, J01, SEED_AMP);
    let tip = c.positions.len() - 1;
    measure_period_and_final_amplitude(&mut c, 8, |cloth| cloth.positions[tip].x)
}

/// A 1 m, 64-link, 1 kg XPBD rope hung from one end swings in mode 1 at
/// Bernoulli's period `T₁ = 4π √(L/g) / j₀,₁ = 1.668368 s` (required
/// within ±0.5%, target within ±0.05%).
#[test]
fn hanging_chain_first_mode_period_matches_bernoulli() {
    let expected = bernoulli_hanging_chain_period(1.0, G_MAG);
    assert!((expected - 1.668_368).abs() < 1e-6);

    let (measured, _) = run_mode_1(16);
    let rel_err = (measured - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "required ±0.5%: measured {measured:.6} s vs expected {expected:.6} s (rel err {:.4}%)",
        rel_err * 100.0
    );
    assert!(
        rel_err <= 0.0005,
        "target ±0.05%: measured {measured:.6} s vs expected {expected:.6} s (rel err {:.4}%)",
        rel_err * 100.0
    );
}

/// Seeded into its second Bessel normal mode, the 64-link hanging chain
/// oscillates at `T₂ = 4π √(L/g) / j₀,₂ = 0.726825 s` within ±0.5%.
#[test]
fn hanging_chain_second_mode_period_matches_bessel_zero() {
    let expected = 4.0 * core::f64::consts::PI * (1.0 / G_MAG).sqrt() / J02;
    assert!((expected - 0.726_825).abs() < 1e-6);

    let mut c = hanging_chain(64, 1.0, 1.0);
    seed_hanging_chain_mode(&mut c, J02, SEED_AMP);
    let (measured, _) =
        measure_period_and_final_amplitude(&mut c, 8, |cloth| mode_projection(cloth, J02));
    let rel_err = (measured - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "mode 2: measured {measured:.6} s vs expected {expected:.6} s (rel err {:.4}%)",
        rel_err * 100.0
    );
}

/// Seeded into its third Bessel normal mode, the 64-link hanging chain
/// oscillates at `T₃ = 4π √(L/g) / j₀,₃ = 0.463631 s` within ±1%.
#[test]
fn hanging_chain_third_mode_period_matches_bessel_zero() {
    let expected = 4.0 * core::f64::consts::PI * (1.0 / G_MAG).sqrt() / J03;
    assert!((expected - 0.463_631).abs() < 1e-6);

    let mut c = hanging_chain(64, 1.0, 1.0);
    seed_hanging_chain_mode(&mut c, J03, SEED_AMP);
    let (measured, _) =
        measure_period_and_final_amplitude(&mut c, 8, |cloth| mode_projection(cloth, J03));
    let rel_err = (measured - expected).abs() / expected;
    assert!(
        rel_err <= 0.01,
        "mode 3: measured {measured:.6} s vs expected {expected:.6} s (rel err {:.4}%)",
        rel_err * 100.0
    );
}

/// The ratio of mode-1 to mode-2 periods matches `j₀,₂ / j₀,₁ = 2.295417`
/// within ±0.5%, distinguishing a hanging chain from a harmonic string (2.0).
#[test]
fn hanging_chain_mode_ratio_is_not_harmonic() {
    let expected_ratio = J02 / J01;
    assert!((expected_ratio - 2.295_417).abs() < 1e-6);

    let (t1, _) = run_mode_1(16);
    let mut c2 = hanging_chain(64, 1.0, 1.0);
    seed_hanging_chain_mode(&mut c2, J02, SEED_AMP);
    let (t2, _) =
        measure_period_and_final_amplitude(&mut c2, 8, |cloth| mode_projection(cloth, J02));

    let ratio = t1 / t2;
    let rel_err = (ratio - expected_ratio).abs() / expected_ratio;
    assert!(
        rel_err <= 0.005,
        "T1/T2 ratio {ratio:.6} vs expected {expected_ratio:.6} (rel err {:.4}%)",
        rel_err * 100.0
    );
}

/// XPBD dynamics stay substep-independent: mode-1 period at 4 substeps
/// agrees with 16 substeps within ±0.2%.
#[test]
fn hanging_chain_period_does_not_change_with_substeps() {
    let (t_4, _) = run_mode_1(4);
    let (t_16, _) = run_mode_1(16);
    let ratio = t_4 / t_16;
    assert!(
        (ratio - 1.0).abs() <= 0.002,
        "T1(4 substeps)={t_4:.6} s vs T1(16 substeps)={t_16:.6} s (ratio {ratio:.6})"
    );
}

/// With zero damping and drag, the hanging chain retains at least 90% of
/// its initial 5 mm free-end swing amplitude after 8 full periods.
#[test]
fn hanging_chain_keeps_its_swing() {
    let (_, final_amp) = run_mode_1(16);
    let retention = final_amp / SEED_AMP;
    assert!(
        retention >= 0.9,
        "amplitude retention after 8 periods: {retention:.4} (final {final_amp:.6} m / initial {SEED_AMP:.6} m)"
    );
}
