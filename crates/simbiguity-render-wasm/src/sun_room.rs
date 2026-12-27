//! Scene assembly, indoor sky IBL, and relighting for the Sun demo's room.

use simbiguity_math::float::{asin, atan2};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::sky_dome::{SkyDome, SkyDomeConfig, DEFAULT_MOON_SEGMENTS};
use simbiguity_render::{LightSource, NodeId, Scene, SkyIbl};
use simbiguity_sky::{PreethamSky, SkyError};

use crate::shadows_scene::window_room;
use crate::sun_scene::{sun_sky, SunSettings, SunSky, NIGHT_VISION_EV100};
use crate::sun_sky_dome::{
    apply_sky_dome, sky_slab_emissive, SUN_DOME_ORIGIN, SUN_MOON_RADIUS, SUN_SKY_DOME_RADIUS,
    SUN_STAR_TIERS,
};

/// Builds a 6-face cube-map `SkyIbl` from `sky` in room coordinates (`+x` =
/// compass bearing `facing`), scaled by `scale` for indoor bounce fill.
#[inline(never)]
pub(crate) fn room_sky_ibl(
    sky: &PreethamSky,
    facing: f64,
    fade: f64,
    night_glow_nits: f64,
    scale: f64,
    version: u64,
    with_ibl: bool,
) -> SkyIbl {
    let eval = |dir: Vec3| -> [f64; 3] {
        let rel = atan2(dir.z, dir.x).to_degrees();
        let az = (facing + rel).rem_euclid(360.0);
        let el = if dir.y >= 0.0 {
            asin(dir.y.clamp(0.0, 1.0)).to_degrees().max(0.5)
        } else {
            8.0
        };
        let r = sky.radiance_at(el, az);
        if dir.y >= 0.0 {
            [
                (r[0] * fade + night_glow_nits) * scale,
                (r[1] * fade + night_glow_nits) * scale,
                (r[2] * fade + night_glow_nits) * scale,
            ]
        } else {
            // Warm oak/plaster floor bounce below the horizon.
            let avg = (r[0] + r[1] + r[2]) * (1.0 / 3.0) * fade + night_glow_nits;
            [avg * 0.42 * scale, avg * 0.34 * scale, avg * 0.24 * scale]
        }
    };
    let (res, top) = if with_ibl {
        (12, simbiguity_render::ibl::IBL_TILE_INNER)
    } else {
        (1, 4)
    };
    let mut ibl = SkyIbl::from_radiance_sized(res, top, eval, version);
    ibl.outdoor = false;
    ibl
}

/// The window room, closed on all four sides, with no light yet, plus the
/// shared night-sky [`SkyDome`] installed outside the window behind the glass.
#[inline(never)]
pub fn sun_room_with_dome() -> (Scene, Option<NodeId>, SkyDome) {
    let mut s = crate::surface_weather_scenes::scene_black();
    let slab = crate::surface_weather_scenes::add_unit_cube(&mut s);
    let plaster = crate::surface_weather_scenes::cat_raw("lime-plaster", 0.9);
    let oak = crate::surface_weather_scenes::cat_raw("oak", 0.55);
    window_room(&mut s, slab, plaster, oak);
    // The fourth wall, behind the camera, so only the window lets sun in.
    crate::surface_weather_scenes::add_block(
        &mut s,
        slab,
        Vec3::new(0.0, 1.3, 2.0),
        Vec3::new(4.0, 2.6, 0.1),
        plaster,
    );
    let sky = s
        .nodes
        .iter()
        .position(|n| n.material.emissive > 0.0)
        .map(NodeId);
    // Push the sky backdrop slab past the sky dome (R = 80 m) and scale it so
    // it fills the entire window from every orbit angle without occluding stars
    // or the Moon.
    if let Some(id) = sky {
        s.node_mut(id).transform = Mat4::translation(Vec3::new(110.0, 1.4, 0.0))
            * Mat4::scale(Vec3::new(0.02, 360.0, 500.0));
    }
    let dome = SkyDome::install(
        &mut s,
        SkyDomeConfig {
            origin: SUN_DOME_ORIGIN,
            radius: SUN_SKY_DOME_RADIUS,
            moon_radius: SUN_MOON_RADIUS,
            star_tiers: SUN_STAR_TIERS,
            moon_segments: DEFAULT_MOON_SEGMENTS,
        },
    );
    // The room's lighting changes dynamically on every `apply` call (from sunny
    // noon down to moonless night), so skip baking static daytime probes from
    // the un-relit sky slab and rely on the per-moment `sky_ibl` instead.
    let mut look =
        simbiguity_render::Look::teaching(simbiguity_render::LookFlags::ALL.without_probes());
    look.governor.set_scale(0.60);
    look.apply_to_scene(&mut s);
    (s, sky, dome)
}

/// The window room, closed on all four sides, with no light yet. Returns
/// it and the node of the sky slab outside the window.
pub fn sun_room() -> (Scene, Option<NodeId>) {
    let (s, sky, _) = sun_room_with_dome();
    (s, sky)
}

/// Lights `scene` (from [`sun_room`]) with `sky`: the sun, the rectangular
/// window portal light, the sky IBL fill, the sky slab outside the window and
/// the camera exposure.
#[inline(never)]
pub fn apply(scene: &mut Scene, sky_node: Option<NodeId>, sky: &SunSky) {
    // Keep only the sun and the single window rectangle area light.
    scene
        .lights
        .retain(|l| !matches!(l, LightSource::Area { .. }));
    let sun = scene.set_daylight(&sky.daylight);
    // Window opening in `window_room`: x = 2.0, y ∈ [0.8, 2.0], z ∈ [-0.7, 0.7].
    // Placing the rectangular emitter just inside the glass (x = 1.94) with
    // right = +Z, up = +Y makes its emitting normal right × up = −X (into room).
    let window_area = 1.4 * 1.2;
    let window_lumens = core::f64::consts::PI * sky.window_nits * window_area * 0.45;
    if window_lumens > 1e-6 {
        scene.lights.push(LightSource::rect(
            Vec3::new(1.94, 1.4, 0.0),
            Vec3::Z,
            Vec3::Y,
            1.4,
            1.2,
            window_lumens,
            8.0,
            sky.window_color,
        ));
    }
    scene.sky_ibl = Some(sky.sky_ibl.clone());
    scene.shadows.clear();
    crate::surface_weather_scenes::add_shadow(
        scene,
        sun,
        simbiguity_render::shadow::SUN_ANGULAR_RADIUS,
    );
    scene.ev100 = sky.ev100;
    scene.post.vision = sky.ev100 < NIGHT_VISION_EV100;
    if let Some(id) = sky_node {
        let m = &mut scene.node_mut(id).material;
        m.color = sky.window_color;
        m.emissive = sky_slab_emissive(sky);
    }
}

/// Lights `scene` with `sky` and populates its [`SkyDome`].
pub fn apply_with_dome(scene: &mut Scene, sky_node: Option<NodeId>, dome: &SkyDome, sky: &SunSky) {
    apply(scene, sky_node, sky);
    apply_sky_dome(scene, dome, sky);
}

/// The room lit for `settings`, with its night-sky dome populated when dark.
pub fn sun_scene(settings: SunSettings) -> Result<(Scene, Option<NodeId>, SunSky), SkyError> {
    let (mut scene, node, dome) = sun_room_with_dome();
    let sky = sun_sky(settings)?;
    apply_with_dome(&mut scene, node, &dome, &sky);
    Ok((scene, node, sky))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `sun_room_with_dome` installs a hidden sky dome behind the window, and
    /// `apply_with_dome` populates it at night and clears it in daylight.
    #[test]
    fn sun_room_with_dome_and_apply_with_dome_toggle_night_and_day() {
        let (mut scene, sky_node, dome) = sun_room_with_dome();
        assert!(sky_node.is_some());
        assert!(!dome.moon_visible(&scene));
        assert_eq!(dome.star_instance_count(&scene), 0);

        let night = sun_sky(SunSettings {
            place: 0,
            date: 4, // 4 Dec full moon
            hour: 22.0,
            turbidity: 1,
            facing: 2,
        })
        .unwrap();
        apply_with_dome(&mut scene, sky_node, &dome, &night);
        assert!(dome.moon_visible(&scene));
        assert!(dome.star_instance_count(&scene) > 0);

        let noon = sun_sky(SunSettings {
            place: 0,
            date: 1,
            hour: 12.0,
            turbidity: 1,
            facing: 2,
        })
        .unwrap();
        apply_with_dome(&mut scene, sky_node, &dome, &noon);
        assert!(!dome.moon_visible(&scene));
        assert_eq!(dome.star_instance_count(&scene), 0);
    }
}
