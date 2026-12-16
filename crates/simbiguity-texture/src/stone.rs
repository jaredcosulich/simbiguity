//! Stone: Carrara marble tiles, speckled granite tiles and riven slate.
//!
//! Each stone is tileable over one square metre:
//!
//! - [`marble`] — polished pale calcite with domain-warped grey veins and
//!   recessed mortar grout between 2×2 tiles (vectorised via `F64x2` for fast
//!   load-time baking).
//! - [`granite`] — interlocking quartz, feldspar and dark biotite mica grains
//!   at multiple scales, set as 2×2 tiles with recessed grout.
//! - [`slate`] — dark blue-grey metamorphic stone split along terraced
//!   cleavage planes with faint ochre mineral streaks.

use simbiguity_math::float;
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use simbiguity_math::F64x2;

use crate::maps::{MaterialMaps, Sample};
use crate::noise::Noise;
use crate::{mix3, scale3, smoothstep, TextureError};

/// Tile side in metres for marble, granite and slate.
const TILE_METRES: f64 = 1.0;
/// Tiles per row and column on a marble or granite tile sheet.
const TILES_PER_SIDE: f64 = 2.0;
/// Grout half-width in metres (a 6 mm mortar joint between tiles).
const GROUT_HALF_WIDTH: f64 = 0.003;
/// Grout recess depth in metres (3.5 mm below the polished stone face).
const GROUT_DEPTH: f64 = 0.0035;
/// Mortar grout linear RGB colour.
const GROUT_COLOR: [f64; 3] = [0.30, 0.29, 0.27];

/// Computes the smooth grout mask (`0` = stone face, `1` = recessed grout)
/// for a `TILES_PER_SIDE × TILES_PER_SIDE` grid on `[0, 1]²`.
#[inline]
fn grout_mask(u: f64, v: f64) -> f64 {
    let tu = u * TILES_PER_SIDE;
    let tv = v * TILES_PER_SIDE;
    let fu = tu - float::floor(tu);
    let fv = tv - float::floor(tv);
    let cell_m = TILE_METRES / TILES_PER_SIDE;
    let edge = (fu.min(1.0 - fu) * cell_m).min(fv.min(1.0 - fv) * cell_m);
    1.0 - smoothstep(GROUT_HALF_WIDTH * 0.45, GROUT_HALF_WIDTH, edge)
}

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[inline]
fn smoothstep_x2(e0: F64x2, e1: F64x2, x: F64x2) -> F64x2 {
    let t = ((x - e0) / (e1 - e0)).clamp(F64x2::splat(0.0), F64x2::splat(1.0));
    t * t * (F64x2::splat(3.0) - F64x2::splat(2.0) * t)
}

/// Evaluates one texel of Carrara marble tiles at `(u, v)`.
#[inline]
fn marble_sample(noise: &Noise, u: f64, v: f64) -> Sample {
    // Domain-warped diagonal mineral bands give classic Carrara veining.
    let warp = noise.warped(u, v, 3, 3, 2, 0.52, 0.28);
    let fine = noise.fbm(u, v, 10, 10, 2, 0.5);
    let phase = (u + v) * 2.0 + 1.65 * warp + 0.22 * fine;
    let wave = float::sin(phase * core::f64::consts::PI).abs();
    // Sharp primary veins sit near wave = 0; secondary soft wisps spread wider.
    let vein = 1.0 - smoothstep(0.0, 0.16, wave);
    let wisp = 1.0 - smoothstep(0.0, 0.48, wave);

    let calcite = [0.85, 0.83, 0.79];
    let wisp_col = [0.64, 0.63, 0.61];
    let vein_col = [0.27, 0.29, 0.32];
    let base = mix3(calcite, wisp_col, 0.38 * wisp);
    let stone = mix3(base, vein_col, 0.78 * vein);
    let stone = scale3(stone, 1.0 + 0.04 * fine);

    let grout = grout_mask(u, v);
    let stone_rough = (0.16 + 0.14 * vein + 0.04 * fine.abs()).clamp(0.08, 0.45);
    let stone_height = 0.00018 * fine - 0.00012 * vein;
    Sample {
        albedo: mix3(stone, GROUT_COLOR, grout),
        roughness: stone_rough + (0.92 - stone_rough) * grout,
        metallic: 0.0,
        height: stone_height * (1.0 - grout) - GROUT_DEPTH * grout,
    }
}

/// Evaluates two adjacent texels of Carrara marble tiles along row `v`,
/// bit-identical to [`marble_sample`].
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[inline]
fn marble_sample_x2(noise: &Noise, u: [f64; 2], v: f64) -> [Sample; 2] {
    let uv = F64x2::from_array(u);
    let warp = noise.warped_x2_row(uv, v, 3, 3, 2, 0.52, 0.28);
    let fine = noise.fbm_x2_row(uv, v, 10, 10, 2, 0.5);
    let phase = ((uv + F64x2::splat(v)) * F64x2::splat(2.0)
        + F64x2::splat(1.65) * warp
        + F64x2::splat(0.22) * fine)
        .to_array();
    let fine_arr = fine.to_array();
    let w0 = float::sin(phase[0] * core::f64::consts::PI).abs();
    let w1 = float::sin(phase[1] * core::f64::consts::PI).abs();
    let wave = F64x2::new(w0, w1);
    let one = F64x2::splat(1.0);
    let vein = (one - smoothstep_x2(F64x2::splat(0.0), F64x2::splat(0.16), wave)).to_array();
    let wisp = (one - smoothstep_x2(F64x2::splat(0.0), F64x2::splat(0.48), wave)).to_array();

    let build = |i: usize| {
        let calcite = [0.85, 0.83, 0.79];
        let wisp_col = [0.64, 0.63, 0.61];
        let vein_col = [0.27, 0.29, 0.32];
        let base = mix3(calcite, wisp_col, 0.38 * wisp[i]);
        let stone = mix3(base, vein_col, 0.78 * vein[i]);
        let stone = scale3(stone, 1.0 + 0.04 * fine_arr[i]);
        let grout = grout_mask(u[i], v);
        let stone_rough = (0.16 + 0.14 * vein[i] + 0.04 * fine_arr[i].abs()).clamp(0.08, 0.45);
        let stone_height = 0.00018 * fine_arr[i] - 0.00012 * vein[i];
        Sample {
            albedo: mix3(stone, GROUT_COLOR, grout),
            roughness: stone_rough + (0.92 - stone_rough) * grout,
            metallic: 0.0,
            height: stone_height * (1.0 - grout) - GROUT_DEPTH * grout,
        }
    };
    [build(0), build(1)]
}

/// A `size × size` tile of Carrara marble tiles covering 1 m × 1 m, with
/// domain-warped calcite veins and recessed mortar grout joints for parallax
/// occlusion mapping. Vectorised two texels at a time via [`F64x2`].
pub fn marble(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    #[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
    {
        MaterialMaps::bake(size, TILE_METRES, |u, v| marble_sample(&noise, u, v))
    }
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    {
        MaterialMaps::bake_pairs(
            size,
            TILE_METRES,
            |_| (),
            |_, u, v| marble_sample_x2(&noise, u, v),
            |_, u, v| marble_sample(&noise, u, v),
        )
    }
}

/// A `size × size` tile of speckled granite tiles covering 1 m × 1 m:
/// interlocking quartz, warm feldspar and dark biotite mica grains with
/// recessed mortar grout joints.
pub fn granite(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    MaterialMaps::bake(size, TILE_METRES, |u, v| {
        // Three crystal scales: coarse mineral patches, medium grains, fine mica flecks.
        let macro_var = noise.fbm(u, v, 6, 6, 2, 0.5);
        let crystal = noise.value(u * 64.0, v * 64.0, 64, 64);
        let grain = noise.value((u + 0.37) * 140.0, (v + 0.19) * 140.0, 140, 140);
        let mica = noise.value((u + 0.61) * 180.0, (v + 0.83) * 180.0, 180, 180);

        let quartz = [0.66, 0.65, 0.62];
        let feldspar = [0.47, 0.40, 0.36];
        let biotite = [0.06, 0.06, 0.07];

        let mut stone = mix3(feldspar, quartz, smoothstep(0.32, 0.68, crystal));
        // Dark biotite crystals scatter across ~22% of the granite face.
        let dark_speck = smoothstep(0.70, 0.86, grain) * 0.85 + smoothstep(0.84, 0.96, mica) * 0.5;
        let dark_speck = dark_speck.clamp(0.0, 1.0);
        // Bright quartz sparkles at the opposite tail.
        let bright_speck = smoothstep(0.82, 0.96, 1.0 - grain);
        stone = mix3(stone, biotite, dark_speck);
        stone = mix3(stone, [0.78, 0.77, 0.74], 0.45 * bright_speck);
        stone = scale3(stone, 1.0 + 0.10 * macro_var);

        let grout = grout_mask(u, v);
        // Biotite cleavage faces catch crisp glint; feldspar is slightly matte.
        let stone_rough =
            (0.38 - 0.18 * dark_speck - 0.10 * bright_speck + 0.06 * macro_var).clamp(0.14, 0.65);
        let stone_height = 0.00035 * (crystal - 0.5) + 0.00018 * (grain - 0.5);
        Sample {
            albedo: mix3(stone, GROUT_COLOR, grout),
            roughness: stone_rough + (0.93 - stone_rough) * grout,
            metallic: 0.0,
            height: stone_height * (1.0 - grout) - GROUT_DEPTH * grout,
        }
    })
}

/// A `size × size` tile of riven blue-grey slate covering 1 m × 1 m:
/// stepped metamorphic cleavage terraces, fine foliation ripples and faint
/// iron-oxide mineral veins.
pub fn slate(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    MaterialMaps::bake(size, TILE_METRES, |u, v| {
        let strata = noise.warped(u, v, 3, 6, 3, 0.5, 0.22);
        let fine = noise.fbm(u, v, 16, 48, 3, 0.5);
        // Quantised terraces imitate natural split cleavage planes.
        let raw = (strata * 0.5 + 0.5) * 4.0;
        let step_i = float::floor(raw);
        let frac = raw - step_i;
        let terrace = (step_i + smoothstep(0.72, 0.96, frac)) * 0.25;
        let ledge = smoothstep(0.70, 0.86, frac) * (1.0 - smoothstep(0.86, 1.0, frac));

        let dark_slate = [0.085, 0.098, 0.118];
        let mid_slate = [0.155, 0.172, 0.195];
        let ochre_streak = [0.22, 0.16, 0.10];
        let rust_vein = smoothstep(
            0.55,
            0.82,
            noise.warped(u + 0.2, v + 0.4, 4, 4, 3, 0.5, 0.3),
        );

        let mut col = mix3(dark_slate, mid_slate, terrace);
        col = mix3(col, ochre_streak, 0.28 * rust_vein);
        col = scale3(col, (1.0 + 0.08 * fine) * (1.0 - 0.18 * ledge));

        Sample {
            albedo: col,
            roughness: (0.56 + 0.18 * ledge + 0.08 * fine.abs()).clamp(0.40, 0.88),
            metallic: 0.0,
            height: 0.0022 * terrace + 0.00025 * fine,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The SIMD-paired `marble_sample_x2` path matches scalar `marble_sample`
    /// bit-for-bit across all five output maps for both even and odd sizes.
    #[test]
    fn marble_simd_matches_scalar_bit_for_bit() {
        let noise = Noise::new(7);
        for size in [16u32, 31] {
            let Ok(simd) = marble(7, size) else {
                panic!("marble bake failed")
            };
            let Ok(scalar) =
                MaterialMaps::bake(size, TILE_METRES, |u, v| marble_sample(&noise, u, v))
            else {
                panic!("scalar marble bake failed")
            };
            assert_eq!(simd, scalar, "size={size}");
        }
    }

    /// Marble and granite tiles recess their 2×2 mortar grout below the stone
    /// face (lower height and darker cavity AO along `u = 0` / `v = 0.5`) and
    /// remain dielectric (`metallic == 0`).
    #[test]
    fn marble_and_granite_grout_is_recessed() {
        for (name, res) in [("marble", marble(3, 256)), ("granite", granite(3, 256))] {
            let Ok(m) = res else {
                panic!("{name} bake failed")
            };
            // At 256×256, texel (0, 64) sits at u = 0.00195 m inside the 3 mm grout half-width;
            // (64, 64) is the centre of a stone tile.
            let h_grout = m.height.get(0, 64)[0];
            let h_face = m.height.get(64, 64)[0];
            assert!(
                h_grout < h_face,
                "{name}: grout height {h_grout} should be recessed below tile face {h_face}"
            );
            assert!(
                m.height_range > 0.002,
                "{name}: height_range={}",
                m.height_range
            );
            assert!(m.metal_rough.pixels.chunks(4).all(|p| p[2] == 0));
        }
    }

    /// Riven slate has terraced height relief, non-flat normals and dielectric
    /// metalness, and refuses zero tile size.
    #[test]
    fn slate_has_cleavage_relief_and_refuses_zero_size() {
        assert!(slate(1, 0).is_err());
        let Ok(m) = slate(5, 32) else {
            panic!("slate bake failed")
        };
        assert!(
            m.height_range > 0.0005,
            "slate height_range={}",
            m.height_range
        );
        assert!(m
            .normal
            .pixels
            .chunks(4)
            .any(|p| p[0] != 128 || p[1] != 128));
        assert!(m.metal_rough.pixels.chunks(4).all(|p| p[2] == 0));
    }

    /// Advisory acceptance value (`marble_512_generation_time`): baking a
    /// 512×512 Carrara marble tile produces the expected dimensions and
    /// recessed grout height range, and stays within a machine-independent
    /// same-run ratio against `throughput_reference_work_loop` (a two-lane
    /// `F64x2` SIMD + quintic-fade workload that matches marble's noise math
    /// across ARM and x86_64, replacing the previous scalar `reference_work_loop`
    /// which diverged ~48× on Apple silicon vs ~85× on x86_64).
    ///
    /// Reference iterations (`2_000_000`) are sized to ~54% of the 512×512 bake
    /// duration (~750 ms vs ~1390 ms on x86_64) across 5 interleaved rounds so
    /// parallel test contention lands evenly on both sides.
    /// Measured x86_64 baseline: ~1.85× (`MAX_RATIO = 2.75`, ~1.5× headroom;
    /// a 1.5× slowdown measures ~2.78× and fails).
    #[test]
    fn marble_512_generation_time() {
        const REF_ITERS: u32 = 2_000_000;
        // Measured on x86_64 (~1.85× median; ~1390 ms bake vs ~750 ms ref);
        // 2.75× gives ~1.5× headroom while failing a 1.5× regression (~2.78×).
        const MAX_RATIO: f64 = 2.75;
        let mut last = None;
        let measurement = simbiguity_core::timing::measure_interleaved_ratio(
            5,
            || {
                let Ok(m) = marble(1, 512) else {
                    panic!("512 marble bake failed")
                };
                last = Some(m);
            },
            || {
                let _ = simbiguity_core::timing::throughput_reference_work_loop(REF_ITERS);
            },
        );
        let m = last.expect("marble tile generated");
        assert_eq!((m.albedo.width, m.albedo.height), (512, 512));
        assert!(m.height_range > 0.003);
        if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
            &measurement,
            MAX_RATIO,
            cfg!(not(coverage)),
            "marble_512_generation_time",
        ) {
            panic!("{msg}");
        }
    }
}
