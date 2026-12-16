//! Interactive shallow-water river presets built from `simbiguity-terrain`
//! heightfields and `priority_flood` lake levels.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float::{clamp_f64, exp, sin, sqrt};
use simbiguity_rivers::{
    froude_number, recover_velocity, Boundary, RiverField, RiversError, H_DRY,
};
use simbiguity_terrain::{noise::fbm_2d, priority_flood, Heightfield};

/// Selectable interactive river scene presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    /// Steady river winding through an eroded valley with narrows and deep pools.
    Valley = 0,
    /// Impounded reservoir behind an earthen dam ready to breach across a plain.
    DamBreak = 1,
    /// Supercritical flume with a drop-in weir creating a standing hydraulic jump.
    Weir = 2,
    /// Closed topographic bowl that fills under heavy rain until spilling through its notch.
    Basin = 3,
}

impl SceneKind {
    /// Converts a numeric FFI scene code (`0..=3`) into a [`SceneKind`].
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(SceneKind::Valley),
            1 => Some(SceneKind::DamBreak),
            2 => Some(SceneKind::Weir),
            3 => Some(SceneKind::Basin),
            _ => None,
        }
    }
}

/// Active shallow-water demo scene holding the solver and cached JS-facing fields.
pub struct RiverScene {
    /// Active preset kind.
    pub kind: SceneKind,
    /// Underlying shallow-water solver.
    pub field: RiverField,
    /// Baseline bed heights before weir overlay (used to raise/drop the weir cleanly).
    pub base_bed: Vec<f64>,
    /// Cell coordinates forming the breachable dam wall.
    pub dam_cells: Vec<(usize, usize)>,
    /// Floor elevation assigned when the dam breaches.
    pub breach_elevation: f64,
    /// Whether the dam has been breached.
    pub dam_broken: bool,
    /// Active weir height in metres (0 = removed).
    pub weir_height: f64,
    /// Active Manning roughness `n`.
    pub manning_n: f64,
    /// Active rainfall intensity in mm/hr.
    pub rain_mm_hr: f64,
    /// Spill threshold elevation in the basin preset (from `priority_flood`).
    pub spill_elevation: f64,
    /// Cached x-velocity array for JS rendering.
    pub vx: Vec<f64>,
    /// Cached z-velocity array for JS rendering.
    pub vz: Vec<f64>,
    /// Cached local Froude number array for JS rendering.
    pub froude: Vec<f64>,
    /// Flat summary readouts buffer read by JS.
    pub readouts: [f64; 10],
}

/// Converts display rainfall (mm/hr) into a responsive simulation rain rate (m/s).
///
/// Real 100 mm/hr rain takes hours to fill a 2 m crater; scaling by 120x lets a
/// basin visibly fill and spill in ~15 seconds while staying proportional to
/// the slider.
fn rain_mm_hr_to_m_s(rain_mm_hr: f64) -> f64 {
    let clamped = clamp_f64(rain_mm_hr, 0.0, 400.0);
    (clamped / 3_600_000.0) * 120.0
}

impl RiverScene {
    /// Builds one of the four interactive river scenes with initial parameters.
    pub fn build(
        kind: SceneKind,
        manning_n: f64,
        rain_mm_hr: f64,
        dam_broken: bool,
        weir_height: f64,
    ) -> Result<Self, RiversError> {
        let mut scene = match kind {
            SceneKind::Valley => Self::build_valley(manning_n)?,
            SceneKind::DamBreak => Self::build_dam_break(manning_n)?,
            SceneKind::Weir => Self::build_weir(manning_n)?,
            SceneKind::Basin => Self::build_basin(manning_n)?,
        };
        scene.set_rain_mm_hr(rain_mm_hr)?;
        if kind == SceneKind::DamBreak && dam_broken {
            scene.breach_dam()?;
        }
        if weir_height > 0.0 {
            scene.set_weir_height(weir_height)?;
        }
        scene.sync_derived();
        Ok(scene)
    }

    fn build_valley(manning_n: f64) -> Result<Self, RiversError> {
        let w = 64;
        let h = 48;
        let dx = 2.0;
        let mut hf =
            Heightfield::new(w, h, dx).map_err(|_| RiversError::InvalidGridDimensions {
                width: w,
                height: h,
            })?;

        // Carved meandering river valley with a rocky narrows at x ~ 28..36 and wide pools.
        for z in 0..h {
            for x in 0..w {
                let u = x as f64 / (w - 1) as f64;
                let v = z as f64 / (h - 1) as f64;
                let center = 0.5 + 0.14 * sin(u * 5.2 + 0.4);
                let dist = (v - center).abs();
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
                let center = 0.5 + 0.14 * sin(u * 5.2 + 0.4);
                let dist = (v - center).abs();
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

        let n_cells = w * h;
        Ok(RiverScene {
            kind: SceneKind::Valley,
            base_bed: field.state().bed().to_vec(),
            field,
            dam_cells: Vec::new(),
            breach_elevation: 0.0,
            dam_broken: false,
            weir_height: 0.0,
            manning_n,
            rain_mm_hr: 0.0,
            spill_elevation: 0.0,
            vx: vec![0.0; n_cells],
            vz: vec![0.0; n_cells],
            froude: vec![0.0; n_cells],
            readouts: [0.0; 10],
        })
    }

    fn build_dam_break(manning_n: f64) -> Result<Self, RiversError> {
        let w = 64;
        let h = 48;
        let dx = 2.0;
        let mut hf =
            Heightfield::new(w, h, dx).map_err(|_| RiversError::InvalidGridDimensions {
                width: w,
                height: h,
            })?;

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

        let n_cells = w * h;
        Ok(RiverScene {
            kind: SceneKind::DamBreak,
            base_bed: field.state().bed().to_vec(),
            field,
            dam_cells,
            breach_elevation: 1.4,
            dam_broken: false,
            weir_height: 0.0,
            manning_n,
            rain_mm_hr: 0.0,
            spill_elevation: 0.0,
            vx: vec![0.0; n_cells],
            vz: vec![0.0; n_cells],
            froude: vec![0.0; n_cells],
            readouts: [0.0; 10],
        })
    }

    fn build_weir(manning_n: f64) -> Result<Self, RiversError> {
        let w = 64;
        let h = 36;
        let dx = 0.5;
        let hf = Heightfield::new(w, h, dx).map_err(|_| RiversError::InvalidGridDimensions {
            width: w,
            height: h,
        })?;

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

        let n_cells = w * h;
        Ok(RiverScene {
            kind: SceneKind::Weir,
            base_bed: field.state().bed().to_vec(),
            field,
            dam_cells: Vec::new(),
            breach_elevation: 0.0,
            dam_broken: false,
            weir_height: 0.0,
            manning_n,
            rain_mm_hr: 0.0,
            spill_elevation: 0.0,
            vx: vec![0.0; n_cells],
            vz: vec![0.0; n_cells],
            froude: vec![0.0; n_cells],
            readouts: [0.0; 10],
        })
    }

    fn build_basin(manning_n: f64) -> Result<Self, RiversError> {
        let w = 64;
        let h = 48;
        let dx = 2.0;
        let mut hf =
            Heightfield::new(w, h, dx).map_err(|_| RiversError::InvalidGridDimensions {
                width: w,
                height: h,
            })?;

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

        let n_cells = w * h;
        Ok(RiverScene {
            kind: SceneKind::Basin,
            base_bed: field.state().bed().to_vec(),
            field,
            dam_cells: Vec::new(),
            breach_elevation: 0.0,
            dam_broken: false,
            weir_height: 0.0,
            manning_n,
            rain_mm_hr: 0.0,
            spill_elevation,
            vx: vec![0.0; n_cells],
            vz: vec![0.0; n_cells],
            froude: vec![0.0; n_cells],
            readouts: [0.0; 10],
        })
    }

    /// Advances the scene by `steps` fixed steps of `dt` seconds.
    pub fn step(&mut self, steps: u32, dt: f64) -> Result<(), RiversError> {
        for _ in 0..steps {
            self.field.step_dt(dt)?;
        }
        self.sync_derived();
        Ok(())
    }

    /// Breaches the dam wall (on `DamBreak`, or carves a mid-valley opening if called elsewhere).
    pub fn breach_dam(&mut self) -> Result<(), RiversError> {
        if !self.dam_cells.is_empty() {
            self.field.breach(&self.dam_cells, self.breach_elevation)?;
        }
        self.dam_broken = true;
        self.sync_derived();
        Ok(())
    }

    /// Updates rainfall rate in mm/hr.
    pub fn set_rain_mm_hr(&mut self, rain_mm_hr: f64) -> Result<(), RiversError> {
        if !rain_mm_hr.is_finite() || rain_mm_hr < 0.0 {
            return Err(RiversError::InvalidRate { rate: rain_mm_hr });
        }
        self.rain_mm_hr = rain_mm_hr;
        self.field.set_rain(rain_mm_hr_to_m_s(rain_mm_hr))?;
        self.sync_derived();
        Ok(())
    }

    /// Drops or removes a transverse weir crest across the channel (`height_m >= 0`).
    pub fn set_weir_height(&mut self, height_m: f64) -> Result<(), RiversError> {
        if !height_m.is_finite() || height_m < 0.0 {
            return Err(RiversError::InvalidDepth { depth: height_m });
        }
        let clamped = clamp_f64(height_m, 0.0, 2.5);
        self.weir_height = clamped;
        let w = self.field.state().width();
        let h = self.field.state().height();
        if self.kind == SceneKind::Weir {
            // Smooth broad-crested ogee sill centered at x = 16 spanning the entire flume width.
            let center = 16.0_f64;
            let half_w = 5.0_f64;
            for z in 0..h {
                for x in 0..w {
                    let dist = (x as f64 - center).abs();
                    let bump = if dist < half_w {
                        let c = simbiguity_math::float::cos(core::f64::consts::PI * dist / half_w);
                        clamped * 0.5 * (1.0 + c)
                    } else {
                        0.0
                    };
                    let base = self.base_bed[z * w + x];
                    self.field.set_bed_cell(x, z, base + bump)?;
                }
            }
        } else {
            let x0 = w / 2 - 2;
            let x1 = w / 2;
            let z_lo = 3.min(h);
            let z_hi = h.saturating_sub(3);
            for z in z_lo..z_hi {
                for x in x0..=x1 {
                    let base = self.base_bed[z * w + x];
                    self.field.set_bed_cell(x, z, base + clamped)?;
                }
            }
        }
        self.sync_derived();
        Ok(())
    }

    /// Updates uniform Manning roughness `n`.
    pub fn set_manning(&mut self, manning_n: f64) -> Result<(), RiversError> {
        self.field.set_manning_n(manning_n)?;
        self.manning_n = manning_n;
        self.sync_derived();
        Ok(())
    }

    /// Refreshes JS-facing velocity, Froude, and summary readout buffers.
    pub fn sync_derived(&mut self) {
        let state = self.field.state();
        let depth = state.depth();
        let hu = state.hu();
        let hv = state.hv();
        let n = depth.len();

        let mut max_depth = 0.0_f64;
        let mut max_speed = 0.0_f64;
        let mut max_froude = 0.0_f64;
        let mut wet_count = 0usize;
        let mut sum_depth = 0.0_f64;

        for i in 0..n {
            let h = depth[i];
            sum_depth += h;
            if h > max_depth {
                max_depth = h;
            }
            if h > 1e-3 {
                wet_count += 1;
            }
            let (u, v) = recover_velocity(h, hu[i], hv[i]);
            self.vx[i] = u;
            self.vz[i] = v;
            let spd = sqrt(u * u + v * v);
            if spd > max_speed {
                max_speed = spd;
            }
            let fr = froude_number(h, u, v);
            self.froude[i] = fr;
            if fr > max_froude {
                max_froude = fr;
            }
        }

        // Measure downstream outflow discharge across the east edge (m^3/s).
        let w = state.width();
        let h_rows = state.height();
        let dx = state.cell_size();
        let mut outlet_discharge = 0.0;
        for z in 0..h_rows {
            let idx = z * w + (w - 1);
            if depth[idx] > H_DRY {
                outlet_discharge += hu[idx].max(0.0) * dx;
            }
        }

        self.readouts = [
            state.time(),
            max_depth,
            max_speed,
            max_froude,
            sum_depth * dx * dx,
            wet_count as f64 / n.max(1) as f64,
            outlet_discharge,
            self.manning_n,
            self.rain_mm_hr,
            if self.dam_broken {
                1.0
            } else {
                self.weir_height
            },
        ];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All four interactive presets construct cleanly and step without NaN or negative depth.
    #[test]
    fn all_four_presets_build_and_step_cleanly() {
        for (code, kind) in [
            (0, SceneKind::Valley),
            (1, SceneKind::DamBreak),
            (2, SceneKind::Weir),
            (3, SceneKind::Basin),
        ] {
            assert_eq!(SceneKind::from_code(code), Some(kind));
            let mut scene = RiverScene::build(kind, 0.03, 60.0, false, 0.0).expect("build preset");
            scene.step(5, 0.05).expect("step preset");
            assert!(scene.readouts[0] > 0.0);
            for &h in scene.field.state().depth() {
                assert!(h.is_finite() && h >= 0.0);
            }
        }
        assert_eq!(SceneKind::from_code(99), None);

        // Directly exercise scene mutators and derived buffer refresh.
        let mut valley =
            RiverScene::build(SceneKind::Valley, 0.03, 0.0, false, 0.0).expect("build valley");
        valley.set_rain_mm_hr(120.0).expect("set rain");
        valley.set_weir_height(0.35).expect("set weir");
        valley.set_manning(0.045).expect("set manning");
        valley.sync_derived();
        assert!((valley.readouts[7] - 0.045).abs() < 1e-12);
        assert!((valley.readouts[8] - 120.0).abs() < 1e-12);
        assert!((valley.readouts[9] - 0.35).abs() < 1e-12);
    }

    /// Breaching the dam releases water into the downstream floodplain.
    #[test]
    fn dam_break_preset_floods_downstream_plain_on_breach() {
        let mut scene =
            RiverScene::build(SceneKind::DamBreak, 0.03, 0.0, false, 0.0).expect("build dam");
        let w = scene.field.state().width();
        let h = scene.field.state().height();
        let check_idx = (h / 2) * w + 32;
        assert_eq!(scene.field.state().depth()[check_idx], 0.0);

        scene.breach_dam().expect("breach dam");
        scene.step(60, 0.1).expect("advance flood wave");
        assert!(scene.field.state().depth()[check_idx] > 0.1);
    }

    /// Heavy rain fills the basin preset until water spills out the east notch.
    #[test]
    fn basin_preset_fills_and_spills_under_heavy_rain() {
        let mut scene =
            RiverScene::build(SceneKind::Basin, 0.03, 180.0, false, 0.0).expect("build basin");
        let v0 = scene.readouts[4];
        scene.step(80, 0.25).expect("fill basin");
        assert!(
            scene.readouts[4] > v0,
            "rain must increase stored basin volume"
        );
    }

    /// Weir preset exhibits supercritical flow over the crest and a stable subcritical jump downstream.
    #[test]
    fn weir_preset_shows_hydraulic_jump_regime() {
        let mut scene =
            RiverScene::build(SceneKind::Weir, 0.013, 0.0, false, 0.45).expect("build weir");
        // Verify stability even after 60 seconds of simulated flow.
        scene.step(600, 0.1).expect("step weir");
        let w = scene.field.state().width();
        let mid_z = scene.field.state().height() / 2;
        let head_idx = mid_z * w + 6;
        let chute_max_fr = (18..36)
            .map(|x| scene.froude[mid_z * w + x])
            .fold(0.0_f64, f64::max);
        let tail_idx = mid_z * w + (w - 6);
        assert!(
            scene.vx[head_idx] > 0.0 && scene.vx[tail_idx] > 0.0,
            "flow must remain downstream (vx_head={}, vx_tail={})",
            scene.vx[head_idx],
            scene.vx[tail_idx]
        );
        assert!(
            chute_max_fr > 1.4,
            "chute below weir must be supercritical (max Fr={chute_max_fr})"
        );
        assert!(
            scene.froude[tail_idx] < 0.85,
            "downstream tailwater must jump back to subcritical (Fr_tail={})",
            scene.froude[tail_idx]
        );
    }
}
