//! Diffusion-theory model of light transport in turbid media.
//!
//! Implements the semi-infinite extrapolated-boundary dipole solution of
//! **Farrell, Patterson & Wilson (1992)** (*Med. Phys.* 19(4):879–888), the
//! exact Fresnel boundary reflection parameter of **Haskell et al. (1994)**,
//! mean photon pathlength and differential pathlength factor (**Arridge, Cope
//! & Delpy 1992**), the source–detector sensitivity "banana" (**Feng, Zeng &
//! Chance 1995**), and finite-slab diffuse transmittance (**Contini, Martelli
//! & Zaccanti 1997**).
//!
//! ## Validity
//!
//! Diffusion theory assumes scattering dominates absorption (`μ_s′ ≫ μ_a`) and
//! that the detector lies more than a few transport mean free paths
//! (`ρ ≳ 3 ℓ_t′`) from the collimated pencil source and boundaries.

use core::f64::consts::PI;

use simbiguity_math::float;

use crate::error::TurbidError;
use crate::medium::OpticalMedium;

/// Unpolarized Fresnel specular reflectance at a planar dielectric interface
/// from medium `n_i` into medium `n_t` at incidence cosine `cos_i ∈ [0, 1]`.
pub fn fresnel_reflectance(cos_i: f64, n_i: f64, n_t: f64) -> f64 {
    let cos_i = cos_i.clamp(0.0, 1.0);
    if (n_i - n_t).abs() < 1e-12 {
        return 0.0;
    }
    let ratio = n_i / n_t;
    let sin_i_sq = (1.0 - cos_i * cos_i).max(0.0);
    let sin_t_sq = ratio * ratio * sin_i_sq;
    if sin_t_sq >= 1.0 {
        return 1.0; // Total internal reflection.
    }
    let cos_t = float::sqrt((1.0 - sin_t_sq).max(0.0));
    let rs_den = n_i * cos_i + n_t * cos_t;
    let rp_den = n_i * cos_t + n_t * cos_i;
    let rs = if rs_den > 0.0 {
        (n_i * cos_i - n_t * cos_t) / rs_den
    } else {
        1.0
    };
    let rp = if rp_den > 0.0 {
        (n_i * cos_t - n_t * cos_i) / rp_den
    } else {
        1.0
    };
    0.5 * (rs * rs + rp * rp)
}

/// Normal-incidence Fresnel specular reflectance `R_sp = ((n_m − n_a)/(n_m + n_a))²`.
#[inline]
pub fn specular_reflectance(n_medium: f64, n_ambient: f64) -> f64 {
    let r = (n_medium - n_ambient) / (n_medium + n_ambient);
    r * r
}

/// Internal boundary reflection factor `A = (1 + R_j) / (1 − R_φ)` for the
/// extrapolated boundary condition `z_b = 2 A D` (Haskell et al. 1994).
///
/// Computed by 64-point midpoint quadrature of the exact unpolarized Fresnel
/// reflectance over the internal hemisphere `cos θ ∈ [0, 1]`, giving `A = 1.0`
/// for matched boundaries (`n_medium == n_ambient`) and `A ≈ 2.95` for tissue
/// in air (`n = 1.4`).
pub fn boundary_factor_a(n_medium: f64, n_ambient: f64) -> f64 {
    if (n_medium - n_ambient).abs() < 1e-12 {
        return 1.0;
    }
    // Change of variable u = cos θ ∈ [0, 1]:
    //   R_φ = 2 ∫₀¹ R_F(u) · u du
    //   R_j = 3 ∫₀¹ R_F(u) · u² du
    const N: usize = 64;
    let du = 1.0 / N as f64;
    let mut sum_phi = 0.0;
    let mut sum_j = 0.0;
    for i in 0..N {
        let u = (i as f64 + 0.5) * du;
        let rf = fresnel_reflectance(u, n_medium, n_ambient);
        sum_phi += rf * u;
        sum_j += rf * u * u;
    }
    let r_phi = (2.0 * sum_phi * du).clamp(0.0, 0.999_999);
    let r_j = (3.0 * sum_j * du).clamp(0.0, 0.999_999);
    (1.0 + r_j) / (1.0 - r_phi)
}

/// Effective internal diffuse reflectance `R_eff = (A − 1) / (A + 1)` derived
/// from [`boundary_factor_a`].
pub fn effective_internal_reflectance(n_medium: f64, n_ambient: f64) -> f64 {
    let a = boundary_factor_a(n_medium, n_ambient);
    (a - 1.0) / (a + 1.0)
}

/// Validates a strictly positive finite distance and valid ambient index.
fn validate_diffusion_inputs(
    medium: &OpticalMedium,
    rho_m: f64,
    n_ambient: f64,
) -> Result<(), TurbidError> {
    if !rho_m.is_finite() || rho_m <= 0.0 {
        return Err(TurbidError::InvalidDistance {
            name: "rho_m",
            value: rho_m,
        });
    }
    if !n_ambient.is_finite() || n_ambient < 1.0 {
        return Err(TurbidError::InvalidRefractiveIndex { n: n_ambient });
    }
    if medium.mu_t_prime() <= 0.0 {
        return Err(TurbidError::InvalidCoefficient {
            name: "mu_t_prime",
            value: medium.mu_t_prime(),
        });
    }
    Ok(())
}

/// Semi-infinite steady-state spatially resolved diffuse reflectance `R(ρ)`
/// (`m⁻²`) at radial source–detector distance `ρ` (`rho_m`, metres) by the
/// Farrell, Patterson & Wilson (1992) extrapolated-boundary dipole solution:
///
/// ```text
/// R(ρ) = (a′ / 4π) · [ z₀ (μ_eff + 1/r₁) exp(−μ_eff r₁) / r₁²
///                    + z_v (μ_eff + 1/r₂) exp(−μ_eff r₂) / r₂² ]
/// ```
///
/// where `z₀ = 1 / μ_t′`, `z_b = 2 A D`, `z_v = z₀ + 2 z_b`,
/// `r₁ = √(ρ² + z₀²)`, and `r₂ = √(ρ² + z_v²)`.
///
/// Returned per **transmitted** incident photon; multiply by
/// `1 − specular_reflectance(medium.n, n_ambient)` to express per total
/// incident photon in air (as in MCML).
pub fn diffuse_reflectance(
    medium: &OpticalMedium,
    rho_m: f64,
    n_ambient: f64,
) -> Result<f64, TurbidError> {
    validate_diffusion_inputs(medium, rho_m, n_ambient)?;
    let a_prime = medium.reduced_albedo();
    if a_prime <= 0.0 {
        return Ok(0.0);
    }
    let mu_eff = medium.effective_attenuation();
    let z0 = medium.transport_mean_free_path();
    let d = medium.diffusion_coefficient();
    let zb = 2.0 * boundary_factor_a(medium.n, n_ambient) * d;
    let zv = z0 + 2.0 * zb;

    let r1 = float::sqrt(rho_m * rho_m + z0 * z0);
    let r2 = float::sqrt(rho_m * rho_m + zv * zv);

    let term1 = z0 * (mu_eff + 1.0 / r1) * float::exp(-mu_eff * r1) / (r1 * r1);
    let term2 = zv * (mu_eff + 1.0 / r2) * float::exp(-mu_eff * r2) / (r2 * r2);

    Ok((a_prime / (4.0 * PI)) * (term1 + term2))
}

/// Mean pathlength `⟨L⟩(ρ)` (metres) of photons detected at separation `ρ`
/// in a semi-infinite homogeneous medium, computed from the dipole solution
/// via `⟨L⟩(ρ) = −∂(ln R(ρ)) / ∂μ_a` (Arridge, Cope & Delpy 1992).
///
/// Because `d/dμ_eff [(μ_eff + 1/r) exp(−μ_eff r) / r²] = −μ_eff exp(−μ_eff r) / r`,
/// this evaluates analytically without numerical differencing.
pub fn mean_photon_pathlength(
    medium: &OpticalMedium,
    rho_m: f64,
    n_ambient: f64,
) -> Result<f64, TurbidError> {
    validate_diffusion_inputs(medium, rho_m, n_ambient)?;
    if medium.mu_a <= 0.0 {
        return Err(TurbidError::InvalidCoefficient {
            name: "mu_a",
            value: medium.mu_a,
        });
    }
    let mu_eff = medium.effective_attenuation();
    let z0 = medium.transport_mean_free_path();
    let d = medium.diffusion_coefficient();
    let zb = 2.0 * boundary_factor_a(medium.n, n_ambient) * d;
    let zv = z0 + 2.0 * zb;

    let r1 = float::sqrt(rho_m * rho_m + z0 * z0);
    let r2 = float::sqrt(rho_m * rho_m + zv * zv);
    let e1 = float::exp(-mu_eff * r1);
    let e2 = float::exp(-mu_eff * r2);

    // Numerator: -d/d(mu_eff) [z0 g(r1) + zv g(r2)]
    let num = mu_eff * (z0 * e1 / r1 + zv * e2 / r2);
    // Denominator: z0 g(r1) + zv g(r2)
    let den = z0 * (mu_eff + 1.0 / r1) * e1 / (r1 * r1) + zv * (mu_eff + 1.0 / r2) * e2 / (r2 * r2);
    if den <= 0.0 {
        return Ok(0.0);
    }
    // Chain rule: d(mu_eff)/d(mu_a) = 3 (2 μ_a + μ_s′) / (2 μ_eff)
    let d_mu_eff_d_mu_a = 3.0 * (2.0 * medium.mu_a + medium.mu_s_prime()) / (2.0 * mu_eff);
    Ok((num / den) * d_mu_eff_d_mu_a)
}

/// Dimensionless Differential Pathlength Factor `DPF(ρ) = ⟨L⟩(ρ) / ρ`
/// relating straight-line source–detector separation `ρ` to the mean path
/// photons actually wander through the medium (typically `5–7` in adult head
/// tissue in the near-infrared).
pub fn differential_pathlength_factor(
    medium: &OpticalMedium,
    rho_m: f64,
    n_ambient: f64,
) -> Result<f64, TurbidError> {
    let path = mean_photon_pathlength(medium, rho_m, n_ambient)?;
    Ok(path / rho_m)
}

/// Semi-infinite dipole fluence Green's function `Φ(x, y, z)` (`m⁻²`) for a
/// unit isotropic source at `(sx, 0, z₀)` with extrapolated zero boundary at
/// `z = −z_b`.
fn dipole_fluence(medium: &OpticalMedium, x: f64, y: f64, z: f64, sx: f64, n_ambient: f64) -> f64 {
    let mu_eff = medium.effective_attenuation();
    let d = medium.diffusion_coefficient();
    let z0 = medium.transport_mean_free_path();
    let zb = 2.0 * boundary_factor_a(medium.n, n_ambient) * d;
    let zv = z0 + 2.0 * zb;

    let dx = x - sx;
    let rho_sq = dx * dx + y * y;
    let r_plus = float::sqrt(rho_sq + (z - z0) * (z - z0)).max(1e-6);
    let r_minus = float::sqrt(rho_sq + (z + zv) * (z + zv)).max(1e-6);

    let g_plus = float::exp(-mu_eff * r_plus) / r_plus;
    let g_minus = float::exp(-mu_eff * r_minus) / r_minus;
    ((g_plus - g_minus) / (4.0 * PI * d)).max(0.0)
}

/// Photon Measurement Density Function (PMDF — the classic fNIRS "banana"
/// sensitivity profile) at point `(x, y, z)` (metres, `z ≥ 0` downward) for a
/// source at `(0, 0, 0)` and detector at `(rho_m, 0, 0)` (Feng, Zeng & Chance
/// 1995).
///
/// The banana peaks in depth near `z_peak ≈ ρ / (2√2)` midway between source
/// and detector (`x = ρ / 2`), diving deeper as `rho_m` increases.
pub fn banana_sensitivity(
    medium: &OpticalMedium,
    rho_m: f64,
    x_m: f64,
    y_m: f64,
    z_m: f64,
    n_ambient: f64,
) -> Result<f64, TurbidError> {
    validate_diffusion_inputs(medium, rho_m, n_ambient)?;
    if !x_m.is_finite() || !y_m.is_finite() || !z_m.is_finite() || z_m < 0.0 {
        return Err(TurbidError::InvalidDistance {
            name: "z_m",
            value: z_m,
        });
    }
    let phi_s = dipole_fluence(medium, x_m, y_m, z_m, 0.0, n_ambient);
    let phi_d = dipole_fluence(medium, x_m, y_m, z_m, rho_m, n_ambient);
    Ok(phi_s * phi_d)
}

/// Total steady-state diffuse transmittance `T(d)` (dimensionless fraction in
/// `[0, 1]`) through a homogeneous slab of thickness `d` (`thickness_m`, metres)
/// illuminated at normal incidence, using the extrapolated-boundary method of
/// images (Contini, Martelli & Zaccanti 1997).
///
/// Includes the entry transmission factor `1 − R_sp` so results compare
/// directly with [`crate::monte_carlo::run_monte_carlo`].
pub fn slab_transmittance(
    medium: &OpticalMedium,
    thickness_m: f64,
    n_ambient: f64,
) -> Result<f64, TurbidError> {
    if !thickness_m.is_finite() || thickness_m <= 0.0 {
        return Err(TurbidError::InvalidDistance {
            name: "thickness_m",
            value: thickness_m,
        });
    }
    if !n_ambient.is_finite() || n_ambient < 1.0 {
        return Err(TurbidError::InvalidRefractiveIndex { n: n_ambient });
    }
    let mtp = medium.mu_t_prime();
    if mtp <= 0.0 {
        return Ok(1.0 - specular_reflectance(medium.n, n_ambient));
    }

    // Ballistic (unscattered) transmission through the slab:
    let t_entry = 1.0 - specular_reflectance(medium.n, n_ambient);
    let ballistic = t_entry * float::exp(-medium.mu_t() * thickness_m);

    // If absorption dominates or slab is optically thin, avoid negative dipole terms.
    let a_prime = medium.reduced_albedo();
    if a_prime <= 0.0 {
        return Ok(ballistic.clamp(0.0, 1.0));
    }

    let mu_eff = medium.effective_attenuation();
    let d = medium.diffusion_coefficient();
    let z0 = medium.transport_mean_free_path().min(thickness_m * 0.99);
    let zb = 2.0 * boundary_factor_a(medium.n, n_ambient) * d;
    let span = thickness_m + 2.0 * zb;

    // Integrate radial flux over ρ ∈ [0, ∞):
    //   ∫₀^∞ 2πρ · [ z_m (μ_eff + 1/r) exp(-μ_eff r) / (4π r²) ] dρ
    // = (1/2) · sign(z_m) · exp(-μ_eff |z_m|)
    // Summing image pairs m = -6..=6 for the slab boundaries z = -zb and z = d + zb:
    let mut sum = 0.0;
    for m in -6..=6 {
        let z_pos = 2.0 * (m as f64) * span + z0;
        let z_neg = 2.0 * (m as f64) * span - 2.0 * zb - z0;
        let d_pos = thickness_m - z_pos;
        let d_neg = thickness_m - z_neg;
        // Contribution to outward flux +J_z at z = d from each image source.
        let s_pos = if d_pos >= 0.0 { 1.0 } else { -1.0 };
        let s_neg = if d_neg >= 0.0 { 1.0 } else { -1.0 };
        sum += 0.5 * s_pos * float::exp(-mu_eff * float::abs(d_pos));
        sum -= 0.5 * s_neg * float::exp(-mu_eff * float::abs(d_neg));
    }

    let diffuse = (t_entry * a_prime * sum).max(0.0);
    Ok((diffuse + ballistic).clamp(0.0, 1.0))
}

#[cfg(test)]
#[path = "diffusion_tests.rs"]
mod tests;
