//! Non-generic handle-dispatch shims for [`super::FlagshipView`] keeping
//! `extern "C"` exports small in WASM codegen.

use crate::status::ERR_HANDLE;

use super::{with_view_dyn, FlagshipView};

#[inline(never)]
pub(crate) fn with_view_i32_0(handle: u32, f: fn(&mut FlagshipView) -> i32) -> i32 {
    let mut out = ERR_HANDLE;
    with_view_dyn(handle, &mut |v| out = f(v));
    out
}

#[inline(never)]
pub(crate) fn with_view_i32_u32(handle: u32, a: u32, f: fn(&mut FlagshipView, u32) -> i32) -> i32 {
    let mut out = ERR_HANDLE;
    with_view_dyn(handle, &mut |v| out = f(v, a));
    out
}

#[inline(never)]
pub(crate) fn with_view_i32_u32_2(
    handle: u32,
    a: u32,
    b: u32,
    f: fn(&mut FlagshipView, u32, u32) -> i32,
) -> i32 {
    let mut out = ERR_HANDLE;
    with_view_dyn(handle, &mut |v| out = f(v, a, b));
    out
}

#[inline(never)]
pub(crate) fn with_view_i32_f64(handle: u32, a: f64, f: fn(&mut FlagshipView, f64) -> i32) -> i32 {
    let mut out = ERR_HANDLE;
    with_view_dyn(handle, &mut |v| out = f(v, a));
    out
}

#[inline(never)]
pub(crate) fn with_view_f64_0(handle: u32, f: fn(&mut FlagshipView) -> f64) -> f64 {
    let mut out = -1.0;
    with_view_dyn(handle, &mut |v| out = f(v));
    out
}

#[inline(never)]
pub(crate) fn with_view_ptr_0(handle: u32, f: fn(&mut FlagshipView) -> *const ()) -> *const () {
    let mut out = core::ptr::null();
    with_view_dyn(handle, &mut |v| out = f(v));
    out
}

#[inline(never)]
pub(crate) fn with_view_ptr_u32(
    handle: u32,
    a: u32,
    f: fn(&mut FlagshipView, u32) -> *const (),
) -> *const () {
    let mut out = core::ptr::null();
    with_view_dyn(handle, &mut |v| out = f(v, a));
    out
}
