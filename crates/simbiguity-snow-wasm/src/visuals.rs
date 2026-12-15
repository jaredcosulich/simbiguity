//! Dynamic visual synchronization for [`WinterView`]: sky lighting, snow mask
//! baking, PBR material wetness/coverage, pond ice appearance, and falling
//! 3D crystal snowflakes.

use simbiguity_core::Simulation;
use simbiguity_math::{float, Mat4, Quat, Vec3};
use simbiguity_render::rain::wet_material;
use simbiguity_render::{LightSource, Look, Maps, Material};
use simbiguity_snow::{is_snow_temperature, SnowElement};

use crate::bake::{bake_pond_textures, bake_snow_mask_texture};
use crate::presets::{
    SceneKind, ELEM_EAVE_DRIFT, ELEM_FENCE_TOP, ELEM_GROUND, ELEM_POND_TOP, ELEM_ROOF_NORTH,
    ELEM_ROOF_SOUTH, ELEM_STEEP_NORTH, ELEM_STEEP_SOUTH,
};
use crate::scene::WinterView;

fn snow_glint_for(e: &SnowElement) -> f32 {
    // Fresh dry snow sparkles most; wet/old snow sparkles softly.
    let dry = (1.0 - (e.liquid_water_kg_m2 * 2.5).clamp(0.0, 0.7)) as f32;
    let fresh = ((e.albedo() - 0.48) / 0.37).clamp(0.2, 1.0) as f32;
    (0.85 * dry * fresh).clamp(0.0, 1.0)
}

impl WinterView {
    /// Synchronizes lighting, sky backdrop, Rust snow-coverage mask textures,
    /// PBR materials, drift geometry, pond ice appearance, and precipitation
    /// particles with the current simulation state.
    pub(crate) fn sync_visuals(&mut self) {
        self.sync_lighting();
        self.sync_surface_snow();
        self.sync_pond_visuals();
        self.sync_falling_flakes();
    }

    fn sync_lighting(&mut self) {
        let w = self.last_inputs;
        let sun_dir = if w.sun_direction.y > 0.18 {
            w.sun_direction
        } else {
            Vec3::new(0.28, 0.42, 0.86).normalize().unwrap_or(Vec3::Y)
        };
        let sun_lux = match self.kind {
            SceneKind::Thaw => 44_000.0,
            SceneKind::Pond => 26_000.0,
            SceneKind::Warm => 11_000.0,
            _ => self.last_sun_lux.clamp(16_000.0, 38_000.0),
        };
        let sun_tint = match self.kind {
            SceneKind::Thaw => [1.0, 0.97, 0.90],
            SceneKind::Pond => [0.84, 0.92, 1.0],
            SceneKind::Warm => [0.78, 0.82, 0.88],
            SceneKind::Overnight | SceneKind::Steep => [
                0.75 * 0.95 + 0.25 * self.last_sun_color[0].clamp(0.7, 1.1),
                0.75 * 0.98 + 0.25 * self.last_sun_color[1].clamp(0.7, 1.1),
                0.75 * 1.03 + 0.25 * self.last_sun_color[2].clamp(0.7, 1.1),
            ],
        };
        self.scene.clear = match self.kind {
            SceneKind::Thaw => [0.50, 0.72, 0.94, 1.0],
            SceneKind::Pond => [0.24, 0.34, 0.52, 1.0],
            SceneKind::Warm => [0.42, 0.47, 0.53, 1.0],
            SceneKind::Overnight | SceneKind::Steep => [0.62, 0.70, 0.80, 1.0],
        };
        self.scene.ambient_lux = match self.kind {
            SceneKind::Thaw => 6_500.0,
            SceneKind::Pond => 5_500.0,
            SceneKind::Warm => 5_200.0,
            _ => 7_200.0,
        };
        self.scene.lights.clear();
        self.scene.lights.push(LightSource::Sun {
            direction: sun_dir,
            lux: sun_lux,
            color: sun_tint,
        });
        self.scene.lights.push(LightSource::Sun {
            direction: Vec3::new(-0.35, 0.65, -0.68).normalize().unwrap_or(Vec3::Y),
            lux: 4_800.0,
            color: [0.68, 0.82, 1.0],
        });
        Look::realistic().apply_to_scene(&mut self.scene);
    }

    fn sync_surface_snow(&mut self) {
        let w = self.last_inputs;
        let els = self.cover.elements();
        let is_rain = w.precip_mm_per_h > 0.1 && !is_snow_temperature(w.air_temp_c);
        let wetness = if is_rain {
            0.85
        } else if w.air_temp_c > 0.5 && self.cover.state().cumulative_runoff_mm > 0.2 {
            0.35
        } else {
            0.0
        };

        let ground_cov = els[ELEM_GROUND].coverage() as f32;
        let south_cov = els[ELEM_ROOF_SOUTH].coverage() as f32;
        let north_cov = els[ELEM_ROOF_NORTH].coverage() as f32;
        let steep_s_cov = els[ELEM_STEEP_SOUTH].coverage() as f32;
        let steep_n_cov = els[ELEM_STEEP_NORTH].coverage() as f32;
        let fence_cov = els[ELEM_FENCE_TOP].coverage() as f32;

        bake_snow_mask_texture(
            &mut self.scene,
            self.masks.ground_mr,
            ground_cov,
            0.90,
            11,
            true,
        );
        bake_snow_mask_texture(
            &mut self.scene,
            self.masks.roof_south_mr,
            south_cov,
            0.62,
            23,
            false,
        );
        bake_snow_mask_texture(
            &mut self.scene,
            self.masks.roof_north_mr,
            north_cov,
            0.62,
            37,
            false,
        );
        bake_snow_mask_texture(
            &mut self.scene,
            self.masks.steep_south_mr,
            steep_s_cov,
            0.62,
            51,
            false,
        );
        bake_snow_mask_texture(
            &mut self.scene,
            self.masks.steep_north_mr,
            steep_n_cov,
            0.62,
            67,
            false,
        );

        let soil_mat = wet_material(self.base_colors.soil, wetness)
            .with_maps(Maps {
                metal_rough: Some(self.masks.ground_mr),
                ..Maps::NONE
            })
            .with_snow(
                if ground_cov > 0.01 { 1.0 } else { 0.0 },
                els[ELEM_GROUND].albedo() as f32,
                snow_glint_for(&els[ELEM_GROUND]),
                true,
            );
        self.scene.nodes[self.nodes.ground.0].material = soil_mat;

        let slate_base = wet_material(self.base_colors.slate, wetness);
        for (node, tex, cov, elem) in [
            (
                self.nodes.roof_south,
                self.masks.roof_south_mr,
                south_cov,
                &els[ELEM_ROOF_SOUTH],
            ),
            (
                self.nodes.roof_north,
                self.masks.roof_north_mr,
                north_cov,
                &els[ELEM_ROOF_NORTH],
            ),
            (
                self.nodes.steep_south,
                self.masks.steep_south_mr,
                steep_s_cov,
                &els[ELEM_STEEP_SOUTH],
            ),
            (
                self.nodes.steep_north,
                self.masks.steep_north_mr,
                steep_n_cov,
                &els[ELEM_STEEP_NORTH],
            ),
        ] {
            self.scene.nodes[node.0].material = slate_base
                .with_maps(Maps {
                    metal_rough: Some(tex),
                    ..Maps::NONE
                })
                .with_snow(
                    if cov > 0.01 { 1.0 } else { 0.0 },
                    elem.albedo() as f32,
                    snow_glint_for(elem),
                    true,
                );
        }

        let brick_mat = wet_material(self.base_colors.brick, wetness);
        self.scene.nodes[self.nodes.wall_cottage.0].material = brick_mat;
        self.scene.nodes[self.nodes.gable_cottage.0].material = brick_mat;

        let pine_mat = wet_material(self.base_colors.pine, wetness);
        for &p in &self.nodes.fence_posts {
            self.scene.nodes[p.0].material = pine_mat;
        }
        self.scene.nodes[self.nodes.fence_top.0].material = pine_mat.with_snow(
            fence_cov,
            els[ELEM_FENCE_TOP].albedo() as f32,
            snow_glint_for(&els[ELEM_FENCE_TOP]),
            false,
        );
        self.scene.nodes[self.nodes.shed_walls.0].material = pine_mat;

        let shed_bonus = (self.cover.state().cumulative_shed_mm * 0.008).min(0.45);
        let drift_h = (els[ELEM_EAVE_DRIFT].depth_m + shed_bonus).clamp(0.0, 0.65);
        if drift_h > 0.008 {
            self.scene.nodes[self.nodes.eave_drift.0].transform =
                Mat4::translation(Vec3::new(2.9, drift_h * 0.5, -0.22))
                    * Mat4::scale(Vec3::new(2.6, drift_h, 0.72));
            self.scene.nodes[self.nodes.eave_drift.0].material =
                simbiguity_render::catalog_material(
                    "fresh-snow",
                    simbiguity_render::Finish::Raw,
                    0.0,
                    0,
                )
                .with_roughness(0.82)
                .with_snow(1.0, 0.85, 0.7, false);
        } else {
            self.scene.nodes[self.nodes.eave_drift.0].transform =
                Mat4::translation(Vec3::new(2.9, -1.5, -0.22))
                    * Mat4::scale(Vec3::new(0.01, 0.01, 0.01));
        }
    }

    fn sync_pond_visuals(&mut self) {
        let els = self.cover.elements();
        let ice_cm = self.cover.ice().thickness_cm();
        let ice_frac = (ice_cm / 18.0).clamp(0.0, 1.0) as f32;
        let pond_snow_cov = if ice_cm > 1.0 {
            (els[ELEM_POND_TOP].coverage() * 0.65) as f32
        } else {
            0.0
        };
        bake_pond_textures(&mut self.scene, &self.masks, ice_frac, pond_snow_cov);
        let pond_mat = Material::textured(
            Maps {
                albedo: Some(self.masks.pond_albedo),
                metal_rough: Some(self.masks.pond_mr),
                ..Maps::NONE
            },
            1.0,
            0.0,
        )
        .with_ior(if ice_frac > 0.1 { 1.309 } else { 1.333 })
        .with_snow(
            if pond_snow_cov > 0.02 { 1.0 } else { 0.0 },
            els[ELEM_POND_TOP].albedo() as f32,
            0.65,
            true,
        );
        self.scene.nodes[self.nodes.pond_surface.0].material = pond_mat;
        let bar_h = (ice_cm * 0.025).clamp(0.01, 0.75);
        self.scene.nodes[self.nodes.pond_ice_bar.0].transform =
            Mat4::translation(Vec3::new(0.45, 0.04 + bar_h * 0.5, 2.55))
                * Mat4::scale(Vec3::new(0.14, bar_h, 0.14));
    }

    fn sync_falling_flakes(&mut self) {
        let w = self.last_inputs;
        let is_snowing = w.precip_mm_per_h > 0.1 && is_snow_temperature(w.air_temp_c);
        let t_phase = self.cover.state().elapsed_s * 0.0025;
        let wind_x = w.wind.x.clamp(-5.0, 5.0) * 0.08;
        let wind_z = w.wind.z.clamp(-5.0, 5.0) * 0.08;
        for (i, &node) in self.nodes.falling_flakes.iter().enumerate() {
            if !is_snowing {
                self.scene.nodes[node.0].transform = Mat4::translation(Vec3::new(0.0, -10.0, 0.0))
                    * Mat4::scale(Vec3::new(0.01, 0.01, 0.01));
                continue;
            }
            let fi = i as f64;
            let phase = (t_phase * (0.75 + 0.12 * (fi % 4.0)) + fi * 0.37) % 1.0;
            let y = 4.6 - phase * 4.2;
            let base_x = -4.6 + ((i * 7) % 12) as f64 * 0.85;
            let base_z = -2.4 + ((i * 5) % 9) as f64 * 0.68;
            let x = base_x + 0.45 * float::sin(t_phase * 2.1 + fi * 1.7) + wind_x * phase;
            let z = base_z + 0.35 * float::cos(t_phase * 1.8 + fi * 2.3) + wind_z * phase;
            let yaw = t_phase * 1.4 + fi * 0.9;
            let tilt = 0.35 * float::sin(t_phase * 2.3 + fi * 1.3);
            let rot = Quat::from_axis_angle(Vec3::Y, yaw) * Quat::from_axis_angle(Vec3::X, tilt);
            let scale = 0.85 + 0.35 * ((i % 3) as f64 * 0.5);
            self.scene.nodes[node.0].transform = Mat4::translation(Vec3::new(x, y, z))
                * Mat4::rotation(rot)
                * Mat4::scale(Vec3::new(scale, scale, scale));
        }
    }
}
