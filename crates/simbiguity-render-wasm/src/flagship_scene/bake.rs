//! Baked-lighting loading, toggling, live per-light mixing, and movable
//! writing-box placement for [`FlagshipRoom`].

use simbiguity_math::{clamp_f64, Mat4, Vec3};
use simbiguity_render::{prepare_scene_for_bake, BakeError, BakedLight, LightSource};

use super::{FlagshipPreset, FlagshipRoom, FlagshipViewMode};

impl FlagshipRoom {
    /// Decodes a `.sbbake` asset, ensures the static room meshes carry the
    /// matching deterministic lightmap UV atlas, and attaches it to the scene.
    pub fn load_baked_light(&mut self, bytes: &[u8]) -> Result<(), BakeError> {
        let baked = BakedLight::from_bytes(bytes)?;
        let key = (baked.atlas_resolution, baked.atlas_padding);
        if self.uvs_packed_res != Some(key) {
            prepare_scene_for_bake(&mut self.scene, baked.atlas_config());
            self.uvs_packed_res = Some(key);
            self.rebake_wear();
        }
        self.parked_baked = None;
        self.scene.baked_light = Some(baked);
        Ok(())
    }

    /// Toggles between baked lightmaps (`true`) and live irradiance probes (`false`)
    /// in O(1) without losing the loaded bake asset. If live probes were deferred
    /// on baked-only startup, they are baked on demand when toggling back to live
    /// probes.
    pub fn set_baked_enabled(&mut self, enabled: bool) {
        if enabled {
            if self.scene.baked_light.is_none() {
                self.scene.baked_light = self.parked_baked.take();
            }
        } else {
            let was_baked = self.scene.baked_light.is_some();
            if was_baked {
                self.parked_baked = self.scene.baked_light.take();
            }
            if was_baked && self.scene.probes.is_none() && self.mode == FlagshipViewMode::Room {
                self.bake_probes();
            }
        }
    }

    /// Scales each preset light (`scales[0..4]`) and the sky/ambient fill
    /// (`sky_scale`) live, updating both direct light intensities and baked
    /// per-light mixing weights in O(1).
    pub fn set_light_scales(&mut self, scales: [f32; 4], sky_scale: f32) {
        let sky_s = sky_scale.max(0.0);
        for (i, base) in self.base_lights.iter().enumerate() {
            let s = scales.get(i).copied().unwrap_or(1.0).max(0.0);
            if let Some(dst) = self.scene.lights.get_mut(i) {
                *dst = scale_light_intensity(*base, f64::from(s));
            }
        }
        self.scene.ambient_lux = self.base_ambient_lux * f64::from(sky_s);

        if let Some(baked) = self
            .scene
            .baked_light
            .as_mut()
            .or(self.parked_baked.as_mut())
        {
            for k in 0..baked.light_count {
                let is_sky = baked.is_sky_channel.get(k).copied().unwrap_or(false);
                let s = if is_sky {
                    sky_s
                } else {
                    scales.get(k).copied().unwrap_or(1.0).max(0.0)
                };
                baked.set_intensity_scale(k, s);
            }
        }

        if self.preset == FlagshipPreset::Lamplight {
            if let Some(flame_id) = self.preset_fixtures.flame_node {
                if let Some(node) = self.scene.nodes.get_mut(flame_id.0) {
                    node.visible = scales[2] > 0.01;
                }
            }
            if let Some(shade_id) = self.preset_fixtures.pendant_shade_node {
                if let Some(node) = self.scene.nodes.get_mut(shade_id.0) {
                    let (off_e, on_e) = self.preset_fixtures.pendant_shade_emissive;
                    node.material.emissive =
                        off_e + (on_e - off_e) * simbiguity_math::clamp_f32(scales[0], 0.0, 1.0);
                }
            }
        }
        self.lighting_cache.sync_refl_gi(&self.scene, self.preset);
        self.refl_dirty_faces = 6;
    }

    /// Moves the movable walnut writing box along a smooth path across the room
    /// (`t = 0.0` resting on the writing table → `t = 1.0` carried near the sofa
    /// & door). Because its nodes have `baked_lightmap = false`, it samples the
    /// baked irradiance volume live.
    pub fn set_carried_box(&mut self, t: f64) {
        let u = clamp_f64(t, 0.0, 1.0);
        let dx = -1.75 * u;
        let dy = 0.24 * simbiguity_math::float::sin(core::f64::consts::PI * u) + 0.08 * u;
        let dz = -0.32 * u;
        let shift = Mat4::translation(Vec3::new(dx, dy, dz));
        for &(node_id, rest_tf) in &self.preset_fixtures.writing_box_nodes {
            if let Some(node) = self.scene.nodes.get_mut(node_id.0) {
                node.transform = shift * rest_tf;
            }
        }
        self.refl_dirty_faces = 6;
    }
}

fn scale_light_intensity(light: LightSource, scale: f64) -> LightSource {
    let s = scale.max(0.0);
    let spectrum = light.spectrum();
    let mut base = light.without_spectrum();
    match &mut base {
        LightSource::Sun { lux, .. } | LightSource::Projector { lux, .. } => *lux *= s,
        LightSource::Point { lumens, .. }
        | LightSource::Spot { lumens, .. }
        | LightSource::Area { lumens, .. } => *lumens *= s,
        LightSource::Spectral { .. } => {}
    }
    match spectrum {
        Some(bands) => base.with_bands(bands),
        None => base,
    }
}
