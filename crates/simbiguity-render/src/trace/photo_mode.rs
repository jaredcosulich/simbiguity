//! Deterministic stillness gate and doubling noise estimator for automatic
//! WebGPU Photo Mode.
//!
//! All state transitions and convergence decisions live in Rust so JavaScript
//! only polls a phase integer (`0` moving, `1` settling, `2` ready) and feeds
//! linear HDR float readbacks into [`doubling_noise_estimate`].

use core::fmt;

use simbiguity_math::{float, Mat4, Vec3};

use crate::scene::Scene;

use super::gpu_pack::{pack_scene_camera_f32, GPU_CAMERA_UNIFORM_FLOATS};

/// Consecutive unchanged frames required before automatic Photo Mode begins
/// path tracing (~200 ms at 60 fps).
pub const PHOTO_SETTLE_FRAMES: u32 = 12;

/// Target relative luminance RMS noise at which automatic Photo Mode stops
/// refining and reports "done" (2 %).
pub const PHOTO_NOISE_TARGET: f64 = 0.02;

/// Hard sample-per-pixel cap for automatic Photo Mode so an idle tab stops
/// using the GPU even on high-variance caustic scenes.
pub const PHOTO_MAX_SPP: u32 = 256;

/// Spatial block edge length (pixels) for local luminance normalization in
/// [`doubling_noise_estimate`].
pub const PHOTO_NOISE_BLOCK: u32 = 4;

/// Luminance floor preventing division by zero in unlit shadow blocks.
pub const PHOTO_LUMA_FLOOR: f64 = 1e-3;

/// Stillness gate state exposed over the WASM C ABI as an `i32`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum PhotoPhase {
    /// Camera or scene changed on this frame; cancel any active photo overlay.
    Moving = 0,
    /// Camera and scene are unchanged, counting up toward [`PHOTO_SETTLE_FRAMES`].
    Settling = 1,
    /// Camera and scene have remained identical for at least [`PHOTO_SETTLE_FRAMES`].
    Ready = 2,
}

impl PhotoPhase {
    /// Integer ABI code (`0` moving, `1` settling, `2` ready).
    pub const fn code(self) -> i32 {
        self as i32
    }
}

/// Errors returned by [`doubling_noise_estimate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhotoModeError {
    /// Image width or height was zero.
    EmptyImage,
    /// Input linear RGB slice lengths did not equal `width * height * 3`.
    BufferLengthMismatch {
        /// Expected float count (`width * height * 3`).
        expected: usize,
        /// Actual length of the `N`-spp buffer.
        half_len: usize,
        /// Actual length of the `2N`-spp buffer.
        full_len: usize,
    },
}

impl fmt::Display for PhotoModeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            PhotoModeError::EmptyImage => f.write_str("photo noise image dimensions must be non-zero"),
            PhotoModeError::BufferLengthMismatch {
                expected,
                half_len,
                full_len,
            } => write!(
                f,
                "photo noise buffer length mismatch: expected {expected} floats, got half={half_len}, full={full_len}"
            ),
        }
    }
}

/// Bit-exact camera and scene-revision stillness gate.
///
/// Compares the raw IEEE-754 bit patterns of the 28-float GPU trace camera
/// (`pack_scene_camera_f32`) plus a monotonic `scene_revision` bumped whenever
/// scene geometry, lighting, presets, doors, or animated props change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhotoStillGate {
    last_camera: [u32; GPU_CAMERA_UNIFORM_FLOATS],
    last_revision: u64,
    still_frames: u32,
    initialized: bool,
}

impl Default for PhotoStillGate {
    fn default() -> Self {
        Self::new()
    }
}

impl PhotoStillGate {
    /// Creates a fresh stillness gate with zero accumulated still frames.
    pub const fn new() -> Self {
        Self {
            last_camera: [0u32; GPU_CAMERA_UNIFORM_FLOATS],
            last_revision: 0,
            still_frames: 0,
            initialized: false,
        }
    }

    /// Resets the gate as if the view were newly created.
    pub fn reset(&mut self) {
        self.still_frames = 0;
        self.initialized = false;
    }

    /// Number of consecutive unchanged frames currently accumulated.
    pub const fn still_frames(&self) -> u32 {
        self.still_frames
    }

    /// Current phase implied by [`Self::still_frames`].
    pub const fn phase(&self) -> PhotoPhase {
        if self.still_frames >= PHOTO_SETTLE_FRAMES {
            PhotoPhase::Ready
        } else if self.still_frames == 0 {
            PhotoPhase::Moving
        } else {
            PhotoPhase::Settling
        }
    }

    /// Observes the current 28-float trace camera and `scene_revision` for one
    /// frame and returns the updated [`PhotoPhase`].
    ///
    /// A single 1-ULP difference in any camera float or any change in
    /// `scene_revision` drops the gate to [`PhotoPhase::Moving`] with zero
    /// frames of delay. Exactly [`PHOTO_SETTLE_FRAMES`] identical observations
    /// reach [`PhotoPhase::Ready`].
    #[inline(never)]
    pub fn observe(
        &mut self,
        camera: &[f32; GPU_CAMERA_UNIFORM_FLOATS],
        scene_revision: u64,
    ) -> PhotoPhase {
        let mut changed = !self.initialized || scene_revision != self.last_revision;
        let mut i = 0;
        while i < GPU_CAMERA_UNIFORM_FLOATS {
            let b = camera[i].to_bits();
            if b != self.last_camera[i] {
                changed = true;
                self.last_camera[i] = b;
            }
            i += 1;
        }
        self.last_revision = scene_revision;
        if !self.initialized {
            self.initialized = true;
            self.still_frames = 1;
            return self.phase();
        }
        if changed {
            self.still_frames = 0;
            return PhotoPhase::Moving;
        }
        self.still_frames = self.still_frames.saturating_add(1);
        self.phase()
    }

    /// Packs the 28-float GPU trace camera for `(scene, eye, view_projection)`
    /// and observes one frame against `scene_revision`.
    #[inline(never)]
    pub fn observe_scene(
        &mut self,
        scene: &Scene,
        eye: Vec3,
        view_projection: Mat4,
        scene_revision: u64,
    ) -> PhotoPhase {
        let cam = pack_scene_camera_f32(scene, eye, view_projection);
        self.observe(&cam, scene_revision)
    }
}

/// Rec.709 linear luminance of an `(r, g, b)` pixel.
#[inline]
fn linear_luma(r: f32, g: f32, b: f32) -> f64 {
    0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)
}

/// Reference-free Monte Carlo convergence estimator via sample doubling.
///
/// For independent Monte Carlo sample averages `half` (`N` spp) and `full`
/// (`2N` spp, where `I_{2N} = (I_N + I'_N) / 2`), `Var(I_{2N} - I_N) = σ² / (2N)
/// = Var(I_{2N})`. Computes the mean over `4 × 4` blocks of each block's
/// relative luminance RMS:
/// `sqrt(mean_p (Y_full(p) - Y_half(p))^2) / max(mean_p Y_full(p), 1e-3)`.
///
/// Inputs are interleaved linear HDR RGB floats (`width * height * 3`).
#[inline(never)]
pub fn doubling_noise_estimate(
    half: &[f32],
    full: &[f32],
    width: u32,
    height: u32,
) -> Result<f64, PhotoModeError> {
    if width == 0 || height == 0 {
        return Err(PhotoModeError::EmptyImage);
    }
    let w = width as usize;
    let h = height as usize;
    let expected = match w.checked_mul(h).and_then(|px| px.checked_mul(3)) {
        Some(n) => n,
        None => {
            return Err(PhotoModeError::BufferLengthMismatch {
                expected: usize::MAX,
                half_len: half.len(),
                full_len: full.len(),
            });
        }
    };
    if half.len() != expected || full.len() != expected {
        return Err(PhotoModeError::BufferLengthMismatch {
            expected,
            half_len: half.len(),
            full_len: full.len(),
        });
    }

    let block = PHOTO_NOISE_BLOCK as usize;
    let mut sum_block_rms = 0.0f64;
    let mut block_count = 0usize;

    let mut by = 0usize;
    while by < h {
        let y_end = (by + block).min(h);
        let mut bx = 0usize;
        while bx < w {
            let x_end = (bx + block).min(w);
            let mut sum_full = 0.0f64;
            let mut sum_sq_diff = 0.0f64;
            let mut px_count = 0usize;

            let mut y = by;
            while y < y_end {
                let start = (y * w + bx) * 3;
                let end = (y * w + x_end) * 3;
                for (hp, fp) in half[start..end]
                    .chunks_exact(3)
                    .zip(full[start..end].chunks_exact(3))
                {
                    let yh = linear_luma(hp[0], hp[1], hp[2]);
                    let yf = linear_luma(fp[0], fp[1], fp[2]);
                    let diff = yf - yh;
                    sum_full += yf;
                    sum_sq_diff += diff * diff;
                    px_count += 1;
                }
                y += 1;
            }

            if px_count > 0 {
                let inv = 1.0 / (px_count as f64);
                let mean_luma = (sum_full * inv).max(PHOTO_LUMA_FLOOR);
                let rms = float::sqrt((sum_sq_diff * inv).max(0.0));
                sum_block_rms += rms / mean_luma;
                block_count += 1;
            }
            bx += block;
        }
        by += block;
    }

    if block_count == 0 {
        return Err(PhotoModeError::EmptyImage);
    }
    Ok(sum_block_rms / (block_count as f64))
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::vec;
    use alloc::vec::Vec;

    use simbiguity_math::{Mat4, Vec3};

    use crate::camera::OrbitCamera;
    use crate::mesh::Mesh;
    use crate::scene::{LightSource, Material, Scene};
    use crate::trace::{PhotoRenderer, TraceScene};

    use super::*;

    /// Deterministic splitmix-style LCG for synthetic Gaussian noise tests.
    struct TestLcg(u64);

    impl TestLcg {
        fn next_f64(&mut self) -> f64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let bits = (self.0 >> 11) as f64;
            (bits + 0.5) * (1.0 / ((1u64 << 53) as f64))
        }

        fn next_gaussian(&mut self) -> f64 {
            let u1 = self.next_f64().max(1e-12);
            let u2 = self.next_f64();
            float::sqrt(-2.0 * float::ln(u1)) * float::cos(core::f64::consts::TAU * u2)
        }
    }

    fn sample_camera(seed: f32) -> [f32; GPU_CAMERA_UNIFORM_FLOATS] {
        let mut cam = [0.0f32; GPU_CAMERA_UNIFORM_FLOATS];
        for (i, slot) in cam.iter_mut().enumerate() {
            *slot = seed + (i as f32) * 0.125;
        }
        cam
    }

    fn build_box_room_scene() -> (Scene, OrbitCamera) {
        let mut scene = Scene::new();
        scene.ev100 = 4.0;
        let floor = scene.add_mesh(Mesh::cuboid(Vec3::new(4.0, 0.2, 4.0)));
        let back = scene.add_mesh(Mesh::cuboid(Vec3::new(4.0, 3.0, 0.2)));
        let side = scene.add_mesh(Mesh::cuboid(Vec3::new(0.2, 3.0, 4.0)));
        let cube = scene.add_mesh(Mesh::cuboid(Vec3::new(0.9, 0.9, 0.9)));

        let wall_mat = Material::pbr([0.65, 0.62, 0.58], 0.92, 0.0);
        let red_mat = Material::pbr([0.75, 0.22, 0.18], 0.92, 0.0);
        let green_mat = Material::pbr([0.22, 0.72, 0.26], 0.92, 0.0);
        let cube_mat = Material::pbr([0.7, 0.68, 0.64], 0.88, 0.0);

        scene.add_node(
            floor,
            Mat4::translation(Vec3::new(0.0, -0.1, 0.0)),
            wall_mat,
        );
        scene.add_node(floor, Mat4::translation(Vec3::new(0.0, 3.1, 0.0)), wall_mat);
        scene.add_node(back, Mat4::translation(Vec3::new(0.0, 1.5, -2.0)), wall_mat);
        scene.add_node(side, Mat4::translation(Vec3::new(-2.0, 1.5, 0.0)), red_mat);
        scene.add_node(side, Mat4::translation(Vec3::new(2.0, 1.5, 0.0)), green_mat);
        scene.add_node(
            cube,
            Mat4::translation(Vec3::new(-0.4, 0.45, -0.3)),
            cube_mat,
        );
        // Point light positioned off to the side so indirect bounce dominates shadow zones.
        scene.lights.push(LightSource::Point {
            position: Vec3::new(0.8, 2.5, 0.4),
            lumens: 160.0,
            range: 12.0,
            color: [1.0, 0.95, 0.88],
        });
        let cam = OrbitCamera {
            target: Vec3::new(0.0, 1.2, -0.2),
            distance: 3.4,
            yaw: 0.15,
            pitch: 0.18,
            ..OrbitCamera::default()
        };
        (scene, cam)
    }

    fn render_linear_rgb(
        trace: TraceScene,
        cam: &OrbitCamera,
        width: u32,
        height: u32,
        spp: u32,
        seed: u64,
    ) -> Vec<f32> {
        let mut renderer = PhotoRenderer::with_seed(trace, cam, width, height, seed);
        let total = renderer.total_tiles() * (spp as usize);
        renderer.step_tiles(total);
        let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
        for y in 0..height {
            for x in 0..width {
                let rad = renderer.radiance_at(x, y);
                rgb.push(rad[0] as f32);
                rgb.push(rad[1] as f32);
                rgb.push(rad[2] as f32);
            }
        }
        rgb
    }

    /// Acceptance test `still_gate_ready_after_settle_frames`: PhotoStillGate
    /// stays Settling for frames 1..11 and returns Ready on exactly the 12th
    /// identical camera + scene_revision observation.
    #[test]
    fn still_gate_ready_after_settle_frames() {
        let mut gate = PhotoStillGate::default();
        let cam = sample_camera(1.0);
        assert_eq!(gate.phase(), PhotoPhase::Moving);
        assert_eq!(gate.still_frames(), 0);

        for frame in 1..PHOTO_SETTLE_FRAMES {
            let phase = gate.observe(&cam, 42);
            assert_eq!(
                phase,
                PhotoPhase::Settling,
                "frame {frame} should be Settling"
            );
            assert_eq!(phase.code(), 1);
            assert_eq!(gate.still_frames(), frame);
        }
        let ready = gate.observe(&cam, 42);
        assert_eq!(ready, PhotoPhase::Ready);
        assert_eq!(ready.code(), 2);
        assert_eq!(gate.still_frames(), 12);
        assert_eq!(PHOTO_SETTLE_FRAMES, 12);

        // Staying still keeps returning Ready.
        assert_eq!(gate.observe(&cam, 42), PhotoPhase::Ready);
        gate.reset();
        assert_eq!(gate.phase(), PhotoPhase::Moving);
        assert_eq!(gate.still_frames(), 0);
    }

    /// Acceptance test `still_gate_drops_to_moving_on_change`: a 1-ULP camera
    /// change or a scene_revision bump drops Ready to Moving with 0 frames of delay.
    #[test]
    fn still_gate_drops_to_moving_on_change() {
        let mut gate = PhotoStillGate::new();
        let mut cam = sample_camera(2.0);
        for _ in 0..PHOTO_SETTLE_FRAMES {
            gate.observe(&cam, 7);
        }
        assert_eq!(gate.phase(), PhotoPhase::Ready);

        // 1-ULP tweak in a single camera float drops to Moving immediately (0 frames delay).
        cam[15] = f32::from_bits(cam[15].to_bits() + 1);
        let phase_ulp = gate.observe(&cam, 7);
        assert_eq!(phase_ulp, PhotoPhase::Moving);
        assert_eq!(phase_ulp.code(), 0);
        assert_eq!(gate.still_frames(), 0);

        // Re-settle, then bump scene_revision by 1.
        for _ in 0..PHOTO_SETTLE_FRAMES {
            gate.observe(&cam, 7);
        }
        assert_eq!(gate.phase(), PhotoPhase::Ready);
        assert_eq!(gate.observe(&cam, 8), PhotoPhase::Moving);

        // Exercise observe_scene on a real Scene.
        let (scene, orbit) = build_box_room_scene();
        let vp = orbit.view_projection(1.6);
        let mut scene_gate = PhotoStillGate::new();
        for _ in 0..(PHOTO_SETTLE_FRAMES - 1) {
            assert_eq!(
                scene_gate.observe_scene(&scene, orbit.eye(), vp, 1),
                PhotoPhase::Settling
            );
        }
        assert_eq!(
            scene_gate.observe_scene(&scene, orbit.eye(), vp, 1),
            PhotoPhase::Ready
        );
        assert_eq!(
            scene_gate.observe_scene(&scene, orbit.eye(), vp, 2),
            PhotoPhase::Moving
        );
    }

    /// Acceptance test `doubling_noise_estimate_matches_known_sigma`: relative
    /// error vs analytic sigma/sqrt(2N) on a seeded synthetic Gaussian image is <= 0.10.
    #[test]
    fn doubling_noise_estimate_matches_known_sigma() {
        let width = 64u32;
        let height = 40u32;
        let pixels = (width as usize) * (height as usize);
        let mean = 2.0f64;
        let sigma = 0.8f64;
        let n = 16.0f64;
        let half_sd = sigma / float::sqrt(n);
        let analytic_rel = (sigma / float::sqrt(2.0 * n)) / mean;

        let mut rng = TestLcg(0x5EED_CAFE_1234_5678);
        let mut half = Vec::with_capacity(pixels * 3);
        let mut full = Vec::with_capacity(pixels * 3);
        for _ in 0..pixels {
            let i_n = (mean + half_sd * rng.next_gaussian()).max(0.01);
            let i_n_prime = (mean + half_sd * rng.next_gaussian()).max(0.01);
            let i_2n = 0.5 * (i_n + i_n_prime);
            for _ in 0..3 {
                half.push(i_n as f32);
                full.push(i_2n as f32);
            }
        }

        let est = doubling_noise_estimate(&half, &full, width, height).unwrap();
        let rel_err = (est - analytic_rel).abs() / analytic_rel;
        assert!(
            rel_err <= 0.10,
            "doubling estimate {est:.5} diverged from analytic {analytic_rel:.5} (rel_err={rel_err:.4})"
        );
    }

    /// Acceptance test `doubling_noise_tracks_photo_renderer_error`: ratio of
    /// the doubling estimate to true RMS error against a 1024-spp CPU
    /// PhotoRenderer reference on a 64x40 scene at N=32 lies in 1.0 +/- 0.25.
    #[test]
    fn doubling_noise_tracks_photo_renderer_error() {
        let (scene, cam) = build_box_room_scene();
        let trace = TraceScene::from_scene(&scene);
        let width = 64u32;
        let height = 40u32;

        // Independent N=32 and N'=32 runs combined into 2N=64 (matches IID doubling).
        let half_a = render_linear_rgb(trace.clone(), &cam, width, height, 32, 11);
        let half_b = render_linear_rgb(trace.clone(), &cam, width, height, 32, 29);
        let full_64: Vec<f32> = half_a
            .iter()
            .zip(half_b.iter())
            .map(|(&a, &b)| 0.5 * (a + b))
            .collect();
        let ref_1024 = render_linear_rgb(trace, &cam, width, height, 1024, 999);

        let est = doubling_noise_estimate(&half_a, &full_64, width, height).unwrap();
        let true_err = doubling_noise_estimate(&full_64, &ref_1024, width, height).unwrap();
        assert!(true_err > 0.0, "expected non-zero Monte Carlo noise");
        let ratio = est / true_err;
        assert!(
            (ratio - 1.0).abs() <= 0.25,
            "doubling estimate {est:.5} / true error {true_err:.5} = {ratio:.4} outside 1.0 +/- 0.25"
        );
    }

    /// Acceptance test `photo_noise_estimate_is_deterministic`: two calls on
    /// identical buffers produce bit-exact identical f64 outputs (0 bit diff).
    #[test]
    fn photo_noise_estimate_is_deterministic() {
        let width = 16u32;
        let height = 12u32;
        let len = (width as usize) * (height as usize) * 3;
        let half: Vec<f32> = (0..len)
            .map(|i| 0.2 + ((i * 17) % 100) as f32 * 0.01)
            .collect();
        let full: Vec<f32> = (0..len)
            .map(|i| 0.22 + ((i * 13) % 100) as f32 * 0.01)
            .collect();
        let a = doubling_noise_estimate(&half, &full, width, height).unwrap();
        let b = doubling_noise_estimate(&half, &full, width, height).unwrap();
        assert_eq!(a.to_bits() ^ b.to_bits(), 0);
    }

    /// Rejects zero-dimension and mismatched-length buffers with descriptive errors.
    #[test]
    fn doubling_noise_rejects_empty_and_mismatched_buffers() {
        let empty: [f32; 0] = [];
        let err_empty = doubling_noise_estimate(&empty, &empty, 0, 4).unwrap_err();
        assert_eq!(err_empty, PhotoModeError::EmptyImage);
        assert!(format!("{err_empty}").contains("non-zero"));

        let buf = vec![0.5f32; 12];
        let short = vec![0.5f32; 6];
        let err_len = doubling_noise_estimate(&short, &buf, 2, 2).unwrap_err();
        assert_eq!(
            err_len,
            PhotoModeError::BufferLengthMismatch {
                expected: 12,
                half_len: 6,
                full_len: 12,
            }
        );
        assert!(format!("{err_len}").contains("mismatch"));

        let err_ovf = doubling_noise_estimate(&buf, &buf, u32::MAX, u32::MAX).unwrap_err();
        assert!(matches!(
            err_ovf,
            PhotoModeError::BufferLengthMismatch { .. }
        ));
    }
}
