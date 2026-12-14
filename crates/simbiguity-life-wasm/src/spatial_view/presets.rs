//! Spatial landscape preset definitions, initial conditions, and seasonal habitat helpers.

use core::f64::consts::TAU;
use std::vec;
use std::vec::Vec;

use simbiguity_life::{
    HabitatCell, HabitatGrid, LifeError, LocalDynamics, RosenzweigMacArthurParams,
    SpatialPopulations, SpeciesConfig,
};
use simbiguity_math::{
    clamp_f64,
    float::{exp, sin},
};

/// Grid edge length (cells) for the interactive browser landscape map.
pub(crate) const SPATIAL_NX: usize = 64;
/// Grid depth (cells) for the interactive browser landscape map.
pub(crate) const SPATIAL_NZ: usize = 64;
/// Cell spacing in world units (`64 × 0.5 = 32.0` world units per side).
pub(crate) const CELL_SIZE: f64 = 0.5;
/// Period of one full north–south grazing cycle in the seasonal migration preset.
pub(crate) const SEASON_PERIOD: f64 = 36.0;

/// Built-in spatial ecology presets for the browser map panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SpatialPreset {
    /// Rabbits released in one corner invading an empty island as a Fisher–KPP wave.
    Invasion,
    /// Foxes following rabbits: Rosenzweig–MacArthur spiral waves and patches.
    Spirals,
    /// A central predator-free refuge rescuing prey from collapse.
    Refuge,
    /// Seasonal grazing band shifting north–south with migrating herds.
    Migration,
}

impl SpatialPreset {
    pub(crate) fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Invasion),
            1 => Some(Self::Spirals),
            2 => Some(Self::Refuge),
            3 => Some(Self::Migration),
            _ => None,
        }
    }

    pub(crate) fn slug(self) -> &'static str {
        match self {
            Self::Invasion => "invasion",
            Self::Spirals => "spirals",
            Self::Refuge => "refuge",
            Self::Migration => "migration",
        }
    }
}

/// Synchronized well-mixed 0D Rosenzweig–MacArthur point baseline (`D = 0`, no refuge).
pub(crate) struct PointBaseline {
    pub u: f64,
    pub v: f64,
    pub k: f64,
    pub rm: RosenzweigMacArthurParams,
}

impl PointBaseline {
    pub(crate) fn step(&mut self, dt: f64) {
        let substeps = ((dt / 0.05) as usize).saturating_add(1);
        let h = dt / (substeps as f64);
        let p = &self.rm;
        let k = self.k;
        let deriv = |u: f64, v: f64| -> (f64, f64) {
            let u = u.max(0.0);
            let v = v.max(0.0);
            let eat = (p.predation_rate * u * v) / (p.half_saturation + u);
            (
                p.prey_growth * u * (1.0 - u / k) - eat,
                p.conversion * eat - p.predator_mortality * v,
            )
        };
        for _ in 0..substeps {
            let (k1u, k1v) = deriv(self.u, self.v);
            let (k2u, k2v) = deriv(self.u + 0.5 * h * k1u, self.v + 0.5 * h * k1v);
            let (k3u, k3v) = deriv(self.u + 0.5 * h * k2u, self.v + 0.5 * h * k2v);
            let (k4u, k4v) = deriv(self.u + h * k3u, self.v + h * k3v);
            self.u = (self.u + (h / 6.0) * (k1u + 2.0 * k2u + 2.0 * k3u + k4u)).max(0.0);
            self.v = (self.v + (h / 6.0) * (k1v + 2.0 * k2v + 2.0 * k3v + k4v)).max(0.0);
        }
    }
}

/// Constructed spatial + synchronized point-model pair and warm-up schedule for a preset.
pub(crate) struct PresetSetup {
    pub sim: SpatialPopulations,
    pub point: PointBaseline,
    pub warmup_steps: usize,
    pub warmup_dt: f64,
}

/// Builds the spatial simulation and matching 1×1 point baseline for `preset`.
#[inline(never)]
pub(crate) fn build_preset(
    preset: SpatialPreset,
    diffusion: f64,
    advection: f64,
    stochastic: bool,
    seed: u64,
) -> Result<PresetSetup, LifeError> {
    let grid = HabitatGrid::new(SPATIAL_NX, SPATIAL_NZ, CELL_SIZE)?;
    let noise = if stochastic {
        if preset == SpatialPreset::Refuge {
            0.06
        } else {
            0.05
        }
    } else {
        0.0
    };

    let (habitat, species, rm, pt_k, warmup_steps, warmup_dt) = match preset {
        SpatialPreset::Invasion => (
            vec![HabitatCell::uniform(1.0); grid.len()],
            vec![
                SpeciesConfig::prey(diffusion, advection, 0.0),
                SpeciesConfig::predator(diffusion, advection * 0.5, 0.0),
            ],
            RosenzweigMacArthurParams::spirals(),
            1.0,
            40,
            0.35,
        ),
        SpatialPreset::Spirals => {
            let d_eff = diffusion.max(0.08);
            (
                vec![HabitatCell::uniform(1.0); grid.len()],
                vec![
                    SpeciesConfig::prey(d_eff, advection, 0.0),
                    SpeciesConfig::predator(d_eff, advection * 0.5, 0.0),
                ],
                RosenzweigMacArthurParams::spirals(),
                1.0,
                95,
                0.5,
            )
        }
        SpatialPreset::Refuge => {
            let d_eff = diffusion.max(0.10);
            (
                vec![HabitatCell::uniform(1.0); grid.len()],
                vec![
                    SpeciesConfig::prey(d_eff, advection, 0.55),
                    SpeciesConfig::predator(d_eff, advection * 0.5, 0.55),
                ],
                RosenzweigMacArthurParams {
                    prey_growth: 1.0,
                    predation_rate: 1.45,
                    half_saturation: 0.16,
                    conversion: 0.65,
                    predator_mortality: 0.22,
                },
                1.0,
                80,
                0.35,
            )
        }
        SpatialPreset::Migration => {
            let d_eff = diffusion.max(0.12);
            let adv_eff = if advection > 0.0 { advection } else { 2.2 };
            (
                seasonal_habitat(grid, 0.0),
                vec![
                    SpeciesConfig::prey(d_eff, adv_eff, 0.0),
                    SpeciesConfig::predator(d_eff * 0.85, adv_eff * 0.65, 0.0),
                ],
                RosenzweigMacArthurParams {
                    prey_growth: 0.9,
                    predation_rate: 0.75,
                    half_saturation: 0.35,
                    conversion: 0.65,
                    predator_mortality: 0.18,
                },
                0.65,
                60,
                0.35,
            )
        }
    };

    let mut sim = SpatialPopulations::with_dynamics(
        grid,
        habitat,
        species,
        LocalDynamics::RosenzweigMacArthur(rm),
    )?
    .with_stochastic(noise, seed)?;

    seed_preset_field(&mut sim, preset)?;

    let (pt_u, pt_v) = if preset == SpatialPreset::Refuge {
        (0.55, 0.55)
    } else {
        (sim.mean_density(0), sim.mean_density(1))
    };
    let point = PointBaseline {
        u: pt_u,
        v: pt_v,
        k: pt_k,
        rm,
    };

    Ok(PresetSetup {
        sim,
        point,
        warmup_steps,
        warmup_dt,
    })
}

fn seed_preset_field(sim: &mut SpatialPopulations, preset: SpatialPreset) -> Result<(), LifeError> {
    let grid = sim.grid();
    match preset {
        SpatialPreset::Invasion => {
            for iz in 0..10 {
                for ix in 0..10 {
                    let d2 = (ix as f64) * (ix as f64) + (iz as f64) * (iz as f64);
                    if d2 <= 64.0 {
                        sim.set_cell_density(ix, iz, 0, 1.0)?;
                    }
                }
            }
        }
        SpatialPreset::Spirals => {
            for iz in 0..SPATIAL_NZ {
                let zf = iz as f64 / (SPATIAL_NZ - 1) as f64;
                for ix in 0..SPATIAL_NX {
                    let xf = ix as f64 / (SPATIAL_NX - 1) as f64;
                    let u = clamp_f64(0.18 + 0.55 * (xf - 0.35), 0.04, 0.95);
                    let v = clamp_f64(0.30 + 0.45 * (zf - 0.35), 0.04, 0.95);
                    sim.set_cell_density(ix, iz, 0, u)?;
                    sim.set_cell_density(ix, iz, 1, v)?;
                }
            }
        }
        SpatialPreset::Refuge => {
            let refuge_cells = circle_cells(SPATIAL_NX / 2, SPATIAL_NZ / 2, 7.5);
            sim.add_refuge(&refuge_cells);
        }
        SpatialPreset::Migration => {
            let w = grid.width();
            let d = grid.depth();
            sim.release_patch(w * 0.5, d * 0.25, 4.5, 0, 26.0)?;
            sim.release_patch(w * 0.38, d * 0.32, 3.8, 1, 14.0)?;
        }
    }
    Ok(())
}

/// Lists all grid cells inside a circle of radius `radius_cells` around `(cx, cz)`.
pub(crate) fn circle_cells(cx: usize, cz: usize, radius_cells: f64) -> Vec<(usize, usize)> {
    let r2 = radius_cells * radius_cells;
    let r_i = (radius_cells as isize) + 1;
    let mut cells = Vec::new();
    for dz in -r_i..=r_i {
        let iz = cz as isize + dz;
        if iz < 0 || iz >= SPATIAL_NZ as isize {
            continue;
        }
        for dx in -r_i..=r_i {
            let ix = cx as isize + dx;
            if ix < 0 || ix >= SPATIAL_NX as isize {
                continue;
            }
            let dist2 = (dx * dx + dz * dz) as f64;
            if dist2 <= r2 {
                cells.push((ix as usize, iz as usize));
            }
        }
    }
    cells
}

/// World-space Z coordinate of peak seasonal grazing at simulation `time`.
pub(crate) fn grazing_peak_z(grid: HabitatGrid, time: f64) -> f64 {
    let phase = sin(TAU * time / SEASON_PERIOD);
    grid.origin_z + grid.depth() * (0.5 + 0.30 * phase)
}

/// Builds a north–south seasonal grazing carrying-capacity field at `time`.
pub(crate) fn seasonal_habitat(grid: HabitatGrid, time: f64) -> Vec<HabitatCell> {
    let peak_z = grazing_peak_z(grid, time);
    let band_width = grid.depth() * 0.24;
    let inv_2sig2 = 1.0 / (2.0 * band_width * band_width);
    let mut cells = Vec::with_capacity(grid.len());
    for iz in 0..grid.nz {
        let wz = grid.origin_z + (iz as f64 + 0.5) * grid.cell_size;
        let dz = wz - peak_z;
        let k = 0.22 + 1.15 * exp(-(dz * dz) * inv_2sig2);
        for _ix in 0..grid.nx {
            cells.push(HabitatCell::uniform(k));
        }
    }
    cells
}
