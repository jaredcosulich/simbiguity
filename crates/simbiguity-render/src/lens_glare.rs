//! Lens glare: aperture-blade diffraction starbursts, internal coating ghosts
//! and lens presets.
//!
//! Real lenses scatter a small fraction of every ray sideways ([`crate::bloom`]).
//! Part of that scatter forms a soft isotropic halo; the rest is shaped by the
//! aperture diaphragm and internal glass-air surfaces:
//!
//! - **Diffraction starburst** ([`starburst`]): straight blade edges diffract
//!   light perpendicular to each edge (Fraunhofer far field, `1/r²` falloff).
//!   An even number of blades makes opposite edges coincide (`N` spikes); an
//!   odd number makes `2N` spikes. Spike reach scales with the Airy disc
//!   `2.44 · λ · N` on the sensor and fades toward a plain Airy halo as
//!   `blade_roundness` approaches `1`.
//! - **Lens ghosts** ([`ghosts`]): faint internal reflections of bright sources
//!   line up collinearly through the frame centre at
//!   `uv′ = 0.5 + sᵢ · (0.5 − uv)` with coating tints and Jacobian-scaled
//!   weights `wᵢ · sᵢ²` so total light is conserved.
//! - **Energy conservation** ([`glare`]): glare is a redistribution *inside*
//!   the existing bloom budget (`post.bloom`). A lens-derived `glare_share`
//!   feeds the normalised starburst and ghost kernels while `1 − glare_share`
//!   stays in the halo, keeping total light unchanged to `≤ 1e-9` relative.
//!
//! These `f64` functions are the tested reference; the GPU runs the matching
//! quarter-resolution pass in `site/js/shaders/glare.frag` and
//! `site/js/shaders/wgsl/glare.wgsl`.

use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_math::{clamp_f64, float};

use crate::bloom::{tent, Image};
use crate::physical_camera::PhysicalCamera;
use crate::pipeline::Post;

/// Number of internal-reflection ghost taps sampled per pixel.
pub const GHOSTS: usize = 4;

/// Hard upper bound on total texture taps per pixel in the GPU glare pass
/// (1 halo + 4 ghosts + 1 starburst centre + bounded spike taps).
pub const GLARE_MAX_TAPS: usize = 48;

/// Reference green wavelength (nanometres) used to scale the Airy diffraction disc.
pub const REFERENCE_LAMBDA_NM: f64 = 550.0;

/// Reference pixel pitch on a 36 mm full-frame sensor across 2880 px (12.5 µm = 0.0125 mm).
pub const REFERENCE_PITCH_MM: f64 = 36.0 / 2880.0;

/// Ghost reflection scale factors `sᵢ` in `uv′ = 0.5 + sᵢ · (0.5 − uv)`.
///
/// Each reciprocal integer `±1/m` forms an exact discrete partition of unity
/// under bilinear sampling when weighted by `sᵢ²`.
pub const GHOST_SCALES: [f64; GHOSTS] = [1.0, 0.5, 0.25, -0.5];

/// Normalised per-ghost energy weights (summing to `1.0`).
pub const GHOST_WEIGHTS: [f64; GHOSTS] = [0.35, 0.30, 0.20, 0.15];

/// Mean-1.0 RGB lens-coating tints applied per ghost on the GPU.
pub const GHOST_TINTS: [[f32; 3]; GHOSTS] = [
    [0.82, 1.08, 1.10],
    [1.12, 0.96, 0.92],
    [0.88, 1.14, 0.98],
    [1.02, 0.90, 1.08],
];

/// Fraction of the glare budget given to the diffraction starburst (`0.75`);
/// the remaining `0.25` goes to internal ghosts.
pub const STARBURST_WEIGHT: f64 = 0.75;

/// Fraction of the glare budget given to internal ghosts (`1.0 - STARBURST_WEIGHT`).
pub const GHOST_WEIGHT: f64 = 1.0 - STARBURST_WEIGHT;

/// Maximum spike rays evaluated per pixel so every blade count keeps at least
/// two steps per ray inside [`GLARE_MAX_TAPS`].
const MAX_ACTIVE_RAYS: usize = 21;

/// Fixed non-spike taps in the GPU glare pass: 1 halo (U1) + 4 ghosts (D2) + 1 starburst core (D3).
const FIXED_GLARE_TAPS: usize = 1 + GHOSTS + 1;

/// Physical lens presets replacing hand-tuned per-demo bloom numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LensPreset {
    /// Modern multi-coated lens: 9 rounded blades, `0.04` total scatter
    /// (matching [`Post::filmic`]), subtle glare share.
    Modern,
    /// Fast night lens (f/1.4, 6 straighter blades, older coating): `0.14`
    /// total scatter (matching fireflies and lightning) with crisp 6-point
    /// starbursts and ghosts on flashes.
    NightFast,
}

impl LensPreset {
    /// Total fraction of scene light scattered by the lens (`post.bloom`).
    pub const fn scatter(self) -> f32 {
        match self {
            LensPreset::Modern => 0.04,
            LensPreset::NightFast => 0.14,
        }
    }

    /// Fraction of [`Self::scatter`] redirected from the soft halo into the
    /// starburst and ghost kernels (`0..1`).
    pub const fn glare_share(self) -> f32 {
        match self {
            LensPreset::Modern => 0.20,
            LensPreset::NightFast => 0.28,
        }
    }

    /// Wide-level bloom spread matching the lens's scatter tail.
    pub const fn spread(self) -> f32 {
        match self {
            LensPreset::Modern => 0.65,
            LensPreset::NightFast => 0.78,
        }
    }

    /// Configures `post`'s bloom scatter, spread and camera glare diaphragm
    /// parameters for this lens preset without enabling unrelated camera
    /// effects (such as DoF or grain) on scenes that left them off.
    pub fn apply(self, post: &mut Post) {
        post.bloom = self.scatter();
        post.spread = self.spread();
        post.camera.enabled = true;
        post.camera.glare_share = self.glare_share();
        match self {
            LensPreset::Modern => {
                post.camera.lens.blades = 9;
                post.camera.lens.blade_roundness = 0.6;
            }
            LensPreset::NightFast => {
                post.camera.lens.f_number = 1.4;
                post.camera.lens.blades = 6;
                post.camera.lens.blade_roundness = 0.15;
            }
        }
    }
}

/// Computes `(rays, steps_per_ray)` for `blades` so the GPU pass never exceeds
/// [`GLARE_MAX_TAPS`]. Returns `(0, 0)` when `blades == 0`.
pub fn glare_tap_plan(blades: u8) -> (usize, usize) {
    if blades == 0 {
        return (0, 0);
    }
    let raw_spikes = if blades % 2 == 0 {
        usize::from(blades)
    } else {
        usize::from(blades) * 2
    };
    let rays = raw_spikes.min(MAX_ACTIVE_RAYS);
    let spike_budget = GLARE_MAX_TAPS - FIXED_GLARE_TAPS;
    let steps = (spike_budget / rays).clamp(1, 6);
    (rays, steps)
}

/// Total texture taps per pixel issued by the GPU glare pass for `blades`.
/// Always `<= GLARE_MAX_TAPS` (`48`).
pub fn glare_pass_taps(blades: u8) -> usize {
    if blades == 0 {
        return 0;
    }
    let (rays, steps) = glare_tap_plan(blades);
    FIXED_GLARE_TAPS + rays * steps
}

/// Starburst spike reach in full-resolution pixels for `lens` at sensor pixel
/// pitch `pixel_pitch_mm` (millimetres per pixel).
///
/// Scales with the Airy disc diameter `2.44 · λ · N` divided by `pixel_pitch_mm`
/// and fades as `blade_roundness` approaches `1.0`.
pub fn spike_length_px(lens: &PhysicalCamera, pixel_pitch_mm: f64) -> f64 {
    if lens.blades == 0 || !pixel_pitch_mm.is_finite() || pixel_pitch_mm <= 0.0 {
        return 0.0;
    }
    let airy_mm = lens.airy_diameter_um(REFERENCE_LAMBDA_NM) * 1e-3;
    let airy_px = airy_mm / pixel_pitch_mm;
    let sharpness = 1.0 - 0.85 * clamp_f64(lens.blade_roundness, 0.0, 1.0);
    (16.0 + 48.0 * airy_px) * sharpness
}

/// Centre weight of the starburst kernel, smoothly shifting light from the
/// diffraction spikes back into the central Airy core as spike reach shrinks.
pub fn starburst_core_weight(spike_len_px: f64) -> f64 {
    let t = clamp_f64(spike_len_px / 40.0, 0.0, 1.0);
    0.12 + 0.78 * (1.0 - t)
}

/// Ghost reflection source coordinate for screen coordinate `(u, v)` and ghost
/// scale `scale`: `0.5 + scale · (0.5 − uv)`.
pub fn ghost_uv(u: f64, v: f64, scale: f64) -> (f64, f64) {
    (0.5 + scale * (0.5 - u), 0.5 + scale * (0.5 - v))
}

/// Packs `Uniform::CameraGlare` (`[blades, rotation_rad, spike_length_px, glare_share]`)
/// for a viewport of `viewport_width_px` pixels.
#[inline(never)]
pub fn pack_glare_uniform(
    lens: &PhysicalCamera,
    glare_share: f32,
    viewport_width_px: u32,
) -> [f32; 4] {
    if lens.blades == 0 || glare_share <= 0.0 {
        return [0.0; 4];
    }
    let airy_px =
        0.001_342_f32 * (lens.f_number as f32).max(0.0) * (viewport_width_px.max(1) as f32)
            / (lens.sensor_mm as f32).max(1e-6);
    let r = simbiguity_math::clamp_f32(lens.blade_roundness as f32, 0.0, 1.0);
    let len_px = (16.0 + 48.0 * airy_px) * (1.0 - 0.85 * r);
    [
        f32::from(lens.blades),
        0.0,
        len_px,
        simbiguity_math::clamp_f32(glare_share, 0.0, 1.0),
    ]
}

/// Evaluates the normalised Fraunhofer diffraction starburst kernel on `image`
/// for `lens` at pixel pitch `pixel_pitch_mm`.
///
/// The discrete kernel weights sum to `1.0`, so total light is conserved for
/// any source clear of the image border.
pub fn starburst(image: &Image, lens: &PhysicalCamera, pixel_pitch_mm: f64) -> Image {
    let (rays, steps) = glare_tap_plan(lens.blades);
    if rays == 0 || steps == 0 {
        return image.clone();
    }
    let raw_len = spike_length_px(lens, pixel_pitch_mm);
    let max_reach = 0.25 * (image.width.min(image.height) as f64);
    let len_px = clamp_f64(raw_len, 0.0, max_reach);
    let w_center = starburst_core_weight(raw_len);
    let w_spikes = 1.0 - w_center;

    let mut inv_r2_sum = 0.0;
    for m in 1..=steps {
        let t = (m as f64) / (steps as f64);
        inv_r2_sum += 1.0 / (1.0 + 4.0 * t * t);
    }
    let total_spike_w = (rays as f64) * inv_r2_sum;

    let mut dirs = Vec::with_capacity(rays);
    for k in 0..rays {
        let angle = (k as f64) * (TAU / rays as f64);
        let (s, c) = float::sin_cos(angle);
        dirs.push((c, s));
    }

    let inv_w = 1.0 / image.width as f64;
    let inv_h = 1.0 / image.height as f64;
    let step_px = len_px / steps as f64;

    let mut out = Image::new(image.width, image.height);
    for y in 0..image.height {
        let v = (y as f64 + 0.5) * inv_h;
        for x in 0..image.width {
            let u = (x as f64 + 0.5) * inv_w;
            let center = image.get(x, y);
            let mut acc = 0.0;
            for &(dx, dy) in &dirs {
                for m in 1..=steps {
                    let t = (m as f64) / (steps as f64);
                    let w = 1.0 / (1.0 + 4.0 * t * t);
                    let r = step_px * (m as f64);
                    let su = u + dx * r * inv_w;
                    let sv = v + dy * r * inv_h;
                    acc += image.sample(su, sv) * w;
                }
            }
            let val = w_center * center + w_spikes * (acc / total_spike_w);
            out.set(x, y, val);
        }
    }
    out
}

/// Evaluates the normalised internal-reflection ghost field on `image` for `lens`.
///
/// Each ghost `i` samples `0.5 + sᵢ · (0.5 − uv)` weighted by `wᵢ · sᵢ²`
/// (the Jacobian determinant of the reflection mapping), conserving total light.
pub fn ghosts(image: &Image, _lens: &PhysicalCamera) -> Image {
    let inv_w = 1.0 / image.width as f64;
    let inv_h = 1.0 / image.height as f64;
    let mut out = Image::new(image.width, image.height);
    for y in 0..image.height {
        let v = (y as f64 + 0.5) * inv_h;
        for x in 0..image.width {
            let u = (x as f64 + 0.5) * inv_w;
            let mut acc = 0.0;
            for i in 0..GHOSTS {
                let s = GHOST_SCALES[i];
                let (gu, gv) = ghost_uv(u, v, s);
                acc += GHOST_WEIGHTS[i] * (s * s) * image.sample(gu, gv);
            }
            out.set(x, y, acc);
        }
    }
    out
}

/// Applies lens glare inside the bloom scatter budget `strength`:
///
/// - `1 − strength` remains unscattered in `image`;
/// - `strength · (1 − glare_share)` goes to the soft isotropic halo;
/// - `strength · glare_share` is split between [`starburst`] and [`ghosts`].
///
/// Because every kernel is normalised to unit sum, total light is conserved
/// to `≤ 1e-9` relative for sources clear of the image border.
pub fn glare(image: &Image, strength: f64, glare_share: f64, lens: &PhysicalCamera) -> Image {
    let s = clamp_f64(strength, 0.0, 1.0);
    if s <= 0.0 {
        return image.clone();
    }
    let g = if lens.blades == 0 {
        0.0
    } else {
        clamp_f64(glare_share, 0.0, 1.0)
    };
    let pitch_mm = lens.sensor_mm.max(1e-6) / (image.width.max(1) as f64);
    let sb = if g > 0.0 {
        Some(starburst(image, lens, pitch_mm))
    } else {
        None
    };
    let gh = if g > 0.0 {
        Some(ghosts(image, lens))
    } else {
        None
    };

    let inv_w = 1.0 / image.width as f64;
    let inv_h = 1.0 / image.height as f64;
    let mut out = Image::new(image.width, image.height);
    for y in 0..image.height {
        let v = (y as f64 + 0.5) * inv_h;
        for x in 0..image.width {
            let u = (x as f64 + 0.5) * inv_w;
            let direct = image.get(x, y);
            let halo = tent(image, u, v);
            let glare_term = match (&sb, &gh) {
                (Some(s_img), Some(g_img)) => {
                    STARBURST_WEIGHT * s_img.get(x, y) + GHOST_WEIGHT * g_img.get(x, y)
                }
                _ => halo,
            };
            let scatter = (1.0 - g) * halo + g * glare_term;
            out.set(x, y, direct * (1.0 - s) + scatter * s);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bulb_image(w: usize, h: usize, cx: usize, cy: usize, intensity: f64) -> Image {
        let mut img = Image::new(w, h);
        img.set(cx, cy, intensity);
        img
    }

    /// Plan acceptance value (`ghost_of_corner_source_mirrors_through_centre`):
    /// a source at `(u = 0.8, v = 0.3)` with reflection scale `s = 1.0` maps to
    /// `(u' = 0.2, v' = 0.7)` through the frame centre `(0.5, 0.5)`.
    #[test]
    fn ghost_of_corner_source_mirrors_through_centre() {
        let (u, v) = ghost_uv(0.8, 0.3, 1.0);
        assert!((u - 0.2).abs() <= 1e-12, "u' = {u}");
        assert!((v - 0.7).abs() <= 1e-12, "v' = {v}");

        let w = 40;
        let h = 40;
        // Source near (u = 0.8, v = 0.3) -> pixel (32, 12); mirrored pixel is (7, 27).
        let img = bulb_image(w, h, 32, 12, 100.0);
        let gh = ghosts(&img, &PhysicalCamera::default());
        let mirror_val = gh.get(7, 27);
        let away_val = gh.get(2, 2);
        assert!(
            mirror_val > 10.0 && away_val < 1e-9,
            "mirror={mirror_val}, away={away_val}"
        );
    }

    /// Plan acceptance value (`glare_preserves_total_light`): redistributing
    /// `glare_share` of the bloom scatter into starburst and ghosts keeps total
    /// image energy unchanged to `<= 1e-9` relative.
    #[test]
    fn glare_preserves_total_light() {
        let img = bulb_image(64, 64, 32, 32, 1_000.0);
        let lens = PhysicalCamera {
            f_number: 8.0,
            blades: 6,
            blade_roundness: 0.0,
            ..PhysicalCamera::default()
        };
        let out = glare(&img, 0.14, 0.35, &lens);
        let total_in = img.total();
        let total_out = out.total();
        let rel_err = (total_out - total_in).abs() / total_in;
        assert!(
            rel_err <= 1e-9,
            "total_in={total_in}, total_out={total_out}, rel_err={rel_err:e}"
        );
        // Zero strength returns the input unchanged; zero blades keeps total light too.
        assert_eq!(glare(&img, 0.0, 0.35, &lens).total(), total_in);
        let no_blades = PhysicalCamera { blades: 0, ..lens };
        let total_no_blades = glare(&img, 0.14, 0.35, &no_blades).total();
        assert!((total_no_blades - total_in).abs() / total_in <= 1e-9);
    }

    /// Plan acceptance value (`modern_lens_scatter_matches_filmic_bloom`):
    /// `LensPreset::Modern` scatters `0.04`, keeping default `Post::filmic()` parity.
    #[test]
    fn modern_lens_scatter_matches_filmic_bloom() {
        assert_eq!(LensPreset::Modern.scatter(), 0.04);
        assert_eq!(LensPreset::Modern.scatter(), Post::filmic().bloom);
        let mut post = Post::filmic();
        LensPreset::Modern.apply(&mut post);
        assert_eq!(post.bloom, 0.04);
        assert_eq!(post.camera.lens.blades, 9);
        assert!(post.camera.glare_share > 0.0);
    }

    /// Plan acceptance value (`night_fast_lens_matches_fireflies_bloom`):
    /// `LensPreset::NightFast` scatters `0.14` (and `spread = 0.78`, f/1.4, 6 blades)
    /// so fireflies and lightning preserve their halo while gaining starbursts.
    #[test]
    fn night_fast_lens_matches_fireflies_bloom() {
        assert_eq!(LensPreset::NightFast.scatter(), 0.14);
        let mut post = Post::filmic();
        LensPreset::NightFast.apply(&mut post);
        assert_eq!(post.bloom, 0.14);
        assert_eq!(post.spread, 0.78);
        assert_eq!(post.camera.lens.f_number, 1.4);
        assert_eq!(post.camera.lens.blades, 6);
        assert!(post.camera.enabled);
    }

    /// Plan acceptance value (`glare_pass_taps_bounded`): every blade count
    /// (`0..=255`) issues at most `GLARE_MAX_TAPS` (`48`) texture taps per pixel.
    #[test]
    fn glare_pass_taps_bounded() {
        assert_eq!(GLARE_MAX_TAPS, 48);
        assert_eq!(glare_pass_taps(0), 0);
        assert_eq!(glare_tap_plan(0), (0, 0));
        for blades in 1u8..=255 {
            let taps = glare_pass_taps(blades);
            assert!(
                taps <= 48,
                "blades={blades} exceeded tap cap: {taps} > {GLARE_MAX_TAPS}"
            );
            assert!(taps > FIXED_GLARE_TAPS, "blades={blades} emitted no spikes");
        }
    }

    /// Stopping down lengthens diffraction spikes, blade roundness softens
    /// them, and `pack_glare_uniform` packs zero when disabled and positive
    /// spike length + share when enabled.
    #[test]
    fn spike_length_roundness_and_uniform_packing_behave_physically() {
        let wide = PhysicalCamera {
            f_number: 2.0,
            blades: 6,
            blade_roundness: 0.0,
            ..PhysicalCamera::default()
        };
        let stopped = PhysicalCamera {
            f_number: 16.0,
            ..wide
        };
        let rounded = PhysicalCamera {
            blade_roundness: 0.9,
            ..stopped
        };
        let len_wide = spike_length_px(&wide, REFERENCE_PITCH_MM);
        let len_stopped = spike_length_px(&stopped, REFERENCE_PITCH_MM);
        let len_rounded = spike_length_px(&rounded, REFERENCE_PITCH_MM);
        assert!(len_stopped > len_wide, "{len_stopped} <= {len_wide}");
        assert!(len_stopped > len_rounded, "{len_stopped} <= {len_rounded}");
        assert_eq!(spike_length_px(&wide, 0.0), 0.0);
        assert!((starburst_core_weight(0.0) - 0.90).abs() < 1e-12);
        assert!((starburst_core_weight(40.0) - 0.12).abs() < 1e-12);
        assert!(starburst_core_weight(len_stopped) <= starburst_core_weight(len_rounded));

        let u_on = pack_glare_uniform(&stopped, 0.35, 2880);
        assert_eq!(u_on[0], 6.0);
        assert!((f64::from(u_on[2]) - len_stopped).abs() < 1e-3);
        assert!((u_on[3] - 0.35).abs() < 1e-6);

        let u_off = pack_glare_uniform(&PhysicalCamera { blades: 0, ..wide }, 0.35, 2880);
        assert_eq!(u_off, [0.0; 4]);
        assert_eq!(pack_glare_uniform(&stopped, 0.0, 2880), [0.0; 4]);

        let img = bulb_image(32, 32, 16, 16, 100.0);
        let sb = starburst(&img, &stopped, REFERENCE_PITCH_MM);
        assert!((sb.total() - img.total()).abs() / img.total() <= 1e-9);
        assert_eq!(
            starburst(
                &img,
                &PhysicalCamera { blades: 0, ..wide },
                REFERENCE_PITCH_MM
            )
            .total(),
            img.total()
        );
    }
}
