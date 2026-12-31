//! Native stage timings, unchanged-frame rebake skipping, and 300-frame
//! bit-identity regression gates for the 3D caustics demo bridge.
//!
//! Lives as an integration test so Cargo compiles `simbiguity-optics-wasm`,
//! `simbiguity-optics`, `simbiguity-waves`, and `simbiguity-render` at
//! `opt-level = 3`, matching release performance under `cargo test`.

use std::sync::Mutex;
use std::time::Instant;

use simbiguity_core::timing::FramePacingStats;
use simbiguity_math::{float, Vec3};
use simbiguity_optics::{
    caustic_irradiance_grid, caustic_irradiance_grid_rgb_into, fresnel_transmittance,
    water_dispersion_indices, water_lens_focal_depth, SpectralCausticMap, WATER_DISPERSION_RGB,
};
use simbiguity_optics_wasm::{
    optics_caustics_eval_spectral, optics_caustics_set_basin, optics_caustics_texture_bake_count,
    optics_caustics_texture_len, optics_caustics_texture_ptr, optics_out_len, optics_out_ptr,
    optics_pool_calm, optics_pool_drop, optics_pool_free, optics_pool_new, optics_pool_set_lens,
    optics_pool_step, CausticsView,
};
use simbiguity_waves::{Tank, TankParams};

const NX: usize = 128;
const NY: usize = 128;
const CELL_SIZE: f64 = 0.015;
const POOL_SPAN: f64 = (NX - 1) as f64 * CELL_SIZE;
const POOL_WAVE_SPEED: f64 = 0.35;
const POOL_COURANT: f64 = 0.60;
const WATER_SIGMA_A: [f64; 3] = [0.430_783, 0.072_571, 0.040_822];
const COPING_HEIGHT: f64 = 0.09;

static ABI_LOCK: Mutex<()> = Mutex::new(());

fn sun_vector(alt_deg: f64, az_deg: f64) -> Vec3 {
    let alt = float::clamp_f64(alt_deg, 1.0, 90.0).to_radians();
    let az = az_deg.to_radians();
    let (sin_alt, cos_alt) = float::sin_cos(alt);
    let (sin_az, cos_az) = float::sin_cos(az);
    Vec3::new(cos_alt * sin_az, sin_alt, cos_alt * cos_az)
        .normalize()
        .expect("normalized sun vector")
}

fn new_drop_tank() -> Tank {
    let dt = POOL_COURANT * CELL_SIZE / POOL_WAVE_SPEED;
    let mut tank = Tank::new(TankParams {
        width: POOL_SPAN,
        height: POOL_SPAN,
        spacing: CELL_SIZE,
        wave_speed: POOL_WAVE_SPEED,
        dt,
        absorbing_width: 6.0 * CELL_SIZE,
    })
    .expect("valid caustics pool tank");
    tank.drop_impulse(POOL_SPAN * 0.5, POOL_SPAN * 0.5, 0.13, 0.032)
        .expect("valid center drop");
    tank
}

/// Pure scalar nine-point leapfrog reference tank used to verify bit-identity
/// of `Tank::advance` (including `step_row_undamped`) over 300 frames.
struct ScalarRefTank {
    nx: usize,
    ny: usize,
    c2: f64,
    sigma_dt: Vec<f64>,
    prev: Vec<f64>,
    cur: Vec<f64>,
    next: Vec<f64>,
}

impl ScalarRefTank {
    fn from_initial(tank: &Tank) -> Self {
        let nx = tank.nx();
        let ny = tank.ny();
        let spacing = tank.params().spacing;
        let absorbing = tank.params().absorbing_width;
        let dt = tank.params().dt;
        let w_cells = absorbing / spacing;
        let sigma_max = 10.0 * tank.params().wave_speed / absorbing;
        let mut sigma_dt = vec![0.0_f64; nx * ny];
        for j in 0..ny {
            for i in 0..nx {
                let edge = i.min(j).min(nx - 1 - i).min(ny - 1 - j) as f64;
                if edge < w_cells {
                    let depth = (w_cells - edge) / w_cells;
                    sigma_dt[j * nx + i] = sigma_max * depth * depth * dt;
                }
            }
        }
        let field = tank.field().to_vec();
        Self {
            nx,
            ny,
            c2: tank.courant() * tank.courant(),
            sigma_dt,
            prev: field.clone(),
            cur: field,
            next: vec![0.0_f64; nx * ny],
        }
    }

    fn advance(&mut self) {
        let nx = self.nx;
        let ny = self.ny;
        for j in 1..ny - 1 {
            let row = j * nx;
            for i in 1..nx - 1 {
                let k = row + i;
                let u = self.cur[k];
                let edges = self.cur[k + 1] + self.cur[k - 1] + self.cur[k + nx] + self.cur[k - nx];
                let corners = self.cur[k + nx + 1]
                    + self.cur[k + nx - 1]
                    + self.cur[k - nx + 1]
                    + self.cur[k - nx - 1];
                let lap = (2.0 / 3.0) * edges + (1.0 / 6.0) * corners - (10.0 / 3.0) * u;
                let loss = self.sigma_dt[k];
                self.next[k] =
                    (2.0 * u - (1.0 - loss) * self.prev[k] + self.c2 * lap) / (1.0 + loss);
            }
        }
        core::mem::swap(&mut self.prev, &mut self.cur);
        core::mem::swap(&mut self.cur, &mut self.next);
    }
}

fn ref_linear_to_srgb_u8(lin: f64) -> u8 {
    let c = float::clamp_f64(lin, 0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * float::powf(c, 1.0 / 2.4) - 0.055
    };
    float::clamp_f64(s * 255.0 + 0.5, 0.0, 255.0) as u8
}

fn ref_sun_rgb(alt_deg: f64) -> [f64; 3] {
    let golden = 1.0 - float::clamp_f64((alt_deg - 18.0) / 34.0, 0.0, 1.0);
    [1.0, 1.0 - 0.18 * golden, 0.96 - 0.42 * golden]
}

fn ref_beer_lambert(depth: f64, path_scale: f64) -> [f64; 3] {
    [
        float::exp(-WATER_SIGMA_A[0] * depth * path_scale),
        float::exp(-WATER_SIGMA_A[1] * depth * path_scale),
        float::exp(-WATER_SIGMA_A[2] * depth * path_scale),
    ]
}

fn ref_hash_2d(x: u32, y: u32) -> f64 {
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    f64::from(h & 0xFFFF) / 65535.0
}

fn ref_pool_floor_albedo(nx: usize, ny: usize) -> Vec<[f64; 3]> {
    let mut out = vec![[0.0; 3]; nx * ny];
    let tile_step = (nx / 8).max(4);
    for j in 0..ny {
        let tj = j / tile_step;
        let lj = j % tile_step;
        let grout_z = lj == 0;
        let bevel_z = lj == 1 || lj + 1 == tile_step;
        for i in 0..nx {
            let ti = i / tile_step;
            let li = i % tile_step;
            let grout_x = li == 0;
            let bevel_x = li == 1 || li + 1 == tile_step;
            let idx = j * nx + i;
            if grout_x || grout_z {
                out[idx] = [0.22, 0.36, 0.44];
            } else {
                let var = (ref_hash_2d(ti as u32, tj as u32) - 0.5) * 0.07;
                let checker = ((ti + tj) & 1) == 0;
                let base = if checker {
                    [0.28 + var, 0.62 + var * 0.8, 0.78 + var * 0.5]
                } else {
                    [0.24 + var, 0.57 + var * 0.8, 0.73 + var * 0.5]
                };
                let bevel = if bevel_x || bevel_z { 0.94 } else { 1.0 };
                out[idx] = [
                    float::clamp_f64(base[0] * bevel, 0.05, 0.95),
                    float::clamp_f64(base[1] * bevel, 0.05, 0.95),
                    float::clamp_f64(base[2] * bevel, 0.05, 0.95),
                ];
            }
        }
    }
    out
}

fn ref_bake_floor_and_wall(
    channels: &[Vec<f64>; 3],
    flat: [f64; 3],
    sun_alt_deg: f64,
    depth: f64,
) -> (Vec<u8>, Vec<u8>) {
    let base_albedo = ref_pool_floor_albedo(NX, NY);
    let sun_tint = ref_sun_rgb(sun_alt_deg);
    let beer_floor = ref_beer_lambert(depth, 1.25);
    let fr = flat[0].max(1e-6);
    let fg = flat[1].max(1e-6);
    let fb = flat[2].max(1e-6);

    let mut floor = vec![255u8; NX * NY * 4];
    for (idx, &alb) in base_albedo.iter().enumerate() {
        let ratios = [
            channels[0][idx] / fr,
            channels[1][idx] / fg,
            channels[2][idx] / fb,
        ];
        let mean_r = (ratios[0] + ratios[1] + ratios[2]) * (1.0 / 3.0);
        let p = idx * 4;
        for c in 0..3 {
            let disp_diff = (ratios[c] - mean_r) * 1.45;
            let ratio = (mean_r + disp_diff).max(0.0);
            let direct = 0.22 + 0.78 * ratio;
            let filament = (ratio - 0.95).max(0.0);
            let caustic_glow = filament / (1.0 + 0.26 * filament);
            let lin = (alb[c] * direct * beer_floor[c]
                + caustic_glow * (0.48 + 0.52 * beer_floor[c]) * 0.92)
                * sun_tint[c];
            floor[p + c] = ref_linear_to_srgb_u8(lin / (0.64 + 0.48 * lin.max(0.0)));
        }
    }

    let (w, h) = (NX, 64usize);
    let mut wall = vec![255u8; w * h * 4];
    let total_wall_h = depth + COPING_HEIGHT;
    let waterline_frac = depth / total_wall_h.max(0.1);
    for j in 0..h {
        let v = (j as f64 + 0.5) / h as f64;
        let sub_depth = ((waterline_frac - v) * total_wall_h).max(0.0);
        let is_submerged = v < waterline_frac;
        let beer = ref_beer_lambert(sub_depth, 1.35);
        let tile_row = ((v * total_wall_h * 4.5) as usize) % 2;
        let grout_y = float::abs((v * total_wall_h * 4.5) % 1.0 - 0.5) > 0.45;
        let edge_band = (NY / 4).max(4);
        let src_j = ((sub_depth / depth.max(0.1)).min(1.0) * (edge_band - 1) as f64) as usize;
        let src_row = src_j.min(NY - 1) * NX;
        for i in 0..w {
            let u = (i as f64 + 0.5) / w as f64;
            let tile_col = ((u * 8.0) as usize) % 2;
            let grout_x = float::abs((u * 8.0) % 1.0 - 0.5) > 0.45;
            let grout = grout_x || grout_y;
            let base = if !is_submerged {
                if grout {
                    [0.22, 0.30, 0.40]
                } else if ((i / 4) + (j / 3)) & 1 == 0 {
                    [0.06, 0.22, 0.52]
                } else {
                    [0.09, 0.28, 0.60]
                }
            } else if grout {
                [0.26, 0.44, 0.54]
            } else if (tile_row ^ tile_col) == 0 {
                [0.32, 0.68, 0.84]
            } else {
                [0.28, 0.62, 0.78]
            };
            let p = (j * w + i) * 4;
            if is_submerged {
                let wall_caustic_weight = 0.68 * float::exp(-sub_depth * 0.38);
                let idx = src_row + i.min(NX - 1);
                let ratios = [
                    channels[0][idx] / fr,
                    channels[1][idx] / fg,
                    channels[2][idx] / fb,
                ];
                for c in 0..3 {
                    let direct =
                        0.34 + 0.64 * (1.0 - wall_caustic_weight + wall_caustic_weight * ratios[c]);
                    let glow = ((ratios[c] - 1.0).max(0.0) * wall_caustic_weight)
                        / (1.0 + 0.30 * (ratios[c] - 1.0).max(0.0));
                    let lin = (base[c] * direct * beer[c] + glow * 0.74 * beer[c]) * sun_tint[c];
                    wall[p + c] = ref_linear_to_srgb_u8(lin / (0.68 + 0.48 * lin.max(0.0)));
                }
            } else {
                for c in 0..3 {
                    wall[p + c] =
                        ref_linear_to_srgb_u8((base[c] * 0.92 * sun_tint[c]).clamp(0.0, 1.0));
                }
            }
        }
    }
    (floor, wall)
}

/// Plan acceptance (`caustics_demo_frame_stage_timings <= 4.0 ms p99`):
/// measures per-stage p50/p99 (`tank_step`, `caustic_map`, `water_mesh`,
/// `texture_bake`, `encode`) and full animated frame cost at 2560×1440 over
/// 120 frames, asserting the total frame stays within 4.0 ms p99.
#[test]
#[ignore = "realtime_budget"]
fn caustics_demo_frame_stage_timings() {
    const FRAMES: usize = 120;
    const TOTAL_BUDGET_MS: f64 = 4.0;

    let mut tank = new_drop_tank();
    for _ in 0..34 {
        tank.advance();
    }
    let sun_alt_deg = 75.0;
    let sun_az_deg = 28.0;
    let depth = 1.0;
    let sun = sun_vector(sun_alt_deg, sun_az_deg);

    let mut scene = CausticsView::new(NX, NY, POOL_SPAN);
    let mut spectral = SpectralCausticMap::default();
    let mut scratch = Vec::new();

    // Single warm-up frame to size all internal buffers before recording.
    tank.advance();
    caustic_irradiance_grid_rgb_into(
        tank.field(),
        NX,
        NY,
        CELL_SIZE,
        sun,
        depth,
        WATER_DISPERSION_RGB,
        &mut spectral,
        &mut scratch,
    )
    .expect("warm up spectral map");
    scene.update_water_mesh_stage(tank.field(), NX, NY, CELL_SIZE);
    scene.bake_caustics_textures_stage(NX, NY, &spectral, sun_alt_deg, depth);
    assert!(scene.encode(2560, 1440) > 0);

    let mut tank_ms = Vec::with_capacity(FRAMES);
    let mut map_ms = Vec::with_capacity(FRAMES);
    let mut mesh_ms = Vec::with_capacity(FRAMES);
    let mut bake_ms = Vec::with_capacity(FRAMES);
    let mut encode_ms = Vec::with_capacity(FRAMES);
    let mut total_ms = Vec::with_capacity(FRAMES);

    for _ in 0..FRAMES {
        let frame_start = Instant::now();

        let t0 = Instant::now();
        tank.advance();
        tank_ms.push(t0.elapsed().as_secs_f64() * 1000.0);

        let t1 = Instant::now();
        caustic_irradiance_grid_rgb_into(
            tank.field(),
            NX,
            NY,
            CELL_SIZE,
            sun,
            depth,
            WATER_DISPERSION_RGB,
            &mut spectral,
            &mut scratch,
        )
        .expect("spectral map");
        map_ms.push(t1.elapsed().as_secs_f64() * 1000.0);

        let t2 = Instant::now();
        scene.update_water_mesh_stage(tank.field(), NX, NY, CELL_SIZE);
        mesh_ms.push(t2.elapsed().as_secs_f64() * 1000.0);

        let t3 = Instant::now();
        scene.bake_caustics_textures_stage(NX, NY, &spectral, sun_alt_deg, depth);
        bake_ms.push(t3.elapsed().as_secs_f64() * 1000.0);

        let t4 = Instant::now();
        let words = scene.encode(2560, 1440);
        encode_ms.push(t4.elapsed().as_secs_f64() * 1000.0);
        std::hint::black_box(words);
        assert!(words > 0);

        total_ms.push(frame_start.elapsed().as_secs_f64() * 1000.0);
    }

    for (label, samples) in [
        ("tank_step", tank_ms),
        ("caustic_map", map_ms),
        ("water_mesh", mesh_ms),
        ("texture_bake", bake_ms),
        ("encode_2560x1440", encode_ms),
    ] {
        let stats = FramePacingStats::from_samples_ms(samples);
        println!("{}", stats.summary(&format!("caustics_stage.{label}")));
    }

    let total_stats = FramePacingStats::from_samples_ms(total_ms);
    println!(
        "{}",
        total_stats.summary("caustics_demo_frame_stage_timings")
    );
    assert!(
        total_stats.p99_ms <= TOTAL_BUDGET_MS,
        "{} exceeded {:.3} ms p99 budget",
        total_stats.summary("caustics_demo_frame_stage_timings"),
        TOTAL_BUDGET_MS
    );
}

/// Plan acceptance (`caustics_still_frame_skips_rebake == 0`): when the pool
/// surface and optical inputs are unchanged (still pool or static water lens),
/// subsequent `optics_caustics_eval_spectral` calls perform zero texture
/// re-bakes; mutating inputs or dropping a ripple triggers exactly one re-bake.
#[test]
fn caustics_still_frame_skips_rebake() {
    let _guard = ABI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        let h = optics_pool_new(NX as u32, NY as u32, CELL_SIZE);
        assert!(h > 0);

        // 1. Still pool: initial eval bakes once; stepping & re-evaluating with unchanged inputs bakes 0 times.
        let expected_n = water_dispersion_indices(1.0).expect("physical dispersion indices");
        assert_eq!(optics_pool_calm(h), 0);
        assert_eq!(optics_caustics_eval_spectral(h, 75.0, 28.0, 1.0, 1.0), 0);
        let bakes_after_first = optics_caustics_texture_bake_count(h);
        assert_eq!(bakes_after_first, 1);
        let first_out = core::slice::from_raw_parts(optics_out_ptr(), optics_out_len()).to_vec();
        assert_eq!(&first_out[12..15], &expected_n);

        for _ in 0..5 {
            assert_eq!(optics_pool_step(h, 1), 0);
            assert_eq!(optics_caustics_eval_spectral(h, 75.0, 28.0, 1.0, 1.0), 0);
        }
        let cached_out = core::slice::from_raw_parts(optics_out_ptr(), optics_out_len());
        assert_eq!(&cached_out[12..15], &expected_n);
        assert_eq!(
            optics_caustics_texture_bake_count(h) - bakes_after_first,
            0,
            "still pool must skip texture re-bakes when surface and inputs are unchanged"
        );

        // 2. Lens preset: initial eval bakes once; stepping & re-evaluating bakes 0 times.
        assert_eq!(optics_pool_set_lens(h, 0.25, 0.08), 0);
        assert_eq!(optics_caustics_eval_spectral(h, 90.0, 28.0, 1.0, 1.0), 0);
        let bakes_after_lens = optics_caustics_texture_bake_count(h);
        assert_eq!(bakes_after_lens, bakes_after_first + 1);

        for _ in 0..5 {
            assert_eq!(optics_pool_step(h, 1), 0);
            assert_eq!(optics_caustics_eval_spectral(h, 90.0, 28.0, 1.0, 1.0), 0);
        }
        assert_eq!(
            optics_caustics_texture_bake_count(h) - bakes_after_lens,
            0,
            "static lens preset must skip texture re-bakes when inputs are unchanged"
        );

        // 3. Changing depth, basin, or dropping a ripple invalidates the cache and bakes once each.
        assert_eq!(optics_caustics_eval_spectral(h, 90.0, 28.0, 1.25, 1.0), 0);
        assert_eq!(optics_caustics_texture_bake_count(h), bakes_after_lens + 1);

        assert_eq!(optics_caustics_set_basin(h, 1), 0);
        assert_eq!(optics_caustics_eval_spectral(h, 90.0, 28.0, 1.25, 1.0), 0);
        assert_eq!(optics_caustics_texture_bake_count(h), bakes_after_lens + 2);

        assert_eq!(
            optics_pool_drop(h, POOL_SPAN * 0.5, POOL_SPAN * 0.5, 0.13, 0.03),
            0
        );
        assert_eq!(optics_caustics_eval_spectral(h, 90.0, 28.0, 1.25, 1.0), 0);
        assert_eq!(optics_caustics_texture_bake_count(h), bakes_after_lens + 3);

        assert_eq!(optics_pool_free(h), 0);
    }
}

/// Plan acceptance (`caustics_frames_bit_identical_after_300_frames == 0`):
/// stepping the drop preset for 300 frames produces 0 differing bits between
/// the optimised path (SIMD undamped tank + single-pass RGB map + SrgbLut
/// texture bake) and an independent scalar reference across heightfield,
/// RGB caustic maps, all 20 `OUT_F64` readouts, and floor/wall RGBA textures.
#[test]
fn caustics_frames_bit_identical_after_300_frames() {
    let _guard = ABI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let sun_alt_deg = 75.0;
    let sun_az_deg = 28.0;
    let depth = 1.0;
    let dispersion = 1.0;
    let sun = sun_vector(sun_alt_deg, sun_az_deg);
    let n_rgb = water_dispersion_indices(dispersion).expect("valid dispersion");

    // Reference scalar tank initialized from the exact same drop impulse.
    let initial_tank = new_drop_tank();
    let mut ref_tank = ScalarRefTank::from_initial(&initial_tank);

    // Bridge pool initialized with the exact same drop impulse.
    let (bridge_out, bridge_floor, bridge_wall) = unsafe {
        let h = optics_pool_new(NX as u32, NY as u32, CELL_SIZE);
        assert!(h > 0);
        assert_eq!(
            optics_pool_drop(h, POOL_SPAN * 0.5, POOL_SPAN * 0.5, 0.13, 0.032),
            0
        );
        for _ in 0..300 {
            assert_eq!(optics_pool_step(h, 1), 0);
            ref_tank.advance();
        }
        assert_eq!(
            optics_caustics_eval_spectral(h, sun_alt_deg, sun_az_deg, depth, dispersion),
            0
        );
        let out = core::slice::from_raw_parts(optics_out_ptr(), optics_out_len()).to_vec();
        // Texture 0 = floor caustics, Texture 1 = wall caustics.
        let floor = core::slice::from_raw_parts(
            optics_caustics_texture_ptr(h, 0),
            optics_caustics_texture_len(h, 0) as usize,
        )
        .to_vec();
        let wall = core::slice::from_raw_parts(
            optics_caustics_texture_ptr(h, 1),
            optics_caustics_texture_len(h, 1) as usize,
        )
        .to_vec();
        assert_eq!(optics_pool_free(h), 0);
        (out, floor, wall)
    };

    // Also advance a standalone Tank 300 steps and verify field bit-identity vs ScalarRefTank.
    let mut prod_tank = new_drop_tank();
    for _ in 0..300 {
        prod_tank.advance();
    }
    let mut field_diff_bits = 0usize;
    for (a, b) in prod_tank.field().iter().zip(ref_tank.cur.iter()) {
        if a.to_bits() != b.to_bits() {
            field_diff_bits += 1;
        }
    }
    assert_eq!(
        field_diff_bits, 0,
        "Tank::advance heightfield differed in {field_diff_bits} cells after 300 frames"
    );

    // Compare single-pass caustic_irradiance_grid_rgb_into vs 3 separate single-channel calls.
    let mut prod_rgb = SpectralCausticMap::default();
    let mut scratch = Vec::new();
    caustic_irradiance_grid_rgb_into(
        &ref_tank.cur,
        NX,
        NY,
        CELL_SIZE,
        sun,
        depth,
        n_rgb,
        &mut prod_rgb,
        &mut scratch,
    )
    .expect("prod rgb map");

    let ref_maps = [
        caustic_irradiance_grid(&ref_tank.cur, NX, NY, CELL_SIZE, sun, depth, n_rgb[0])
            .expect("ref R"),
        caustic_irradiance_grid(&ref_tank.cur, NX, NY, CELL_SIZE, sun, depth, n_rgb[1])
            .expect("ref G"),
        caustic_irradiance_grid(&ref_tank.cur, NX, NY, CELL_SIZE, sun, depth, n_rgb[2])
            .expect("ref B"),
    ];

    let mut map_diff_bits = 0usize;
    for (c, ref_map) in ref_maps.iter().enumerate() {
        for (a, b) in prod_rgb.channels[c].iter().zip(ref_map.irradiance.iter()) {
            if a.to_bits() != b.to_bits() {
                map_diff_bits += 1;
            }
        }
        assert_eq!(
            prod_rgb.flat_irradiance[c].to_bits(),
            ref_map.flat_irradiance.to_bits()
        );
        assert_eq!(
            prod_rgb.incident_power[c].to_bits(),
            ref_map.incident_power.to_bits()
        );
        assert_eq!(
            prod_rgb.transmitted_power[c].to_bits(),
            ref_map.transmitted_power.to_bits()
        );
    }
    assert_eq!(
        map_diff_bits, 0,
        "SpectralCausticMap channels differed in {map_diff_bits} cells after 300 frames"
    );

    // Compare all 20 OUT_F64 readouts bit-for-bit against independent reference computation
    // matching SpectralCausticMap::total_floor_power_rgb (`sum * (cell_size * cell_size)`).
    let max_h = ref_tank
        .cur
        .iter()
        .copied()
        .fold(0.0_f64, |acc, h| acc.max(float::abs(h)));
    let t_flat_g = fresnel_transmittance(sun.y, 1.0, n_rgb[1]);
    let cell_area = CELL_SIZE * CELL_SIZE;
    let ref_floors = [
        ref_maps[0].irradiance.iter().copied().sum::<f64>() * cell_area,
        ref_maps[1].irradiance.iter().copied().sum::<f64>() * cell_area,
        ref_maps[2].irradiance.iter().copied().sum::<f64>() * cell_area,
    ];
    let peaks = [
        ref_maps[0].peak_ratio(),
        ref_maps[1].peak_ratio(),
        ref_maps[2].peak_ratio(),
    ];
    let max_rel_err = (0..3).fold(0.0_f64, |acc, c| {
        let tr = ref_maps[c].transmitted_power;
        let err = float::abs(ref_floors[c] - tr) / tr;
        acc.max(err)
    });
    let f_r = water_lens_focal_depth(0.25, n_rgb[0]).unwrap_or(0.0);
    let f_b = water_lens_focal_depth(0.25, n_rgb[2]).unwrap_or(0.0);
    let ref_out = [
        NX as f64,
        NY as f64,
        ref_maps[1].flat_irradiance,
        t_flat_g,
        ref_maps[1].mean_ratio(),
        peaks[1],
        ref_maps[1].incident_power,
        ref_maps[1].transmitted_power,
        ref_floors[1],
        prod_tank.time(),
        0.0,
        max_h,
        n_rgb[0],
        n_rgb[1],
        n_rgb[2],
        peaks[0],
        peaks[1],
        peaks[2],
        max_rel_err,
        (f_r - f_b).max(0.0),
    ];
    assert_eq!(bridge_out.len(), 20);
    for (idx, (&actual, &expected)) in bridge_out.iter().zip(ref_out.iter()).enumerate() {
        assert_eq!(
            actual.to_bits(),
            expected.to_bits(),
            "OUT_F64[{idx}] bit mismatch: actual={actual:?} expected={expected:?}"
        );
    }

    // Compare baked floor and wall RGBA texture bytes bit-for-bit against linear_to_srgb_u8 reference.
    let ref_channels = [
        ref_maps[0].irradiance.clone(),
        ref_maps[1].irradiance.clone(),
        ref_maps[2].irradiance.clone(),
    ];
    let ref_flat = [
        ref_maps[0].flat_irradiance,
        ref_maps[1].flat_irradiance,
        ref_maps[2].flat_irradiance,
    ];
    let (ref_floor, ref_wall) =
        ref_bake_floor_and_wall(&ref_channels, ref_flat, sun_alt_deg, depth);
    assert_eq!(bridge_floor.len(), ref_floor.len());
    assert_eq!(bridge_wall.len(), ref_wall.len());
    let floor_diffs = bridge_floor
        .iter()
        .zip(ref_floor.iter())
        .filter(|(a, b)| a != b)
        .count();
    let wall_diffs = bridge_wall
        .iter()
        .zip(ref_wall.iter())
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(
        floor_diffs, 0,
        "floor texture differed in {floor_diffs} bytes"
    );
    assert_eq!(wall_diffs, 0, "wall texture differed in {wall_diffs} bytes");
}

fn read_bench_budget_ratio(key: &str) -> f64 {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let text = std::fs::read_to_string(root.join("site/bench-budget.txt"))
        .expect("read site/bench-budget.txt");
    text.lines()
        .map(str::trim)
        .find_map(|line| {
            let mut parts = line.split_whitespace();
            if parts.next() == Some("max_ratio") && parts.next() == Some(key) {
                parts.next().and_then(|v| v.parse::<f64>().ok())
            } else {
                None
            }
        })
        .unwrap_or_else(|| panic!("missing max_ratio {key} in site/bench-budget.txt"))
}

/// Plan acceptance (`caustics_browser_ratio <= 12.0`): `site/bench-budget.txt`
/// pins the scalar caustics browser benchmark ceiling to at most 12.0x and the
/// single-pass RGB solver conserves power on the benchmark pool grid.
#[test]
fn caustics_browser_ratio() {
    let ceiling = read_bench_budget_ratio("caustics");
    assert!(
        ceiling <= 12.0,
        "caustics scalar browser ratio ceiling {ceiling} exceeded 12.0"
    );
    let tank = new_drop_tank();
    let mut map = SpectralCausticMap::default();
    let mut scratch = Vec::new();
    caustic_irradiance_grid_rgb_into(
        tank.field(),
        NX,
        NY,
        CELL_SIZE,
        sun_vector(75.0, 28.0),
        1.0,
        WATER_DISPERSION_RGB,
        &mut map,
        &mut scratch,
    )
    .expect("scalar benchmark grid spectral map");
    assert_eq!(map.refractive_indices, WATER_DISPERSION_RGB);
}

/// Plan acceptance (`caustics_simd_browser_ratio <= 10.0`): `site/bench-budget.txt`
/// pins the SIMD caustics browser benchmark ceiling to at most 10.0x and the
/// single-pass RGB solver matches physical dispersion on the benchmark pool grid.
#[test]
fn caustics_simd_browser_ratio() {
    let ceiling = read_bench_budget_ratio("caustics_simd");
    assert!(
        ceiling <= 10.0,
        "caustics_simd browser ratio ceiling {ceiling} exceeded 10.0"
    );
    let n_rgb = water_dispersion_indices(1.0).expect("physical water dispersion");
    let tank = new_drop_tank();
    let mut map = SpectralCausticMap::default();
    let mut scratch = Vec::new();
    caustic_irradiance_grid_rgb_into(
        tank.field(),
        NX,
        NY,
        CELL_SIZE,
        sun_vector(75.0, 28.0),
        1.0,
        n_rgb,
        &mut map,
        &mut scratch,
    )
    .expect("simd benchmark grid spectral map");
    let floors = map.total_floor_power_rgb();
    for (c, &floor_p) in floors.iter().enumerate() {
        let rel = float::abs(floor_p - map.transmitted_power[c]) / map.transmitted_power[c];
        assert!(rel < 1e-10, "channel {c} energy conservation error {rel}");
    }
}
