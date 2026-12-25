//! Non-generic handle-dispatch shims for [`super::FlagshipView`] keeping
//! `extern "C"` exports small in WASM codegen.

use crate::status::OK;

use super::{with_view_i32_dyn, FlagshipView};

#[inline(never)]
pub(crate) fn with_view_i32_u32(handle: u32, a: u32, f: fn(&mut FlagshipView, u32) -> i32) -> i32 {
    with_view_i32_dyn(handle, &mut |v| f(v, a))
}

#[inline(never)]
pub(crate) fn with_view_i32_u32_3(
    handle: u32,
    a: u32,
    b: u32,
    c: u32,
    f: fn(&mut FlagshipView, u32, u32, u32) -> i32,
) -> i32 {
    with_view_i32_dyn(handle, &mut |v| f(v, a, b, c))
}

#[inline(never)]
pub(crate) fn with_view_i32_f64(handle: u32, a: f64, f: fn(&mut FlagshipView, f64) -> i32) -> i32 {
    with_view_i32_dyn(handle, &mut |v| f(v, a))
}

#[inline(never)]
pub(crate) fn with_view_i32_f64s(
    handle: u32,
    args: &[f64; 5],
    f: fn(&mut FlagshipView, &[f64; 5]) -> i32,
) -> i32 {
    with_view_i32_dyn(handle, &mut |v| f(v, args))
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
pub(crate) fn with_view_ptr_u32(
    handle: u32,
    a: u32,
    f: fn(&mut FlagshipView, u32) -> *const (),
) -> *const () {
    let mut out = core::ptr::null();
    let _ = with_view_i32_dyn(handle, &mut |v| {
        out = f(v, a);
        OK
    });
    out
}
