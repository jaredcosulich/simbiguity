//! Terrain and initial-condition preset builders for [`crate::scenes::RiverScene`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float::{exp, sin, sqrt};
use simbiguity_rivers::{Boundary, RiverField, RiversError};
use simbiguity_terrain::{noise::fbm_2d, priority_flood, Heightfield};

use crate::scenes::{RiverScene, SceneKind};

#[inline(never)]
fn new_heightfield(w: usize, h: usize, dx: f64) -> Result<Heightfield, RiversError> {
    Heightfield::new(w, h, dx).map_err(|_| RiversError::InvalidGridDimensions {
        width: w,
        height: h,
    })
}

#[inline(never)]
fn valley_center_dist(u: f64, v: f64) -> f64 {
    let center = 0.5 + 0.14 * sin(u * 5.2 + 0.4);
    (v - center).abs()
}

impl RiverScene {
    #[cold]
    #[inline(never)]
    fn finish_preset(
        kind: SceneKind,
        field: RiverField,
        manning_n: f64,
        dam_cells: Vec<(usize, usize)>,
        breach_elevation: f64,
        spill_elevation: f64,
    ) -> Self {
        let st = field.state();
        let n_cells = st.width() * st.height();
        Self {
            kind,
            base_bed: st.bed().to_vec(),
            field,
            dam_cells,
            breach_elevation,
            dam_broken: false,
            weir_height: 0.0,
            manning_n,
            rain_mm_hr: 0.0,
            spill_elevation,
            vx: vec![0.0; n_cells],
            vz: vec![0.0; n_cells],
            froude: vec![0.0; n_cells],
            readouts: [0.0; 10],
            bed_generation: 0,
        }
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn build_valley(manning_n: f64) -> Result<Self, RiversError> {
        let w = 64;
        let h = 48;
        let dx = 2.0;
        let mut hf = new_heightfield(w, h, dx)?;

        // Carved meandering river valley with a rocky narrows at x ~ 28..36 and wide pools.
        for z in 0..h {
            for x in 0..w {
                let u = x as f64 / (w - 1) as f64;
                let v = z as f64 / (h - 1) as f64;
                let dist = valley_center_dist(u, v);
                // Narrow gorge in the middle third, wide pools upstream and downstream.
                let gorge = exp(-((u - 0.50) * (u - 0.50)) / 0.018);
                let half_width = 0.22 - 0.125 * gorge;
                let bank = (dist / half_width).max(0.0);
                let channel_wall = 4.2 * bank * bank;
                let slope = 4.8 * (1.0 - u);
                // Slight pool hollows upstream and downstream of the narrows.
                let pool_up = -0.45 * exp(-((u - 0.22) * (u - 0.22)) / 0.012) * exp(-bank * bank);
                let pool_dn = -0.45 * exp(-((u - 0.78) * (u - 0.78)) / 0.015) * exp(-bank * bank);
                let n = 0.35 * fbm_2d(u * 6.0, v * 6.0, 3, 17);
                hf.heights[z * w + x] = (slope + channel_wall + pool_up + pool_dn + n).max(0.0);
            }
        }

        // Use simbiguity-terrain's Priority-Flood to seed natural initial pool levels.
        let (_filled, lake_depth) = priority_flood(w, h, &hf.heights);

        let mut field = RiverField::new(w, h, &hf.heights, dx, manning_n)?;
        field.set_boundaries(
            Boundary::Closed,
            Boundary::Open,
            Boundary::Closed,
            Boundary::Closed,
        );

        // Seed river channel depth plus Priority-Flood pool depressions.
        for z in 0..h {
            for x in 0..w {
                let u = x as f64 / (w - 1) as f64;
                let v = z as f64 / (h - 1) as f64;
                let dist = valley_center_dist(u, v);
                let init_h = if dist < 0.12 { 0.85 } else { 0.0 } + lake_depth[z * w + x];
                if init_h > 0.0 {
                    field.set_cell_state(x, z, init_h, 0.9, 0.0)?;
                }
            }
        }

        // Headwater springs feeding the upper valley.
        for z in 18..30 {
            field.add_source(2, z, 2.4)?;
        }

        // Pre-warm slightly so the river already accelerates visibly through the narrows.
        for _ in 0..35 {
            field.step(Seconds(0.15));
        }

        Ok(Self::finish_preset(
            SceneKind::Valley,
            field,
            manning_n,
            Vec::new(),
            0.0,
            0.0,
        ))
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn build_dam_break(manning_n: f64) -> Result<Self, RiversError> {
        let w = 64;
        let h = 48;
        let dx = 2.0;
        let mut hf = new_heightfield(w, h, dx)?;

        let dam_x0 = 20;
        let dam_x1 = 22;
        let mut dam_cells = Vec::new();

        for z in 0..h {
            for x in 0..w {
                let u = x as f64 / (w - 1) as f64;
                let v = z as f64 / (h - 1) as f64;
                let dist_center = (v - 0.5).abs();
                let base_slope = 2.2 * (1.0 - u);
                // Upstream confined valley behind dam; broad dry plain downstream with gentle topography.
                let side_walls = if x <= dam_x1 {
                    5.5 * (dist_center * 2.2).powi(2)
                } else {
                    1.2 * (dist_center * 1.8).powi(2)
                };
                let relief = 0.25 * fbm_2d(u * 5.0, v * 5.0, 3, 41);
                let mut elev = (base_slope + side_walls + relief).max(0.0);

                // Earthen dam wall across x = 20..=22.
                if (dam_x0..=dam_x1).contains(&x) {
                    elev = elev.max(5.8);
                    if (18..30).contains(&z) {
                        dam_cells.push((x, z));
                    }
                }
                hf.heights[z * w + x] = elev;
            }
        }

        let mut field = RiverField::new(w, h, &hf.heights, dx, manning_n)?;
        field.set_boundaries(
            Boundary::Closed,
            Boundary::Open,
            Boundary::Closed,
            Boundary::Closed,
        );

        // Impound deep still reservoir behind the dam (surface elevation 4.9 m).
        for z in 0..h {
            for x in 0..dam_x0 {
                let bed_z = hf.heights[z * w + x];
                if bed_z < 4.9 {
                    field.set_depth(x, z, 4.9 - bed_z)?;
                }
            }
        }

        Ok(Self::finish_preset(
            SceneKind::DamBreak,
            field,
            manning_n,
            dam_cells,
            1.4,
            0.0,
        ))
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn build_weir(manning_n: f64) -> Result<Self, RiversError> {
        let w = 64;
        let h = 36;
        let dx = 0.5;
        let hf = new_heightfield(w, h, dx)?;

        let mut field = RiverField::new(w, h, &hf.heights, dx, manning_n)?;
        // Subcritical headpool feeding the weir (q ≈ 0.52 m^2/s) and subcritical tailwater
        // holding a stationary Belanger hydraulic jump downstream of the crest.
        let h_head = 0.92;
        let u_head = 0.56;
        let h_tail = 0.52;
        let u_tail = (h_head * u_head) / h_tail;

        field.set_boundaries(
            Boundary::FixedInflow {
                depth: h_head,
                velocity: u_head,
            },
            Boundary::FixedDepth { depth: h_tail },
            Boundary::Closed,
            Boundary::Closed,
        );

        // Seed upstream headpool, supercritical chute, and subcritical tailwater.
        for z in 0..h {
            for x in 0..w {
                if x < 18 {
                    field.set_cell_state(x, z, h_head, u_head, 0.0)?;
                } else if x < 36 {
                    field.set_cell_state(x, z, 0.18, 2.9, 0.0)?;
                } else {
                    field.set_cell_state(x, z, h_tail, u_tail, 0.0)?;
                }
            }
        }

        Ok(Self::finish_preset(
            SceneKind::Weir,
            field,
            manning_n,
            Vec::new(),
            0.0,
            0.0,
        ))
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn build_basin(manning_n: f64) -> Result<Self, RiversError> {
        let w = 64;
        let h = 48;
        let dx = 2.0;
        let mut hf = new_heightfield(w, h, dx)?;

        // Closed bowl centered at (0.42, 0.50) with a carved spillway notch on the east rim.
        for z in 0..h {
            for x in 0..w {
                let u = x as f64 / (w - 1) as f64;
                let v = z as f64 / (h - 1) as f64;
                let dx_c = (u - 0.40) * 1.45;
                let dz_c = v - 0.50;
                let r = sqrt(dx_c * dx_c + dz_c * dz_c);
                let rim = 3.8 * (1.0 - exp(-(r * r) / 0.095));
                let outer_drop = if u > 0.62 {
                    3.2 * ((u - 0.62) / 0.38)
                } else {
                    0.0
                };
                // Spillway notch cutting across the east rim around v = 0.50.
                let notch = if u > 0.52 {
                    1.65 * exp(-((v - 0.50) * (v - 0.50)) / 0.008)
                } else {
                    0.0
                };
                let n = 0.22 * fbm_2d(u * 5.0, v * 5.0, 3, 93);
                hf.heights[z * w + x] = (rim - outer_drop - notch + n + 0.6).max(0.0);
            }
        }

        // Priority-Flood finds the exact depression spill threshold elevation.
        let (filled, lake_depth) = priority_flood(w, h, &hf.heights);
        let center_idx = (h / 2) * w + (w * 2 / 5);
        let spill_elevation = filled[center_idx];

        let mut field = RiverField::new(w, h, &hf.heights, dx, manning_n)?;
        field.set_boundaries(
            Boundary::Closed,
            Boundary::Open,
            Boundary::Closed,
            Boundary::Closed,
        );

        // Start with a shallow pool at 35% of the basin's spill capacity so rain fills it dramatically.
        for z in 0..h {
            for x in 0..w {
                let d = lake_depth[z * w + x];
                if d > 0.0 {
                    field.set_depth(x, z, d * 0.35)?;
                }
            }
        }

        Ok(Self::finish_preset(
            SceneKind::Basin,
            field,
            manning_n,
            Vec::new(),
            0.0,
            spill_elevation,
        ))
    }
}
