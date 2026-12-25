//! Camera motion, absolute tour pose placement, cloth/exposure stepping,
//! and quality-ladder governor reporting for [`FlagshipView`].

use simbiguity_math::Vec3;
use simbiguity_physics::CharacterInput;

use super::{FlagshipView, QualityState};

impl FlagshipView {
    /// Turns the first-person camera by `(d_yaw, d_pitch)` radians.
    pub fn look_delta(&mut self, d_yaw: f64, d_pitch: f64) {
        if d_yaw.abs() > 1e-6 || d_pitch.abs() > 1e-6 {
            self.still_mode = false;
            self.pose_driven_moving = false;
        }
        self.camera.yaw += d_yaw;
        let lim = 80_f64.to_radians();
        self.camera.pitch = simbiguity_math::clamp_f64(self.camera.pitch + d_pitch, -lim, lim);
    }

    /// Places the character controller and camera at an absolute `eye` position
    /// looking along `(yaw, pitch)` radians. Marks the camera moving for the
    /// quality governor whenever the pose changes by more than `1e-6` since the
    /// previous call, and keeps it moving across `step(0, 0, dt)` ticks until
    /// called again with an unchanged pose.
    #[inline(never)]
    pub fn set_pose(&mut self, eye: Vec3, yaw: f64, pitch: f64) {
        let lim = 80_f64.to_radians();
        let clamped_pitch = simbiguity_math::clamp_f64(pitch, -lim, lim);
        let d = eye - self.camera.position;
        let moved = (d.x * d.x + d.y * d.y + d.z * d.z) > 1e-12
            || (yaw - self.camera.yaw).abs() > 1e-6
            || (clamped_pitch - self.camera.pitch).abs() > 1e-6;
        self.player.position = Vec3::new(eye.x, eye.y - self.player.settings.eye_height, eye.z);
        self.player.velocity = Vec3::ZERO;
        self.camera.position = eye;
        self.camera.yaw = yaw;
        self.camera.pitch = clamped_pitch;
        self.still_mode = !moved;
        self.pose_driven_moving = moved;
        self.refresh_readouts();
    }

    /// Reports whether the quality governor currently treats the camera as moving.
    pub fn is_camera_moving(&self) -> bool {
        !self.still_mode
    }

    /// Steps walking movement, cloth curtain simulation, and eye auto-exposure
    /// by `dt` seconds.
    pub fn step(&mut self, forward: f64, strafe: f64, dt: f64) {
        let clamped_dt = simbiguity_math::clamp_f64(dt, 0.0, 0.05);
        if clamped_dt > 0.0 {
            let moving_input = forward.abs() > 1e-6 || strafe.abs() > 1e-6;
            if moving_input {
                self.pose_driven_moving = false;
            }
            self.still_mode = !moving_input && !self.pose_driven_moving;
            if moving_input || !self.pose_driven_moving {
                let input = CharacterInput::from_yaw(forward, strafe, self.camera.yaw);
                let _ = self.player.step(&input, &self.room.colliders, clamped_dt);
                self.camera.position = self.player.eye();
            }
            self.room.step_cloth(clamped_dt);
            if self.room.cloth.is_some() {
                self.bump_scene_revision();
            }
            if self.room.refl_dirty_faces > 0 {
                self.room.step_reflection_probe();
            }
            self.look
                .step_exposure(&mut self.room.scene, self.camera.position, clamped_dt);
        }
        self.refresh_readouts();
    }

    /// Advances eye auto-exposure by `dt` seconds (without moving the walker or
    /// cloth) and returns the adapted EV₁₀₀.
    pub fn step_exposure(&mut self, dt: f64) -> f64 {
        let ev = if dt.is_finite() && dt > 0.0 {
            self.look
                .step_exposure(&mut self.room.scene, self.camera.position, dt)
        } else {
            self.room.scene.ev100
        };
        self.refresh_readouts();
        ev
    }

    /// Current eye adaptation luminance, cd/m².
    pub fn adaptation_luminance(&self) -> f64 {
        self.look.adaptation_luminance()
    }

    /// Current active camera EV₁₀₀.
    pub fn ev100(&self) -> f64 {
        self.room.scene.ev100
    }

    /// Snapshot of the current adaptive quality-ladder state.
    pub fn quality_state(&self) -> QualityState {
        self.quality.state(&self.look.governor)
    }

    /// Feeds measured frame cost (milliseconds) and explicit camera motion state
    /// into the ordered quality-ladder governor, updating scene render scale and
    /// shadow-cascade resolution.
    pub fn report_frame_with_motion(&mut self, frame_ms: f64, camera_moving: bool) -> QualityState {
        let state = self
            .quality
            .step(&mut self.look.governor, frame_ms, camera_moving);
        self.room.scene.render_scale = state.render_scale;
        self.room.scene.shadow_cascade_size = state.shadow_resolution;
        self.refresh_readouts();
        state
    }

    /// Feeds measured frame cost (milliseconds) into the ordered quality-ladder
    /// governor, using the latest `step`/`look_delta` motion state.
    pub fn report_frame_ms(&mut self, frame_ms: f64) {
        let moving = !self.still_mode;
        let _ = self.report_frame_with_motion(frame_ms, moving);
    }

    /// Overrides the internal dynamic render scale (`0.5..=1.0`) for temporal
    /// upscaling while keeping the output canvas at native resolution.
    pub fn set_render_scale(&mut self, scale: f64) {
        if scale.is_finite() {
            self.look.governor.set_scale(scale);
            self.room.scene.render_scale = self.look.governor.scale();
            self.quality.sync_render_scale(
                self.room.scene.render_scale,
                self.look.governor.config.max_scale,
            );
        }
        self.refresh_readouts();
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_math::Vec3;

    use crate::flagship::{
        render_flagship_free, render_flagship_new_baked, render_flagship_set_pose, FlagshipView,
    };
    use crate::flagship_scene::{FlagshipPreset, FlagshipViewMode, DEFAULT_SEED};
    use crate::status::{ERR_PARAM, OK};

    /// Governor sees camera moving while `set_pose` changes pose, stays moving
    /// across `step(0, 0, dt)`, and returns to still after an unchanged `set_pose`.
    #[test]
    fn flagship_set_pose_marks_camera_moving() {
        let mut view =
            FlagshipView::new_for_bake(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        let p0 = Vec3::new(-1.0, 1.65, 1.2);
        view.set_pose(p0, -0.5, -0.1);
        assert!(view.is_camera_moving());
        assert!((view.player.eye() - p0).length() < 1e-12);

        // Zero-input step must not clear moving state while tour poses drive the camera.
        view.step(0.0, 0.0, 1.0 / 60.0);
        assert!(view.is_camera_moving());
        assert!((view.camera.position - p0).length() < 1e-12);

        // Next distinct pose keeps camera moving.
        let p1 = Vec3::new(-0.8, 1.65, 1.0);
        view.set_pose(p1, -0.4, -0.08);
        assert!(view.is_camera_moving());

        // Calling with an unchanged pose marks the camera still (e.g. during a tour stop hold).
        view.set_pose(p1, -0.4, -0.08);
        assert!(!view.is_camera_moving());
    }

    /// `render_flagship_set_pose` rejects NaN and infinite coordinates with `ERR_PARAM` (-1).
    #[test]
    fn flagship_set_pose_rejects_non_finite() {
        let h = render_flagship_new_baked(0, 0, 101);
        assert_ne!(h, 0);
        assert_eq!(
            render_flagship_set_pose(h, f64::NAN, 1.65, 1.0, 0.0, 0.0),
            ERR_PARAM
        );
        assert_eq!(
            render_flagship_set_pose(h, 0.0, f64::INFINITY, 1.0, 0.0, 0.0),
            ERR_PARAM
        );
        assert_eq!(
            render_flagship_set_pose(h, 0.0, 1.65, f64::NEG_INFINITY, 0.0, 0.0),
            ERR_PARAM
        );
        assert_eq!(
            render_flagship_set_pose(h, 0.0, 1.65, 1.0, f64::NAN, 0.0),
            ERR_PARAM
        );
        assert_eq!(
            render_flagship_set_pose(h, 0.0, 1.65, 1.0, 0.0, f64::INFINITY),
            ERR_PARAM
        );
        assert_eq!(render_flagship_set_pose(h, -1.0, 1.65, 1.2, -0.5, -0.1), OK);
        assert_eq!(render_flagship_free(h), OK);
    }
}
