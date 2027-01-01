//! Volcanic flank terrain presets, eruption setups, and camera framing for
//! `simbiguity-lava-wasm`.

#[cfg(not(target_arch = "wasm32"))]
use core::f64::consts::LN_2;
use std::vec;
use std::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_lava::{Boundary, LavaError, LavaFlow, LavaKind};
#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::float::{abs, copysign};
use simbiguity_math::float::{exp, sin};
#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::F64x2;
use simbiguity_math::Vec3;
use simbiguity_render::{apply_outdoor_atmosphere, LightSource, OrbitCamera, Scene};

use crate::geometry::hottest_glow_position;
use crate::ground::sin_and_cos_pair;

#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::excessive_precision)]
const LN2_HI: f64 = 6.931_471_803_691_238_164_90e-1;
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::excessive_precision)]
const LN2_LO: f64 = 1.908_214_929_270_587_700_02e-10;

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn round_small(x: f64) -> f64 {
    let t = (x as i64) as f64;
    if abs(x - t) >= 0.5 {
        t + copysign(1.0, x)
    } else {
        t
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn scale_pow2_normal(x: f64, k: i32) -> f64 {
    x * f64::from_bits(((k + 1023) as u64) << 52)
}

/// Evaluates 4 exponentials in `(-700, 700)` bit-identically to
/// `simbiguity_math::float::exp` using two overlapped `F64x2` streams.
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn exp_x4_fast(x0: f64, x1: f64, x2: f64, x3: f64) -> [f64; 4] {
    let k0 = round_small(x0 / LN_2);
    let k1 = round_small(x1 / LN_2);
    let k2 = round_small(x2 / LN_2);
    let k3 = round_small(x3 / LN_2);
    let hi = F64x2::splat(LN2_HI);
    let lo = F64x2::splat(LN2_LO);
    let kv0 = F64x2::new(k0, k1);
    let kv1 = F64x2::new(k2, k3);
    let r0 = (F64x2::new(x0, x1) - kv0 * hi) - kv0 * lo;
    let r1 = (F64x2::new(x2, x3) - kv1 * hi) - kv1 * lo;
    let one = F64x2::splat(1.0);
    let (mut s0, mut s1) = (one, one);
    macro_rules! step_mul {
        ($c:expr) => {
            let m = F64x2::splat($c);
            s0 = one + (r0 * s0) * m;
            s1 = one + (r1 * s1) * m;
        };
    }
    step_mul!(1.0 / 14.0);
    step_mul!(1.0 / 13.0);
    step_mul!(1.0 / 12.0);
    step_mul!(1.0 / 11.0);
    step_mul!(1.0 / 10.0);
    step_mul!(1.0 / 9.0);
    step_mul!(0.125);
    step_mul!(1.0 / 7.0);
    step_mul!(1.0 / 6.0);
    step_mul!(1.0 / 5.0);
    step_mul!(0.25);
    let d3 = F64x2::splat(3.0);
    s0 = one + (r0 * s0) / d3;
    s1 = one + (r1 * s1) / d3;
    step_mul!(0.5);
    let [t0, t1] = (one + r0 * s0).to_array();
    let [t2, t3] = (one + r1 * s1).to_array();
    [
        scale_pow2_normal(t0, k0 as i32),
        scale_pow2_normal(t1, k1 as i32),
        scale_pow2_normal(t2, k2 as i32),
        scale_pow2_normal(t3, k3 as i32),
    ]
}

/// Grid resolution along X and Z for the 3D volcanic flank showcase.
pub const GRID_N: usize = 48;

/// World cell spacing in metres (`48 × 5.5 m = 264 m` volcano flank).
pub const CELL_SIZE_M: f64 = 5.5;

/// Horizontal render-space scale (world metres -> render metres).
pub(crate) const HORIZ_SCALE: f64 = 1.0 / 16.5;

/// Vertical render-space scale (world metres -> render metres).
pub(crate) const VERT_SCALE: f64 = 0.085;

/// One of the three showcase scenarios in `site/demos/lava/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    /// Active basalt eruption channelling down a volcanic flank and building levées.
    Channel = 0,
    /// Post-eruption basalt lobe cooling from bright orange to dark rock and stalling.
    Stall = 1,
    /// Side-by-side runny basalt vs sticky andesite runout on twin parallel chutes.
    Compare = 2,
}

impl SceneKind {
    /// Decodes a numeric ABI scene code (`0..=2`).
    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Channel),
            1 => Some(Self::Stall),
            2 => Some(Self::Compare),
            _ => None,
        }
    }

    /// URL slug for this scenario.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Channel => "channel",
            Self::Stall => "stall",
            Self::Compare => "compare",
        }
    }

    /// Default lava composition code (`0 = basalt`, `1 = andesite`).
    pub const fn default_lava_code(self) -> u32 {
        0
    }

    /// Default vent effusion rate (m³/s) for the primary vent.
    pub const fn default_effusion(self) -> f64 {
        match self {
            Self::Channel => 12.0,
            Self::Stall => 0.0,
            Self::Compare => 14.0,
        }
    }

    /// Default eruption temperature (K) for the primary vent.
    pub const fn default_temp(self) -> f64 {
        match self {
            Self::Channel => 1440.0,
            Self::Stall => 1365.0,
            Self::Compare => 1440.0,
        }
    }

    /// Primary vent cell `(ix, iz)`.
    pub const fn primary_vent(self) -> (usize, usize) {
        match self {
            Self::Channel | Self::Stall => (7, 24),
            Self::Compare => (7, 13),
        }
    }

    /// Secondary (andesite) vent cell `(ix, iz)` for `Compare`.
    pub const fn secondary_vent(self) -> (usize, usize) {
        (7, 35)
    }
}

/// Converts world-space `(x, y, z)` in metres into centred 3D render-space.
pub(crate) fn world_to_render(p: Vec3) -> Vec3 {
    let half = 0.5 * (GRID_N as f64) * CELL_SIZE_M;
    Vec3::new(
        (p.x - half) * HORIZ_SCALE,
        p.y * VERT_SCALE,
        (p.z - half) * HORIZ_SCALE,
    )
}

/// Builds a sloped volcanic flank bed with a subtle winding gully (for
/// `Channel`/`Stall`) or twin symmetric parallel chutes separated by a ridge
/// (for `Compare`).
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn build_volcano_bed(kind: SceneKind) -> Vec<f64> {
    let n = GRID_N;
    let mut bed = vec![0.0; n * n];
    let domain = (n as f64) * CELL_SIZE_M;

    #[cfg(target_arch = "wasm32")]
    {
        for iz in 0..n {
            let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
            let dz_c = wz - 0.5 * domain;
            let dz_c2 = dz_c * dz_c;
            for ix in 0..n {
                let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
                let u = wx / domain;
                let base_slope = 23.0 * (1.0 - u) + 5.0 * (1.0 - u) * (1.0 - u);
                let (sr, cr) = sin_and_cos_pair(wx * 0.048 + wz * 0.036, wx * 0.082 - wz * 0.068);
                let rough = 0.45 * sr + 0.30 * cr;
                let elev = match kind {
                    SceneKind::Channel | SceneKind::Stall => {
                        let z_center = 0.5 * domain + 14.0 * sin((u - 0.12) * 3.8);
                        let dz = wz - z_center;
                        let gully = -2.4 * exp(-(dz * dz) / (2.0 * 24.0 * 24.0));
                        let dx_c = wx - 16.0;
                        let rim = 3.8 * exp(-(dx_c * dx_c + dz_c2) / (2.0 * 22.0 * 22.0));
                        base_slope + gully + rim + rough
                    }
                    SceneKind::Compare => {
                        let dz_l = wz - 71.0;
                        let dz_r = wz - 193.0;
                        let dz_mid = wz - 132.0;
                        let chute_l = -2.2 * exp(-(dz_l * dz_l) / (2.0 * 22.0 * 22.0));
                        let chute_r = -2.2 * exp(-(dz_r * dz_r) / (2.0 * 22.0 * 22.0));
                        let divider = 5.5 * exp(-(dz_mid * dz_mid) / (2.0 * 11.0 * 11.0));
                        base_slope + chute_l + chute_r + divider + 0.35 * rough
                    }
                };
                bed[iz * n + ix] = elev;
            }
        }
        return bed;
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut base_slope_x = [0.0_f64; GRID_N];
        let mut z_center_x = [0.0_f64; GRID_N];
        let mut dx_c2_x = [0.0_f64; GRID_N];
        for ix in 0..n {
            let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
            let u = wx / domain;
            base_slope_x[ix] = 23.0 * (1.0 - u) + 5.0 * (1.0 - u) * (1.0 - u);
            if !matches!(kind, SceneKind::Compare) {
                z_center_x[ix] = 0.5 * domain + 14.0 * sin((u - 0.12) * 3.8);
                let dx_c = wx - 16.0;
                dx_c2_x[ix] = dx_c * dx_c;
            }
        }

        for iz in 0..n {
            let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
            let row = iz * n;
            let dz_c = wz - 0.5 * domain;
            let dz_c2 = dz_c * dz_c;
            let (chute_l, chute_r, divider) = if matches!(kind, SceneKind::Compare) {
                let dz_l = wz - 71.0;
                let dz_r = wz - 193.0;
                let dz_mid = wz - 132.0;
                (
                    -2.2 * exp(-(dz_l * dz_l) / (2.0 * 22.0 * 22.0)),
                    -2.2 * exp(-(dz_r * dz_r) / (2.0 * 22.0 * 22.0)),
                    5.5 * exp(-(dz_mid * dz_mid) / (2.0 * 11.0 * 11.0)),
                )
            } else {
                (0.0, 0.0, 0.0)
            };

            if matches!(kind, SceneKind::Compare) {
                for ix in 0..n {
                    let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
                    let (sr, cr) =
                        sin_and_cos_pair(wx * 0.048 + wz * 0.036, wx * 0.082 - wz * 0.068);
                    let rough = 0.45 * sr + 0.30 * cr;
                    bed[row + ix] = base_slope_x[ix] + chute_l + chute_r + divider + 0.35 * rough;
                }
            } else {
                let mut ix = 0;
                while ix + 2 <= n {
                    let wx0 = (ix as f64 + 0.5) * CELL_SIZE_M;
                    let wx1 = ((ix + 1) as f64 + 0.5) * CELL_SIZE_M;
                    let (sr0, cr0) =
                        sin_and_cos_pair(wx0 * 0.048 + wz * 0.036, wx0 * 0.082 - wz * 0.068);
                    let (sr1, cr1) =
                        sin_and_cos_pair(wx1 * 0.048 + wz * 0.036, wx1 * 0.082 - wz * 0.068);
                    let dz0 = wz - z_center_x[ix];
                    let dz1 = wz - z_center_x[ix + 1];
                    let [eg0, er0, eg1, er1] = exp_x4_fast(
                        -(dz0 * dz0) / (2.0 * 24.0 * 24.0),
                        -(dx_c2_x[ix] + dz_c2) / (2.0 * 22.0 * 22.0),
                        -(dz1 * dz1) / (2.0 * 24.0 * 24.0),
                        -(dx_c2_x[ix + 1] + dz_c2) / (2.0 * 22.0 * 22.0),
                    );
                    let rough0 = 0.45 * sr0 + 0.30 * cr0;
                    let rough1 = 0.45 * sr1 + 0.30 * cr1;
                    bed[row + ix] = base_slope_x[ix] + (-2.4 * eg0) + (3.8 * er0) + rough0;
                    bed[row + ix + 1] = base_slope_x[ix + 1] + (-2.4 * eg1) + (3.8 * er1) + rough1;
                    ix += 2;
                }
            }
        }
        bed
    }
}

/// Reference pre-change scalar `build_volcano_bed` used by parity tests and
/// legacy boot cost baselines.
#[cfg(test)]
pub(crate) fn build_volcano_bed_legacy(kind: SceneKind) -> Vec<f64> {
    use simbiguity_math::float::cos;
    let n = GRID_N;
    let mut bed = vec![0.0; n * n];
    let domain = (n as f64) * CELL_SIZE_M;

    for iz in 0..n {
        let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
        for ix in 0..n {
            let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
            let u = wx / domain;
            let base_slope = 23.0 * (1.0 - u) + 5.0 * (1.0 - u) * (1.0 - u);
            let rough = 0.45 * sin(wx * 0.048 + wz * 0.036) + 0.30 * cos(wx * 0.082 - wz * 0.068);
            let elev = match kind {
                SceneKind::Channel | SceneKind::Stall => {
                    let z_center = 0.5 * domain + 14.0 * sin((u - 0.12) * 3.8);
                    let dz = wz - z_center;
                    let gully = -2.4 * exp(-(dz * dz) / (2.0 * 24.0 * 24.0));
                    let dx_c = wx - 16.0;
                    let dz_c = wz - 0.5 * domain;
                    let rim = 3.8 * exp(-(dx_c * dx_c + dz_c * dz_c) / (2.0 * 22.0 * 22.0));
                    base_slope + gully + rim + rough
                }
                SceneKind::Compare => {
                    let dz_l = wz - 71.0;
                    let dz_r = wz - 193.0;
                    let dz_mid = wz - 132.0;
                    let chute_l = -2.2 * exp(-(dz_l * dz_l) / (2.0 * 22.0 * 22.0));
                    let chute_r = -2.2 * exp(-(dz_r * dz_r) / (2.0 * 22.0 * 22.0));
                    let divider = 5.5 * exp(-(dz_mid * dz_mid) / (2.0 * 11.0 * 11.0));
                    base_slope + chute_l + chute_r + divider + 0.35 * rough
                }
            };
            bed[iz * n + ix] = elev;
        }
    }
    bed
}

/// Builds and warm-steps the primary (and optional secondary) [`LavaFlow`]
/// instances for `kind`.
pub(crate) fn build_preset_flows(
    kind: SceneKind,
) -> Result<(LavaFlow, Option<LavaFlow>), LavaError> {
    let bed = build_volcano_bed(kind);
    let (vx, vz) = kind.primary_vent();

    match kind {
        SceneKind::Channel => {
            let mut flow = LavaFlow::new(GRID_N, GRID_N, &bed, CELL_SIZE_M, LavaKind::Basalt)?
                .with_boundary(Boundary::Closed);
            flow.set_vent(vx, vz, kind.default_effusion(), kind.default_temp())?;
            // Warm-step 210 s so the channel runs ~70% down the flank with cooled dark levées.
            for _ in 0..35 {
                flow.step(Seconds(6.0));
            }
            Ok((flow, None))
        }
        SceneKind::Stall => {
            let mut flow = LavaFlow::new(GRID_N, GRID_N, &bed, CELL_SIZE_M, LavaKind::Basalt)?
                .with_boundary(Boundary::Closed);
            // Pulse eruption for 90 s, then shut off vent and cool for 360 s until stalled.
            flow.set_vent(vx, vz, 14.0, 1365.0)?;
            for _ in 0..18 {
                flow.step(Seconds(5.0));
            }
            flow.clear_vents();
            for _ in 0..36 {
                flow.step(Seconds(10.0));
            }
            Ok((flow, None))
        }
        SceneKind::Compare => {
            let mut basalt = LavaFlow::new(GRID_N, GRID_N, &bed, CELL_SIZE_M, LavaKind::Basalt)?
                .with_boundary(Boundary::Closed);
            basalt.set_vent(vx, vz, kind.default_effusion(), 1440.0)?;

            let (vx2, vz2) = kind.secondary_vent();
            let mut andesite =
                LavaFlow::new(GRID_N, GRID_N, &bed, CELL_SIZE_M, LavaKind::Andesite)?
                    .with_boundary(Boundary::Closed);
            andesite.set_vent(vx2, vz2, kind.default_effusion(), 1273.0)?;

            // Step both identically for 180 s so basalt runs far down while andesite piles into a stubby lobe.
            for _ in 0..36 {
                basalt.step(Seconds(5.0));
                andesite.step(Seconds(5.0));
            }
            Ok((basalt, Some(andesite)))
        }
    }
}

/// Framing camera for each scenario preset.
pub(crate) fn preset_camera(kind: SceneKind) -> OrbitCamera {
    let (target, yaw, pitch, distance) = match kind {
        SceneKind::Channel => (Vec3::new(-0.8, 2.0, 0.0), 0.72, 0.34, 15.6),
        SceneKind::Stall => (Vec3::new(-0.6, 1.9, 0.0), 0.68, 0.34, 15.2),
        SceneKind::Compare => (Vec3::new(-1.0, 2.0, 0.0), 0.34, 0.44, 17.6),
    };
    OrbitCamera {
        target,
        distance,
        yaw,
        pitch,
        ..OrbitCamera::default()
    }
}

/// Precomputed volcanic dusk atmospheric constants matching `simbiguity-sky`
/// for `(19.4°N, 0°E, 2025-03-20 17:55 UTC, turbidity = 3.2)` bit for bit.
const VOLCANIC_TURB: f64 = 3.2;
const VOLCANIC_SUN_DIR: Vec3 =
    Vec3::new(0.7271695024459945, 0.1414409602772122, -0.6717283449939453);
const VOLCANIC_SUN_COLOR: [f32; 3] = [1.7941368, 0.8459709, 0.18736991];
const VOLCANIC_SUN_LUX: f64 = 17281.391933749983;
const VOLCANIC_TAU_R: [f64; 3] = [
    0.042133403791038825,
    0.10013436225338733,
    0.24887197211720855,
];
const VOLCANIC_TAU_A: [f64; 3] = [0.167731651417249, 0.22100653368647294, 0.29538479080211866];

/// Applies physical `simbiguity-sky` volcanic dusk lighting, Rayleigh/aerosol
/// sky dome and distance haze, outdoor `SkyIbl`, and a dynamic warm point light
/// above the hottest incandescent lava core.
pub(crate) fn apply_volcanic_lighting(
    scene: &mut Scene,
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
) {
    let sky_lux = 2_400.0;
    let sky_color = [0.68f32, 0.44, 0.34];

    apply_outdoor_atmosphere(
        scene,
        VOLCANIC_SUN_DIR,
        VOLCANIC_SUN_LUX,
        VOLCANIC_SUN_COLOR,
        sky_lux,
        sky_color,
        VOLCANIC_TAU_R,
        VOLCANIC_TAU_A,
        VOLCANIC_TURB,
        11.9,
        1,
    );

    // Warm incandescent point light lifted softly above the hottest magma core.
    let point = lava_glow_point_light(primary, secondary);
    if let Some(last @ LightSource::Point { .. }) = scene.lights.last_mut() {
        *last = point;
    } else {
        scene.lights.push(point);
    }
}

/// Reference runtime volcanic lighting computation used by parity tests and
/// legacy boot cost baselines.
#[cfg(test)]
pub(crate) fn apply_volcanic_lighting_runtime(
    scene: &mut Scene,
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
) {
    use simbiguity_math::float::sin_cos;
    use simbiguity_sky::atmosphere::{aerosol_depth, rayleigh_depth, sunlight, WAVELENGTHS};
    use simbiguity_sky::sun::solar_position;
    use simbiguity_sky::{Place, UtcDateTime};

    let turb = VOLCANIC_TURB;
    let (elev, azim) = match (Place::new(19.4, 0.0), UtcDateTime::new(2025, 3, 20, 17.55)) {
        (Ok(place), Ok(dt)) => match solar_position(&dt, &place) {
            Ok(p) => (p.elevation.max(4.5), p.azimuth),
            Err(_) => (6.5, 265.0),
        },
        _ => (6.5, 265.0),
    };
    let (se, ce) = sin_cos(elev.to_radians());
    let (sa, ca) = sin_cos((azim - 220.0).to_radians());
    let sun_dir = Vec3::new(ce * sa, se, -ce * ca)
        .normalize()
        .unwrap_or(Vec3::Y);
    let sun = sunlight(elev, turb).ok();
    let sun_color = sun.map_or([0.96, 0.72, 0.56], |s| {
        [s.color[0] as f32, s.color[1] as f32, s.color[2] as f32]
    });
    let sun_lux = sun.map_or(14_000.0, |s| s.lux.clamp(9_000.0, 22_000.0));
    let sky_lux = 2_400.0;
    let sky_color = [0.68f32, 0.44, 0.34];
    let tau_r = [
        rayleigh_depth(WAVELENGTHS[0]),
        rayleigh_depth(WAVELENGTHS[1]),
        rayleigh_depth(WAVELENGTHS[2]),
    ];
    let tau_a = [
        aerosol_depth(WAVELENGTHS[0], turb),
        aerosol_depth(WAVELENGTHS[1], turb),
        aerosol_depth(WAVELENGTHS[2], turb),
    ];

    apply_outdoor_atmosphere(
        scene, sun_dir, sun_lux, sun_color, sky_lux, sky_color, tau_r, tau_a, turb, 11.9, 1,
    );

    let point = lava_glow_point_light(primary, secondary);
    if let Some(last @ LightSource::Point { .. }) = scene.lights.last_mut() {
        *last = point;
    } else {
        scene.lights.push(point);
    }
}

/// Builds the dynamic warm incandescent point light above the hottest active
/// magma core.
fn lava_glow_point_light(primary: &LavaFlow, secondary: Option<&LavaFlow>) -> LightSource {
    let hot_pos = hottest_glow_position(primary, secondary) + Vec3::new(0.0, 1.4, 0.0);
    let max_t = primary.state().max_temperature();
    let glow_lm = if max_t > 900.0 {
        let f = ((max_t - 900.0) / 540.0).clamp(0.0, 1.0);
        32_000.0 * f * f
    } else {
        4_000.0
    };
    LightSource::Point {
        position: hot_pos,
        color: [1.0, 0.52, 0.16],
        lumens: glow_lm,
        range: 24.0,
    }
}

/// Updates only the dynamic lava point light in place without recomputing the
/// static volcanic dusk sky, atmosphere, or IBL.
pub(crate) fn update_volcanic_point_light(
    scene: &mut Scene,
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
) {
    let point = lava_glow_point_light(primary, secondary);
    if let Some(last @ LightSource::Point { .. }) = scene.lights.last_mut() {
        *last = point;
    } else {
        apply_volcanic_lighting(scene, primary, secondary);
    }
}
