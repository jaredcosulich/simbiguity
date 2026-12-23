//! [`MaterialsView`] state and high-level methods for the materials bridge.

use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_render::brdf::{illuminance, point_candela, spot_candela};
use simbiguity_render::trace::{PhotoPhase, PhotoStillGate, GPU_CAMERA_UNIFORM_FLOATS};
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, LightSource, OrbitCamera, PhotoRenderer, Scene,
};

use crate::glass_scenes::{deviation_deg_from_sampler, measured_deviation_deg_from_rgb_inv_vp};
use crate::materials_camera::camera_for_preset;
use crate::materials_scene::{
    materials_scene, metal_temper_scene, photo_preset_scene_with_glass, DEFAULT_FILM_THICKNESS_NM,
    DEFAULT_GLASS_IOR, DEFAULT_GLASS_ROUGHNESS, DEFAULT_GLASS_TINT, DEFAULT_METAL_INDEX,
    PRESET_GLASS, PRESET_MATERIALS, PRESET_TEMPER, TEMPER_MAX_THICKNESS_NM,
};
use crate::status::{begin_hero_photo, step_photo};

use super::MAT_READOUT_COUNT;

/// One materials scene and its frame buffers.
#[derive(Debug, Clone)]
pub struct MaterialsView {
    /// The scene.
    pub scene: Scene,
    /// The camera.
    pub camera: OrbitCamera,
    /// How far above the spheres the bulb hangs, metres.
    pub distance: f64,
    /// Number of lights requested when built.
    pub lights: u32,
    /// Active scene preset (`0` = materials, `1` = glossy MIS, `2` = sky,
    /// `3` = glass of water, `4` = green bottle, `5` = frosted vs clear,
    /// `6` = prism, `7` = underwater).
    pub preset: u32,
    /// Glass-of-water index of refraction slider (`1.0..=2.5`).
    pub glass_ior: f64,
    /// Glass-of-water roughness slider (`0.0..=1.0`).
    pub glass_roughness: f64,
    /// Glass-of-water absorption tint slider (`0.0..=1.0`).
    pub glass_tint: f64,
    /// Selected catalog metal index (`0..=6`) for [`PRESET_TEMPER`].
    pub metal_index: u32,
    /// Interactive thin-film / temper oxide thickness (`0..=400 nm`) for [`PRESET_TEMPER`].
    pub film_thickness_nm: f64,
    /// Optional monochrome probe wavelength in nanometres (`None` = white hero sampling).
    pub probe_wavelength_nm: Option<f64>,
    /// Most recent measured deviation angle from GPU HDR readback (cleared on rebuild/begin).
    pub(super) gpu_measured_deviation_deg: Option<f64>,
    buf: FrameBuf,
    pub(crate) out: CommandBuffer,
    photo: Option<PhotoRenderer>,
    pub(super) trace_pack: Vec<u8>,
    pub(super) trace_camera: [f32; GPU_CAMERA_UNIFORM_FLOATS],
    pub(super) photo_gate: PhotoStillGate,
    pub(super) scene_revision: u64,
    pub(super) last_encode_size: (u32, u32),
}

impl MaterialsView {
    /// A view of [`materials_scene`] from the front.
    pub fn new(distance: f64, lights: u32) -> MaterialsView {
        MaterialsView {
            scene: materials_scene(distance, lights),
            camera: camera_for_preset(PRESET_MATERIALS),
            distance,
            lights,
            preset: PRESET_MATERIALS,
            glass_ior: DEFAULT_GLASS_IOR,
            glass_roughness: DEFAULT_GLASS_ROUGHNESS,
            glass_tint: DEFAULT_GLASS_TINT,
            metal_index: DEFAULT_METAL_INDEX,
            film_thickness_nm: DEFAULT_FILM_THICKNESS_NM,
            probe_wavelength_nm: None,
            gpu_measured_deviation_deg: None,
            buf: FrameBuf::with_shadow_cache(),
            out: CommandBuffer::new(),
            photo: None,
            trace_pack: Vec::new(),
            trace_camera: [0.0; GPU_CAMERA_UNIFORM_FLOATS],
            photo_gate: PhotoStillGate::new(),
            scene_revision: 0,
            last_encode_size: (16, 10),
        }
    }

    /// Switches the active scene preset and clears any in-progress reference photo.
    pub fn set_preset(&mut self, preset: u32) {
        self.preset = preset;
        self.camera = camera_for_preset(preset);
        self.scene = if preset == PRESET_TEMPER {
            metal_temper_scene(self.metal_index, self.film_thickness_nm)
        } else {
            photo_preset_scene_with_glass(
                preset,
                self.distance,
                self.lights,
                self.glass_ior,
                self.glass_roughness,
                self.glass_tint,
            )
        };
        self.photo = None;
        self.gpu_measured_deviation_deg = None;
        self.scene_revision = self.scene_revision.wrapping_add(1);
    }

    /// Sets the monochrome probe wavelength (`nm <= 0` or non-finite clears to white).
    pub fn set_probe_wavelength(&mut self, nm: f64) {
        self.probe_wavelength_nm = if nm.is_finite() && nm > 0.0 {
            Some(nm.clamp(380.0, 780.0))
        } else {
            None
        };
        self.photo = None;
        self.gpu_measured_deviation_deg = None;
        self.scene_revision = self.scene_revision.wrapping_add(1);
    }

    /// Measures the spectroscope slit deviation angle (degrees) from the latest
    /// GPU HDR readback if present, otherwise from the active CPU photo buffer.
    pub fn measured_deviation_deg(&self) -> f64 {
        if let Some(deg) = self.gpu_measured_deviation_deg {
            return deg;
        }
        let Some(ref photo) = self.photo else {
            return f64::NAN;
        };
        let w = photo.width();
        let h = photo.height();
        let aspect = f64::from(w.max(1)) / f64::from(h.max(1));
        let Some(inv_vp) = self.camera.view_projection(aspect).inverse() else {
            return f64::NAN;
        };
        deviation_deg_from_sampler(w, h, inv_vp, &|x, y| photo.radiance_at(x, y))
    }

    /// Updates the cached measured deviation angle from a linear HDR RGB GPU
    /// readback slice (`width × height × 3` `f32` values).
    pub fn update_gpu_measured_deviation(&mut self, rgb: &[f32], width: u32, height: u32) -> f64 {
        let aspect = f64::from(width.max(1)) / f64::from(height.max(1));
        let deg = self
            .camera
            .view_projection(aspect)
            .inverse()
            .map_or(f64::NAN, |inv_vp| {
                measured_deviation_deg_from_rgb_inv_vp(rgb, width, height, inv_vp)
            });
        self.gpu_measured_deviation_deg = deg.is_finite().then_some(deg);
        deg
    }

    /// Updates the interactive metal picker (`metal_idx` into `METALS`) and
    /// thin-film thickness (`0..=400 nm`) for [`PRESET_TEMPER`]. When only
    /// thickness changes, updates the coated sphere's `film_thickness_nm` in
    /// place without re-baking the LUT.
    pub fn set_metal_film(&mut self, metal_idx: u32, thickness_nm: f64) {
        let clamped_idx = metal_idx.min(6);
        let clamped_d = thickness_nm.clamp(0.0, TEMPER_MAX_THICKNESS_NM);
        let metal_changed = self.metal_index != clamped_idx;
        self.metal_index = clamped_idx;
        self.film_thickness_nm = clamped_d;
        if self.preset == PRESET_TEMPER {
            if metal_changed {
                self.scene = metal_temper_scene(self.metal_index, self.film_thickness_nm);
            } else if let Some(node) = self.scene.nodes.get_mut(2) {
                node.material.film_thickness_nm = clamped_d as f32;
            }
            self.photo = None;
            self.scene_revision = self.scene_revision.wrapping_add(1);
        }
    }

    /// Updates the interactive glass-of-water parameters `(ior, roughness, tint)`
    /// and rebuilds the scene when [`PRESET_GLASS`] is active.
    pub fn set_glass(&mut self, ior: f64, roughness: f64, tint: f64) {
        self.glass_ior = ior.clamp(1.0, 2.5);
        self.glass_roughness = roughness.clamp(0.0, 1.0);
        self.glass_tint = tint.clamp(0.0, 1.0);
        if self.preset == PRESET_GLASS {
            self.scene = photo_preset_scene_with_glass(
                PRESET_GLASS,
                self.distance,
                self.lights,
                self.glass_ior,
                self.glass_roughness,
                self.glass_tint,
            );
            self.photo = None;
            self.scene_revision = self.scene_revision.wrapping_add(1);
        }
    }

    /// Starts (or restarts) a progressive reference photo of the current view
    /// at `width × height` pixels.
    pub fn photo_begin(&mut self, width: u32, height: u32) {
        self.gpu_measured_deviation_deg = None;
        let aspect = f64::from(width.max(1)) / f64::from(height.max(1));
        self.photo = Some(begin_hero_photo(
            &self.scene,
            self.camera.eye(),
            self.camera.view_projection(aspect),
            width,
            height,
            self.probe_wavelength_nm,
        ));
    }

    /// Traces tiles of the active reference photo within `budget_ms` ms.
    /// Returns the number of tiles traced, or `None` if no photo was started.
    pub fn photo_step(&mut self, budget_ms: f64) -> Option<usize> {
        Some(step_photo(self.photo.as_mut()?, budget_ms))
    }

    /// Fractional samples-per-pixel accumulated so far, or `None` if inactive.
    pub fn photo_progress(&self) -> Option<f64> {
        self.photo.as_ref().map(PhotoRenderer::progress)
    }

    /// Current tone-mapped RGBA8 photo pixels, or `None` if inactive.
    pub fn photo_pixels(&self) -> Option<&[u8]> {
        self.photo.as_ref().map(PhotoRenderer::pixels)
    }

    /// Evaluates one frame of the materials view's automatic Photo Mode stillness gate.
    pub fn observe_photo_still(&mut self) -> PhotoPhase {
        let (w, h) = self.last_encode_size;
        let aspect = f64::from(w.max(1)) / f64::from(h.max(1));
        self.photo_gate.observe_scene(
            &self.scene,
            self.camera.eye(),
            self.camera.view_projection(aspect),
            self.scene_revision,
        )
    }

    /// Encodes one frame; returns its words.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        self.last_encode_size = (width.max(1), height.max(1));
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

    /// The numbers the page shows: `[lights, lumens of the first light,
    /// its candela, lux it puts on a surface facing it `distance` metres
    /// away, EV₁₀₀]`.
    pub fn readouts(&self) -> [f64; MAT_READOUT_COUNT] {
        let first = self.scene.lights.first().copied();
        let (lumens, candela, lux) = match first {
            Some(
                l @ LightSource::Point {
                    position, lumens, ..
                },
            ) => {
                let below = position - Vec3::new(0.0, self.distance, 0.0);
                (
                    lumens,
                    point_candela(lumens),
                    illuminance(&l, below, Vec3::Y),
                )
            }
            Some(
                l @ LightSource::Spot {
                    position,
                    direction,
                    lumens,
                    outer,
                    ..
                },
            ) => {
                let target = position + direction * self.distance;
                (
                    lumens,
                    spot_candela(lumens, outer),
                    illuminance(&l, target, -direction),
                )
            }
            Some(
                l @ LightSource::Area {
                    position, lumens, ..
                },
            ) => {
                let below = position - Vec3::new(0.0, self.distance, 0.0);
                (
                    lumens,
                    point_candela(lumens),
                    illuminance(&l, below, Vec3::Y),
                )
            }
            _ => (0.0, 0.0, 0.0),
        };
        [
            self.scene.lights.len() as f64,
            lumens,
            candela,
            lux,
            self.scene.ev100,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::materials_scene::PRESET_SPECTROSCOPE;

    /// `MaterialsView` probe wavelength, GPU readback deviation update, and measured deviation accessors work end-to-end.
    #[test]
    fn materials_view_probe_wavelength_and_measured_deviation() {
        let mut view = MaterialsView::new(1.0, 1);
        view.set_preset(PRESET_SPECTROSCOPE);
        assert!(view.measured_deviation_deg().is_nan());

        view.set_probe_wavelength(589.3);
        assert_eq!(view.probe_wavelength_nm, Some(589.3));

        // Centered vertical slit readback yields the SF11 d-line minimum deviation angle (~66.343°).
        let (w, h) = (32u32, 16u32);
        let mut rgb = std::vec![0.0f32; (w * h * 3) as usize];
        for y in 0..h {
            for x in [15u32, 16u32] {
                let off = ((y * w + x) * 3) as usize;
                rgb[off] = 1.0;
                rgb[off + 1] = 1.0;
                rgb[off + 2] = 1.0;
            }
        }
        let updated = view.update_gpu_measured_deviation(&rgb, w, h);
        assert!((updated - 66.343).abs() < 0.1, "updated={updated}");
        assert!((view.measured_deviation_deg() - updated).abs() < 1e-9);

        // Non-positive probe wavelength resets to white hero sampling and clears cached readback.
        view.set_probe_wavelength(0.0);
        assert_eq!(view.probe_wavelength_nm, None);
        assert!(view.measured_deviation_deg().is_nan());
    }
}
