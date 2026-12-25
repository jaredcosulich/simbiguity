//! Physical camera lens and sensor model: focal length, sensor width, aperture,
//! shutter time, ISO sensitivity, and focus plane distance.

use simbiguity_math::float;

/// Minimum focus distance in front of the lens (metres) used by autofocus
/// clamping so the subject never reaches the focal plane `S₁ = f`.
pub const MIN_FOCUS_M: f64 = 0.25;

/// Default full-frame 35 mm sensor width (millimetres).
pub const FULL_FRAME_SENSOR_MM: f64 = 36.0;

/// Base sensor ISO sensitivity used by [`PhysicalCamera::meter`] before raising
/// ISO past the handheld shutter limit.
pub const BASE_ISO: f64 = 100.0;

/// Maximum sensor ISO sensitivity [`PhysicalCamera::meter`] will select before
/// lengthening shutter time past [`PhysicalCamera::handheld_limit_s`].
pub const MAX_ISO: f64 = 25_600.0;

/// How the camera's exposure dials track the scene's metered EV₁₀₀.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExposureMode {
    /// Photographer sets aperture, shutter and ISO explicitly; auto-exposure
    /// does not overwrite the lens dials.
    #[default]
    Manual = 0,
    /// Keeps [`PhysicalCamera::f_number`] fixed and solves shutter time first
    /// (at ISO 100 up to [`PhysicalCamera::handheld_limit_s`]), then ISO up to
    /// [`MAX_ISO`], then longer shutter times.
    AperturePriority = 1,
}

impl ExposureMode {
    /// Converts a numeric FFI code (`0` = manual, `1` = aperture priority) into
    /// an [`ExposureMode`], defaulting to [`ExposureMode::Manual`].
    pub fn from_u32(v: u32) -> ExposureMode {
        match v {
            1 => ExposureMode::AperturePriority,
            _ => ExposureMode::Manual,
        }
    }
}

/// A physical camera lens and sensor: focal length, sensor width, aperture,
/// shutter time, ISO sensitivity, focus distance, exposure mode and aperture
/// diaphragm blades.
///
/// The three exposure dials (`f_number`, `shutter_s`, `iso`) drive both
/// brightness ([`Self::ev100`]) and the optical/sensor behaviour of real
/// footage: aperture sets depth of field ([`Self::circle_of_confusion`]),
/// diffraction starburst length ([`Self::airy_diameter_um`]) and optical
/// vignetting, shutter time sets motion blur length ([`Self::blur_length`]),
/// and ISO sets film/sensor grain strength.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicalCamera {
    /// Lens focal length, millimetres (default `50.0` mm).
    pub focal_length_mm: f64,
    /// Horizontal sensor width, millimetres (default `36.0` mm, full frame).
    pub sensor_mm: f64,
    /// Aperture f-number `N = f / A` (default `8.0`).
    pub f_number: f64,
    /// Shutter exposure time, seconds (default `1.0 / 60.0` s).
    pub shutter_s: f64,
    /// Sensor sensitivity, ISO (default `100.0`).
    pub iso: f64,
    /// Focus plane distance in front of the lens, metres (default `4.0` m).
    pub focus_m: f64,
    /// Exposure metering mode (default [`ExposureMode::Manual`]).
    pub exposure_mode: ExposureMode,
    /// Number of aperture diaphragm blades (`0` = lens glare off, default `9`).
    pub blades: u8,
    /// Blade curvature from straight (`0.0`, crisp starburst spikes) to
    /// circular (`1.0`, plain Airy halo; default `0.6`).
    pub blade_roundness: f64,
}

impl Default for PhysicalCamera {
    #[inline(never)]
    fn default() -> PhysicalCamera {
        PhysicalCamera {
            focal_length_mm: 50.0,
            sensor_mm: FULL_FRAME_SENSOR_MM,
            f_number: 8.0,
            shutter_s: 1.0 / 60.0,
            iso: BASE_ISO,
            focus_m: 4.0,
            exposure_mode: ExposureMode::Manual,
            blades: 9,
            blade_roundness: 0.6,
        }
    }
}

impl PhysicalCamera {
    /// Longest handheld shutter time (seconds) before [`Self::meter`] begins
    /// raising ISO: `max(1/30 s, 1/focal_length_mm)`.
    pub fn handheld_limit_s(&self) -> f64 {
        let f = if self.focal_length_mm.is_finite() && self.focal_length_mm > 0.0 {
            self.focal_length_mm
        } else {
            50.0
        };
        (1.0 / 30.0_f64).max(1.0 / f)
    }

    /// Solves shutter time and ISO in aperture-priority order for `ev100`
    /// while keeping [`Self::f_number`] fixed.
    ///
    /// 1. At [`BASE_ISO`] (`100`), computes `t = N² / 2^EV`.
    /// 2. If `t` stays within [`Self::handheld_limit_s`], keeps ISO 100 and
    ///    uses `t`.
    /// 3. Otherwise holds `t` at [`Self::handheld_limit_s`] and raises ISO up
    ///    to [`MAX_ISO`] (`25 600`).
    /// 4. If ISO reaches [`MAX_ISO`], holds ISO there and lengthens `t`.
    ///
    /// In all cases `|self.ev100() − ev100| ≤ 1e-9` for finite `ev100`.
    #[inline(never)]
    pub fn meter(&mut self, ev100: f64) {
        if !ev100.is_finite() || !self.f_number.is_finite() || self.f_number <= 0.0 {
            return;
        }
        let n2 = self.f_number * self.f_number;
        let inv_two_ev = 1.2 * crate::tonemap::exposure(ev100);
        if !inv_two_ev.is_finite() || inv_two_ev <= 0.0 {
            return;
        }
        let t_base = n2 * inv_two_ev;
        let t_limit = self.handheld_limit_s();
        if t_base <= t_limit {
            self.iso = BASE_ISO;
            self.shutter_s = t_base;
        } else {
            let iso_needed = BASE_ISO * t_base / t_limit;
            if iso_needed <= MAX_ISO {
                self.shutter_s = t_limit;
                self.iso = iso_needed;
            } else {
                self.iso = MAX_ISO;
                self.shutter_s = t_base * (BASE_ISO / MAX_ISO);
            }
        }
    }

    /// Airy disc first-dark-ring diameter on the sensor, micrometres:
    /// `2.44 · λ · N` for wavelength `lambda_nm` (nanometres).
    ///
    /// At f/16 and λ = 550 nm: `2.44 · 0.55 · 16 = 21.472 µm`.
    pub fn airy_diameter_um(&self, lambda_nm: f64) -> f64 {
        if !lambda_nm.is_finite()
            || lambda_nm <= 0.0
            || !self.f_number.is_finite()
            || self.f_number <= 0.0
        {
            return 0.0;
        }
        2.44 * (lambda_nm * 1e-3) * self.f_number
    }

    /// Number of Fraunhofer diffraction starburst spikes produced by the
    /// polygonal aperture: `0` when [`Self::blades`] is `0`, `N` when even
    /// (opposite edges coincide), and `2N` when odd.
    pub fn spike_count(&self) -> u8 {
        if self.blades == 0 {
            0
        } else if self.blades % 2 == 0 {
            self.blades
        } else {
            self.blades.saturating_mul(2)
        }
    }
    /// Horizontal field of view in radians, from `2 · atan((sensor_mm / 2) / focal_length_mm)`.
    pub fn fov_x(&self) -> f64 {
        let f = self.focal_length_mm.max(1e-6);
        let w = self.sensor_mm.max(1e-6);
        2.0 * float::atan((w * 0.5) / f)
    }

    /// Horizontal field of view in degrees.
    pub fn fov_x_deg(&self) -> f64 {
        self.fov_x().to_degrees()
    }

    /// Vertical field of view in radians for a viewport of `aspect = width / height`.
    pub fn fov_y(&self, aspect: f64) -> f64 {
        let f = self.focal_length_mm.max(1e-6);
        let h = self.sensor_mm.max(1e-6) / aspect.max(1e-6);
        2.0 * float::atan((h * 0.5) / f)
    }

    /// Entrance pupil (aperture) diameter `A = f / N`, millimetres.
    pub fn aperture_mm(&self) -> f64 {
        self.focal_length_mm.max(0.0) / self.f_number.max(1e-6)
    }

    /// Exposure value at ISO 100 from aperture, shutter time and ISO.
    pub fn ev100(&self) -> f64 {
        crate::tonemap::ev100(self.f_number, self.shutter_s, self.iso)
    }

    /// The thin-lens circle-of-confusion scale factor `K = A · f / (S₁ − f)`
    /// in millimetres (the blur disc diameter at infinity).
    ///
    /// For any object at distance `depth_m`, the signed circle of confusion on
    /// the sensor is `K · (1 − S₁ / depth_m)`.
    pub fn coc_scale_mm(&self) -> f64 {
        if !self.focal_length_mm.is_finite()
            || !self.f_number.is_finite()
            || !self.focus_m.is_finite()
            || self.focal_length_mm <= 0.0
            || self.f_number <= 0.0
        {
            return 0.0;
        }
        let f_mm = self.focal_length_mm;
        let s1_mm = self.focus_m * 1000.0;
        if s1_mm <= f_mm {
            return 0.0;
        }
        let a_mm = f_mm / self.f_number;
        a_mm * f_mm / (s1_mm - f_mm)
    }

    /// Signed circle of confusion on the sensor, millimetres: negative for
    /// foreground objects closer than [`Self::focus_m`], positive for
    /// background objects farther than [`Self::focus_m`], and `0.0` on the
    /// focus plane.
    ///
    /// Mirrors the thin-lens defocus equation (`c = A · |S₂ − S₁| / S₂ · f / (S₁ − f)`).
    pub fn signed_coc_mm(&self, depth_m: f64) -> f64 {
        if !depth_m.is_finite() || depth_m <= 0.0 {
            return 0.0;
        }
        if depth_m == self.focus_m {
            return 0.0;
        }
        let scale = self.coc_scale_mm();
        if scale == 0.0 {
            return 0.0;
        }
        scale * ((depth_m - self.focus_m) / depth_m)
    }

    /// Unsigned circle-of-confusion diameter on the sensor, millimetres:
    /// `c = A · |S₂ − S₁| / S₂ · f / (S₁ − f)` with `A = f / N`.
    pub fn circle_of_confusion(&self, depth_m: f64) -> f64 {
        float::abs(self.signed_coc_mm(depth_m))
    }

    /// Signed circle-of-confusion diameter in pixels across a viewport of
    /// `viewport_width_px` pixels.
    pub fn coc_pixels(&self, depth_m: f64, viewport_width_px: f64) -> f64 {
        let sensor = self.sensor_mm.max(1e-6);
        (self.signed_coc_mm(depth_m) / sensor) * viewport_width_px.max(0.0)
    }

    /// Signed circle-of-confusion scale factor in pixels at infinity, for the
    /// GPU shader (`coc_px = coc_scale_px * (1 - focus_m / depth_m)`).
    pub fn coc_scale_px(&self, viewport_width_px: f64) -> f64 {
        let sensor = self.sensor_mm.max(1e-6);
        (self.coc_scale_mm() / sensor) * viewport_width_px.max(0.0)
    }

    /// Dimensionless shutter-to-frame-time ratio `shutter_s / frame_dt_s`
    /// scaling per-frame screen velocity into motion-blur streak length
    /// (McGuire et al. 2012).
    pub fn motion_blur_scale(&self, frame_dt_s: f64) -> f64 {
        if !self.shutter_s.is_finite()
            || !frame_dt_s.is_finite()
            || self.shutter_s <= 0.0
            || frame_dt_s <= 0.0
        {
            return 0.0;
        }
        self.shutter_s / frame_dt_s
    }

    /// Motion-blur streak length in pixels for a surface moving
    /// `velocity_px_per_frame` pixels over a `frame_dt_s`-second frame:
    /// `|velocity| · shutter_s / frame_dt_s`.
    pub fn blur_length(&self, velocity_px_per_frame: f64, frame_dt_s: f64) -> f64 {
        if !velocity_px_per_frame.is_finite() {
            return 0.0;
        }
        float::abs(velocity_px_per_frame) * self.motion_blur_scale(frame_dt_s)
    }

    /// Smoothly pulls [`Self::focus_m`] toward `target_m` over `dt_s` seconds
    /// with exponential pull rate `speed_hz` (1/s), clamping above
    /// [`MIN_FOCUS_M`]. Returns the updated focus distance.
    pub fn autofocus_step(&mut self, target_m: f64, dt_s: f64, speed_hz: f64) -> f64 {
        if !target_m.is_finite() || target_m <= 0.0 {
            return self.focus_m;
        }
        let clamped = target_m.clamp(MIN_FOCUS_M, 1000.0);
        if !dt_s.is_finite() || dt_s <= 0.0 || !speed_hz.is_finite() || speed_hz <= 0.0 {
            self.focus_m = clamped;
            return self.focus_m;
        }
        let alpha = 1.0 - float::exp(-speed_hz * dt_s);
        self.focus_m += (clamped - self.focus_m) * alpha;
        self.focus_m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plan acceptance value (`coc_50mm_f2_focus_2m_object_4m`): a 50 mm lens
    /// at f/2 (`A = 25 mm`) focused at 2 m gives a circle of confusion of
    /// `25 · (2/4) · (50/1950) ≈ 0.3205 mm` (within ±1% of 0.321 mm) for an
    /// object at 4 m.
    #[test]
    fn coc_50mm_f2_focus_2m_object_4m() {
        let cam = PhysicalCamera {
            focal_length_mm: 50.0,
            sensor_mm: FULL_FRAME_SENSOR_MM,
            f_number: 2.0,
            focus_m: 2.0,
            ..PhysicalCamera::default()
        };
        assert!((cam.aperture_mm() - 25.0).abs() < 1e-12);
        let coc = cam.circle_of_confusion(4.0);
        assert!(
            (coc - 0.321).abs() <= 0.321 * 0.01,
            "expected ~0.321 mm ±1%, got {coc:.6} mm"
        );
    }

    /// Plan acceptance value (`in_focus_plane_has_zero_coc`): any object on
    /// the focus plane produces an exact zero circle of confusion.
    #[test]
    fn in_focus_plane_has_zero_coc() {
        let cam = PhysicalCamera {
            focal_length_mm: 50.0,
            f_number: 1.4,
            focus_m: 2.5,
            ..PhysicalCamera::default()
        };
        let coc = cam.circle_of_confusion(2.5);
        assert!(coc.abs() <= 1e-12, "expected 0 ± 1e-12, got {coc}");
        assert_eq!(cam.signed_coc_mm(2.5), 0.0);
    }

    /// Plan acceptance value (`fov_from_50mm_full_frame`): a 50 mm lens on a
    /// 36 mm full-frame sensor has horizontal FOV `2·atan(18/50) ≈ 39.60°`
    /// (within ±0.1°).
    #[test]
    fn fov_from_50mm_full_frame() {
        let cam = PhysicalCamera::default();
        let fov = cam.fov_x_deg();
        assert!(
            (fov - 39.6).abs() <= 0.1,
            "expected 39.6° ± 0.1°, got {fov:.4}°"
        );
        assert!(cam.fov_y(16.0 / 9.0) < cam.fov_x());
    }

    /// Plan acceptance value (`blur_length_scales_with_shutter`): doubling
    /// shutter exposure time from 1/60 s to 1/30 s doubles the motion-blur
    /// streak length (ratio 2.0 ± 1%).
    #[test]
    fn blur_length_scales_with_shutter() {
        let fast = PhysicalCamera {
            shutter_s: 1.0 / 60.0,
            ..PhysicalCamera::default()
        };
        let slow = PhysicalCamera {
            shutter_s: 1.0 / 30.0,
            ..PhysicalCamera::default()
        };
        let dt = 1.0 / 60.0;
        let ratio = slow.blur_length(24.0, dt) / fast.blur_length(24.0, dt);
        assert!(
            (ratio - 2.0).abs() <= 0.02,
            "expected ratio 2.0 ± 1%, got {ratio:.6}"
        );
    }

    /// Signed circle of confusion is negative in front of the focus plane,
    /// positive behind it, scales linearly to viewport pixels, and safely
    /// returns zero for non-finite or invalid parameters.
    #[test]
    fn signed_coc_and_pixel_scaling_handle_near_far_and_edge_cases() {
        let cam = PhysicalCamera {
            focal_length_mm: 50.0,
            sensor_mm: 36.0,
            f_number: 2.0,
            focus_m: 2.0,
            ..PhysicalCamera::default()
        };
        assert!(cam.signed_coc_mm(1.0) < 0.0);
        assert!(cam.signed_coc_mm(4.0) > 0.0);
        let px = cam.coc_pixels(4.0, 1920.0);
        let via_scale = cam.coc_scale_px(1920.0) * (1.0 - cam.focus_m / 4.0);
        assert!((px - via_scale).abs() < 1e-9, "{px} vs {via_scale}");
        assert_eq!(cam.signed_coc_mm(0.0), 0.0);
        assert_eq!(cam.signed_coc_mm(-3.0), 0.0);
        assert_eq!(cam.signed_coc_mm(f64::NAN), 0.0);
        let invalid = PhysicalCamera {
            f_number: 0.0,
            ..cam
        };
        assert_eq!(invalid.coc_scale_mm(), 0.0);
        assert_eq!(cam.blur_length(f64::NAN, 1.0 / 60.0), 0.0);
        assert_eq!(cam.motion_blur_scale(0.0), 0.0);
    }

    /// Autofocus pulls smoothly toward the target depth over positive `dt`,
    /// snaps immediately when `dt == 0`, clamps at `MIN_FOCUS_M`, and ignores
    /// non-positive or non-finite targets.
    #[test]
    fn autofocus_step_pulls_snaps_clamps_and_guards() {
        let mut cam = PhysicalCamera {
            focus_m: 4.0,
            ..PhysicalCamera::default()
        };
        let mid = cam.autofocus_step(2.0, 0.1, 6.0);
        assert!(mid > 2.0 && mid < 4.0, "smooth pull: {mid}");
        let snapped = cam.autofocus_step(1.5, 0.0, 6.0);
        assert!((snapped - 1.5).abs() < 1e-12);
        let clamped = cam.autofocus_step(0.05, 0.0, 6.0);
        assert_eq!(clamped, MIN_FOCUS_M);
        let unchanged = cam.autofocus_step(f64::NAN, 0.1, 6.0);
        assert_eq!(unchanged, MIN_FOCUS_M);
    }

    /// Plan acceptance value (`aperture_priority_ev12_f8_gives_1_64s`):
    /// at EV₁₀₀ 12 and f/8 on a 50 mm lens, `t = 8² · 100 / (100 · 2¹²) = 64 / 4096 = 0.015625 s`
    /// at base ISO 100.
    #[test]
    fn aperture_priority_ev12_f8_gives_1_64s() {
        let mut cam = PhysicalCamera {
            focal_length_mm: 50.0,
            f_number: 8.0,
            exposure_mode: ExposureMode::AperturePriority,
            ..PhysicalCamera::default()
        };
        cam.meter(12.0);
        assert!(
            (cam.shutter_s - 0.015_625).abs() <= 1e-12,
            "expected 1/64 s (0.015625), got {}",
            cam.shutter_s
        );
        assert!((cam.iso - BASE_ISO).abs() <= 1e-12, "iso: {}", cam.iso);
        assert!((cam.ev100() - 12.0).abs() <= 1e-9);
    }

    /// Plan acceptance value (`aperture_priority_dark_room_raises_iso`):
    /// at EV₁₀₀ 4 and f/2.8, ISO 100 would require `t = 7.84 / 16 = 0.49 s`,
    /// so the meter holds `t = 1/30 s` and sets `ISO = 100 · 7.84 · 30 / 16 = 1470`.
    #[test]
    fn aperture_priority_dark_room_raises_iso() {
        let mut cam = PhysicalCamera {
            focal_length_mm: 50.0,
            f_number: 2.8,
            exposure_mode: ExposureMode::AperturePriority,
            ..PhysicalCamera::default()
        };
        cam.meter(4.0);
        assert!(
            (cam.shutter_s - 1.0 / 30.0).abs() <= 1e-12,
            "shutter: {}",
            cam.shutter_s
        );
        assert!(
            (cam.iso - 1470.0).abs() <= 0.5,
            "expected ISO 1470 ± 0.5, got {}",
            cam.iso
        );
        assert!((cam.ev100() - 4.0).abs() <= 1e-9);
    }

    /// Plan acceptance value (`six_blades_give_six_spikes`): an even blade count
    /// produces `N` spikes because opposite straight edges diffract along the same axes.
    #[test]
    fn six_blades_give_six_spikes() {
        let cam = PhysicalCamera {
            blades: 6,
            ..PhysicalCamera::default()
        };
        assert_eq!(cam.spike_count(), 6);
    }

    /// Plan acceptance value (`seven_blades_give_fourteen_spikes`): an odd blade
    /// count produces `2N` distinct diffraction spikes.
    #[test]
    fn seven_blades_give_fourteen_spikes() {
        let cam = PhysicalCamera {
            blades: 7,
            ..PhysicalCamera::default()
        };
        assert_eq!(cam.spike_count(), 14);
    }

    /// Plan acceptance value (`airy_diameter_f16_550nm`): at f/16 and λ = 550 nm,
    /// the Airy disc diameter on the sensor is `2.44 · 0.55 · 16 = 21.472 µm` (±0.01 µm).
    #[test]
    fn airy_diameter_f16_550nm() {
        let cam = PhysicalCamera {
            f_number: 16.0,
            ..PhysicalCamera::default()
        };
        let d_um = cam.airy_diameter_um(550.0);
        assert!(
            (d_um - 21.47).abs() <= 0.01,
            "expected 21.47 µm ± 0.01, got {d_um:.6}"
        );
    }

    /// Covers extreme darkness (capping at `MAX_ISO` before lengthening shutter),
    /// wide-angle handheld limit (`1/f > 1/30 s`), `ExposureMode::from_u32`,
    /// zero blades, and invalid/non-finite inputs.
    #[test]
    fn meter_caps_iso_then_lengthens_shutter_and_handles_edge_cases() {
        assert_eq!(ExposureMode::from_u32(0), ExposureMode::Manual);
        assert_eq!(ExposureMode::from_u32(1), ExposureMode::AperturePriority);
        assert_eq!(ExposureMode::from_u32(99), ExposureMode::Manual);

        let mut wide = PhysicalCamera {
            focal_length_mm: 20.0,
            f_number: 4.0,
            ..PhysicalCamera::default()
        };
        assert!((wide.handheld_limit_s() - 0.05).abs() <= 1e-12);
        wide.meter(-6.0);
        assert_eq!(wide.iso, MAX_ISO);
        assert!(wide.shutter_s > wide.handheld_limit_s());
        assert!((wide.ev100() - (-6.0)).abs() <= 1e-9);

        let before = wide;
        wide.meter(f64::NAN);
        assert_eq!(wide, before);

        let zero_blades = PhysicalCamera {
            blades: 0,
            focal_length_mm: 0.0,
            f_number: 0.0,
            ..PhysicalCamera::default()
        };
        assert_eq!(zero_blades.spike_count(), 0);
        assert_eq!(zero_blades.airy_diameter_um(550.0), 0.0);
        assert_eq!(zero_blades.airy_diameter_um(0.0), 0.0);
        assert!((zero_blades.handheld_limit_s() - 1.0 / 30.0).abs() <= 1e-12);
    }
}
