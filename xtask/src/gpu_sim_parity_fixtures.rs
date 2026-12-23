//! Canonical CPU reference fixture generation for `xtask gpu-sim-parity`.
//!
//! Exports deterministic initial states and stepped CPU reference fields from
//! `simbiguity-waves`, `simbiguity-rivers`, `simbiguity-morphogenesis`,
//! `simbiguity-wildfire`, and `simbiguity-optics` into a fixture directory.

use std::f64::consts::{FRAC_1_SQRT_2, TAU};
use std::fs;
use std::path::Path;

use simbiguity_core::{Rng, Seconds, Simulation};
use simbiguity_math::{float, Complex, Vec3};
use simbiguity_morphogenesis::{Domain, GrayScott, Model, Pattern};
use simbiguity_optics::{caustic_irradiance, water_lens_heights, WATER_REFRACTIVE_INDEX};
use simbiguity_rivers::{Boundary, RiverField};
use simbiguity_waves::spectrum::wave_spectrum_2d;
use simbiguity_waves::{dispersion_omega, Ocean, OceanParams, SpectrumKind};
use simbiguity_wildfire::{
    spread_rate_2d, FireEllipse, FuelModel, FuelMoisture, TerrainGrid, Wildfire,
};

pub use crate::gpu_sim_parity_smoke3d::export_smoke3d_fixture;

/// Writes a little-endian `f32` slice to `path`.
pub fn write_f32_bin(path: &Path, values: &[f32]) -> Result<(), String> {
    let mut bytes = Vec::with_capacity(values.len() * 4);
    for &v in values {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    fs::write(path, &bytes).map_err(|e| format!("writing {}: {e}", path.display()))
}

/// Builds the exact same initial `(h0, h0_conj_neg)` and `(omega, chop_kx, chop_kz)`
/// arrays produced inside `simbiguity_waves::Ocean::new(params)`.
pub fn build_ocean_initial_buffers(params: OceanParams) -> (Vec<f32>, Vec<f32>) {
    let n = params.resolution;
    let total = n * n;
    let dk = TAU / params.patch_size;
    let dk2 = dk * dk;
    let half = n / 2;

    let mut rng = Rng::new(params.seed);
    let mut h0 = vec![Complex::ZERO; total];
    let mut omega = vec![0.0_f64; total];
    let mut chop_kx = vec![0.0_f64; total];
    let mut chop_kz = vec![0.0_f64; total];

    for iz in 0..n {
        let mz = if iz <= half {
            iz as isize
        } else {
            iz as isize - n as isize
        };
        let kz = (mz as f64) * dk;
        for ix in 0..n {
            let mx = if ix <= half {
                ix as isize
            } else {
                ix as isize - n as isize
            };
            let kx = (mx as f64) * dk;
            let idx = iz * n + ix;
            let k = float::sqrt(kx * kx + kz * kz);
            if k <= 1e-12 || k < params.k_min || k >= params.k_max {
                continue;
            }
            omega[idx] = dispersion_omega(k, params.depth);
            if ix != half {
                chop_kx[idx] = params.choppiness * (kx / k);
            }
            if iz != half {
                chop_kz[idx] = params.choppiness * (kz / k);
            }
            let psi = wave_spectrum_2d(
                kx,
                kz,
                params.wind_speed,
                params.wind_dir,
                params.fetch,
                params.depth,
                params.spectrum,
                params.swell,
            );
            if psi > 0.0 {
                let amp = float::sqrt(0.5 * psi * dk2);
                let xi_r = rng.normal() * FRAC_1_SQRT_2;
                let xi_i = rng.normal() * FRAC_1_SQRT_2;
                h0[idx] = Complex::new(xi_r * amp, xi_i * amp);
            }
        }
    }

    let mut h0_packed = Vec::with_capacity(total * 4);
    let mut meta_packed = Vec::with_capacity(total * 4);
    for iz in 0..n {
        let neg_z = (n - iz) % n;
        for ix in 0..n {
            let neg_x = (n - ix) % n;
            let idx = iz * n + ix;
            let partner = h0[neg_z * n + neg_x].conj();
            h0_packed.push(h0[idx].re as f32);
            h0_packed.push(h0[idx].im as f32);
            h0_packed.push(partner.re as f32);
            h0_packed.push(partner.im as f32);

            meta_packed.push(omega[idx] as f32);
            meta_packed.push(chop_kx[idx] as f32);
            meta_packed.push(chop_kz[idx] as f32);
            meta_packed.push(0.0);
        }
    }
    (h0_packed, meta_packed)
}

/// Exports the 64x64 600-step spectral ocean parity fixture and returns its `OceanParams`.
pub fn export_ocean_fixture(out_dir: &Path) -> Result<(usize, usize, f64, OceanParams), String> {
    let n = 64usize;
    let steps = 600usize;
    let dt = 1.0_f64 / 60.0_f64;
    let mut params = OceanParams::open_sea(9.5, 80.0, 180.0, n, 42);
    params.spectrum = SpectrumKind::Jonswap;
    params.fetch = 250_000.0;
    let (h0_packed, meta_packed) = build_ocean_initial_buffers(params);
    let mut ocean = Ocean::new(params).map_err(|e| format!("Ocean::new: {e}"))?;
    for _ in 0..steps {
        Simulation::step(&mut ocean, Seconds(dt));
    }
    let cpu_h: Vec<f32> = ocean.displacement().iter().map(|d| d.y as f32).collect();
    write_f32_bin(&out_dir.join("ocean_h0.f32"), &h0_packed)?;
    write_f32_bin(&out_dir.join("ocean_meta.f32"), &meta_packed)?;
    write_f32_bin(&out_dir.join("ocean_cpu_heights.f32"), &cpu_h)?;
    Ok((n, steps, dt, params))
}

/// Exports the 32x32 closed-basin shallow-water dam-break parity fixture.
pub fn export_shallow_water_fixture(
    out_dir: &Path,
) -> Result<(usize, usize, f64, f64, usize, f64), String> {
    let (w, h, dx, dt, steps, manning) = (32usize, 32usize, 1.0_f64, 0.02_f64, 60usize, 0.03_f64);
    let mut bed = vec![0.0_f64; w * h];
    for z in 0..h {
        for x in 0..w {
            bed[z * w + x] = 0.25 * ((x as f64 * 0.25).sin() * (z as f64 * 0.25).cos() + 1.0);
        }
    }
    let mut river =
        RiverField::new(w, h, &bed, dx, manning).map_err(|e| format!("RiverField::new: {e}"))?;
    river.set_boundaries(
        Boundary::Closed,
        Boundary::Closed,
        Boundary::Closed,
        Boundary::Closed,
    );
    let mut init = Vec::with_capacity(w * h * 4);
    for z in 0..h {
        for x in 0..w {
            let depth = if x < w / 3 { 1.6 } else { 0.25 };
            river
                .set_depth(x, z, depth)
                .map_err(|e| format!("RiverField::set_depth: {e}"))?;
            init.push(depth as f32);
            init.push(0.0);
            init.push(0.0);
            init.push(bed[z * w + x] as f32);
        }
    }
    for _ in 0..steps {
        Simulation::step(&mut river, Seconds(dt));
    }
    let cpu_depth: Vec<f32> = river.state().depth().iter().map(|&v| v as f32).collect();
    write_f32_bin(&out_dir.join("sw_init.f32"), &init)?;
    write_f32_bin(&out_dir.join("sw_cpu_depth.f32"), &cpu_depth)?;
    Ok((w, h, dx, dt, steps, manning))
}

/// Exports the 64x64 200-step periodic Gray-Scott reaction-diffusion parity fixture.
/// Uses `dt = 0.02` so the GPU explicit-Euler kernel and the CPU delta-form ADI
/// solver (`simbiguity-morphogenesis`) agree on the same Gray-Scott PDE well within `1e-3`.
pub fn export_reaction_diffusion_fixture(
    out_dir: &Path,
) -> Result<(usize, usize, usize, f64), String> {
    let (w, h, steps, dt) = (64usize, 64usize, 200usize, 0.02_f64);
    let gs =
        GrayScott::new(0.028, 0.062, 0.16, 0.08).map_err(|e| format!("GrayScott::new: {e}"))?;
    let domain = Domain::plane(w, h, 1.0).map_err(|e| format!("Domain::plane: {e}"))?;
    let mut pat =
        Pattern::new(Model::GrayScott(gs), domain, 42).map_err(|e| format!("Pattern::new: {e}"))?;
    let mut u0 = vec![1.0_f64; w * h];
    let mut v0 = vec![0.0_f64; w * h];
    for y in 26..38 {
        for x in 26..38 {
            u0[y * w + x] = 0.5;
            v0[y * w + x] = 0.25;
        }
    }
    pat.set_fields(&u0, &v0)
        .map_err(|e| format!("Pattern::set_fields: {e}"))?;
    let mut init = Vec::with_capacity(w * h * 4);
    for i in 0..(w * h) {
        init.push(u0[i] as f32);
        init.push(v0[i] as f32);
        init.push(0.0);
        init.push(1.0);
    }
    for _ in 0..steps {
        Simulation::step(&mut pat, Seconds(dt));
    }
    let cpu_v: Vec<f32> = pat.v_field().iter().map(|&v| v as f32).collect();
    write_f32_bin(&out_dir.join("rd_init.f32"), &init)?;
    write_f32_bin(&out_dir.join("rd_cpu_v.f32"), &cpu_v)?;
    Ok((w, h, steps, dt))
}

/// Exports the 48x48 wind-driven FM1 grass Anderson ellipse wildfire parity fixture.
pub fn export_wildfire_fixture(out_dir: &Path) -> Result<(usize, usize, f64, f64), String> {
    let (w, h, cell, elapsed) = (48usize, 48usize, 6.0_f64, 80.0_f64);
    let grid = TerrainGrid::flat(w, h, cell).map_err(|e| format!("TerrainGrid::flat: {e}"))?;
    let mut fire = Wildfire::uniform(grid, 1, 42).map_err(|e| format!("Wildfire::uniform: {e}"))?;
    fire.set_spotting_enabled(false);
    fire.set_dead_moisture(0.06)
        .map_err(|e| format!("Wildfire::set_dead_moisture: {e}"))?;
    fire.set_wind(3.2, 0.0)
        .map_err(|e| format!("Wildfire::set_wind: {e}"))?;
    fire.ignite((w as f64 * 0.5) * cell, (h as f64 * 0.5) * cell)
        .map_err(|e| format!("Wildfire::ignite: {e}"))?;

    let fm1 = FuelModel::anderson(1).map_err(|e| format!("FuelModel::anderson: {e}"))?;
    let (sr, hx, hz) = spread_rate_2d(fm1, FuelMoisture::from_dead(0.06), 3.2, 0.0, 0.0, 0.0)
        .map_err(|e| format!("spread_rate_2d: {e}"))?;
    let ell = FireEllipse::from_head_and_wind(sr.spread_rate_m_s, sr.effective_wind_m_s);

    let mut spread_env = Vec::with_capacity(w * h * 4);
    let mut terrain_env = Vec::with_capacity(w * h * 4);
    let mut state_init = Vec::with_capacity(w * h * 4);
    let init_arrivals = fire.arrival_times().to_vec();
    for &arr in init_arrivals.iter().take(w * h) {
        spread_env.extend_from_slice(&[
            ell.head_rate_m_s as f32,
            ell.eccentricity as f32,
            hx as f32,
            hz as f32,
        ]);
        terrain_env.extend_from_slice(&[0.0, 35.0, 500.0, 1.0]);
        let a = if arr.is_finite() { arr as f32 } else { 1.0e20 };
        state_init.extend_from_slice(&[
            a,
            if a == 0.0 { 1.0 } else { 0.0 },
            if a < 1.0e19 { a + 35.0 } else { 1.0e20 },
            0.0,
        ]);
    }
    Simulation::step(&mut fire, Seconds(elapsed));
    let cpu_arrival: Vec<f32> = fire
        .arrival_times()
        .iter()
        .map(|&t| if t.is_finite() { t as f32 } else { 1.0e20 })
        .collect();
    write_f32_bin(&out_dir.join("wf_spread_env.f32"), &spread_env)?;
    write_f32_bin(&out_dir.join("wf_terrain_env.f32"), &terrain_env)?;
    write_f32_bin(&out_dir.join("wf_state_init.f32"), &state_init)?;
    write_f32_bin(&out_dir.join("wf_cpu_arrival.f32"), &cpu_arrival)?;
    Ok((w, h, cell, elapsed))
}

/// Exports the 64x64 spherical-cap water-lens caustics parity fixture.
pub fn export_caustics_fixture(out_dir: &Path) -> Result<(usize, usize, f64, f64), String> {
    let (w, h, cell, depth) = (64usize, 64usize, 0.02_f64, 1.0_f64);
    let heights_f64 = water_lens_heights(w, h, cell, 0.25, 0.08)
        .map_err(|e| format!("water_lens_heights: {e}"))?;
    let cmap = caustic_irradiance(
        &heights_f64,
        cell,
        Vec3::new(0.0, 1.0, 0.0),
        depth,
        WATER_REFRACTIVE_INDEX,
    )
    .map_err(|e| format!("caustic_irradiance: {e}"))?;
    let heights_f32: Vec<f32> = heights_f64.iter().map(|&v| v as f32).collect();
    let cpu_irrad_f32: Vec<f32> = cmap.irradiance.iter().map(|&v| v as f32).collect();
    write_f32_bin(&out_dir.join("caustics_heights.f32"), &heights_f32)?;
    write_f32_bin(&out_dir.join("caustics_cpu_irrad.f32"), &cpu_irrad_f32)?;
    Ok((w, h, cell, depth))
}

/// Exports canonical initial states and stepped CPU reference fields for all
/// GPU grid simulations into `out_dir` (`manifest.json` + `.f32` binaries).
pub fn export_parity_fixtures(out_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(out_dir).map_err(|e| format!("creating {}: {e}", out_dir.display()))?;
    let (ocean_n, ocean_steps, ocean_dt, ocean_params) = export_ocean_fixture(out_dir)?;
    let (sw_w, sw_h, sw_dx, sw_dt, sw_steps, sw_manning) = export_shallow_water_fixture(out_dir)?;
    let (rd_w, rd_h, rd_steps, rd_dt) = export_reaction_diffusion_fixture(out_dir)?;
    let (wf_w, wf_h, wf_cell, wf_elapsed) = export_wildfire_fixture(out_dir)?;
    let (ca_w, ca_h, ca_cell, ca_depth) = export_caustics_fixture(out_dir)?;
    let smoke3d = export_smoke3d_fixture(out_dir)?;

    let manifest = format!(
        r#"{{
  "files": [
    "ocean_h0.f32",
    "ocean_meta.f32",
    "ocean_cpu_heights.f32",
    "sw_init.f32",
    "sw_cpu_depth.f32",
    "rd_init.f32",
    "rd_cpu_v.f32",
    "wf_spread_env.f32",
    "wf_terrain_env.f32",
    "wf_state_init.f32",
    "wf_cpu_arrival.f32",
    "caustics_heights.f32",
    "caustics_cpu_irrad.f32",
    "smoke3d_candle24_params.f32",
    "smoke3d_candle24_cpu_smoke.f32",
    "smoke3d_closed_params.f32",
    "smoke3d_candle64_params.f32",
    "smoke3d_candle128_params.f32"
  ],
  "ocean": {{
    "n": {ocean_n},
    "steps": {ocean_steps},
    "dt": {ocean_dt:.12},
    "patchSize": {:.6},
    "choppiness": {:.6},
    "foamThreshold": {:.6}
  }},
  "shallowWater": {{
    "width": {sw_w},
    "height": {sw_h},
    "dx": {sw_dx:.6},
    "dt": {sw_dt:.6},
    "steps": {sw_steps},
    "manningN": {sw_manning:.6}
  }},
  "reactionDiffusion": {{
    "width": {rd_w},
    "height": {rd_h},
    "steps": {rd_steps},
    "dt": {rd_dt:.6},
    "invDx2": 1.0,
    "invDy2": 1.0,
    "dU": 0.16,
    "dV": 0.08,
    "feed": 0.028,
    "kill": 0.062
  }},
  "wildfire": {{
    "width": {wf_w},
    "height": {wf_h},
    "cellSizeM": {wf_cell:.6},
    "elapsedS": {wf_elapsed:.6},
    "relaxIters": 32
  }},
  "caustics": {{
    "width": {ca_w},
    "height": {ca_h},
    "cellSize": {ca_cell:.6},
    "depth": {ca_depth:.6},
    "sunDir": [0.0, 1.0, 0.0],
    "nWater": {WATER_REFRACTIVE_INDEX:.6}
  }},
  "smoke3d": {{
    "laminarSteps": {},
    "replaySteps": {},
    "closedPuffSteps": {},
    "closedHoldSteps": {},
    "plumeSteps": {},
    "cpu64CentroidY": {:.9}
  }}
}}
"#,
        ocean_params.patch_size,
        ocean_params.choppiness,
        ocean_params.foam_threshold,
        smoke3d.laminar_steps,
        smoke3d.replay_steps,
        smoke3d.closed_puff_steps,
        smoke3d.closed_hold_steps,
        smoke3d.plume_steps,
        smoke3d.cpu64_centroid_y,
    );
    fs::write(out_dir.join("manifest.json"), manifest)
        .map_err(|e| format!("writing manifest.json: {e}"))?;
    Ok(())
}
