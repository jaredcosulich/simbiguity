//! Progressive, tiled, deterministically seeded reference photo renderer.
//!
//! Each pixel's `k`-th sample seeds its own [`simbiguity_core::Rng`] from the
//! pixel index and pass number, so a converged photo is bit-identical on every
//! machine regardless of tile batching or frame budget. Display pixels are
//! exposed with [`crate::brdf::exposure`], tone-mapped with
//! [`crate::tonemap::tonemap`], and encoded with
//! [`crate::tonemap::srgb_encode`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_geometry::Ray;
use simbiguity_math::{Mat4, Vec3};

use crate::brdf::exposure;
use crate::camera::Camera;
use crate::tonemap::{srgb_encode, tonemap};
use crate::trace::integrator::{trace_radiance_qmc, BounceQmc};
use crate::trace::scene::TraceScene;

/// Tile edge in pixels (`8 × 8 = 64` pixels per tile) so incremental steps stay
/// responsive even at `640 × 400`.
pub const PHOTO_TILE_SIZE: u32 = 8;

/// Default maximum bounce depth for interactive photo mode (deep enough for
/// rays to enter and exit glass/water and bounce off a table to a light).
pub const PHOTO_MAX_BOUNCES: usize = 12;

/// Progressive reference path tracer producing a tone-mapped RGBA8 image.
#[derive(Debug, Clone)]
pub struct PhotoRenderer {
    scene: TraceScene,
    width: u32,
    height: u32,
    eye: Vec3,
    inv_vp: Mat4,
    fallback_dir: Vec3,
    accum: Vec<[f64; 3]>,
    counts: Vec<u32>,
    pixels: Vec<u8>,
    tiles_x: u32,
    tiles_y: u32,
    next_tile: usize,
    completed_passes: u32,
    max_bounces: usize,
    exposure_scale: f64,
    seed: u64,
}

impl PhotoRenderer {
    /// Starts a new progressive photo of `scene` from `camera` at `width × height`.
    pub fn new(scene: TraceScene, camera: &impl Camera, width: u32, height: u32) -> PhotoRenderer {
        PhotoRenderer::with_seed(scene, camera, width, height, 0)
    }

    /// Starts a new progressive photo with an explicit base RNG `seed` so two
    /// independent renders can be compared to verify Monte Carlo convergence.
    pub fn with_seed(
        scene: TraceScene,
        camera: &impl Camera,
        width: u32,
        height: u32,
        seed: u64,
    ) -> PhotoRenderer {
        let w = width.max(1);
        let h = height.max(1);
        let aspect = f64::from(w) / f64::from(h);
        PhotoRenderer::with_camera_frame(
            scene,
            camera.eye(),
            camera.view_projection(aspect),
            w,
            h,
            seed,
        )
    }

    /// Non-generic constructor taking a precomputed camera eye and view-projection
    /// matrix so multiple [`Camera`] implementations share one WASM code body.
    #[inline(never)]
    pub fn with_camera_frame(
        scene: TraceScene,
        eye: Vec3,
        view_projection: Mat4,
        width: u32,
        height: u32,
        seed: u64,
    ) -> PhotoRenderer {
        let w = width.max(1);
        let h = height.max(1);
        let inv_vp = view_projection.inverse().unwrap_or(Mat4::IDENTITY);
        let near = inv_vp.transform_point(Vec3::new(0.0, 0.0, -1.0));
        let far = inv_vp.transform_point(Vec3::new(0.0, 0.0, 1.0));
        let fallback_dir = (far - near).normalize().unwrap_or(-Vec3::Z);
        let n_pixels = (w as usize) * (h as usize);
        let mut pixels = vec![0u8; n_pixels * 4];
        for px in pixels.chunks_exact_mut(4) {
            px[0] = 5;
            px[1] = 5;
            px[2] = 6;
            px[3] = 255;
        }
        let tiles_x = w.div_ceil(PHOTO_TILE_SIZE);
        let tiles_y = h.div_ceil(PHOTO_TILE_SIZE);
        let exposure_scale = exposure(scene.ev100);
        PhotoRenderer {
            scene,
            width: w,
            height: h,
            eye,
            inv_vp,
            fallback_dir,
            accum: vec![[0.0; 3]; n_pixels],
            counts: vec![0u32; n_pixels],
            pixels,
            tiles_x,
            tiles_y,
            next_tile: 0,
            completed_passes: 0,
            max_bounces: PHOTO_MAX_BOUNCES,
            exposure_scale,
            seed,
        }
    }

    /// Traces a single stratified sample for pixel `(x, y)` on `pass`,
    /// returning linear RGB radiance (nits). Safe to invoke in parallel across
    /// pixels for bit-identical multi-threaded reference renders.
    pub fn trace_pixel_sample(&self, x: u32, y: u32, pass: u32) -> [f64; 3] {
        let w = self.width as usize;
        let idx = (y as usize) * w + (x as usize);
        let mut rng = Rng::new(pixel_seed_with(idx, pass, self.seed));
        let mut base_rng = Rng::new(pixel_seed_with(idx, 0, self.seed) ^ 0xA24B_AED4_963E_E407);
        let ox = base_rng.next_f64();
        let oy = base_rng.next_f64();
        let ob0_u = base_rng.next_f64();
        let ob0_v = base_rng.next_f64();
        let ob0_l = base_rng.next_f64();
        let ob1_u = base_rng.next_f64();
        let ob1_v = base_rng.next_f64();
        let ob1_l = base_rng.next_f64();
        let p = f64::from(pass);
        let fract = |v: f64| v - simbiguity_math::float::floor(v);
        let jx = fract(ox + p * 0.754_877_666_246_692_7);
        let jy = fract(oy + p * 0.569_840_290_998_053_2);
        // Cranley-Patterson shifted Halton sequence (primes 2, 3, 5, 7, 11, 13)
        // stratifying the first two indirect bounces and lobe selections.
        let s = pass + 1;
        let qmc = BounceQmc {
            bounce0: (
                (
                    fract(ob0_u + radical_inverse(s, 2)),
                    fract(ob0_v + radical_inverse(s, 3)),
                ),
                fract(ob0_l + radical_inverse(s, 5)),
            ),
            bounce1: (
                (
                    fract(ob1_u + radical_inverse(s, 7)),
                    fract(ob1_v + radical_inverse(s, 11)),
                ),
                fract(ob1_l + radical_inverse(s, 13)),
            ),
        };
        let ray = self.camera_ray(
            f64::from(x) + jx,
            f64::from(y) + jy,
            f64::from(self.width),
            f64::from(self.height),
        );
        let wave_u = (f64::from(pass % 4) + rng.next_f64()) * 0.25;
        trace_radiance_qmc(&self.scene, ray, self.max_bounces, wave_u, qmc, &mut rng)
    }

    /// Linear exposure multiplier (`exposure(scene.ev100)`).
    pub fn exposure_scale(&self) -> f64 {
        self.exposure_scale
    }

    /// Image width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Image height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Total tiles in one full pass over the image.
    pub fn total_tiles(&self) -> usize {
        (self.tiles_x as usize) * (self.tiles_y as usize)
    }

    /// Completed whole passes across every pixel.
    pub fn completed_passes(&self) -> u32 {
        self.completed_passes
    }

    /// Fractional samples-per-pixel accumulated so far (`0.0` before the first
    /// tile, `1.0` after the first full pass, etc.).
    pub fn progress(&self) -> f64 {
        let total = self.total_tiles().max(1) as f64;
        f64::from(self.completed_passes) + self.next_tile as f64 / total
    }

    /// Tone-mapped, sRGB-encoded RGBA8 pixel buffer (`width × height × 4` bytes).
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Mean linear radiance (nits) accumulated so far at pixel `(x, y)`.
    pub fn radiance_at(&self, x: u32, y: u32) -> [f64; 3] {
        if x >= self.width || y >= self.height {
            return [0.0; 3];
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        let n = self.counts[idx];
        if n == 0 {
            return [0.0; 3];
        }
        let inv = 1.0 / f64::from(n);
        let sum = self.accum[idx];
        [sum[0] * inv, sum[1] * inv, sum[2] * inv]
    }

    /// Traces up to `max_tiles` tiles and returns the number traced.
    pub fn step_tiles(&mut self, max_tiles: usize) -> usize {
        let mut traced = 0;
        for _ in 0..max_tiles {
            self.trace_next_tile();
            traced += 1;
        }
        traced
    }

    /// Traces at least one tile, then continues tracing tiles while
    /// `has_budget()` returns `true`. Returns the number of tiles traced.
    pub fn step_until(&mut self, mut has_budget: impl FnMut() -> bool) -> usize {
        let mut traced = 0;
        loop {
            self.trace_next_tile();
            traced += 1;
            if !has_budget() {
                break;
            }
        }
        traced
    }

    /// Traces one `PHOTO_TILE_SIZE × PHOTO_TILE_SIZE` tile, advancing the pass
    /// cursor.
    fn trace_next_tile(&mut self) {
        let tile = self.next_tile;
        let tx = (tile as u32) % self.tiles_x;
        let ty = (tile as u32) / self.tiles_x;
        let x0 = tx * PHOTO_TILE_SIZE;
        let y0 = ty * PHOTO_TILE_SIZE;
        let x1 = (x0 + PHOTO_TILE_SIZE).min(self.width);
        let y1 = (y0 + PHOTO_TILE_SIZE).min(self.height);
        let w = self.width as usize;
        let pass = self.completed_passes;

        for y in y0..y1 {
            for x in x0..x1 {
                let idx = (y as usize) * w + (x as usize);
                let rad = self.trace_pixel_sample(x, y, pass);

                let sum = &mut self.accum[idx];
                sum[0] += rad[0];
                sum[1] += rad[1];
                sum[2] += rad[2];
                self.counts[idx] += 1;
                let inv = 1.0 / f64::from(self.counts[idx]);
                let exposed = [
                    sum[0] * inv * self.exposure_scale,
                    sum[1] * inv * self.exposure_scale,
                    sum[2] * inv * self.exposure_scale,
                ];
                let mapped = tonemap(exposed);
                let off = idx * 4;
                self.pixels[off] = to_u8(srgb_encode(mapped[0]));
                self.pixels[off + 1] = to_u8(srgb_encode(mapped[1]));
                self.pixels[off + 2] = to_u8(srgb_encode(mapped[2]));
                self.pixels[off + 3] = 255;
            }
        }

        self.next_tile += 1;
        if self.next_tile >= self.total_tiles() {
            self.next_tile = 0;
            self.completed_passes += 1;
        }
    }

    fn camera_ray(&self, px: f64, py: f64, width: f64, height: f64) -> Ray {
        let ndc_x = 2.0 * px / width - 1.0;
        let ndc_y = 1.0 - 2.0 * py / height;
        let near = self.inv_vp.transform_point(Vec3::new(ndc_x, ndc_y, -1.0));
        let far = self.inv_vp.transform_point(Vec3::new(ndc_x, ndc_y, 1.0));
        Ray::new(
            self.eye,
            (far - near).normalize().unwrap_or(self.fallback_dir),
        )
    }
}

/// Deterministic per-pixel, per-sample seed (SplitMix64 mix constants).
pub fn pixel_seed(pixel_index: usize, pass: u32) -> u64 {
    pixel_seed_with(pixel_index, pass, 0)
}

/// Deterministic per-pixel, per-sample seed mixed with an explicit base `seed`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn pixel_seed_with(pixel_index: usize, pass: u32, seed: u64) -> u64 {
    let mut z = (pixel_index as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(
            u64::from(pass)
                .wrapping_add(1)
                .wrapping_mul(0xBF58_476D_1CE4_E5B9),
        )
        .wrapping_add(seed.wrapping_mul(0x94D0_49BB_1331_11EB));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    let out = z ^ (z >> 31);
    if out == 0 {
        1
    } else {
        out
    }
}

/// Base-`b` Van der Corput radical inverse in `[0, 1)`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn radical_inverse(mut n: u32, base: u32) -> f64 {
    let inv_base = 1.0 / f64::from(base);
    let mut f = inv_base;
    let mut r = 0.0;
    while n > 0 {
        r += f * f64::from(n % base);
        n /= base;
        f *= inv_base;
    }
    r
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn to_u8(s: f64) -> u8 {
    (s.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}
