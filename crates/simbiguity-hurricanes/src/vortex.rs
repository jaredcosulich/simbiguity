//! Holland (1980) parametric tropical-cyclone pressure and wind profile, with
//! boundary-layer inflow, surface reduction, and translation asymmetry.
//!
//! Reference: G. J. Holland (1980), *An Analytic Model of the Wind and Pressure
//! Profiles in Hurricanes*, Monthly Weather Review 108, 1212–1218.

use core::f64::consts::{E, PI};

use simbiguity_math::{float, Vec2};

use crate::balance::{coriolis_parameter, DEFAULT_AIR_DENSITY};
use crate::error::HurricaneError;

/// Standard tropical-cyclone ambient sea-level pressure (`hPa`).
pub const DEFAULT_AMBIENT_PRESSURE_HPA: f64 = 1010.0;

/// Default Holland shape parameter `B` (typical tropical cyclones span `1.0–2.5`).
pub const DEFAULT_HOLLAND_B: f64 = 1.5;

/// Default boundary-layer wind reduction factor from gradient level to 10 m
/// marine surface (Franklin et al. 2003 / Powell et al. 2003).
pub const DEFAULT_SURFACE_REDUCTION: f64 = 0.85;

/// Default boundary-layer cross-isobaric inflow angle toward the eye, degrees.
pub const DEFAULT_INFLOW_ANGLE_DEG: f64 = 20.0;

/// Fraction of forward storm translation velocity added to the 10 m wind field
/// (Georgiou 1985; Lin & Chavas 2012).
pub const DEFAULT_TRANSLATION_FACTOR: f64 = 0.55;

/// Parametric Holland (1980) tropical-cyclone vortex.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HollandVortex {
    /// Central sea-level pressure `p_c`, in `hPa`.
    pub central_pressure_hpa: f64,
    /// Ambient environmental sea-level pressure `p_n`, in `hPa` (default `1010 hPa`).
    pub ambient_pressure_hpa: f64,
    /// Radius of maximum wind `R_m`, in metres.
    pub rmax_m: f64,
    /// Holland peakedness parameter `B` (typically `1.0..=2.5`).
    pub b: f64,
    /// Storm latitude `φ`, in degrees (`+` Northern Hemisphere, `−` Southern Hemisphere).
    pub lat_deg: f64,
    /// Lower-tropospheric air density `ρ`, in `kg/m³` (default `1.15`).
    pub air_density: f64,
    /// Gradient-to-surface wind reduction factor (`0..=1`, default `0.85`).
    pub surface_reduction: f64,
    /// Boundary-layer inflow angle toward the low-pressure eye, degrees (default `20°`).
    pub inflow_angle_deg: f64,
    /// Translation-speed asymmetry coupling factor (default `0.55`).
    pub translation_factor: f64,
}

impl HollandVortex {
    /// Constructs a validated Holland (1980) vortex with standard air density,
    /// surface reduction, inflow angle, and translation asymmetry defaults.
    pub fn new(
        central_pressure_hpa: f64,
        ambient_pressure_hpa: f64,
        rmax_m: f64,
        b: f64,
        lat_deg: f64,
    ) -> Result<Self, HurricaneError> {
        let vortex = Self {
            central_pressure_hpa,
            ambient_pressure_hpa,
            rmax_m,
            b,
            lat_deg,
            air_density: DEFAULT_AIR_DENSITY,
            surface_reduction: DEFAULT_SURFACE_REDUCTION,
            inflow_angle_deg: DEFAULT_INFLOW_ANGLE_DEG,
            translation_factor: DEFAULT_TRANSLATION_FACTOR,
        };
        vortex.validate()?;
        Ok(vortex)
    }

    /// Validates all vortex parameters.
    pub fn validate(&self) -> Result<(), HurricaneError> {
        if !self.central_pressure_hpa.is_finite() || self.central_pressure_hpa <= 0.0 {
            return Err(HurricaneError::InvalidParameter {
                name: "central_pressure_hpa",
                value: self.central_pressure_hpa,
            });
        }
        if !self.ambient_pressure_hpa.is_finite()
            || self.ambient_pressure_hpa < self.central_pressure_hpa
        {
            return Err(HurricaneError::InvalidParameter {
                name: "ambient_pressure_hpa",
                value: self.ambient_pressure_hpa,
            });
        }
        if !self.rmax_m.is_finite() || self.rmax_m <= 0.0 {
            return Err(HurricaneError::InvalidParameter {
                name: "rmax_m",
                value: self.rmax_m,
            });
        }
        if !self.b.is_finite() || self.b <= 0.0 {
            return Err(HurricaneError::InvalidParameter {
                name: "b",
                value: self.b,
            });
        }
        if !self.lat_deg.is_finite() || self.lat_deg < -90.0 || self.lat_deg > 90.0 {
            return Err(HurricaneError::InvalidParameter {
                name: "lat_deg",
                value: self.lat_deg,
            });
        }
        if !self.air_density.is_finite() || self.air_density <= 0.0 {
            return Err(HurricaneError::InvalidParameter {
                name: "air_density",
                value: self.air_density,
            });
        }
        if !self.surface_reduction.is_finite()
            || self.surface_reduction < 0.0
            || self.surface_reduction > 1.5
        {
            return Err(HurricaneError::InvalidParameter {
                name: "surface_reduction",
                value: self.surface_reduction,
            });
        }
        if !self.inflow_angle_deg.is_finite()
            || self.inflow_angle_deg < 0.0
            || self.inflow_angle_deg >= 90.0
        {
            return Err(HurricaneError::InvalidParameter {
                name: "inflow_angle_deg",
                value: self.inflow_angle_deg,
            });
        }
        if !self.translation_factor.is_finite() || self.translation_factor < 0.0 {
            return Err(HurricaneError::InvalidParameter {
                name: "translation_factor",
                value: self.translation_factor,
            });
        }
        Ok(())
    }

    /// Central pressure deficit `Δp = p_n − p_c` in `hPa`.
    pub fn pressure_deficit_hpa(&self) -> f64 {
        (self.ambient_pressure_hpa - self.central_pressure_hpa).max(0.0)
    }

    /// Central pressure deficit `Δp = (p_n − p_c) · 100` in `Pa`.
    pub fn pressure_deficit_pa(&self) -> f64 {
        self.pressure_deficit_hpa() * 100.0
    }

    /// Coriolis parameter `f = 2 Ω sin φ` (`s⁻¹`) at the storm's latitude.
    pub fn coriolis_parameter(&self) -> f64 {
        coriolis_parameter(self.lat_deg)
    }

    /// Holland (1980) sea-level pressure `p(r) = p_c + Δp · exp(−(R_m / r)^B)` in `hPa`.
    pub fn pressure_at(&self, r_m: f64) -> f64 {
        if !r_m.is_finite() || r_m <= 0.0 {
            return self.central_pressure_hpa;
        }
        let ratio_b = float::powf(self.rmax_m / r_m, self.b);
        if ratio_b > 700.0 {
            return self.central_pressure_hpa;
        }
        self.central_pressure_hpa + self.pressure_deficit_hpa() * float::exp(-ratio_b)
    }

    /// Radial pressure gradient `∂p / ∂r` in `Pa/m` at radius `r_m` (metres).
    pub fn pressure_gradient_at(&self, r_m: f64) -> f64 {
        if !r_m.is_finite() || r_m <= 0.0 {
            return 0.0;
        }
        let ratio_b = float::powf(self.rmax_m / r_m, self.b);
        if ratio_b > 700.0 {
            return 0.0;
        }
        self.pressure_deficit_pa() * (self.b / r_m) * ratio_b * float::exp(-ratio_b)
    }

    /// Cyclostrophic maximum wind speed `V_max,cyc = √(B Δp / (ρ e))` (`m/s`).
    pub fn cyclostrophic_vmax(&self) -> f64 {
        let dp_pa = self.pressure_deficit_pa();
        if dp_pa <= 0.0 || self.air_density <= 0.0 || self.b <= 0.0 {
            return 0.0;
        }
        float::sqrt((self.b * dp_pa) / (self.air_density * E))
    }

    /// Holland (1980) gradient-wind speed (`m/s`) at radius `r_m` (metres):
    ///
    /// ```text
    /// V(r) = √((B / ρ) (R_m / r)^B Δp · exp(−(R_m / r)^B) + r² f² / 4) − r |f| / 2
    /// ```
    pub fn gradient_wind_at(&self, r_m: f64) -> f64 {
        if !r_m.is_finite() || r_m <= 0.0 {
            return 0.0;
        }
        let dp_pa = self.pressure_deficit_pa();
        if dp_pa <= 0.0 {
            return 0.0;
        }
        let ratio_b = float::powf(self.rmax_m / r_m, self.b);
        if ratio_b > 700.0 {
            return 0.0;
        }
        let f_abs = float::abs(self.coriolis_parameter());
        let half_rf = 0.5 * r_m * f_abs;
        let p_term = (self.b / self.air_density) * ratio_b * dp_pa * float::exp(-ratio_b);
        (float::sqrt(p_term + half_rf * half_rf) - half_rf).max(0.0)
    }

    /// 10 m surface wind vector `(u, v)` (`m/s`, East = `+x`, North = `+y`) at
    /// storm-relative offset `(dx_m, dy_m)` with storm translation velocity
    /// `translation_m_s`.
    ///
    /// - Spins counterclockwise in the Northern Hemisphere (`f > 0`) and
    ///   clockwise in the Southern Hemisphere (`f < 0`).
    /// - Turns inward toward the eye by `inflow_angle_deg`.
    /// - Adds `translation_factor · translation_m_s` tapered inside the calm
    ///   eye, strengthening the right-of-track semicircle in the Northern
    ///   Hemisphere and the left-of-track semicircle in the Southern Hemisphere.
    pub fn surface_wind_at(&self, dx_m: f64, dy_m: f64, translation_m_s: Vec2) -> Vec2 {
        let r = float::sqrt(dx_m * dx_m + dy_m * dy_m);
        if !r.is_finite() || r <= 1e-6 {
            return Vec2::ZERO;
        }
        let f = self.coriolis_parameter();
        let spin = if f > 0.0 {
            1.0
        } else if f < 0.0 {
            -1.0
        } else {
            0.0
        };
        let v_sfc = self.surface_reduction * self.gradient_wind_at(r);
        let inv_r = 1.0 / r;
        let rx = dx_m * inv_r;
        let ry = dy_m * inv_r;

        // Cyclonic tangential unit vector: (-ry, rx) in NH, (ry, -rx) in SH.
        let tx = -spin * ry;
        let ty = spin * rx;

        let inflow_rad = self.inflow_angle_deg * (PI / 180.0);
        let (sin_in, cos_in) = float::sin_cos(inflow_rad);

        let sym_x = v_sfc * (cos_in * tx - sin_in * rx);
        let sym_y = v_sfc * (cos_in * ty - sin_in * ry);

        // Smooth radial weight so translation asymmetry vanishes at the dead center
        // of the calm eye and reaches full strength by R_m.
        let eye_taper = (r / self.rmax_m).clamp(0.0, 1.0);
        let asym_w = self.translation_factor * eye_taper;
        Vec2::new(
            sym_x + asym_w * translation_m_s.x,
            sym_y + asym_w * translation_m_s.y,
        )
    }

    /// Relative vertical vorticity `ζ = ∂v/∂x − ∂u/∂y` (`s⁻¹`) of the surface
    /// wind field at storm-relative offset `(dx_m, dy_m)`, evaluated by central
    /// finite difference with half-step `step_m`.
    ///
    /// Positive for cyclonic Northern Hemisphere storms (counterclockwise) and
    /// negative for cyclonic Southern Hemisphere storms (clockwise).
    pub fn relative_vorticity_at(
        &self,
        dx_m: f64,
        dy_m: f64,
        translation_m_s: Vec2,
        step_m: f64,
    ) -> f64 {
        let h = step_m.max(1.0);
        let w_px = self.surface_wind_at(dx_m + h, dy_m, translation_m_s);
        let w_mx = self.surface_wind_at(dx_m - h, dy_m, translation_m_s);
        let w_py = self.surface_wind_at(dx_m, dy_m + h, translation_m_s);
        let w_my = self.surface_wind_at(dx_m, dy_m - h, translation_m_s);
        let dv_dx = (w_px.y - w_mx.y) / (2.0 * h);
        let du_dy = (w_py.x - w_my.x) / (2.0 * h);
        dv_dx - du_dy
    }
}
