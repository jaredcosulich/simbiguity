//! Cited granular-media blocks ([`Granular`]) referenced by
//! [`crate::catalog::MATERIALS`].
//!
//! Dry sand, wet sand, crushed gravel, granulated sugar and garden soil each
//! carry a cited static angle of repose, bulk density, representative grain
//! diameter, Beverloo discharge parameters (`C`, `k`), and default moisture.

use crate::{cite, Granular, ESTIMATE};

/// Shorthand for a cited [`Granular`] block.
#[allow(clippy::too_many_arguments)]
const fn granular(
    angle_deg: f64,
    angle_src: &'static str,
    bulk_density: f64,
    bulk_src: &'static str,
    grain_diameter: f64,
    grain_src: &'static str,
    beverloo_c: f64,
    c_src: &'static str,
    beverloo_k: f64,
    k_src: &'static str,
    moisture: f64,
    moisture_src: &'static str,
) -> Granular {
    Granular {
        angle_of_repose: cite(angle_deg * core::f64::consts::PI / 180.0, angle_src),
        bulk_density: cite(bulk_density, bulk_src),
        grain_diameter: cite(grain_diameter, grain_src),
        beverloo_c: cite(beverloo_c, c_src),
        beverloo_k: cite(beverloo_k, k_src),
        moisture: cite(moisture, moisture_src),
    }
}

/// Dry quartz sand: 34° static angle of repose, 1500 kg/m³ bulk density,
/// 1 mm representative grain diameter, Beverloo C = 0.58 and k = 1.5.
pub(crate) static DRY_SAND: Granular = granular(
    34.0,
    "et-repose",
    1500.0,
    "et-repose",
    1.0e-3,
    "nedderman",
    0.58,
    "beverloo",
    1.5,
    "beverloo",
    0.0,
    ESTIMATE,
);

/// Damp/wet beach sand: capillary liquid bridges lift the angle of repose to
/// ~45° and raise bulk density to ~1900 kg/m³.
pub(crate) static WET_SAND: Granular = granular(
    45.0,
    "et-repose",
    1900.0,
    "et-repose",
    1.0e-3,
    "nedderman",
    0.58,
    "beverloo",
    1.5,
    "beverloo",
    0.25,
    ESTIMATE,
);

/// Angular crushed gravel: ~40° angle of repose, 1680 kg/m³ bulk density,
/// 12 mm median stone diameter.
pub(crate) static GRAVEL: Granular = granular(
    40.0,
    "et-repose",
    1680.0,
    "et-repose",
    12.0e-3,
    "et-repose",
    0.58,
    "beverloo",
    1.6,
    "beverloo",
    0.0,
    ESTIMATE,
);

/// Granulated sucrose sugar: ~32° angle of repose, 850 kg/m³ bulk density,
/// 0.6 mm crystal diameter.
pub(crate) static SUGAR: Granular = granular(
    32.0,
    "et-repose",
    850.0,
    "et-repose",
    0.6e-3,
    "et-repose",
    0.59,
    "beverloo",
    1.5,
    "beverloo",
    0.0,
    ESTIMATE,
);

/// Garden soil: ~38° angle of repose when lightly damp, 1350 kg/m³ loose bulk
/// density.
pub(crate) static SOIL: Granular = granular(
    38.0,
    "et-repose",
    1350.0,
    "et-repose",
    2.0e-3,
    ESTIMATE,
    0.55,
    "nedderman",
    1.5,
    "beverloo",
    0.15,
    ESTIMATE,
);

#[cfg(test)]
mod tests {
    use super::*;
    use core::hint::black_box;

    /// Runtime invocation of `granular` converts degrees to radians and
    /// preserves every cited field without compile-time folding.
    #[test]
    fn granular_builder_converts_angle_and_preserves_citations() {
        let g = black_box(granular(
            black_box(34.0),
            black_box("et-repose"),
            black_box(1500.0),
            black_box("et-repose"),
            black_box(1.0e-3),
            black_box("nedderman"),
            black_box(0.58),
            black_box("beverloo"),
            black_box(1.5),
            black_box("beverloo"),
            black_box(0.0),
            black_box(ESTIMATE),
        ));
        assert_eq!(g.angle_of_repose.source, "et-repose");
        assert!((g.angle_of_repose.value - 34.0_f64.to_radians()).abs() < 1e-12);
        assert_eq!(g.bulk_density, DRY_SAND.bulk_density);
        assert_eq!(g.grain_diameter, DRY_SAND.grain_diameter);
        assert_eq!(g.beverloo_c, DRY_SAND.beverloo_c);
        assert_eq!(g.beverloo_k, DRY_SAND.beverloo_k);
        assert_eq!(g.moisture, DRY_SAND.moisture);
    }
}
