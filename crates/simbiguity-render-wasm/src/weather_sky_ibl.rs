//! Dynamic 256×256 prefiltered sky + cloud IBL construction and cache-key
//! hashing for [`crate::weather::WeatherView`].

use simbiguity_math::Vec3;
use simbiguity_render::clouds::{CloudLayer, CloudNoiseVolume};
use simbiguity_render::SkyIbl;

use crate::weather_scene::WeatherSettings;

/// Computes a quantized 64-bit cache key for [`crate::weather::WeatherView`]'s
/// prefiltered sky IBL so sun/weather changes trigger a 256×256 rebuild while
/// steady animation frames reuse the cached atlas.
pub(crate) fn sky_ibl_cache_key(settings: &WeatherSettings, layer: &CloudLayer) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    let mix = |acc: &mut u64, bits: u64| {
        *acc ^= bits;
        *acc = acc.wrapping_mul(0x0000_0100_0000_01b3);
    };
    mix(&mut h, settings.place as u64);
    mix(&mut h, settings.date as u64);
    mix(&mut h, (settings.hour * 6.0) as u64);
    mix(&mut h, settings.facing as u64);
    mix(&mut h, settings.seed as u64);
    mix(&mut h, (layer.cover * 100.0) as u64);
    mix(&mut h, layer.kind as u64);
    h
}

/// Evaluates directional clear/overcast sky + sun-disk radiance (cd/m²) for
/// `layer` along unit direction `dir`.
pub(crate) fn eval_weather_sky_radiance(layer: &CloudLayer, dir: Vec3) -> [f64; 3] {
    let sun_dir = layer.sun_direction.normalize().unwrap_or(Vec3::Y);
    let sun_col = layer.sun_color.map(f64::from);
    let sky_col = layer.sky_color.map(f64::from);
    let sun_lux = layer.sun_lux;
    let sky_nits = layer.sky_nits;
    let cover = layer.cover.clamp(0.0, 1.0);

    let up = dir.y.clamp(0.0, 1.0);
    let horiz = simbiguity_math::float::powf(1.0 - up, 3.2);
    let mut rad = core::array::from_fn(|k| {
        let clear_c = sky_col[k] * 0.78 + (0.78 - sky_col[k] * 0.78) * horiz;
        let over_c = 0.66 + 0.19 * horiz;
        let c = clear_c + (over_c - clear_c) * cover * 0.75;
        let base = c * sky_nits * 1.15;
        if dir.y < 0.0 {
            base * 0.35
        } else {
            base
        }
    });
    if sun_dir.y > -0.04 && sun_lux > 0.0 {
        let cs = dir.dot(sun_dir).clamp(0.0, 1.0);
        let glow = cs.powi(18) * 0.06 + cs.powi(64) * 0.45;
        let disc = ((cs - 0.9993) / 0.0005).clamp(0.0, 1.0);
        let sun_boost = (sun_lux / core::f64::consts::PI) * (glow + disc * disc * 6.0);
        for k in 0..3 {
            rad[k] += sun_col[k] * sun_boost;
        }
    }
    rad
}

/// Builds a 256×256 prefiltered [`SkyIbl`] incorporating both `layer`'s sun/sky
/// radiance and active volumetric cloud deck.
pub(crate) fn build_weather_sky_ibl(
    layer: &CloudLayer,
    cloud_volume: &CloudNoiseVolume,
    outdoor: bool,
    version: u64,
) -> SkyIbl {
    let clouds = layer.is_active().then_some((layer, cloud_volume));
    let mut ibl =
        SkyIbl::from_sky_and_clouds(16, |d| eval_weather_sky_radiance(layer, d), clouds, version);
    ibl.outdoor = outdoor;
    ibl
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weather::WeatherView;

    /// `sky_ibl_cache_key` changes whenever sun hour, seed, or cloud cover
    /// changes, and `WeatherView::set` refreshes its `>= 256²` `SkyIbl` version
    /// when time of day advances.
    #[test]
    fn weather_sky_ibl_refreshes_on_sun_or_weather_change() {
        let settings = WeatherSettings {
            hour: 10.0,
            ..WeatherSettings::default()
        };
        let mut view = WeatherView::new(settings).expect("weather view");
        let ibl1 = view.room.scene.sky_ibl.as_ref().expect("initial sky ibl");
        assert!(ibl1.tile_inner >= 256);
        let v1 = ibl1.version;

        // Advancing sun hour by 3 hours changes cache key and rebuilds SkyIbl.
        let mut later = settings;
        later.hour = 13.5;
        view.set(later).expect("update weather hour");
        let ibl2 = view.room.scene.sky_ibl.as_ref().expect("refreshed sky ibl");
        assert!(ibl2.tile_inner >= 256);
        assert!(
            ibl2.version > v1,
            "expected SkyIbl version bump on hour change"
        );

        // Key is sensitive to cloud cover changes too.
        let mut l1 = CloudLayer::cumulus(900.0, 0.20);
        l1.sun_direction = Vec3::new(0.4, 0.8, 0.4).normalize().unwrap();
        let mut l2 = l1;
        l2.cover = 0.80;
        assert_ne!(
            sky_ibl_cache_key(&settings, &l1),
            sky_ibl_cache_key(&settings, &l2)
        );
        let sun_rad = eval_weather_sky_radiance(&l1, l1.sun_direction);
        let opp_rad = eval_weather_sky_radiance(&l1, -l1.sun_direction);
        assert!(sun_rad[0] > opp_rad[0]);
    }
}
