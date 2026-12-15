//! Alpine mountain valley heightfield generation (`simbiguity-terrain`) and
//! decoupled glacial bedrock carving from `Glacier::abrasion_rate()`.

use simbiguity_glaciers::Glacier;
use simbiguity_math::float::{abs, clamp_f64, cos, exp, sin};
use simbiguity_terrain::Heightfield;

use crate::presets::{SceneKind, CELL_SIZE_M, GRID_N};

/// Builds an alpine mountain massif descending from high snowfield cirques
/// (`x = 0`) to a green subalpine valley mouth (`x = 8 km`) inside a
/// [`simbiguity_terrain::Heightfield`].
pub(crate) fn build_valley_heightfield(kind: SceneKind) -> Heightfield {
    let mut hf = match Heightfield::new(GRID_N, GRID_N, CELL_SIZE_M) {
        Ok(h) => h,
        Err(_) => unreachable!(),
    };

    for iz in 0..GRID_N {
        let vz = (iz as f64) / ((GRID_N - 1) as f64); // 0..1 across valley
        for ix in 0..GRID_N {
            let ux = (ix as f64) / ((GRID_N - 1) as f64); // 0..1 down-valley

            let elev = match kind {
                SceneKind::Grow | SceneKind::Retreat => {
                    // Gently curving main valley thalweg descending ~1250 m over 8 km (~8.8° average).
                    let center_z = 0.50 + 0.075 * sin(ux * 4.4 + 0.35) * ux;
                    let dz = abs(vz - center_z);

                    // Broad alpine massif envelope: high peaks at ux=0 (~3350 m),
                    // tapering smoothly down to green subalpine foothills at ux=1 (~1700 m).
                    let floor = 3040.0 - 1340.0 * ux + 180.0 * exp(-((ux - 0.03) / 0.13).powi(2));

                    // Valley walls rise 520 m above the floor near the cirque, tapering to 320 m at the mouth
                    // so snow accumulates ONLY in the high massif and channels down the valley!
                    let wall_amp = 540.0 - 210.0 * ux;
                    let wall_width = 0.24 + 0.06 * ux;
                    let wn = clamp_f64(dz / wall_width, 0.0, 1.6);
                    let wall = wall_amp * (wn * wn / (1.0 + 0.45 * wn));

                    // High tributary cirque bowl feeding in from the north-west flank.
                    let trib_d = abs((vz - 0.24) - 0.50 * (ux - 0.14));
                    let trib_cut = -140.0
                        * exp(-((trib_d) / 0.09).powi(2))
                        * exp(-((ux - 0.22) / 0.18).powi(2))
                        * clamp_f64((0.50 - vz) * 4.0, 0.0, 1.0);

                    // Crisp pyramidal granite peaks & arêtes along the upper flanks.
                    let ridge_amp = 95.0 * (1.0 - 0.45 * ux);
                    let ridge = ridge_amp * sin(ux * 10.5 + 0.8) * cos(vz * 12.5 - 0.4)
                        + 42.0 * sin(ux * 21.0 - vz * 18.0)
                        + 22.0 * cos((ux + vz) * 29.0);
                    let flank_w = clamp_f64((dz - 0.08) / 0.16, 0.0, 1.0);

                    floor + wall + trib_cut + ridge * flank_w
                }
                SceneKind::Carve => {
                    // Textbook steep-walled V-shaped fluvial river valley descending from a
                    // high cirque snowfield (ux < 0.30) into a lower V-gorge whose upper ridges
                    // sit BELOW the ELA (2780 m) so the glacier is strictly confined inside the
                    // valley trough — carving a wide U-shaped trough while leaving the dry upper
                    // V-shoulders untouched!
                    let center_z = 0.50;
                    let dz = abs(vz - center_z);

                    // High alpine headwall cirque at ux < 0.28 (> 2850 m), dropping into the V-gorge.
                    let head_dome = 480.0 * exp(-(ux / 0.24).powi(2));
                    let thalweg = 2660.0 - 940.0 * ux + head_dome;

                    // Sharp V-profile: linear |z - 0.5| walls rising ~620 m to dry ridges (~2600 m mid-valley < ELA!).
                    let v_slope = 1380.0 - 240.0 * ux;
                    let v_wall =
                        v_slope * dz.min(0.42) + 60.0 * clamp_f64((dz - 0.34) / 0.16, 0.0, 1.0);

                    // Subtle alpine ridge relief only on the outermost crests.
                    let rim = clamp_f64((dz - 0.28) / 0.16, 0.0, 1.0);
                    let crest = 42.0 * sin(ux * 11.0 + 0.4) * cos(vz * 13.0)
                        + 18.0 * sin(ux * 23.0 - vz * 19.0);

                    thalweg + v_wall + crest * rim
                }
            };

            hf.heights[iz * GRID_N + ix] = elev;
        }
    }

    hf
}

/// Applies one step of glacial bedrock carving directly to `hf.heights` from
/// `glacier.abrasion_rate()` and syncs the carved bed back into `glacier`.
///
/// Demonstrates decoupled engine composition: `simbiguity-glaciers` emits plain
/// abrasion rates (`m/s`), and the caller integrates them into `Heightfield`.
/// Because basal ice thickness and sliding peak across the full width of the
/// valley tongue (and drop to zero on the dry upper ridges), carving widens and
/// flattens the sharp V-apex into a classic U-shaped glacial trough.
pub(crate) fn apply_carving_step(
    glacier: &mut Glacier,
    hf: &mut Heightfield,
    years: f64,
    carve_multiplier: f64,
) {
    let dt_s = years * simbiguity_glaciers::SECONDS_PER_YEAR;
    let abrasion = glacier.abrasion_rate();
    let thick = glacier.thickness();
    let n = hf.heights.len().min(abrasion.len());
    let mut changed = false;

    for i in 0..n {
        let rate = abrasion[i];
        let h = thick[i];
        if rate > 0.0 && h > 12.0 {
            // Subglacial quarrying + abrasion acts strongest under thick, sliding valley ice;
            // dry upper V-walls (h <= 12 m) remain completely untouched!
            let pressure_weight = clamp_f64((h - 12.0) / 90.0, 0.0, 1.0);
            let cut = (rate * dt_s * carve_multiplier * pressure_weight).min(6.5);
            hf.heights[i] = (hf.heights[i] - cut).max(1250.0);
            changed = true;
        }
    }

    if changed {
        // Lateral subglacial wall undercutting / trimline smoothing under thick ice
        // widens the valley floor into a smooth parabolic U-trough.
        let w = hf.width;
        let h_rows = hf.height;
        let prev = hf.heights.clone();
        for iz in 1..(h_rows - 1) {
            let row = iz * w;
            for ix in 1..(w - 1) {
                let idx = row + ix;
                if thick[idx] > 28.0 {
                    let z_avg = 0.5 * (prev[idx - w] + prev[idx + w]);
                    let x_avg = 0.5 * (prev[idx - 1] + prev[idx + 1]);
                    let target = 0.72 * z_avg + 0.28 * x_avg;
                    if target < prev[idx] {
                        // Preferentially widen inward walls without raising the carved floor.
                        hf.heights[idx] = prev[idx] + 0.26 * (target - prev[idx]);
                    } else {
                        hf.heights[idx] = prev[idx] + 0.06 * (target - prev[idx]);
                    }
                }
            }
        }
        let _ = glacier.set_bed(&hf.heights);
    }
}
