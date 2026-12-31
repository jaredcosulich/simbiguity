//! Cited subsurface scattering parameter blocks (`Subsurface`) referenced by
//! [`crate::catalog::MATERIALS`].
//!
//! Each entry stores diffusion mean free path `ℓ_d = 1 / σ_tr` (metres per
//! linear RGB channel), reduced single-scattering albedo
//! `α' = σ_s' / (σ_s' + σ_a)`, and Henyey–Greenstein phase asymmetry `g`.
//! Marble, porcelain, human skin and whole milk use measured coefficients from
//! Jensen et al. (2001) Table 1, Donner & Jensen (2005/2006), and
//! Fernández-Oliveras, Rubiño & Pérez (2013) Table 4; candle wax, jade and
//! soap are marked [`ESTIMATE`] because no single published RGB scattering
//! table covers them.

use crate::{cite, Subsurface, ESTIMATE};

/// Carrara / white marble (Jensen et al. 2001, Table 1:
/// `σ_s' = [2.19, 2.62, 3.00] mm⁻¹`, `σ_a = [0.0021, 0.0041, 0.0071] mm⁻¹`).
pub(crate) static MARBLE: Subsurface = Subsurface {
    mean_free_path: cite([0.00851, 0.00556, 0.00395], "jensen-2001"),
    single_scatter_albedo: cite([0.99904, 0.99844, 0.99764], "jensen-2001"),
    g: cite(0.0, "jensen-2001"),
};

/// Fine glazed white porcelain / dental ceramic (Fernández-Oliveras, Rubiño &
/// Pérez 2013, Table 4, Inverse Adding-Doubling at 632.8, 514.5 and 457.9 nm:
/// `σ_s' = [0.7400, 0.769, 0.999] mm⁻¹`,
/// `σ_a = [0.01705, 0.0281, 0.0704] mm⁻¹`, mean `g = 0.967`).
pub(crate) static PORCELAIN: Subsurface = Subsurface {
    mean_free_path: cite([0.00508, 0.00386, 0.00210], "fernandez-oliveras-2013"),
    single_scatter_albedo: cite([0.97748, 0.96475, 0.93417], "fernandez-oliveras-2013"),
    g: cite(0.967, "fernandez-oliveras-2013"),
};

/// Paraffin / beeswax candle wax: deep warm red/amber mean free path with
/// strong blue absorption so thin walls and candle crowns glow amber
/// (estimated against lit-candle reference photographs).
pub(crate) static CANDLE_WAX: Subsurface = Subsurface {
    mean_free_path: cite([0.01400, 0.00720, 0.00280], ESTIMATE),
    single_scatter_albedo: cite([0.99750, 0.99200, 0.96200], ESTIMATE),
    g: cite(0.65, ESTIMATE),
};

/// Human skin (Jensen et al. 2001, Table 1 Skin1; Donner & Jensen 2005/2006:
/// `σ_s' = [0.74, 0.88, 1.01] mm⁻¹`, `σ_a = [0.032, 0.17, 0.48] mm⁻¹`).
pub(crate) static SKIN: Subsurface = Subsurface {
    mean_free_path: cite([0.00367, 0.00137, 0.00068], "jensen-2001"),
    single_scatter_albedo: cite([0.95855, 0.83810, 0.67785], "jensen-2001"),
    g: cite(0.80, "donner-jensen"),
};

/// Whole milk (Jensen et al. 2001, Table 1:
/// `σ_s' = [2.55, 3.21, 3.77] mm⁻¹`, `σ_a = [0.0011, 0.0024, 0.014] mm⁻¹`).
pub(crate) static MILK: Subsurface = Subsurface {
    mean_free_path: cite([0.01090, 0.00658, 0.00251], "jensen-2001"),
    single_scatter_albedo: cite([0.99957, 0.99925, 0.99630], "jensen-2001"),
    g: cite(0.75, "jensen-2001"),
};

/// Translucent nephrite jade: emerald-green channel has the longest diffusion
/// path while iron/chromium impurities absorb red and blue (estimated).
pub(crate) static JADE: Subsurface = Subsurface {
    mean_free_path: cite([0.00320, 0.00950, 0.00240], ESTIMATE),
    single_scatter_albedo: cite([0.89000, 0.99100, 0.86000], ESTIMATE),
    g: cite(0.30, ESTIMATE),
};

/// Translucent castile / glycerine bar soap: soft creamy scattering across all
/// visible channels with a gently warm long tail (estimated).
pub(crate) static SOAP: Subsurface = Subsurface {
    mean_free_path: cite([0.00920, 0.00740, 0.00520], ESTIMATE),
    single_scatter_albedo: cite([0.99650, 0.99450, 0.98900], ESTIMATE),
    g: cite(0.55, ESTIMATE),
};
