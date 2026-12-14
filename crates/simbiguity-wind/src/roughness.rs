//! Aerodynamic surface roughness lengths `z₀` and zero-plane displacement
//! heights `d` for common land-cover classes.
//!
//! Values follow Wieringa (1992), *Updating the Davenport roughness
//! classification* (*Journal of Wind Engineering and Industrial Aerodynamics*,
//! 41, 357–368) and Stull (1988), *An Introduction to Boundary Layer
//! Meteorology*, Table 9.1.

/// Cited land-cover roughness classes for the atmospheric surface layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceCover {
    /// Open calm-to-moderate water (`z₀ = 0.0002 m`).
    Water,
    /// Smooth flat snow or ice (`z₀ = 0.001 m`).
    Snow,
    /// Bare soil or smooth tarmac (`z₀ = 0.005 m`).
    BareSoil,
    /// Open short grass / WMO standard airport roughness (`z₀ = 0.03 m`).
    ShortGrass,
    /// Tall meadow grass (`z₀ = 0.10 m`, `d = 0.25 m`).
    TallGrass,
    /// Mature agricultural crops (`z₀ = 0.20 m`, `d = 0.65 m`).
    Crops,
    /// Low shrubs and hedgerows (`z₀ = 0.30 m`, `d = 1.0 m`).
    Shrubs,
    /// Mature forest canopy (~12 m trees; `z₀ = 1.0 m`, `d = 8.0 m`).
    Forest,
    /// Suburban / urban buildings (`z₀ = 1.5 m`, `d = 10.0 m`).
    Urban,
}

/// All surface cover variants in order from smoothest to roughest.
pub const ALL_SURFACE_COVERS: [SurfaceCover; 9] = [
    SurfaceCover::Water,
    SurfaceCover::Snow,
    SurfaceCover::BareSoil,
    SurfaceCover::ShortGrass,
    SurfaceCover::TallGrass,
    SurfaceCover::Crops,
    SurfaceCover::Shrubs,
    SurfaceCover::Forest,
    SurfaceCover::Urban,
];

impl SurfaceCover {
    /// Aerodynamic roughness length `z₀` in metres (Wieringa 1992 / Stull 1988).
    ///
    /// This is the theoretical height above the displacement plane where the
    /// extrapolated logarithmic wind profile reaches zero.
    pub const fn roughness_length_m(self) -> f64 {
        match self {
            SurfaceCover::Water => 0.0002,
            SurfaceCover::Snow => 0.001,
            SurfaceCover::BareSoil => 0.005,
            SurfaceCover::ShortGrass => 0.03,
            SurfaceCover::TallGrass => 0.10,
            SurfaceCover::Crops => 0.20,
            SurfaceCover::Shrubs => 0.30,
            SurfaceCover::Forest => 1.0,
            SurfaceCover::Urban => 1.5,
        }
    }

    /// Zero-plane displacement height `d` in metres (`≈ 2/3` of dense canopy height).
    ///
    /// Dense vegetation or buildings lift the effective ground plane of the
    /// logarithmic layer upward by `d`.
    pub const fn displacement_height_m(self) -> f64 {
        match self {
            SurfaceCover::Water => 0.0,
            SurfaceCover::Snow => 0.0,
            SurfaceCover::BareSoil => 0.0,
            SurfaceCover::ShortGrass => 0.0,
            SurfaceCover::TallGrass => 0.25,
            SurfaceCover::Crops => 0.65,
            SurfaceCover::Shrubs => 1.0,
            SurfaceCover::Forest => 8.0,
            SurfaceCover::Urban => 10.0,
        }
    }

    /// Human-readable label for demos and UIs.
    pub const fn label(self) -> &'static str {
        match self {
            SurfaceCover::Water => "Open water",
            SurfaceCover::Snow => "Smooth snow",
            SurfaceCover::BareSoil => "Bare soil",
            SurfaceCover::ShortGrass => "Short grass",
            SurfaceCover::TallGrass => "Tall meadow",
            SurfaceCover::Crops => "Crops",
            SurfaceCover::Shrubs => "Shrubs",
            SurfaceCover::Forest => "Forest canopy",
            SurfaceCover::Urban => "Urban buildings",
        }
    }
}

/// Estimates a default zero-plane displacement height `d` (m) from a raw
/// roughness length `z₀` (m) when the caller supplies only `z₀`.
///
/// For open terrain (`z₀ ≤ 0.05 m`) displacement is zero; for denser canopies
/// (`z₀ > 0.05 m`) `d` ramps smoothly using the standard rule of thumb
/// `d ≈ 6.5 · (z₀ − 0.05)` (capped at `12 m`), which yields `d ≈ 0 m` for short
/// grass and `d ≈ 6.2 m` for a `z₀ = 1.0 m` forest.
pub fn estimate_displacement_from_z0(z0: f64) -> f64 {
    if !z0.is_finite() || z0 <= 0.05 {
        0.0
    } else {
        ((z0 - 0.05) * 6.5).min(12.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies roughness lengths are strictly positive and monotonically ordered
    /// from smooth open water up to urban buildings.
    #[test]
    fn roughness_table_is_monotonically_increasing() {
        for pair in ALL_SURFACE_COVERS.windows(2) {
            let a = pair[0].roughness_length_m();
            let b = pair[1].roughness_length_m();
            assert!(
                a > 0.0 && b > a,
                "{:?} ({a}) should be < {:?} ({b})",
                pair[0],
                pair[1]
            );
        }
        assert!((SurfaceCover::ShortGrass.roughness_length_m() - 0.03).abs() < 1e-12);
        assert!((SurfaceCover::Forest.roughness_length_m() - 1.0).abs() < 1e-12);
        assert!(SurfaceCover::Forest.displacement_height_m() > 5.0);
        assert_eq!(SurfaceCover::Water.displacement_height_m(), 0.0);
    }

    /// Confirms default displacement estimation is zero for open grass and positive
    /// for forest-scale roughness lengths.
    #[test]
    fn displacement_estimator_matches_open_and_forest_regimes() {
        assert_eq!(estimate_displacement_from_z0(0.03), 0.0);
        assert_eq!(estimate_displacement_from_z0(0.0002), 0.0);
        let d_forest = estimate_displacement_from_z0(1.0);
        assert!(d_forest > 5.0 && d_forest < 8.0, "got {d_forest}");
    }
}
