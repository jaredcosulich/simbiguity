//! Non-generic handle-dispatch shims for [`super::FlagshipView`] keeping
//! `extern "C"` exports small in WASM codegen.

use crate::status::OK;

use super::{with_view_i32_dyn, FlagshipView, VIEWS};

#[inline(never)]
pub(crate) fn with_view_i32_0(handle: u32, f: fn(&mut FlagshipView) -> i32) -> i32 {
    with_view_i32_dyn(handle, &mut |v| f(v))
}

#[inline(never)]
pub(crate) fn with_view_i32_u32(handle: u32, a: u32, f: fn(&mut FlagshipView, u32) -> i32) -> i32 {
    with_view_i32_dyn(handle, &mut |v| f(v, a))
}

#[inline(never)]
pub(crate) fn with_view_i32_u32_2(
    handle: u32,
    a: u32,
    b: u32,
    f: fn(&mut FlagshipView, u32, u32) -> i32,
) -> i32 {
    with_view_i32_dyn(handle, &mut |v| f(v, a, b))
}

#[inline(never)]
pub(crate) fn with_view_i32_f64(handle: u32, a: f64, f: fn(&mut FlagshipView, f64) -> i32) -> i32 {
    with_view_i32_dyn(handle, &mut |v| f(v, a))
}

#[inline(never)]
pub(crate) fn with_view_f64_0(handle: u32, f: fn(&mut FlagshipView) -> f64) -> f64 {
    let mut out = -1.0;
    let _ = with_view_i32_dyn(handle, &mut |v| {
        out = f(v);
        OK
    });
    out
}

#[inline(never)]
pub(crate) fn with_view_ptr_0(handle: u32, f: fn(&mut FlagshipView) -> *const ()) -> *const () {
    VIEWS.with(|t| {
        t.with_any_ptr(
            handle,
            &mut |any| match any.downcast_mut::<FlagshipView>() {
                Some(v) => f(v),
                None => core::ptr::null(),
            },
        )
    })
}

#[inline(never)]
pub(crate) fn with_view_ptr_u32(
    handle: u32,
    a: u32,
    f: fn(&mut FlagshipView, u32) -> *const (),
) -> *const () {
    VIEWS.with(|t| {
        t.with_any_ptr(
            handle,
            &mut |any| match any.downcast_mut::<FlagshipView>() {
                Some(v) => f(v, a),
                None => core::ptr::null(),
            },
        )
    })
}
