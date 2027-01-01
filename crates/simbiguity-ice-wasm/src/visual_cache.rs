//! Per-asset dirty keys and cached static noise tables for incremental
//! [`crate::IceView`] visual rebuilds.

use simbiguity_core::Simulation;
use simbiguity_ice::IceColumn;
use simbiguity_texture::Noise;

use crate::cutaway_texture::CutawayNoiseCache;
use crate::geometry::lake_ice_top_y;
use crate::textures::{ice_crack_intensity, IceSurfaceNoiseCache};

/// 128-bit collision-free dirty key for a cached visual asset.
pub(crate) type Key128 = [u64; 2];

#[inline]
fn key_init(tag: u64) -> Key128 {
    let mut k = [0xcbf2_9ce4_8422_2325_u64, 0x517c_c1b7_2722_0a95_u64];
    key_mix(&mut k, tag);
    k
}

#[inline]
fn key_mix(k: &mut Key128, v: u64) {
    k[0] = (k[0] ^ v).wrapping_mul(0x0000_0100_0000_01b3);
    k[1] = (k[1] ^ v.rotate_left(29)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
}

/// Computes the exact dirty key for `ice_mesh`.
pub(crate) fn compute_ice_mesh_key(col: &IceColumn, pack_fp: u64, is_polar: bool) -> Key128 {
    let mut k = key_init(u64::from(is_polar));
    if is_polar {
        key_mix(&mut k, pack_fp);
    } else {
        let h_tot = col.state().total_ice_m();
        let y_top = lake_ice_top_y(col);
        let vis_thick = if h_tot > 0.003 {
            (0.035 + h_tot * 1.35).clamp(0.035, 0.78)
        } else {
            0.008
        };
        key_mix(&mut k, y_top.to_bits());
        key_mix(&mut k, (y_top - vis_thick).to_bits());
    }
    k
}

/// Computes the exact dirty key for `snow_mesh`.
pub(crate) fn compute_snow_mesh_key(col: &IceColumn, is_polar: bool) -> Key128 {
    let s = col.state();
    if is_polar || s.snow_depth_m < 0.005 || s.total_ice_m() < 0.005 {
        key_init(0)
    } else {
        let mut k = key_init(1);
        key_mix(&mut k, lake_ice_top_y(col).to_bits());
        key_mix(&mut k, (s.snow_depth_m * 1.65).clamp(0.02, 0.55).to_bits());
        k
    }
}

/// Computes the exact dirty key for `ice_node.material`.
pub(crate) fn compute_ice_material_key(col: &IceColumn, is_polar: bool) -> Key128 {
    if is_polar {
        key_init(2)
    } else {
        let s = col.state();
        let total = s.total_ice_m();
        let si_frac = if total > 1e-4 {
            (s.snow_ice_m / total).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let mut k = key_init(u64::from(total > 0.004));
        key_mix(&mut k, u64::from(si_frac.to_bits()));
        k
    }
}

/// Computes the exact dirty keys for `ice_albedo` and `ice_normal`.
pub(crate) fn compute_ice_texture_keys(
    col: &IceColumn,
    pack_fp: u64,
    is_polar: bool,
) -> (Key128, u64, f64) {
    let s = col.state();
    let total_ice = s.total_ice_m();
    let crack_intensity = ice_crack_intensity(total_ice);
    let crack_bits = crack_intensity.to_bits();

    let albedo_key = if is_polar {
        let mut k = key_init(2);
        key_mix(&mut k, crack_bits);
        key_mix(&mut k, pack_fp);
        k
    } else if total_ice < 0.004 {
        key_init(0)
    } else {
        let depth_tint = (total_ice / 0.40).clamp(0.0, 1.0);
        let snow_ice_frac = if total_ice > 1e-4 {
            (s.snow_ice_m / total_ice).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let effective_si = if snow_ice_frac > 0.02 {
            snow_ice_frac
        } else {
            0.0
        };
        let snow_cover = (s.snow_depth_m / 0.18).clamp(0.0, 1.0);
        let mut k = key_init(1);
        key_mix(&mut k, depth_tint.to_bits());
        key_mix(&mut k, crack_bits);
        key_mix(&mut k, effective_si.to_bits());
        key_mix(&mut k, snow_cover.to_bits());
        k
    };
    (albedo_key, crack_bits, crack_intensity)
}

/// Computes the exact dirty key for `cutaway_albedo`.
pub(crate) fn compute_cutaway_key(col: &IceColumn) -> Key128 {
    let s = col.state();
    let is_salty = s.salinity_psu.first().copied().unwrap_or(0.0) > 5.0;
    let brine_active = is_salty && s.brine_rejected_g_m2 > 1.0;
    let flags =
        u64::from(is_salty) | (u64::from(brine_active) << 1) | ((s.temp_c.len() as u64) << 2);
    let mut k = key_init(flags);
    for &t in &s.temp_c {
        key_mix(&mut k, t.to_bits());
    }
    if brine_active {
        for &sal in &s.salinity_psu {
            key_mix(&mut k, sal.to_bits());
        }
    }
    k
}

/// Per-asset dirty keys and cached invariant noise fields owned by [`crate::IceView`].
pub(crate) struct VisualCache {
    valid_mask: u8,
    keys: [Key128; 6],
    pub ice_surface_noise: IceSurfaceNoiseCache,
    pub cutaway_noise: CutawayNoiseCache,
}

impl VisualCache {
    /// Creates an empty dirty-key cache with precomputed static ice-surface noise.
    #[cold]
    #[inline(never)]
    pub(crate) fn new(noise: &Noise) -> Self {
        Self {
            valid_mask: 0,
            keys: [[0, 0]; 6],
            ice_surface_noise: IceSurfaceNoiseCache::new(noise),
            cutaway_noise: CutawayNoiseCache::new(),
        }
    }

    /// Returns `true` and records `key` if asset `slot` (`0..6`) is stale.
    #[inline]
    pub(crate) fn check_and_update(&mut self, slot: usize, key: Key128) -> bool {
        let bit = 1u8 << slot;
        if (self.valid_mask & bit) != 0 && self.keys[slot] == key {
            return false;
        }
        self.valid_mask |= bit;
        self.keys[slot] = key;
        true
    }
}
