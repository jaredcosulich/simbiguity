//! Per-light path-traced baked lighting for static rooms, mixed live by simulations.
//!
//! Light transport is linear: the indirect light at a surface is the sum of
//! each light source's bounce contribution, scaled by that light's current
//! intensity and colour. This module bakes each light source independently
//! offline from the full-geometry [`crate::TraceScene`]:
//!
//! - **Diffuse indirect lightmaps** (`u_bakedLightmaps`): one lightmap layer
//!   per light, sampled via the mesh's non-overlapping second UV set (`a_uv2`).
//! - **Parallax-corrected reflection probes** (`u_bakedRefl`): one GGX-prefiltered
//!   octahedral mip strip per light, box-projected to the room bounds.
//! - **Irradiance volume** (`u_bakedVolume`): one octahedral probe volume per
//!   light (sharing the [`crate::ProbeGrid`] layout and Chebyshev visibility
//!   moments), sampled by movable objects carried through the room.
//!
//! At runtime, simulations update [`BakedLight::weights`] in O(1) without
//! re-uploading textures; the PBR and reflection shaders sum the baked layers
//! weighted by those values while direct light and shadows remain live.

mod baker;
mod codec;
mod format;
mod lightmap;
mod lightmap_filter;
mod probes;
mod sampling;
#[cfg(test)]
mod tests;

use alloc::vec::Vec;

use simbiguity_geometry::LightmapAtlasConfig;
use simbiguity_math::Vec3;

use crate::probes::ProbeGrid;

pub use baker::{bake_scene, bake_scene_combined, baked_geometry_hash, prepare_scene_for_bake};
pub use codec::{decode_rgb9e5, encode_rgb9e5};
pub use format::{BakeError, BAKE_MAGIC, BAKE_VERSION};
pub use sampling::charlie_directional_albedo;

/// Maximum number of independently mixable baked light channels per room.
pub const MAX_BAKED_LIGHTS: usize = 8;

/// Configuration for offline per-light path-traced baking.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BakeConfig {
    /// Square lightmap atlas resolution in texels (`>= 16`, default `256`).
    pub atlas_resolution: u32,
    /// Gutter padding in texels between adjacent lightmap charts (default `2`).
    pub atlas_padding: u32,
    /// Cosine-weighted hemisphere indirect samples per lightmap texel (default `64`).
    pub samples_per_texel: u32,
    /// Maximum indirect bounce depth (default `11`, matching `PHOTO_MAX_BOUNCES - 1`).
    pub max_bounces: usize,
    /// Inner octahedral resolution of each reflection probe mip tile (default `16`).
    pub refl_inner: u32,
    /// Number of GGX roughness mips in each reflection probe strip (default `4`).
    pub refl_mips: u32,
    /// Samples per octahedral texel when tracing each reflection probe (default `32`).
    pub refl_samples: u32,
    /// Target spacing (metres) for the baked irradiance volume (default `0.80`).
    pub vol_spacing: f64,
    /// Fibonacci hemisphere rays traced per irradiance volume probe (default `128`).
    pub vol_rays: usize,
    /// Explicit deterministic seed for all random sampling (default `0xBA4E_0001`).
    pub seed: u64,
    /// When `true`, includes an extra channel for uniform sky (`ambient_lux`) and
    /// emissive surfaces so the full scene sums to the path-traced reference.
    pub include_sky_channel: bool,
}

impl Default for BakeConfig {
    fn default() -> BakeConfig {
        BakeConfig {
            atlas_resolution: 256,
            atlas_padding: 2,
            samples_per_texel: 64,
            max_bounces: 11,
            refl_inner: 16,
            refl_mips: 4,
            refl_samples: 32,
            vol_spacing: 0.80,
            vol_rays: 128,
            seed: 0xBA4E_0001,
            include_sky_channel: true,
        }
    }
}

/// Runtime baked lighting asset for a room: per-light lightmaps, per-light
/// parallax-corrected reflection probes, per-light irradiance volume for
/// movable objects, and live per-light RGB mixing weights.
#[derive(Debug, Clone, PartialEq)]
pub struct BakedLight {
    /// Seed used to generate this bake.
    pub seed: u64,
    /// FNV-1a hash of the static scene geometry this bake matches.
    pub geometry_hash: u64,
    /// Lightmap atlas resolution used when packing lightmap UVs.
    pub atlas_resolution: u32,
    /// Lightmap gutter padding used when packing lightmap UVs.
    pub atlas_padding: u32,
    /// Number of baked light channels (`1..=MAX_BAKED_LIGHTS`).
    pub light_count: usize,
    /// Lightmap width in texels.
    pub lm_width: u32,
    /// Lightmap height in texels.
    pub lm_height: u32,
    /// Packed RGBA32F texels for `u_bakedLightmaps` (`light_count * lm_width * lm_height * 4`).
    pub lightmap_texels: Vec<f32>,
    /// World-space centre of the baked reflection probe, metres.
    pub refl_pos: Vec3,
    /// Minimum corner of the room box used for reflection parallax correction.
    pub refl_box_min: Vec3,
    /// Maximum corner of the room box used for reflection parallax correction.
    pub refl_box_max: Vec3,
    /// Inner octahedral texel resolution of each reflection probe mip tile.
    pub refl_inner: u32,
    /// Number of GGX roughness mips per reflection probe layer.
    pub refl_mips: u32,
    /// Reflection probe strip width (`refl_mips * (refl_inner + 2)`).
    pub refl_width: u32,
    /// Reflection probe strip height (`refl_inner + 2`).
    pub refl_height: u32,
    /// Packed RGBA32F texels for `u_bakedRefl` (`light_count * refl_width * refl_height * 4`).
    pub refl_texels: Vec<f32>,
    /// Spatial probe grid of the baked irradiance volume for movable objects.
    pub vol_grid: ProbeGrid,
    /// Normal bias (metres) used when querying the baked irradiance volume.
    pub vol_normal_bias: f64,
    /// Volume atlas width in texels (`nx * ny * TILE`).
    pub vol_width: u32,
    /// Volume atlas height in texels (`nz * TILE * 2`).
    pub vol_height: u32,
    /// Packed RGBA32F texels for `u_bakedVolume` (`light_count * vol_width * vol_height * 4`).
    pub vol_texels: Vec<f32>,
    /// Current live per-light RGB mixing weights (updated in O(1) by simulations).
    pub weights: Vec<[f32; 3]>,
    /// Default reference RGB weights matching the scene as baked.
    pub default_weights: Vec<[f32; 3]>,
    /// Reference scalar intensities (lumens or lux) of each baked light channel.
    pub ref_intensities: Vec<f64>,
    /// `true` for the channel holding uniform sky (`ambient_lux`) / emissive bounce.
    pub is_sky_channel: Vec<bool>,
    /// Monotonic version counter used by [`crate::FrameBuf`] for GPU atlas upload caching.
    pub version: u64,
}

impl BakedLight {
    /// Monotonic version counter for GPU texture upload caching.
    ///
    /// Changing live mixing weights does **not** bump `version`, so dimming or
    /// recolouring lights never re-uploads any textures.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Atlas configuration needed by [`prepare_scene_for_bake`] to reproduce
    /// this bake's lightmap UVs on a freshly built scene.
    pub fn atlas_config(&self) -> LightmapAtlasConfig {
        LightmapAtlasConfig {
            resolution: self.atlas_resolution,
            padding: self.atlas_padding,
            max_chart_triangles: 128,
        }
    }

    /// Sets the live RGB mixing weight for baked channel `index` in O(1).
    pub fn set_weight(&mut self, index: usize, rgb: [f32; 3]) {
        if let Some(slot) = self.weights.get_mut(index) {
            *slot = [rgb[0].max(0.0), rgb[1].max(0.0), rgb[2].max(0.0)];
        }
    }

    /// Scales baked channel `index` relative to its reference colour and
    /// intensity (`scale = 1.0` = as baked, `0.3` = dimmed to 30%, `0.0` = off).
    pub fn set_intensity_scale(&mut self, index: usize, scale: f32) {
        let s = scale.max(0.0);
        if let (Some(slot), Some(&dw)) =
            (self.weights.get_mut(index), self.default_weights.get(index))
        {
            *slot = [dw[0] * s, dw[1] * s, dw[2] * s];
        }
    }

    /// Sets baked channel `index` to an explicit relative intensity `scale`
    /// and linear RGB `color` (e.g. a tungsten filament cooling as it dims).
    pub fn set_intensity_and_color(&mut self, index: usize, scale: f32, color: [f32; 3]) {
        let s = scale.max(0.0);
        if let Some(slot) = self.weights.get_mut(index) {
            *slot = [
                (color[0] * s).max(0.0),
                (color[1] * s).max(0.0),
                (color[2] * s).max(0.0),
            ];
        }
    }

    /// Restores all baked channel weights to their baked defaults.
    pub fn reset_weights(&mut self) {
        self.weights = self.default_weights.clone();
    }

    /// Serialises this bake into the compact, deterministic `.sbbake` format.
    pub fn to_bytes(&self) -> Vec<u8> {
        format::encode_baked(self)
    }

    /// Decodes a `.sbbake` byte slice into a [`BakedLight`].
    pub fn from_bytes(bytes: &[u8]) -> Result<BakedLight, BakeError> {
        format::decode_baked(bytes)
    }

    /// Packs the per-light mixing weights into `MAX_BAKED_LIGHTS` `vec4`
    /// uniform values (`u_bakedWeight0..7`).
    pub fn weight_uniforms(&self) -> [[f32; 4]; MAX_BAKED_LIGHTS] {
        let mut out = [[0.0f32; 4]; MAX_BAKED_LIGHTS];
        for (dst, &w) in out.iter_mut().zip(self.weights.iter()) {
            *dst = [w[0], w[1], w[2], 0.0];
        }
        out
    }
}

/// SplitMix64 mixing function for deterministic per-texel / per-probe seeds.
fn mix_seed(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Derives a deterministic per-item RNG seed from `(base_seed, channel, a, b)`.
pub(super) fn item_seed(base_seed: u64, channel: usize, a: u32, b: u32) -> u64 {
    let mut h = mix_seed(base_seed ^ ((channel as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)));
    h = mix_seed(h ^ u64::from(a));
    mix_seed(h ^ u64::from(b))
}
