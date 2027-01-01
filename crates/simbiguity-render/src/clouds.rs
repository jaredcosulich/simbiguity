//! Volumetric clouds: physically based 3D cloud layers shaped by the weather.
//!
//! Real clouds sit on a surprisingly sharp floor: rising air cools at the dry
//! adiabatic lapse rate (~9.8 °C/km) while its dew point drops more slowly
//! (~1.8 °C/km), so they meet at the **lifting condensation level** (LCL):
//!
//! ```text
//! LCL ≈ 125 m × (T − T_d)
//! ```
//!
//! That is Espy's approximation ([`lcl_height`]): on a warm, dry afternoon
//! (`T = 25 °C`, `T_d = 15 °C`) cloud bases sit around 1250 m, whereas on a
//! damp morning (`T − T_d = 2 °C`) they hang low at 250 m.
//!
//! Inside a cloud, water droplets scatter sunlight almost conservatively
//! (single-scattering albedo near 1) with an extinction coefficient
//! `σ_t ≈ 0.05–0.1 /m` in cumulus (Rogers & Yau; Schneider & Vos 2015). Over
//! 100 m of cumulus at `σ_t = 0.05 /m`, Beer–Lambert lets through only
//! `e^(−5) ≈ 0.0067` of the direct beam. Water droplets are much larger than
//! light's wavelength, so Mie scattering throws most light sharply forward:
//! [`phase_two_lobe`] approximates that with a strong forward Henyey–Greenstein
//! lobe (the bright **silver lining** when the sun sits behind a cloud) and a
//! mild backward lobe.
//!
//! Single scattering alone would turn thick clouds dark grey because `e^(−τ)`
//! collapses fast. [`multiple_scatter_octaves`] applies Wrenninge's (2013)
//! multi-scattering octave sum so thick cumulus stays bright white while deep
//! storm bases stay brooding.
//!
//! Shape comes from a deterministic, tileable 3D Perlin–Worley noise volume
//! ([`CloudNoiseVolume`]) shaped vertically by [`CloudType::height_gradient`]
//! (Schneider & Vos 2015, *Horizon Zero Dawn* clouds).

use simbiguity_math::Vec3;

use crate::cloud_coverage;
pub use crate::cloud_coverage::{pack_weather_map_texel, sample_weather_map, WeatherMapSample};
pub use crate::cloud_lighting::{
    beer_powder, cloud_transmittance, height_gradient_continuous, lcl_height,
    multiple_scatter_octaves, phase_two_lobe, CloudType, EXTINCTION_CUMULUS, LCL_METRES_PER_DEGREE,
    MULTIPLE_SCATTER_OCTAVES, PHASE_FORWARD_WEIGHT, PHASE_G_BACKWARD, PHASE_G_FORWARD,
};
use crate::cloud_lighting::{clamp01, lerp, remap_clamped, smoothstep};
pub use crate::cloud_march::{
    intersect_slab, march_cloud_ray, shaded_ground_fraction, sun_shadow_at,
};
pub use crate::cloud_temporal::{CloudFrame, CloudHistory, CLOUD_HISTORY_TARGETS};
pub use crate::cloud_volumes::{CloudDetailVolume, CloudNoiseVolume};
use crate::scene::{Texture, TextureId};

/// Default side length (voxels) of the tileable 3D cloud base shape noise volume (`128³`).
pub const CLOUD_VOLUME_SIZE: u32 = 128;

/// Default side length (voxels) of the tileable 3D high-frequency erosion + curl volume (`32³`).
pub const CLOUD_DETAIL_VOLUME_SIZE: u32 = 32;

/// Deterministic seed for the shared `32³` high-frequency cloud detail & curl volume.
pub const CLOUD_DETAIL_SEED: u64 = 0x5EED_C012_DE7A_1101;

/// Default GPU volume slot for the cloud base shape noise volume.
pub const CLOUD_VOLUME_ID: u32 = 0;

/// Horizontal period of one macro 3D noise tile, metres.
pub const MACRO_SCALE_M: f64 = 5200.0;

/// Vertical period of one 3D base-shape noise tile, metres (keeps cumulus
/// cauliflower lobes isotropic rather than vertically stretched).
pub const SHAPE_VERTICAL_SCALE_M: f64 = 1500.0;

/// World period of one high-frequency `32³` detail erosion tile, metres.
pub const DETAIL_SCALE_M: f64 = 380.0;

/// Fallback detail frequency multiplier when evaluating single-volume CPU density.
const DETAIL_FREQ: f64 = 3.5;

/// Number of `vec4` uniforms packed by [`CloudLayer::uniforms`].
pub const CLOUD_UNIFORM_COUNT: usize = 5;

/// A volumetric cloud layer above the scene, driven by weather outputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CloudLayer {
    /// Cloud base altitude above ground, metres (typically from [`lcl_height`]).
    pub base_m: f64,
    /// Cloud top altitude above ground, metres (`> base_m`).
    pub top_m: f64,
    /// Sky cloud cover fraction, `0..=1` (`0` = clear sky, pass skipped).
    pub cover: f64,
    /// Vertical shape family.
    pub kind: CloudType,
    /// Horizontal wind drift `(vx, vz)` in world/room coordinates, m/s.
    pub wind: [f64; 2],
    /// Elapsed drift time, seconds.
    pub time_s: f64,
    /// Extinction coefficient `σ_t` at full cloud density, per metre.
    pub extinction: f64,
    /// Unit direction toward the sun.
    pub sun_direction: Vec3,
    /// Linear RGB sunlight colour reaching the cloud tops.
    pub sun_color: [f32; 3],
    /// Direct clear-sky sunlight illuminance at cloud altitude, lux.
    pub sun_lux: f64,
    /// Linear RGB sky zenith colour behind the clouds.
    pub sky_color: [f32; 3],
    /// Clear-sky zenith luminance scale, cd/m².
    pub sky_nits: f64,
    /// Uploaded 3D noise volume slot id.
    pub volume_id: u32,
    /// Half-width of the 2D cloud-shadow transmittance map on the ground, m.
    pub shadow_extent_m: f64,
    /// Temporal jitter counter (advanced each frame for TAA reprojection).
    pub frame_index: u32,
    /// Optional 2D horizontal cloud coverage map `(texture_id, [xmin, zmin, xmax, zmax])`
    /// in world coordinates. Multiplied into cloud coverage when present; `None`
    /// keeps uniform noise-thresholded cover identical to earlier behaviour.
    pub coverage_map: Option<(TextureId, [f64; 4])>,
}

impl Default for CloudLayer {
    /// Clear sky: zero cover, pass skipped.
    fn default() -> CloudLayer {
        CloudLayer::clear()
    }
}

impl CloudLayer {
    /// A clear sky with no clouds (`cover = 0`, [`Self::is_active`] is `false`).
    pub fn clear() -> CloudLayer {
        CloudLayer {
            base_m: 1250.0,
            top_m: 2850.0,
            cover: 0.0,
            kind: CloudType::Cumulus,
            wind: [0.0, 0.0],
            time_s: 0.0,
            extinction: EXTINCTION_CUMULUS,
            sun_direction: Vec3::Y,
            sun_color: [1.0, 0.98, 0.94],
            sun_lux: 90_000.0,
            sky_color: [0.35, 0.58, 1.0],
            sky_nits: 4000.0,
            volume_id: CLOUD_VOLUME_ID,
            shadow_extent_m: 3500.0,
            frame_index: 0,
            coverage_map: None,
        }
    }

    /// A cumulus layer with base at `base_m` and coverage `cover`.
    pub fn cumulus(base_m: f64, cover: f64) -> CloudLayer {
        let base = base_m.max(50.0);
        let kind = CloudType::Cumulus;
        CloudLayer {
            base_m: base,
            top_m: base + kind.thickness_m(),
            cover: clamp01(cover),
            kind,
            extinction: kind.extinction(),
            ..CloudLayer::clear()
        }
    }

    /// Whether the cloud passes should run this frame. Clear sky (`cover ≤ 0`)
    /// returns `false` so both the shadow map and ray-march passes are skipped.
    pub fn is_active(&self) -> bool {
        self.cover > 0.0
            && self.cover.is_finite()
            && self.top_m > self.base_m
            && self.extinction > 0.0
    }

    /// Layer thickness `top_m − base_m`, metres.
    pub fn thickness_m(&self) -> f64 {
        (self.top_m - self.base_m).max(0.0)
    }

    /// Cloud extinction density `0..=1` (dimensionless, multiplied by
    /// `self.extinction` to get `σ_t` per metre) at world point `pos`, using
    /// `volume` as the 3D Perlin–Worley shape field.
    ///
    /// Returns `0.0` outside `[base_m, top_m]` or when `cover == 0.0`.
    pub fn density_at(&self, pos: Vec3, volume: &CloudNoiseVolume) -> f64 {
        self.density_at_modulated(pos, volume, 1.0)
    }

    /// Cloud extinction density `0..=1` at world point `pos`, sampling
    /// `self.coverage_map` (horizontal coverage, optional continuous cloud type,
    /// and local top-height scale) from `textures` when present.
    pub fn density_at_with_textures(
        &self,
        pos: Vec3,
        volume: &CloudNoiseVolume,
        textures: &[Texture],
    ) -> f64 {
        let sample = self.sample_weather_map(pos, textures);
        if sample.coverage <= 0.005 {
            return 0.0;
        }
        self.density_at_sample(pos, volume, None, sample)
    }

    /// Two-level cloud extinction density `0..=1` using both the `128³` base
    /// shape `volume` and the `32³` curl-distorted high-frequency erosion
    /// `detail` volume, modulated by `self.coverage_map` from `textures`.
    pub fn density_at_detailed(
        &self,
        pos: Vec3,
        volume: &CloudNoiseVolume,
        detail: &CloudDetailVolume,
        textures: &[Texture],
    ) -> f64 {
        let sample = self.sample_weather_map(pos, textures);
        if sample.coverage <= 0.005 {
            return 0.0;
        }
        self.density_at_sample(pos, volume, Some(detail), sample)
    }

    /// Samples `self.coverage_map` bilinearly at world horizontal coordinates
    /// `(pos.x, pos.z)` from `textures`, returning `1.0` when no coverage map
    /// is configured, or `0.0` outside the map's `[xmin, zmin, xmax, zmax]`
    /// world extent.
    pub fn sample_coverage_map(&self, pos: Vec3, textures: &[Texture]) -> f64 {
        cloud_coverage::sample_coverage_map(self.coverage_map, pos, textures)
    }

    /// Samples `self.coverage_map` as a full Schneider–Vos weather map
    /// (coverage, optional continuous cloud type, and top-height scale).
    pub fn sample_weather_map(&self, pos: Vec3, textures: &[Texture]) -> WeatherMapSample {
        cloud_coverage::sample_weather_map(self.coverage_map, pos, textures)
    }

    fn density_at_modulated(&self, pos: Vec3, volume: &CloudNoiseVolume, map_cov: f64) -> f64 {
        self.density_at_sample(
            pos,
            volume,
            None,
            WeatherMapSample {
                coverage: map_cov,
                cloud_type: None,
                height_scale: 1.0,
            },
        )
    }

    fn density_at_sample(
        &self,
        pos: Vec3,
        volume: &CloudNoiseVolume,
        detail: Option<&CloudDetailVolume>,
        sample: WeatherMapSample,
    ) -> f64 {
        let cover = clamp01(self.cover);
        if cover <= 0.0 || self.top_m <= self.base_m {
            return 0.0;
        }
        let eff_thickness = (self.top_m - self.base_m) * sample.height_scale.clamp(0.5, 1.0);
        let h = (pos.y - self.base_m) / eff_thickness;
        if !(0.0..=1.0).contains(&h) {
            return 0.0;
        }
        let eff_kind = sample.cloud_type.unwrap_or(self.kind as u32 as f64);
        let px = pos.x - self.wind[0] * self.time_s;
        let pz = pos.z - self.wind[1] * self.time_s;
        let u = px / MACRO_SCALE_M;
        let v_shape = (pos.y - self.base_m) / SHAPE_VERTICAL_SCALE_M;
        let w = pz / MACRO_SCALE_M;

        // Low-frequency rotated domain warp eliminates horizon grid repetition
        // while keeping the marginal coverage distribution uniform on [0, 1].
        let wu = u * 0.31 - w * 0.19;
        let ww = u * 0.19 + w * 0.31;
        let wx = volume.sample(wu + 0.17, 0.18, ww + 0.53) - 0.5;
        let wz = volume.sample(wu + 0.58, 0.72, ww + 0.26) - 0.5;
        let cu = u + wx * 0.36;
        let cw = w + wz * 0.36;
        let cov_noise = volume.sample(cu, 0.5, cw);

        let threshold = 1.0 - cover;
        let mut coverage = remap_clamped(
            cov_noise,
            threshold - 0.03 * cover,
            (threshold + 0.48).min(1.0),
            0.0,
            1.0,
        );
        // Full overcast decks stay continuous without punching spurious gaps.
        let overcast_fill = smoothstep(0.88, 1.0, cover);
        coverage =
            lerp(coverage, 0.50 + 0.50 * cov_noise, overcast_fill) * clamp01(sample.coverage);
        if coverage <= 0.0 {
            return 0.0;
        }

        // Physical updraft-width dome coupling: smooth local footprint (~350 m
        // radius) lets broad cores build tall domes while narrow wisps stay low.
        let c_avg = (cov_noise * 2.0
            + volume.sample(cu + 0.068, 0.5, cw)
            + volume.sample(cu - 0.068, 0.5, cw)
            + volume.sample(cu, 0.5, cw + 0.068)
            + volume.sample(cu, 0.5, cw - 0.068))
            / 6.0;
        let core_broad = remap_clamped(
            c_avg,
            threshold - 0.02,
            (threshold + 0.44).min(1.0),
            0.0,
            1.0,
        ) * clamp01(sample.coverage);
        let dome_coupling = if eff_kind <= 2.0 {
            lerp(0.15, 0.96, clamp01(eff_kind * 0.5))
        } else {
            lerp(0.96, 0.45, clamp01(eff_kind - 2.0))
        };
        let local_top = lerp(
            1.0,
            lerp(0.14, 1.0, core_broad),
            dome_coupling * (1.0 - overcast_fill),
        );
        let h_local = h / local_top.max(0.05);
        if h_local >= 1.0 {
            return 0.0;
        }
        let grad = height_gradient_continuous(eff_kind, h_local);
        if grad <= 0.0 {
            return 0.0;
        }

        let shape = volume.sample(px / 2400.0 + 0.13, v_shape + 0.07, pz / 2400.0 + 0.29);
        let billow_strength =
            lerp(0.26, 0.72, smoothstep(0.08, 0.62, h_local)) * (1.0 - 0.55 * cover);
        let billowed = remap_clamped(
            coverage * grad,
            (1.0 - shape) * billow_strength,
            1.0,
            0.0,
            1.0,
        );
        if billowed <= 0.0 {
            return 0.0;
        }
        self.erode_detail(
            px,
            pos.y - self.base_m,
            pz,
            u,
            w,
            h_local,
            cover,
            overcast_fill,
            billowed,
            volume,
            detail,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn erode_detail(
        &self,
        px: f64,
        alt_above_base: f64,
        pz: f64,
        u: f64,
        w: f64,
        h_local: f64,
        cover: f64,
        overcast_fill: f64,
        billowed: f64,
        volume: &CloudNoiseVolume,
        detail: Option<&CloudDetailVolume>,
    ) -> f64 {
        // High-frequency curl-distorted Worley erosion near cloud edges, fading
        // inside dense overcast cores so overcast stratus stays solid.
        if let Some(det) = detail {
            let du = px / DETAIL_SCALE_M;
            let dv = alt_above_base / DETAIL_SCALE_M;
            let dw = pz / DETAIL_SCALE_M;
            let curl = det.sample_curl(du * 0.45, dv * 0.45, dw * 0.45);
            let curl_amp = 0.24 * lerp(0.30, 1.0, h_local);
            let erode = det.sample(
                du + curl.x * curl_amp,
                dv + curl.y * curl_amp,
                dw + curl.z * curl_amp,
            )[0];
            let detail_mod = lerp(erode, 1.0 - erode, clamp01(h_local * 1.5));
            let erode_strength = (0.52 + 0.28 * smoothstep(0.10, 0.70, h_local))
                * (1.0 - 0.58 * cover)
                * (1.0 - 0.30 * billowed);
            let eroded = remap_clamped(billowed, detail_mod * erode_strength, 1.0, 0.0, 1.0);
            eroded * lerp(smoothstep(0.0, 0.18, eroded), 1.0, overcast_fill)
        } else {
            let v = h_local * 0.45;
            let det_val = volume.sample(
                u * DETAIL_FREQ + 0.17,
                v * DETAIL_FREQ + 0.31,
                w * DETAIL_FREQ + 0.53,
            );
            let erode_strength = 0.18 * (1.0 - 0.75 * cover);
            remap_clamped(billowed, det_val * erode_strength, 1.0, 0.0, 1.0)
        }
    }

    /// Extinction `σ_t` (m⁻¹) at world point `pos`.
    pub fn extinction_at(&self, pos: Vec3, volume: &CloudNoiseVolume) -> f64 {
        self.extinction.max(0.0) * self.density_at(pos, volume)
    }

    /// Packs the layer's parameters into five `vec4` uniforms for the GPU
    /// (`Uniform::CLOUDS` order):
    ///
    /// ```text
    /// [0] u_cloudLayer  base_m, top_m, cover, kind (0..3)
    /// [1] u_cloudWind   wind_x, wind_z, time_s, extinction
    /// [2] u_cloudSun    sun_dir.xyz, sun_lux
    /// [3] u_cloudLight  sun_color.rgb, sky_nits
    /// [4] u_cloudSky    sky_color.rgb, shadow_extent_m
    /// ```
    pub fn uniforms(&self) -> [[f32; 4]; CLOUD_UNIFORM_COUNT] {
        let dir = self.sun_direction.normalize().unwrap_or(Vec3::Y);
        [
            [
                self.base_m as f32,
                self.top_m as f32,
                clamp01(self.cover) as f32,
                self.kind as u32 as f32,
            ],
            [
                self.wind[0] as f32,
                self.wind[1] as f32,
                self.time_s as f32,
                self.extinction.max(0.0) as f32,
            ],
            [
                dir.x as f32,
                dir.y as f32,
                dir.z as f32,
                self.sun_lux.max(0.0) as f32,
            ],
            [
                self.sun_color[0],
                self.sun_color[1],
                self.sun_color[2],
                self.sky_nits.max(0.0) as f32,
            ],
            [
                self.sky_color[0],
                self.sky_color[1],
                self.sky_color[2],
                self.shadow_extent_m.max(500.0) as f32,
            ],
        ]
    }

    /// Uniform `u_cloudShadow` for `pbr.frag`: `[anchor_x, anchor_z, inv_span, active]`.
    pub fn shadow_uniform(&self, anchor: Vec3) -> [f32; 4] {
        if !self.is_active() {
            return [0.0; 4];
        }
        let span = 2.0 * self.shadow_extent_m.max(500.0);
        [anchor.x as f32, anchor.z as f32, (1.0 / span) as f32, 1.0]
    }

    /// Uniform `u_cloudCoverage` for `clouds.frag` and `cloud_shadow.frag`:
    /// `[xmin, zmin, 1 / (xmax - xmin), 1 / (zmax - zmin)]`, or `[0.0; 4]` when
    /// `coverage_map` is `None` or degenerate.
    pub fn coverage_uniform(&self) -> [f32; 4] {
        cloud_coverage::coverage_uniform(self.coverage_map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Scatter;
    use alloc::vec;
    use alloc::vec::Vec;
    use simbiguity_math::{float, Mat4};

    /// Plan acceptance value (required): Espy's approximation gives 1250 m ±1%
    /// for T = 25 °C and dew point T_d = 15 °C; saturated or invalid inputs
    /// clamp cleanly to 0 m.
    #[test]
    fn lcl_from_temperature_and_dew_point() {
        let h = lcl_height(25.0, 15.0);
        assert!((h - 1250.0).abs() <= 12.5, "expected 1250 m ±1%, got {h} m");
        // Humid morning (2 °C spread) gives low cloud bases at 250 m.
        assert!((lcl_height(14.0, 12.0) - 250.0).abs() < 1e-9);
        // Saturated / supersaturated air condenses at the ground.
        assert_eq!(lcl_height(10.0, 10.0), 0.0);
        assert_eq!(lcl_height(8.0, 12.0), 0.0);
        // Non-finite inputs return 0 instead of NaN.
        assert_eq!(lcl_height(f64::NAN, 10.0), 0.0);
        assert_eq!(lcl_height(20.0, f64::INFINITY), 0.0);
    }

    /// Plan acceptance value (required): 100 m of cumulus at σ_t = 0.05 /m
    /// has Beer–Lambert transmittance e^(−5) ≈ 0.0067 ±5%.
    #[test]
    fn cloud_transmittance_100m_cumulus() {
        let t = cloud_transmittance(EXTINCTION_CUMULUS, 100.0);
        let expected = 0.0067_f64;
        assert!(
            (t - expected).abs() <= expected * 0.05,
            "expected {expected} ±5%, got {t}"
        );
        assert_eq!(cloud_transmittance(EXTINCTION_CUMULUS, 0.0), 1.0);
        assert_eq!(cloud_transmittance(0.0, 100.0), 1.0);
    }

    /// Plan acceptance value (required): integrating the two-lobe
    /// Henyey–Greenstein phase function over the unit sphere (2π ∫₋₁¹ p(μ) dμ)
    /// yields 1.0 ±1e-3, and forward scattering dominates backward scattering
    /// (the silver lining).
    #[test]
    fn two_lobe_phase_normalised() {
        const N: usize = 20_000;
        let dmu = 2.0 / N as f64;
        let mut integral = 0.0;
        for i in 0..N {
            let mu = -1.0 + (i as f64 + 0.5) * dmu;
            integral +=
                phase_two_lobe(mu, PHASE_G_FORWARD, PHASE_G_BACKWARD, PHASE_FORWARD_WEIGHT) * dmu;
        }
        let sphere_integral = 2.0 * core::f64::consts::PI * integral;
        assert!(
            (sphere_integral - 1.0).abs() <= 1e-3,
            "expected 1.0 ±1e-3, got {sphere_integral}"
        );
        // Forward scattering (silver lining) is far stronger than backward or 90°.
        let fwd = phase_two_lobe(1.0, PHASE_G_FORWARD, PHASE_G_BACKWARD, PHASE_FORWARD_WEIGHT);
        let side = phase_two_lobe(0.0, PHASE_G_FORWARD, PHASE_G_BACKWARD, PHASE_FORWARD_WEIGHT);
        let back = phase_two_lobe(
            -1.0,
            PHASE_G_FORWARD,
            PHASE_G_BACKWARD,
            PHASE_FORWARD_WEIGHT,
        );
        assert!(fwd > 10.0 * side && back > side);
    }

    /// Plan acceptance value (required): a clear sky (cover = 0) has exactly
    /// zero cloud density everywhere, is inactive, and casts no shadow.
    #[test]
    fn clear_sky_has_no_cloud_density() {
        let layer = CloudLayer::clear();
        let vol = CloudNoiseVolume::generate(42, 16);
        assert!(!layer.is_active());
        for y in [0.0, 1250.0, 1800.0, 2500.0, 4000.0] {
            for x in [-1000.0, 0.0, 800.0] {
                assert_eq!(layer.density_at(Vec3::new(x, y, 300.0), &vol), 0.0);
                assert_eq!(layer.extinction_at(Vec3::new(x, y, 300.0), &vol), 0.0);
            }
        }
        assert_eq!(sun_shadow_at(&layer, &vol, Vec3::ZERO), 1.0);
        assert_eq!(shaded_ground_fraction(&layer, &vol, 8, 3000.0), 0.0);
    }

    /// Plan acceptance value (target): the mean cloud-shaded ground fraction
    /// tracks `layer.cover` within ≤ 0.05 across clear, scattered, half-covered,
    /// broken, and overcast skies.
    #[test]
    fn cloud_shadow_matches_cover_fraction() {
        let vol = CloudNoiseVolume::generate(216 ^ 0xC10D_5EED, CLOUD_VOLUME_SIZE);
        for cover in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let layer = CloudLayer::cumulus(1250.0, cover);
            let shaded = shaded_ground_fraction(&layer, &vol, 32, MACRO_SCALE_M);
            assert!(
                (shaded - cover).abs() <= 0.05,
                "cover={cover}: shaded={shaded}, diff={}",
                (shaded - cover).abs()
            );
        }
    }

    /// Wrenninge multiple-scattering octaves stay strictly above single
    /// scattering inside optically thick clouds (keeping cumulus white rather
    /// than dark grey) and match single scattering when octaves == 1.
    #[test]
    fn multiple_scattering_lifts_thick_cloud_brightness() {
        let single = multiple_scatter_octaves(6.0, 0.5, 1);
        let multi = multiple_scatter_octaves(6.0, 0.5, MULTIPLE_SCATTER_OCTAVES);
        assert!(multi > single * 2.0, "single={single}, multi={multi}");
        let exact_single = float::exp(-6.0)
            * phase_two_lobe(0.5, PHASE_G_FORWARD, PHASE_G_BACKWARD, PHASE_FORWARD_WEIGHT);
        assert!((single - exact_single).abs() < 1e-12);
    }

    /// Each Schneider–Vos cloud type has a distinct vertical envelope that
    /// vanishes outside [0, 1], rises sharply above the LCL base, and gives
    /// cumulonimbus the tallest tower and strongest extinction.
    #[test]
    fn cloud_type_profiles_and_metadata() {
        for kind in [
            CloudType::Stratus,
            CloudType::Stratocumulus,
            CloudType::Cumulus,
            CloudType::Cumulonimbus,
        ] {
            assert_eq!(kind.height_gradient(-0.1), 0.0);
            assert_eq!(kind.height_gradient(0.0), 0.0);
            assert_eq!(kind.height_gradient(1.0), 0.0);
            assert_eq!(kind.height_gradient(1.2), 0.0);
            assert!(kind.height_gradient(0.25) > 0.7, "{kind:?}");
            assert!(!kind.name().is_empty());
        }
        assert!(CloudType::Cumulonimbus.thickness_m() > CloudType::Cumulus.thickness_m());
        assert!(CloudType::Cumulus.thickness_m() > CloudType::Stratus.thickness_m());
        assert!(CloudType::Cumulonimbus.extinction() > CloudType::Stratus.extinction());
        // Cumulonimbus keeps density high up into its anvil (h = 0.85) unlike cumulus.
        assert!(
            CloudType::Cumulonimbus.height_gradient(0.85)
                > CloudType::Cumulus.height_gradient(0.85)
        );
    }

    /// CloudNoiseVolume is deterministic, tileable across periodic boundaries,
    /// and histogram-equalised so values span the full [0, 1] range evenly.
    #[test]
    fn noise_volume_is_deterministic_tileable_and_uniform() {
        let a = CloudNoiseVolume::generate(1234, 16);
        let b = CloudNoiseVolume::generate(1234, 16);
        assert_eq!(a, b);
        assert_eq!(a.data.len(), 16 * 16 * 16);
        // Periodic wrap: sampling at u and u + 1.0 returns the same value.
        let s0 = a.sample(0.27, 0.41, 0.83);
        let s1 = a.sample(1.27, -0.59, 2.83);
        assert!((s0 - s1).abs() < 1e-12, "s0={s0}, s1={s1}");
        // Equalised mean sits close to 0.5.
        let mean: f64 =
            a.data.iter().map(|&v| f64::from(v) / 255.0).sum::<f64>() / a.data.len() as f64;
        assert!((mean - 0.5).abs() < 0.03, "mean={mean}");
    }

    /// Slab intersection returns exact entry/exit distances from below, inside,
    /// or above the layer, and None when a ray points away or hits geometry first.
    #[test]
    fn intersect_slab_handles_below_inside_and_misses() {
        // Looking straight up from ground into [1000, 2600].
        assert_eq!(
            intersect_slab(Vec3::ZERO, Vec3::Y, 1000.0, 2600.0, 20_000.0),
            Some((1000.0, 2600.0))
        );
        // Looking down from below misses.
        assert_eq!(
            intersect_slab(Vec3::ZERO, -Vec3::Y, 1000.0, 2600.0, 20_000.0),
            None
        );
        // Horizontal ray inside the slab runs from 0 to max_dist.
        assert_eq!(
            intersect_slab(Vec3::new(0.0, 1500.0, 0.0), Vec3::X, 1000.0, 2600.0, 5000.0),
            Some((0.0, 5000.0))
        );
        // Horizontal ray outside misses.
        assert_eq!(
            intersect_slab(Vec3::new(0.0, 500.0, 0.0), Vec3::X, 1000.0, 2600.0, 5000.0),
            None
        );
        // Occluded by foreground geometry before reaching base_m.
        assert_eq!(
            intersect_slab(Vec3::ZERO, Vec3::Y, 1000.0, 2600.0, 500.0),
            None
        );
    }

    /// Marching through an overcast layer attenuates transmittance and gathers
    /// positive in-scattered sunlight; a clear layer returns Scatter::CLEAR.
    #[test]
    fn march_cloud_ray_scatters_in_cloud_and_skips_clear() {
        let vol = CloudNoiseVolume::generate(99, 16);
        let clear = CloudLayer::clear();
        assert_eq!(
            march_cloud_ray(&clear, &vol, Vec3::ZERO, Vec3::Y, 20_000.0, 24),
            Scatter::CLEAR
        );
        let overcast = CloudLayer::cumulus(1000.0, 1.0);
        let s = march_cloud_ray(&overcast, &vol, Vec3::ZERO, Vec3::Y, 20_000.0, 32);
        assert!(
            s.transmittance < 0.2,
            "expected opaque overcast, got T={}",
            s.transmittance
        );
        assert!(
            s.in_scatter > 0.0,
            "expected positive in-scatter, got {}",
            s.in_scatter
        );
    }

    /// `uniforms` and `shadow_uniform` pack parameters in the exact GPU layout
    /// and report inactive shadows for clear skies.
    #[test]
    fn uniforms_and_shadow_uniform_pack_layer_fields() {
        let clear = CloudLayer::clear();
        assert_eq!(clear.shadow_uniform(Vec3::new(10.0, 5.0, -3.0)), [0.0; 4]);

        let mut layer = CloudLayer::cumulus(1250.0, 0.6);
        layer.wind = [5.0, -2.0];
        layer.time_s = 120.0;
        let u = layer.uniforms();
        assert_eq!(
            u[0],
            [1250.0, 2850.0, 0.6, CloudType::Cumulus as u32 as f32]
        );
        assert_eq!(u[1], [5.0, -2.0, 120.0, EXTINCTION_CUMULUS as f32]);
        let su = layer.shadow_uniform(Vec3::new(10.0, 5.0, -3.0));
        assert_eq!(su[0], 10.0);
        assert_eq!(su[1], -3.0);
        assert!((su[2] - (1.0 / 7000.0) as f32).abs() < 1e-8);
        assert_eq!(su[3], 1.0);
    }

    /// Plan acceptance value (required): when `coverage_map` is `None`,
    /// `CloudLayer::uniforms` emits the exact byte-for-byte 5-vec4 uniform layout
    /// with zero diff vs pre-coverage-map scenes, and `coverage_uniform()` is all zeros.
    #[test]
    fn cloud_layer_without_map_unchanged() {
        let mut layer = CloudLayer::cumulus(1250.0, 0.6);
        layer.wind = [5.0, -2.0];
        layer.time_s = 120.0;
        assert!(layer.coverage_map.is_none());
        assert_eq!(layer.coverage_uniform(), [0.0; 4]);

        let actual = layer.uniforms();
        let expected: [[f32; 4]; CLOUD_UNIFORM_COUNT] = [
            [1250.0, 2850.0, 0.6, CloudType::Cumulus as u32 as f32],
            [5.0, -2.0, 120.0, EXTINCTION_CUMULUS as f32],
            [
                layer.sun_direction.x as f32,
                layer.sun_direction.y as f32,
                layer.sun_direction.z as f32,
                layer.sun_lux as f32,
            ],
            [
                layer.sun_color[0],
                layer.sun_color[1],
                layer.sun_color[2],
                layer.sky_nits as f32,
            ],
            [
                layer.sky_color[0],
                layer.sky_color[1],
                layer.sky_color[2],
                layer.shadow_extent_m as f32,
            ],
        ];

        let mut byte_diff = 0usize;
        for (a, b) in actual.iter().zip(expected.iter()) {
            for (&fa, &fb) in a.iter().zip(b.iter()) {
                if fa.to_bits() != fb.to_bits() {
                    byte_diff += 4;
                }
            }
        }
        assert_eq!(
            byte_diff, 0,
            "CloudLayer::uniforms must be byte-identical when coverage_map is None"
        );
    }

    /// Optional 2D `coverage_map` packs `u_cloudCoverage`, zeros density outside
    /// bounds or in clear pixels (such as a hurricane eye), and matches unmapped
    /// density where the map value is 255.
    #[test]
    fn cloud_layer_coverage_map_modulates_density_and_uniform() {
        let vol = CloudNoiseVolume::generate(7, 16);
        // 2x2 RGBA8 coverage texture: (0,0)=0, (1,0)=255, (0,1)=255, (1,1)=255.
        let tex = Texture {
            width: 2,
            height: 2,
            pixels: vec![
                0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
            ],
            srgb: false,
        };
        let mut layer = CloudLayer::cumulus(1000.0, 0.95);
        layer.coverage_map = Some((TextureId(0), [-1000.0, -1000.0, 1000.0, 1000.0]));

        let cu = layer.coverage_uniform();
        assert_eq!(cu[0], -1000.0);
        assert_eq!(cu[1], -1000.0);
        assert!((cu[2] - 0.0005).abs() < 1e-7);
        assert!((cu[3] - 0.0005).abs() < 1e-7);

        // Outside bounds -> zero coverage & zero density.
        assert_eq!(
            layer.sample_coverage_map(Vec3::new(2000.0, 1500.0, 0.0), core::slice::from_ref(&tex)),
            0.0
        );
        assert_eq!(
            layer.density_at_with_textures(
                Vec3::new(2000.0, 1500.0, 0.0),
                &vol,
                core::slice::from_ref(&tex)
            ),
            0.0
        );
        // Clear texel at (-750, -750) -> zero density.
        assert_eq!(
            layer.density_at_with_textures(
                Vec3::new(-750.0, 1500.0, -750.0),
                &vol,
                core::slice::from_ref(&tex)
            ),
            0.0
        );
        // Full texel at (750, 750) -> matches unmapped density_at.
        let p_full = Vec3::new(750.0, 1500.0, 750.0);
        let d_mapped = layer.density_at_with_textures(p_full, &vol, &[tex]);
        let d_plain = layer.density_at(p_full, &vol);
        assert!(
            (d_mapped - d_plain).abs() < 1e-9,
            "full coverage texel must match plain density: {d_mapped} vs {d_plain}"
        );
    }

    /// Plan acceptance value (target): the base 3D cloud shape volume has edge
    /// length >= 128 (`CLOUD_VOLUME_SIZE >= 128`), deterministic generation,
    /// per-y-slice histogram equalisation, and a paired `32³` detail/curl volume.
    #[test]
    fn cloud_detail_volume_size() {
        let base = CloudNoiseVolume::generate(0xC10D_5EED, CLOUD_VOLUME_SIZE);
        assert!(
            base.size >= 128,
            "base shape volume edge must be >= 128, got {}",
            base.size
        );
        assert_eq!(base.size, CLOUD_VOLUME_SIZE);
        assert_eq!(base.data.len(), (CLOUD_VOLUME_SIZE as usize).pow(3));
        // Per-y-slice equalisation keeps every horizontal slice mean near 0.5.
        let s = base.size as usize;
        for y in [0, s / 2, s - 1] {
            let mut sum = 0.0;
            for z in 0..s {
                for x in 0..s {
                    sum += f64::from(base.data[x + s * (y + s * z)]) / 255.0;
                }
            }
            let mean = sum / (s * s) as f64;
            assert!(
                (mean - 0.5).abs() < 0.03,
                "slice y={y} mean={mean} drifted from uniform 0.5"
            );
        }
    }

    /// `CloudDetailVolume` is deterministic, tileable across periodic seams,
    /// spans crisp Worley erosion in R, and encodes a near-divergence-free 3D
    /// curl field in GBA (`∇ · (∇ × ψ) ≈ 0`).
    #[test]
    fn cloud_detail_curl_volume_is_tileable_and_divergence_free() {
        let a = CloudDetailVolume::generate(CLOUD_DETAIL_SEED, CLOUD_DETAIL_VOLUME_SIZE);
        let b = CloudDetailVolume::generate(CLOUD_DETAIL_SEED, CLOUD_DETAIL_VOLUME_SIZE);
        assert_eq!(a, b);
        assert_eq!(a.size, CLOUD_DETAIL_VOLUME_SIZE);
        assert_eq!(a.texels.len(), (CLOUD_DETAIL_VOLUME_SIZE as usize).pow(3));

        // Wrapping trilinear periodicity across all 3 axes.
        let s0 = a.sample(0.23, 0.61, 0.87);
        let s1 = a.sample(1.23, -0.39, 2.87);
        for c in 0..4 {
            assert!(
                (s0[c] - s1[c]).abs() < 1e-12,
                "channel {c}: {s0:?} vs {s1:?}"
            );
        }
        let curl0 = a.sample_curl(0.23, 0.61, 0.87);
        let curl1 = a.sample_curl(1.23, -0.39, 2.87);
        assert!((curl0 - curl1).length() < 1e-12);

        // Degenerate/empty volume safely falls back to neutral 0.5.
        let empty = CloudDetailVolume {
            size: 0,
            texels: Vec::new(),
        };
        assert_eq!(empty.sample(0.1, 0.2, 0.3), [0.5, 0.5, 0.5, 0.5]);

        // Discrete periodic divergence of the quantized 3D curl field stays small
        // relative to the curl magnitude (proving curl comes from ∇ × ψ).
        let s = a.size as usize;
        let ch = |x: usize, y: usize, z: usize, shift: u32| -> f64 {
            let byte = (a.texels[x + s * (y + s * z)] >> shift) & 0xff;
            f64::from(byte) / 255.0 * 2.0 - 1.0
        };
        let mut div_sq = 0.0;
        let mut grad_sq = 0.0;
        for z in 0..s {
            let zp = (z + 1) % s;
            let zm = (z + s - 1) % s;
            for y in 0..s {
                let yp = (y + 1) % s;
                let ym = (y + s - 1) % s;
                for x in 0..s {
                    let xp = (x + 1) % s;
                    let xm = (x + s - 1) % s;
                    let dcx = ch(xp, y, z, 8) - ch(xm, y, z, 8);
                    let dcy = ch(x, yp, z, 16) - ch(x, ym, z, 16);
                    let dcz = ch(x, y, zp, 24) - ch(x, y, zm, 24);
                    let div = dcx + dcy + dcz;
                    div_sq += div * div;
                    grad_sq += dcx * dcx + dcy * dcy + dcz * dcz;
                }
            }
        }
        let ratio = float::sqrt(div_sq / grad_sq.max(1e-12));
        assert!(
            ratio < 0.06,
            "curl field should be divergence-free (only 8-bit quantization residual), got ratio={ratio}"
        );
    }

    /// `beer_powder` deepens inner relief away from the sun at shallow optical
    /// depth, saturates to 1.0 deep inside the cloud, and relaxes toward 1.0
    /// for forward-scattered backlit silver linings (`cos_theta -> 1`).
    #[test]
    fn beer_powder_carves_side_relief_and_relaxes_for_silver_lining() {
        let side_shallow = beer_powder(0.15, -0.5);
        let side_deep = beer_powder(4.0, -0.5);
        let backlit_shallow = beer_powder(0.15, 0.95);
        assert!(
            side_shallow < 0.6,
            "shallow side-lit edge should darken: {side_shallow}"
        );
        assert!(
            side_deep > 0.98,
            "deep optical depth saturates near 1: {side_deep}"
        );
        assert!(
            backlit_shallow > 0.99,
            "forward backlit silver lining must not be darkened: {backlit_shallow}"
        );
        // Negative optical depth clamps cleanly to tau = 0.
        assert!((beer_powder(-5.0, -1.0) - 0.35).abs() < 1e-12);
    }

    /// `height_gradient_continuous` matches `CloudType::height_gradient`
    /// identically at integers 0..=3, interpolates smoothly between adjacent
    /// types, and rejects out-of-range or NaN inputs.
    #[test]
    fn height_gradient_continuous_matches_discrete_and_interpolates() {
        let types = [
            CloudType::Stratus,
            CloudType::Stratocumulus,
            CloudType::Cumulus,
            CloudType::Cumulonimbus,
        ];
        for (i, kind) in types.iter().enumerate() {
            for h in [0.05, 0.25, 0.6, 0.85] {
                let disc = kind.height_gradient(h);
                let cont = height_gradient_continuous(i as f64, h);
                assert!(
                    (disc - cont).abs() < 1e-12,
                    "kind={i} h={h}: {disc} vs {cont}"
                );
            }
        }
        let mid_cu_cb = height_gradient_continuous(2.5, 0.85);
        let expected_mid = 0.5
            * (CloudType::Cumulus.height_gradient(0.85)
                + CloudType::Cumulonimbus.height_gradient(0.85));
        assert!((mid_cu_cb - expected_mid).abs() < 1e-12);
        assert_eq!(height_gradient_continuous(f64::NAN, 0.5), 0.0);
        assert_eq!(height_gradient_continuous(1.5, -0.1), 0.0);
        assert_eq!(height_gradient_continuous(1.5, 1.1), 0.0);
    }

    /// `pack_weather_map_texel` and `sample_weather_map` round-trip typed
    /// Schneider–Vos RGBA8 maps (`A = 128 < 230`) while leaving legacy
    /// `A = 255` coverage-only maps with `cloud_type = None, height_scale = 1.0`,
    /// and `density_at_detailed` applies two-level curl-eroded detail.
    #[test]
    fn weather_map_typed_texels_and_detailed_density() {
        let px = pack_weather_map_texel(0.8, 2.25, 0.75);
        assert_eq!(px[3], 128);
        let tex = Texture {
            width: 1,
            height: 1,
            pixels: px.to_vec(),
            srgb: false,
        };
        let mut layer = CloudLayer::cumulus(1000.0, 0.85);
        layer.coverage_map = Some((TextureId(0), [-1000.0, -1000.0, 1000.0, 1000.0]));

        let sample =
            layer.sample_weather_map(Vec3::new(0.0, 1500.0, 0.0), core::slice::from_ref(&tex));
        assert!((sample.coverage - 0.8).abs() < 0.01);
        let kind = sample
            .cloud_type
            .expect("typed weather map sets cloud_type");
        assert!((kind - 2.25).abs() < 0.02);
        assert!((sample.height_scale - 0.75).abs() < 0.01);

        // NaN inputs pack cleanly to zero without panicking.
        let nan_px = pack_weather_map_texel(f64::NAN, 0.0, 0.5);
        assert_eq!(nan_px, [0, 0, 0, 128]);

        // Two-level detailed density produces bounded values in [0, 1] and
        // differs from single-volume density on turbulent cloud edges.
        let base = CloudNoiseVolume::generate(42, 16);
        let detail = CloudDetailVolume::generate(CLOUD_DETAIL_SEED, 16);
        let mut saw_positive = false;
        let mut saw_eroded_diff = false;
        for ix in 0..8 {
            let p = Vec3::new(-400.0 + ix as f64 * 120.0, 1450.0, 180.0);
            let d_base = layer.density_at_with_textures(p, &base, core::slice::from_ref(&tex));
            let d_det = layer.density_at_detailed(p, &base, &detail, core::slice::from_ref(&tex));
            assert!((0.0..=1.0).contains(&d_det));
            if d_det > 0.0 {
                saw_positive = true;
            }
            if (d_det - d_base).abs() > 1e-4 {
                saw_eroded_diff = true;
            }
        }
        assert!(saw_positive && saw_eroded_diff);
    }

    /// `CloudHistory` marches full-frame on frame 0 (`checker_phase == 0`),
    /// ping-pongs `CLOUD_HISTORY_TARGETS` and cycles 2×2 Bayer slots `1..=4`
    /// on steady/slowly moving frames, and resets cleanly on resize, large
    /// camera jumps, or explicit `reset()`.
    #[test]
    fn cloud_history_ping_pongs_checkerboard_and_resets_on_discontinuity() {
        let mut hist = CloudHistory::new();
        let vp0 = Mat4::perspective(1.0, 1.5, 0.5, 50_000.0)
            * Mat4::look_at(
                Vec3::new(0.0, 100.0, 0.0),
                Vec3::new(100.0, 120.0, 0.0),
                Vec3::Y,
            );
        let f0 = hist.begin(&vp0, 640, 360);
        assert_eq!(f0.checker_phase, 0.0);
        assert_eq!(f0.jitter_phase, 0.0);
        assert_eq!(f0.write, CLOUD_HISTORY_TARGETS[0]);
        assert_eq!(f0.read, CLOUD_HISTORY_TARGETS[1]);
        assert_eq!(hist.frame(), 1);

        // Subsequent frames with identical/slowly moving camera enable 2x2
        // checkerboard slots (2, 3, 4, 1) and ping-pong read/write targets.
        let mut seen_phases = Vec::new();
        for step in 1..=4 {
            let f = hist.begin(&vp0, 640, 360);
            assert_eq!(f.write, CLOUD_HISTORY_TARGETS[step % 2]);
            assert_eq!(f.read, CLOUD_HISTORY_TARGETS[1 - (step % 2)]);
            assert!(f.checker_phase >= 1.0 && f.checker_phase <= 4.0);
            assert!(f.jitter_phase > 0.0 && f.jitter_phase < 1.0);
            seen_phases.push(f.checker_phase as u32);
        }
        assert_eq!(seen_phases, vec![2, 3, 4, 1]);

        // Viewport resize invalidates history -> full-frame march (`0.0`).
        let f_resize = hist.begin(&vp0, 800, 450);
        assert_eq!(f_resize.checker_phase, 0.0);

        // Large camera jump (turning opposite direction) invalidates history.
        let _ = hist.begin(&vp0, 800, 450);
        let vp_jump = Mat4::perspective(1.0, 1.5, 0.5, 50_000.0)
            * Mat4::look_at(
                Vec3::new(0.0, 100.0, 0.0),
                Vec3::new(-100.0, 120.0, 0.0),
                Vec3::Y,
            );
        let f_jump = hist.begin(&vp_jump, 800, 450);
        assert_eq!(f_jump.checker_phase, 0.0);

        // Explicit reset restores frame count and full-frame march.
        hist.reset();
        assert_eq!(hist.frame(), 0);
        assert_eq!(hist.begin(&vp0, 640, 360).checker_phase, 0.0);
    }

    /// Required acceptance test (`cloud_volume_128_bytes_unchanged_from_golden`):
    /// verifies the 128³ Perlin–Worley volume for `CLOUD_NOISE_SEED` matches
    /// the pre-change golden FNV-1a 64-bit digest with 0 differing bytes (both
    /// 64-bit native and 32-bit wasm32, which differ only by `build_perm`'s
    /// pre-existing `usize` truncation).
    #[test]
    fn cloud_volume_128_bytes_unchanged_from_golden() {
        const CLOUD_NOISE_SEED: u64 = 0x51A8_C10D_0042;
        #[cfg(target_pointer_width = "64")]
        const GOLDEN_FNV1A_64: u64 = 0x859a_2ce9_7ebb_4336;
        #[cfg(target_pointer_width = "32")]
        const GOLDEN_FNV1A_64: u64 = 0x6036_c8cc_c8ed_9846;
        let vol = CloudNoiseVolume::generate(CLOUD_NOISE_SEED, CLOUD_VOLUME_SIZE);
        assert_eq!(vol.size, 128);
        assert_eq!(vol.data.len(), 128 * 128 * 128);
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in &vol.data {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        assert_eq!(
            h, GOLDEN_FNV1A_64,
            "128^3 cloud volume bytes diverged from golden hash {GOLDEN_FNV1A_64:#018x}, got {h:#018x}"
        );
    }

    /// Covers extracted `cloud_noise` and `cloud_noise_worley` helpers: all 16
    /// gradient hash buckets in `grad3_yz_coeff`, 4-lane and remainder tail
    /// paths in `load_x4_tail` / `add_x4_tail`, per-y-slice monotonicity in
    /// `equalize_slice_histograms`, and curl packing in `pack_detail_curl_texels`.
    #[test]
    fn cloud_noise_helpers_cover_gradients_equalization_and_curl_packing() {
        use crate::cloud_noise::{
            add_x4_tail, equalize_slice_histograms, grad3_yz_coeff, load_x4_tail,
        };
        use crate::cloud_noise_worley::{pack_detail_curl_texels, pack_rgba8};

        let (x, y, z) = (0.37f32, -0.41f32, 0.29f32);
        let expected_dots = [
            x + y,
            -x + y,
            x - y,
            -x - y,
            x + z,
            -x + z,
            x - z,
            -x - z,
            y + z,
            -y + z,
            y - z,
            -y - z,
            x + y,
            -y + z,
            -x + y,
            -y - z,
        ];
        for (h, &expected) in expected_dots.iter().enumerate() {
            let (cx, cyz) = grad3_yz_coeff(h as u8, y, z);
            let got = cx * x + cyz;
            assert!(
                (got - expected).abs() < 1e-6,
                "hash {h}: got {got}, expected {expected}"
            );
        }

        let src = [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0];
        let full = load_x4_tail(&src, 0, 4, -1.0);
        assert_eq!(full.to_array(), [1.0, 2.0, 3.0, 4.0]);
        let tail = load_x4_tail(&src, 4, 2, -1.0);
        assert_eq!(tail.to_array(), [5.0, 6.0, -1.0, -1.0]);
        let mut dst = [10.0f32; 6];
        add_x4_tail(&mut dst, 0, 4, full);
        add_x4_tail(&mut dst, 4, 2, tail);
        assert_eq!(dst, [11.0, 12.0, 13.0, 14.0, 15.0, 16.0]);

        // Equalising a ramp per y-slice preserves rank order and handles NaNs cleanly.
        let s = 4usize;
        let total = s * s * s;
        let mut perlin = vec![0.0f32; total];
        let mut worley = vec![0.5f32; total];
        for i in 0..total {
            perlin[i] = (i as f32 / total as f32) * 2.0 - 1.0;
            worley[i] = (i % 16) as f32 / 15.0;
        }
        perlin[0] = f32::NAN;
        let eq = equalize_slice_histograms(s, &perlin, &worley);
        assert_eq!(eq.len(), total);
        let mean: f64 = eq.iter().map(|&b| f64::from(b)).sum::<f64>() / total as f64;
        assert!((mean - 127.5).abs() < 12.0, "equalised mean={mean}");

        // Constant vector potential has zero curl -> G=B=A=128; R tracks erosion.
        let worley_const = vec![0.75f32; total];
        let zeros = vec![0.0f32; total];
        let packed = pack_detail_curl_texels(s, &worley_const, 0.25, 2.0, &zeros, &zeros, &zeros);
        assert_eq!(packed.len(), total);
        assert_eq!(packed[0], pack_rgba8(255, 128, 128, 128));
    }

    /// Same-run timing guard (`crates/simbiguity-render/timing-inventory.toml`):
    /// verifies `CloudNoiseVolume::generate(0x51A8_C10D_0042, 128)` stays within
    /// its throughput-reference ratio budget (~2.38× median under
    /// `check-realtime-budgets.sh` on x86_64; 3.60× ceiling gives ~1.5× headroom).
    #[test]
    #[ignore = "same_run_ratio"]
    fn cloud_volume_128_generation_time() {
        const CLOUD_NOISE_SEED: u64 = 0x51A8_C10D_0042;
        const REF_ITERS: u32 = 10_000_000;
        const MAX_RATIO: f64 = 3.60;
        let mut last_len = 0usize;
        let measurement = simbiguity_core::timing::measure_interleaved_ratio(
            5,
            || {
                let vol = CloudNoiseVolume::generate(CLOUD_NOISE_SEED, CLOUD_VOLUME_SIZE);
                last_len = core::hint::black_box(vol.data.len());
            },
            || {
                let _ = simbiguity_core::timing::throughput_reference_work_loop(REF_ITERS);
            },
        );
        std::println!(
            "cloud_volume_128_generation_time: median={:.3}x ({:.2} ms / {:.2} ms), ratios={:?}",
            measurement.median_ratio,
            measurement.median_subject_ms,
            measurement.median_reference_ms,
            measurement.ratios,
        );
        assert_eq!(last_len, 128 * 128 * 128);
        if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
            &measurement,
            MAX_RATIO,
            cfg!(not(coverage)),
            "cloud_volume_128_generation_time",
        ) {
            panic!("{msg}");
        }
    }
}
