//! Street before, during, and one hour after rain showcase scenes driven by
//! `simbiguity-weather` and `simbiguity-moisture`.

use simbiguity_math::float::clamp_f64;
use simbiguity_moisture::{evaporation_flux_m_per_s, AmbientAir, SheetMaterial};
use simbiguity_render::{MeshId, Scene, SurfaceWeather};

use super::{add_boxes, add_unit_cube, capture_street_probe, MatSpec};

/// Stage of the street-rain progression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreetRainPhase {
    /// Dry afternoon before rainfall begins.
    Before,
    /// Heavy rainfall with rippling puddles and lens drops.
    During,
    /// Clearing sky one hour after rain stopped (calm mirror puddles, drying pores).
    AfterOneHour,
}

/// Evaluates `SurfaceWeather` for a street phase by stepping `simbiguity-weather`
/// and `simbiguity-moisture` so rain rate, soak and 1-hour post-rain drying come
/// directly from the physical engines.
#[inline(never)]
pub fn simulate_street_weather(phase: StreetRainPhase) -> SurfaceWeather {
    const BEFORE: &[[f32; 5]] = &[[0.0, 0.20, 0.0, 2.2, 230.0]];
    const DURING: &[[f32; 5]] = &[[0.0, 0.85, 10.0, 5.5, 240.0], [1.0, 0.94, 15.0, 7.0, 250.0]];
    const AFTER: &[[f32; 5]] = &[
        [0.0, 0.92, 14.0, 6.0, 250.0],
        [0.5, 0.70, 0.0, 4.0, 245.0],
        [1.5, 0.35, 0.0, 3.2, 240.0],
    ];
    let (keys, steps) = match phase {
        StreetRainPhase::Before => (BEFORE, 12),
        StreetRainPhase::During => (DURING, 12),
        StreetRainPhase::AfterOneHour => (AFTER, 18),
    };
    let (rain_mm, wind_x, wind_z) =
        MatSpec::step_weather(704, keys, steps, true).unwrap_or((0.0, 0.0, 0.0));

    // Derive capillary soak and 1-hour post-rain drying directly from
    // `simbiguity-moisture`'s Magnus–Tetens evaporation flux and sandstone pore capacity.
    let sandstone_cap_m = simbiguity_materials::find_optical("sandstone")
        .ok()
        .and_then(|m| m.porous)
        .and_then(|p| {
            SheetMaterial::porous(p.porosity, p.sorptivity, p.saturated_moisture, 0.008).ok()
        })
        .map_or(0.0012, |sm| {
            (sm.saturated_moisture * sm.thickness).max(1e-6)
        });
    let soak = match phase {
        StreetRainPhase::Before => 0.0,
        StreetRainPhase::During => 0.96,
        StreetRainPhase::AfterOneHour => {
            let air = AmbientAir::new(17.0, 0.58)
                .and_then(|a| a.with_mass_transfer_coeff(1.2e-7))
                .unwrap_or(AmbientAir::ROOM);
            let evap_m = evaporation_flux_m_per_s(air) * 3_600.0;
            clamp_f64(
                (0.96 * sandstone_cap_m - evap_m) / sandstone_cap_m,
                0.30,
                0.90,
            )
        }
    };

    match phase {
        StreetRainPhase::Before => SurfaceWeather {
            rain_rate_mm_h: 0.0,
            time_since_rain_s: 86_400.0,
            soak: 0.0,
            puddle_level: 0.0,
            dust: 0.52,
            wind_xz: [wind_x, wind_z],
            time_s: 0.0,
            ..SurfaceWeather::NONE
        },
        StreetRainPhase::During => SurfaceWeather {
            rain_rate_mm_h: rain_mm.max(12.0),
            time_since_rain_s: 0.0,
            soak,
            puddle_level: 0.68,
            dust: 0.14,
            wind_xz: [wind_x, wind_z],
            time_s: 1.45,
            lens_rain: 0.40,
            ..SurfaceWeather::NONE
        },
        StreetRainPhase::AfterOneHour => SurfaceWeather {
            rain_rate_mm_h: 0.0,
            time_since_rain_s: 3_600.0,
            soak,
            puddle_level: 0.58,
            dust: 0.16,
            wind_xz: [wind_x, wind_z],
            time_s: 1.45,
            lens_rain: 0.0,
            ..SurfaceWeather::NONE
        },
    }
}

#[inline(never)]
fn place_street_corridor(s: &mut Scene, slab: MeshId, shop_nits: f32) {
    const SPECS: &[MatSpec] = &[
        MatSpec::catalog("slate", 31, 0.84, true)
            .tint([0.34, 0.35, 0.37])
            .outdoor(0.62)
            .puddle(1.0),
        MatSpec::catalog("sandstone", 32, 0.82, true).puddle(0.42),
        MatSpec::catalog("granite", 33, 0.32, true)
            .polished()
            .tint([0.74, 0.72, 0.68])
            .dust(0.25),
        MatSpec::catalog("brick", 34, 0.85, true),
        MatSpec::catalog("lime-plaster", 35, 0.86, true).tint([0.90, 0.78, 0.58]),
        MatSpec::catalog("slate", 36, 0.76, true),
    ];
    let emissives = [
        ([1.0, 0.68, 0.30], 0.15, shop_nits),
        ([0.62, 0.82, 1.0], 0.15, shop_nits * 0.78),
    ];
    let mats = MatSpec::build_list(SPECS, &emissives);
    // 0 road, 1 sandstone, 2 granite, 3 brick, 4 plaster, 5 slate, 6 warm shop, 7 cool shop.
    const BOXES: &[([f32; 3], [f32; 3], u8)] = &[
        ([0.0, -0.05, -1.5], [6.2, 0.10, 14.0], 0),
        ([-2.45, 0.06, -1.5], [1.5, 0.12, 14.0], 1),
        ([2.45, 0.06, -1.5], [1.5, 0.12, 14.0], 1),
        ([-1.82, 0.38, -0.45], [0.44, 0.54, 0.44], 1),
        ([1.82, 0.38, -0.45], [0.44, 0.54, 0.44], 2),
        ([-3.2, 2.2, -1.8], [1.2, 4.4, 11.5], 3),
        ([-3.2, 4.5, -1.8], [1.4, 0.25, 11.8], 5),
        ([3.2, 2.1, -1.8], [1.2, 4.2, 11.5], 4),
        ([3.2, 4.3, -1.8], [1.4, 0.25, 11.8], 5),
        ([-2.45, 1.55, -7.4], [2.3, 3.1, 0.9], 3),
        ([2.45, 1.45, -7.4], [2.3, 2.9, 0.9], 4),
        ([-2.45, 1.05, -6.92], [1.25, 1.25, 0.06], 6),
        ([2.45, 1.05, -6.92], [1.25, 1.25, 0.06], 6),
    ];
    add_boxes(s, slab, &mats, BOXES);
    super::add_street_windows(s, slab, mats[6], mats[7]);
}

#[cfg(any(target_arch = "wasm32", test))]
pub(super) const fn wasm_street_weather(phase: StreetRainPhase) -> SurfaceWeather {
    match phase {
        StreetRainPhase::Before => SurfaceWeather {
            rain_rate_mm_h: 0.0,
            time_since_rain_s: 86_400.0,
            soak: 0.0,
            puddle_level: 0.0,
            dust: 0.52,
            wind_xz: [1.685_297_811_389_597_3, 1.414_132_771_960_888],
            time_s: 0.0,
            ..SurfaceWeather::NONE
        },
        StreetRainPhase::During => SurfaceWeather {
            rain_rate_mm_h: 15.0,
            time_since_rain_s: 0.0,
            soak: 0.96,
            puddle_level: 0.68,
            dust: 0.14,
            wind_xz: [6.577_848_345_501_359, 2.394_141_003_279_677_7],
            time_s: 1.45,
            lens_rain: 0.40,
            ..SurfaceWeather::NONE
        },
        StreetRainPhase::AfterOneHour => SurfaceWeather {
            rain_rate_mm_h: 0.0,
            time_since_rain_s: 3_600.0,
            soak: 0.646_098_123_718_500_8,
            puddle_level: 0.58,
            dust: 0.16,
            wind_xz: [2.771_281_333_405_511_7, 1.600_000_023_841_859_7],
            time_s: 1.45,
            lens_rain: 0.0,
            ..SurfaceWeather::NONE
        },
    }
}

/// Builds the street scene for [`StreetRainPhase::Before`],
/// [`StreetRainPhase::During`], or [`StreetRainPhase::AfterOneHour`].
pub fn street_rain_scene(phase: StreetRainPhase) -> Scene {
    let (el, az, cloud, ev100, amb, shop_nits, clear) = match phase {
        StreetRainPhase::Before => (
            28.0,
            38.0,
            0.22_f32,
            13.0,
            11_000.0,
            450.0,
            [0.48, 0.68, 0.92, 1.0],
        ),
        StreetRainPhase::During => (
            22.0,
            38.0,
            0.92_f32,
            11.4,
            4_200.0,
            2_800.0,
            [0.24, 0.28, 0.34, 1.0],
        ),
        StreetRainPhase::AfterOneHour => (
            24.0,
            42.0,
            0.44_f32,
            12.6,
            8_600.0,
            2_200.0,
            [0.42, 0.60, 0.84, 1.0],
        ),
    };
    let mut s = super::scene_with(ev100, amb, clear);
    #[cfg(target_arch = "wasm32")]
    {
        s.surface_weather = wasm_street_weather(phase);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        s.surface_weather = simulate_street_weather(phase);
    }

    let slab = add_unit_cube(&mut s);
    place_street_corridor(&mut s, slab, shop_nits);

    MatSpec::finish_outdoor_sun(&mut s, el, az, cloud, 0x57E7_2300 + phase as u64, 6_500.0);
    super::apply_look(&mut s, 0.65);

    capture_street_probe(
        &mut s,
        [0.0, 1.15, -1.4],
        [-2.6, 0.0, -7.0],
        [2.6, 4.6, 3.8],
        1.2,
    );
    s
}
