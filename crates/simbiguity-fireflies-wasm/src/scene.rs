//! Photorealistic 3D night meadow scene combining `simbiguity-rhythms`,
//! `simbiguity-sky`, `simbiguity-colour`, and `simbiguity-render`.

use std::string::String;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float::floor;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::sky_dome::SkyDome;
use simbiguity_render::{
    encode_frame, CommandBuffer, FirstPersonCamera, FrameBuf, MeshId, NodeId, OrbitCamera, Scene,
};
use simbiguity_rhythms::{LineOccluder, RhythmsError, Swarm, SwarmInput};
use simbiguity_sky::night::{night_sky_jd, NightSky};
use simbiguity_sky::Place;

use crate::camera::{
    default_cameras, orbit_cameras, pick_ground_point, zoom_cameras, ActiveCamera,
};
use crate::foliage::MEADOW_GRASS_TUFTS;
use crate::glow::{firefly_rgb, NUM_BRIGHTNESS_BINS};
use crate::presets::{
    build_swarm, default_night_jd, meadow_wall, resolve_visibility_radius, smoky_mountains_place,
    PresetConfig, PresetKind, FIELD_SIZE, SUBSTEP_S,
};
use crate::readouts::{sample_history, swarm_fingerprint, write_readouts_json, HistoryRing};
use crate::scene_build::assemble_meadow_scene;
use crate::scene_sync::{
    reserve_dynamic_buffers, sync_breeze_to_scene, sync_swarm_to_scene, SwarmVisualScratch,
};
use crate::sky::sync_night_sky_to_scene;
use crate::terrain::{clamp_f64, meadow_height};

pub use crate::scene_build::TORCH_COLOR;
pub use crate::sky::{horizontal_to_dir, meadow_ev100, MEADOW_GRASS_ALBEDO, MOON_COLOR};

/// Interactive controls mirrored from the browser UI.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeadowControls {
    /// Pulse coupling `ε`.
    pub epsilon: f64,
    /// Sight range in metres (`<= 0` or `>= 1.45 * FIELD_SIZE` = all-to-all).
    pub visibility_radius: f64,
    /// Ermentrout adaptation rate.
    pub adaptation_rate: f64,
    /// Whether the periodic amber torch is enabled.
    pub torch_enabled: bool,
    /// Torch period in seconds.
    pub torch_period: f64,
    /// Whether the dry-stone wall occluder is active.
    pub occluder_enabled: bool,
}

/// Full 3D photorealistic night meadow state driving both native tests and WebGL2.
pub struct MeadowScene {
    /// Active preset identifier.
    pub preset: PresetKind,
    /// Underlying Mirollo–Strogatz / Ermentrout 3D firefly swarm.
    pub swarm: Swarm,
    /// Active simulation controls.
    pub controls: MeadowControls,
    /// Last applied engine visibility radius (for change detection).
    last_radius: f64,
    /// Last applied occluder state.
    last_occluder: bool,
    /// Observer geographic coordinates (Smoky Mountains).
    place: Place,
    /// Active Julian day determining moon phase, moon altitude, and star positions.
    pub night_jd: f64,
    /// Evaluated Krisciunas–Schaefer night sky for `night_jd`.
    pub night: NightSky,
    /// Linear sRGB colour of 562 nm *Photinus* bioluminescence.
    pub firefly_color: [f32; 3],
    /// World position of the interactive amber torch beacon.
    pub torch_pos: Vec3,
    /// Decaying visual flash intensity for manual torch pulses.
    manual_torch_glow: f64,
    /// Accumulated simulation time, seconds.
    pub time_s: f64,
    /// Rolling history rows `[t, r, flash_frac, mean_freq_hz]` for the 2D order chart.
    history: HistoryRing,
    /// Render scene graph.
    pub scene: Scene,
    /// Hillside overview orbit camera.
    pub orbit_cam: OrbitCamera,
    /// Eye-level camera standing 1.6 m inside the grass.
    pub eye_cam: FirstPersonCamera,
    /// `true` when viewing from eye level inside the meadow.
    pub eye_level: bool,
    /// Node index of the dry-stone wall.
    wall_node: NodeId,
    /// Node index of the wooden torch stake.
    torch_stake_node: NodeId,
    /// Mesh id of the dry-stone wall (for exact AABB inspection).
    wall_mesh: MeshId,
    /// Occluder bounds used for the wall.
    pub wall_occluder: LineOccluder,
    /// Indices into `scene.instances` for the 8 firefly brightness bins.
    firefly_bin_indices: [usize; NUM_BRIGHTNESS_BINS],
    /// Shared night-sky dome handles (3 star tiers + phase-shaded moon disc).
    pub sky_dome: SkyDome,
    /// Index into `scene.instances` for the glowing amber torch flame.
    torch_flame_idx: usize,
    /// Monotonic counter incremented if static meshes change.
    mesh_version: u32,
    /// Reusable per-frame visual sync scratch storage.
    visual_scratch: SwarmVisualScratch,
    /// Reusable frame compiler scratch buffer.
    buf: FrameBuf,
    /// Reusable encoded draw-command stream.
    out: CommandBuffer,
    /// Reusable UTF-8 JSON readout buffer.
    text: String,
}

impl MeadowScene {
    /// Builds a new 3D night meadow for `preset` and `seed` (pass `0` to use the
    /// preset's default seed).
    pub fn new(preset: PresetKind, seed_override: u64) -> Result<Self, RhythmsError> {
        let mut cfg = preset.default_config();
        if seed_override != 0 {
            cfg.seed = seed_override;
        }
        Self::from_config(preset, cfg, MEADOW_GRASS_TUFTS)
    }

    /// Builds a 3D night meadow from an explicit [`PresetConfig`] and grass tuft count.
    pub fn from_config(
        preset: PresetKind,
        cfg: PresetConfig,
        grass_tufts: usize,
    ) -> Result<Self, RhythmsError> {
        let swarm = build_swarm(&cfg, FIELD_SIZE)?;
        let place = smoky_mountains_place()?;
        let night_jd = default_night_jd();
        let night = night_sky_jd(night_jd, &place).map_err(|_| RhythmsError::InvalidParameter {
            name: "jd",
            value: night_jd,
        })?;
        let firefly_color = firefly_rgb();
        let wall_occluder = meadow_wall(FIELD_SIZE);
        let torch_x = -8.0;
        let torch_z = 6.0;
        let stake_base = Vec3::new(torch_x, meadow_height(torch_x, torch_z), torch_z);
        let torch_pos = Vec3::new(torch_x, stake_base.y + 1.32, torch_z);

        let mut handles = assemble_meadow_scene(
            &night,
            &wall_occluder,
            &cfg,
            stake_base,
            grass_tufts,
            firefly_color,
        );
        let n = swarm.len();
        reserve_dynamic_buffers(
            &mut handles.scene,
            handles.firefly_bin_indices,
            handles.torch_flame_idx,
            n,
        );
        let (orbit_cam, eye_cam) = default_cameras();

        let last_radius = swarm.state().params.visibility_radius;
        let controls = MeadowControls {
            epsilon: cfg.epsilon,
            visibility_radius: cfg.visibility_radius,
            adaptation_rate: cfg.adaptation_rate,
            torch_enabled: cfg.torch_enabled,
            torch_period: cfg.torch_period,
            occluder_enabled: cfg.occluder_enabled,
        };

        let mut view = Self {
            preset,
            swarm,
            controls,
            last_radius,
            last_occluder: cfg.occluder_enabled,
            place,
            night_jd,
            night,
            firefly_color,
            torch_pos,
            manual_torch_glow: 0.0,
            time_s: 0.0,
            history: HistoryRing::new(),
            scene: handles.scene,
            orbit_cam,
            eye_cam,
            eye_level: cfg.eye_level,
            wall_node: handles.wall_node,
            torch_stake_node: handles.torch_stake_node,
            wall_mesh: handles.wall_mesh,
            wall_occluder,
            firefly_bin_indices: handles.firefly_bin_indices,
            sky_dome: handles.sky_dome,
            torch_flame_idx: handles.torch_flame_idx,
            mesh_version: 1,
            visual_scratch: SwarmVisualScratch::with_capacity(n),
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
        };

        view.history.push(sample_history(&view.swarm));
        view.sync_night_sky();
        view.sync_swarm_visuals();
        Ok(view)
    }

    /// Returns the world-space `(min, max)` AABB of the 3D dry-stone wall node.
    pub fn wall_world_aabb(&self) -> (Vec3, Vec3) {
        let aabb = self.scene.meshes[self.wall_mesh.0 as usize].bounds();
        (aabb.min, aabb.max)
    }

    /// Advances the firefly swarm by `seconds` using fixed 1/120 s substeps.
    pub fn advance(&mut self, seconds: f64) -> Result<(), RhythmsError> {
        if !seconds.is_finite() || seconds < 0.0 {
            return Err(RhythmsError::NonPositiveStep(seconds));
        }
        let clamped = seconds.min(60.0);
        let whole_steps = floor(clamped / SUBSTEP_S + 1e-9) as usize;
        let tail = clamped - (whole_steps as f64) * SUBSTEP_S;
        for step in 0..=whole_steps {
            let dt = if step < whole_steps { SUBSTEP_S } else { tail };
            if dt <= 1e-9 {
                break;
            }
            self.swarm.try_step(Seconds(dt))?;
            self.time_s += dt;
            self.manual_torch_glow = (self.manual_torch_glow - dt * 2.5).max(0.0);
        }
        self.history.push(sample_history(&self.swarm));
        self.sync_swarm_instances_and_lights();
        Ok(())
    }

    /// Updates live swarm controls (`epsilon`, `visibility_radius`, `adaptation_rate`,
    /// `torch_enabled`, `torch_period`, `occluder_enabled`).
    pub fn set_controls(&mut self, controls: MeadowControls) -> Result<(), RhythmsError> {
        self.controls = controls;
        self.swarm.apply(SwarmInput::SetEpsilon(controls.epsilon));
        let target_r = resolve_visibility_radius(controls.visibility_radius, FIELD_SIZE);
        if (target_r - self.last_radius).abs() > 1e-9
            || (target_r.is_infinite() != self.last_radius.is_infinite())
        {
            self.swarm.apply(SwarmInput::SetVisibilityRadius(target_r));
            self.last_radius = target_r;
        }
        self.swarm
            .apply(SwarmInput::SetAdaptationRate(controls.adaptation_rate));

        if controls.torch_enabled {
            if self.swarm.leds().is_empty() {
                let _ = self.swarm.add_led(controls.torch_period)?;
            } else {
                self.swarm.apply(SwarmInput::SetLedEnabled {
                    index: 0,
                    enabled: true,
                });
                self.swarm.apply(SwarmInput::SetLedPeriod {
                    index: 0,
                    period_s: controls.torch_period,
                });
            }
        } else if !self.swarm.leds().is_empty() {
            self.swarm.apply(SwarmInput::SetLedEnabled {
                index: 0,
                enabled: false,
            });
        }

        if controls.occluder_enabled != self.last_occluder {
            self.swarm.clear_occluders();
            if controls.occluder_enabled {
                self.swarm.add_occluder(self.wall_occluder);
            }
            self.last_occluder = controls.occluder_enabled;
            self.scene.nodes[self.wall_node.0].visible = controls.occluder_enabled;
        }

        self.scene.nodes[self.torch_stake_node.0].visible = controls.torch_enabled;
        self.sync_swarm_visuals();
        Ok(())
    }

    /// Triggers an immediate manual amber torch pulse at the current torch position.
    pub fn torch_pulse(&mut self, strength: f64) -> Result<(), RhythmsError> {
        let s = if strength.is_finite() && strength > 0.0 {
            strength
        } else {
            0.14
        };
        self.manual_torch_glow = 1.0;
        self.swarm.flash_torch(Some(self.torch_pos), s);
        self.swarm.try_step(Seconds(SUBSTEP_S))?;
        self.time_s += SUBSTEP_S;
        self.history.push(sample_history(&self.swarm));
        self.sync_swarm_instances_and_lights();
        Ok(())
    }

    /// Places the amber torch at `(x, z)` on the meadow, enables periodic LED
    /// entrainment at that world position, and fires a pulse.
    pub fn place_torch_world(&mut self, x: f64, z: f64) -> Result<(), RhythmsError> {
        let limit = 0.5 * FIELD_SIZE - 2.0;
        let cx = clamp_f64(x, -limit, limit);
        let cz = clamp_f64(z, -limit, limit);
        let ground_y = meadow_height(cx, cz);
        self.torch_pos = Vec3::new(cx, ground_y + 1.32, cz);
        self.scene.nodes[self.torch_stake_node.0].transform =
            Mat4::translation(Vec3::new(cx, ground_y, cz));
        self.scene.nodes[self.torch_stake_node.0].visible = true;
        self.controls.torch_enabled = true;
        self.swarm.clear_leds();
        self.swarm.add_led_at(
            self.torch_pos,
            self.controls.torch_period,
            self.controls.epsilon * 2.5,
        )?;
        self.torch_pulse(0.14)
    }

    /// Casts a camera ray through pixel `(px, py)` in a `width × height` viewport,
    /// intersects the meadow ground plane, and places the amber torch there.
    pub fn pick_torch_at(&mut self, px: f64, py: f64, width: u32, height: u32) -> bool {
        let Some((x, z)) = pick_ground_point(
            self.eye_level,
            &self.eye_cam,
            &self.orbit_cam,
            px,
            py,
            width,
            height,
        ) else {
            return false;
        };
        self.place_torch_world(x, z).is_ok()
    }

    /// Orbits the hillside camera (or turns the eye-level camera).
    pub fn orbit(&mut self, d_yaw: f64, d_pitch: f64) {
        orbit_cameras(
            self.eye_level,
            &mut self.eye_cam,
            &mut self.orbit_cam,
            d_yaw,
            d_pitch,
        );
    }

    /// Zooms the hillside camera (or nudges eye-level camera gently forward/back).
    pub fn zoom(&mut self, factor: f64) {
        zoom_cameras(
            self.eye_level,
            &mut self.eye_cam,
            &mut self.orbit_cam,
            factor,
        );
    }

    /// Toggles between eye-level view inside the meadow and hillside orbit view.
    pub fn set_eye_level(&mut self, eye_level: bool) {
        self.eye_level = eye_level;
    }

    /// Updates the Julian day (moon phase and star dome orientation) via `simbiguity-sky`.
    pub fn set_night(&mut self, jd: f64) -> Result<(), RhythmsError> {
        if !jd.is_finite() {
            return Err(RhythmsError::InvalidParameter {
                name: "jd",
                value: jd,
            });
        }
        self.night_jd = jd;
        if let Ok(sky) = night_sky_jd(jd, &self.place) {
            self.night = sky;
        }
        self.sync_night_sky();
        Ok(())
    }

    /// Refreshes moonlight, physical exposure, star dome, and moon disc from `self.night`.
    fn sync_night_sky(&mut self) {
        sync_night_sky_to_scene(
            &mut self.scene,
            &self.night,
            self.night_jd,
            &self.place,
            &self.sky_dome,
        );
    }

    /// Synchronises firefly brightness bins, cluster firelights, and torch flame
    /// without rebaking grass breeze texels (which are synced lazily in [`Self::encode`]).
    fn sync_swarm_instances_and_lights(&mut self) {
        sync_swarm_to_scene(
            &mut self.scene,
            &self.swarm,
            self.firefly_bin_indices,
            self.firefly_color,
            self.torch_flame_idx,
            self.torch_pos,
            self.controls.torch_enabled,
            self.manual_torch_glow,
            self.time_s,
            false,
            &mut self.visual_scratch,
        );
    }

    /// Synchronises the 8 firefly brightness bins, up to 7 cluster firelights,
    /// torch flame, and gentle breeze bend texels from `self.swarm`.
    pub fn sync_swarm_visuals(&mut self) {
        sync_swarm_to_scene(
            &mut self.scene,
            &self.swarm,
            self.firefly_bin_indices,
            self.firefly_color,
            self.torch_flame_idx,
            self.torch_pos,
            self.controls.torch_enabled,
            self.manual_torch_glow,
            self.time_s,
            true,
            &mut self.visual_scratch,
        );
    }

    /// Encodes one 3D frame for `width × height` pixels into the reusable command buffer.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        sync_breeze_to_scene(&mut self.scene, self.time_s, &mut self.visual_scratch);
        let w = width.max(1);
        let h = height.max(1);
        let cam = ActiveCamera {
            eye_level: self.eye_level,
            eye: &self.eye_cam,
            orbit: &self.orbit_cam,
        };
        encode_frame(&self.scene, &cam, w, h, &mut self.buf, &mut self.out);
        self.out.words().len()
    }

    /// Pointer to the encoded `u32` draw-command words.
    pub fn commands_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }

    /// Length in `u32` words of the last encoded draw-command buffer.
    pub fn commands_len(&self) -> usize {
        self.out.words().len()
    }

    /// Monotonic mesh version counter.
    pub fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Current global Kuramoto order parameter `r ∈ [0, 1]`.
    pub fn order_r(&self) -> f64 {
        self.swarm.order().r
    }

    /// Current swarm mean flash frequency, Hz.
    pub fn mean_frequency_hz(&self) -> f64 {
        self.swarm.mean_frequency_hz()
    }

    /// Current Krisciunas–Schaefer horizontal moonlight + nightglow illuminance, lux.
    pub fn moon_lux(&self) -> f64 {
        self.night.horizontal_lux()
    }

    /// Refreshes the UTF-8 JSON telemetry payload (order, frequency, moon, lit count,
    /// active firelights, and rolling chart history) and returns its byte length.
    pub fn refresh_readouts(&mut self) -> usize {
        let firelights = self.scene.lights.len().saturating_sub(1);
        write_readouts_json(
            &mut self.text,
            self.preset,
            &self.swarm,
            firelights,
            self.scene.ev100,
            self.eye_level,
            self.night_jd,
            &self.night,
            &self.history,
        )
    }

    /// Pointer to the UTF-8 JSON telemetry payload.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    /// Deterministic 64-bit FNV-1a fingerprint of the swarm phases, flashes,
    /// frequencies, and night-sky illuminance.
    pub fn fingerprint(&self) -> u64 {
        swarm_fingerprint(&self.swarm, &self.night)
    }
}
