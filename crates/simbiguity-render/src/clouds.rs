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

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::{float, Vec3};

use crate::cloud_coverage;
use crate::media::{henyey_greenstein, transmittance, Scatter};
use crate::scene::{Texture, TextureId};

/// Espy's approximation constant: metres of cloud-base altitude per °C of
/// temperature–dew-point spread (`T − T_d`).
pub const LCL_METRES_PER_DEGREE: f64 = 125.0;

/// Typical extinction coefficient inside cumulus clouds, per metre
/// (Rogers & Yau; Schneider & Vos 2015: `0.05–0.1 /m`).
pub const EXTINCTION_CUMULUS: f64 = 0.05;

/// Default side length (voxels) of the tileable 3D cloud noise volume.
pub const CLOUD_VOLUME_SIZE: u32 = 32;

/// Default GPU volume slot for the cloud noise volume.
pub const CLOUD_VOLUME_ID: u32 = 0;

/// Strong forward-scattering asymmetry for cloud water droplets (silver lining).
pub const PHASE_G_FORWARD: f64 = 0.8;

/// Mild backward-scattering asymmetry for sunlit cloud faces opposite the sun.
pub const PHASE_G_BACKWARD: f64 = -0.3;

/// Blend weight of the forward lobe in [`phase_two_lobe`].
pub const PHASE_FORWARD_WEIGHT: f64 = 0.75;

/// Default number of Wrenninge multiple-scattering octaves.
pub const MULTIPLE_SCATTER_OCTAVES: usize = 4;

/// Horizontal period of one macro 3D noise tile, metres.
pub const MACRO_SCALE_M: f64 = 3200.0;

/// Vertical period scaling relative to cloud thickness.
const DETAIL_FREQ: f64 = 3.5;

/// Number of `vec4` uniforms packed by [`CloudLayer::uniforms`].
pub const CLOUD_UNIFORM_COUNT: usize = 5;

/// Lifting condensation level (cloud base height above ground), metres, from
/// air temperature `temperature_c` and dew point `dew_point_c` (both °C).
///
/// Uses Espy's formula `LCL = 125 × (T − T_d)`. Saturated air (`T ≤ T_d`)
/// condenses at ground level (`0 m`).
pub fn lcl_height(temperature_c: f64, dew_point_c: f64) -> f64 {
    if !temperature_c.is_finite() || !dew_point_c.is_finite() {
        return 0.0;
    }
    LCL_METRES_PER_DEGREE * (temperature_c - dew_point_c).max(0.0)
}

/// Beer–Lambert transmittance through `distance_m` metres of cloud with
/// extinction `sigma_t` per metre (`e^(−σ_t · d)`).
pub fn cloud_transmittance(sigma_t: f64, distance_m: f64) -> f64 {
    transmittance(sigma_t, distance_m)
}

/// Two-lobe Henyey–Greenstein phase function approximating Mie scattering by
/// cloud water droplets, per steradian.
///
/// Blends a strong forward lobe (`g_forward`, creating the silver lining) with
/// a backward lobe (`g_backward`):
///
/// ```text
/// p(θ) = w · HG(g_fwd, cos θ) + (1 − w) · HG(g_back, cos θ)
/// ```
///
/// Because each Henyey–Greenstein lobe integrates to 1 over the unit sphere,
/// any convex blend `w ∈ [0, 1]` also integrates to 1.
pub fn phase_two_lobe(cos_theta: f64, g_forward: f64, g_backward: f64, forward_weight: f64) -> f64 {
    let w = forward_weight.clamp(0.0, 1.0);
    w * henyey_greenstein(g_forward, cos_theta)
        + (1.0 - w) * henyey_greenstein(g_backward, cos_theta)
}

/// Wrenninge (2013) multiple-scattering octave sum for a cloud point whose
/// optical depth toward the sun is `optical_depth` and whose scattering angle
/// cosine is `cos_theta`.
///
/// Sums `octaves` scattering orders `n = 0..octaves`:
///
/// ```text
/// Σ a^n · exp(−τ · b^n) · p_two_lobe(cos θ, g_fwd · c^n, g_back · c^n)
/// ```
///
/// with attenuation `a = 0.5`, optical-depth scaling `b = 0.5`, and phase
/// isotropisation `c = 0.5`. Octave `0` is exact single scattering; higher
/// octaves carry multiply-scattered light deeper into the cloud with broader
/// phase so thick cumulus stays luminous white rather than collapsing to grey.
pub fn multiple_scatter_octaves(optical_depth: f64, cos_theta: f64, octaves: usize) -> f64 {
    const A: f64 = 0.5;
    const B: f64 = 0.5;
    const C: f64 = 0.5;
    let tau = optical_depth.max(0.0);
    let n_oct = octaves.max(1);
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut ext = 1.0;
    let mut ecc = 1.0;
    for _ in 0..n_oct {
        let p = phase_two_lobe(
            cos_theta,
            PHASE_G_FORWARD * ecc,
            PHASE_G_BACKWARD * ecc,
            PHASE_FORWARD_WEIGHT,
        );
        sum += amp * float::exp(-tau * ext) * p;
        amp *= A;
        ext *= B;
        ecc *= C;
    }
    sum
}

/// The vertical shape family of a cloud layer, following Schneider & Vos (2015).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum CloudType {
    /// Flat, thin overcast sheet with low, even grey light.
    Stratus = 0,
    /// Lumpy broken deck with soft undulating tops.
    Stratocumulus = 1,
    /// Fair-weather convective puffs: crisp flat bases at the LCL and domed tops.
    Cumulus = 2,
    /// Towering storm cloud rising thousands of metres to a spreading anvil.
    Cumulonimbus = 3,
}

impl CloudType {
    /// Typical vertical thickness of this cloud family, metres.
    pub const fn thickness_m(self) -> f64 {
        match self {
            CloudType::Stratus => 550.0,
            CloudType::Stratocumulus => 950.0,
            CloudType::Cumulus => 1600.0,
            CloudType::Cumulonimbus => 5500.0,
        }
    }

    /// Typical extinction coefficient `σ_t` at full density, per metre.
    pub const fn extinction(self) -> f64 {
        match self {
            CloudType::Stratus => 0.025,
            CloudType::Stratocumulus => 0.04,
            CloudType::Cumulus => EXTINCTION_CUMULUS,
            CloudType::Cumulonimbus => 0.08,
        }
    }

    /// Plain-English name for readouts.
    pub const fn name(self) -> &'static str {
        match self {
            CloudType::Stratus => "Stratus",
            CloudType::Stratocumulus => "Stratocumulus",
            CloudType::Cumulus => "Cumulus",
            CloudType::Cumulonimbus => "Cumulonimbus",
        }
    }

    /// Vertical density envelope `0..=1` at normalised altitude `h ∈ [0, 1]`
    /// inside the layer (`0` at `base_m`, `1` at `top_m`).
    ///
    /// Every type rises steeply above `h = 0` so cloud bases sit cleanly at the
    /// lifting condensation level, then tapers according to its vertical
    /// structure (flat sheet for stratus, rounded dome for cumulus, tall tower
    /// with upper anvil flare for cumulonimbus).
    pub fn height_gradient(self, h: f64) -> f64 {
        if !(0.0..=1.0).contains(&h) {
            return 0.0;
        }
        match self {
            CloudType::Stratus => smooth_band(h, 0.0, 0.12, 0.72, 1.0),
            CloudType::Stratocumulus => smooth_band(h, 0.0, 0.12, 0.58, 1.0),
            CloudType::Cumulus => smooth_band(h, 0.0, 0.10, 0.45, 0.96),
            CloudType::Cumulonimbus => {
                let tower = smooth_band(h, 0.0, 0.07, 0.80, 1.0);
                // Upper anvil spread near the tropopause (0.72..0.95).
                let anvil = smooth_band(h, 0.70, 0.82, 0.90, 1.0) * 0.35;
                (tower + anvil).min(1.0)
            }
        }
    }
}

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
    /// `self.coverage_map` from `textures` when present and multiplying it into
    /// the horizontal coverage term (matching `site/js/shaders/clouds.frag`).
    pub fn density_at_with_textures(
        &self,
        pos: Vec3,
        volume: &CloudNoiseVolume,
        textures: &[Texture],
    ) -> f64 {
        let map_cov = self.sample_coverage_map(pos, textures);
        if map_cov <= 0.005 {
            return 0.0;
        }
        self.density_at_modulated(pos, volume, map_cov)
    }

    /// Samples `self.coverage_map` bilinearly at world horizontal coordinates
    /// `(pos.x, pos.z)` from `textures`, returning `1.0` when no coverage map
    /// is configured, or `0.0` outside the map's `[xmin, zmin, xmax, zmax]`
    /// world extent.
    pub fn sample_coverage_map(&self, pos: Vec3, textures: &[Texture]) -> f64 {
        cloud_coverage::sample_coverage_map(self.coverage_map, pos, textures)
    }

    fn density_at_modulated(&self, pos: Vec3, volume: &CloudNoiseVolume, map_cov: f64) -> f64 {
        let cover = clamp01(self.cover);
        if cover <= 0.0 || self.top_m <= self.base_m {
            return 0.0;
        }
        let h = (pos.y - self.base_m) / (self.top_m - self.base_m);
        if !(0.0..=1.0).contains(&h) {
            return 0.0;
        }
        let grad = self.kind.height_gradient(h);
        if grad <= 0.0 {
            return 0.0;
        }
        let px = pos.x - self.wind[0] * self.time_s;
        let pz = pos.z - self.wind[1] * self.time_s;
        let u = px / MACRO_SCALE_M;
        let v = h * 0.45;
        let w = pz / MACRO_SCALE_M;

        // Horizontal 2D cloud-coverage mask from the histogram-equalised
        // volume so projected ground shadow tracks `cover` closely while 3D
        // noise carves vertical cauliflower lobes inside each cloud column.
        let cov_noise = volume.sample(u, 0.5, w);
        let threshold = 1.0 - cover;
        let coverage = remap_clamped(
            cov_noise,
            threshold - 0.02 * cover,
            (threshold + 0.30).min(1.0),
            0.0,
            1.0,
        ) * clamp01(map_cov);
        if coverage <= 0.0 {
            return 0.0;
        }
        let shape = volume.sample(u * 1.6 + 0.13, v, w * 1.6 + 0.29);
        let billow_strength = 0.28 * (1.0 - 0.65 * cover);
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
        // High-frequency detail erosion near cloud edges, fading out inside
        // dense overcast cores so overcast skies stay solid.
        let detail = volume.sample(
            u * DETAIL_FREQ + 0.17,
            v * DETAIL_FREQ + 0.31,
            w * DETAIL_FREQ + 0.53,
        );
        let erode_strength = 0.18 * (1.0 - 0.75 * cover);
        remap_clamped(billowed, detail * erode_strength, 1.0, 0.0, 1.0)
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

/// Deterministic, tileable 3D Perlin–Worley noise volume (`size³` bytes, R8,
/// `x` fastest, then `y`, then `z`).
///
/// Generated in Rust from a single seed with zero external dependencies and
/// histogram-equalised so coverage thresholds map linearly onto sky fraction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudNoiseVolume {
    /// Voxels per axis (`size × size × size` total).
    pub size: u32,
    /// `size³` bytes in `0..=255`, x fastest.
    pub data: Vec<u8>,
}

impl CloudNoiseVolume {
    /// Generates a deterministic, tileable 3D Perlin–Worley cloud volume of
    /// `size³` voxels from `seed`.
    pub fn generate(seed: u64, size: u32) -> CloudNoiseVolume {
        let s = size.max(4) as usize;
        let total = s * s * s;
        let mut rng = Rng::new(seed);

        // Permutation tables for tileable 3D gradient Perlin noise.
        let perm = build_perm(&mut rng);
        // Feature point offsets inside each periodic Worley cell (4, 8).
        let w4 = worley_points(4, &mut rng);
        let w8 = worley_points(8, &mut rng);

        let mut raw = Vec::with_capacity(total);
        let inv_s = 1.0 / s as f64;
        for z in 0..s {
            let wz = (z as f64 + 0.5) * inv_s;
            for y in 0..s {
                let wy = (y as f64 + 0.5) * inv_s;
                for x in 0..s {
                    let wx = (x as f64 + 0.5) * inv_s;
                    // 3-octave tileable Perlin fBm mapped to 0..1.
                    let p0 = perlin_periodic(wx, wy, wz, 4, &perm);
                    let p1 = perlin_periodic(wx, wy, wz, 8, &perm);
                    let p2 = perlin_periodic(wx, wy, wz, 16, &perm);
                    let perlin = clamp01(0.5 + 0.5 * (0.625 * p0 + 0.25 * p1 + 0.125 * p2));

                    // 2-octave inverted tileable Worley cellular fBm (billowy).
                    let c0 = 1.0 - worley_periodic(wx, wy, wz, 4, &w4);
                    let c1 = 1.0 - worley_periodic(wx, wy, wz, 8, &w8);
                    let worley = clamp01(0.70 * c0 + 0.30 * c1);

                    // Schneider & Vos (2015) Perlin–Worley blend.
                    let pw = remap_clamped(perlin, 1.0 - worley, 1.0, 0.0, 1.0);
                    let val = clamp01(0.55 * pw + 0.45 * worley);
                    raw.push(val);
                }
            }
        }

        // Per-y-slice monotonic histogram equalisation: keeps the exact
        // billowing 3D Perlin–Worley spatial topology while making every
        // horizontal slice uniform on [0, 1] so coverage threshold `1 - cover`
        // matches `cover` accurately.
        let slice_len = s * s;
        let mut data = vec![0u8; total];
        for y in 0..s {
            let mut hist = [0u32; 256];
            let mut bins = Vec::with_capacity(slice_len);
            for z in 0..s {
                for x in 0..s {
                    let v = raw[x + s * (y + s * z)];
                    let b = (v * 255.0).clamp(0.0, 255.0) as usize;
                    hist[b] += 1;
                    bins.push(b as u8);
                }
            }
            let mut lut = [0u8; 256];
            let mut acc = 0u32;
            let denom = (slice_len as f64).max(1.0);
            for (i, &count) in hist.iter().enumerate() {
                acc += count;
                let cdf = (f64::from(acc) - 0.5 * f64::from(count)) / denom;
                lut[i] = (clamp01(cdf) * 255.0 + 0.5).min(255.0) as u8;
            }
            let mut idx = 0;
            for z in 0..s {
                for x in 0..s {
                    data[x + s * (y + s * z)] = lut[bins[idx] as usize];
                    idx += 1;
                }
            }
        }
        CloudNoiseVolume {
            size: s as u32,
            data,
        }
    }

    /// Wrapping trilinear sample at texture coordinates `(u, v, w)` (matching
    /// WebGL2 `GL_LINEAR` + `GL_REPEAT`), returning `0..=1`.
    pub fn sample(&self, u: f64, v: f64, w: f64) -> f64 {
        let s = self.size as usize;
        if s == 0 || self.data.len() != s * s * s {
            return 0.0;
        }
        let sf = s as f64;
        let fx = wrap01(u) * sf - 0.5;
        let fy = wrap01(v) * sf - 0.5;
        let fz = wrap01(w) * sf - 0.5;

        let ix0 = float::floor(fx) as i64;
        let iy0 = float::floor(fy) as i64;
        let iz0 = float::floor(fz) as i64;
        let tx = fx - ix0 as f64;
        let ty = fy - iy0 as f64;
        let tz = fz - iz0 as f64;

        let x0 = ix0.rem_euclid(s as i64) as usize;
        let y0 = iy0.rem_euclid(s as i64) as usize;
        let z0 = iz0.rem_euclid(s as i64) as usize;
        let x1 = (x0 + 1) % s;
        let y1 = (y0 + 1) % s;
        let z1 = (z0 + 1) % s;

        let at = |x: usize, y: usize, z: usize| f64::from(self.data[x + s * (y + s * z)]) / 255.0;

        let c000 = at(x0, y0, z0);
        let c100 = at(x1, y0, z0);
        let c010 = at(x0, y1, z0);
        let c110 = at(x1, y1, z0);
        let c001 = at(x0, y0, z1);
        let c101 = at(x1, y0, z1);
        let c011 = at(x0, y1, z1);
        let c111 = at(x1, y1, z1);

        let c00 = lerp(c000, c100, tx);
        let c10 = lerp(c010, c110, tx);
        let c01 = lerp(c001, c101, tx);
        let c11 = lerp(c011, c111, tx);
        let c0 = lerp(c00, c10, ty);
        let c1 = lerp(c01, c11, ty);
        lerp(c0, c1, tz)
    }
}

/// Ray–slab intersection distances `(t_enter, t_exit)` for a ray leaving `eye`
/// along unit `dir` against the horizontal altitude band `[base_m, top_m]`,
/// capped at `max_dist`. Returns `None` if the ray misses the band.
pub fn intersect_slab(
    eye: Vec3,
    dir: Vec3,
    base_m: f64,
    top_m: f64,
    max_dist: f64,
) -> Option<(f64, f64)> {
    if top_m <= base_m || max_dist <= 0.0 {
        return None;
    }
    let (t0, t1) = if float::abs(dir.y) < 1e-6 {
        if eye.y >= base_m && eye.y <= top_m {
            (0.0, max_dist)
        } else {
            return None;
        }
    } else {
        let ta = (base_m - eye.y) / dir.y;
        let tb = (top_m - eye.y) / dir.y;
        if ta < tb {
            (ta, tb)
        } else {
            (tb, ta)
        }
    };
    let enter = t0.max(0.0);
    let exit = t1.min(max_dist);
    if exit > enter {
        Some((enter, exit))
    } else {
        None
    }
}

/// CPU reference of `site/js/shaders/clouds.frag`: marches one ray through
/// `layer` in `steps` fixed steps, evaluating Wrenninge multiple scattering
/// along 6-step shadow rays toward the sun.
pub fn march_cloud_ray(
    layer: &CloudLayer,
    volume: &CloudNoiseVolume,
    eye: Vec3,
    dir: Vec3,
    max_dist: f64,
    steps: usize,
) -> Scatter {
    if !layer.is_active() || steps == 0 {
        return Scatter::CLEAR;
    }
    let Some((t_enter, t_exit)) = intersect_slab(eye, dir, layer.base_m, layer.top_m, max_dist)
    else {
        return Scatter::CLEAR;
    };
    let sun = layer.sun_direction.normalize().unwrap_or(Vec3::Y);
    let cos_theta = sun.dot(dir);
    let dt = (t_exit - t_enter) / steps as f64;
    let light_step = (layer.thickness_m() * 0.14).max(30.0);

    let mut out = Scatter::CLEAR;
    for i in 0..steps {
        if out.transmittance < 0.01 {
            break;
        }
        let t = t_enter + (i as f64 + 0.5) * dt;
        let p = eye + dir * t;
        let sigma_t = layer.extinction_at(p, volume);
        if sigma_t <= 1e-6 {
            continue;
        }
        // Light march toward the sun.
        let mut tau_sun = 0.0;
        for j in 0..6 {
            let lp = p + sun * ((j as f64 + 0.5) * light_step);
            if lp.y > layer.top_m || lp.y < layer.base_m {
                break;
            }
            tau_sun += layer.extinction_at(lp, volume) * light_step;
        }
        let scatter_sun =
            layer.sun_lux * multiple_scatter_octaves(tau_sun, cos_theta, MULTIPLE_SCATTER_OCTAVES);
        let h = clamp01((p.y - layer.base_m) / layer.thickness_m().max(1.0));
        let ambient = layer.sky_nits * (0.25 + 0.55 * h);
        let source = scatter_sun + ambient;

        let step_t = cloud_transmittance(sigma_t, dt);
        let integ = (1.0 - step_t) / sigma_t;
        out.in_scatter += out.transmittance * sigma_t * source * integ;
        out.transmittance *= step_t;
    }
    out
}

/// Transmittance of sunlight through `layer` reaching ground point `ground_pos`
/// (`1.0` = clear sun, `0.0` = full cloud shadow).
pub fn sun_shadow_at(layer: &CloudLayer, volume: &CloudNoiseVolume, ground_pos: Vec3) -> f64 {
    if !layer.is_active() {
        return 1.0;
    }
    let mut sun = layer.sun_direction.normalize().unwrap_or(Vec3::Y);
    // Keep shadow rays rising steeply enough to cross the layer cleanly even
    // near sunset.
    if sun.y < 0.2 {
        sun = Vec3::new(sun.x, 0.2, sun.z).normalize().unwrap_or(Vec3::Y);
    }
    let Some((t0, t1)) = intersect_slab(ground_pos, sun, layer.base_m, layer.top_m, 40_000.0)
    else {
        return 1.0;
    };
    const STEPS: usize = 8;
    let dt = (t1 - t0) / STEPS as f64;
    let mut tau = 0.0;
    for i in 0..STEPS {
        let p = ground_pos + sun * (t0 + (i as f64 + 0.5) * dt);
        tau += layer.extinction_at(p, volume) * dt;
    }
    cloud_transmittance(tau, 1.0)
}

/// Mean cloud-shaded ground fraction (`0..=1`) over a `grid × grid` patch of
/// width `span_m` centred at the origin: `mean(1 − T_sun)`.
pub fn shaded_ground_fraction(
    layer: &CloudLayer,
    volume: &CloudNoiseVolume,
    grid: usize,
    span_m: f64,
) -> f64 {
    let n = grid.max(1);
    let mut sum = 0.0;
    let step = span_m / n as f64;
    let half = 0.5 * span_m;
    for j in 0..n {
        let z = -half + (j as f64 + 0.5) * step;
        for i in 0..n {
            let x = -half + (i as f64 + 0.5) * step;
            let t = sun_shadow_at(layer, volume, Vec3::new(x, 0.0, z));
            sum += 1.0 - t;
        }
    }
    sum / (n * n) as f64
}

fn clamp01(x: f64) -> f64 {
    if x.is_nan() {
        0.0
    } else {
        x.clamp(0.0, 1.0)
    }
}

fn wrap01(x: f64) -> f64 {
    x - float::floor(x)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let span = edge1 - edge0;
    if span.abs() < 1e-12 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = clamp01((x - edge0) / span);
    t * t * (3.0 - 2.0 * t)
}

fn smooth_band(h: f64, lo0: f64, lo1: f64, hi0: f64, hi1: f64) -> f64 {
    smoothstep(lo0, lo1, h) * (1.0 - smoothstep(hi0, hi1, h))
}

fn remap_clamped(v: f64, in_lo: f64, in_hi: f64, out_lo: f64, out_hi: f64) -> f64 {
    let span = in_hi - in_lo;
    if span.abs() < 1e-12 {
        return if v >= in_hi { out_hi } else { out_lo };
    }
    let t = clamp01((v - in_lo) / span);
    out_lo + (out_hi - out_lo) * t
}

fn build_perm(rng: &mut Rng) -> [u8; 256] {
    let mut p = [0u8; 256];
    for (i, slot) in p.iter_mut().enumerate() {
        *slot = i as u8;
    }
    for i in (1..256).rev() {
        let j = (rng.next_u64() as usize) % (i + 1);
        p.swap(i, j);
    }
    p
}

fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn grad3(hash: u8, x: f64, y: f64, z: f64) -> f64 {
    match hash & 15 {
        0 => x + y,
        1 => -x + y,
        2 => x - y,
        3 => -x - y,
        4 => x + z,
        5 => -x + z,
        6 => x - z,
        7 => -x - z,
        8 => y + z,
        9 => -y + z,
        10 => y - z,
        11 => -y - z,
        12 => y + x,
        13 => -y + z,
        14 => y - x,
        _ => -y - z,
    }
}

fn perlin_periodic(u: f64, v: f64, w: f64, period: usize, perm: &[u8; 256]) -> f64 {
    let pf = period as f64;
    let x = wrap01(u) * pf;
    let y = wrap01(v) * pf;
    let z = wrap01(w) * pf;

    let x0 = (float::floor(x) as usize) % period;
    let y0 = (float::floor(y) as usize) % period;
    let z0 = (float::floor(z) as usize) % period;
    let x1 = (x0 + 1) % period;
    let y1 = (y0 + 1) % period;
    let z1 = (z0 + 1) % period;

    let fx = x - float::floor(x);
    let fy = y - float::floor(y);
    let fz = z - float::floor(z);

    let sx = fade(fx);
    let sy = fade(fy);
    let sz = fade(fz);

    let h = |ix: usize, iy: usize, iz: usize| -> u8 {
        let a = perm[ix & 255];
        let b = perm[(a as usize + iy) & 255];
        perm[(b as usize + iz) & 255]
    };

    let n000 = grad3(h(x0, y0, z0), fx, fy, fz);
    let n100 = grad3(h(x1, y0, z0), fx - 1.0, fy, fz);
    let n010 = grad3(h(x0, y1, z0), fx, fy - 1.0, fz);
    let n110 = grad3(h(x1, y1, z0), fx - 1.0, fy - 1.0, fz);
    let n001 = grad3(h(x0, y0, z1), fx, fy, fz - 1.0);
    let n101 = grad3(h(x1, y0, z1), fx - 1.0, fy, fz - 1.0);
    let n011 = grad3(h(x0, y1, z1), fx, fy - 1.0, fz - 1.0);
    let n111 = grad3(h(x1, y1, z1), fx - 1.0, fy - 1.0, fz - 1.0);

    let nx00 = lerp(n000, n100, sx);
    let nx10 = lerp(n010, n110, sx);
    let nx01 = lerp(n001, n101, sx);
    let nx11 = lerp(n011, n111, sx);
    let nxy0 = lerp(nx00, nx10, sy);
    let nxy1 = lerp(nx01, nx11, sy);
    lerp(nxy0, nxy1, sz)
}

fn worley_points(cells: usize, rng: &mut Rng) -> Vec<[f64; 3]> {
    let mut pts = vec![[0.0; 3]; cells * cells * cells];
    for p in &mut pts {
        p[0] = rng.next_f64();
        p[1] = rng.next_f64();
        p[2] = rng.next_f64();
    }
    pts
}

fn worley_periodic(u: f64, v: f64, w: f64, cells: usize, pts: &[[f64; 3]]) -> f64 {
    let cf = cells as f64;
    let x = wrap01(u) * cf;
    let y = wrap01(v) * cf;
    let z = wrap01(w) * cf;

    let ix = float::floor(x) as usize % cells;
    let iy = float::floor(y) as usize % cells;
    let iz = float::floor(z) as usize % cells;
    let fx = x - float::floor(x);
    let fy = y - float::floor(y);
    let fz = z - float::floor(z);

    let xs = [(ix + cells - 1) % cells, ix, (ix + 1) % cells];
    let ys = [(iy + cells - 1) % cells, iy, (iy + 1) % cells];
    let zs = [(iz + cells - 1) % cells, iz, (iz + 1) % cells];

    let mut min_d2 = 1e9;
    for (kz, &cz) in zs.iter().enumerate() {
        let dz = (kz as i32 - 1) as f64 - fz;
        let z_off = cz * cells;
        for (ky, &cy) in ys.iter().enumerate() {
            let dy = (ky as i32 - 1) as f64 - fy;
            let yz_off = (cy + z_off) * cells;
            for (kx, &cx) in xs.iter().enumerate() {
                let dx = (kx as i32 - 1) as f64 - fx;
                let p = pts[cx + yz_off];
                let rx = dx + p[0];
                let ry = dy + p[1];
                let rz = dz + p[2];
                let d2 = rx * rx + ry * ry + rz * rz;
                if d2 < min_d2 {
                    min_d2 = d2;
                }
            }
        }
    }
    float::sqrt(min_d2).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
