//! Compartmental cable model for passive dendrites and active axons.
//!
//! A cylinder of membrane divided into `N` compartments coupled by axial
//! cytoplasmic resistance `R_i` obeys the discrete cable equation:
//!
//! ```text
//!   C_m,j * dV_j/dt = sum_{k in neighbours(j)} g_{j,k} * (V_k - V_j)
//!                     - I_ion,j(V_j, m_j, h_j, n_j) + I_ext,j
//! ```
//!
//! where `g_{j,k} = 1000 / (A_j * R_{j,k})` (mS/cm²), `A_j = pi * d_j * dx_j`
//! is the membrane area of compartment `j` (cm²), and
//! `R_{j,k} = R_{a,j}^half + R_{a,k}^half` is the axial resistance (Ω) between
//! adjacent compartment centres.
//!
//! Each step advances gating variables with Rush–Larsen exponential Euler and
//! solves the coupled membrane voltage equation implicitly with backward Euler
//! using the `O(N)` tridiagonal Thomas algorithm. Because the resulting matrix
//! is strictly diagonally dominant, diffusion along the cable is unconditionally
//! stable even across sharp transitions between tiny active nodes of Ranvier
//! and long passive myelinated internodes.

pub use crate::cable_theory::{
    finite_sealed_input_resistance_mohm, semi_infinite_charging_fraction,
    semi_infinite_input_resistance_mohm,
};
pub use crate::compartment::{CompartmentKind, CompartmentSpec};
use crate::error::NeuronError;
use crate::hh::{
    alpha_h, alpha_m, alpha_n, beta_h, beta_m, beta_n, rush_larsen, steady_state_gates,
    temperature_factor, HhParams,
};
use crate::tridiagonal::solve_tridiagonal_with_scratch;
pub use crate::tridiagonal::{length_constant_mm, solve_tridiagonal};
use alloc::vec;
use alloc::vec::Vec;
use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::float;

/// Observable state of a [`Compartmental`] cable.
#[derive(Debug, Clone, PartialEq)]
pub struct CompartmentalState {
    /// Elapsed simulation time in ms.
    pub time_ms: f64,
    /// Membrane potential per compartment in mV.
    pub voltages_mv: Vec<f64>,
    /// Sodium activation gate `m` per compartment (`0.0` on passive compartments).
    pub m: Vec<f64>,
    /// Sodium inactivation gate `h` per compartment (`0.0` on passive compartments).
    pub h: Vec<f64>,
    /// Potassium activation gate `n` per compartment (`0.0` on passive compartments).
    pub n: Vec<f64>,
    /// Total transmembrane current density `I_m = C_m dV/dt + I_ion` per
    /// compartment in µA/cm² (outward positive).
    pub membrane_currents_ua_per_cm2: Vec<f64>,
    /// Total transmembrane current per compartment in µA (`I_m * A_j`).
    pub membrane_currents_ua: Vec<f64>,
    /// Axial current flowing from compartment `j` to `j + 1` in µA
    /// (`G_{j,j+1} * (V_j - V_{j+1})`), length `N - 1`.
    pub axial_currents_ua: Vec<f64>,
    /// Centre position of each compartment along the cable in mm.
    pub positions_mm: Vec<f64>,
}

/// Inputs applied to a [`Compartmental`] cable between steps.
#[derive(Debug, Clone, PartialEq)]
pub enum CompartmentalInput {
    /// Set external current density (µA/cm²) on one compartment.
    SetCurrentDensity {
        /// Target compartment index.
        compartment: usize,
        /// Current density in µA/cm² (depolarising positive).
        current_ua_per_cm2: f64,
    },
    /// Set point-electrode current (nA) injected into one compartment.
    SetCurrentNa {
        /// Target compartment index.
        compartment: usize,
        /// Current in nA (depolarising positive).
        current_na: f64,
    },
    /// Clear all external currents across the cable.
    ClearCurrents,
    /// Update temperature (°C) on every active compartment.
    SetTemperatureC(f64),
}

/// A 1D chain of passive and/or active Hodgkin–Huxley compartments.
///
/// Implements [`Simulation`] and [`Snapshot`]. Also exposes membrane currents,
/// axial currents, and current dipoles (`A·m`) per segment so external code
/// can feed them straight to `simbiguity-bioelectric`.
#[derive(Debug, Clone)]
pub struct Compartmental {
    specs: Vec<CompartmentSpec>,
    areas_cm2: Vec<f64>,
    /// Inter-compartment axial conductance `G_{j,j+1}` in mS, length `N - 1`.
    axial_g_ms: Vec<f64>,
    /// Coupling `g_{j, j-1}` in mS/cm², length `N` (`0.0` at `j = 0`).
    g_left_ms_per_cm2: Vec<f64>,
    /// Coupling `g_{j, j+1}` in mS/cm², length `N` (`0.0` at `j = N - 1`).
    g_right_ms_per_cm2: Vec<f64>,
    /// Applied external current density (µA/cm²) per compartment.
    ext_density_ua_per_cm2: Vec<f64>,
    /// Applied point-electrode current (nA) per compartment.
    ext_current_na: Vec<f64>,
    state: CompartmentalState,
    // Pre-allocated Thomas solver scratch buffers for zero-alloc stepping.
    lower: Vec<f64>,
    diag: Vec<f64>,
    upper: Vec<f64>,
    rhs: Vec<f64>,
    v_next: Vec<f64>,
    c_prime: Vec<f64>,
    d_prime: Vec<f64>,
}

impl Compartmental {
    /// Builds a compartmental cable from a slice of compartment specifications.
    pub fn try_new(specs: Vec<CompartmentSpec>) -> Result<Self, NeuronError> {
        if specs.is_empty() {
            return Err(NeuronError::EmptyCable);
        }
        for s in &specs {
            s.validate()?;
        }

        let n = specs.len();
        let mut areas_cm2 = Vec::with_capacity(n);
        let mut positions_mm = Vec::with_capacity(n);
        let mut x_um = 0.0;
        let mut voltages_mv = Vec::with_capacity(n);
        let mut m = Vec::with_capacity(n);
        let mut h = Vec::with_capacity(n);
        let mut n_gate = Vec::with_capacity(n);

        for s in &specs {
            areas_cm2.push(s.area_cm2());
            positions_mm.push((x_um + 0.5 * s.length_um) * 1e-3);
            x_um += s.length_um;
            match s.kind {
                CompartmentKind::Passive { e_rest_mv, .. } => {
                    voltages_mv.push(e_rest_mv);
                    m.push(0.0);
                    h.push(0.0);
                    n_gate.push(0.0);
                }
                CompartmentKind::Active(_) => {
                    let v0 = -65.0;
                    let (m0, h0, n0) = steady_state_gates(v0);
                    voltages_mv.push(v0);
                    m.push(m0);
                    h.push(h0);
                    n_gate.push(n0);
                }
            }
        }

        let mut axial_g_ms = Vec::with_capacity(n.saturating_sub(1));
        for j in 0..n.saturating_sub(1) {
            let r_ohm =
                specs[j].half_axial_resistance_ohm() + specs[j + 1].half_axial_resistance_ohm();
            axial_g_ms.push(1000.0 / r_ohm);
        }

        let mut g_left_ms_per_cm2 = vec![0.0; n];
        let mut g_right_ms_per_cm2 = vec![0.0; n];
        for j in 0..n {
            if j > 0 {
                g_left_ms_per_cm2[j] = axial_g_ms[j - 1] / areas_cm2[j];
            }
            if j + 1 < n {
                g_right_ms_per_cm2[j] = axial_g_ms[j] / areas_cm2[j];
            }
        }

        let state = CompartmentalState {
            time_ms: 0.0,
            voltages_mv,
            m,
            h,
            n: n_gate,
            membrane_currents_ua_per_cm2: vec![0.0; n],
            membrane_currents_ua: vec![0.0; n],
            axial_currents_ua: vec![0.0; n.saturating_sub(1)],
            positions_mm,
        };

        Ok(Self {
            specs,
            areas_cm2,
            axial_g_ms,
            g_left_ms_per_cm2,
            g_right_ms_per_cm2,
            ext_density_ua_per_cm2: vec![0.0; n],
            ext_current_na: vec![0.0; n],
            state,
            lower: vec![0.0; n],
            diag: vec![0.0; n],
            upper: vec![0.0; n],
            rhs: vec![0.0; n],
            v_next: vec![0.0; n],
            c_prime: vec![0.0; n],
            d_prime: vec![0.0; n],
        })
    }

    /// Convenience constructor for a uniform passive dendrite or cable.
    pub fn try_passive_uniform(
        count: usize,
        compartment_length_um: f64,
        diameter_um: f64,
        r_m_ohm_cm2: f64,
        r_i_ohm_cm: f64,
        c_m_uf_per_cm2: f64,
        e_rest_mv: f64,
    ) -> Result<Self, NeuronError> {
        if count == 0 {
            return Err(NeuronError::EmptyCable);
        }
        let spec = CompartmentSpec::passive(
            compartment_length_um,
            diameter_um,
            r_i_ohm_cm,
            c_m_uf_per_cm2,
            r_m_ohm_cm2,
            e_rest_mv,
        );
        Self::try_new(vec![spec; count])
    }

    /// Convenience constructor for a uniform active Hodgkin–Huxley axon.
    pub fn try_active_uniform(
        count: usize,
        compartment_length_um: f64,
        diameter_um: f64,
        r_i_ohm_cm: f64,
        hh: HhParams,
    ) -> Result<Self, NeuronError> {
        if count == 0 {
            return Err(NeuronError::EmptyCable);
        }
        let spec = CompartmentSpec::active(compartment_length_um, diameter_um, r_i_ohm_cm, hh);
        Self::try_new(vec![spec; count])
    }

    /// Number of compartments in the chain.
    pub fn len(&self) -> usize {
        self.specs.len()
    }

    /// Returns `true` if the cable has zero compartments (never true for a
    /// constructed cable, provided for Clippy completeness).
    pub fn is_empty(&self) -> bool {
        self.specs.is_empty()
    }

    /// Specifications of every compartment.
    pub fn specs(&self) -> &[CompartmentSpec] {
        &self.specs
    }

    /// Total physical length of the cable in mm.
    pub fn total_length_mm(&self) -> f64 {
        let sum_um: f64 = self.specs.iter().map(|s| s.length_um).sum();
        sum_um * 1e-3
    }

    /// Recommended maximum integration step in ms for this cable (the smallest
    /// limit across active compartments, or `1.0 ms` for a purely passive cable).
    pub fn max_stable_dt_ms(&self) -> f64 {
        let mut limit = 1.0_f64;
        for s in &self.specs {
            if let CompartmentKind::Active(hh) = s.kind {
                let l = hh.max_stable_dt_ms();
                if l < limit {
                    limit = l;
                }
            }
        }
        limit
    }

    /// Axial current dipole moment `p_j = I_ax,j * dx_j` in `A·m` for each
    /// inter-compartment junction `j -> j + 1`, ready to pass to
    /// `simbiguity-bioelectric::CurrentDipole`.
    pub fn current_dipoles_am(&self) -> Vec<f64> {
        let n = self.state.axial_currents_ua.len();
        let mut out = Vec::with_capacity(n);
        for j in 0..n {
            let dx_m = (self.state.positions_mm[j + 1] - self.state.positions_mm[j]) * 1e-3;
            let i_amp = self.state.axial_currents_ua[j] * 1e-6;
            out.push(i_amp * dx_m);
        }
        out
    }

    /// Advances the cable by `dt_ms` milliseconds, rejecting non-positive or
    /// unstable step sizes.
    pub fn try_step_ms(&mut self, dt_ms: f64) -> Result<(), NeuronError> {
        if !dt_ms.is_finite() || dt_ms <= 0.0 {
            return Err(NeuronError::NonPositiveStep(dt_ms));
        }
        let max_dt = self.max_stable_dt_ms();
        if dt_ms > max_dt {
            return Err(NeuronError::UnstableStep {
                dt_ms,
                max_dt_ms: max_dt,
            });
        }
        self.substep_ms(dt_ms)?;
        Ok(())
    }

    /// Advances the cable by `dt_ms` milliseconds, subdividing automatically
    /// if `dt_ms` exceeds [`Self::max_stable_dt_ms`].
    pub(crate) fn step_ms_unchecked(&mut self, dt_ms: f64) {
        if !dt_ms.is_finite() || dt_ms <= 0.0 {
            return;
        }
        let max_dt = self.max_stable_dt_ms();
        let substeps = if dt_ms > max_dt {
            (float::floor(dt_ms / max_dt) as usize) + 1
        } else {
            1
        };
        let sub_dt = dt_ms / (substeps as f64);
        for _ in 0..substeps {
            let _ = self.substep_ms(sub_dt);
        }
    }

    fn substep_ms(&mut self, dt_ms: f64) -> Result<(), NeuronError> {
        let n = self.specs.len();
        for j in 0..n {
            let v = self.state.voltages_mv[j];
            let spec = &self.specs[j];
            let (g_ion, i_eq) = match spec.kind {
                CompartmentKind::Passive {
                    r_m_ohm_cm2,
                    e_rest_mv,
                } => {
                    let g_m = 1000.0 / r_m_ohm_cm2; // mS/cm^2
                    (g_m, g_m * e_rest_mv)
                }
                CompartmentKind::Active(hh) => {
                    let phi = temperature_factor(hh.temperature_c);
                    let m = rush_larsen(self.state.m[j], alpha_m(v), beta_m(v), phi, dt_ms);
                    let h = rush_larsen(self.state.h[j], alpha_h(v), beta_h(v), phi, dt_ms);
                    let n_g = rush_larsen(self.state.n[j], alpha_n(v), beta_n(v), phi, dt_ms);
                    self.state.m[j] = m;
                    self.state.h[j] = h;
                    self.state.n[j] = n_g;

                    let g_na = hh.g_na_ms_per_cm2 * m * m * m * h;
                    let n2 = n_g * n_g;
                    let g_k = hh.g_k_ms_per_cm2 * n2 * n2;
                    let g_l = hh.g_l_ms_per_cm2;
                    (
                        g_na + g_k + g_l,
                        g_na * hh.e_na_mv + g_k * hh.e_k_mv + g_l * hh.e_l_mv,
                    )
                }
            };

            let c_over_dt = spec.c_m_uf_per_cm2 / dt_ms;
            let gl = self.g_left_ms_per_cm2[j];
            let gr = self.g_right_ms_per_cm2[j];
            // 1 nA = 1e-3 uA, so point current density is (i_na * 1e-3) / area_cm2.
            let i_ext = self.ext_density_ua_per_cm2[j]
                + (self.ext_current_na[j] * 1e-3) / self.areas_cm2[j];

            self.lower[j] = -gl;
            self.upper[j] = -gr;
            self.diag[j] = c_over_dt + g_ion + gl + gr;
            self.rhs[j] = c_over_dt * v + i_eq + i_ext;
        }

        solve_tridiagonal_with_scratch(
            &self.lower,
            &self.diag,
            &self.upper,
            &self.rhs,
            &mut self.v_next,
            &mut self.c_prime,
            &mut self.d_prime,
        )?;

        // Record transmembrane and axial currents for observability and bioelectric coupling.
        for j in 0..n {
            let v_old = self.state.voltages_mv[j];
            let v_new = self.v_next[j];
            let spec = &self.specs[j];
            let i_cap = spec.c_m_uf_per_cm2 * (v_new - v_old) / dt_ms;
            let i_ion = match spec.kind {
                CompartmentKind::Passive {
                    r_m_ohm_cm2,
                    e_rest_mv,
                } => (1000.0 / r_m_ohm_cm2) * (v_new - e_rest_mv),
                CompartmentKind::Active(hh) => {
                    let m = self.state.m[j];
                    let h = self.state.h[j];
                    let n_g = self.state.n[j];
                    let g_na = hh.g_na_ms_per_cm2 * m * m * m * h;
                    let n2 = n_g * n_g;
                    let g_k = hh.g_k_ms_per_cm2 * n2 * n2;
                    g_na * (v_new - hh.e_na_mv)
                        + g_k * (v_new - hh.e_k_mv)
                        + hh.g_l_ms_per_cm2 * (v_new - hh.e_l_mv)
                }
            };
            let i_m_density = i_cap + i_ion;
            self.state.voltages_mv[j] = v_new;
            self.state.membrane_currents_ua_per_cm2[j] = i_m_density;
            self.state.membrane_currents_ua[j] = i_m_density * self.areas_cm2[j];
        }
        for j in 0..n.saturating_sub(1) {
            self.state.axial_currents_ua[j] =
                self.axial_g_ms[j] * (self.state.voltages_mv[j] - self.state.voltages_mv[j + 1]);
        }
        self.state.time_ms += dt_ms;
        Ok(())
    }
}

impl Simulation for Compartmental {
    type State = CompartmentalState;
    type Input = CompartmentalInput;

    fn step(&mut self, dt: Seconds) {
        self.step_ms_unchecked(dt.get() * 1000.0);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            CompartmentalInput::SetCurrentDensity {
                compartment,
                current_ua_per_cm2,
            } => {
                if compartment < self.ext_density_ua_per_cm2.len() && current_ua_per_cm2.is_finite()
                {
                    self.ext_density_ua_per_cm2[compartment] = current_ua_per_cm2;
                }
            }
            CompartmentalInput::SetCurrentNa {
                compartment,
                current_na,
            } => {
                if compartment < self.ext_current_na.len() && current_na.is_finite() {
                    self.ext_current_na[compartment] = current_na;
                }
            }
            CompartmentalInput::ClearCurrents => {
                self.ext_density_ua_per_cm2.fill(0.0);
                self.ext_current_na.fill(0.0);
            }
            CompartmentalInput::SetTemperatureC(temp_c) if temp_c.is_finite() => {
                for spec in &mut self.specs {
                    if let CompartmentKind::Active(ref mut hh) = spec.kind {
                        hh.temperature_c = temp_c;
                    }
                }
            }
            _ => {}
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Compartmental {
    type Snapshot = Self;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// For a passive cylinder with d = 1 µm, R_m = 20 000 Ω·cm², and
    /// R_i = 100 Ω·cm, the length constant is lambda = sqrt(d*R_m / (4*R_i)) =
    /// 0.7071 mm, and the simulated steady-state electrotonic voltage falls to
    /// 1/e of its value at the injection site over one length constant (±1%).
    #[test]
    fn passive_cable_length_constant() {
        let d_um = 1.0;
        let r_m = 20_000.0;
        let r_i = 100.0;
        let lambda_mm = length_constant_mm(d_um, r_m, r_i).expect("valid params");
        let expected_lambda = core::f64::consts::FRAC_1_SQRT_2;
        assert!(
            float::abs(lambda_mm - expected_lambda) < 1e-5,
            "analytic lambda should be 0.7071 mm, got {lambda_mm}"
        );

        // Long passive cable (8 * lambda ≈ 5.66 mm) so the far sealed end has
        // negligible reflection (< 1e-4) at x = lambda.
        let dx_um = 20.0; // 0.02 mm ≈ lambda / 35
        let n = 300; // 6.0 mm total
        let mut cable =
            Compartmental::try_passive_uniform(n, dx_um, d_um, r_m, r_i, 1.0, -65.0).expect("ok");

        // Inject steady current at compartment 0 and run 10 * tau_m (tau_m = 20 ms -> 200 ms).
        cable.apply(CompartmentalInput::SetCurrentNa {
            compartment: 0,
            current_na: 0.05,
        });
        for _ in 0..400 {
            cable.try_step_ms(0.5).expect("stable");
        }

        let dv0 = cable.state().voltages_mv[0] - (-65.0);
        let target = dv0 / float::exp(1.0);

        // Find distance from compartment 0 where dV crosses dv0 / e by linear interpolation.
        let x0 = cable.state().positions_mm[0];
        let mut measured_lambda_mm = None;
        for j in 0..n - 1 {
            let dv_a = cable.state().voltages_mv[j] - (-65.0);
            let dv_b = cable.state().voltages_mv[j + 1] - (-65.0);
            if dv_a >= target && dv_b <= target {
                let frac = (dv_a - target) / (dv_a - dv_b);
                let xa = cable.state().positions_mm[j];
                let xb = cable.state().positions_mm[j + 1];
                measured_lambda_mm = Some((xa + frac * (xb - xa)) - x0);
                break;
            }
        }
        let measured = measured_lambda_mm.expect("voltage must decay past 1/e");
        let rel_err = float::abs(measured - 0.707) / 0.707;
        assert!(
            rel_err <= 0.01,
            "expected length constant 0.707 mm (±1%), measured {measured:.4} mm (err {:.2}%)",
            rel_err * 100.0
        );
    }

    /// The Thomas tridiagonal solver reproduces an exact hand-computed 4x4
    /// diagonally dominant linear system to machine precision.
    #[test]
    fn thomas_solver_matches_hand_computed_system() {
        let lower = [0.0, -1.0, -1.0, -1.0];
        let diag = [4.0, 4.0, 4.0, 4.0];
        let upper = [-1.0, -1.0, -1.0, 0.0];
        // True solution x = [1, 2, 3, 4] -> rhs = [2, 4, 6, 13]
        let rhs = [2.0, 4.0, 6.0, 13.0];
        let mut out = [0.0; 4];
        solve_tridiagonal(&lower, &diag, &upper, &rhs, &mut out).expect("nonsingular");
        for (i, expected) in [1.0, 2.0, 3.0, 4.0].iter().enumerate() {
            assert!(
                float::abs(out[i] - expected) < 1e-12,
                "out[{i}] = {}, expected {expected}",
                out[i]
            );
        }
    }

    /// Transmembrane and axial currents satisfy Kirchhoff's current law at
    /// steady state (sum of membrane currents equals injected current) and
    /// produce non-zero current dipoles in A·m for bioelectric coupling.
    #[test]
    fn cable_conserves_current_and_reports_dipoles() {
        let mut cable =
            Compartmental::try_passive_uniform(20, 50.0, 2.0, 10_000.0, 100.0, 1.0, -65.0)
                .expect("valid");
        let inject_na = 0.2;
        cable.apply(CompartmentalInput::SetCurrentNa {
            compartment: 0,
            current_na: inject_na,
        });
        for _ in 0..400 {
            cable.try_step_ms(0.5).expect("stable");
        }
        let sum_i_m_ua: f64 = cable.state().membrane_currents_ua.iter().sum();
        let expected_ua = inject_na * 1e-3;
        assert!(
            float::abs(sum_i_m_ua - expected_ua) / expected_ua < 1e-3,
            "KCL: sum(I_m) = {sum_i_m_ua} uA, expected {expected_ua} uA"
        );
        let dipoles = cable.current_dipoles_am();
        assert_eq!(dipoles.len(), 19);
        assert!(dipoles[0] > 0.0);
        assert!(dipoles[0] > dipoles[18]);
    }

    /// Active uniform cable constructor exposes specs, total length, and Q10-scaled max stable dt.
    #[test]
    fn active_uniform_cable_exposes_specs_length_and_dt_limit() {
        let hh = HhParams::squid_1952().at_temperature(16.3);
        let cable = Compartmental::try_active_uniform(10, 200.0, 476.0, 35.4, hh).expect("valid");
        assert_eq!(cable.specs().len(), 10);
        assert!(float::abs(cable.total_length_mm() - 2.0) < 1e-12);
        assert!(float::abs(cable.max_stable_dt_ms() - hh.max_stable_dt_ms()) < 1e-12);
    }
}
