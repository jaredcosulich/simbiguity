//! Static procedural layer recipes (`LAYER_SPECS`) and exact sRGB threshold
//! lookup table for the 4×2 terrain material atlas baker in [`super`].

#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::float;

use crate::terrain_material::TERRAIN_LAYER_COUNT;
#[cfg(not(target_arch = "wasm32"))]
use crate::terrain_material::{linear_to_srgb_u8, pack_splat_rgba, GroundLayerWeights};

/// Exact sorted 255-entry `f32` decision-threshold table plus 4097-entry
/// bucket index for [`linear_to_srgb_u8`], built once per process when `std`
/// is enabled. Because the minimum gap between consecutive sRGB thresholds
/// (`~3.035e-4` near zero) strictly exceeds `1 / 4096` (`~2.441e-4`), every
/// bucket spans at most one threshold, making [`Self::encode`] completely
/// loop-free and bit-identical to [`linear_to_srgb_u8`] for every `f32`.
/// Gated to native targets to keep outdoor WASM bridges compact.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct SrgbThresholds {
    pub(super) thresholds: [f32; 256],
    bucket_lo: [u8; 4097],
}

#[cfg(not(target_arch = "wasm32"))]
impl SrgbThresholds {
    #[inline(never)]
    pub(crate) fn build() -> Self {
        let mut thresholds = [f32::INFINITY; 256];
        for (k, slot) in thresholds.iter_mut().enumerate().take(255) {
            let s = (k as f64 + 0.5) / 255.0;
            let lin = if s <= 0.040_45 {
                s / 12.92
            } else {
                float::powf((s + 0.055) / 1.055, 2.4)
            };
            let approx = (lin as f32).clamp(0.0, 1.0);
            let mut t = f32::from_bits(approx.to_bits().saturating_sub(2));
            let target = (k + 1) as u8;
            while linear_to_srgb_u8(t) < target && t < 1.0 {
                t = f32::from_bits(t.to_bits() + 1);
            }
            *slot = t;
        }
        let mut bucket_lo = [0u8; 4097];
        let mut idx = 0usize;
        for (b, slot) in bucket_lo.iter_mut().enumerate() {
            let x = b as f32 * (1.0 / 4096.0);
            while idx < 255 && x >= thresholds[idx] {
                idx += 1;
            }
            *slot = idx as u8;
        }
        Self {
            thresholds,
            bucket_lo,
        }
    }

    /// Runs `f` with a shared cached [`SrgbThresholds`] table (built once per
    /// process when `std` is enabled; built on stack otherwise).
    #[inline]
    pub(crate) fn with_cached<R>(f: impl FnOnce(&Self) -> R) -> R {
        #[cfg(feature = "std")]
        {
            static CACHE: std::sync::OnceLock<SrgbThresholds> = std::sync::OnceLock::new();
            f(CACHE.get_or_init(Self::build))
        }
        #[cfg(not(feature = "std"))]
        {
            let lut = Self::build();
            f(&lut)
        }
    }

    /// Evaluates [`linear_to_srgb_u8`] over the exact threshold table with zero
    /// `powf` calls and no loop.
    #[inline(always)]
    pub(crate) fn encode(&self, c: f32) -> u8 {
        if c <= 0.0 || c.is_nan() {
            return 0;
        }
        if c >= 1.0 {
            return 255;
        }
        let b = (c * 4096.0) as usize;
        let idx = usize::from(self.bucket_lo[b]);
        idx as u8 + u8::from(c >= self.thresholds[idx])
    }

    /// Packs linear RGB + perceptual roughness into an RGBA8 far-ground word.
    #[inline]
    pub(crate) fn pack_far_rgba(&self, rgb: [f32; 3], rough: f32) -> u32 {
        let r = u32::from(self.encode(rgb[0]));
        let g = u32::from(self.encode(rgb[1]));
        let b = u32::from(self.encode(rgb[2]));
        let a = (float::floor(f64::from(rough.clamp(0.0, 1.0)) * 255.0 + 0.5) as u32).min(255);
        r | (g << 8) | (b << 16) | (a << 24)
    }
}

/// 1-slot cached packer for repeated [`GroundLayerWeights`] on native clipmap updates.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct LayeredSlotPacker<'a> {
    pub(crate) srgb_lut: &'a SrgbThresholds,
    last: Option<(GroundLayerWeights, (u16, u32, u32, u32))>,
}

#[cfg(not(target_arch = "wasm32"))]
impl<'a> LayeredSlotPacker<'a> {
    #[inline]
    pub(crate) fn new(srgb_lut: &'a SrgbThresholds) -> Self {
        Self {
            srgb_lut,
            last: None,
        }
    }

    #[inline]
    pub(crate) fn pack(&mut self, gl: GroundLayerWeights) -> (u16, u32, u32, u32) {
        if let Some((prev, packed)) = self.last {
            if prev == gl {
                return packed;
            }
        }
        let far = self.srgb_lut.pack_far_rgba(gl.far_color, gl.far_roughness);
        let w = gl.splat;
        let packed = (
            u16::from(gl.overlay_surface.0) | (u16::from(gl.overlay_surface.1) << 8),
            pack_splat_rgba([w[0], w[1], w[2], w[3]]),
            pack_splat_rgba([w[4], w[5], w[6], w[7]]),
            far,
        );
        self.last = Some((gl, packed));
        packed
    }
}

/// Compact per-layer recipe controlling procedural height, Worley cobbles,
/// strata/ripples, roughness modulation, and normal relief strength.
#[derive(Clone, Copy)]
pub(super) struct LayerSpec {
    pub(super) worley_cells: u32,
    pub(super) worley_seed: u32,
    pub(super) wave_freq: f32,
    pub(super) wave_axis_v: bool,
    pub(super) h_base: f32,
    pub(super) h_lo: f32,
    pub(super) h_hi: f32,
    pub(super) h_feat: f32,
    pub(super) h_min: f32,
    pub(super) h_max: f32,
    pub(super) shade_lo: f32,
    pub(super) shade_span: f32,
    pub(super) rough_var: f32,
    pub(super) rough_min: f32,
    pub(super) rough_max: f32,
    pub(super) ao_base: f32,
    pub(super) normal_strength: f32,
}

pub(super) const LAYER_SPECS: [LayerSpec; TERRAIN_LAYER_COUNT] = [
    // 0: Grass
    LayerSpec {
        worley_cells: 0,
        worley_seed: 73,
        wave_freq: 0.0,
        wave_axis_v: false,
        h_base: 0.28,
        h_lo: 0.21,
        h_hi: 0.21,
        h_feat: 0.0,
        h_min: 0.05,
        h_max: 0.78,
        shade_lo: 0.76,
        shade_span: 0.48,
        rough_var: 0.10,
        rough_min: 0.55,
        rough_max: 0.96,
        ao_base: 0.68,
        normal_strength: 2.4,
    },
    // 1: Soil
    LayerSpec {
        worley_cells: 8,
        worley_seed: 19,
        wave_freq: 0.0,
        wave_axis_v: false,
        h_base: 0.22,
        h_lo: 0.38,
        h_hi: 0.18,
        h_feat: 0.22,
        h_min: 0.05,
        h_max: 0.84,
        shade_lo: 0.72,
        shade_span: 0.46,
        rough_var: -0.12,
        rough_min: 0.65,
        rough_max: 0.98,
        ao_base: 0.62,
        normal_strength: 2.4,
    },
    // 2: Rock (strata + Worley cracks)
    LayerSpec {
        worley_cells: 5,
        worley_seed: 31,
        wave_freq: 6.0,
        wave_axis_v: true,
        h_base: 0.48,
        h_lo: 0.0,
        h_hi: 0.12,
        h_feat: 0.40,
        h_min: 0.15,
        h_max: 0.99,
        shade_lo: 0.62,
        shade_span: 0.46,
        rough_var: 0.08,
        rough_min: 0.48,
        rough_max: 0.96,
        ao_base: 0.45,
        normal_strength: 3.4,
    },
    // 3: Scree / gravel cobbles
    LayerSpec {
        worley_cells: 9,
        worley_seed: 47,
        wave_freq: 0.0,
        wave_axis_v: false,
        h_base: 0.14,
        h_lo: 0.0,
        h_hi: 0.12,
        h_feat: 0.74,
        h_min: 0.05,
        h_max: 0.99,
        shade_lo: 0.62,
        shade_span: 0.50,
        rough_var: -0.14,
        rough_min: 0.50,
        rough_max: 0.96,
        ao_base: 0.42,
        normal_strength: 3.4,
    },
    // 4: Sand ripples
    LayerSpec {
        worley_cells: 0,
        worley_seed: 0,
        wave_freq: 8.0,
        wave_axis_v: false,
        h_base: 0.32,
        h_lo: 0.18,
        h_hi: 0.10,
        h_feat: 0.26,
        h_min: 0.10,
        h_max: 0.80,
        shade_lo: 0.86,
        shade_span: 0.24,
        rough_var: 0.08,
        rough_min: 0.62,
        rough_max: 0.94,
        ao_base: 0.78,
        normal_strength: 1.6,
    },
    // 5: Snow drift
    LayerSpec {
        worley_cells: 0,
        worley_seed: 0,
        wave_freq: 0.0,
        wave_axis_v: false,
        h_base: 0.42,
        h_lo: 0.23,
        h_hi: 0.13,
        h_feat: 0.0,
        h_min: 0.20,
        h_max: 0.88,
        shade_lo: 0.92,
        shade_span: 0.14,
        rough_var: -0.14,
        rough_min: 0.32,
        rough_max: 0.72,
        ao_base: 0.84,
        normal_strength: 1.6,
    },
    // 6: Wet soil (glossy puddles + moss hints)
    LayerSpec {
        worley_cells: 0,
        worley_seed: 0,
        wave_freq: 0.0,
        wave_axis_v: false,
        h_base: 0.16,
        h_lo: 0.36,
        h_hi: 0.18,
        h_feat: 0.0,
        h_min: 0.05,
        h_max: 0.72,
        shade_lo: 0.68,
        shade_span: 0.42,
        rough_var: 0.14,
        rough_min: 0.10,
        rough_max: 0.68,
        ao_base: 0.64,
        normal_strength: 2.4,
    },
    // 7: Dry ridge crust + lichen
    LayerSpec {
        worley_cells: 6,
        worley_seed: 89,
        wave_freq: 0.0,
        wave_axis_v: false,
        h_base: 0.36,
        h_lo: 0.18,
        h_hi: 0.12,
        h_feat: 0.34,
        h_min: 0.12,
        h_max: 0.95,
        shade_lo: 0.78,
        shade_span: 0.36,
        rough_var: -0.08,
        rough_min: 0.68,
        rough_max: 0.98,
        ao_base: 0.56,
        normal_strength: 2.4,
    },
];
