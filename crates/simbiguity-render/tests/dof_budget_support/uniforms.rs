//! Physical-camera uniform verification helpers for decoded 1080p DOF and
//! motion-blur command buffers.

use simbiguity_render::pipeline::VELOCITY_TILE_SIZE;
use simbiguity_render::taa::DEFAULT_SHARPEN_NATIVE;
use simbiguity_render::tonemap::{grain_strength, optical_vignette_k};
use simbiguity_render::{CameraPost, Command, GradingPreset, Uniform};

use super::{HEIGHT, WIDTH};

/// Verifies `cmds` sets `uniform` to a `vec4` within `tol` of `expected`.
fn assert_vec4_uniform(cmds: &[Command], uniform: Uniform, expected: [f32; 4], tol: f32) {
    let matched = cmds.iter().any(|c| match *c {
        Command::SetUniformVec4(u, v) if u == uniform => {
            v.iter().zip(expected).all(|(a, b)| (*a - b).abs() < tol)
        }
        _ => false,
    });
    assert!(matched, "missing {uniform:?} matching {expected:?}");
}

/// Computes the expected `Uniform::CameraLens` payload for `cam` at 1080p.
fn expected_camera_lens_vec(cam: &CameraPost) -> [f32; 4] {
    let aspect = f64::from(WIDTH) / f64::from(HEIGHT);
    let f = cam.lens.focal_length_mm.max(1e-6);
    [
        (cam.lens.sensor_mm / f) as f32,
        ((cam.lens.sensor_mm / aspect) / f) as f32,
        optical_vignette_k(cam.lens.f_number) as f32,
        cam.chromatic_aberration,
    ]
}

/// Computes the expected `Uniform::CameraGrade` payload for `cam` under native
/// 1080p TAA (which populates lane `w` with `DEFAULT_SHARPEN_NATIVE`).
fn expected_camera_grade_vec(cam: &CameraPost) -> [f32; 4] {
    [
        if cam.grading != GradingPreset::Neutral {
            1.0
        } else {
            0.0
        },
        grain_strength(cam.lens.iso) as f32,
        cam.frame_index as f32,
        DEFAULT_SHARPEN_NATIVE,
    ]
}

/// Verifies `Uniform::CameraDof` carries the thin-lens CoC scale and focus distance.
fn assert_camera_dof_uniform(cmds: &[Command], cam: &CameraPost) {
    let expected_coc = cam.lens.coc_scale_px(f64::from(WIDTH)) as f32;
    let expected_focus = cam.lens.focus_m as f32;
    let has_dof = cmds.iter().any(|c| match *c {
        Command::SetUniformVec4(Uniform::CameraDof, v) => {
            (v[0] - expected_coc).abs() < 1e-3 && (v[1] - expected_focus).abs() < 1e-4
        }
        _ => false,
    });
    assert!(
        has_dof,
        "missing Uniform::CameraDof matching coc={expected_coc}, focus={expected_focus}"
    );
}

/// Verifies `Uniform::CameraMotion` carries shutter scale, positive max blur,
/// frame index, and velocity tile size.
fn assert_camera_motion_uniform(cmds: &[Command], cam: &CameraPost) {
    let expected_shutter = (cam.lens.shutter_s / cam.frame_dt_s) as f32;
    let has_motion = cmds.iter().any(|c| match *c {
        Command::SetUniformVec4(Uniform::CameraMotion, v) => {
            (v[0] - expected_shutter).abs() < 1e-4
                && v[1] > 0.0
                && (v[2] - cam.frame_index as f32).abs() < 1e-4
                && (v[3] - VELOCITY_TILE_SIZE as f32).abs() < 1e-4
        }
        _ => false,
    });
    assert!(
        has_motion,
        "missing Uniform::CameraMotion matching shutter_scale={expected_shutter}, frame={}",
        cam.frame_index
    );
}

/// Verifies `Uniform::CameraDof`, `Uniform::CameraMotion`, `Uniform::CameraLens`,
/// and `Uniform::CameraGrade` match the active [`CameraPost`] parameters.
pub(super) fn assert_camera_uniforms(cmds: &[Command], cam: &CameraPost) {
    assert_camera_dof_uniform(cmds, cam);
    assert_camera_motion_uniform(cmds, cam);
    assert_vec4_uniform(
        cmds,
        Uniform::CameraLens,
        expected_camera_lens_vec(cam),
        1e-5,
    );
    assert_vec4_uniform(
        cmds,
        Uniform::CameraGrade,
        expected_camera_grade_vec(cam),
        1e-5,
    );
}
