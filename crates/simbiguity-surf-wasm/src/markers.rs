//! Instanced breaking-crest sea spray droplets and floating oceanographic
//! drifter buoys for `simbiguity-surf-wasm`.

use std::vec;
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_math::float::cos;
use simbiguity_math::Vec3;
use simbiguity_surf::{angular_frequency_from_period, SurfZone};

use crate::noise::hash01;
use crate::presets::{
    world_to_render, PresetKind, CELL_SIZE_M, DOMAIN_X_M, DOMAIN_Z_M, GRID_H, GRID_W,
};

/// Floating oceanographic drift buoy tracked in world `(x_m, z_m)` coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriftBuoy {
    /// Cross-shore position (`m`).
    pub x_m: f64,
    /// Alongshore position (`m`).
    pub z_m: f64,
}

/// Default initial drift buoys seeded for rip-current and longshore presets.
pub(crate) fn default_buoys(kind: PresetKind) -> Vec<DriftBuoy> {
    match kind {
        PresetKind::Rip => vec![
            DriftBuoy {
                x_m: DOMAIN_X_M * 0.56,
                z_m: DOMAIN_Z_M * 0.49,
            },
            DriftBuoy {
                x_m: DOMAIN_X_M * 0.50,
                z_m: DOMAIN_Z_M * 0.51,
            },
            DriftBuoy {
                x_m: DOMAIN_X_M * 0.42,
                z_m: DOMAIN_Z_M * 0.50,
            },
            DriftBuoy {
                x_m: DOMAIN_X_M * 0.60,
                z_m: DOMAIN_Z_M * 0.41,
            },
            DriftBuoy {
                x_m: DOMAIN_X_M * 0.60,
                z_m: DOMAIN_Z_M * 0.59,
            },
        ],
        PresetKind::Longshore => vec![
            DriftBuoy {
                x_m: DOMAIN_X_M * 0.56,
                z_m: DOMAIN_Z_M * 0.28,
            },
            DriftBuoy {
                x_m: DOMAIN_X_M * 0.59,
                z_m: DOMAIN_Z_M * 0.45,
            },
            DriftBuoy {
                x_m: DOMAIN_X_M * 0.54,
                z_m: DOMAIN_Z_M * 0.64,
            },
        ],
        _ => Vec::new(),
    }
}

/// Generates instanced white sea-spray mist puffs lifted off active breaking wave crests.
pub(crate) fn build_spray_offsets(sim: &SurfZone) -> Vec<Vec3> {
    let w = GRID_W;
    let h = GRID_H;
    let omega = angular_frequency_from_period(sim.params().wave_period);
    let time = sim.state().time;
    let phase = sim.phase();
    let brk = sim.breaker_intensity();
    let curl = sim.curl_amount();
    let wh = sim.wave_height();
    let eta = sim.surface_elevation();
    let bed = sim.bed();

    let mut out = Vec::with_capacity(180);
    for iz in (1..h - 1).step_by(2) {
        let row = iz * w;
        for ix in (2..w - 4).step_by(2) {
            let idx = row + ix;
            let b_int = brk[idx];
            let c_loc = curl[idx];
            // Only plunging/curling crests loft visible spray mist into the air.
            if b_int < 0.42 || c_loc < 0.25 || eta[idx] <= bed[idx] + 0.15 {
                continue;
            }
            let psi = phase[idx] - omega * time;
            let crest = cos(psi);
            if crest < 0.72 {
                continue;
            }
            let wx =
                (ix as f64 + 0.5) * CELL_SIZE_M + (0.35 + 1.45 * c_loc) * wh[idx] * crest * crest;
            let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
            let jitter_x = (hash01(ix as u32, iz as u32, 11) - 0.5) * 0.55;
            let jitter_z = (hash01(ix as u32, iz as u32, 23) - 0.5) * 0.75;
            let lift = 0.12 + (0.28 + 0.52 * c_loc) * b_int * hash01(ix as u32, iz as u32, 37);
            let wy = eta[idx] + (0.10 + 0.28 * c_loc) * wh[idx] + lift;
            out.push(world_to_render(wx + jitter_x, wy, wz + jitter_z));
        }
    }
    out
}

/// Converts floating drift buoys into instanced render positions bobbing on the surf.
pub(crate) fn build_buoy_offsets(sim: &SurfZone, buoys: &[DriftBuoy]) -> Vec<Vec3> {
    let mut out = Vec::with_capacity(buoys.len());
    for b in buoys {
        let y = sim
            .elevation_at(b.x_m, b.z_m)
            .max(sim.bed_at(b.x_m, b.z_m) + 0.05)
            + 0.16;
        out.push(world_to_render(b.x_m, y, b.z_m));
    }
    out
}

/// Advances floating drift buoys along the `SurfZone` depth-averaged velocity field.
pub(crate) fn step_buoys(sim: &SurfZone, buoys: &mut [DriftBuoy], dt: f64) {
    let x_min = 2.0 * CELL_SIZE_M;
    let x_max = DOMAIN_X_M * 0.74;
    for b in buoys.iter_mut() {
        let (ux, uz) = sim.velocity_at(b.x_m, b.z_m);
        b.x_m = (b.x_m + ux * dt).clamp(x_min, x_max);
        b.z_m = ((b.z_m + uz * dt) % DOMAIN_Z_M + DOMAIN_Z_M) % DOMAIN_Z_M;
    }
}
