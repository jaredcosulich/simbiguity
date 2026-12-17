//! Cloud thermodynamics, phase functions, multiple-scattering octave sums,
//! Beer–powder relief, and Schneider–Vos vertical density profiles shared by
//! [`crate::clouds::CloudLayer`] and `site/js/shaders/clouds.frag`.

use simbiguity_math::float;

use crate::media::{henyey_greenstein, transmittance};

/// Espy's approximation constant: metres of cloud-base altitude per °C of
/// temperature–dew-point spread (`T − T_d`).
pub const LCL_METRES_PER_DEGREE: f64 = 125.0;

/// Typical extinction coefficient inside cumulus clouds, per metre
/// (Rogers & Yau; Schneider & Vos 2015: `0.05–0.1 /m`).
pub const EXTINCTION_CUMULUS: f64 = 0.05;

/// Strong forward-scattering asymmetry for cloud water droplets (silver lining).
pub const PHASE_G_FORWARD: f64 = 0.8;

/// Mild backward-scattering asymmetry for sunlit cloud faces opposite the sun.
pub const PHASE_G_BACKWARD: f64 = -0.3;

/// Blend weight of the forward lobe in [`phase_two_lobe`].
pub const PHASE_FORWARD_WEIGHT: f64 = 0.75;

/// Default number of Wrenninge multiple-scattering octaves.
pub const MULTIPLE_SCATTER_OCTAVES: usize = 4;

/// Lifting condensation level (cloud base height above ground), metres, from
/// air temperature `temperature_c` and dew point `dew_point_c` (both °C).
///
/// Uses Espy's formula `LCL = 125 × (T − T_d)`. Saturated air (`T ≤ T_d`)
/// condenses at ground level (`0 m`).
pub fn lcl_height(temperature_c: f64, dew_point_c: f64) -> f64 {
    if !temperature_c.is_finite() || !dew_point_c.is_finite() {
        return 0.0;
    }
    LCL_METRES_PER_DEGREE * (temperature_c - dew_point_c).max(0.0)
}

/// Beer–Lambert transmittance through `distance_m` metres of cloud with
/// extinction `sigma_t` per metre (`e^(−σ_t · d)`).
pub fn cloud_transmittance(sigma_t: f64, distance_m: f64) -> f64 {
    transmittance(sigma_t, distance_m)
}

/// Two-lobe Henyey–Greenstein phase function approximating Mie scattering by
/// cloud water droplets, per steradian.
///
/// Blends a strong forward lobe (`g_forward`, creating the silver lining) with
/// a backward lobe (`g_backward`):
///
/// ```text
/// p(θ) = w · HG(g_fwd, cos θ) + (1 − w) · HG(g_back, cos θ)
/// ```
///
/// Because each Henyey–Greenstein lobe integrates to 1 over the unit sphere,
/// any convex blend `w ∈ [0, 1]` also integrates to 1.
pub fn phase_two_lobe(cos_theta: f64, g_forward: f64, g_backward: f64, forward_weight: f64) -> f64 {
    let w = forward_weight.clamp(0.0, 1.0);
    w * henyey_greenstein(g_forward, cos_theta)
        + (1.0 - w) * henyey_greenstein(g_backward, cos_theta)
}

/// Wrenninge (2013) multiple-scattering octave sum for a cloud point whose
/// optical depth toward the sun is `optical_depth` and whose scattering angle
/// cosine is `cos_theta`.
///
/// Sums `octaves` scattering orders `n = 0..octaves`:
///
/// ```text
/// Σ a^n · exp(−τ · b^n) · p_two_lobe(cos θ, g_fwd · c^n, g_back · c^n)
/// ```
///
/// with attenuation `a = 0.5`, optical-depth scaling `b = 0.5`, and phase
/// isotropisation `c = 0.5`. Octave `0` is exact single scattering; higher
/// octaves carry multiply-scattered light deeper into the cloud with broader
/// phase so thick cumulus stays luminous white rather than collapsing to grey.
pub fn multiple_scatter_octaves(optical_depth: f64, cos_theta: f64, octaves: usize) -> f64 {
    const A: f64 = 0.5;
    const B: f64 = 0.5;
    const C: f64 = 0.5;
    let tau = optical_depth.max(0.0);
    let n_oct = octaves.max(1);
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut ext = 1.0;
    let mut ecc = 1.0;
    for _ in 0..n_oct {
        let p = phase_two_lobe(
            cos_theta,
            PHASE_G_FORWARD * ecc,
            PHASE_G_BACKWARD * ecc,
            PHASE_FORWARD_WEIGHT,
        );
        sum += amp * float::exp(-tau * ext) * p;
        amp *= A;
        ext *= B;
        ecc *= C;
    }
    sum
}

/// Beer–powder energy term (Schneider & Vos 2015/2017): darkens shallow
/// low-optical-depth inner cloud edges when viewed away from the sun so
/// billowing cumulus turrets gain crisp inner relief, while relaxing smoothly
/// toward `1.0` in forward scattering (`cos_theta > 0`) so backlit rims blaze
/// into bright silver linings.
pub fn beer_powder(optical_depth: f64, cos_theta: f64) -> f64 {
    let tau = optical_depth.max(0.0);
    let powder = 1.0 - float::exp(-2.0 * tau);
    let fwd = smoothstep(0.15, 0.92, cos_theta);
    lerp(0.35 + 0.65 * powder, 1.0, fwd)
}

/// Continuous vertical density envelope for a fractional cloud type
/// `kind ∈ [0.0, 3.0]` (`0` = Stratus, `1` = Stratocumulus, `2` = Cumulus,
/// `3` = Cumulonimbus), smoothly interpolating adjacent [`CloudType`] curves
/// when driven by a 2D weather map and matching [`CloudType::height_gradient`]
/// identically at integer values.
pub fn height_gradient_continuous(kind: f64, h: f64) -> f64 {
    if !(0.0..=1.0).contains(&h) || !kind.is_finite() {
        return 0.0;
    }
    let k = kind.clamp(0.0, 3.0);
    let g0 = CloudType::Stratus.height_gradient(h);
    let g1 = CloudType::Stratocumulus.height_gradient(h);
    let g2 = CloudType::Cumulus.height_gradient(h);
    let g3 = CloudType::Cumulonimbus.height_gradient(h);
    if k <= 1.0 {
        lerp(g0, g1, k)
    } else if k <= 2.0 {
        lerp(g1, g2, k - 1.0)
    } else {
        lerp(g2, g3, k - 2.0)
    }
}

/// The vertical shape family of a cloud layer, following Schneider & Vos (2015).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum CloudType {
    /// Flat, thin overcast sheet with low, even grey light.
    Stratus = 0,
    /// Lumpy broken deck with soft undulating tops.
    Stratocumulus = 1,
    /// Fair-weather convective puffs: crisp flat bases at the LCL and domed tops.
    Cumulus = 2,
    /// Towering storm cloud rising thousands of metres to a spreading anvil.
    Cumulonimbus = 3,
}

impl CloudType {
    /// Typical vertical thickness of this cloud family, metres.
    pub const fn thickness_m(self) -> f64 {
        match self {
            CloudType::Stratus => 550.0,
            CloudType::Stratocumulus => 950.0,
            CloudType::Cumulus => 1600.0,
            CloudType::Cumulonimbus => 5500.0,
        }
    }

    /// Typical extinction coefficient `σ_t` at full density, per metre.
    pub const fn extinction(self) -> f64 {
        match self {
            CloudType::Stratus => 0.025,
            CloudType::Stratocumulus => 0.04,
            CloudType::Cumulus => EXTINCTION_CUMULUS,
            CloudType::Cumulonimbus => 0.08,
        }
    }

    /// Plain-English name for readouts.
    pub const fn name(self) -> &'static str {
        match self {
            CloudType::Stratus => "Stratus",
            CloudType::Stratocumulus => "Stratocumulus",
            CloudType::Cumulus => "Cumulus",
            CloudType::Cumulonimbus => "Cumulonimbus",
        }
    }

    /// Vertical density envelope `0..=1` at normalised altitude `h ∈ [0, 1]`
    /// inside the layer (`0` at `base_m`, `1` at `top_m`).
    ///
    /// Every type rises steeply above `h = 0` so cloud bases sit cleanly at the
    /// lifting condensation level, then tapers according to its vertical
    /// structure (flat sheet for stratus, rounded dome for cumulus, tall tower
    /// with upper anvil flare for cumulonimbus).
    pub fn height_gradient(self, h: f64) -> f64 {
        if !(0.0..=1.0).contains(&h) {
            return 0.0;
        }
        match self {
            CloudType::Stratus => smooth_band(h, 0.0, 0.12, 0.72, 1.0),
            CloudType::Stratocumulus => smooth_band(h, 0.0, 0.12, 0.58, 1.0),
            CloudType::Cumulus => smooth_band(h, 0.0, 0.10, 0.45, 0.96),
            CloudType::Cumulonimbus => {
                let tower = smooth_band(h, 0.0, 0.07, 0.80, 1.0);
                // Upper anvil spread near the tropopause (0.72..0.95).
                let anvil = smooth_band(h, 0.70, 0.82, 0.90, 1.0) * 0.35;
                (tower + anvil).min(1.0)
            }
        }
    }
}

pub(crate) fn clamp01(x: f64) -> f64 {
    if x.is_nan() {
        0.0
    } else {
        x.clamp(0.0, 1.0)
    }
}

pub(crate) fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

pub(crate) fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let span = edge1 - edge0;
    if span.abs() < 1e-12 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = clamp01((x - edge0) / span);
    t * t * (3.0 - 2.0 * t)
}

pub(crate) fn smooth_band(h: f64, lo0: f64, lo1: f64, hi0: f64, hi1: f64) -> f64 {
    smoothstep(lo0, lo1, h) * (1.0 - smoothstep(hi0, hi1, h))
}

pub(crate) fn remap_clamped(v: f64, in_lo: f64, in_hi: f64, out_lo: f64, out_hi: f64) -> f64 {
    let span = in_hi - in_lo;
    if span.abs() < 1e-12 {
        return if v >= in_hi { out_hi } else { out_lo };
    }
    let t = clamp01((v - in_lo) / span);
    out_lo + (out_hi - out_lo) * t
}
