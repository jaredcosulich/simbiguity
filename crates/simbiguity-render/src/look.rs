//! Realistic by default: one look every 3D demo uses.
//!
//! Previously each rendering feature — shadow maps, irradiance probes,
//! screen-space ambient occlusion and reflections, temporal anti-aliasing,
//! filmic tone mapping, bloom, auto-exposure and dynamic resolution — had to
//! be hand-assembled by each demo. [`Look`] bundles them into one default
//! preset:
//!
//! - [`Look::realistic`] switches every effect on: every light casts a shadow
//!   (within the per-frame shadow-atlas budget), probes are placed
//!   automatically from the scene or portal room bounds, GTAO, SSR, TAA, bloom
//!   and filmic tone mapping are active, and auto-exposure and dynamic
//!   resolution follow the scene.
//! - [`Look::teaching`] starts from the same realistic baseline and lets a
//!   teaching demo switch individual effects *off* (via [`LookFlags`]) to show
//!   the before/after difference, instead of being the only place an effect is
//!   ever *on*.

use simbiguity_math::Vec3;

use crate::device_tier::{settings as tier_settings, DeviceTier};
use crate::eye::AutoExposure;
use crate::frame::gi::ensure_auto_probes;
use crate::physical_camera::ExposureMode;
use crate::pipeline::{CameraPost, HdrPipeline, Post, Tone};
use crate::portals::Level;
use crate::scene::Scene;
use crate::screen_gi::ScreenGi;
use crate::shadow::Shadow;
use crate::shadow_pass::ShadowBudget;
use crate::taa::{RenderScaleConfig, RenderScaleGovernor};

/// Default physical radius (metres) for point/spot shadow penumbrae (a 60 W bulb).
pub const DEFAULT_LIGHT_SIZE: f64 = 0.03;

/// Which realistic effects a [`Look`] switches on.
///
/// Start from [`LookFlags::ALL`] and turn individual effects off with
/// `without_*` for teaching comparisons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LookFlags {
    /// Shadow maps for scene lights (budgeted by [`ShadowBudget`]).
    pub shadows: bool,
    /// Automatic irradiance probes for diffuse bounce light.
    pub probes: bool,
    /// Ground-truth screen-space ambient occlusion (GTAO).
    pub ao: bool,
    /// Screen-space reflections (SSR).
    pub reflections: bool,
    /// Short screen-space ray-marched contact shadows grounding objects.
    pub contact_shadows: bool,
    /// Temporal anti-aliasing (TAA) and upsampling.
    pub taa: bool,
    /// Energy-preserving dual-filter lens bloom.
    pub bloom: bool,
    /// Filmic tone mapping (AgX-style curve) in physical light units.
    pub filmic: bool,
    /// Histogram-driven camera auto-exposure ([`AutoExposure`]).
    pub auto_exposure: bool,
    /// Frame-time-driven dynamic resolution ([`RenderScaleGovernor`]).
    pub dynamic_resolution: bool,
    /// Physical camera lens & sensor effects (depth of field, motion blur,
    /// vignetting, grain and grading LUT) with tasteful defaults.
    pub camera_effects: bool,
    /// Volumetric light in the air (froxel shafts, fog and aerial perspective).
    pub air: bool,
}

impl LookFlags {
    /// Every realistic effect switched on.
    pub const ALL: LookFlags = LookFlags {
        shadows: true,
        probes: true,
        ao: true,
        reflections: true,
        contact_shadows: true,
        taa: true,
        bloom: true,
        filmic: true,
        auto_exposure: true,
        dynamic_resolution: true,
        camera_effects: true,
        air: true,
    };

    /// Every optional effect switched off (filmic tone mapping still controllable).
    pub const NONE: LookFlags = LookFlags {
        shadows: false,
        probes: false,
        ao: false,
        reflections: false,
        contact_shadows: false,
        taa: false,
        bloom: false,
        filmic: false,
        auto_exposure: false,
        dynamic_resolution: false,
        camera_effects: false,
        air: false,
    };

    /// Returns a copy with shadow maps set to `on`.
    pub const fn with_shadows(mut self, on: bool) -> LookFlags {
        self.shadows = on;
        self
    }

    /// Returns a copy with shadow maps switched off.
    pub const fn without_shadows(self) -> LookFlags {
        self.with_shadows(false)
    }

    /// Returns a copy with irradiance probes set to `on`.
    pub const fn with_probes(mut self, on: bool) -> LookFlags {
        self.probes = on;
        self
    }

    /// Returns a copy with irradiance probes switched off.
    pub const fn without_probes(self) -> LookFlags {
        self.with_probes(false)
    }

    /// Returns a copy with screen-space ambient occlusion set to `on`.
    pub const fn with_ao(mut self, on: bool) -> LookFlags {
        self.ao = on;
        self
    }

    /// Returns a copy with screen-space ambient occlusion switched off.
    pub const fn without_ao(self) -> LookFlags {
        self.with_ao(false)
    }

    /// Returns a copy with screen-space reflections set to `on`.
    pub const fn with_reflections(mut self, on: bool) -> LookFlags {
        self.reflections = on;
        self
    }

    /// Returns a copy with screen-space reflections switched off.
    pub const fn without_reflections(self) -> LookFlags {
        self.with_reflections(false)
    }

    /// Returns a copy with screen-space contact shadows set to `on`.
    pub const fn with_contact_shadows(mut self, on: bool) -> LookFlags {
        self.contact_shadows = on;
        self
    }

    /// Returns a copy with screen-space contact shadows switched off.
    pub const fn without_contact_shadows(self) -> LookFlags {
        self.with_contact_shadows(false)
    }

    /// Returns a copy with temporal anti-aliasing set to `on`.
    pub const fn with_taa(mut self, on: bool) -> LookFlags {
        self.taa = on;
        self
    }

    /// Returns a copy with temporal anti-aliasing switched off.
    pub const fn without_taa(self) -> LookFlags {
        self.with_taa(false)
    }

    /// Returns a copy with lens bloom set to `on`.
    pub const fn with_bloom(mut self, on: bool) -> LookFlags {
        self.bloom = on;
        self
    }

    /// Returns a copy with lens bloom switched off.
    pub const fn without_bloom(self) -> LookFlags {
        self.with_bloom(false)
    }

    /// Returns a copy with filmic tone mapping set to `on`.
    pub const fn with_filmic(mut self, on: bool) -> LookFlags {
        self.filmic = on;
        self
    }

    /// Returns a copy with filmic tone mapping switched off.
    pub const fn without_filmic(self) -> LookFlags {
        self.with_filmic(false)
    }

    /// Returns a copy with auto-exposure set to `on`.
    pub const fn with_auto_exposure(mut self, on: bool) -> LookFlags {
        self.auto_exposure = on;
        self
    }

    /// Returns a copy with auto-exposure switched off.
    pub const fn without_auto_exposure(self) -> LookFlags {
        self.with_auto_exposure(false)
    }

    /// Returns a copy with dynamic resolution set to `on`.
    pub const fn with_dynamic_resolution(mut self, on: bool) -> LookFlags {
        self.dynamic_resolution = on;
        self
    }

    /// Returns a copy with dynamic resolution switched off.
    pub const fn without_dynamic_resolution(self) -> LookFlags {
        self.with_dynamic_resolution(false)
    }

    /// Returns a copy with physical camera effects set to `on`.
    pub const fn with_camera_effects(mut self, on: bool) -> LookFlags {
        self.camera_effects = on;
        self
    }

    /// Returns a copy with physical camera effects switched off.
    pub const fn without_camera_effects(self) -> LookFlags {
        self.with_camera_effects(false)
    }

    /// Returns a copy with volumetric air set to `on`.
    pub const fn with_air(mut self, on: bool) -> LookFlags {
        self.air = on;
        self
    }

    /// Returns a copy with volumetric air switched off.
    pub const fn without_air(self) -> LookFlags {
        self.with_air(false)
    }
}

impl Default for LookFlags {
    fn default() -> LookFlags {
        LookFlags::ALL
    }
}

/// One frame look shared by every 3D scene: shadows, bounce probes, screen-space
/// AO/reflections, TAA, bloom, filmic tone mapping, auto-exposure, and dynamic
/// resolution.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Which effects are switched on.
    pub flags: LookFlags,
    /// Base post-processing parameters (filmic tone curve, bloom, TAA).
    pub post: Post,
    /// Base screen-space indirect light parameters (GTAO radius, SSR reach).
    pub screen_gi: ScreenGi,
    /// Default physical radius (metres) assigned to point/spot lights when
    /// populating shadow entries automatically.
    pub shadow_size: f64,
    /// Per-frame shadow-atlas slot and texel budget.
    pub shadow_budget: ShadowBudget,
    /// Histogram-driven auto-exposure state.
    pub auto_exposure: AutoExposure,
    /// Frame-time-driven dynamic-resolution governor.
    pub governor: RenderScaleGovernor,
}

impl Default for Look {
    fn default() -> Look {
        Look::realistic()
    }
}

impl Look {
    /// The default realistic look every 3D demo uses: shadows for all lights
    /// within budget, automatic irradiance probes, GTAO, SSR, TAA, bloom,
    /// filmic tone mapping, auto-exposure, and dynamic resolution.
    #[inline(never)]
    pub fn realistic() -> Look {
        Look::teaching(LookFlags::ALL)
    }

    /// Starts from the realistic baseline with the given [`LookFlags`], so a
    /// teaching demo can turn individual effects off for a before/after
    /// comparison.
    #[inline(never)]
    pub fn teaching(flags: LookFlags) -> Look {
        let mut post = if flags.filmic {
            Post::filmic()
        } else {
            Post::default()
        };
        if !flags.bloom {
            post.bloom = 0.0;
            post.glow = 0.0;
        }
        post.taa = flags.taa;
        post.air = flags.air;
        if flags.filmic && flags.camera_effects {
            post.camera = CameraPost::realistic();
        }

        let mut screen_gi = ScreenGi::on();
        screen_gi.ao = flags.ao;
        screen_gi.reflections = flags.reflections;
        screen_gi.contact_shadows = flags.contact_shadows;

        Look {
            flags,
            post,
            screen_gi,
            shadow_size: DEFAULT_LIGHT_SIZE,
            shadow_budget: ShadowBudget::default(),
            auto_exposure: AutoExposure::default(),
            governor: RenderScaleGovernor::default(),
        }
    }

    /// Configures a starting [`AutoExposure`] state (e.g. from the scene's
    /// initial EV₁₀₀).
    pub fn with_auto_exposure(mut self, auto_exposure: AutoExposure) -> Look {
        self.auto_exposure = auto_exposure;
        self
    }

    /// Overrides the dynamic-resolution render scale (clamped to the
    /// governor's `[min_scale, max_scale]`).
    pub fn with_render_scale(mut self, scale: f64) -> Look {
        self.governor.set_scale(scale);
        self
    }

    /// Adapts this look's dynamic-resolution governor bounds to `tier`.
    ///
    /// [`DeviceTier::Desktop`] returns `self` unchanged so today's desktop
    /// picture stays bit-identical. [`DeviceTier::Laptop`] and
    /// [`DeviceTier::Phone`] rebuild `governor` with the tier's `min_scale`
    /// and `max_scale` so rendering starts at the tier's ceiling while
    /// leaving `shadow_budget`, `flags`, and `post` untouched.
    pub fn for_tier(mut self, tier: DeviceTier) -> Look {
        if tier == DeviceTier::Desktop {
            return self;
        }
        let s = tier_settings(tier);
        self.governor = RenderScaleGovernor::new(RenderScaleConfig {
            min_scale: s.min_scale,
            max_scale: s.max_scale,
            ..RenderScaleConfig::default()
        });
        self
    }

    /// Applies this look to `scene` and `pipeline`:
    ///
    /// - sets `scene.post` (filmic tone mapping, bloom, TAA, preserving `vision`);
    /// - sets `scene.screen_gi` (GTAO and SSR);
    /// - ensures every light in `scene.lights` has a [`Shadow`] entry when
    ///   `flags.shadows` is set (preserving any light-specific shadow sizes
    ///   already configured), or clears `scene.shadows` when off;
    /// - places automatic irradiance probes via [`crate::Probes::auto_for`] when
    ///   `flags.probes` is set and `scene.probes` is `None`, or clears probes
    ///   when off;
    /// - updates `scene.render_scale` and `pipeline` dimensions from the
    ///   dynamic-resolution governor.
    pub fn apply(&self, scene: &mut Scene, pipeline: &mut HdrPipeline) {
        self.apply_core(scene, None, pipeline);
    }

    /// Like [`Self::apply`], placing automatic probes from portal room bounds
    /// ([`crate::Probes::auto_for_level`]) when `level` has cells.
    pub fn apply_with_level(&self, scene: &mut Scene, level: &Level, pipeline: &mut HdrPipeline) {
        self.apply_core(scene, Some(level), pipeline);
    }

    /// Convenience wrapper around [`Self::apply`] for scene builders that do
    /// not yet have a viewport-sized [`HdrPipeline`].
    #[inline(never)]
    pub fn apply_to_scene(&self, scene: &mut Scene) {
        let mut pipeline = HdrPipeline::new(1, 1);
        self.apply(scene, &mut pipeline);
    }

    /// Convenience wrapper around [`Self::apply_with_level`] for portal-based
    /// scene builders.
    pub fn apply_to_scene_with_level(&self, scene: &mut Scene, level: &Level) {
        let mut pipeline = HdrPipeline::new(1, 1);
        self.apply_with_level(scene, level, &mut pipeline);
    }

    #[inline(never)]
    fn apply_core(&self, scene: &mut Scene, level: Option<&Level>, pipeline: &mut HdrPipeline) {
        let keep_vision = scene.post.vision;
        let mut post = self.post;
        post.tone = if self.flags.filmic {
            Tone::Filmic
        } else {
            Tone::Display
        };
        if !self.flags.bloom {
            post.bloom = 0.0;
            post.glow = 0.0;
        }
        post.taa = self.flags.taa;
        post.air = self.flags.air;
        post.vision = keep_vision || self.post.vision;
        if !self.flags.filmic || !self.flags.camera_effects {
            post.camera = CameraPost::off();
        }
        scene.post = post;

        scene.screen_gi = ScreenGi {
            ao: self.flags.ao && self.screen_gi.ao,
            reflections: self.flags.reflections && self.screen_gi.reflections,
            contact_shadows: self.flags.contact_shadows && self.screen_gi.contact_shadows,
            ao_radius: self.screen_gi.ao_radius,
            reflection_distance: self.screen_gi.reflection_distance,
            contact_shadow_distance: self.screen_gi.contact_shadow_distance,
        };

        if self.flags.shadows {
            for (idx, light) in scene.lights.iter().enumerate() {
                if scene.shadows.iter().any(|sh| sh.light == idx) {
                    continue;
                }
                let size = light.shadow_size(self.shadow_size);
                scene.shadows.push(Shadow { light: idx, size });
            }
        } else {
            scene.shadows.clear();
        }

        let outdoor_sky = scene.sky_ibl.as_ref().is_some_and(|ibl| ibl.outdoor);
        if self.flags.probes && !outdoor_sky {
            ensure_auto_probes(scene, level);
        } else if !self.flags.probes {
            scene.probes = None;
            #[cfg(feature = "reflection-probes")]
            {
                scene.reflection_probes = None;
            }
        }

        let scale = if self.flags.dynamic_resolution {
            self.governor.scale()
        } else {
            1.0
        };
        scene.render_scale = scale;
        pipeline.set_render_scale(scale);
    }

    /// Advances auto-exposure from `scene` around `eye` by `dt` seconds and
    /// writes the adapted EV₁₀₀ into `scene.ev100` (when `flags.auto_exposure`
    /// is set). When `flags.camera_effects` is set and the camera lens is in
    /// [`ExposureMode::AperturePriority`], meters shutter time and ISO into
    /// `scene.post.camera.lens`. Returns the active EV₁₀₀.
    #[inline(never)]
    pub fn step_exposure(&mut self, scene: &mut Scene, eye: Vec3, dt: f64) -> f64 {
        if !self.flags.auto_exposure {
            return scene.ev100;
        }
        let ev = self.auto_exposure.step_scene(scene, eye, dt);
        scene.ev100 = ev;
        if self.flags.camera_effects
            && scene.post.camera.lens.exposure_mode == ExposureMode::AperturePriority
        {
            scene.post.camera.lens.meter(ev);
        }
        ev
    }

    /// The scene luminance the camera's eye is currently adapted to, cd/m².
    pub fn adaptation_luminance(&self) -> f64 {
        self.auto_exposure.adaptation_luminance()
    }

    /// The active EV₁₀₀ implied by the eye's current adaptation state.
    pub fn ev100(&self) -> f64 {
        self.auto_exposure.ev100()
    }

    /// Advances the dynamic-resolution governor with the latest measured frame
    /// timings (`cost_ms`, optional `interval_ms`, optional `gpu_ms` from
    /// `EXT_disjoint_timer_query`) and updates `scene.render_scale`.
    pub fn step_resolution(
        &mut self,
        scene: &mut Scene,
        cost_ms: f64,
        interval_ms: Option<f64>,
        gpu_ms: Option<f64>,
    ) -> f64 {
        if !self.flags.dynamic_resolution {
            scene.render_scale = 1.0;
            return 1.0;
        }
        let scale = self.governor.step(cost_ms, interval_ms, gpu_ms);
        scene.render_scale = scale;
        scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::scene::{LightSource, Material};
    use crate::shadow::SUN_ANGULAR_RADIUS;
    use simbiguity_math::Mat4;

    fn sample_scene() -> Scene {
        let mut s = Scene::new();
        s.ambient_lux = 15.0;
        let m = s.add_mesh(Mesh::cuboid(Vec3::new(4.0, 3.0, 4.0)));
        s.add_node(
            m,
            Mat4::translation(Vec3::new(0.0, 1.5, 0.0)),
            Material::pbr([0.7, 0.65, 0.6], 0.7, 0.0),
        );
        s.lights.push(LightSource::Sun {
            direction: Vec3::new(0.4, 0.8, 0.4),
            lux: 40_000.0,
            color: [1.0, 0.98, 0.95],
        });
        s.lights.push(LightSource::Point {
            position: Vec3::new(0.0, 2.5, 0.0),
            lumens: 1000.0,
            range: 10.0,
            color: [1.0, 0.9, 0.75],
        });
        s
    }

    /// `Look::realistic` switches on every effect: shadows, probes, GTAO,
    /// SSR, TAA, bloom, filmic tone mapping, auto-exposure and dynamic
    /// resolution.
    #[test]
    fn look_realistic_enables_all_effects() {
        let look = Look::realistic();
        assert_eq!(look.flags, LookFlags::ALL);
        assert_eq!(look.post.tone, Tone::Filmic);
        assert!(look.post.taa);
        assert!(look.post.bloom > 0.0);
        assert!(look.screen_gi.ao);
        assert!(look.screen_gi.reflections);
    }

    /// `Look::teaching` starts from the realistic baseline and lets a demo
    /// disable individual effects without affecting the rest.
    #[test]
    fn look_teaching_opt_outs_disable_only_requested_effects() {
        let flags = LookFlags::ALL
            .without_probes()
            .without_bloom()
            .without_reflections();
        let look = Look::teaching(flags);
        assert!(look.flags.shadows);
        assert!(!look.flags.probes);
        assert!(look.flags.ao);
        assert!(!look.flags.reflections);
        assert_eq!(look.post.bloom, 0.0);
        assert_eq!(look.post.glow, 0.0);
        assert_eq!(look.post.tone, Tone::Filmic);
        assert!(look.post.taa);
    }

    /// Applying a realistic look wires shadows for every light (preserving
    /// custom shadow sizes), places automatic probes, preserves night vision,
    /// and syncs the pipeline render scale.
    #[test]
    fn look_apply_populates_shadows_probes_and_render_scale() {
        let mut s = sample_scene();
        s.post.vision = true;
        s.shadows.push(Shadow {
            light: 1,
            size: 0.12,
        });
        let mut pipe = HdrPipeline::new(800, 600);
        let look = Look::realistic().with_render_scale(0.75);
        look.apply(&mut s, &mut pipe);

        assert_eq!(s.post.tone, Tone::Filmic);
        assert!(s.post.vision, "apply must preserve scene.post.vision");
        assert!(s.post.taa);
        assert!(s.screen_gi.ao && s.screen_gi.reflections);
        assert_eq!(s.shadows.len(), 2);
        assert_eq!(
            s.shadows[0],
            Shadow {
                light: 1,
                size: 0.12
            }
        );
        assert_eq!(
            s.shadows[1],
            Shadow {
                light: 0,
                size: SUN_ANGULAR_RADIUS
            }
        );
        assert_eq!(s.probes.is_some(), cfg!(feature = "probes"));
        assert_eq!(s.render_scale, 0.75);
        assert_eq!((pipe.width, pipe.height), (600, 450));
        assert_eq!((pipe.display_width, pipe.display_height), (800, 600));

        // Switching effects off via Look::teaching clears shadows and probes.
        let bare = Look::teaching(LookFlags::NONE);
        bare.apply(&mut s, &mut pipe);
        assert!(s.shadows.is_empty());
        assert!(s.probes.is_none());
        assert_eq!(s.post.tone, Tone::Display);
        assert_eq!(s.render_scale, 1.0);
        assert_eq!((pipe.width, pipe.height), (800, 600));
    }

    /// `step_exposure` and `step_resolution` update `scene.ev100` and
    /// `scene.render_scale` when enabled and act as no-ops when opted out.
    #[test]
    fn look_step_exposure_and_resolution_update_scene() {
        let mut s = sample_scene();
        s.ev100 = 2.0;
        let mut look = Look::realistic().with_auto_exposure(AutoExposure::from_ev100(2.0));
        let ev = look.step_exposure(&mut s, Vec3::new(0.0, 1.6, 3.0), 1.0);
        assert_eq!(s.ev100, ev);
        assert!(ev > 2.0, "sunlit scene should raise EV100 above 2.0: {ev}");

        let scale = look.step_resolution(&mut s, 32.0, Some(32.0), Some(32.0));
        assert!((0.5..1.0).contains(&scale), "scale={scale}");
        assert_eq!(s.render_scale, scale);

        let mut fixed = Look::teaching(
            LookFlags::ALL
                .without_auto_exposure()
                .without_dynamic_resolution(),
        );
        s.ev100 = 5.0;
        assert_eq!(fixed.step_exposure(&mut s, Vec3::ZERO, 1.0), 5.0);
        assert_eq!(
            fixed.step_resolution(&mut s, 100.0, Some(100.0), Some(100.0)),
            1.0
        );
        assert_eq!(s.render_scale, 1.0);
    }

    /// Every `LookFlags` builder toggles its flag accurately, and level-aware
    /// `apply_with_level` / `apply_to_scene_with_level` place portal-aligned probes.
    #[test]
    fn look_flags_builders_and_level_apply_cover_every_toggle() {
        let off = LookFlags::ALL
            .without_shadows()
            .without_ao()
            .without_contact_shadows()
            .without_taa()
            .without_filmic()
            .without_camera_effects()
            .without_air();
        assert!(
            !off.shadows
                && !off.ao
                && !off.contact_shadows
                && !off.taa
                && !off.filmic
                && !off.camera_effects
                && !off.air
        );

        let on = LookFlags::NONE
            .with_shadows(true)
            .with_ao(true)
            .with_reflections(true)
            .with_contact_shadows(true)
            .with_bloom(true)
            .with_filmic(true)
            .with_camera_effects(true)
            .with_dynamic_resolution(true)
            .with_air(true);
        assert!(
            on.shadows
                && on.ao
                && on.reflections
                && on.contact_shadows
                && on.bloom
                && on.filmic
                && on.camera_effects
                && on.dynamic_resolution
                && on.air
        );

        let mut lvl = Level::new();
        lvl.add_cell(crate::pick::Aabb {
            min: Vec3::new(-2.0, 0.0, -2.0),
            max: Vec3::new(2.0, 3.0, 2.0),
        });
        let mut s = sample_scene();
        let mut pipe = HdrPipeline::new(640, 480);
        Look::realistic().apply_with_level(&mut s, &lvl, &mut pipe);
        assert_eq!(s.probes.is_some(), cfg!(feature = "probes"));

        let mut s2 = sample_scene();
        Look::realistic().apply_to_scene_with_level(&mut s2, &lvl);
        assert_eq!(s2.probes.is_some(), cfg!(feature = "probes"));
    }

    /// Plan acceptance value (`metered_lens_ev_matches_scene_ev`): in
    /// `AperturePriority`, `Look::step_exposure` drives shutter and ISO so
    /// `|lens.ev100() − scene.ev100| ≤ 1e-9`; a dim room raises ISO above 100
    /// while a sunny scene holds base ISO 100 with a fast shutter.
    #[test]
    fn metered_lens_ev_matches_scene_ev() {
        let mut dark = Scene::new();
        dark.ambient_lux = 1.5;
        let m = dark.add_mesh(Mesh::cuboid(Vec3::new(4.0, 3.0, 4.0)));
        dark.add_node(
            m,
            Mat4::translation(Vec3::new(0.0, 1.5, 0.0)),
            Material::pbr([0.5, 0.5, 0.5], 0.8, 0.0),
        );
        dark.lights.push(LightSource::Point {
            position: Vec3::new(0.0, 2.2, 0.0),
            lumens: 120.0,
            range: f64::INFINITY,
            color: [1.0, 0.85, 0.65],
        });
        let mut look_dark = Look::realistic();
        look_dark.apply_to_scene(&mut dark);
        assert_eq!(
            dark.post.camera.lens.exposure_mode,
            ExposureMode::AperturePriority
        );
        let ev_dark = look_dark.step_exposure(&mut dark, Vec3::new(0.0, 1.4, 2.0), 120.0);
        assert!(
            (dark.post.camera.lens.ev100() - dark.ev100).abs() <= 1e-9,
            "lens EV {} vs scene EV {}",
            dark.post.camera.lens.ev100(),
            dark.ev100
        );
        assert_eq!(ev_dark, dark.ev100);
        assert!(
            dark.post.camera.lens.iso > crate::physical_camera::BASE_ISO,
            "dark room should raise ISO above 100, got {}",
            dark.post.camera.lens.iso
        );

        let mut bright = sample_scene();
        let mut look_bright = Look::realistic();
        look_bright.apply_to_scene(&mut bright);
        look_bright.step_exposure(&mut bright, Vec3::new(0.0, 1.4, 2.0), 120.0);
        assert!(
            (bright.post.camera.lens.ev100() - bright.ev100).abs() <= 1e-9,
            "bright lens EV {} vs scene EV {}",
            bright.post.camera.lens.ev100(),
            bright.ev100
        );
        assert_eq!(
            bright.post.camera.lens.iso,
            crate::physical_camera::BASE_ISO
        );
    }

    /// Plan acceptance value (`metering_is_deterministic`): replaying the same
    /// scene histogram sequence produces bit-identical `PhysicalCamera` lens state.
    #[test]
    fn metering_is_deterministic() {
        let run = || {
            let mut s = sample_scene();
            let mut look = Look::realistic();
            look.apply_to_scene(&mut s);
            for dt in [0.016, 0.032, 0.1, 0.5, 1.0] {
                look.step_exposure(&mut s, Vec3::new(0.5, 1.5, 3.0), dt);
            }
            s.post.camera.lens
        };
        let a = run();
        let b = run();
        let bit_diff = (a.shutter_s.to_bits() ^ b.shutter_s.to_bits())
            | (a.iso.to_bits() ^ b.iso.to_bits())
            | (a.f_number.to_bits() ^ b.f_number.to_bits());
        assert_eq!(bit_diff, 0);
        assert_eq!(a, b);
    }

    /// `Look::for_tier(DeviceTier::Desktop)` returns the exact `Look::realistic()`
    /// state unchanged so desktop rendering stays bit-identical.
    #[test]
    fn look_for_desktop_tier_is_realistic() {
        let base = Look::realistic();
        let desktop = Look::realistic().for_tier(DeviceTier::Desktop);
        assert_eq!(desktop, base);
        assert_eq!(desktop.governor.scale(), 1.0);
        assert_eq!(desktop.governor.config.max_scale, 1.0);
        assert_eq!(desktop.governor.config.min_scale, 0.5);
    }

    /// Required acceptance test (`look_for_phone_tier_starts_at_three_quarter_scale`):
    /// `Look::for_tier(DeviceTier::Phone)` starts the governor at `0.75` and
    /// caps Laptop at `0.85`, while preserving `flags`, `post`, and `shadow_budget`.
    #[test]
    fn look_for_phone_tier_starts_at_three_quarter_scale() {
        let base = Look::realistic();
        let phone = base.for_tier(DeviceTier::Phone);
        assert!((phone.governor.scale() - 0.75).abs() < 1e-12);
        assert_eq!(phone.governor.config.max_scale, 0.75);
        assert_eq!(phone.governor.config.min_scale, 0.5);
        assert_eq!(phone.flags, base.flags);
        assert_eq!(phone.post, base.post);
        assert_eq!(phone.shadow_budget, base.shadow_budget);

        let laptop = base.for_tier(DeviceTier::Laptop);
        assert!((laptop.governor.scale() - 0.85).abs() < 1e-12);
        assert_eq!(laptop.governor.config.max_scale, 0.85);
        assert_eq!(laptop.governor.config.min_scale, 0.5);
    }
}
