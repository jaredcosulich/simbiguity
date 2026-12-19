//! Surface weather frame detection and GPU uniform emission helpers for
//! [`super::Encoder`], emitting zero commands on dry scenes (and compiling to
//! zero-cost no-ops when the `surface-weather` feature is disabled).

use super::Encoder;
use crate::commands::CommandBuffer;
#[cfg(feature = "surface-weather")]
use crate::commands::Uniform;
use crate::scene::{Material, Scene};

/// Returns `true` when outdoor terrain or transform-instanced sets carry
/// surface weather participation.
#[cfg(all(feature = "surface-weather", feature = "outdoor"))]
pub(super) fn has_outdoor_weather(scene: &Scene) -> bool {
    scene
        .terrain
        .as_ref()
        .is_some_and(|t| t.material.has_weather())
        || scene.instance_sets.iter().any(|s| s.material.has_weather())
}

/// Returns `false` when either `surface-weather` or `outdoor` is disabled.
#[cfg(not(all(feature = "surface-weather", feature = "outdoor")))]
#[allow(dead_code)]
pub(super) fn has_outdoor_weather(_scene: &Scene) -> bool {
    false
}

/// Returns `true` when `scene.surface_weather` is active and at least one
/// visible node, terrain, or instance set participates in surface weather.
#[cfg(feature = "surface-weather")]
pub(super) fn scene_has_surface_weather(
    scene: &Scene,
    opaque: &[usize],
    glass: &[usize],
    transmissive: &[usize],
) -> bool {
    scene.surface_weather.is_active()
        && (opaque
            .iter()
            .chain(glass.iter())
            .chain(transmissive.iter())
            .any(|&i| scene.nodes[i].material.has_weather())
            || has_outdoor_weather(scene))
}

#[cfg(not(feature = "surface-weather"))]
#[inline]
pub(super) fn scene_has_surface_weather(
    _scene: &Scene,
    _opaque: &[usize],
    _glass: &[usize],
    _transmissive: &[usize],
) -> bool {
    false
}

/// Emits `u_weatherSurface`, `u_weatherSnow`, and `u_weatherAnim` for a PBR
/// draw when `active` is `true`.
#[cfg(feature = "surface-weather")]
pub(super) fn push_pbr_surface_weather(
    scene: &Scene,
    active: bool,
    m: &Material,
    out: &mut CommandBuffer,
) {
    if !active {
        return;
    }
    let t = &m.maps;
    let has_height = m.film_thickness_map.is_none() && t.height.is_some();
    let (ws, wsn, wa) =
        scene
            .surface_weather
            .material_uniforms(&m.weather, has_height, t.packed_surface);
    out.push_vec4(Uniform::WeatherSurface, ws);
    out.push_vec4(Uniform::WeatherSnow, wsn);
    out.push_vec4(Uniform::WeatherAnim, wa);
}

#[cfg(not(feature = "surface-weather"))]
#[inline]
pub(super) fn push_pbr_surface_weather(
    _scene: &Scene,
    _active: bool,
    _m: &Material,
    _out: &mut CommandBuffer,
) {
}

/// Emits `u_glassRain` for a transmissive glass draw when `active` is `true`.
#[cfg(all(feature = "surface-weather", feature = "transmission"))]
pub(super) fn push_glass_rain(scene: &Scene, active: bool, m: &Material, out: &mut CommandBuffer) {
    if !active {
        return;
    }
    let gr = scene.surface_weather.glass_rain_uniform(&m.weather);
    out.push_vec4(Uniform::GlassRain, gr);
}

#[cfg(all(not(feature = "surface-weather"), feature = "transmission"))]
#[inline]
pub(super) fn push_glass_rain(
    _scene: &Scene,
    _active: bool,
    _m: &Material,
    _out: &mut CommandBuffer,
) {
}

impl Encoder<'_> {
    /// Emits `u_weatherAnim` for the SSR pass when active rainfall is driving
    /// puddle ripple perturbations.
    #[cfg(feature = "surface-weather")]
    pub(super) fn push_ssr_weather_anim(&mut self) {
        let rain_str = self.scene.surface_weather.active_rain_strength();
        if rain_str > 0.0 {
            self.out.push_vec4(
                Uniform::WeatherAnim,
                [
                    rain_str as f32,
                    self.scene.surface_weather.time_s as f32,
                    0.0,
                    0.0,
                ],
            );
        }
    }

    #[cfg(not(feature = "surface-weather"))]
    #[inline]
    pub(super) fn push_ssr_weather_anim(&mut self) {}
}

#[cfg(all(test, feature = "surface-weather", feature = "outdoor"))]
mod tests {
    use super::has_outdoor_weather;
    use crate::mesh::Mesh;
    use crate::scene::{InstanceSet, Material, Scene};
    use crate::surface_weather::MaterialWeather;
    use simbiguity_math::Vec3;

    /// Verifies `has_outdoor_weather` returns `false` for dry scenes and `true`
    /// once an outdoor instance set carries surface-weather participation.
    #[test]
    fn has_outdoor_weather_detects_weathered_instance_sets() {
        let mut scene = Scene::new();
        assert!(!has_outdoor_weather(&scene));

        let mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        scene.add_instance_set(InstanceSet {
            mesh,
            material: Material::pbr([0.5; 3], 0.8, 0.0),
            transforms: alloc::vec::Vec::new(),
            lods: alloc::vec::Vec::new(),
            impostor: None,
            casts_shadow: false,
        });
        assert!(!has_outdoor_weather(&scene));

        scene.instance_sets[0].material =
            Material::pbr([0.5; 3], 0.8, 0.0).with_weather(MaterialWeather::outdoor(0.6));
        assert!(has_outdoor_weather(&scene));
    }
}
