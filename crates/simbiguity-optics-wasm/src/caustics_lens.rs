//! Physical-camera lens override (`lens=<focal35mm>,<ev100>`) for the 3D
//! caustics scene so renders match a real photograph's field of view and fixed
//! exposure value.

use simbiguity_render::camera::FULL_FRAME_SENSOR_MM;
use simbiguity_render::{ExposureMode, OrbitCamera, PhysicalCamera, Scene};

/// Optional 35 mm-equivalent focal length and fixed `EV₁₀₀` override applied
/// to [`crate::caustics_scene::CausticsScene`].
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct CausticsLens {
    focal_35mm: Option<f64>,
    ev100: Option<f64>,
}

impl CausticsLens {
    /// Records a validated `(focal_35mm, ev100)` override and updates `camera`
    /// and `scene` immediately so auto-exposure is switched off.
    pub(crate) fn set(
        &mut self,
        focal_35mm: f64,
        ev100: f64,
        camera: &mut OrbitCamera,
        scene: &mut Scene,
    ) {
        if !focal_35mm.is_finite() || focal_35mm <= 0.0 || !ev100.is_finite() {
            return;
        }
        let phys = physical_camera_for_focal(focal_35mm);
        self.focal_35mm = Some(focal_35mm);
        self.ev100 = Some(ev100);
        camera.fov_y = phys.fov_y(16.0 / 9.0);
        scene.ev100 = ev100;
        scene.post.camera.lens.focal_length_mm = focal_35mm;
        scene.post.camera.lens.sensor_mm = FULL_FRAME_SENSOR_MM;
        scene.post.camera.lens.exposure_mode = ExposureMode::Manual;
    }

    /// Re-applies the fixed manual `EV₁₀₀` after lighting updates.
    pub(crate) fn apply_exposure(&self, scene: &mut Scene) {
        if let Some(ev) = self.ev100 {
            scene.ev100 = ev;
            scene.post.camera.lens.exposure_mode = ExposureMode::Manual;
        }
    }

    /// Returns a copy of `base` with `fov_y` matched to the target viewport
    /// aspect ratio when a physical focal length is active.
    pub(crate) fn effective_camera(
        &self,
        mut base: OrbitCamera,
        width: u32,
        height: u32,
    ) -> OrbitCamera {
        if let Some(focal) = self.focal_35mm {
            let aspect = f64::from(width.max(1)) / f64::from(height.max(1));
            base.fov_y = physical_camera_for_focal(focal).fov_y(aspect);
        }
        base
    }
}

/// Builds a manual [`PhysicalCamera`] for a 35 mm-equivalent focal length on
/// a 36 mm full-frame sensor.
pub(crate) fn physical_camera_for_focal(focal_35mm: f64) -> PhysicalCamera {
    PhysicalCamera {
        focal_length_mm: focal_35mm,
        sensor_mm: FULL_FRAME_SENSOR_MM,
        exposure_mode: ExposureMode::Manual,
        ..PhysicalCamera::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::caustics_scene::CausticsScene;

    /// A 26 mm-equivalent phone lens on a 36 mm full-frame sensor yields a
    /// horizontal field of view of `2·atan(18/26) = 69.39° ± 0.05°` and locks
    /// `CausticsScene` to manual exposure at the requested `EV₁₀₀`.
    #[test]
    fn lens_26mm_gives_69_4_degrees() {
        let phys = physical_camera_for_focal(26.0);
        let fov_x_deg = phys.fov_x().to_degrees();
        assert!(
            (fov_x_deg - 69.39).abs() <= 0.05,
            "expected 69.39° ± 0.05°, got {fov_x_deg:.4}°"
        );

        let mut scene = CausticsScene::new(16, 16, 1.0);
        scene.set_lens(26.0, 14.0);
        let cam_fov_y = scene.camera().fov_y;
        let aspect = 16.0 / 9.0;
        let recovered_fov_x_deg = (2.0 * ((cam_fov_y * 0.5).tan() * aspect).atan()).to_degrees();
        assert!(
            (recovered_fov_x_deg - 69.39).abs() <= 0.05,
            "expected scene fov_x 69.39° ± 0.05°, got {recovered_fov_x_deg:.4}°"
        );
        assert_eq!(scene.scene().ev100, 14.0);
        assert_eq!(
            scene.scene().post.camera.lens.exposure_mode,
            ExposureMode::Manual
        );
    }
}
