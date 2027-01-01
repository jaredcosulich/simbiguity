//! GPU luminance-reduction pass for [`crate::pipeline::HdrPipeline`].
//!
//! Reduces pre-tonemap exposed linear HDR scene light through a brightness-
//! preserving two-step `Program::BloomDown` pyramid (`64 × 64` → `16 × 16`)
//! into [`LUM_REDUCE_TARGET`] so both WebGL2 and WebGPU feed GPU-rendered
//! pixel luminance back into Rust's [`crate::LuminanceHistogram`].

use crate::commands::{CommandBuffer, Program};
use crate::pipeline::HdrPipeline;

/// Intermediate `64 × 64` HDR luminance-reduction target written before
/// [`LUM_REDUCE_TARGET`] so wide-area downsampling avoids point-sample aliasing.
pub const LUM_MID_TARGET: u32 = 47;

/// Final `16 × 16` HDR luminance-reduction target (`256` exposed linear RGB
/// samples) read back and binned into [`crate::LuminanceHistogram`].
pub const LUM_REDUCE_TARGET: u32 = 48;

/// Resolution (pixels per side) of [`LUM_MID_TARGET`].
pub const LUM_MID_SIZE: u32 = 64;

/// Resolution (pixels per side) of [`LUM_REDUCE_TARGET`].
pub const LUM_REDUCE_SIZE: u32 = 16;

#[inline(never)]
fn emit_lum_stage(out: &mut CommandBuffer, dst: u32, src: u32, dim: u32) {
    HdrPipeline::create_color_target(dst, dim, dim, out);
    HdrPipeline::bind_viewport(dst, dim, dim, out);
    out.push_op3(17, 0, src, 0);
    out.push_op3(17, 1, src, 0);
    HdrPipeline::push_pass_params(dim, dim, [1.0, 0.0], out);
    out.push_op1(18, Program::BloomDown as u32);
}

impl HdrPipeline {
    /// Reduces pre-tonemap linear HDR `light` through a brightness-preserving
    /// two-step `Program::BloomDown` pyramid (`64 × 64` [`LUM_MID_TARGET`] →
    /// `16 × 16` [`LUM_REDUCE_TARGET`]) for [`crate::AutoExposure`].
    pub fn luminance_reduction_pass(&self, light: u32, out: &mut CommandBuffer) {
        out.push_op1(3, Program::BloomDown as u32);
        emit_lum_stage(out, LUM_MID_TARGET, light, LUM_MID_SIZE);
        emit_lum_stage(out, LUM_REDUCE_TARGET, LUM_MID_TARGET, LUM_REDUCE_SIZE);
    }
}
