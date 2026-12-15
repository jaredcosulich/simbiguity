//! Determinism probes and golden-fingerprint tests for `simbiguity-optics-wasm`.

use simbiguity_core::Fingerprint;
use simbiguity_math::Vec3;
use simbiguity_optics::{
    caustic_irradiance_grid, fresnel_transmittance, water_lens_focal_depth, water_lens_heights,
};
use simbiguity_waves::{Tank, TankParams};

use crate::{sun_vector, PoolSession, POOL_COURANT, POOL_WAVE_SPEED};

/// Computes a 64-bit FNV-1a fingerprint of a pool session's surface state.
pub(crate) fn fingerprint_pool(pool: &PoolSession) -> u64 {
    let mut fp = Fingerprint::new();
    fp.usize(pool.tank.nx());
    fp.usize(pool.tank.ny());
    fp.f64(pool.cell_size);
    fp.f64(pool.tank.time());
    fp.u8(u8::from(pool.lens_heights.is_some()));
    fp.f64(pool.lens_radius);
    fp.f64s(pool.heights());
    let out = fp.finish();
    if out == 0 {
        1
    } else {
        out
    }
}

/// Runs a compact 16×16 ripple-pool or water-lens caustic evaluation and hashes
/// the heightfield, Fresnel transmittance, and floor irradiance map.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let nx = 16usize;
    let ny = 16usize;
    let cell_size = 0.02;
    let n_water = 1.333;
    let sun = sun_vector(75.0, 25.0).unwrap_or(Vec3::Y);

    let mut fp = Fingerprint::new();
    fp.f64(fresnel_transmittance(sun.y, 1.0, n_water));

    if scenario % 2 == 0 {
        let width = (nx - 1) as f64 * cell_size;
        let height = (ny - 1) as f64 * cell_size;
        let dt = POOL_COURANT * cell_size / POOL_WAVE_SPEED;
        if let Ok(mut tank) = Tank::new(TankParams {
            width,
            height,
            spacing: cell_size,
            wave_speed: POOL_WAVE_SPEED,
            dt,
            absorbing_width: 6.0 * cell_size,
        }) {
            let x = 0.10 + 0.10 * (f64::from(seed % 100) / 100.0);
            let y = 0.10 + 0.10 * (f64::from((seed / 100) % 100) / 100.0);
            let _ = tank.drop_impulse(x, y, 0.06, 0.015);
            for _ in 0..steps.min(64) {
                tank.advance();
            }
            fp.f64(tank.time());
            fp.f64s(tank.field());
            if let Ok(map) =
                caustic_irradiance_grid(tank.field(), nx, ny, cell_size, sun, 1.0, n_water)
            {
                fp.f64(map.flat_irradiance)
                    .f64(map.incident_power)
                    .f64(map.transmitted_power)
                    .f64(map.mean_ratio())
                    .f64(map.peak_ratio());
                fp.f64s(&map.irradiance);
            }
        }
    } else {
        let radius = 0.20 + 0.05 * (f64::from(seed % 10) / 10.0);
        let depth = 0.6 + 0.1 * f64::from(steps.min(32));
        if let Ok(focus) = water_lens_focal_depth(radius, n_water) {
            fp.f64(focus);
        }
        if let Ok(heights) = water_lens_heights(nx, ny, cell_size, radius, 0.08) {
            fp.f64s(&heights);
            if let Ok(map) =
                caustic_irradiance_grid(&heights, nx, ny, cell_size, sun, depth, n_water)
            {
                fp.f64(map.mean_ratio()).f64(map.peak_ratio());
                fp.f64s(&map.irradiance);
            }
        }
    }

    let out = fp.finish();
    if out == 0 {
        1
    } else {
        out
    }
}

/// Runs `probe` twice at `steps + k` and returns the digest when both runs
/// match bit-for-bit, or `0` on mismatch.
pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let total = steps.saturating_add(k);
    let a = probe(scenario, seed, total);
    let b = probe(scenario, seed, total);
    if a == b {
        b
    } else {
        0
    }
}

/// Runs a deterministic pool-caustics probe for `(scenario, seed, steps)` and
/// returns its 64-bit FNV-1a fingerprint.
#[no_mangle]
pub extern "C" fn optics_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Re-runs the deterministic pool-caustics probe for `steps + k` steps twice
/// and returns the fingerprint when both runs match bit-for-bit, or `0` on
/// mismatch.
#[no_mangle]
pub extern "C" fn optics_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

/// Returns a 64-bit FNV-1a fingerprint of the pool state for `handle`, or `0`
/// if `handle` is invalid or has been freed.
#[no_mangle]
pub extern "C" fn optics_fingerprint(handle: u32) -> u64 {
    let idx = (handle as usize).wrapping_sub(1);
    // SAFETY: WASM is single-threaded; reads the pool handle table only.
    match unsafe { crate::POOLS.get(idx) } {
        Some(Some(pool)) => fingerprint_pool(pool),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    /// Verifies that the optics bridge's probe and replay exports match every
    /// golden case recorded in `determinism.toml`.
    #[test]
    fn determinism_golden_matches() {
        simbiguity_core::determinism::check_golden(
            include_str!("../determinism.toml"),
            super::probe,
            super::replay,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
}
