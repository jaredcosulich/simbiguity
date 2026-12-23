//! Second-instrument ColorChecker comparison against X-Rite's published
//! post-November 2014 CIELAB (D50) specification.

use alloc::vec::Vec;

use simbiguity_colour::{cie::white_point, delta_e_2000, lab_under, Bands, Lab, Xyz};
use simbiguity_math::Vec3;

use crate::colorchecker_data::{
    COLORCHECKER_PATCHES, COLORCHECKER_PATCH_COUNT, XRITE_2014_LAB_D50,
};
use crate::ground_truth::colorchecker::{
    build_colorchecker_band_batch, sample_colorchecker_8band_patch, ColorCheckerPatchResult,
    ColorCheckerRun, Illuminant,
};
use crate::ground_truth::xyz_to_lab_scaled;

/// Second-instrument ColorChecker comparison against X-Rite's published
/// post-November 2014 CIELAB (D50) specification.
#[derive(Debug, Clone, PartialEq)]
pub struct XriteColorCheckerReport {
    /// Path-traced 8-band spectral chart under CIE D50 scored against
    /// [`XRITE_2014_LAB_D50`].
    pub pathtrace_vs_xrite_2014: ColorCheckerRun,
    /// Inter-instrument agreement (mean ΔE₀₀ across all 24 patches) between
    /// exact CIE 1931 D50 Lab from Ohta (1997) spectra and
    /// [`XRITE_2014_LAB_D50`]. Non-zero because X-Rite updated chart colorants
    /// in November 2014.
    pub ohta_vs_xrite_2014_spread: f64,
}

/// Computes an aggregate [`ColorCheckerRun`] against an explicit reference
/// closure returning the ground-truth [`Lab`] for each patch index `0..24`.
pub(crate) fn aggregate_against_reference(
    mut reference_lab_for: impl FnMut(usize) -> Lab,
    mut rendered_lab_for: impl FnMut(usize) -> Lab,
) -> ColorCheckerRun {
    let mut patches = Vec::with_capacity(COLORCHECKER_PATCH_COUNT);
    let mut sum_all = 0.0;
    let mut max_de = 0.0_f64;
    let mut worst_patch = COLORCHECKER_PATCHES[0].name;
    let mut sum_chrom = 0.0;
    let mut count_chrom = 0usize;
    let mut sum_sat = 0.0;
    let mut count_sat = 0usize;
    let mut sum_neut = 0.0;
    let mut count_neut = 0usize;

    for (i, patch) in COLORCHECKER_PATCHES.iter().enumerate() {
        let reference_lab = reference_lab_for(i);
        let rendered_lab = rendered_lab_for(i);
        let de = delta_e_2000(reference_lab, rendered_lab);

        sum_all += de;
        if de > max_de {
            max_de = de;
            worst_patch = patch.name;
        }
        if patch.chromatic {
            sum_chrom += de;
            count_chrom += 1;
        } else {
            sum_neut += de;
            count_neut += 1;
        }
        if patch.is_saturated() {
            sum_sat += de;
            count_sat += 1;
        }

        patches.push(ColorCheckerPatchResult {
            index: patch.index,
            name: patch.name,
            saturated: patch.is_saturated(),
            reference_lab,
            rendered_lab,
            delta_e: de,
        });
    }

    ColorCheckerRun {
        patches,
        mean_delta_e: sum_all / COLORCHECKER_PATCH_COUNT as f64,
        max_delta_e: max_de,
        worst_patch,
        chromatic_mean_delta_e: sum_chrom / count_chrom.max(1) as f64,
        saturated_mean_delta_e: sum_sat / count_sat.max(1) as f64,
        neutral_mean_delta_e: sum_neut / count_neut.max(1) as f64,
    }
}

/// Computes the inter-instrument mean ΔE₀₀ spread between Ohta (1997) /
/// ISO 17321-1 spectral reflectances evaluated under CIE D50 and X-Rite's
/// post-November 2014 published D50 CIELAB table ([`XRITE_2014_LAB_D50`]).
pub fn ohta_vs_xrite_2014_spread() -> f64 {
    let d50 = Illuminant::D50.spectrum();
    let wp = white_point(&d50).unwrap_or(Xyz::new(0.96422, 1.0, 0.82521));
    let mut sum = 0.0;
    for (i, patch) in COLORCHECKER_PATCHES.iter().enumerate() {
        let ohta_lab = lab_under(&patch.spectrum(), &d50)
            .unwrap_or_else(|_| Lab::from_xyz(Xyz::new(0.0, 0.0, 0.0), wp));
        let [xl, xa, xb] = XRITE_2014_LAB_D50[i];
        let xrite_lab = Lab {
            l: xl,
            a: xa,
            b: xb,
        };
        sum += delta_e_2000(xrite_lab, ohta_lab);
    }
    sum / COLORCHECKER_PATCH_COUNT as f64
}

/// Evaluates the 8-band spectral path tracer on the 24-patch ColorChecker
/// under CIE Illuminant D50 against X-Rite's post-November 2014 published
/// D50 CIELAB table ([`XRITE_2014_LAB_D50`]), alongside the inter-instrument
/// Ohta-vs-X-Rite spread.
pub fn evaluate_colorchecker_vs_xrite_2014(
    samples_per_patch: usize,
    seed: u64,
) -> XriteColorCheckerReport {
    let light_spec = Illuminant::D50.spectrum();
    let light_bands = Bands::from_spectrum(&light_spec).0;
    let light_dir = Vec3::new(1.0, 0.0, 1.0).normalize().unwrap_or(Vec3::Z);
    let n_samples = samples_per_patch.max(1);

    let batches = [
        build_colorchecker_band_batch(&light_bands, light_dir, 0, 1, Some(2)),
        build_colorchecker_band_batch(&light_bands, light_dir, 3, 4, Some(5)),
        build_colorchecker_band_batch(&light_bands, light_dir, 6, 7, None),
    ];

    let white_xyz_raw =
        sample_colorchecker_8band_patch(&batches, COLORCHECKER_PATCH_COUNT, n_samples, seed);
    let white_y = white_xyz_raw.y.max(1e-12);
    let white_wp = white_xyz_raw.normalised();

    let pathtrace_vs_xrite_2014 = aggregate_against_reference(
        |i| {
            let [l, a, b] = XRITE_2014_LAB_D50[i];
            Lab { l, a, b }
        },
        |i| {
            let xyz = sample_colorchecker_8band_patch(&batches, i, n_samples, seed);
            xyz_to_lab_scaled(xyz, white_y, white_wp)
        },
    );

    XriteColorCheckerReport {
        pathtrace_vs_xrite_2014,
        ohta_vs_xrite_2014_spread: ohta_vs_xrite_2014_spread(),
    }
}
