//! Scene-wide lived-in room aging parameters, material wear families,
//! museum-conservation light-dose sun fade, metallic tarnish, traffic dust
//! suppression, and 4-channel RGBA8 per-vertex wear encoding.

use simbiguity_math::{clamp_f32, clamp_f64, float};

use crate::metal;
use crate::noise::Noise;
use crate::smoothstep;
use crate::weathering::{dust_thickness_um, Environment};

/// Scene-wide lived-in aging parameters driving dust, scuffs, edge wear,
/// brass tarnish, handling smudges, and window sun fade.
///
/// - [`Self::age_years`]: elapsed time in years (`0` = brand new, identity;
///   `40` = typical lived-in period room; `100` = century old).
/// - [`Self::use_level`]: occupancy and handling intensity in `0..=1`
///   (`0` = shut up and undisturbed; `0.5` = lived-in room; `1.0` = busy
///   family home with swept corridors, deep scuffs, and handled brass).
/// - [`Self::environment`]: ambient dust flux and humidity category
///   ([`Environment`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LivedIn {
    /// Age of the room and its contents in years (`>= 0`).
    pub age_years: f64,
    /// Occupancy / handling intensity (`0..=1`).
    pub use_level: f64,
    /// Ambient humidity and dust deposition regime.
    pub environment: Environment,
}

impl LivedIn {
    /// Brand-new identity state: `age_years = 0.0`, producing `[0, 0, 0, 0]`
    /// wear on every vertex regardless of geometry.
    pub const NEW: LivedIn = LivedIn {
        age_years: 0.0,
        use_level: 0.0,
        environment: Environment::DryRoom,
    };

    /// Default lived-in room state: 40 years old, moderate use (`0.5`), dry
    /// heated indoor room.
    pub const DEFAULT: LivedIn = LivedIn {
        age_years: 40.0,
        use_level: 0.5,
        environment: Environment::DryRoom,
    };
}

impl Default for LivedIn {
    fn default() -> LivedIn {
        LivedIn::DEFAULT
    }
}

/// Material family governing how per-vertex wear channels map to bare
/// substrate colour, tint shift (sun fade vs. oxide tarnish), and sensitivity
/// to edge wear and fingerprints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WearFamily {
    /// Varnished or waxed timber (oak, walnut, mahogany): wears to pale bare
    /// wood on edges and traffic lanes, collects fingerprints on gloss finish.
    VarnishedWood,
    /// Painted timber joinery and trim: chips/wears through paint to pale wood.
    PaintedWood,
    /// Brass, copper, iron, steel and hardware: tarnishes in crevices, shows
    /// handling smudges and stays polished on frequently touched convexities.
    Metal,
    /// Woven textiles, curtains, upholstery and rugs: fades under cumulative
    /// daylight exposure according to ISO 105-B02 Blue Wool reciprocity.
    Fabric,
    /// Lime plaster, wallpaper and painted walls: catches corner dust and gentle
    /// sun warming.
    Plaster,
    /// Stone, marble, slate, brick and glazed ceramics: resists edge wear,
    /// collects dust on upward ledges.
    Stone,
}

#[inline(never)]
fn scale_add_rgb(c: [f32; 3], scale: f32, add: [f32; 3]) -> [f32; 3] {
    let mut out = [0.0f32; 3];
    for i in 0..3 {
        out[i] = clamp_f32(c[i] * scale + add[i], 0.0, 1.0);
    }
    out
}

impl WearFamily {
    /// Maps a `simbiguity-materials` catalog id to its [`WearFamily`].
    #[inline(never)]
    pub fn from_catalog(id: &str) -> WearFamily {
        const GROUPS: [(WearFamily, &[u8]); 5] = [
            (WearFamily::PaintedWood, b"painted-wood painted-pine"),
            (
                WearFamily::VarnishedWood,
                b"oak walnut pine mahogany teak cedar beech wood floorboards pine-floorboards",
            ),
            (
                WearFamily::Metal,
                b"brass copper bronze iron cast-iron steel brushed-steel chrome chromium gold silver aluminium pewter tin lead",
            ),
            (
                WearFamily::Fabric,
                b"linen wool wool-carpet cotton velvet silk satin felt canvas carpet rug tapestry damask cloth fabric leather",
            ),
            (
                WearFamily::Stone,
                b"stone marble slate granite limestone brick terracotta ceramic porcelain clay tile concrete",
            ),
        ];
        let needle = id.as_bytes();
        for (fam, list) in GROUPS {
            let mut s = 0usize;
            for i in 0..=list.len() {
                if i == list.len() || list[i] == b' ' {
                    if &list[s..i] == needle {
                        return fam;
                    }
                    s = i + 1;
                }
            }
        }
        WearFamily::Plaster
    }

    /// Returns `(wear_bare_rgb, wear_tint_rgb, is_metal_tarnish)` shader targets
    /// derived from this family and the material's resolved linear RGB albedo.
    #[inline(never)]
    pub fn targets(self, base_rgb: [f32; 3]) -> ([f32; 3], [f32; 3], bool) {
        let c = scale_add_rgb(base_rgb, 1.0, [0.0; 3]);
        let lum = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        const TABLE: [[f32; 8]; 6] = [
            [0.45, 0.34, 0.25, 0.14, 0.85, 0.06, 0.04, 0.01],
            [0.0, 0.62, 0.48, 0.30, 0.90, 0.05, 0.04, 0.02],
            [
                1.06,
                0.0,
                0.0,
                0.0,
                0.0,
                metal::OXIDE[0] as f32,
                metal::OXIDE[1] as f32,
                metal::OXIDE[2] as f32,
            ],
            [0.55, 0.0, 0.0, 0.0, 0.28, 0.0, 0.0, 0.0],
            [0.0, 0.78, 0.75, 0.69, 0.55, 0.0, 0.0, 0.0],
            [0.85, 0.14, 0.14, 0.13, 0.90, 0.04, 0.04, 0.03],
        ];
        let row = TABLE[self as usize];
        let mut ba = [row[1], row[2], row[3]];
        let mut ta = [row[5], row[6], row[7]];
        if matches!(self, WearFamily::Fabric) {
            let b = clamp_f32(lum * 0.55 + 0.38, 0.45, 0.92);
            ba = [b * 0.45; 3];
            ta = [b * 0.72; 3];
        } else if matches!(self, WearFamily::Plaster) {
            let b = clamp_f32(lum * 0.65 + 0.28, 0.35, 0.90);
            ta = [b * 0.45; 3];
        }
        (
            scale_add_rgb(c, row[0], ba),
            scale_add_rgb(c, row[4], ta),
            matches!(self, WearFamily::Metal),
        )
    }
}

/// Cached per-vertex geometric quantities baked once from the room geometry
/// and reused whenever [`LivedIn`] sliders move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VertexWearGeometry {
    /// World-space vertex position, metres.
    pub position: [f64; 3],
    /// World-space unit surface normal (`+Y` up).
    pub normal: [f64; 3],
    /// Short-range hemisphere ambient occlusion (`0` = tight crevice, `1` = open).
    pub ao: f64,
    /// Discrete signed mean curvature in `m⁻¹` (`> 0` convex edge, `< 0` concave groove).
    pub curvature: f64,
    /// Cosine-weighted daylight factor (`0..=1`: fraction of hemisphere reaching sky/window).
    pub daylight_factor: f64,
    /// Horizontal distance in metres from this vertex to the nearest walking traffic path.
    pub traffic_distance_m: f64,
}

/// Just-noticeable-fade (JNF) cumulative light dose in megalux-hours (Mlux·h)
/// for ISO 105-B02 Blue Wool class `1..=8`, anchored to Michalski's Canadian
/// Conservation Institute table (BW1 = `0.3` Mlux·h, doubling per class step).
pub fn blue_wool_jnf_mlux_h(blue_wool_class: u8) -> f64 {
    let cls = blue_wool_class.clamp(1, 8);
    let step = u32::from(cls - 1);
    0.3 * f64::from(1u32 << step)
}

/// Cumulative daylight exposure in megalux-hours (`Mlux·h`) under museum
/// conservation reciprocity:
/// `dose = daylight_factor × exterior_lux × hours_per_year × years × 1e-6`.
pub fn light_dose_mlux_h(
    daylight_factor: f64,
    exterior_lux: f64,
    hours_per_year: f64,
    years: f64,
) -> f64 {
    if !daylight_factor.is_finite()
        || !exterior_lux.is_finite()
        || !hours_per_year.is_finite()
        || !years.is_finite()
        || daylight_factor <= 0.0
        || exterior_lux <= 0.0
        || hours_per_year <= 0.0
        || years <= 0.0
    {
        return 0.0;
    }
    daylight_factor * exterior_lux * hours_per_year * years * 1e-6
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn exp_sat(x: f64) -> f64 {
    clamp_f64(1.0 - float::exp(-x), 0.0, 1.0)
}

/// Monotone sun-fade fraction (`0..=1`) from cumulative light dose `dose_mlux_h`
/// (Mlux·h) and ISO 105-B02 `blue_wool_class` (`1..=8`).
///
/// Returns exact `0.0` at zero dose, and reaches the just-noticeable-fade
/// threshold (`1 - exp(-0.05) ≈ 0.049`) at `dose_mlux_h == blue_wool_jnf_mlux_h(class)`
/// so the dose required for any fixed fade level doubles per Blue Wool step.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn sun_fade(dose_mlux_h: f64, blue_wool_class: u8) -> f64 {
    if dose_mlux_h <= 0.0 || !dose_mlux_h.is_finite() {
        return 0.0;
    }
    exp_sat(0.05 * (dose_mlux_h / blue_wool_jnf_mlux_h(blue_wool_class)))
}

/// Metallic tarnish mask (`0..=1`) rising with concave crevice geometry
/// (`curvature < 0`), cavity sheltering (`1 - ao`), ambient `humidity`
/// (`0..=1`), and `age_years`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn tarnish(curvature: f64, ao: f64, humidity: f64, age_years: f64) -> f64 {
    if age_years <= 0.0 || humidity <= 0.0 || !(age_years + humidity + curvature + ao).is_finite() {
        return 0.0;
    }
    let hum = clamp_f64(humidity, 0.0, 1.0);
    let crevice = smoothstep(0.0, 8.0, (-curvature).max(0.0));
    let cavity = 1.0 - clamp_f64(ao, 0.0, 1.0);
    let rate = (0.012 + 0.065 * hum * hum) * (0.25 + 0.45 * cavity + 0.55 * crevice);
    exp_sat(rate * age_years)
}

/// Dust multiplier (`0..=1`) along a walking corridor of half-width `width_m`:
/// footsteps resuspend settled dust at `distance_to_path_m ≈ 0`, while points
/// beyond `width_m` keep full undisturbed dust (`1.0`).
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn traffic_suppression(distance_to_path_m: f64, width_m: f64) -> f64 {
    if width_m <= 0.0 || !width_m.is_finite() || !distance_to_path_m.is_finite() {
        return 1.0;
    }
    let d = distance_to_path_m.max(0.0);
    let t = smoothstep(width_m * 0.2, width_m, d);
    clamp_f64(0.08 + 0.92 * t, 0.0, 1.0)
}

#[inline]
fn wrap_unit(x: f64) -> f64 {
    clamp_f64(x - float::floor(x), 0.0, 0.999_999)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn to_u8_norm(x: f64) -> u8 {
    if x <= 0.0 || !x.is_finite() {
        return 0;
    }
    (clamp_f64(x, 0.0, 1.0) * 255.0 + 0.5).min(255.0) as u8
}

/// Evaluates the 4-channel RGBA8 vertex wear encoding `[R, G, B, A]` for one
/// vertex:
/// - `R`: settled dust cover (zero on downward faces, suppressed on walking lanes),
/// - `G`: worn through (convex edge wear + floor traffic scuffs),
/// - `B`: handling smudge / fingerprints,
/// - `A`: tint shift toward `u_wearTint` (sun fade on fabric, oxide tarnish on metal).
///
/// [`LivedIn::NEW`] (`age_years == 0`) always returns `[0, 0, 0, 0]`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
pub fn vertex_wear(
    family: WearFamily,
    lived_in: LivedIn,
    geo: &VertexWearGeometry,
    noise: &Noise,
) -> [u8; 4] {
    if lived_in.age_years <= 0.0 || !lived_in.age_years.is_finite() {
        return [0, 0, 0, 0];
    }
    const EDGE_W: [f64; 6] = [1.0, 1.10, 0.18, 0.42, 0.30, 0.22];
    const SMUDGE_W: [f64; 6] = [0.55, 0.45, 1.0, 0.0, 0.0, 0.25];
    let fi = family as usize;
    let age = lived_in.age_years;
    let use_l = if lived_in.use_level.is_finite() {
        clamp_f64(lived_in.use_level, 0.0, 1.0)
    } else {
        0.0
    };
    let ao_c = clamp_f64(geo.ao, 0.0, 1.0);
    let u = wrap_unit(geo.position[0] * 0.55 + geo.position[1] * 0.31);
    let v = wrap_unit(geo.position[2] * 0.55 + geo.position[1] * 0.23);

    let near_floor = geo.position[1] < 0.15;
    let has_dust = geo.normal[1] > 0.0;
    let has_edge = geo.curvature > 0.5 && use_l > 0.0;
    let has_scuff = near_floor && geo.normal[1] > 0.5 && use_l > 0.0;
    let reach = if geo.position[1] >= 0.20 && geo.position[1] <= 1.90 {
        1.0
    } else {
        0.0
    };
    let smudge_scale = SMUDGE_W[fi] * reach * ao_c;
    let has_smudge = use_l > 0.0 && smudge_scale > 0.05;

    let n_patch = if has_dust || has_edge || has_scuff || has_smudge {
        noise.fbm(u, v, 5, 5, 2, 0.5) * 0.5 + 0.5
    } else {
        0.5
    };

    let dust_val = if !has_dust {
        0.0
    } else {
        let len2 = geo.normal[0] * geo.normal[0]
            + geo.normal[1] * geo.normal[1]
            + geo.normal[2] * geo.normal[2];
        if len2 <= 1e-24 {
            0.0
        } else {
            let up = geo.normal[1] / float::sqrt(len2);
            let slope_factor = up * up;
            let shelter = 0.55 + 0.45 * (1.0 - ao_c);
            let age_cover = exp_sat(dust_thickness_um(age, lived_in.environment) / 120.0);
            let raw_dust = clamp_f64(
                slope_factor * shelter * age_cover * (0.65 + 0.35 * n_patch),
                0.0,
                1.0,
            );
            if near_floor {
                let sweep = smoothstep(0.05, 0.45, use_l);
                raw_dust * (1.0 - sweep * (1.0 - traffic_suppression(geo.traffic_distance_m, 0.62)))
            } else {
                raw_dust * (1.0 - 0.22 * use_l * ao_c)
            }
        }
    };

    let ew = if has_edge {
        let age_f = exp_sat(age * (0.04 + 0.08 * use_l));
        let curv_f = smoothstep(0.5, 14.0, geo.curvature);
        clamp_f64(
            curv_f * age_f * use_l * (0.55 + 0.45 * n_patch) * 1.35,
            0.0,
            1.0,
        ) * EDGE_W[fi]
    } else {
        0.0
    };
    let mut scuff = 0.0;
    if has_scuff {
        let corridor = 1.0 - smoothstep(0.14, 0.62, geo.traffic_distance_m);
        if corridor > 0.0 {
            let age_f = exp_sat(age * (0.03 + 0.06 * use_l));
            scuff = corridor * age_f * use_l * (0.35 + 0.65 * smoothstep(0.28, 0.78, n_patch));
        }
    }
    let worn_val = ew.max(scuff);

    let smudge_val = if has_smudge {
        let h = use_l * exp_sat(age / 15.0);
        let print_area = smoothstep(0.56 - 0.20 * h, 0.78 - 0.12 * h, n_patch);
        print_area * h * smudge_scale
    } else {
        0.0
    };

    let dose = light_dose_mlux_h(geo.daylight_factor, 10_000.0, 3_000.0, age);
    let tint_val = match family {
        WearFamily::Fabric => sun_fade(dose, 6),
        WearFamily::Metal => {
            let raw_t = tarnish(geo.curvature, ao_c, lived_in.environment.humidity(), age);
            let polish = use_l * ao_c * (0.35 + 0.65 * smoothstep(-1.0, 6.0, geo.curvature));
            raw_t * (1.0 - 0.85 * polish)
        }
        WearFamily::VarnishedWood | WearFamily::PaintedWood => 0.35 * sun_fade(dose, 7),
        WearFamily::Plaster | WearFamily::Stone => 0.28 * sun_fade(dose, 7),
    };

    [
        to_u8_norm(dust_val),
        to_u8_norm(worn_val),
        to_u8_norm(smudge_val),
        to_u8_norm(tint_val),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Acceptance value (`light_dose_ten_years_two_percent_daylight_factor`):
    /// 2% daylight factor under 10,000 lx exterior diffuse light for 3,000 h/yr
    /// over 10 years equals 6.0 Mlux·h within 1e-9.
    #[test]
    fn light_dose_ten_years_two_percent_daylight_factor() {
        let dose = light_dose_mlux_h(0.02, 10_000.0, 3_000.0, 10.0);
        assert!(
            (dose - 6.0).abs() <= 1e-9,
            "expected 6.0 Mlux·h, got {dose}"
        );
        assert_eq!(light_dose_mlux_h(0.0, 10_000.0, 3_000.0, 10.0), 0.0);
        assert_eq!(light_dose_mlux_h(-0.1, 10_000.0, 3_000.0, 10.0), 0.0);
        assert_eq!(light_dose_mlux_h(f64::NAN, 10_000.0, 3_000.0, 10.0), 0.0);
    }

    /// Acceptance value (`sun_fade_zero_without_light`): zero light dose yields
    /// exact 0.0 fade for every ISO 105-B02 Blue Wool class 1..=8.
    #[test]
    fn sun_fade_zero_without_light() {
        for bw in 1..=8 {
            assert_eq!(sun_fade(0.0, bw), 0.0);
            assert_eq!(sun_fade(-1.0, bw), 0.0);
            assert_eq!(sun_fade(f64::NAN, bw), 0.0);
        }
    }

    /// Acceptance value (`sun_fade_dose_to_noticeable_doubles_per_blue_wool_step`):
    /// the dose required to reach just-noticeable fade doubles per Blue Wool
    /// step (within ±1%) and produces identical fade at each class's JNF dose.
    #[test]
    fn sun_fade_dose_to_noticeable_doubles_per_blue_wool_step() {
        let ref_fade = sun_fade(blue_wool_jnf_mlux_h(1), 1);
        assert!(ref_fade > 0.04 && ref_fade < 0.06);
        for bw in 1..8u8 {
            let d0 = blue_wool_jnf_mlux_h(bw);
            let d1 = blue_wool_jnf_mlux_h(bw + 1);
            let ratio = d1 / d0;
            assert!(
                (ratio - 2.0).abs() <= 0.02,
                "expected BW{}/BW{} JNF ratio 2.0, got {ratio}",
                bw + 1,
                bw
            );
            let f1 = sun_fade(d1, bw + 1);
            assert!(
                (f1 - ref_fade).abs() <= 1e-12,
                "expected matched JNF fade at BW{}, got {f1} vs {ref_fade}",
                bw + 1
            );
        }
    }

    /// Acceptance value (`lived_in_new_is_identity`): `LivedIn::NEW` (`age_years == 0`)
    /// produces `[0, 0, 0, 0]` for every wear family and non-trivial vertex geometry.
    #[test]
    fn lived_in_new_is_identity() {
        let noise = Noise::new(42);
        let geo = VertexWearGeometry {
            position: [1.2, 0.02, -0.4],
            normal: [0.0, 1.0, 0.0],
            ao: 0.25,
            curvature: 12.0,
            daylight_factor: 0.5,
            traffic_distance_m: 0.1,
        };
        for fam in [
            WearFamily::VarnishedWood,
            WearFamily::PaintedWood,
            WearFamily::Metal,
            WearFamily::Fabric,
            WearFamily::Plaster,
            WearFamily::Stone,
        ] {
            assert_eq!(vertex_wear(fam, LivedIn::NEW, &geo, &noise), [0, 0, 0, 0]);
        }
    }

    /// Acceptance value (`dust_zero_on_downward_vertices`): downward-facing
    /// vertices always receive exact zero dust byte (`wear[0] == 0`).
    #[test]
    fn dust_zero_on_downward_vertices() {
        let noise = Noise::new(19);
        for normal in [[0.0, -1.0, 0.0], [0.25, -0.95, 0.18], [1.0, 0.0, 0.0]] {
            let geo = VertexWearGeometry {
                position: [0.6, 0.72, -0.15],
                normal,
                ao: 0.2,
                curvature: 4.0,
                daylight_factor: 0.2,
                traffic_distance_m: 2.0,
            };
            let w = vertex_wear(
                WearFamily::VarnishedWood,
                LivedIn {
                    age_years: 100.0,
                    use_level: 0.1,
                    environment: Environment::DampCellar,
                },
                &geo,
                &noise,
            );
            assert_eq!(
                w[0], 0,
                "expected 0 dust on normal {normal:?}, got {}",
                w[0]
            );
        }
    }

    /// Acceptance value (`vertex_wear_deterministic_for_seed`): two evaluations
    /// with the same seed and geometry produce bit-identical RGBA8 streams.
    #[test]
    fn vertex_wear_deterministic_for_seed() {
        let n1 = Noise::new(101);
        let n2 = Noise::new(101);
        let samples = [
            VertexWearGeometry {
                position: [0.2, 0.0, 0.3],
                normal: [0.0, 1.0, 0.0],
                ao: 0.3,
                curvature: 6.0,
                daylight_factor: 0.15,
                traffic_distance_m: 0.2,
            },
            VertexWearGeometry {
                position: [2.1, 1.4, -0.2],
                normal: [-1.0, 0.0, 0.0],
                ao: 0.7,
                curvature: -3.5,
                daylight_factor: 0.6,
                traffic_distance_m: 1.8,
            },
        ];
        for fam in [
            WearFamily::VarnishedWood,
            WearFamily::Metal,
            WearFamily::Fabric,
        ] {
            for geo in &samples {
                assert_eq!(
                    vertex_wear(fam, LivedIn::DEFAULT, geo, &n1),
                    vertex_wear(fam, LivedIn::DEFAULT, geo, &n2),
                );
            }
        }
    }

    /// Tarnish rises in crevices and higher humidity; traffic suppression drops
    /// dust along walking corridors and restores full dust beyond the corridor.
    #[test]
    fn tarnish_and_traffic_suppression_and_catalog_mapping() {
        assert_eq!(tarnish(-4.0, 0.2, 0.5, 0.0), 0.0);
        let crevice_damp = tarnish(-6.0, 0.2, 0.85, 40.0);
        let open_dry = tarnish(2.0, 0.9, 0.35, 40.0);
        assert!(crevice_damp > open_dry);

        assert!(traffic_suppression(0.0, 0.6) < 0.2);
        assert!((traffic_suppression(1.0, 0.6) - 1.0).abs() <= 1e-12);
        assert_eq!(traffic_suppression(0.1, 0.0), 1.0);

        assert_eq!(WearFamily::from_catalog("oak"), WearFamily::VarnishedWood);
        assert_eq!(
            WearFamily::from_catalog("painted-wood"),
            WearFamily::PaintedWood
        );
        assert_eq!(WearFamily::from_catalog("brass"), WearFamily::Metal);
        assert_eq!(WearFamily::from_catalog("linen"), WearFamily::Fabric);
        assert_eq!(WearFamily::from_catalog("marble"), WearFamily::Stone);
        assert_eq!(
            WearFamily::from_catalog("lime-plaster"),
            WearFamily::Plaster
        );

        let (_, _, metal_flag) = WearFamily::Metal.targets([0.8, 0.6, 0.2]);
        assert!(metal_flag);
        let (bare, tint, fab_flag) = WearFamily::Fabric.targets([0.4, 0.1, 0.1]);
        assert!(!fab_flag);
        assert!(tint[0] > 0.3 && bare[0] > 0.2);
    }
}
