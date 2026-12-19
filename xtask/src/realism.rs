//! Measurable realism for every 3D demo: FLIP perceptual error against the
//! native reference path tracer (Andersson et al. 2020) plus fast plausibility
//! checks computed directly from the scene, encoded draw commands and G-buffer.

pub use crate::realism_demos::{
    check_cmd, evaluate_for_report_with_gpu, reference_cmd, run_cmd, GpuCaptureOptions,
};
pub use crate::realism_ground_truth::ground_truth_cmd;
pub use crate::realism_twinkle::{
    moonlit_twinkle_payload_json, parse_moonlit_twinkle_args, twinkle_cmd, MOONLIT_TWINKLE_FRAMES,
    MOONLIT_TWINKLE_HEIGHT, MOONLIT_TWINKLE_WIDTH,
};
pub use simbiguity_reference::{flip, DEFAULT_HEIGHT, DEFAULT_SAMPLES, DEFAULT_WIDTH};
#[cfg(test)]
pub use simbiguity_reference::{
    flip_with_ppd, srgb_to_linear, REFERENCE_HEIGHT, REFERENCE_SAMPLES, REFERENCE_WIDTH,
};
