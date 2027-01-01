//! Lazy irradiance-probe construction and on-demand baking for
//! [`crate::house::HouseView`].
//!
//! On WebGPU hardware where live ReSTIR GI replaces CPU irradiance probes,
//! deferring [`simbiguity_render::Probes::auto_for_level`] avoids baking 270
//! unused CPU probes on the cold-load path while preserving a bit-identical
//! on-demand fallback via [`HouseView::bake_probes`] (`house_bake_probes`).

use simbiguity_math::Vec3;
use simbiguity_render::{FirstPersonCamera, OrbitCamera, Probes};

use crate::house::{insert_view, with_fn, HouseView};
use crate::house_scene::{room_centre, COLUMNS, DEFAULT_HOUSE_SEED, ROOM, ROWS};

pub(crate) fn default_house_cameras() -> (FirstPersonCamera, OrbitCamera) {
    let start = room_centre(0, 0);
    let player = FirstPersonCamera {
        position: Vec3::new(start.x - 1.0, 1.6, start.z),
        yaw: (-90f64).to_radians(),
        ..FirstPersonCamera::default()
    };
    let map = OrbitCamera {
        target: Vec3::new(
            COLUMNS as f64 * ROOM * 0.5,
            0.0,
            -(ROWS as f64) * ROOM * 0.5,
        ),
        yaw: 0.0,
        pitch: 1.4,
        distance: 21.0,
        max_pitch: 1.5,
        min_distance: 8.0,
        max_distance: 40.0,
        fov_y: 50f64.to_radians(),
        ..OrbitCamera::default()
    };
    (player, map)
}

impl HouseView {
    /// Builds the house furnished from `seed` without pre-baking CPU irradiance
    /// probes. Call [`Self::bake_probes`] if the renderer later falls back to
    /// CPU probe GI (e.g. `?gi=probes`).
    #[inline(never)]
    pub fn with_seed_lazy_probes(seed: u64) -> HouseView {
        HouseView::with_seed_probes(seed, false)
    }

    /// Lazily bakes the multi-room CPU irradiance probe atlas if it was
    /// deferred at construction. Returns `true` when probes were newly baked,
    /// or `false` if probes were already present.
    #[inline(never)]
    pub fn bake_probes(&mut self) -> bool {
        if self.scene.probes.is_some() {
            return false;
        }
        self.scene.probes = Probes::auto_for_level(&self.scene, &self.layout.level);
        if self.scene.probes.is_some() {
            self.buf.probes_sent = None;
            self.scene_revision = self.scene_revision.wrapping_add(1);
            true
        } else {
            false
        }
    }
}

/// Builds a seeded house view with lazy (deferred) CPU irradiance probes for
/// WebGPU ReSTIR GI boot; returns a handle (never `0`).
#[no_mangle]
pub extern "C" fn house_new_with_seed_lazy(seed: u32) -> u32 {
    let seed = if seed == 0 {
        DEFAULT_HOUSE_SEED
    } else {
        u64::from(seed)
    };
    insert_view(HouseView::with_seed_lazy_probes(seed))
}

/// Lazily bakes CPU irradiance probes for handle `h` if deferred; returns `1`
/// if newly baked, `0` if already present, or a negative error code.
#[no_mangle]
pub extern "C" fn house_bake_probes(h: u32) -> i32 {
    with_fn(h, |v, _| i32::from(v.bake_probes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::house::house_free;
    use crate::status::{ERR_HANDLE, OK};

    /// Lazily baking CPU irradiance probes on `HouseView::with_seed_lazy_probes`
    /// yields a bit-identical first encoded 640x400 frame (0 differing words)
    /// compared to eager `HouseView::with_seed`.
    #[test]
    fn lazy_probe_bake_matches_eager_house_bit_identically() {
        let mut eager = HouseView::with_seed(0);
        let mut lazy = HouseView::with_seed_lazy_probes(0);
        assert!(eager.scene.probes.is_some());
        assert!(lazy.scene.probes.is_none());

        assert!(lazy.bake_probes(), "first bake_probes must populate probes");
        assert!(lazy.scene.probes.is_some());
        assert!(
            !lazy.bake_probes(),
            "second bake_probes must be a no-op returning false"
        );

        let w_eager = eager.encode(640, 400);
        let w_lazy = lazy.encode(640, 400);
        assert_eq!(w_eager.len(), w_lazy.len());
        let diffs = w_eager
            .iter()
            .zip(w_lazy.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(diffs, 0, "lazy-baked house frame must match eager frame");
    }

    /// Exercises `house_new_with_seed_lazy` and `house_bake_probes` FFI exports
    /// including repeat idempotence and `ERR_HANDLE` after `house_free`.
    #[test]
    fn house_lazy_and_bake_probes_exports_work() {
        let h = house_new_with_seed_lazy(0);
        assert_ne!(h, 0);
        assert_eq!(house_bake_probes(h), 1);
        assert_eq!(house_bake_probes(h), 0);
        assert_eq!(house_free(h), OK);
        assert_eq!(house_bake_probes(h), ERR_HANDLE);
    }
}
