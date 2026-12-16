//! Altitude-stratified auroral spectral emission and collisional quenching.
//!
//! Precipitating magnetospheric electrons lose energy in the polar
//! thermosphere (85–350 km) following a Chapman energy-deposition profile whose
//! penetration depth depends on the characteristic electron energy `E0` (keV).
//! Excited atmospheric species emit three iconic auroral lines:
//!
//! - **557.7 nm green** — atomic oxygen `O(¹S → ¹D)`, radiative lifetime
//!   `tau = 0.74 s`, peaking near 105–125 km.
//! - **630.0 nm crimson** — forbidden atomic oxygen `O(¹D → ³P)`, radiative
//!   lifetime `tau = 110 s`, collisionally quenched by `N2` below ~180 km so it
//!   glows high up at 210–280 km.
//! - **427.8 nm violet-blue** — molecular nitrogen `N2+ 1NG (0, 1)`, prompt
//!   (`tau ~ 65 ns`), forming vivid lower fringes around 90–105 km during
//!   energetic substorms.

use simbiguity_math::float;

use crate::error::AuroraError;

/// Atomic oxygen green auroral line wavelength in nanometres (`O(¹S → ¹D)`).
pub const LAMBDA_O_GREEN_NM: f64 = 557.7;

/// Atomic oxygen crimson forbidden line wavelength in nanometres (`O(¹D → ³P)`).
pub const LAMBDA_O_RED_NM: f64 = 630.0;

/// Molecular nitrogen first-negative band wavelength in nanometres (`N2+ 1NG`).
pub const LAMBDA_N2_VIOLET_NM: f64 = 427.8;

/// Radiative lifetime of `O(¹S)` (557.7 nm green) in seconds.
pub const TAU_O_GREEN_S: f64 = 0.74;

/// Radiative lifetime of `O(¹D)` (630.0 nm red) in seconds.
pub const TAU_O_RED_S: f64 = 110.0;

/// Radiative lifetime of `N2+` first-negative band (427.8 nm violet) in seconds.
pub const TAU_N2_VIOLET_S: f64 = 6.5e-8;

/// Einstein A-coefficient for 557.7 nm (`1 / tau`, `s⁻¹`).
const A_GREEN: f64 = 1.0 / TAU_O_GREEN_S;

/// Einstein A-coefficient for 630.0 nm (`1 / tau`, `s⁻¹`).
const A_RED: f64 = 1.0 / TAU_O_RED_S;

/// Collisional quenching rate of `O(¹D)` by `N2` (`m³ s⁻¹`), calibrated so
/// `O(¹D)` 630.0 nm is strongly quenched below ~180 km and peaks at 230–265 km.
const KQ_RED_N2: f64 = 1.6e-18;

/// Effective collisional quenching rate of `O(¹S)` by lower-thermosphere
/// molecular species (`m³ s⁻¹`).
const KQ_GREEN_MOL: f64 = 3.2e-19;

/// Spectral volume emission rates at one altitude in the thermosphere.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EmissionSample {
    /// Altitude above mean sea level (km).
    pub altitude_km: f64,
    /// Normalized electron energy deposition rate (relative to flux).
    pub deposition: f64,
    /// Atomic oxygen 557.7 nm green volume emission rate (arbitrary physical units, proportional to kR/km).
    pub green_5577: f64,
    /// Atomic oxygen 630.0 nm crimson volume emission rate (same units).
    pub red_6300: f64,
    /// Molecular nitrogen 427.8 nm violet volume emission rate (same units).
    pub violet_4278: f64,
    /// Collisional quenching survival fraction for 630.0 nm in `(0, 1]`.
    pub red_survival: f64,
    /// Collisional quenching survival fraction for 557.7 nm in `(0, 1]`.
    pub green_survival: f64,
}

/// Thermospheric densities (`m⁻³`) at a given altitude.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThermosphereDensity {
    /// Molecular nitrogen `N2` number density (`m⁻³`).
    pub n2_m3: f64,
    /// Atomic oxygen `O` number density (`m⁻³`).
    pub o_m3: f64,
    /// Local pressure scale height for `N2` (km).
    pub scale_height_n2_km: f64,
}

/// Parameterized auroral emission model driven by geomagnetic `kp` (`0..=9`)
/// and characteristic precipitating electron energy `energy_kev` (`0.2..=25.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EmissionModel {
    /// Geomagnetic Kp index (`0..=9`).
    pub kp_index: f64,
    /// Characteristic electron energy `E0` in keV (`0.2..=25.0`).
    pub electron_energy_kev: f64,
}

impl Default for EmissionModel {
    fn default() -> Self {
        Self {
            kp_index: 2.0,
            electron_energy_kev: 2.5,
        }
    }
}

impl EmissionModel {
    /// Constructs a validated emission model for `(kp_index, electron_energy_kev)`.
    pub fn new(kp_index: f64, electron_energy_kev: f64) -> Result<Self, AuroraError> {
        if !(kp_index.is_finite() && (0.0..=9.0).contains(&kp_index)) {
            return Err(AuroraError::InvalidParameter {
                name: "kp_index",
                reason: "must be finite and in [0, 9]",
            });
        }
        if !(electron_energy_kev.is_finite() && (0.2..=25.0).contains(&electron_energy_kev)) {
            return Err(AuroraError::InvalidParameter {
                name: "electron_energy_kev",
                reason: "must be finite and in [0.2, 25.0] keV",
            });
        }
        Ok(Self {
            kp_index,
            electron_energy_kev,
        })
    }

    /// Evaluates simplified polar thermosphere `N2` and `O` number densities
    /// (`m⁻³`) at altitude `alt_km` using diffusive-equilibrium scale heights
    /// with a smooth Bates temperature rise from 195 K (95 km) to 920 K
    /// (exosphere).
    pub fn thermosphere(alt_km: f64) -> ThermosphereDensity {
        let h = float::clamp_f64(alt_km, 75.0, 450.0);
        // Smooth Bates-like temperature profile T(h) in Kelvin.
        let t_inf = 920.0;
        let t_0 = 195.0;
        let dz = (h - 95.0).max(0.0);
        let temp_k = t_inf - (t_inf - t_0) * float::exp(-0.020 * dz);
        // Scale height H = k_B * T / (m * g) for N2 (28 amu) and O (16 amu).
        // At 195 K -> ~6.3 km; at 920 K -> ~29.7 km for N2 (and 1.75x for O).
        let h_n2_km = 0.032_3 * temp_k;

        // Analytic geopotential integral of 1 / H_N2(z) from 100 km to h via
        // midpoint Simpson quadrature (deterministic, smooth, no allocations).
        let steps = 12usize;
        let dh = (h - 100.0) / (steps as f64);
        let mut integral_n2 = 0.0;
        for i in 0..steps {
            let z_mid = 100.0 + (i as f64 + 0.5) * dh;
            let dz_m = (z_mid - 95.0).max(0.0);
            let t_mid = t_inf - (t_inf - t_0) * float::exp(-0.020 * dz_m);
            let h_mid = 0.032_3 * t_mid;
            integral_n2 += dh / h_mid;
        }
        // Diffusive separation: O has mass 16/28 = 0.5714 of N2 above the
        // turbopause (~105 km).
        let n2_100 = 8.5e18;
        let o_100 = 5.0e17;
        let n2_m3 = n2_100 * float::exp(-integral_n2);
        let o_m3 = o_100 * float::exp(-0.571_4 * integral_n2);

        ThermosphereDensity {
            n2_m3,
            o_m3,
            scale_height_n2_km: h_n2_km,
        }
    }

    /// Characteristic peak energy-deposition altitude (km) for monoenergetic /
    /// Maxwellian auroral electrons of characteristic energy `E0` (keV),
    /// matching Rees (1963) penetration curves (~142 km at 0.5 keV, ~118 km at
    /// 2 keV, ~106 km at 5 keV, ~95 km at 12 keV).
    pub fn deposition_peak_altitude_km(&self) -> f64 {
        let e0 = float::clamp_f64(self.electron_energy_kev, 0.2, 25.0);
        float::clamp_f64(130.0 - 15.0 * float::ln(e0), 89.0, 175.0)
    }

    /// Overall auroral flux intensity multiplier driven by geomagnetic Kp
    /// (`1.0` at Kp 2, ~`0.55` at Kp 0, ~`3.8` at Kp 7, ~`5.5` at Kp 9).
    pub fn kp_flux_scale(&self) -> f64 {
        let k = float::clamp_f64(self.kp_index, 0.0, 9.0);
        0.45 * float::exp(0.28 * k)
    }

    /// Evaluates spectral emission lines (`557.7 nm`, `630.0 nm`, `427.8 nm`)
    /// at altitude `alt_km` (km) for a local precipitating flux multiplier
    /// `flux_scale >= 0`.
    pub fn sample(&self, alt_km: f64, flux_scale: f64) -> EmissionSample {
        let h = float::clamp_f64(alt_km, 75.0, 400.0);
        let flux = flux_scale.max(0.0) * self.kp_flux_scale();
        let atm = Self::thermosphere(h);
        let h_peak = self.deposition_peak_altitude_km();

        // Asymmetric Chapman energy-deposition envelope: sharp lower border
        // below h_peak (dense air stops electrons rapidly), broader upper tail
        // reflecting both the Maxwellian electron tail and growing scale height.
        let h_scale = if h < h_peak {
            (0.65 * atm.scale_height_n2_km).max(5.5)
        } else {
            (1.35 * atm.scale_height_n2_km).max(16.0)
        };
        let zeta = float::clamp_f64((h - h_peak) / h_scale, -4.5, 18.0);
        let chapman = float::exp(1.0 - zeta - float::exp(-zeta));

        // Secondary soft-electron & thermal-electron excitation at 195–275 km
        // that feeds O(1D) 630.0 nm emission (threshold 1.96 eV, strongly
        // enhanced during low-E0 SAR arcs).
        let soft_weight =
            0.48 + 1.85 / (1.0 + 1.45 * self.electron_energy_kev * self.electron_energy_kev);
        let soft_zeta = float::clamp_f64((h - 228.0) / 34.0, -4.5, 12.0);
        let soft_tail = soft_weight * float::exp(1.0 - soft_zeta - float::exp(-soft_zeta));

        let deposition = flux * (chapman + 0.35 * soft_tail);

        // Species abundance fractions.
        let total_n = (atm.n2_m3 + atm.o_m3).max(1.0);
        let frac_n2 = atm.n2_m3 / total_n;
        let frac_o = atm.o_m3 / total_n;

        // Stern-Volmer collisional quenching survival factors: A / (A + k_q * n_N2).
        let red_survival = A_RED / (A_RED + KQ_RED_N2 * atm.n2_m3);
        let green_survival = A_GREEN / (A_GREEN + KQ_GREEN_MOL * atm.n2_m3);

        // 557.7 nm O(1S) (excitation threshold 4.19 eV): strongly excited by
        // keV primary electrons near 105–130 km, rolling off for soft sub-keV
        // SAR-arc precipitation where thermal O(1D) dominates.
        let e0 = self.electron_energy_kev;
        let green_energy_factor = (e0 * e0) / (e0 * e0 + 0.55);
        let green_eff = (0.35 + 0.65 * frac_o) * (0.25 + 0.75 * frac_n2.min(0.85));
        let green_5577 = flux * chapman * green_eff * green_survival * green_energy_factor * 4.4;

        // 630.0 nm O(1D) (forbidden transition, threshold 1.96 eV): strongly
        // quenched by N2 below ~180 km, glowing crimson across 215–285 km and
        // dominating soft low-E0 SAR arcs.
        let red_exc = flux * (0.45 * chapman + 1.95 * soft_tail) * frac_o;
        let red_6300 = red_exc * red_survival * 3.6;

        // 427.8 nm N2+ 1NG: prompt emission proportional to primary deposition
        // on N2, forming vivid violet-magenta lower fringes (92–106 km) during
        // energetic high-E0 substorms without drowning out the 557.7 nm core.
        let energy_boost = float::clamp_f64((e0 - 1.2).max(0.0) / 7.0, 0.08, 1.45);
        let violet_4278 = flux * chapman * frac_n2 * energy_boost * 0.68;

        EmissionSample {
            altitude_km: h,
            deposition,
            green_5577,
            red_6300,
            violet_4278,
            red_survival,
            green_survival,
        }
    }

    /// Scans `85..=350 km` in 1 km increments and returns `(green_peak_km, red_peak_km, violet_peak_km)`.
    pub fn peak_altitudes_km(&self) -> (f64, f64, f64) {
        let mut best_g = (110.0, -1.0);
        let mut best_r = (230.0, -1.0);
        let mut best_v = (100.0, -1.0);
        for alt in 85..=350 {
            let h = f64::from(alt);
            let s = self.sample(h, 1.0);
            if s.green_5577 > best_g.1 {
                best_g = (h, s.green_5577);
            }
            if s.red_6300 > best_r.1 {
                best_r = (h, s.red_6300);
            }
            if s.violet_4278 > best_v.1 {
                best_v = (h, s.violet_4278);
            }
        }
        (best_g.0, best_r.0, best_v.0)
    }

    /// Peak altitude (km) of the 557.7 nm atomic oxygen green line.
    pub fn peak_altitude_green_km(&self) -> f64 {
        self.peak_altitudes_km().0
    }

    /// Peak altitude (km) of the 630.0 nm atomic oxygen crimson line.
    pub fn peak_altitude_red_km(&self) -> f64 {
        self.peak_altitudes_km().1
    }

    /// Peak altitude (km) of the 427.8 nm molecular nitrogen violet band.
    pub fn peak_altitude_violet_km(&self) -> f64 {
        self.peak_altitudes_km().2
    }
}
