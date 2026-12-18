//! Live WebGPU ReSTIR GI `WGPT`/`WGRF` trace-scene packing and refit exports
//! for [`crate::house::HouseView`].

use simbiguity_render::LiveGpuScene;

use crate::house::{with_fn, with_ptr_fn};
use crate::status::{fail, ERR_INDEX};

/// Packs the walkable house's full triangle [`simbiguity_render::TraceScene`]
/// into a deterministic `WGPT` buffer for WebGPU ray-traced GI and returns its
/// byte length at [`house_trace_scene_pack_ptr`].
#[no_mangle]
pub extern "C" fn house_trace_scene_pack(h: u32) -> i32 {
    with_fn(h, |v, _| {
        v.set_map_extras(false);
        let live = LiveGpuScene::from_scene(&v.scene);
        v.trace_pack = live.pack_full();
        v.live_gpu = Some(live);
        v.trace_pack.len() as i32
    })
}

/// Refits the house's GPU BVH in-place (emitting a compact `WGRF` delta packet,
/// or a full `WGPT` buffer if door visibility changed topology) and returns its
/// byte length at [`house_trace_scene_pack_ptr`].
#[no_mangle]
pub extern "C" fn house_trace_scene_refit(h: u32) -> i32 {
    with_fn(h, |v, _| {
        v.set_map_extras(false);
        if let Some(live) = v.live_gpu.as_mut() {
            v.trace_pack = live.sync_scene(&v.scene);
        } else {
            let live = LiveGpuScene::from_scene(&v.scene);
            v.trace_pack = live.pack_full();
            v.live_gpu = Some(live);
        }
        v.trace_pack.len() as i32
    })
}

/// Pointer to the packed `WGPT`/`WGRF` bytes produced by
/// [`house_trace_scene_pack`] or [`house_trace_scene_refit`], or null if unset.
#[no_mangle]
pub extern "C" fn house_trace_scene_pack_ptr(h: u32) -> *const u8 {
    with_ptr_fn(h, |v, _| {
        if !v.trace_pack.is_empty() {
            v.trace_pack.as_ptr().cast()
        } else {
            core::ptr::null()
        }
    })
    .cast()
}

/// Byte length at [`house_trace_scene_pack_ptr`], or [`ERR_INDEX`] if not packed.
#[no_mangle]
pub extern "C" fn house_trace_scene_pack_len(h: u32) -> i32 {
    with_fn(h, |v, _| {
        if v.trace_pack.is_empty() {
            fail(
                ERR_INDEX,
                std::string::String::from("house trace scene not packed"),
            )
        } else {
            v.trace_pack.len() as i32
        }
    })
}

#[cfg(test)]
mod tests {
    use simbiguity_render::trace::{WGPT_MAGIC, WGPT_REFIT_MAGIC};

    use super::*;
    use crate::house::{house_free, house_new, house_set_door};
    use crate::status::{ERR_HANDLE, OK};

    fn read_u32(buf: &[u8], off: usize) -> u32 {
        u32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
    }

    /// House trace scene pack emits WGPT, an unchanged refit emits compact WGRF,
    /// closing a door triggers a topology WGPT rebuild, and freed handles fail.
    #[test]
    fn house_trace_scene_pack_and_refit_handle_motion_doors_and_errors() {
        let h = house_new();
        assert_ne!(h, 0);
        assert_eq!(house_trace_scene_pack_len(h), ERR_INDEX);
        assert!(house_trace_scene_pack_ptr(h).is_null());

        let full_len = house_trace_scene_pack(h);
        assert!(full_len > 80);
        assert_eq!(house_trace_scene_pack_len(h), full_len);
        let full = unsafe {
            core::slice::from_raw_parts(house_trace_scene_pack_ptr(h), full_len as usize)
        };
        assert_eq!(read_u32(full, 0), WGPT_MAGIC);

        let refit_len = house_trace_scene_refit(h);
        assert!(refit_len > 80 && refit_len < full_len);
        let refit = unsafe {
            core::slice::from_raw_parts(house_trace_scene_pack_ptr(h), refit_len as usize)
        };
        assert_eq!(read_u32(refit, 0), WGPT_REFIT_MAGIC);

        // Closing door 0 reveals its door leaf node, changing triangle topology -> WGPT rebuild.
        assert_eq!(house_set_door(h, 0, 0), OK);
        let closed_len = house_trace_scene_refit(h);
        assert!(closed_len > refit_len);
        let closed = unsafe {
            core::slice::from_raw_parts(house_trace_scene_pack_ptr(h), closed_len as usize)
        };
        assert_eq!(read_u32(closed, 0), WGPT_MAGIC);

        assert_eq!(house_free(h), OK);
        assert_eq!(house_trace_scene_pack(h), ERR_HANDLE);
        assert_eq!(house_trace_scene_refit(h), ERR_HANDLE);
        assert_eq!(house_trace_scene_pack_len(h), ERR_HANDLE);
        assert!(house_trace_scene_pack_ptr(h).is_null());
    }
}
