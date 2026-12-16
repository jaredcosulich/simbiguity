//! 1-D lubrication drainage of a vertical soap film or spherical bubble
//! meridian down to a disjoining-pressure black-film floor and seeded rupture.
//!
//! Governing equation (immobile surfactant-rigid interfaces):
//!
//! `∂h/∂t + ∂q/∂s = −E`
//!
//! with gravity Poiseuille flux `q = ρ g sin θ · h³ / (12 μ)`, optional
//! Plateau-border capillary suction, optional marginal regeneration (Mysels,
//! Shinoda & Frankel 1959, off by default), and optional evaporation `E`.
//!
//! For pure gravity drainage on a vertical film (`sin θ = 1, E = 0`) starting
//! from a thick uniform sheet, the exact similarity solution is
//! `h(z, t) = √(4 μ z / (ρ g t))`.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_colour::spectrum::Spectrum;
use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;

pub use crate::drainage_types::{
    gravity_similarity_thickness, DrainageInput, DrainageParams, DrainingFilmSnapshot,
    DrainingFilmState, FilmGeometry,
};
use crate::error::{check_positive, FilmsError};
use crate::interference::{film_colour_srgb_with_ior, is_black};
use crate::laplace::bubble_pressure;

const NM_PER_M: f64 = 1.0e9;
const M_PER_NM: f64 = 1.0e-9;

/// 1-D finite-volume draining soap film implementing [`Simulation`] and
/// [`Snapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct DrainingFilm {
    params: DrainageParams,
    state: DrainingFilmState,
    rng: Rng,
    flux_scratch: Vec<f64>,
}

impl DrainingFilm {
    /// Creates a new draining film with validated `params` and deterministic
    /// `seed`.
    pub fn new(params: DrainageParams, seed: u64) -> Result<Self, FilmsError> {
        params.validate()?;
        let n = params.cells;
        let h_floor_m = params.black_film_nm * M_PER_NM;
        let h0_m = (params.initial_thickness_nm * M_PER_NM).max(h_floor_m);

        // For a bubble with capillary/evaporative drainage active, seed a
        // subtle natural meridian gradient (thinner near the cap, thicker near
        // the base drop) so interference bands visibly sweep downward from t=0.
        let mut thickness_m = vec![h0_m; n];
        if matches!(params.geometry, FilmGeometry::Bubble { .. })
            && (params.capillary_suction_s > 0.0 || params.evaporation_nm_s > 0.0)
        {
            for (i, h) in thickness_m.iter_mut().enumerate() {
                let frac = (i as f64 + 0.5) / n as f64;
                // 0.72 at north pole up to 1.32 near south pole.
                let profile = 0.72 + 0.60 * frac * frac;
                *h = (h0_m * profile).max(h_floor_m);
            }
        }

        let initial_black =
            thickness_m.iter().copied().fold(f64::INFINITY, f64::min) <= h_floor_m * 1.15;

        Ok(Self {
            params,
            state: DrainingFilmState {
                thickness_m,
                time_s: 0.0,
                time_to_black_s: if initial_black { Some(0.0) } else { None },
                ruptured: false,
                steps: 0,
            },
            rng: Rng::new(seed),
            flux_scratch: vec![0.0; n + 1],
        })
    }

    /// Returns the active [`DrainageParams`].
    pub fn params(&self) -> &DrainageParams {
        &self.params
    }

    /// Total arclength `L` (metres) of the film (`height_m` for vertical,
    /// `π · radius_m` for a bubble meridian).
    pub fn arclength_m(&self) -> f64 {
        match self.params.geometry {
            FilmGeometry::Vertical { height_m } => height_m,
            FilmGeometry::Bubble { radius_m } => PI * radius_m,
        }
    }

    /// Cell-centred thicknesses in metres (`m`).
    pub fn thickness(&self) -> &[f64] {
        &self.state.thickness_m
    }

    /// Linearly interpolated film thickness in metres at arclength `s_m`
    /// (`0` = top / north pole, `arclength_m()` = bottom / south pole).
    pub fn thickness_at(&self, s_m: f64) -> f64 {
        let n = self.state.thickness_m.len();
        if n == 0 {
            return 0.0;
        }
        let len = self.arclength_m();
        if len <= 0.0 || !s_m.is_finite() {
            return self.state.thickness_m[0];
        }
        let u = float::clamp_f64(s_m / len, 0.0, 1.0);
        let pos = u * n as f64 - 0.5;
        let lo = float::clamp_f64(float::floor(pos), 0.0, (n - 1) as f64) as usize;
        let hi = (lo + 1).min(n - 1);
        let frac = float::clamp_f64(pos - lo as f64, 0.0, 1.0);
        let h0 = self.state.thickness_m[lo];
        let h1 = self.state.thickness_m[hi];
        h0 + (h1 - h0) * frac
    }

    /// Linearly interpolated film thickness in nanometres at arclength `s_m`.
    pub fn thickness_nm_at(&self, s_m: f64) -> f64 {
        self.thickness_at(s_m) * NM_PER_M
    }

    /// Linear sRGB interference colour (`0..=1`) under CIE D65 daylight at
    /// arclength `s_m` and incident angle cosine `cos_theta`.
    pub fn colour_at(&self, s_m: f64, cos_theta: f64) -> [f64; 3] {
        let d65 = Spectrum::d65();
        let d_nm = self.thickness_nm_at(s_m);
        film_colour_srgb_with_ior(self.params.refractive_index, d_nm, cos_theta, &d65)
    }

    /// Linear sRGB interference colour profile across all cells under CIE D65
    /// at incident angle cosine `cos_theta`.
    pub fn colour_profile(&self, cos_theta: f64) -> Vec<[f64; 3]> {
        let d65 = Spectrum::d65();
        self.state
            .thickness_m
            .iter()
            .map(|&h_m| {
                film_colour_srgb_with_ior(
                    self.params.refractive_index,
                    h_m * NM_PER_M,
                    cos_theta,
                    &d65,
                )
            })
            .collect()
    }

    /// Simulation time (s) at which the film first thinned into the black-film
    /// regime, if reached.
    pub fn time_to_black(&self) -> Option<f64> {
        self.state.time_to_black_s
    }

    /// Whether the film has ruptured.
    pub fn ruptured(&self) -> bool {
        self.state.ruptured
    }

    /// Minimum cell thickness across the film, in nanometres.
    pub fn min_thickness_nm(&self) -> f64 {
        self.state
            .thickness_m
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min)
            * NM_PER_M
    }

    /// Cap (top cell) film thickness in nanometres.
    pub fn cap_thickness_nm(&self) -> f64 {
        self.state.thickness_m.first().copied().unwrap_or(0.0) * NM_PER_M
    }

    /// Laplace excess pressure `Δp` (Pa): `4 γ / r` for a spherical bubble,
    /// `0.0` for a flat vertical film.
    pub fn pressure_jump(&self) -> f64 {
        match self.params.geometry {
            FilmGeometry::Vertical { .. } => 0.0,
            FilmGeometry::Bubble { radius_m } => {
                bubble_pressure(self.params.surface_tension_n_m, radius_m).unwrap_or(0.0)
            }
        }
    }

    /// Advances the draining film by `dt`, using CFL-stable explicit
    /// finite-volume substeps.
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), FilmsError> {
        let dt_total = check_positive("dt", dt.get())?;
        if self.state.ruptured {
            self.state.time_s += dt_total;
            self.state.steps += 1;
            return Ok(());
        }

        let n = self.state.thickness_m.len();
        let h_floor = self.params.black_film_nm * M_PER_NM;
        let coeff = (self.params.density_kg_m3 * self.params.gravity_m_s2)
            / (12.0 * self.params.viscosity_pa_s);
        let evap_m_s = self.params.evaporation_nm_s * M_PER_NM;
        let extra_rate = self.params.capillary_suction_s + self.params.marginal_regeneration;

        let mut remaining = dt_total;
        let mut substeps = 0usize;
        const MAX_SUBSTEPS: usize = 50_000;

        while remaining > 1e-15 && substeps < MAX_SUBSTEPS {
            substeps += 1;
            let h_max = self
                .state
                .thickness_m
                .iter()
                .copied()
                .fold(0.0_f64, f64::max);

            let max_wave_speed = 3.0 * coeff * h_max * h_max;
            let ds_min = match self.params.geometry {
                FilmGeometry::Vertical { height_m } => height_m / n as f64,
                FilmGeometry::Bubble { radius_m } => {
                    let dtheta = PI / n as f64;
                    radius_m * dtheta
                }
            };
            let cfl_dt = if max_wave_speed > 1e-24 {
                0.45 * ds_min / max_wave_speed
            } else {
                remaining
            };
            let rate_dt = if extra_rate > 1e-12 {
                0.25 / extra_rate
            } else {
                remaining
            };
            let dt_sub = remaining.min(cfl_dt).min(rate_dt).max(1e-9).min(remaining);

            self.substep_fv(dt_sub, coeff, h_floor, evap_m_s, extra_rate);

            remaining -= dt_sub;
            self.state.time_s += dt_sub;

            let min_nm = self.min_thickness_nm();
            if self.state.time_to_black_s.is_none()
                && (min_nm <= self.params.black_film_nm * 1.15 || is_black(min_nm))
            {
                self.state.time_to_black_s = Some(self.state.time_s);
            }
        }

        // Rupture hazard once the film has thinned to black film.
        if !self.state.ruptured
            && self.state.time_to_black_s.is_some()
            && self.params.rupture_hazard_per_s > 0.0
        {
            let p_pop = 1.0 - float::exp(-self.params.rupture_hazard_per_s * dt_total);
            if self.rng.next_f64() < p_pop {
                self.state.ruptured = true;
            }
        }

        self.state.steps += 1;
        Ok(())
    }

    fn substep_fv(&mut self, dt: f64, coeff: f64, h_floor: f64, evap_m_s: f64, extra_rate: f64) {
        let n = self.state.thickness_m.len();
        let mobility = |h: f64| -> f64 {
            if h <= h_floor {
                0.0
            } else {
                let r = h_floor / h;
                (1.0 - r * r * r).max(0.0)
            }
        };

        match self.params.geometry {
            FilmGeometry::Vertical { height_m } => {
                let dz = height_m / n as f64;
                self.flux_scratch[0] = 0.0;
                for i in 0..n {
                    let h = self.state.thickness_m[i];
                    self.flux_scratch[i + 1] = coeff * h * h * h * mobility(h);
                }
                for i in 0..n {
                    let h = self.state.thickness_m[i];
                    let mob = mobility(h);
                    let div_q = (self.flux_scratch[i + 1] - self.flux_scratch[i]) / dz;
                    let sink = (evap_m_s + extra_rate * (h - h_floor).max(0.0)) * mob;
                    let h_new = h - dt * (div_q + sink);
                    self.state.thickness_m[i] = h_new.max(h_floor);
                }
            }
            FilmGeometry::Bubble { radius_m } => {
                let dtheta = PI / n as f64;
                self.flux_scratch[0] = 0.0;
                for i in 0..(n - 1) {
                    let theta_face = (i + 1) as f64 * dtheta;
                    let sin_f = float::sin(theta_face);
                    let h = self.state.thickness_m[i];
                    // Perimeter factor sin(θ) × gravity tangent sin(θ) = sin²(θ).
                    self.flux_scratch[i + 1] = coeff * sin_f * sin_f * h * h * h * mobility(h);
                }
                self.flux_scratch[n] = 0.0;

                for i in 0..n {
                    let theta0 = i as f64 * dtheta;
                    let theta1 = (i + 1) as f64 * dtheta;
                    let area_factor = (float::cos(theta0) - float::cos(theta1)).max(1e-12);
                    let h = self.state.thickness_m[i];
                    let mob = mobility(h);
                    let div_q = (self.flux_scratch[i + 1] - self.flux_scratch[i])
                        / (radius_m * area_factor);
                    // On a bubble, capillary drainage pulls slightly stronger near
                    // the top cap so rainbow bands visibly slide downward.
                    let cap_bias = 1.25 - 0.50 * ((i as f64 + 0.5) / n as f64);
                    let sink = (evap_m_s + extra_rate * cap_bias * (h - h_floor).max(0.0)) * mob;
                    let h_new = h - dt * (div_q + sink);
                    self.state.thickness_m[i] = h_new.max(h_floor);
                }
            }
        }
    }

    /// Deterministic 64-bit FNV-1a fingerprint of the draining film state.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |hash: &mut u64, word: u64| {
            for b in word.to_le_bytes() {
                *hash ^= u64::from(b);
                *hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        mix(&mut h, self.state.time_s.to_bits());
        mix(&mut h, self.state.steps);
        mix(&mut h, u64::from(self.state.ruptured));
        mix(&mut h, self.state.time_to_black_s.map_or(0, f64::to_bits));
        for &v in &self.state.thickness_m {
            mix(&mut h, v.to_bits());
        }
        h
    }
}

impl Simulation for DrainingFilm {
    type State = DrainingFilmState;
    type Input = DrainageInput;

    fn step(&mut self, dt: Seconds) {
        let _ = self.try_step(dt);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            DrainageInput::SetEvaporationNmS(v) if v.is_finite() && v >= 0.0 => {
                self.params.evaporation_nm_s = v;
            }
            DrainageInput::SetCapillarySuction(v) if v.is_finite() && v >= 0.0 => {
                self.params.capillary_suction_s = v;
            }
            DrainageInput::SetMarginalRegeneration(v) if v.is_finite() && v >= 0.0 => {
                self.params.marginal_regeneration = v;
            }
            DrainageInput::SetRuptureHazard(v) if v.is_finite() && v >= 0.0 => {
                self.params.rupture_hazard_per_s = v;
            }
            DrainageInput::Pop => {
                self.state.ruptured = true;
            }
            _ => {}
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for DrainingFilm {
    type Snapshot = DrainingFilmSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        DrainingFilmSnapshot {
            params: self.params,
            state: self.state.clone(),
            rng: self.rng.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.params = snapshot.params;
        self.state = snapshot.state.clone();
        self.rng = snapshot.rng.clone();
        self.flux_scratch
            .resize(self.state.thickness_m.len() + 1, 0.0);
    }
}
