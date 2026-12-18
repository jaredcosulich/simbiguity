//! The HDR frame graph: how one frame travels from the scene to the screen
//! when it needs more than the screen's 0..1.
//!
//! ```text
//! scene ──draw──▶ target 0 (half-float light + glow, with depth)
//!                    │
//!                    ├─BloomDown─▶ D1 ─▶ D2 ─▶ D3 ─▶ D4 ─▶ D5
//!                    │                                     │
//!                    │             U1 ◀─ U2 ◀─ U3 ◀─ U4 ◀──┘  (BloomUp)
//!                    ▼             │
//!                  Tonemap ◀───────┘ ──▶ screen
//! ```
//!
//! Every step is a command in the frame's buffer: Rust decides the targets,
//! their sizes, which image each pass reads and every weight, and the
//! backend only replays them. [`HdrPipeline::begin`] makes the targets and
//! points drawing at target 0; [`HdrPipeline::finish`] runs the bloom chain
//! ([`crate::bloom`]) and the tone-map pass ([`crate::tonemap`]).
//!
//! Targets are sized from the viewport every frame. The frame carries a
//! `CreateTarget` for each, and a backend only reallocates one whose size
//! changed, so resizing the canvas resizes the targets on the very next
//! frame and nothing else costs anything.

use crate::bloom::{half, LEVELS};
use crate::camera::PhysicalCamera;
use crate::clouds::CloudFrame;
use crate::commands::{Blend, Command, CommandBuffer, Cull, Program, TargetFormat, Uniform};
use crate::taa::{TaaFrame, HISTORY_TARGETS};
use crate::tonemap::GradingPreset;

/// The target the scene is drawn into.
pub const SCENE_TARGET: u32 = 0;

/// The scene target's depth image, as a [`Command::BindTexture`] attachment.
pub const DEPTH_ATTACHMENT: u32 = 2;

/// The half-resolution target [`Program::Air`] writes: in-scattered light
/// (rgb) and transmittance (a) per pixel.
pub const AIR_TARGET: u32 = 24;

/// The full-resolution target holding the scene with its air applied.
pub const AIR_LIT_TARGET: u32 = 25;

/// The full-resolution target [`Program::Gtao`] writes: the visible
/// fraction of each pixel's surroundings, in r.
pub const AO_TARGET: u32 = 26;

/// The full-resolution target holding the scene with its indirect light
/// (occluded diffuse, reflections) added by [`Program::Ssr`].
pub const GI_LIT_TARGET: u32 = 27;

/// Full-resolution snapshot of the opaque scene's colour, read by
/// [`Program::Transmission`] so refraction never samples the target it writes.
pub const OPAQUE_BG_TARGET: u32 = 28;

/// Full-resolution back-face depth target written by [`Program::Depth`] with
/// front-face culling so [`Program::Transmission`] measures Beer–Lambert path
/// thickness `d = back_dist − front_dist` per pixel.
pub const THICKNESS_TARGET: u32 = 29;

/// Full-resolution intermediate target holding the horizontally blurred
/// diffuse lighting for [`Program::Sss`].
pub const SSS_BLUR_TARGET: u32 = 30;

/// Full-resolution target holding the final subsurface-scattered scene
/// (blurred diffuse + crisp specular + untouched non-SSS pixels) written by
/// the vertical [`Program::Sss`] pass.
pub const SSS_LIT_TARGET: u32 = 31;

/// Half-resolution target [`Program::Clouds`] writes on even frames (ping-pong
/// slot 0): exposed in-scattered cloud light (rgb) and transmittance (a).
pub const CLOUD_TARGET: u32 = 32;

/// Half-resolution ping-pong history target [`Program::Clouds`] writes on odd
/// frames for temporal reprojection and 2×2 checkerboard updates (slot 1).
pub const CLOUD_HISTORY_TARGET: u32 = 42;

/// Full-resolution target holding the scene composited with volumetric clouds
/// and sky by [`Program::CloudApply`] (before the air/fog pass).
pub const CLOUD_LIT_TARGET: u32 = 33;

/// 2D cloud shadow transmittance map (`CLOUD_SHADOW_SIZE × CLOUD_SHADOW_SIZE`)
/// written by [`Program::CloudShadow`] and sampled by [`Program::Pbr`].
pub const CLOUD_SHADOW_TARGET: u32 = 34;

/// Resolution (pixels per side) of [`CLOUD_SHADOW_TARGET`].
pub const CLOUD_SHADOW_SIZE: u32 = 128;

/// Full-resolution screen-space velocity buffer (`rg = uv_vel`, `b = linear_depth`)
/// shared between temporal anti-aliasing and shutter motion blur.
pub const VELOCITY_TARGET: u32 = 35;

/// Tile-maximum velocity target (`ceil(w/16) × ceil(h/16)`) for McGuire 2012
/// motion blur.
pub const VEL_TILE_TARGET: u32 = 36;

/// 3×3 neighbourhood-dilated tile-maximum velocity target for motion blur.
pub const VEL_NEIGHBOR_TARGET: u32 = 37;

/// Full-resolution HDR target holding the motion-blurred scene light.
pub const MOTION_LIT_TARGET: u32 = 38;

/// Half-resolution depth-of-field prefilter target (`rgb = light`, `a = signed CoC px`).
pub const DOF_HALF_TARGET: u32 = 39;

/// Half-resolution depth-of-field near/far bokeh gather target.
pub const DOF_BOKEH_TARGET: u32 = 40;

/// Full-resolution HDR target holding the depth-of-field composited scene light.
pub const DOF_LIT_TARGET: u32 = 41;

/// Tile edge size in pixels for the motion-blur tile-maximum pass.
pub const VELOCITY_TILE_SIZE: u32 = 16;

/// A [`TargetFormat::GiScene`] target's specular reflectance (rgb) and
/// roughness (a) image.
pub const SURFACE_ATTACHMENT: u32 = 3;

/// A [`TargetFormat::GiScene`] target's diffuse indirect light image.
pub const INDIRECT_ATTACHMENT: u32 = 4;

/// The target holding bloom level `level` on the way down (`1..=5`, level
/// 1 is half the viewport).
pub fn down_target(level: usize) -> u32 {
    level as u32
}

/// The target holding bloom level `level` on the way back up (`1..=4`).
pub fn up_target(level: usize) -> u32 {
    (LEVELS + level) as u32
}

/// How the light in a frame becomes pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// The draw shaders already wrote screen-ready colours (the simple
    /// [`crate::Shading::Lit`] look, or PBR encoded in its own shader): the
    /// tone-map pass only adds the bloom back. Frames with nothing glowing
    /// skip the pipeline entirely and draw straight to the screen.
    Display,
    /// Physical: PBR writes linear, exposed light (emissive surfaces in
    /// cd/m², scaled by the camera's exposure like everything else), and
    /// the tone-map pass applies the filmic curve and the sRGB encoding.
    /// Always runs the full pipeline.
    Filmic,
}

/// Physical camera post-processing controls: depth of field, motion blur,
/// lens vignetting, subtle chromatic aberration, ISO grain and 32³ 3D LUT
/// colour grading.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraPost {
    /// Master enable for physical camera lens and sensor effects.
    pub enabled: bool,
    /// Physical camera lens/sensor parameters (`f_number`, `shutter_s`, `iso`,
    /// `focal_length_mm`, `sensor_mm`, `focus_m`).
    pub lens: PhysicalCamera,
    /// Enables thin-lens depth of field bokeh passes.
    pub dof: bool,
    /// Enables velocity-driven shutter motion blur passes.
    pub motion_blur: bool,
    /// Enables natural `cos⁴θ` + aperture-scaled optical vignetting.
    pub vignette: bool,
    /// Enables deterministic luminance-dependent ISO grain.
    pub grain: bool,
    /// Subtle lateral chromatic aberration strength (`0.0` = off).
    pub chromatic_aberration: f32,
    /// 32³ 3D colour-grading LUT preset applied after tone mapping.
    pub grading: GradingPreset,
    /// Frame duration in seconds converting per-frame velocity into shutter
    /// blur length (`shutter_s / frame_dt_s`, default `1/60 s`).
    pub frame_dt_s: f64,
    /// Deterministic frame index seeding the grain pattern.
    pub frame_index: u32,
}

impl Default for CameraPost {
    fn default() -> CameraPost {
        CameraPost::off()
    }
}

impl CameraPost {
    /// All physical camera lens/sensor effects switched off.
    pub fn off() -> CameraPost {
        CameraPost {
            enabled: false,
            lens: PhysicalCamera::default(),
            dof: false,
            motion_blur: false,
            vignette: false,
            grain: false,
            chromatic_aberration: 0.0,
            grading: GradingPreset::Neutral,
            frame_dt_s: 1.0 / 60.0,
            frame_index: 0,
        }
    }

    /// Tasteful realistic camera defaults (f/8, 1/60 s, ISO 100, neutral LUT).
    pub fn realistic() -> CameraPost {
        CameraPost {
            enabled: true,
            lens: PhysicalCamera::default(),
            dof: true,
            motion_blur: true,
            vignette: true,
            grain: true,
            chromatic_aberration: 0.0006,
            grading: GradingPreset::Neutral,
            frame_dt_s: 1.0 / 60.0,
            frame_index: 0,
        }
    }
}

/// A frame's post-processing settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Post {
    /// How light becomes pixels.
    pub tone: Tone,
    /// The fraction of *all* light scattered into the bloom (`0..1`). A
    /// good lens scatters a few percent.
    pub bloom: f32,
    /// How much of the bloom goes to the wider levels (`0..1`): more
    /// spread, a wider and fainter halo.
    pub spread: f32,
    /// Extra bloom from glowing surfaces' glow image, at full weight `1`.
    /// Physically there is no such thing (only brightness matters), so the
    /// filmic look leaves it at 0; the [`Tone::Display`] look, whose
    /// glowing halos are not actually brighter than white, uses it to make
    /// them bloom.
    pub glow: f32,
    /// Temporal anti-aliasing ([`crate::taa`]): jitter the camera by a
    /// sub-pixel each frame and blend the frames, so thin edges stop
    /// shimmering. Needs a view that keeps its [`crate::FrameBuf`] from
    /// frame to frame, and always runs the HDR pipeline. Off by default.
    pub taa: bool,
    /// Human night vision ([`crate::vision`]) between exposure and the
    /// tone curve: colour and detail fade as light falls, reds first. Only
    /// the [`Tone::Filmic`] look has the real units it needs. Off by
    /// default, so diagrams and "photographic" demos stay as they are.
    pub vision: bool,
    /// Physical camera lens & sensor effects (depth of field, motion blur,
    /// vignetting, chromatic aberration, ISO grain and 3D grading LUT).
    pub camera: CameraPost,
}

impl Default for Post {
    /// The [`Tone::Display`] look: glows bloom in a tight halo, and 2 % of
    /// everything else softens around them.
    fn default() -> Post {
        Post {
            tone: Tone::Display,
            bloom: 0.02,
            spread: 0.35,
            glow: 1.0,
            taa: false,
            vision: false,
            camera: CameraPost::off(),
        }
    }
}

impl Post {
    /// The physical camera: filmic tone curve, 4 % of all light scattered
    /// with a long tail, no extra glow.
    pub fn filmic() -> Post {
        Post {
            tone: Tone::Filmic,
            bloom: 0.04,
            spread: 0.65,
            glow: 0.0,
            taa: false,
            vision: false,
            camera: CameraPost::off(),
        }
    }

    /// The same settings with temporal anti-aliasing switched `on` or off.
    pub const fn with_taa(mut self, on: bool) -> Post {
        self.taa = on;
        self
    }

    /// The same settings with night vision switched `on` or off.
    pub const fn with_vision(mut self, on: bool) -> Post {
        self.vision = on;
        self
    }
}

/// The targets and passes of one HDR frame at a given viewport size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HdrPipeline {
    /// Internal render width, pixels (scaled by dynamic resolution).
    pub width: u32,
    /// Internal render height, pixels (scaled by dynamic resolution).
    pub height: u32,
    /// Display (output and TAA history) width, pixels.
    pub display_width: u32,
    /// Display (output and TAA history) height, pixels.
    pub display_height: u32,
}

impl HdrPipeline {
    /// The pipeline for a `width × height` viewport (each at least 1).
    pub fn new(width: u32, height: u32) -> HdrPipeline {
        let w = width.max(1);
        let h = height.max(1);
        HdrPipeline {
            width: w,
            height: h,
            display_width: w,
            display_height: h,
        }
    }

    /// The pipeline for a `display_width × display_height` output rendered
    /// internally at `scale` (`0.25..=1.0`), with TAA and the final tone-map
    /// upsampling to display resolution.
    pub fn with_render_scale(display_width: u32, display_height: u32, scale: f64) -> HdrPipeline {
        let mut p = HdrPipeline::new(display_width, display_height);
        p.set_render_scale(scale);
        p
    }

    /// Updates internal [`Self::width`] and [`Self::height`] from
    /// [`Self::display_width`] and [`Self::display_height`] scaled by `scale`
    /// (`0.25..=1.0`).
    pub fn set_render_scale(&mut self, scale: f64) {
        let s = if scale.is_finite() {
            scale.clamp(0.25, 1.0)
        } else {
            1.0
        };
        self.width = (simbiguity_math::float::round(f64::from(self.display_width) * s) as u32)
            .clamp(1, self.display_width);
        self.height = (simbiguity_math::float::round(f64::from(self.display_height) * s) as u32)
            .clamp(1, self.display_height);
    }

    /// The size of bloom level `level`: level 0 is the viewport, each level
    /// after it half the one before (rounded down, at least 1 pixel).
    pub fn level_size(&self, level: usize) -> (u32, u32) {
        let (mut w, mut h) = (self.width as usize, self.height as usize);
        for _ in 0..level {
            w = half(w);
            h = half(h);
        }
        (w as u32, h as u32)
    }

    /// Makes every target and points drawing at the scene target, with the
    /// viewport set to it. Draw the scene next, then call [`Self::finish`].
    pub fn begin(&self, out: &mut CommandBuffer) {
        self.begin_with(false, out);
    }

    /// [`Self::begin`], with a [`TargetFormat::GiScene`] scene target when
    /// `gi` is set, for the screen-space indirect light passes
    /// ([`Self::gi_passes`]).
    pub fn begin_with(&self, gi: bool, out: &mut CommandBuffer) {
        let target = |id, (width, height), format| Command::CreateTarget {
            id,
            width,
            height,
            format,
        };
        let scene = if gi {
            TargetFormat::GiScene
        } else {
            TargetFormat::Scene
        };
        out.push(&target(SCENE_TARGET, self.level_size(0), scene));
        for level in 1..=LEVELS {
            let size = self.level_size(level);
            out.push(&target(down_target(level), size, TargetFormat::Color));
        }
        for level in 1..LEVELS {
            let size = self.level_size(level);
            out.push(&target(up_target(level), size, TargetFormat::Color));
        }
        out.push(&Command::BindTarget(Some(SCENE_TARGET)));
        out.push(&Command::Viewport(self.width, self.height));
    }

    /// Runs the bloom chain and the tone-map pass to the screen, leaving
    /// depth and blending as a scene expects them (test + write, no blend).
    pub fn finish(&self, post: &Post, out: &mut CommandBuffer) {
        self.finish_with(post, None, true, out);
    }

    /// [`Self::finish`], first resolving temporal anti-aliasing when `taa`
    /// is given: the TAA pass blends the scene into the history target
    /// `taa.write`, and the bloom and tone map then read that resolved
    /// image instead of the raw, jittered scene.
    ///
    /// `bloom = false` skips the bloom chain: a display-look frame with
    /// nothing glowing has no bloom (it would not run the pipeline at all
    /// without TAA). The last pass then adds the scene's glow image, which
    /// is black, in place of the bloom, so the result is the resolved
    /// image as it is.
    pub fn finish_with(
        &self,
        post: &Post,
        taa: Option<&TaaFrame>,
        bloom: bool,
        out: &mut CommandBuffer,
    ) {
        self.finish_from(post, taa, bloom, SCENE_TARGET, out);
    }

    /// The light in the air ([`crate::media`]), in two full-screen passes:
    ///
    /// 1. [`Program::Air`] at half resolution, into [`AIR_TARGET`]: each
    ///    pixel marches its ray through the froxel slices up to the
    ///    scene's depth, writing in-scattered light and transmittance.
    /// 2. [`Program::AirApply`] at full resolution, into [`AIR_LIT_TARGET`]:
    ///    `scene · T + in-scatter`.
    ///
    /// Call [`Self::air_begin`], then bind [`Program::Air`] with its
    /// per-frame uniforms (lights, shadow maps, medium), then
    /// [`Self::air_passes`].
    pub fn air_begin(&self, out: &mut CommandBuffer) {
        let (hw, hh) = self.level_size(1);
        let (w, h) = self.level_size(0);
        out.push(&Command::CreateTarget {
            id: AIR_TARGET,
            width: hw,
            height: hh,
            format: TargetFormat::Color,
        });
        out.push(&Command::CreateTarget {
            id: AIR_LIT_TARGET,
            width: w,
            height: h,
            format: TargetFormat::Color,
        });
        out.push(&Command::SetDepth {
            test: false,
            write: false,
        });
        out.push(&Command::SetBlend(Blend::Off));
    }

    /// The two air passes (see [`Self::air_begin`]), with [`Program::Air`]
    /// already bound, over the scene's light in target `source` (the scene
    /// target, or [`GI_LIT_TARGET`] after [`Self::gi_passes`]). Returns the
    /// target now holding the scene's light, to hand to
    /// [`Self::finish_from`].
    pub fn air_passes(&self, source: u32, out: &mut CommandBuffer) -> u32 {
        self.air_march_pass(out);
        out.push(&Command::SetProgram(Program::AirApply));
        self.air_apply_pass(source, out)
    }

    /// Runs the half-resolution [`Program::Air`] froxel march into
    /// [`AIR_TARGET`] (caller binds [`Program::Air`] and its uniforms first).
    pub fn air_march_pass(&self, out: &mut CommandBuffer) {
        self.pass_into(Some(AIR_TARGET), 1, out);
        out.push(&texture(2, SCENE_TARGET, DEPTH_ATTACHMENT));
        out.push(&self.params(1, [0.0, 0.0]));
        out.push(&Command::FullscreenPass(Program::Air));
    }

    /// Runs the full-resolution [`Program::AirApply`] composite into
    /// [`AIR_LIT_TARGET`] (caller binds [`Program::AirApply`] and any
    /// aerial-perspective uniforms first). Binds `u_src0` (scene), `u_src1`
    /// (`AIR_TARGET`), and `u_src2` (scene depth).
    pub fn air_apply_pass(&self, source: u32, out: &mut CommandBuffer) -> u32 {
        self.pass_into(Some(AIR_LIT_TARGET), 0, out);
        out.push(&texture(0, source, 0));
        out.push(&texture(1, AIR_TARGET, 0));
        out.push(&texture(2, SCENE_TARGET, DEPTH_ATTACHMENT));
        out.push(&self.params(0, [0.0, 0.0]));
        out.push(&Command::FullscreenPass(Program::AirApply));
        AIR_LIT_TARGET
    }

    /// Creates [`CLOUD_SHADOW_TARGET`] (`CLOUD_SHADOW_SIZE²`) and prepares
    /// state for [`Program::CloudShadow`].
    pub fn cloud_shadow_begin(&self, out: &mut CommandBuffer) {
        out.push(&Command::CreateTarget {
            id: CLOUD_SHADOW_TARGET,
            width: CLOUD_SHADOW_SIZE,
            height: CLOUD_SHADOW_SIZE,
            format: TargetFormat::Color,
        });
        out.push(&Command::SetDepth {
            test: false,
            write: false,
        });
        out.push(&Command::SetBlend(Blend::Off));
    }

    /// Draws the 2D cloud-shadow transmittance map into [`CLOUD_SHADOW_TARGET`]
    /// with [`Program::CloudShadow`] already bound.
    pub fn cloud_shadow_pass(&self, out: &mut CommandBuffer) {
        let inv = 1.0 / CLOUD_SHADOW_SIZE as f32;
        out.push(&Command::BindTarget(Some(CLOUD_SHADOW_TARGET)));
        out.push(&Command::Viewport(CLOUD_SHADOW_SIZE, CLOUD_SHADOW_SIZE));
        out.push(&Command::SetUniformVec4(
            Uniform::Pass,
            [0.0, 0.0, inv, inv],
        ));
        out.push(&Command::FullscreenPass(Program::CloudShadow));
    }

    /// Creates half-resolution ping-pong cloud targets ([`CLOUD_TARGET`],
    /// [`CLOUD_HISTORY_TARGET`] at `level_size(1)`) and full-resolution
    /// [`CLOUD_LIT_TARGET`] for temporal volumetric cloud passes.
    pub fn clouds_begin(&self, out: &mut CommandBuffer) {
        let (hw, hh) = self.level_size(1);
        let (w, h) = self.level_size(0);
        for id in [CLOUD_TARGET, CLOUD_HISTORY_TARGET] {
            out.push(&Command::CreateTarget {
                id,
                width: hw,
                height: hh,
                format: TargetFormat::Color,
            });
        }
        out.push(&Command::CreateTarget {
            id: CLOUD_LIT_TARGET,
            width: w,
            height: h,
            format: TargetFormat::Color,
        });
        out.push(&Command::SetDepth {
            test: false,
            write: false,
        });
        out.push(&Command::SetBlend(Blend::Off));
    }

    /// Half-resolution volumetric cloud ray march ([`Program::Clouds`], already
    /// bound) into [`CLOUD_TARGET`] without temporal reprojection, reading the
    /// scene depth on unit 2.
    pub fn clouds_march_pass(&self, jitter_phase: f32, out: &mut CommandBuffer) {
        self.pass_into(Some(CLOUD_TARGET), 1, out);
        out.push(&texture(2, SCENE_TARGET, DEPTH_ATTACHMENT));
        out.push(&self.params(1, [jitter_phase, 0.0]));
        out.push(&Command::FullscreenPass(Program::Clouds));
    }

    /// Half-resolution temporally reprojected volumetric cloud ray march
    /// ([`Program::Clouds`], already bound) into `cloud_frame.write`, reading
    /// the previous cloud frame from `cloud_frame.read` (unit 0) and scene
    /// depth (unit 2).
    pub fn clouds_march_pass_temporal(
        &self,
        cloud_frame: &CloudFrame,
        reproject: [f32; 16],
        out: &mut CommandBuffer,
    ) {
        self.pass_into(Some(cloud_frame.write), 1, out);
        out.push(&texture(0, cloud_frame.read, 0));
        out.push(&texture(2, SCENE_TARGET, DEPTH_ATTACHMENT));
        out.push(&Command::SetUniformMat4(Uniform::Reproject, reproject));
        out.push(&self.params(1, [cloud_frame.jitter_phase, cloud_frame.checker_phase]));
        out.push(&Command::FullscreenPass(Program::Clouds));
    }

    /// Full-resolution depth-aware cloud composite ([`Program::CloudApply`],
    /// already bound) over `source` reading [`CLOUD_TARGET`] into
    /// [`CLOUD_LIT_TARGET`]. Returns [`CLOUD_LIT_TARGET`].
    pub fn clouds_apply_pass(&self, source: u32, out: &mut CommandBuffer) -> u32 {
        self.clouds_apply_pass_from(source, CLOUD_TARGET, out)
    }

    /// Full-resolution depth-aware cloud composite ([`Program::CloudApply`],
    /// already bound) over `source` reading `cloud_target` into
    /// [`CLOUD_LIT_TARGET`]. Returns [`CLOUD_LIT_TARGET`].
    pub fn clouds_apply_pass_from(
        &self,
        source: u32,
        cloud_target: u32,
        out: &mut CommandBuffer,
    ) -> u32 {
        self.pass_into(Some(CLOUD_LIT_TARGET), 0, out);
        out.push(&texture(0, source, 0));
        out.push(&texture(1, cloud_target, 0));
        out.push(&texture(2, SCENE_TARGET, DEPTH_ATTACHMENT));
        out.push(&self.params(0, [0.0, 0.0]));
        out.push(&Command::FullscreenPass(Program::CloudApply));
        CLOUD_LIT_TARGET
    }

    /// Makes the screen-space indirect light targets ([`AO_TARGET`],
    /// [`GI_LIT_TARGET`]) and turns depth and blending off. Call it, then
    /// [`Self::gtao_pass`] (if occlusion is on) and [`Self::gi_passes`],
    /// each with its program bound and its uniforms set.
    pub fn gi_begin(&self, out: &mut CommandBuffer) {
        let (width, height) = self.level_size(0);
        for id in [AO_TARGET, GI_LIT_TARGET] {
            out.push(&Command::CreateTarget {
                id,
                width,
                height,
                format: TargetFormat::Color,
            });
        }
        out.push(&Command::SetDepth {
            test: false,
            write: false,
        });
        out.push(&Command::SetBlend(Blend::Off));
    }

    /// Ground-truth ambient occlusion ([`Program::Gtao`], already bound)
    /// from the scene's depth (unit 2) into [`AO_TARGET`].
    pub fn gtao_pass(&self, out: &mut CommandBuffer) {
        self.pass_into(Some(AO_TARGET), 0, out);
        out.push(&texture(2, SCENE_TARGET, DEPTH_ATTACHMENT));
        out.push(&self.params(0, [0.0, 0.0]));
        out.push(&Command::FullscreenPass(Program::Gtao));
    }

    /// The indirect light pass ([`Program::Ssr`], already bound) into
    /// [`GI_LIT_TARGET`]: reads the scene's light (unit 0), surface (1),
    /// depth (2), occlusion (3) and diffuse indirect light (4). Returns
    /// the target now holding the scene's light.
    pub fn gi_passes(&self, out: &mut CommandBuffer) -> u32 {
        self.pass_into(Some(GI_LIT_TARGET), 0, out);
        out.push(&texture(0, SCENE_TARGET, 0));
        out.push(&texture(1, SCENE_TARGET, SURFACE_ATTACHMENT));
        out.push(&texture(2, SCENE_TARGET, DEPTH_ATTACHMENT));
        out.push(&texture(3, AO_TARGET, 0));
        out.push(&texture(4, SCENE_TARGET, INDIRECT_ATTACHMENT));
        out.push(&self.params(0, [0.0, 0.0]));
        out.push(&Command::FullscreenPass(Program::Ssr));
        GI_LIT_TARGET
    }

    /// Prepares the screen-space transmission inputs after opaque nodes have
    /// been drawn into [`SCENE_TARGET`]:
    ///
    /// 1. downsamples the opaque scene into `down_target(1..=3)` (reusing the
    ///    bloom mip chain for frosted-glass roughness blur);
    /// 2. copies full-resolution opaque colour into [`OPAQUE_BG_TARGET`];
    /// 3. creates and binds [`THICKNESS_TARGET`] cleared to zero with front
    ///    faces culled, ready for the back-face depth pre-pass.
    pub fn prepare_transmission(&self, out: &mut CommandBuffer) {
        self.prepare_transmission_from(SCENE_TARGET, out);
    }

    /// Like [`Self::prepare_transmission`], reading the opaque background
    /// colour from `opaque_src` (either [`SCENE_TARGET`] or [`SSS_LIT_TARGET`]
    /// when opaque subsurface scattering ran before transmission).
    pub fn prepare_transmission_from(&self, opaque_src: u32, out: &mut CommandBuffer) {
        let (w, h) = self.level_size(0);
        out.push(&Command::CreateTarget {
            id: OPAQUE_BG_TARGET,
            width: w,
            height: h,
            format: TargetFormat::Color,
        });
        out.push(&Command::CreateTarget {
            id: THICKNESS_TARGET,
            width: w,
            height: h,
            format: TargetFormat::Scene,
        });
        out.push(&Command::SetDepth {
            test: false,
            write: false,
        });
        out.push(&Command::SetBlend(Blend::Off));

        // Downsample opaque colour through levels 1..=3 for roughness blur.
        out.push(&Command::SetProgram(Program::BloomDown));
        for level in 1..=3 {
            let src = if level == 1 {
                opaque_src
            } else {
                down_target(level - 1)
            };
            self.pass_into(Some(down_target(level)), level, out);
            out.push(&texture(0, src, 0));
            out.push(&texture(1, src, 0));
            out.push(&self.params(level, [1.0, 0.0]));
            out.push(&Command::FullscreenPass(Program::BloomDown));
        }

        // Exact full-res copy of opaque colour into OPAQUE_BG_TARGET via BloomUp
        // with spread = 0 so Program::Transmission can read it while writing SCENE_TARGET.
        out.push(&Command::SetProgram(Program::BloomUp));
        self.pass_into(Some(OPAQUE_BG_TARGET), 0, out);
        out.push(&texture(0, opaque_src, 0));
        out.push(&texture(1, down_target(1), 0));
        out.push(&self.params(0, [0.0, 0.0]));
        out.push(&Command::FullscreenPass(Program::BloomUp));

        // Point drawing at THICKNESS_TARGET for the back-face depth pre-pass.
        out.push(&Command::BindTarget(Some(THICKNESS_TARGET)));
        out.push(&Command::Viewport(w, h));
        out.push(&Command::Clear([0.0, 0.0, 0.0, 0.0]));
        out.push(&Command::SetDepth {
            test: true,
            write: true,
        });
        out.push(&Command::SetCull(Cull::Front));
    }

    /// Binds [`SCENE_TARGET`] and the five transmission textures for
    /// [`Program::Transmission`]: full-res opaque colour (`u_src0`), half/quarter/
    /// eighth blurred colour (`u_src1`, `u_src2`, `u_src4`), and back-face eye
    /// distance (`u_src3`).
    pub fn begin_transmission_draw(&self, out: &mut CommandBuffer) {
        let (w, h) = self.level_size(0);
        out.push(&Command::SetCull(Cull::Back));
        out.push(&Command::BindTarget(Some(SCENE_TARGET)));
        out.push(&Command::Viewport(w, h));
        out.push(&Command::SetDepth {
            test: true,
            write: true,
        });
        out.push(&Command::SetBlend(Blend::Off));
        out.push(&texture(0, OPAQUE_BG_TARGET, 0));
        out.push(&texture(1, down_target(1), 0));
        out.push(&texture(2, down_target(2), 0));
        out.push(&texture(3, THICKNESS_TARGET, 0));
        out.push(&texture(4, down_target(3), 0));
        out.push(&self.params(0, [0.0, 0.0]));
    }

    /// Creates and binds [`THICKNESS_TARGET`] cleared to zero with front-face
    /// culling so the back-face depth pre-pass records eye distances for
    /// thin-object subsurface transmission.
    pub fn prepare_sss_thickness(&self, out: &mut CommandBuffer) {
        let (w, h) = self.level_size(0);
        out.push(&Command::CreateTarget {
            id: THICKNESS_TARGET,
            width: w,
            height: h,
            format: TargetFormat::Scene,
        });
        out.push(&Command::BindTarget(Some(THICKNESS_TARGET)));
        out.push(&Command::Viewport(w, h));
        out.push(&Command::Clear([0.0, 0.0, 0.0, 0.0]));
        out.push(&Command::SetDepth {
            test: true,
            write: true,
        });
        out.push(&Command::SetBlend(Blend::Off));
        out.push(&Command::SetCull(Cull::Front));
    }

    /// Rebinds [`SCENE_TARGET`] with back-face culling after the SSS thickness
    /// pre-pass.
    pub fn begin_sss_scene(&self, out: &mut CommandBuffer) {
        out.push(&Command::SetCull(Cull::Back));
        out.push(&Command::BindTarget(Some(SCENE_TARGET)));
        out.push(&Command::Viewport(self.width, self.height));
    }

    /// Runs the two separable [`Program::Sss`] Burley diffusion passes:
    /// horizontal blur into [`SSS_BLUR_TARGET`], then vertical blur + specular
    /// combine into [`SSS_LIT_TARGET`]. Returns [`SSS_LIT_TARGET`].
    pub fn sss_passes(&self, focal_px: f32, linear: bool, out: &mut CommandBuffer) -> u32 {
        let (w, h) = self.level_size(0);
        for id in [SSS_BLUR_TARGET, SSS_LIT_TARGET] {
            out.push(&Command::CreateTarget {
                id,
                width: w,
                height: h,
                format: TargetFormat::Color,
            });
        }
        out.push(&Command::SetDepth {
            test: false,
            write: false,
        });
        out.push(&Command::SetBlend(Blend::Off));
        out.push(&Command::SetProgram(Program::Sss));

        let lin = if linear { 1.0 } else { 0.0 };
        // Pass 1: horizontal Burley blur of diffuse buffer (attachment 3).
        self.pass_into(Some(SSS_BLUR_TARGET), 0, out);
        out.push(&texture(0, SCENE_TARGET, SURFACE_ATTACHMENT));
        out.push(&texture(1, SCENE_TARGET, INDIRECT_ATTACHMENT));
        out.push(&texture(2, SCENE_TARGET, DEPTH_ATTACHMENT));
        out.push(&self.params(0, [1.0, 0.0]));
        out.push(&Command::SetUniformVec4(
            Uniform::Subsurface,
            [focal_px, 0.0, lin, 0.0],
        ));
        out.push(&Command::FullscreenPass(Program::Sss));

        // Pass 2: vertical Burley blur + recombine with sharp specular (att 0).
        self.pass_into(Some(SSS_LIT_TARGET), 0, out);
        out.push(&texture(0, SSS_BLUR_TARGET, 0));
        out.push(&texture(1, SCENE_TARGET, INDIRECT_ATTACHMENT));
        out.push(&texture(2, SCENE_TARGET, DEPTH_ATTACHMENT));
        out.push(&texture(3, SCENE_TARGET, 0));
        out.push(&self.params(0, [0.0, 1.0]));
        out.push(&Command::SetUniformVec4(
            Uniform::Subsurface,
            [focal_px, 1.0, lin, 0.0],
        ));
        out.push(&Command::FullscreenPass(Program::Sss));
        SSS_LIT_TARGET
    }

    /// [`Self::finish_with`] reading the scene's light from target `source`
    /// (the scene target, or [`AIR_LIT_TARGET`] after [`Self::air_passes`]).
    pub fn finish_from(
        &self,
        post: &Post,
        taa: Option<&TaaFrame>,
        bloom: bool,
        source: u32,
        out: &mut CommandBuffer,
    ) {
        self.finish_seen(post, taa, bloom, source, [0.0; 4], out);
    }

    /// Writes camera-reprojection screen-space velocity and linear depth into
    /// [`VELOCITY_TARGET`] (`Program::MotionBlur` mode `0`). Caller may then
    /// overlay moving nodes via [`Program::Velocity`] before running
    /// [`Self::motion_blur_passes`] or TAA.
    pub fn velocity_base_pass(
        &self,
        reproject: [f32; 16],
        depth_proj: [f32; 2],
        out: &mut CommandBuffer,
    ) {
        let (w, h) = self.level_size(0);
        out.push(&Command::CreateTarget {
            id: VELOCITY_TARGET,
            width: w,
            height: h,
            format: TargetFormat::Color,
        });
        out.push(&Command::SetDepth {
            test: false,
            write: false,
        });
        out.push(&Command::SetBlend(Blend::Off));
        out.push(&Command::SetProgram(Program::MotionBlur));
        self.pass_into(Some(VELOCITY_TARGET), 0, out);
        out.push(&texture(2, SCENE_TARGET, DEPTH_ATTACHMENT));
        out.push(&Command::SetUniformMat4(Uniform::Reproject, reproject));
        out.push(&Command::SetUniformVec4(
            Uniform::CameraDof,
            [0.0, 0.0, depth_proj[0], depth_proj[1]],
        ));
        out.push(&self.params(0, [0.0, 0.0]));
        out.push(&Command::FullscreenPass(Program::MotionBlur));
    }

    /// Runs the three McGuire (2012) motion-blur passes from [`VELOCITY_TARGET`]
    /// over `source`: tile-max into [`VEL_TILE_TARGET`], 3×3 neighbourhood max
    /// into [`VEL_NEIGHBOR_TARGET`], and soft-depth gather into
    /// [`MOTION_LIT_TARGET`]. Returns [`MOTION_LIT_TARGET`].
    pub fn motion_blur_passes(
        &self,
        source: u32,
        shutter_scale: f32,
        max_blur_px: f32,
        frame_index: u32,
        out: &mut CommandBuffer,
    ) -> u32 {
        let (w, h) = self.level_size(0);
        let tw = w.div_ceil(VELOCITY_TILE_SIZE).max(1);
        let th = h.div_ceil(VELOCITY_TILE_SIZE).max(1);
        for (id, width, height) in [
            (VEL_TILE_TARGET, tw, th),
            (VEL_NEIGHBOR_TARGET, tw, th),
            (MOTION_LIT_TARGET, w, h),
        ] {
            out.push(&Command::CreateTarget {
                id,
                width,
                height,
                format: TargetFormat::Color,
            });
        }
        out.push(&Command::SetDepth {
            test: false,
            write: false,
        });
        out.push(&Command::SetBlend(Blend::Off));
        out.push(&Command::SetProgram(Program::MotionBlur));
        out.push(&Command::SetUniformVec4(
            Uniform::CameraMotion,
            [
                shutter_scale,
                max_blur_px,
                frame_index as f32,
                VELOCITY_TILE_SIZE as f32,
            ],
        ));

        // Pass 1: tile-max velocity.
        out.push(&Command::BindTarget(Some(VEL_TILE_TARGET)));
        out.push(&Command::Viewport(tw, th));
        out.push(&texture(0, VELOCITY_TARGET, 0));
        out.push(&Command::SetUniformVec4(
            Uniform::Pass,
            [1.0, 0.0, 1.0 / tw as f32, 1.0 / th as f32],
        ));
        out.push(&Command::FullscreenPass(Program::MotionBlur));

        // Pass 2: 3×3 neighbourhood max velocity.
        out.push(&Command::BindTarget(Some(VEL_NEIGHBOR_TARGET)));
        out.push(&Command::Viewport(tw, th));
        out.push(&texture(0, VEL_TILE_TARGET, 0));
        out.push(&Command::SetUniformVec4(
            Uniform::Pass,
            [2.0, 0.0, 1.0 / tw as f32, 1.0 / th as f32],
        ));
        out.push(&Command::FullscreenPass(Program::MotionBlur));

        // Pass 3: scatter-as-gather reconstruction.
        self.pass_into(Some(MOTION_LIT_TARGET), 0, out);
        out.push(&texture(0, source, 0));
        out.push(&texture(1, VELOCITY_TARGET, 0));
        out.push(&texture(2, VEL_NEIGHBOR_TARGET, 0));
        out.push(&self.params(0, [3.0, 0.0]));
        out.push(&Command::FullscreenPass(Program::MotionBlur));
        MOTION_LIT_TARGET
    }

    /// Runs the three Jimenez-style thin-lens depth-of-field passes over
    /// `source`: half-res CoC prefilter into [`DOF_HALF_TARGET`], half-res
    /// near/far bokeh gather into [`DOF_BOKEH_TARGET`], and full-res composite
    /// into [`DOF_LIT_TARGET`]. Returns [`DOF_LIT_TARGET`].
    pub fn dof_passes(&self, source: u32, dof_uniform: [f32; 4], out: &mut CommandBuffer) -> u32 {
        let (hw, hh) = self.level_size(1);
        let (w, h) = self.level_size(0);
        for (id, width, height) in [
            (DOF_HALF_TARGET, hw, hh),
            (DOF_BOKEH_TARGET, hw, hh),
            (DOF_LIT_TARGET, w, h),
        ] {
            out.push(&Command::CreateTarget {
                id,
                width,
                height,
                format: TargetFormat::Color,
            });
        }
        out.push(&Command::SetDepth {
            test: false,
            write: false,
        });
        out.push(&Command::SetBlend(Blend::Off));
        out.push(&Command::SetProgram(Program::Dof));
        out.push(&Command::SetUniformVec4(Uniform::CameraDof, dof_uniform));

        // Pass 0: half-res CoC + colour prefilter.
        self.pass_into(Some(DOF_HALF_TARGET), 1, out);
        out.push(&texture(0, source, 0));
        out.push(&texture(2, SCENE_TARGET, DEPTH_ATTACHMENT));
        out.push(&self.params(1, [0.0, 0.0]));
        out.push(&Command::FullscreenPass(Program::Dof));

        // Pass 1: half-res scatter-as-gather near/far bokeh disc.
        self.pass_into(Some(DOF_BOKEH_TARGET), 1, out);
        out.push(&texture(0, DOF_HALF_TARGET, 0));
        out.push(&self.params(1, [1.0, 0.0]));
        out.push(&Command::FullscreenPass(Program::Dof));

        // Pass 2: full-res sharp + bokeh composite.
        self.pass_into(Some(DOF_LIT_TARGET), 0, out);
        out.push(&texture(0, source, 0));
        out.push(&texture(1, DOF_BOKEH_TARGET, 0));
        out.push(&texture(2, SCENE_TARGET, DEPTH_ATTACHMENT));
        out.push(&self.params(0, [2.0, 0.0]));
        out.push(&Command::FullscreenPass(Program::Dof));
        DOF_LIT_TARGET
    }

    /// [`Self::finish_from`] with the night-vision stage's `u_vision`
    /// ([`crate::vision::uniform`]). The tone-map pass always sends it, as
    /// zeros when `post.vision` is off or the look is not filmic, so a
    /// program never keeps an earlier frame's value.
    pub fn finish_seen(
        &self,
        post: &Post,
        taa: Option<&TaaFrame>,
        bloom: bool,
        source: u32,
        vision: [f32; 4],
        out: &mut CommandBuffer,
    ) {
        self.finish_camera(
            post, taa, bloom, source, vision, [0.0; 4], [0.0; 4], false, out,
        );
    }

    /// [`Self::finish_seen`] with physical camera lens/grade uniforms
    /// (`u_cameraLens`, `u_cameraGrade`) and whether [`VELOCITY_TARGET`] was
    /// populated for TAA to share.
    #[allow(clippy::too_many_arguments)]
    pub fn finish_camera(
        &self,
        post: &Post,
        taa: Option<&TaaFrame>,
        bloom: bool,
        source: u32,
        vision: [f32; 4],
        camera_lens: [f32; 4],
        camera_grade: [f32; 4],
        has_velocity: bool,
        out: &mut CommandBuffer,
    ) {
        self.finish_camera_inner(
            post,
            taa,
            bloom,
            source,
            vision,
            camera_lens,
            camera_grade,
            None,
            has_velocity,
            out,
        );
    }

    /// [`Self::finish_camera`] with optional camera-lens rain uniform
    /// (`u_glassRain`) emitted only when `lens_rain[0] > 0`.
    #[allow(clippy::too_many_arguments)]
    pub fn finish_camera_with_weather(
        &self,
        post: &Post,
        taa: Option<&TaaFrame>,
        bloom: bool,
        source: u32,
        vision: [f32; 4],
        camera_lens: [f32; 4],
        camera_grade: [f32; 4],
        lens_rain: [f32; 4],
        has_velocity: bool,
        out: &mut CommandBuffer,
    ) {
        self.finish_camera_inner(
            post,
            taa,
            bloom,
            source,
            vision,
            camera_lens,
            camera_grade,
            (lens_rain[0] > 0.0).then_some(lens_rain),
            has_velocity,
            out,
        );
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn finish_camera_inner(
        &self,
        post: &Post,
        taa: Option<&TaaFrame>,
        bloom: bool,
        source: u32,
        vision: [f32; 4],
        camera_lens: [f32; 4],
        camera_grade: [f32; 4],
        lens_rain: Option<[f32; 4]>,
        has_velocity: bool,
        out: &mut CommandBuffer,
    ) {
        out.push(&Command::SetDepth {
            test: false,
            write: false,
        });
        out.push(&Command::SetBlend(Blend::Off));

        let light = match taa {
            Some(t) => {
                self.resolve_taa(t, source, has_velocity, out);
                t.write
            }
            None => source,
        };
        if bloom {
            self.bloom_chain(post, light, out);
        }

        // Tone map: scene × (1 − bloom) + U1, vignette, curve, grading LUT, grain.
        out.push(&Command::SetProgram(Program::Tonemap));
        self.display_pass_into(None, out);
        out.push(&texture(0, light, 0));
        let (added, weight) = if bloom {
            (texture(1, up_target(1), 0), post.bloom)
        } else {
            (texture(1, SCENE_TARGET, 1), 0.0)
        };
        out.push(&added);
        let filmic = if post.tone == Tone::Filmic { 1.0 } else { 0.0 };
        out.push(&self.display_params([weight, filmic]));
        let seen = if post.vision && post.tone == Tone::Filmic {
            vision
        } else {
            [0.0; 4]
        };
        out.push(&Command::SetUniformVec4(Uniform::Vision, seen));
        let active_cam = post.camera.enabled && post.tone == Tone::Filmic;
        out.push(&Command::SetUniformVec4(
            Uniform::CameraLens,
            if active_cam { camera_lens } else { [0.0; 4] },
        ));
        let taa_sharpen = taa.map_or(0.0, |t| {
            crate::taa::sharpen_strength_for_scale(f64::from(t.render_scale))
        });
        let grade = if active_cam {
            [
                camera_grade[0],
                camera_grade[1],
                camera_grade[2],
                if camera_grade[3] > 0.0 {
                    camera_grade[3]
                } else {
                    taa_sharpen
                },
            ]
        } else {
            [0.0, 0.0, 0.0, taa_sharpen]
        };
        out.push(&Command::SetUniformVec4(Uniform::CameraGrade, grade));
        if let Some(lr) = lens_rain {
            out.push(&Command::SetUniformVec4(Uniform::GlassRain, lr));
        }
        out.push(&Command::FullscreenPass(Program::Tonemap));

        out.push(&Command::SetDepth {
            test: true,
            write: true,
        });
    }

    /// The five down passes and four up passes from `light` (and the
    /// scene's glow) to U1.
    fn bloom_chain(&self, post: &Post, light: u32, out: &mut CommandBuffer) {
        // Down: D1 reads the scene (light × bloom + glow × glow weight),
        // every later level reads the one before at full weight.
        out.push(&Command::SetProgram(Program::BloomDown));
        for level in 1..=LEVELS {
            let (src, glow_src, glow, weights) = if level == 1 {
                (light, SCENE_TARGET, 1, [post.bloom, post.glow])
            } else {
                let d = down_target(level - 1);
                (d, d, 0, [1.0, 0.0])
            };
            self.pass_into(Some(down_target(level)), level, out);
            out.push(&texture(0, src, 0));
            out.push(&texture(1, glow_src, glow));
            out.push(&self.params(level, weights));
            out.push(&Command::FullscreenPass(Program::BloomDown));
        }

        // Up: U4 mixes D4 with D5, each U below mixes its D with the U above.
        out.push(&Command::SetProgram(Program::BloomUp));
        for level in (1..LEVELS).rev() {
            let low = if level == LEVELS - 1 {
                down_target(LEVELS)
            } else {
                up_target(level + 1)
            };
            self.pass_into(Some(up_target(level)), level, out);
            out.push(&texture(0, down_target(level), 0));
            out.push(&texture(1, low, 0));
            out.push(&self.params(level, [post.spread, 0.0]));
            out.push(&Command::FullscreenPass(Program::BloomUp));
        }
    }

    /// The TAA pass: makes both history targets (at display resolution so
    /// changing dynamic render scale never wipes history), then blends the
    /// scene (unit 0) with last frame's result (unit 1), reprojected through
    /// the scene's depth (unit 2) or shared [`VELOCITY_TARGET`] (unit 3 when
    /// `has_velocity` is set), into `taa.write`.
    fn resolve_taa(
        &self,
        taa: &TaaFrame,
        source: u32,
        has_velocity: bool,
        out: &mut CommandBuffer,
    ) {
        let (width, height) = (self.display_width, self.display_height);
        for id in HISTORY_TARGETS {
            out.push(&Command::CreateTarget {
                id,
                width,
                height,
                format: TargetFormat::Color,
            });
        }
        out.push(&Command::SetProgram(Program::Taa));
        self.display_pass_into(Some(taa.write), out);
        out.push(&texture(0, source, 0));
        out.push(&texture(1, taa.read, 0));
        out.push(&texture(2, SCENE_TARGET, DEPTH_ATTACHMENT));
        if has_velocity {
            out.push(&texture(3, VELOCITY_TARGET, 0));
        }
        let mut m = [0.0f32; 16];
        for (o, v) in m.iter_mut().zip(taa.reproject.m.iter()) {
            *o = *v as f32;
        }
        out.push(&Command::SetUniformMat4(Uniform::Reproject, m));
        out.push(&Command::SetUniformVec4(
            Uniform::CameraDof,
            [
                taa.jitter[0],
                taa.jitter[1],
                taa.depth_proj[0],
                taa.depth_proj[1],
            ],
        ));
        out.push(&self.display_params([taa.blend, if has_velocity { 1.0 } else { 0.0 }]));
        out.push(&Command::FullscreenPass(Program::Taa));
    }

    /// Binds `target` (the screen for `None`) and sets the viewport to the
    /// display size.
    fn display_pass_into(&self, target: Option<u32>, out: &mut CommandBuffer) {
        out.push(&Command::BindTarget(target));
        out.push(&Command::Viewport(self.display_width, self.display_height));
    }

    /// The `u_pass` uniform for a display-resolution pass.
    fn display_params(&self, weights: [f32; 2]) -> Command {
        Command::SetUniformVec4(
            Uniform::Pass,
            [
                weights[0],
                weights[1],
                1.0 / self.display_width as f32,
                1.0 / self.display_height as f32,
            ],
        )
    }

    /// Binds `target` (the screen for `None`) and sets the viewport to the
    /// size of `level`.
    fn pass_into(&self, target: Option<u32>, level: usize, out: &mut CommandBuffer) {
        let (w, h) = self.level_size(level);
        out.push(&Command::BindTarget(target));
        out.push(&Command::Viewport(w, h));
    }

    /// The `u_pass` uniform for a pass drawing level `level`: its two
    /// weights, then the size of one of its pixels.
    fn params(&self, level: usize, weights: [f32; 2]) -> Command {
        let (w, h) = self.level_size(level);
        Command::SetUniformVec4(
            Uniform::Pass,
            [weights[0], weights[1], 1.0 / w as f32, 1.0 / h as f32],
        )
    }
}

fn texture(unit: u32, target: u32, attachment: u32) -> Command {
    Command::BindTexture {
        unit,
        target,
        attachment,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn commands(f: impl FnOnce(&mut CommandBuffer)) -> Vec<Command> {
        let mut out = CommandBuffer::new();
        f(&mut out);
        CommandBuffer::decode(out.words()).unwrap_or_default()
    }

    /// The bloom levels halve the viewport five times, rounding down: a
    /// 1440p screen's smallest level is 80 × 45 pixels, and a tiny canvas
    /// never goes below one pixel.
    #[test]
    fn levels_halve_the_viewport() {
        let p = HdrPipeline::new(2560, 1440);
        assert_eq!(p.level_size(0), (2560, 1440));
        assert_eq!(p.level_size(1), (1280, 720));
        assert_eq!(p.level_size(5), (80, 45));
        assert_eq!(HdrPipeline::new(3, 2).level_size(5), (1, 1));
    }

    /// `begin` declares all ten targets at their sizes (the scene target
    /// with depth and a glow image, five down levels, four up levels) and
    /// points drawing at the scene; a new viewport size gives new sizes, which
    /// is all a backend needs to resize them.
    #[test]
    fn pipeline_resizes_targets_with_viewport() {
        let sizes = |w, h| -> Vec<(u32, u32, u32)> {
            commands(|o| HdrPipeline::new(w, h).begin(o))
                .iter()
                .filter_map(|c| match c {
                    Command::CreateTarget {
                        id, width, height, ..
                    } => Some((*id, *width, *height)),
                    _ => None,
                })
                .collect()
        };
        let small = sizes(640, 400);
        assert_eq!(small.len(), 10);
        assert_eq!(small[0], (SCENE_TARGET, 640, 400));
        assert_eq!(small[1], (down_target(1), 320, 200));
        assert_eq!(small[9], (up_target(4), 40, 25));
        let big = sizes(1280, 800);
        assert_eq!(big[1], (down_target(1), 640, 400));
        let begun = commands(|o| HdrPipeline::new(640, 400).begin(o));
        assert_eq!(
            &begun[10..],
            &[
                Command::BindTarget(Some(SCENE_TARGET)),
                Command::Viewport(640, 400)
            ]
        );
    }

    /// The finishing passes run in order: five downs, four ups, one tone
    /// map. Only the very last pass draws to the screen.
    #[test]
    fn finish_runs_down_up_then_tonemap() {
        let cmds = commands(|o| HdrPipeline::new(640, 400).finish(&Post::filmic(), o));
        let passes: Vec<Program> = cmds
            .iter()
            .filter_map(|c| match c {
                Command::FullscreenPass(p) => Some(*p),
                _ => None,
            })
            .collect();
        let mut want = alloc::vec![Program::BloomDown; 5];
        want.extend([Program::BloomUp; 4]);
        want.push(Program::Tonemap);
        assert_eq!(passes, want);
        let screens = cmds
            .iter()
            .filter(|c| **c == Command::BindTarget(None))
            .count();
        assert_eq!(screens, 1);
    }

    /// No pass ever reads the target it is drawing into (a GPU refuses
    /// that feedback loop): every texture a pass binds belongs to some
    /// other target.
    #[test]
    fn no_pass_reads_its_own_target() {
        let cmds = commands(|o| HdrPipeline::new(640, 400).finish(&Post::default(), o));
        let mut bound = None;
        for c in &cmds {
            match c {
                Command::BindTarget(t) => bound = *t,
                Command::BindTexture { target, .. } => assert_ne!(Some(*target), bound),
                _ => {}
            }
        }
    }

    /// The tone-map pass is told which curve to use and how much light the
    /// bloom took, and the first down pass takes exactly that much from
    /// the scene: what the bloom adds back is what it took out.
    #[test]
    fn bloom_weights_match_on_the_way_in_and_out() {
        let post = Post::filmic();
        let cmds = commands(|o| HdrPipeline::new(64, 64).finish(&post, o));
        let params: Vec<[f32; 4]> = cmds
            .iter()
            .filter_map(|c| match c {
                Command::SetUniformVec4(Uniform::Pass, v) => Some(*v),
                _ => None,
            })
            .collect();
        assert_eq!(params.len(), 10);
        assert_eq!(params[0][..2], [post.bloom, post.glow]);
        assert_eq!(params[1][..2], [1.0, 0.0]);
        assert_eq!(params[5][0], post.spread);
        assert_eq!(params[9][..2], [post.bloom, 1.0]);
        assert_eq!(params[9][2..], [1.0 / 64.0, 1.0 / 64.0]);
    }

    fn taa_frame() -> TaaFrame {
        crate::taa::TaaHistory::new().begin(&simbiguity_math::Mat4::IDENTITY, 640, 400)
    }

    fn passes(cmds: &[Command]) -> Vec<Program> {
        cmds.iter()
            .filter_map(|c| match c {
                Command::FullscreenPass(p) => Some(*p),
                _ => None,
            })
            .collect()
    }

    /// With TAA the resolve runs first, before the bloom chain and the
    /// tone map, so bloom and the screen see the steadied image instead of
    /// the raw jittered one.
    #[test]
    fn taa_pass_runs_before_bloom_and_tonemap() {
        let taa = taa_frame();
        let cmds = commands(|o| {
            HdrPipeline::new(640, 400).finish_with(&Post::filmic(), Some(&taa), true, o)
        });
        let mut want = alloc::vec![Program::Taa];
        want.extend([Program::BloomDown; 5]);
        want.extend([Program::BloomUp; 4]);
        want.push(Program::Tonemap);
        assert_eq!(passes(&cmds), want);
    }

    /// The TAA pass reads the scene (unit 0), last frame's history
    /// (unit 1) and the scene's depth (unit 2), writes the other history
    /// target, and never reads the target it writes, the feedback loop a
    /// GPU refuses. The tone map then reads the resolved history.
    #[test]
    fn taa_pass_reads_scene_history_and_depth_without_feedback() {
        let taa = taa_frame();
        let cmds = commands(|o| {
            HdrPipeline::new(640, 400).finish_with(&Post::default(), Some(&taa), false, o)
        });
        let mut bound = None;
        let mut taa_reads = Vec::new();
        let mut in_taa = false;
        for c in &cmds {
            match c {
                Command::SetProgram(p) => in_taa = *p == Program::Taa,
                Command::BindTarget(t) => bound = *t,
                Command::BindTexture {
                    unit,
                    target,
                    attachment,
                } => {
                    assert_ne!(Some(*target), bound);
                    if in_taa {
                        taa_reads.push((*unit, *target, *attachment));
                    }
                }
                _ => {}
            }
        }
        assert_eq!(
            taa_reads,
            alloc::vec![
                (0, SCENE_TARGET, 0),
                (1, taa.read, 0),
                (2, SCENE_TARGET, DEPTH_ATTACHMENT)
            ]
        );
        let tonemap_src = cmds.iter().rev().find_map(|c| match c {
            Command::BindTexture {
                unit: 0, target, ..
            } => Some(*target),
            _ => None,
        });
        assert_eq!(tonemap_src, Some(taa.write));
    }

    /// Without bloom the frame is just TAA then tone map, and the tone map
    /// adds the scene's glow image with weight 0: the resolved image goes
    /// to the screen unchanged by any bloom.
    #[test]
    fn taa_without_bloom_is_two_passes() {
        let taa = taa_frame();
        let cmds = commands(|o| {
            HdrPipeline::new(640, 400).finish_with(&Post::default(), Some(&taa), false, o)
        });
        assert_eq!(passes(&cmds), alloc::vec![Program::Taa, Program::Tonemap]);
        let last = cmds.iter().rev().find_map(|c| match c {
            Command::SetUniformVec4(Uniform::Pass, v) => Some(*v),
            _ => None,
        });
        assert_eq!(last.map(|v| v[0]), Some(0.0));
    }

    /// The reprojection matrix and blend reach the shader: the TAA pass
    /// sets `u_reproject` to the frame's matrix and the first pass weight
    /// to its blend (1 on a first frame: no history yet).
    #[test]
    fn taa_pass_sends_reprojection_and_blend() {
        let taa = taa_frame();
        let cmds = commands(|o| {
            HdrPipeline::new(64, 64).finish_with(&Post::default(), Some(&taa), false, o)
        });
        let m = cmds.iter().find_map(|c| match c {
            Command::SetUniformMat4(Uniform::Reproject, m) => Some(*m),
            _ => None,
        });
        assert_eq!(m.map(|m| m[0]), Some(taa.reproject.m[0] as f32));
        let first = cmds.iter().find_map(|c| match c {
            Command::SetUniformVec4(Uniform::Pass, v) => Some(*v),
            _ => None,
        });
        assert_eq!(first.map(|v| v[0]), Some(1.0));
    }

    /// TAA is off by default and switched on with `with_taa`, which
    /// changes nothing else about the look.
    #[test]
    fn with_taa_switches_only_taa() {
        assert!(!Post::default().taa);
        let on = Post::filmic().with_taa(true);
        assert!(on.taa);
        assert_eq!(on.with_taa(false), Post::filmic());
    }

    /// The whole air-lit frame: the march into the half-size air target,
    /// the apply into the full-size lit target, then TAA, bloom and the tone
    /// map, all reading the lit scene, in that order.
    fn air_frame() -> Vec<Command> {
        let taa = taa_frame();
        commands(|o| {
            let p = HdrPipeline::new(640, 400);
            p.air_begin(o);
            o.push(&Command::SetProgram(Program::Air));
            let lit = p.air_passes(SCENE_TARGET, o);
            p.finish_from(&Post::filmic(), Some(&taa), true, lit, o);
        })
    }

    /// The air is marched at half resolution (a quarter of the pixels,
    /// since it changes slowly across the screen), then applied at full
    /// size; both passes run before TAA, so the steadied image already
    /// has its haze.
    #[test]
    fn air_passes_run_half_size_then_full_before_taa() {
        let cmds = air_frame();
        let sizes: Vec<(u32, u32, u32)> = cmds
            .iter()
            .filter_map(|c| match c {
                Command::CreateTarget {
                    id, width, height, ..
                } if *id == AIR_TARGET || *id == AIR_LIT_TARGET => Some((*id, *width, *height)),
                _ => None,
            })
            .collect();
        assert_eq!(
            sizes,
            alloc::vec![(AIR_TARGET, 320, 200), (AIR_LIT_TARGET, 640, 400)]
        );
        let p = passes(&cmds);
        assert_eq!(&p[..3], &[Program::Air, Program::AirApply, Program::Taa]);
        assert_eq!(p.last(), Some(&Program::Tonemap));
    }

    /// The air passes never read what they write: the march reads only the
    /// scene's depth, the apply reads the scene and the air target, and TAA
    /// then reads the lit target in place of the bare scene.
    #[test]
    fn air_passes_read_without_feedback_and_feed_taa() {
        let cmds = air_frame();
        let mut bound = None;
        let mut program = None;
        let mut reads = Vec::new();
        for c in &cmds {
            match c {
                Command::SetProgram(p) => program = Some(*p),
                Command::BindTarget(t) => bound = *t,
                Command::BindTexture {
                    unit,
                    target,
                    attachment,
                } => {
                    assert_ne!(Some(*target), bound);
                    reads.push((program, *unit, *target, *attachment));
                }
                _ => {}
            }
        }
        assert_eq!(
            &reads[..5],
            &[
                (Some(Program::Air), 2, SCENE_TARGET, DEPTH_ATTACHMENT),
                (Some(Program::AirApply), 0, SCENE_TARGET, 0),
                (Some(Program::AirApply), 1, AIR_TARGET, 0),
                (Some(Program::AirApply), 2, SCENE_TARGET, DEPTH_ATTACHMENT),
                (Some(Program::Taa), 0, AIR_LIT_TARGET, 0),
            ]
        );
    }

    /// `finish_with` is `finish_from` the bare scene target: frames without
    /// air encode exactly as they did before the air existed.
    #[test]
    fn finish_with_reads_the_bare_scene() {
        let taa = taa_frame();
        let post = Post::filmic();
        let a = commands(|o| HdrPipeline::new(64, 40).finish_with(&post, Some(&taa), true, o));
        let b = commands(|o| {
            HdrPipeline::new(64, 40).finish_from(&post, Some(&taa), true, SCENE_TARGET, o)
        });
        assert_eq!(a, b);
    }

    /// The `u_vision` the tone-map pass sent in a finished frame.
    fn sent_vision(post: Post, vision: [f32; 4]) -> Vec<[f32; 4]> {
        commands(|o| {
            HdrPipeline::new(64, 40).finish_seen(&post, None, false, SCENE_TARGET, vision, o)
        })
        .iter()
        .filter_map(|c| match c {
            Command::SetUniformVec4(Uniform::Vision, v) => Some(*v),
            _ => None,
        })
        .collect()
    }

    /// Night vision is off by default, for both looks: diagrams and
    /// photographic demos must not change when the stage is added.
    #[test]
    fn vision_is_off_by_default() {
        assert!(!Post::default().vision);
        assert!(!Post::filmic().vision);
        assert!(Post::filmic().with_vision(true).vision);
    }

    /// With vision on and the filmic look, the tone-map pass sends the
    /// stage's parameters exactly once.
    #[test]
    fn tonemap_sends_the_vision_uniform_when_on() {
        let v = [2.5, 18.0, 0.0, 0.0];
        assert_eq!(sent_vision(Post::filmic().with_vision(true), v), [v]);
    }

    /// With vision off, or with the display look (which has no real units
    /// to judge darkness by), the uniform still goes out, as zeros, so the
    /// shader never keeps an earlier frame's value.
    #[test]
    fn tonemap_sends_zeros_when_vision_is_off() {
        let v = [2.5, 18.0, 0.0, 0.0];
        assert_eq!(sent_vision(Post::filmic(), v), [[0.0; 4]]);
        assert_eq!(
            sent_vision(Post::default().with_vision(true), v),
            [[0.0; 4]]
        );
    }

    /// `finish_from` is `finish_seen` with the stage off: frames that never
    /// heard of night vision encode as zeros.
    #[test]
    fn finish_from_sends_no_vision() {
        let post = Post::filmic().with_vision(true);
        let a =
            commands(|o| HdrPipeline::new(64, 40).finish_from(&post, None, true, SCENE_TARGET, o));
        let b = commands(|o| {
            HdrPipeline::new(64, 40).finish_seen(&post, None, true, SCENE_TARGET, [0.0; 4], o)
        });
        assert_eq!(a, b);
    }

    /// The screen-space indirect light needs more than colour and depth
    /// from the scene: `begin_with(true)` makes the scene target a
    /// `GiScene` target (with surface and diffuse-indirect images), and
    /// plain `begin` is exactly `begin_with(false)`.
    #[test]
    fn begin_with_gi_makes_a_gi_scene_target() {
        let scene_format = |gi| {
            commands(|o| HdrPipeline::new(64, 40).begin_with(gi, o))
                .into_iter()
                .find_map(|c| match c {
                    Command::CreateTarget { id, format, .. } if id == SCENE_TARGET => Some(format),
                    _ => None,
                })
        };
        assert_eq!(scene_format(true), Some(TargetFormat::GiScene));
        assert_eq!(scene_format(false), Some(TargetFormat::Scene));
        assert_eq!(
            commands(|o| HdrPipeline::new(64, 40).begin(o)),
            commands(|o| HdrPipeline::new(64, 40).begin_with(false, o))
        );
    }

    /// Occlusion is worked out from depth alone into its own full-size
    /// target; the indirect light pass then reads the scene's light,
    /// surface, depth, that occlusion and the diffuse indirect light, on
    /// units 0 to 4, and writes the lit result into `GI_LIT_TARGET`.
    #[test]
    fn gi_passes_wire_their_inputs() {
        let mut lit = 0;
        let cmds = commands(|o| {
            let p = HdrPipeline::new(64, 40);
            p.gi_begin(o);
            p.gtao_pass(o);
            lit = p.gi_passes(o);
        });
        assert_eq!(lit, GI_LIT_TARGET);
        let made: Vec<u32> = cmds
            .iter()
            .filter_map(|c| match c {
                Command::CreateTarget {
                    id,
                    width: 64,
                    height: 40,
                    ..
                } => Some(*id),
                _ => None,
            })
            .collect();
        assert_eq!(made, alloc::vec![AO_TARGET, GI_LIT_TARGET]);
        let bound: Vec<(u32, u32, u32)> = cmds
            .iter()
            .filter_map(|c| match c {
                Command::BindTexture {
                    unit,
                    target,
                    attachment,
                } => Some((*unit, *target, *attachment)),
                _ => None,
            })
            .collect();
        assert_eq!(
            bound,
            alloc::vec![
                (2, SCENE_TARGET, DEPTH_ATTACHMENT),
                (0, SCENE_TARGET, 0),
                (1, SCENE_TARGET, SURFACE_ATTACHMENT),
                (2, SCENE_TARGET, DEPTH_ATTACHMENT),
                (3, AO_TARGET, 0),
                (4, SCENE_TARGET, INDIRECT_ATTACHMENT),
            ]
        );
    }

    /// After the indirect light, the air applies over `GI_LIT_TARGET`
    /// rather than the bare scene, so the haze sits on top of the bounce
    /// light instead of replacing it.
    #[test]
    fn air_applies_over_the_given_source() {
        let cmds = commands(|o| {
            HdrPipeline::new(64, 40).air_passes(GI_LIT_TARGET, o);
        });
        assert!(cmds.contains(&Command::BindTexture {
            unit: 0,
            target: GI_LIT_TARGET,
            attachment: 0,
        }));
    }

    /// `prepare_transmission` builds the opaque copy, mip chain, and front-culled
    /// thickness target; `begin_transmission_draw` restores back-culling and binds
    /// all five transmission textures back onto `SCENE_TARGET`.
    #[test]
    fn transmission_passes_create_targets_and_bind_textures() {
        let pipe = HdrPipeline::new(64, 40);
        let prep = commands(|o| pipe.prepare_transmission(o));
        assert!(prep.contains(&Command::BindTarget(Some(THICKNESS_TARGET))));
        assert!(prep.contains(&Command::SetCull(Cull::Front)));
        let draw = commands(|o| pipe.begin_transmission_draw(o));
        assert!(draw.contains(&Command::SetCull(Cull::Back)));
        assert!(draw.contains(&Command::BindTarget(Some(SCENE_TARGET))));
        assert!(draw.contains(&Command::BindTexture {
            unit: 0,
            target: OPAQUE_BG_TARGET,
            attachment: 0,
        }));
        assert!(draw.contains(&Command::BindTexture {
            unit: 3,
            target: THICKNESS_TARGET,
            attachment: 0,
        }));
    }

    /// `prepare_sss_thickness` creates and binds the front-culled back-face
    /// depth target, `begin_sss_scene` restores back-culling onto `SCENE_TARGET`
    /// with the thickness texture bound on unit 4, `sss_passes` runs the two
    /// separable `Program::Sss` passes returning `SSS_LIT_TARGET`, and
    /// `prepare_transmission_from` copies from that SSS-lit target into the
    /// transmission background pyramid.
    #[test]
    fn sss_pipeline_helpers_bind_thickness_scene_and_transmission_source() {
        let pipe = HdrPipeline::new(64, 40);
        let thick = commands(|o| pipe.prepare_sss_thickness(o));
        assert!(thick.contains(&Command::BindTarget(Some(THICKNESS_TARGET))));
        assert!(thick.contains(&Command::SetCull(Cull::Front)));

        let scene_cmds = commands(|o| pipe.begin_sss_scene(o));
        assert!(scene_cmds.contains(&Command::SetCull(Cull::Back)));
        assert!(scene_cmds.contains(&Command::BindTarget(Some(SCENE_TARGET))));
        assert!(scene_cmds.contains(&Command::Viewport(64, 40)));

        let mut sss_target = 0;
        let sss_cmds = commands(|o| {
            sss_target = pipe.sss_passes(320.0, true, o);
        });
        assert_eq!(sss_target, SSS_LIT_TARGET);
        assert_eq!(passes(&sss_cmds), alloc::vec![Program::Sss, Program::Sss]);

        let tx_from = commands(|o| pipe.prepare_transmission_from(sss_target, o));
        assert!(tx_from.contains(&Command::BindTexture {
            unit: 0,
            target: SSS_LIT_TARGET,
            attachment: 0,
        }));
        assert!(tx_from.contains(&Command::BindTarget(Some(THICKNESS_TARGET))));
    }

    /// `cloud_shadow_begin`/`cloud_shadow_pass` create the 128² cloud shadow map,
    /// `clouds_begin`/`clouds_march_pass` create half-res ping-pong cloud targets
    /// (`CLOUD_TARGET` and `CLOUD_HISTORY_TARGET`), `clouds_march_pass_temporal`
    /// reads history from `cloud_frame.read` and writes `cloud_frame.write`, and
    /// `clouds_apply_pass`/`clouds_apply_pass_from` composite at full resolution
    /// into `CLOUD_LIT_TARGET` without reading any target it writes.
    #[test]
    fn cloud_pipeline_passes_wire_targets_without_feedback() {
        let pipe = HdrPipeline::new(640, 400);
        let mut lit = 0;
        let mut hist = crate::clouds::CloudHistory::new();
        let vp = simbiguity_math::Mat4::IDENTITY;
        let cf0 = hist.begin(&vp, 320, 200);
        let cf1 = hist.begin(&vp, 320, 200);
        let cmds = commands(|o| {
            pipe.cloud_shadow_begin(o);
            o.push(&Command::SetProgram(Program::CloudShadow));
            pipe.cloud_shadow_pass(o);
            pipe.clouds_begin(o);
            o.push(&Command::SetProgram(Program::Clouds));
            pipe.clouds_march_pass(0.25, o);
            pipe.clouds_march_pass_temporal(&cf0, [0.0; 16], o);
            pipe.clouds_march_pass_temporal(&cf1, [0.0; 16], o);
            o.push(&Command::SetProgram(Program::CloudApply));
            let lit0 = pipe.clouds_apply_pass(SCENE_TARGET, o);
            assert_eq!(lit0, CLOUD_LIT_TARGET);
            lit = pipe.clouds_apply_pass_from(SCENE_TARGET, cf1.write, o);
        });
        assert_eq!(lit, CLOUD_LIT_TARGET);
        assert_eq!(
            passes(&cmds),
            alloc::vec![
                Program::CloudShadow,
                Program::Clouds,
                Program::Clouds,
                Program::Clouds,
                Program::CloudApply,
                Program::CloudApply,
            ]
        );
        assert!(cmds.contains(&Command::CreateTarget {
            id: CLOUD_SHADOW_TARGET,
            width: CLOUD_SHADOW_SIZE,
            height: CLOUD_SHADOW_SIZE,
            format: TargetFormat::Color,
        }));
        for id in [CLOUD_TARGET, CLOUD_HISTORY_TARGET] {
            assert!(cmds.contains(&Command::CreateTarget {
                id,
                width: 320,
                height: 200,
                format: TargetFormat::Color,
            }));
        }
        assert!(cmds.contains(&Command::CreateTarget {
            id: CLOUD_LIT_TARGET,
            width: 640,
            height: 400,
            format: TargetFormat::Color,
        }));
        let mut bound = None;
        for c in &cmds {
            match c {
                Command::BindTarget(t) => bound = *t,
                Command::BindTexture { target, .. } => assert_ne!(Some(*target), bound),
                _ => {}
            }
        }
    }

    /// `air_march_pass` runs the half-res `Program::Air` froxel march into
    /// `AIR_TARGET` reading scene depth, and `air_apply_pass` composites
    /// `source`, `AIR_TARGET`, and scene depth into `AIR_LIT_TARGET` without
    /// read/write feedback.
    #[test]
    fn air_march_and_apply_passes_bind_scene_depth_without_feedback() {
        let pipe = HdrPipeline::new(640, 400);
        let mut lit = 0;
        let cmds = commands(|o| {
            o.push(&Command::SetProgram(Program::Air));
            pipe.air_march_pass(o);
            o.push(&Command::SetProgram(Program::AirApply));
            lit = pipe.air_apply_pass(SCENE_TARGET, o);
        });
        assert_eq!(lit, AIR_LIT_TARGET);
        assert_eq!(passes(&cmds), alloc::vec![Program::Air, Program::AirApply]);
        assert!(cmds.contains(&Command::BindTexture {
            unit: 2,
            target: SCENE_TARGET,
            attachment: DEPTH_ATTACHMENT,
        }));
        assert!(cmds.contains(&Command::BindTexture {
            unit: 1,
            target: AIR_TARGET,
            attachment: 0,
        }));
        let mut bound = None;
        for c in &cmds {
            match c {
                Command::BindTarget(t) => bound = *t,
                Command::BindTexture { target, .. } => assert_ne!(Some(*target), bound),
                _ => {}
            }
        }
    }

    /// `set_render_scale` scales internal render dimensions while keeping display dimensions fixed.
    #[test]
    fn set_render_scale_scales_internal_dimensions_and_keeps_display() {
        let mut pipe = HdrPipeline::new(1280, 720);
        pipe.set_render_scale(0.5);
        assert_eq!((pipe.width, pipe.height), (640, 360));
        assert_eq!((pipe.display_width, pipe.display_height), (1280, 720));
        pipe.set_render_scale(1.0);
        assert_eq!((pipe.width, pipe.height), (1280, 720));
    }

    /// The physical-camera velocity, motion-blur, and depth-of-field passes
    /// allocate half-resolution DOF targets and tiled velocity targets, emit
    /// passes in order, never read the target they write, and zero camera lens
    /// uniforms when `CameraPost::enabled` is false.
    #[test]
    fn dof_and_motion_blur_passes_wire_targets_without_feedback() {
        let pipe = HdrPipeline::new(640, 400);
        let mut post = Post::filmic();
        post.camera.enabled = true;
        let taa = taa_frame();
        let mut lit = SCENE_TARGET;
        let cmds = commands(|o| {
            pipe.velocity_base_pass(
                [
                    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
                ],
                [1.0, 0.1],
                o,
            );
            lit = pipe.motion_blur_passes(lit, 1.0, 28.0, 3, o);
            lit = pipe.dof_passes(lit, [2.0, 12.0, 1.0, 0.1], o);
            pipe.finish_camera(
                &post,
                Some(&taa),
                true,
                lit,
                [0.0; 4],
                [0.5, 0.2, 0.04, 3.0],
                [0.001, 1.0, 1.6, 0.0],
                true,
                o,
            );
        });
        assert_eq!(lit, DOF_LIT_TARGET);
        let p = passes(&cmds);
        assert_eq!(
            &p[..8],
            &[
                Program::MotionBlur,
                Program::MotionBlur,
                Program::MotionBlur,
                Program::MotionBlur,
                Program::Dof,
                Program::Dof,
                Program::Dof,
                Program::Taa,
            ]
        );
        assert_eq!(p.last(), Some(&Program::Tonemap));
        assert!(cmds.contains(&Command::CreateTarget {
            id: DOF_HALF_TARGET,
            width: 320,
            height: 200,
            format: TargetFormat::Color,
        }));
        let mut bound = None;
        for c in &cmds {
            match c {
                Command::BindTarget(t) => bound = *t,
                Command::BindTexture { target, .. } => assert_ne!(Some(*target), bound),
                _ => {}
            }
        }

        // Disabled physical camera zeroes CameraLens and CameraGrade uniforms.
        let mut off_post = Post::filmic();
        off_post.camera.enabled = false;
        let off_cmds = commands(|o| {
            pipe.finish_camera(
                &off_post,
                None,
                false,
                SCENE_TARGET,
                [0.0; 4],
                [0.5, 0.2, 0.04, 3.0],
                [0.001, 1.0, 1.6, 0.0],
                false,
                o,
            );
        });
        assert!(off_cmds.contains(&Command::SetUniformVec4(Uniform::CameraLens, [0.0; 4])));
        assert!(off_cmds.contains(&Command::SetUniformVec4(Uniform::CameraGrade, [0.0; 4])));
    }

    /// Advisory plan acceptance value (`dof_and_blur_cost_1080p`): encoding the
    /// full 1080p velocity, McGuire motion blur, Jimenez DOF, and
    /// physical-camera composite passes stays within a machine-independent
    /// same-run ratio against the reference work loop (replacing the previous
    /// fixed 2.5 ms wall-clock budget).
    #[test]
    fn dof_and_blur_cost_1080p() {
        let pipe = HdrPipeline::new(1920, 1080);
        let mut post = Post::filmic();
        post.camera.enabled = true;
        let mut out = CommandBuffer::new();
        let identity = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ];
        let iters = 1_600u32;
        const REF_ITERS: u32 = 500_000;
        const MAX_RATIO: f64 = 3.5;
        let measurement = simbiguity_core::timing::measure_interleaved_ratio(
            7,
            || {
                for i in 0..iters {
                    out.clear();
                    pipe.velocity_base_pass(identity, [1.0, 0.1], &mut out);
                    let after_mb = pipe.motion_blur_passes(SCENE_TARGET, 1.0, 28.0, i, &mut out);
                    let after_dof = pipe.dof_passes(after_mb, [2.0, 18.0, 1.0, 0.1], &mut out);
                    pipe.finish_camera(
                        &post,
                        None,
                        true,
                        after_dof,
                        [0.0; 4],
                        [0.5, 0.2, 0.05, i as f32],
                        [0.001, 1.0, 16.0 / 9.0, 0.0],
                        true,
                        &mut out,
                    );
                }
            },
            || {
                let _ = simbiguity_core::timing::reference_work_loop(REF_ITERS);
            },
        );
        if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
            &measurement,
            MAX_RATIO,
            cfg!(not(coverage)),
            "dof_and_blur_cost_1080p",
        ) {
            panic!("{msg}");
        }
    }

    /// Verifies `finish_camera_with_weather` omits `Uniform::GlassRain` when
    /// lens rain is zero and emits it with the supplied vector when active.
    #[test]
    fn finish_camera_with_weather_emits_lens_rain_only_when_active() {
        let pipe = HdrPipeline::new(640, 400);
        let post = Post::filmic();

        let mut dry = CommandBuffer::new();
        pipe.finish_camera_with_weather(
            &post,
            None,
            false,
            SCENE_TARGET,
            [0.0; 4],
            [0.0; 4],
            [0.0; 4],
            [0.0; 4],
            false,
            &mut dry,
        );
        let dry_cmds = CommandBuffer::decode(dry.words()).expect("dry pipeline decodes");
        assert!(!dry_cmds
            .iter()
            .any(|c| matches!(c, Command::SetUniformVec4(Uniform::GlassRain, _))));

        let rain = [0.45, 2.25, 0.15, 1.0];
        let mut wet = CommandBuffer::new();
        pipe.finish_camera_with_weather(
            &post,
            None,
            false,
            SCENE_TARGET,
            [0.0; 4],
            [0.0; 4],
            [0.0; 4],
            rain,
            false,
            &mut wet,
        );
        let wet_cmds = CommandBuffer::decode(wet.words()).expect("wet pipeline decodes");
        assert!(wet_cmds
            .iter()
            .any(|c| matches!(c, Command::SetUniformVec4(Uniform::GlassRain, v) if *v == rain)));
    }
}
