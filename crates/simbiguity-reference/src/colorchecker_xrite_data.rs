//! Second-instrument CIELAB (D50, CIE 1931 2° observer) measurements for the
//! 24-patch X-Rite ColorChecker Classic manufactured after November 2014.

use crate::colorchecker_data::COLORCHECKER_PATCH_COUNT;

/// Second-instrument CIELAB (D50, CIE 1931 2° observer) measurements for the
/// 24-patch X-Rite ColorChecker Classic manufactured after November 2014.
///
/// Provenance:
/// - Primary publication: X-Rite (2016), *"New color specifications for
///   ColorChecker SG and Classic Charts"*,
///   <https://www.xrite.com/service-support/new_color_specifications_for_colorchecker_sg_and_classic_charts>.
/// - Redistribution route: `colour-science/colour`,
///   `DATA_COLORCHECKER24_AFTER_NOV2014_CIE_LAB` in
///   `colour/characterisation/datasets/colour_checkers/chromaticity_coordinates.py`
///   (<https://github.com/colour-science/colour>, BSD-3-Clause license; retrieved
///   2026-12-23).
/// - Licence note: X-Rite's own webpage does not state an explicit open-data
///   licence for these factual measurements; they are redistributed here via
///   `colour-science/colour` under BSD-3-Clause on the same basis as the Ohta
///   (1997) spectra.
///
/// Each entry is `[L*, a*, b*]` in patch order `1..=24` (`"dark skin"` through
/// `"black 2 (1.5 D)"`). Because X-Rite reformulated several pigments in
/// November 2014, these values differ slightly from Ohta (1997) evaluated
/// under D50 — providing an independent second-instrument check.
pub const XRITE_2014_LAB_D50: [[f64; 3]; COLORCHECKER_PATCH_COUNT] = [
    [37.54, 14.37, 14.92],   // 1  dark skin
    [64.66, 19.27, 17.50],   // 2  light skin
    [49.32, -3.82, -22.54],  // 3  blue sky
    [43.46, -12.74, 22.72],  // 4  foliage
    [54.94, 9.61, -24.79],   // 5  blue flower
    [70.48, -32.26, -0.37],  // 6  bluish green
    [62.73, 35.83, 56.50],   // 7  orange
    [39.43, 10.75, -45.17],  // 8  purplish blue
    [50.57, 48.64, 16.67],   // 9  moderate red
    [30.10, 22.54, -20.87],  // 10 purple
    [71.77, -24.13, 58.19],  // 11 yellow green
    [71.51, 18.24, 67.37],   // 12 orange yellow
    [28.37, 15.42, -49.80],  // 13 blue
    [54.38, -39.72, 32.27],  // 14 green
    [42.43, 51.05, 28.62],   // 15 red
    [81.80, 2.67, 80.41],    // 16 yellow
    [50.63, 51.28, -14.12],  // 17 magenta
    [49.57, -29.71, -28.32], // 18 cyan
    [95.19, -1.03, 2.93],    // 19 white 9.5 (.05 D)
    [81.29, -0.57, 0.44],    // 20 neutral 8 (.23 D)
    [66.89, -0.75, -0.06],   // 21 neutral 6.5 (.44 D)
    [50.76, -0.13, 0.14],    // 22 neutral 5 (.70 D)
    [35.63, -0.46, -0.48],   // 23 neutral 3.5 (1.05 D)
    [20.64, 0.07, -0.46],    // 24 black 2 (1.5 D)
];
