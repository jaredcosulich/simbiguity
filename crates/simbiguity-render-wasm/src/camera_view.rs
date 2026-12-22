//! The camera demo's view model: [`Dials`], [`CameraView`], and its lens,
//! auto-exposure metering, autofocus, and frame-encoding methods.

use simbiguity_math::Vec3;
use simbiguity_render::tonemap::{ev100, exposure};
use simbiguity_render::{
    encode_frame, AutoExposure, CommandBuffer, ExposureMode, FrameBuf, GradingPreset, OrbitCamera,
    PhysicalCamera, Ray, Scene,
};

use crate::camera_scene::{
    bulb_nits, camera_scene_with_rig, pose_fan, CameraRig, BULB_LUMENS, BULB_RADIUS, FAN_OMEGA,
    NIGHT_NITS, PLASTER, SKY_NITS,
};

/// Values `render_camera_readouts` reports, in order.
pub const CAM_READOUT_COUNT: usize = 7;

/// The camera's three dials.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dials {
    /// f-number `N`: f/2 is wide open, f/16 a pinhole by comparison.
    pub aperture: f64,
    /// Shutter time, seconds.
    pub shutter: f64,
    /// Sensor sensitivity, ISO.
    pub iso: f64,
}

impl Dials {
    /// The exposure value these dials make, EV₁₀₀.
    pub fn ev100(&self) -> f64 {
        ev100(self.aperture, self.shutter, self.iso)
    }
}

/// One camera-demo scene and its frame buffers.
#[derive(Debug, Clone)]
pub struct CameraView {
    /// The scene.
    pub scene: Scene,
    /// Moving fan node handles.
    pub rig: CameraRig,
    /// Where the camera stands.
    pub camera: OrbitCamera,
    /// Its dials.
    pub dials: Dials,
    /// Whether daylight comes in through the window.
    pub daylight: bool,
    /// Whether autofocus tracks the crosshair depth.
    pub autofocus: bool,
    /// Auto-exposure meter driving shutter and ISO in aperture-priority mode.
    pub auto_exposure: AutoExposure,
    /// Current spinning fan rotor angle, radians.
    pub fan_angle: f64,
    buf: FrameBuf,
    pub(crate) out: CommandBuffer,
}

impl CameraView {
    /// The room with the camera's dials set to `dials`, daylight in the
    /// window or not, and the bloom on or off.
    #[inline(never)]
    pub fn new(dials: Dials, daylight: bool, bloom: bool) -> CameraView {
        let lens = PhysicalCamera {
            focal_length_mm: 35.0,
            sensor_mm: 36.0,
            f_number: dials.aperture,
            shutter_s: dials.shutter,
            iso: dials.iso,
            focus_m: 3.1,
            ..PhysicalCamera::default()
        };
        let fan_angle = 0.35;
        let (scene, rig) = camera_scene_with_rig(
            dials.ev100(),
            daylight,
            bloom,
            lens,
            GradingPreset::Neutral,
            fan_angle,
        );
        CameraView {
            scene,
            rig,
            camera: OrbitCamera {
                target: Vec3::new(-0.7, 1.0, -0.8),
                yaw: 38f64.to_radians(),
                pitch: 8f64.to_radians(),
                distance: 3.6,
                fov_y: lens.fov_y(16.0 / 10.0),
                min_distance: 1.5,
                max_distance: 6.0,
                min_pitch: -0.3,
                max_pitch: 1.2,
                ..OrbitCamera::default()
            },
            dials,
            daylight,
            autofocus: false,
            auto_exposure: AutoExposure::from_ev100(dials.ev100()),
            fan_angle,
            buf: FrameBuf::with_shadow_cache(),
            out: CommandBuffer::new(),
        }
    }

    #[inline(never)]
    fn meter_exposure(&mut self, dt: f64) {
        let ev = self
            .auto_exposure
            .step_scene(&self.scene, self.camera.eye(), dt);
        self.scene.ev100 = ev;
        self.scene.post.camera.lens.meter(ev);
    }

    #[inline(never)]
    fn apply_exposure_mode(&mut self) {
        match self.scene.post.camera.lens.exposure_mode {
            ExposureMode::Manual => {
                self.scene.ev100 = self.dials.ev100();
                let lens = &mut self.scene.post.camera.lens;
                lens.f_number = self.dials.aperture;
                lens.shutter_s = self.dials.shutter;
                lens.iso = self.dials.iso;
            }
            ExposureMode::AperturePriority => self.meter_exposure(120.0),
        }
    }

    /// Switches between [`ExposureMode::Manual`] and [`ExposureMode::AperturePriority`].
    /// In aperture-priority mode, settles the exposure meter onto the scene immediately.
    #[inline(never)]
    pub fn set_mode(&mut self, mode: ExposureMode) {
        self.scene.post.camera.lens.exposure_mode = mode;
        self.apply_exposure_mode();
    }

    /// Sets the aperture diaphragm blade count (`0` = glare off, `5..=9` = starburst + ghosts).
    #[inline(never)]
    pub fn set_blades(&mut self, blades: u8) {
        let cam = &mut self.scene.post.camera;
        cam.lens.blades = blades;
        cam.lens.blade_roundness = match blades {
            0 => 0.6,
            1..=6 => 0.0,
            7..=8 => 0.25,
            _ => 0.65,
        };
        let glare_on = self.scene.post.bloom > 0.0 && blades > 0;
        cam.glare_share = if !glare_on {
            0.0
        } else if blades >= 9 {
            0.20
        } else {
            0.50
        };
    }

    /// Returns the active `[shutter_s, iso]` chosen by the lens (metered in
    /// aperture-priority mode, or the manual dials in manual mode).
    pub fn metered(&self) -> [f64; 2] {
        let lens = &self.scene.post.camera.lens;
        [lens.shutter_s, lens.iso]
    }

    /// Updates physical lens parameters (aperture, shutter, ISO, focus
    /// distance, autofocus and 3D colour-grading LUT preset) in place without
    /// rebuilding meshes.
    #[inline(never)]
    pub fn set_lens(
        &mut self,
        aperture: f64,
        shutter: f64,
        iso: f64,
        focus_m: f64,
        autofocus: bool,
        grading: GradingPreset,
    ) {
        self.dials = Dials {
            aperture,
            shutter,
            iso,
        };
        self.autofocus = autofocus;
        let cam = &mut self.scene.post.camera;
        cam.lens.f_number = aperture;
        if focus_m.is_finite() && focus_m > 0.1 {
            cam.lens.focus_m = focus_m;
        }
        cam.grading = grading;
        self.apply_exposure_mode();
        if autofocus {
            self.pull_autofocus(0.0);
        }
    }

    /// Advances the spinning fan and deterministic frame index by `dt` seconds
    /// (and pulls autofocus / auto-exposure metering when enabled).
    #[inline(never)]
    pub fn step(&mut self, dt: f64) {
        if dt.is_finite() && dt > 0.0 {
            self.fan_angle = (self.fan_angle + FAN_OMEGA * dt) % core::f64::consts::TAU;
            pose_fan(&mut self.scene, &self.rig, self.fan_angle);
            self.scene.post.camera.frame_index = self.scene.post.camera.frame_index.wrapping_add(1);
            if self.scene.post.camera.lens.exposure_mode == ExposureMode::AperturePriority {
                self.meter_exposure(dt);
            }
            if self.autofocus {
                self.pull_autofocus(dt);
            }
        }
    }

    /// Casts a crosshair ray from the camera centre and pulls `focus_m` toward
    /// the hit surface (`dt == 0.0` snaps immediately).
    pub fn pull_autofocus(&mut self, dt: f64) -> f64 {
        let eye = self.camera.eye();
        let Some(dir) = (self.camera.target - eye).normalize() else {
            return self.scene.post.camera.lens.focus_m;
        };
        let ray = Ray { origin: eye, dir };
        if let Some(dist) = self.scene.raycast_distance(&ray) {
            self.scene.post.camera.lens.autofocus_step(dist, dt, 6.0)
        } else {
            self.scene.post.camera.lens.focus_m
        }
    }

    /// Current focus plane distance in metres.
    pub fn focus_m(&self) -> f64 {
        self.scene.post.camera.lens.focus_m
    }

    /// Encodes one frame; returns its words.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        encode_frame(
            &self.scene,
            &self.camera,
            width,
            height,
            &mut self.buf,
            &mut self.out,
        );
        self.out.words()
    }

    /// The numbers the page shows: `[EV₁₀₀, the exposure multiplier, the
    /// bulb's luminance, what it exposes to, the window's luminance, what
    /// it exposes to, what the plaster wall under the bulb exposes to]`.
    /// An exposed value of 1 is "white" before the tone curve; far above 1
    /// is blown out, far below 0.01 is lost in black.
    pub fn readouts(&self) -> [f64; CAM_READOUT_COUNT] {
        let ev = self.scene.ev100;
        let k = exposure(ev);
        let bulb = bulb_nits(BULB_LUMENS, BULB_RADIUS);
        let window = if self.daylight { SKY_NITS } else { NIGHT_NITS };
        [
            ev,
            k,
            bulb,
            bulb * k,
            window,
            window * k,
            self.plaster_nits() * k,
        ]
    }

    /// The luminance of the plaster back wall at the cabinet's height
    /// straight behind the bulb: reflectance × illuminance / π (a matte
    /// surface), counting the bulb and the room's bounced light.
    fn plaster_nits(&self) -> f64 {
        let at = Vec3::new(0.3, 1.0, -1.96);
        let lux: f64 = self
            .scene
            .lights
            .iter()
            .map(|l| simbiguity_render::brdf::illuminance(l, at, Vec3::Z))
            .sum::<f64>()
            + self.scene.ambient_lux;
        let rho = f64::from(PLASTER[1]);
        rho * lux / core::f64::consts::PI
    }
}
