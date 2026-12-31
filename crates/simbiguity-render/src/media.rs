//! Light in the air: participating media, the physics of fog, haze, smoke
//! and dusty sunbeams.
//!
//! Clear air lets light pass untouched, so the only things you see are
//! surfaces. Fill the air with droplets or dust and every cubic metre of it
//! starts to act on the light passing through it, in two ways:
//!
//! - **Absorption** (`σa`, per metre) turns light into heat. Soot absorbs
//!   a lot, water droplets hardly at all.
//! - **Scattering** (`σs`, per metre) bounces light off in a new direction.
//!   It takes light out of a beam (so far things fade) and puts light into
//!   your line of sight (so the air itself glows where light passes).
//!
//! Their sum is the **extinction** `σt = σa + σs`. Over a distance `d`, the
//! fraction of light that gets through is the **Beer–Lambert law**:
//!
//! ```text
//! T(d) = e^(−σt · d)
//! ```
//!
//! Fog with `σt = 0.1 /m` lets `e^(−1) ≈ 37 %` of the light through over
//! ten metres: that is why fog hides the far end of a hallway.
//!
//! *Which way* scattered light goes is the **phase function** `p(θ)`, a
//! probability density over the sphere of directions (per steradian), so it
//! integrates to 1. Tiny molecules scatter evenly, `p = 1/(4π)`. Dust and
//! droplets throw most light onward, nearly straight ahead, which is why a
//! sunbeam is brightest when you look toward the sun. The
//! **Henyey–Greenstein** function captures both with one number `g`, the
//! average cosine of the scattering angle: `g = 0` is even, `g → 1` all
//! forward, `g < 0` backward.
//!
//! A pixel looking through a medium sees the surface behind it dimmed by
//! `T`, plus the light scattered toward the eye all along the way
//! (**single scattering**: each photon bounces once, off the air, into the
//! eye):
//!
//! ```text
//! L = L_surface · T(d) + ∫₀^d T(t) · σs(t) · S(t) dt
//! S(t) = Σ_lights p(θ) · E_light(t) · visible(t)  +  L_ambient
//! ```
//!
//! `visible` comes from the shadow maps ([`crate::shadow`]): air in a
//! shadow receives no light from that lamp. That is what carves sunbeams
//! out of a dusty room.
//!
//! Real-time renderers evaluate the integral in a **froxel** grid
//! ("frustum voxels"): the view is cut into tiles across the screen and
//! slices in depth, spaced exponentially so nearby air (where detail shows)
//! gets thin slices and the distance gets thick ones. [`Froxels`] sizes the
//! grid; [`march`] is the CPU reference of the ray march through its
//! slices that `site/js/shaders/air.frag` runs on the GPU.

use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::brdf::{point_candela, range_window, spot_candela, spot_cone, PI};
use crate::scene::LightSource;

/// The most [`DensityVolume`]s a frame sends to the GPU.
pub const MAX_VOLUMES: usize = 2;

/// A box of extra density: a dusty corner, the smoke above a fire, a bank
/// of fog. Its density adds to the medium's everywhere-density inside it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DensityVolume {
    /// Lowest corner, metres.
    pub min: Vec3,
    /// Highest corner, metres.
    pub max: Vec3,
    /// Extra density inside the box (multiplies the medium's
    /// coefficients, like [`Medium::density`]).
    pub density: f64,
}

impl DensityVolume {
    /// Whether `p` is inside the box (faces included).
    pub fn contains(&self, p: Vec3) -> bool {
        p.x >= self.min.x
            && p.x <= self.max.x
            && p.y >= self.min.y
            && p.y <= self.max.y
            && p.z >= self.min.z
            && p.z <= self.max.z
    }
}

/// The air of a scene: how much it scatters and absorbs, which way it
/// scatters, and where it is thicker.
///
/// The coefficients are for density 1; the actual density at a point is
/// [`Medium::density`] plus every [`DensityVolume`] containing it. The
/// density is a plain field the scene fills in, so a fluid simulation's
/// smoke could feed it later without the renderer knowing about fluids.
#[derive(Debug, Clone, PartialEq)]
pub struct Medium {
    /// Density everywhere (0 = clear air).
    pub density: f64,
    /// Scattering coefficient `σs` at density 1, per metre.
    pub scattering: f64,
    /// Absorption coefficient `σa` at density 1, per metre.
    pub absorption: f64,
    /// Henyey–Greenstein asymmetry `g` in `(−1, 1)`: 0 scatters evenly,
    /// positive values throw light forward (dust ≈ 0.6–0.8).
    pub g: f64,
    /// Local boxes of extra density. Only the first [`MAX_VOLUMES`] are
    /// drawn.
    pub volumes: Vec<DensityVolume>,
    /// How far the march looks into empty sky (where there is no surface
    /// to stop at), metres.
    pub far: f64,
}

impl Default for Medium {
    /// Perfectly clear air: nothing scatters, nothing is drawn.
    fn default() -> Medium {
        Medium {
            density: 0.0,
            scattering: 0.0,
            absorption: 0.0,
            g: 0.0,
            volumes: Vec::new(),
            far: 40.0,
        }
    }
}

impl Medium {
    /// Fog: a little absorption, and scattering a touch forward. With
    /// `scattering = 0.1` (σt ≈ 0.1 /m) the far wall of a ten-metre
    /// hallway is dimmed to about a third.
    pub fn fog(scattering: f64) -> Medium {
        Medium {
            density: 1.0,
            scattering,
            absorption: scattering * 0.05,
            g: 0.3,
            ..Medium::default()
        }
    }

    /// Dusty air: thin, but strongly forward scattering, so a sunbeam
    /// shines when you look up it toward the window.
    pub fn dust(scattering: f64) -> Medium {
        Medium {
            density: 1.0,
            scattering,
            absorption: scattering * 0.1,
            g: 0.7,
            ..Medium::default()
        }
    }

    /// Smoke: absorbs a good share of what it meets (soot), and scatters
    /// mildly forward.
    pub fn smoke(scattering: f64) -> Medium {
        Medium {
            density: 1.0,
            scattering,
            absorption: scattering * 0.5,
            g: 0.4,
            ..Medium::default()
        }
    }

    /// Whether this medium does anything at all: some density somewhere
    /// and some coefficient to act with. Clear air costs nothing.
    pub fn is_active(&self) -> bool {
        let dense = self.density > 0.0 || self.volumes.iter().any(|v| v.density > 0.0);
        dense && (self.scattering > 0.0 || self.absorption > 0.0)
    }

    /// The density at `p`: the everywhere-density plus every volume
    /// containing `p`.
    pub fn density_at(&self, p: Vec3) -> f64 {
        self.density
            + self
                .volumes
                .iter()
                .take(MAX_VOLUMES)
                .filter(|v| v.contains(p))
                .map(|v| v.density)
                .sum::<f64>()
    }

    /// Extinction `σt = (σa + σs) · density` at `p`, per metre.
    pub fn extinction_at(&self, p: Vec3) -> f64 {
        (self.scattering + self.absorption) * self.density_at(p)
    }

    /// The medium as the GPU reads it, one `vec4` each:
    ///
    /// ```text
    /// [0] u_airMedium   σs, σa (at density 1), g, far
    /// [1] u_airGrid     everywhere-density, slices, near, 0
    /// [2] u_airVolume0  min corner, density     [3] max corner, 0
    /// [4] u_airVolume1  min corner, density     [5] max corner, 0
    /// ```
    ///
    /// Unused volume slots are all zeros: density 0 adds nothing.
    #[inline(never)]
    pub fn uniforms(&self, froxels: &Froxels) -> [[f32; 4]; 2 + 2 * MAX_VOLUMES] {
        let mut u = [[0.0f32; 4]; 2 + 2 * MAX_VOLUMES];
        u[0] = [
            self.scattering as f32,
            self.absorption as f32,
            self.g as f32,
            froxels.far as f32,
        ];
        u[1] = [
            self.density as f32,
            froxels.slices as f32,
            froxels.near as f32,
            0.0,
        ];
        for (k, v) in self.volumes.iter().take(MAX_VOLUMES).enumerate() {
            u[2 + 2 * k] = [
                v.min.x as f32,
                v.min.y as f32,
                v.min.z as f32,
                v.density as f32,
            ];
            u[3 + 2 * k] = [v.max.x as f32, v.max.y as f32, v.max.z as f32, 0.0];
        }
        u
    }
}

/// Beer–Lambert transmittance: the fraction of light that survives `d`
/// metres of a medium with extinction `sigma_t` per metre, `e^(−σt · d)`.
/// It is 1 for no medium or no distance, and halves every `ln 2 / σt`
/// metres.
pub fn transmittance(sigma_t: f64, d: f64) -> f64 {
    float::exp(-sigma_t.max(0.0) * d.max(0.0))
}

/// The Henyey–Greenstein phase function, per steradian:
///
/// ```text
/// p(θ) = (1 − g²) / (4π · (1 + g² − 2g·cos θ)^(3/2))
/// ```
///
/// `cos_theta` is the cosine of the scattering angle between the light's
/// travel and the scattered ray (1 = straight on). It integrates to 1 over
/// the sphere for any `g` in `(−1, 1)`; `g = 0` gives the even `1/(4π)`.
pub fn henyey_greenstein(g: f64, cos_theta: f64) -> f64 {
    let g2 = g * g;
    let denom = 1.0 + g2 - 2.0 * g * cos_theta.clamp(-1.0, 1.0);
    (1.0 - g2) / (4.0 * PI * denom * float::sqrt(denom.max(1e-12)))
}

/// The froxel grid: the view cut into `tile × tile`-pixel columns across
/// the screen and [`Froxels::slices`] slices in depth between `near` and
/// `far`.
///
/// Slices are spaced exponentially, `z_k = near · (far/near)^(k/n)`, so
/// each is the same *fraction* deeper than the last: thin up close, where
/// a shaft's edge must be sharp, thick in the distance, where the eye
/// cannot tell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Froxels {
    /// Froxel columns across.
    pub columns: u32,
    /// Froxel rows down.
    pub rows: u32,
    /// Depth slices.
    pub slices: u32,
    /// Depth of the first slice boundary, metres.
    pub near: f64,
    /// Depth of the last slice boundary, metres.
    pub far: f64,
}

/// Screen pixels per froxel column and row.
pub const FROXEL_TILE: u32 = 8;
/// Depth slices of the froxel grid.
pub const FROXEL_SLICES: u32 = 48;
/// The nearest slice boundary, metres: closer air is too thin to show.
pub const FROXEL_NEAR: f64 = 0.1;

/// Fixed froxel volume columns across the screen (160 × 90 × 64 = 921,600 cells).
pub const FROXEL_VOL_COLUMNS: u32 = 160;
/// Fixed froxel volume rows down the screen.
pub const FROXEL_VOL_ROWS: u32 = 90;
/// Fixed froxel volume depth slices.
pub const FROXEL_VOL_SLICES: u32 = 64;
/// Horizontal tile count of the 8 × 8 2D froxel slice atlas.
pub const FROXEL_ATLAS_TILES_X: u32 = 8;
/// Vertical tile count of the 8 × 8 2D froxel slice atlas.
pub const FROXEL_ATLAS_TILES_Y: u32 = 8;
/// Pixel width of the 8 × 8 tiled froxel atlas (`160 × 8 = 1280`).
pub const FROXEL_ATLAS_WIDTH: u32 = FROXEL_VOL_COLUMNS * FROXEL_ATLAS_TILES_X;
/// Pixel height of the 8 × 8 tiled froxel atlas (`90 × 8 = 720`).
pub const FROXEL_ATLAS_HEIGHT: u32 = FROXEL_VOL_ROWS * FROXEL_ATLAS_TILES_Y;

impl Froxels {
    /// The grid for a `width × height` view reaching `far` metres: one
    /// column per [`FROXEL_TILE`] pixels (rounded up, at least one) and
    /// [`FROXEL_SLICES`] slices from [`FROXEL_NEAR`].
    pub fn new(width: u32, height: u32, far: f64) -> Froxels {
        let cells = |px: u32| px.max(1).div_ceil(FROXEL_TILE);
        Froxels {
            columns: cells(width),
            rows: cells(height),
            slices: FROXEL_SLICES,
            near: FROXEL_NEAR,
            far: far.max(FROXEL_NEAR * 2.0),
        }
    }

    /// Fixed 160 × 90 × 64 froxel volume packed into an 8 × 8 tiled RGBA16F
    /// atlas (`1280 × 720`, 921,600 cells) reaching `far` metres.
    pub fn volume(far: f64) -> Froxels {
        Froxels {
            columns: FROXEL_VOL_COLUMNS,
            rows: FROXEL_VOL_ROWS,
            slices: FROXEL_VOL_SLICES,
            near: FROXEL_NEAR,
            far: far.max(FROXEL_NEAR * 2.0),
        }
    }

    /// The `(tiles_x, tiles_y)` tile layout of the 2D slice atlas (`8 × 8` for
    /// up to 64 slices).
    pub fn atlas_tiles(&self) -> (u32, u32) {
        (FROXEL_ATLAS_TILES_X, FROXEL_ATLAS_TILES_Y)
    }

    /// Pixel dimensions `(width, height)` of the tiled 2D froxel atlas.
    pub fn atlas_size(&self) -> (u32, u32) {
        let (tx, ty) = self.atlas_tiles();
        (self.columns * tx, self.rows * ty)
    }

    /// Packs `[columns, rows, tiles_x, tiles_y]` for `Uniform::AirFroxel`.
    pub fn atlas_uniform(&self) -> [f32; 4] {
        let (tx, ty) = self.atlas_tiles();
        [self.columns as f32, self.rows as f32, tx as f32, ty as f32]
    }

    /// Maps continuous froxel coordinates `(column, row)` in `[0, columns] ×
    /// [0, rows]` and depth `slice` into normalised atlas UVs `[u, v]`,
    /// clamping half a texel inside the tile so bilinear taps never bleed
    /// across adjacent slice tiles.
    pub fn atlas_uv(&self, column: f64, row: f64, slice: u32) -> [f64; 2] {
        let (tx, ty) = self.atlas_tiles();
        let max_slice = self.slices.saturating_sub(1);
        let s = slice.min(max_slice);
        let tile_x = s % tx;
        let tile_y = s / tx;
        let cols = f64::from(self.columns.max(1));
        let rows = f64::from(self.rows.max(1));
        let u_tile = if self.columns > 1 {
            column.max(0.5).min(cols - 0.5) / cols
        } else {
            0.5
        };
        let v_tile = if self.rows > 1 {
            row.max(0.5).min(rows - 0.5) / rows
        } else {
            0.5
        };
        [
            (f64::from(tile_x) + u_tile) / f64::from(tx),
            (f64::from(tile_y) + v_tile) / f64::from(ty),
        ]
    }

    /// The `[z0, z1]` depth interval (metres) spanned by `slice` (`0..slices`).
    /// Slice 0 starts at `0.0` so air closer than `near` is not skipped.
    pub fn slice_bounds(&self, slice: u32) -> (f64, f64) {
        let z0 = if slice == 0 {
            0.0
        } else {
            self.slice_depth(f64::from(slice))
        };
        let z1 = self.slice_depth(f64::from(slice + 1));
        (z0, z1)
    }

    /// Continuous slice boundary coordinate `k` in `[0, slices]` corresponding
    /// to ray distance `depth` (inverse of [`Self::slice_depth`]).
    pub fn depth_to_slice(&self, depth: f64) -> f64 {
        if depth <= self.near {
            return 0.0;
        }
        let ratio = (self.far / self.near).max(1.0001);
        let k = f64::from(self.slices) * float::ln(depth / self.near) / float::ln(ratio);
        k.max(0.0).min(f64::from(self.slices))
    }

    /// The depth of slice boundary `k` (fractional `k` allowed, for a
    /// jittered march), metres: `near · (far/near)^(k/slices)`.
    pub fn slice_depth(&self, k: f64) -> f64 {
        let ratio = self.far / self.near;
        self.near * float::exp(float::ln(ratio) * k / f64::from(self.slices))
    }

    /// How many froxels the grid holds.
    pub fn count(&self) -> u64 {
        u64::from(self.columns) * u64::from(self.rows) * u64::from(self.slices)
    }
}

/// What a ray through a medium sees, apart from the surface behind it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scatter {
    /// Light scattered toward the eye along the ray (same units as the
    /// source term: cd/m² for a source in lux · sr⁻¹).
    pub in_scatter: f64,
    /// The fraction of the surface's light that reaches the eye.
    pub transmittance: f64,
}

impl Scatter {
    /// Clear air: nothing added, everything through.
    pub const CLEAR: Scatter = Scatter {
        in_scatter: 0.0,
        transmittance: 1.0,
    };

    /// The pixel's light once the medium has acted on `surface`:
    /// `surface · T + in-scatter`.
    pub fn apply(&self, surface: f64) -> f64 {
        surface * self.transmittance + self.in_scatter
    }
}

/// The light from `light` that air at `x` scatters toward an eye looking
/// along `view_dir` (unit, from the eye outward), per unit `σs`: the light's
/// illuminance on a plane facing it times the phase function at the
/// scattering angle, times `visible` (0 in shadow, 1 lit).
///
/// The scattering angle is between the light's travel (away from the
/// light) and the ray back to the eye, so its cosine is `dot(l, view_dir)`
/// with `l` pointing at the light: looking *toward* a light is forward
/// scattering.
pub fn light_source_term(
    light: &LightSource,
    x: Vec3,
    view_dir: Vec3,
    g: f64,
    visible: f64,
) -> f64 {
    if visible <= 0.0 {
        return 0.0;
    }
    let (l, e) = match light.without_spectrum() {
        LightSource::Sun { direction, lux, .. } => (direction, lux),
        LightSource::Point {
            position,
            lumens,
            range,
            ..
        } => {
            let to = position - x;
            let d2 = to.length_squared().max(1e-8);
            let d = float::sqrt(d2);
            (
                to * (1.0 / d),
                point_candela(lumens) / d2 * range_window(d, range),
            )
        }
        LightSource::Spot {
            position,
            direction,
            lumens,
            inner,
            outer,
            range,
            ..
        } => {
            let to = position - x;
            let d2 = to.length_squared().max(1e-8);
            let d = float::sqrt(d2);
            let l = to * (1.0 / d);
            let cone = spot_cone(-l.dot(direction), inner, outer);
            (
                l,
                spot_candela(lumens, outer) * cone / d2 * range_window(d, range),
            )
        }
        LightSource::Projector {
            position,
            direction,
            lux,
            throw,
            half_width,
            half_height,
            range,
            ..
        } => {
            let to = position - x;
            let d2 = to.length_squared().max(1e-8);
            let d = float::sqrt(d2);
            let inside =
                crate::projector::picture_coords(position, direction, half_width, half_height, x)
                    .is_some();
            let e = if inside {
                crate::projector::centre_candela(lux, throw) / d2 * range_window(d, range)
            } else {
                0.0
            };
            (to * (1.0 / d), e)
        }
        LightSource::Area {
            position,
            lumens,
            range,
            ..
        } => {
            let to = position - x;
            let d2 = to.length_squared().max(1e-8);
            let d = float::sqrt(d2);
            (
                to * (1.0 / d),
                point_candela(lumens) / d2 * range_window(d, range),
            )
        }
        #[cfg(feature = "spectral-shading")]
        LightSource::Spectral { .. } => return 0.0,
    };
    henyey_greenstein(g, l.dot(view_dir)) * e * visible
}

/// Single scattering along one ray: the CPU reference of the GPU march.
///
/// The ray leaves `eye` along unit `dir` and stops at the surface `depth`
/// metres away. It is cut at the froxel slice boundaries
/// ([`Froxels::slice_depth`], shifted by `jitter` in `0..1` of a slice so
/// neighbouring pixels sample different depths). In each segment the
/// medium is taken as even (its value at the middle) and integrated
/// exactly:
///
/// ```text
/// in-scatter += T · σs · S · (1 − e^(−σt·Δ)) / σt
/// T          *= e^(−σt·Δ)
/// ```
///
/// `source(x)` is `S` at `x`: the light arriving there per unit `σs`
/// ([`light_source_term`] summed over the lights, plus the ambient).
pub fn march(
    medium: &Medium,
    froxels: &Froxels,
    eye: Vec3,
    dir: Vec3,
    depth: f64,
    jitter: f64,
    source: impl Fn(Vec3) -> f64,
) -> Scatter {
    if !medium.is_active() {
        return Scatter::CLEAR;
    }
    let end = depth.min(froxels.far);
    let mut out = Scatter::CLEAR;
    let mut t0 = 0.0;
    for k in 0..=froxels.slices {
        if t0 >= end {
            break;
        }
        let t1 = if k == froxels.slices {
            end
        } else {
            froxels.slice_depth(f64::from(k) + jitter).min(end)
        };
        let dt = t1 - t0;
        if dt <= 0.0 {
            continue;
        }
        let x = eye + dir * ((t0 + t1) * 0.5);
        let density = medium.density_at(x);
        let sigma_s = medium.scattering * density;
        let sigma_t = (medium.scattering + medium.absorption) * density;
        let through = transmittance(sigma_t, dt);
        let gathered = if sigma_t > 0.0 {
            (1.0 - through) / sigma_t
        } else {
            dt
        };
        if sigma_s > 0.0 {
            out.in_scatter += out.transmittance * sigma_s * source(x) * gathered;
        }
        out.transmittance *= through;
        t0 = t1;
    }
    out
}

/// The ambient light's share of the source term: an even glow of
/// `ambient_lux` lux arriving from all around is a radiance of
/// `ambient_lux / π` from every direction, and since the phase function
/// integrates to 1, the air scatters exactly that radiance onward.
pub fn ambient_source_term(ambient_lux: f64) -> f64 {
    ambient_lux.max(0.0) / PI
}

/// Number of `vec4` uniforms [`Atmosphere::uniforms`] packs for `air.frag` and
/// `air_apply.frag`.
pub const ATMOS_UNIFORM_COUNT: usize = 6;

/// Isothermal scale height of Earth's Rayleigh (molecular) atmosphere, metres.
pub const RAYLEIGH_SCALE_HEIGHT: f64 = 7994.0;

/// Scale height of tropospheric Mie aerosols (haze / dust), metres.
pub const AEROSOL_SCALE_HEIGHT: f64 = 1200.0;

/// Sea-level Rayleigh scattering coefficients `β_R` (`m⁻¹`) for red (680 nm),
/// green (550 nm) and blue (440 nm) in clear air (Bruneton & Neyret 2008).
pub const RAYLEIGH_BETA_SEA_LEVEL: [f64; 3] = [5.8e-6, 13.5e-6, 33.1e-6];

/// Rayleigh molecular phase function, per steradian:
///
/// ```text
/// p_R(θ) = 3 / (16π) · (1 + cos² θ)
/// ```
///
/// Integrates to 1 over the unit sphere and scatters equally forward and
/// backward, half as strongly at right angles.
pub fn rayleigh_phase(cos_theta: f64) -> f64 {
    let c = cos_theta.clamp(-1.0, 1.0);
    3.0 / (16.0 * PI) * (1.0 + c * c)
}

/// Exponential-atmosphere aerial perspective: distant mountains and forests
/// lose contrast and shift toward the sky colour by wavelength-dependent
/// Rayleigh and aerosol extinction `T = exp(−(τ_R + τ_A) · d / H)` and
/// in-scattering toward the sun and sky.
///
/// Combines directly into the froxel participating-media pass (`air.frag` and
/// `air_apply.frag`) so local fog, dust and horizon-scale aerial perspective
/// compose seamlessly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Atmosphere {
    /// Sea-level Rayleigh extinction/scattering coefficients `[R, G, B]` (`m⁻¹`).
    pub rayleigh_beta: [f64; 3],
    /// Sea-level aerosol (Mie) extinction/scattering coefficients `[R, G, B]` (`m⁻¹`).
    pub aerosol_beta: [f64; 3],
    /// Rayleigh atmospheric scale height `H_R`, metres (default [`RAYLEIGH_SCALE_HEIGHT`]).
    pub rayleigh_scale_height: f64,
    /// Aerosol scale height `H_A`, metres (default [`AEROSOL_SCALE_HEIGHT`]).
    pub aerosol_scale_height: f64,
    /// Henyey–Greenstein forward-scattering asymmetry `g` for aerosols (default `0.76`).
    pub aerosol_g: f64,
    /// Unit direction toward the sun.
    pub sun_direction: Vec3,
    /// Linear RGB colour of direct sunlight (unit luminance).
    pub sun_color: [f32; 3],
    /// Direct sunlight illuminance reaching the ground, lux.
    pub sun_lux: f64,
    /// Linear RGB ambient sky tint (blue at noon, warm at sunset).
    pub sky_color: [f32; 3],
    /// Ambient sky luminance scale, cd/m².
    pub sky_nits: f64,
    /// Atmospheric turbidity (1.7 = alpine clear .. 10 = very hazy).
    pub turbidity: f64,
    /// Whether aerial perspective is active (`false` skips the extra work).
    pub enabled: bool,
}

impl Default for Atmosphere {
    fn default() -> Atmosphere {
        Atmosphere {
            rayleigh_beta: RAYLEIGH_BETA_SEA_LEVEL,
            aerosol_beta: [0.0; 3],
            rayleigh_scale_height: RAYLEIGH_SCALE_HEIGHT,
            aerosol_scale_height: AEROSOL_SCALE_HEIGHT,
            aerosol_g: 0.76,
            sun_direction: Vec3::new(0.0, 1.0, 0.0),
            sun_color: [1.0, 1.0, 1.0],
            sun_lux: 100_000.0,
            sky_color: [0.22, 0.48, 0.95],
            sky_nits: 4000.0,
            turbidity: 2.0,
            enabled: false,
        }
    }
}

impl Atmosphere {
    /// Pure clear sea-level Rayleigh atmosphere (no aerosols), using standard
    /// sea-level coefficients [`RAYLEIGH_BETA_SEA_LEVEL`].
    pub fn rayleigh_only(sun_direction: Vec3, sun_color: [f32; 3], sun_lux: f64) -> Atmosphere {
        Atmosphere {
            rayleigh_beta: RAYLEIGH_BETA_SEA_LEVEL,
            aerosol_beta: [0.0; 3],
            sun_direction: sun_direction.normalize().unwrap_or(Vec3::Y),
            sun_color,
            sun_lux: sun_lux.max(0.0),
            turbidity: 1.7,
            enabled: true,
            ..Atmosphere::default()
        }
    }

    /// Builds an [`Atmosphere`] from vertical optical depths `tau_rayleigh`
    /// (e.g. `simbiguity_sky::atmosphere::rayleigh_depth`) and `tau_aerosol`
    /// (`aerosol_depth`) for `[R, G, B]`, converting to sea-level extinction
    /// via `β = τ / H`.
    #[allow(clippy::too_many_arguments)]
    pub fn from_optical_depths(
        tau_rayleigh: [f64; 3],
        tau_aerosol: [f64; 3],
        turbidity: f64,
        sun_direction: Vec3,
        sun_color: [f32; 3],
        sun_lux: f64,
        sky_color: [f32; 3],
        sky_nits: f64,
    ) -> Atmosphere {
        let hr = RAYLEIGH_SCALE_HEIGHT;
        let ha = AEROSOL_SCALE_HEIGHT;
        Atmosphere {
            rayleigh_beta: [
                tau_rayleigh[0].max(0.0) / hr,
                tau_rayleigh[1].max(0.0) / hr,
                tau_rayleigh[2].max(0.0) / hr,
            ],
            aerosol_beta: [
                tau_aerosol[0].max(0.0) / ha,
                tau_aerosol[1].max(0.0) / ha,
                tau_aerosol[2].max(0.0) / ha,
            ],
            rayleigh_scale_height: hr,
            aerosol_scale_height: ha,
            aerosol_g: 0.76,
            sun_direction: sun_direction.normalize().unwrap_or(Vec3::Y),
            sun_color,
            sun_lux: sun_lux.max(0.0),
            sky_color,
            sky_nits: sky_nits.max(0.0),
            turbidity,
            enabled: true,
        }
    }

    /// Whether this atmosphere contributes extinction or in-scatter.
    pub fn is_active(&self) -> bool {
        self.enabled
            && (self.rayleigh_beta.iter().any(|&b| b > 0.0)
                || self.aerosol_beta.iter().any(|&b| b > 0.0))
    }

    /// Closed-form integral of exponential density `exp(−max(y(t), 0) / H)`
    /// along a segment of length `distance` (m) from altitude `y0` to `y1` (m).
    pub fn optical_length(y0: f64, y1: f64, distance: f64, scale_height: f64) -> f64 {
        let d = distance.max(0.0);
        let h = scale_height.max(1.0);
        if d <= 0.0 {
            return 0.0;
        }
        let a0 = y0.max(0.0);
        let a1 = y1.max(0.0);
        let da = (a1 - a0) / h;
        if float::abs(da) < 1e-4 {
            d * float::exp(-0.5 * (a0 + a1) / h)
        } else {
            d * (float::exp(-a0 / h) - float::exp(-a1 / h)) / da
        }
    }

    /// Per-channel atmospheric transmittance `[T_r, T_g, T_b]` over a path of
    /// length `distance` (m) from altitude `y0` to `y1` (m):
    /// `T = exp(−(β_R · L_R + β_A · L_A))`.
    pub fn transmittance(&self, distance: f64, y0: f64, y1: f64) -> [f64; 3] {
        if !self.is_active() || distance <= 0.0 {
            return [1.0; 3];
        }
        let lr = Self::optical_length(y0, y1, distance, self.rayleigh_scale_height);
        let la = Self::optical_length(y0, y1, distance, self.aerosol_scale_height);
        [
            float::exp(-(self.rayleigh_beta[0] * lr + self.aerosol_beta[0] * la)),
            float::exp(-(self.rayleigh_beta[1] * lr + self.aerosol_beta[1] * la)),
            float::exp(-(self.rayleigh_beta[2] * lr + self.aerosol_beta[2] * la)),
        ]
    }

    /// Packs the atmosphere's uniforms for `air.frag` and `air_apply.frag`:
    ///
    /// ```text
    /// [0] u_atmosRayleigh  beta_R.rgb, active (1 / 0)
    /// [1] u_atmosAerosol   beta_A.rgb, aerosol_g
    /// [2] u_atmosScale     H_R, H_A, floating_origin_y, sun_lux
    /// [3] u_atmosSun       sun_dir.xyz, turbidity
    /// [4] u_atmosSunColor  sun_color.rgb, sky_nits
    /// [5] u_atmosSkyColor  sky_color.rgb, 0
    /// ```
    #[inline(never)]
    pub fn uniforms(&self, floating_origin_y: f64) -> [[f32; 4]; ATMOS_UNIFORM_COUNT] {
        if !self.is_active() {
            return [[0.0; 4]; ATMOS_UNIFORM_COUNT];
        }
        [
            [
                self.rayleigh_beta[0] as f32,
                self.rayleigh_beta[1] as f32,
                self.rayleigh_beta[2] as f32,
                1.0,
            ],
            [
                self.aerosol_beta[0] as f32,
                self.aerosol_beta[1] as f32,
                self.aerosol_beta[2] as f32,
                self.aerosol_g as f32,
            ],
            [
                self.rayleigh_scale_height as f32,
                self.aerosol_scale_height as f32,
                floating_origin_y as f32,
                self.sun_lux as f32,
            ],
            [
                self.sun_direction.x as f32,
                self.sun_direction.y as f32,
                self.sun_direction.z as f32,
                self.turbidity as f32,
            ],
            [
                self.sun_color[0],
                self.sun_color[1],
                self.sun_color[2],
                self.sky_nits as f32,
            ],
            [self.sky_color[0], self.sky_color[1], self.sky_color[2], 0.0],
        ]
    }
}

/// Per-channel RGB scattering and transmittance along a ray combining local
/// participating media and atmospheric aerial perspective.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScatterRgb {
    /// In-scattered radiance `[R, G, B]`.
    pub in_scatter: [f64; 3],
    /// Fraction of surface radiance surviving `[T_r, T_g, T_b]`.
    pub transmittance: [f64; 3],
}

impl ScatterRgb {
    /// Clear air: nothing added, everything through.
    pub const CLEAR: ScatterRgb = ScatterRgb {
        in_scatter: [0.0; 3],
        transmittance: [1.0; 3],
    };

    /// Applies the combined extinction and in-scatter to `surface` RGB.
    pub fn apply(&self, surface: [f64; 3]) -> [f64; 3] {
        [
            surface[0] * self.transmittance[0] + self.in_scatter[0],
            surface[1] * self.transmittance[1] + self.in_scatter[1],
            surface[2] * self.transmittance[2] + self.in_scatter[2],
        ]
    }
}

/// Combined froxel march of local [`Medium`] and [`Atmosphere`] along one ray
/// (the CPU reference for the combined `air.frag` pass).
#[allow(clippy::too_many_arguments)]
pub fn march_atmosphere(
    medium: &Medium,
    atmosphere: Option<&Atmosphere>,
    froxels: &Froxels,
    eye: Vec3,
    dir: Vec3,
    depth: f64,
    jitter: f64,
    local_source: impl Fn(Vec3) -> [f64; 3],
) -> ScatterRgb {
    let atmos = atmosphere.filter(|a| a.is_active());
    if !medium.is_active() && atmos.is_none() {
        return ScatterRgb::CLEAR;
    }
    let end = depth.min(froxels.far);
    let mut out = ScatterRgb::CLEAR;
    let mut t0 = 0.0;
    for k in 0..=froxels.slices {
        if t0 >= end {
            break;
        }
        let t1 = if k == froxels.slices {
            end
        } else {
            froxels.slice_depth(f64::from(k) + jitter).min(end)
        };
        let dt = t1 - t0;
        if dt <= 0.0 {
            continue;
        }
        let x = eye + dir * ((t0 + t1) * 0.5);
        let rho_m = if medium.is_active() {
            medium.density_at(x)
        } else {
            0.0
        };
        let sigma_sm = medium.scattering * rho_m;
        let sigma_tm = (medium.scattering + medium.absorption) * rho_m;
        let src_m = if sigma_sm > 0.0 {
            local_source(x)
        } else {
            [0.0; 3]
        };

        let (mut sigma_t, mut in_s) = ([sigma_tm; 3], [0.0; 3]);
        for c in 0..3 {
            in_s[c] = sigma_sm * src_m[c];
        }

        if let Some(a) = atmos {
            let alt = x.y.max(0.0);
            let rho_r = float::exp(-alt / a.rayleigh_scale_height.max(1.0));
            let rho_a = float::exp(-alt / a.aerosol_scale_height.max(1.0));
            let mu = a.sun_direction.dot(dir);
            let p_r = rayleigh_phase(mu);
            let p_a = henyey_greenstein(a.aerosol_g, mu);
            for c in 0..3 {
                let sr = a.rayleigh_beta[c] * rho_r;
                let sa = a.aerosol_beta[c] * rho_a;
                sigma_t[c] += sr + sa;
                let sun_e = a.sun_lux * f64::from(a.sun_color[c]);
                // Matches `air.frag` and `air.wgsl` multi-scatter ambient sky scaling (0.85).
                let sky_l = a.sky_nits * 0.85 * f64::from(a.sky_color[c]);
                in_s[c] += sun_e * (sr * p_r + sa * p_a) + (sr + sa) * sky_l;
            }
        }

        for c in 0..3 {
            let through = transmittance(sigma_t[c], dt);
            let gathered = if sigma_t[c] > 1e-12 {
                (1.0 - through) / sigma_t[c]
            } else {
                dt
            };
            out.in_scatter[c] += out.transmittance[c] * in_s[c] * gathered;
            out.transmittance[c] *= through;
        }
        t0 = t1;
    }
    out
}

pub use crate::froxel_volume::{
    froxel_inject_cell, froxel_integrate_column, froxel_lookup_column, froxel_volume, FroxelCamera,
    FroxelIntegrated, FroxelSample, FroxelVolume,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        float::abs(a - b) <= tol
    }

    /// The Beer–Lambert law with textbook numbers: fog with an extinction
    /// of 0.1 per metre lets e^(−0.1 × 10) = e^(−1) ≈ 0.3679 of the light
    /// through over ten metres. That is why the far end of a foggy hallway
    /// fades to two-thirds hidden.
    #[test]
    fn fog_transmittance_over_ten_metres() {
        let t = transmittance(0.1, 10.0);
        assert!(close(t, 0.3679, 1e-4), "{t}");
        // Twice as far is that fraction twice over.
        assert!(close(transmittance(0.1, 20.0), t * t, 1e-12));
    }

    /// No medium, or no distance, takes nothing away; and negative inputs
    /// (meaningless) are treated as none rather than brightening the light.
    #[test]
    fn nothing_in_the_way_lets_everything_through() {
        assert_eq!(transmittance(0.0, 100.0), 1.0);
        assert_eq!(transmittance(5.0, 0.0), 1.0);
        assert_eq!(transmittance(-1.0, 3.0), 1.0);
    }

    /// Integrates `f(cos θ)` over the unit sphere: `∫ f dω = 2π ∫₋₁¹ f(μ) dμ`
    /// (the azimuth contributes 2π), with Simpson's rule.
    fn over_the_sphere(f: impl Fn(f64) -> f64) -> f64 {
        let n = 20_000;
        let h = 2.0 / n as f64;
        let mut s = f(-1.0) + f(1.0);
        for i in 1..n {
            let w = if i % 2 == 1 { 4.0 } else { 2.0 };
            s += w * f(-1.0 + i as f64 * h);
        }
        2.0 * PI * s * h / 3.0
    }

    /// A phase function is a probability density over directions, so
    /// summed over the whole sphere it must give exactly 1: scattering
    /// only redirects light, it never makes or loses any. Checked for
    /// backward (−0.5), even (0) and strongly forward (0.8) scattering.
    #[test]
    fn henyey_greenstein_integrates_to_one() {
        for g in [-0.5, 0.0, 0.8] {
            let total = over_the_sphere(|mu| henyey_greenstein(g, mu));
            assert!(close(total, 1.0, 1e-3), "g = {g}: {total}");
        }
    }

    /// With g = 0 every direction is equally likely, so the density is
    /// 1 / (area of the unit sphere) = 1/(4π) ≈ 0.0796 per steradian, at
    /// every angle.
    #[test]
    fn isotropic_phase_is_one_over_four_pi() {
        for mu in [-1.0, -0.3, 0.0, 0.5, 1.0] {
            let p = henyey_greenstein(0.0, mu);
            assert!(close(p, 0.0796, 1e-4), "{p}");
        }
    }

    /// Dust (g = 0.7) throws light forward: looking toward the light
    /// (cos θ = 1) is many times brighter than looking away from it. This
    /// is why a sunbeam glows when you look up it toward the window.
    #[test]
    fn forward_scattering_is_brightest_toward_the_light() {
        let ahead = henyey_greenstein(0.7, 1.0);
        let side = henyey_greenstein(0.7, 0.0);
        let behind = henyey_greenstein(0.7, -1.0);
        assert!(
            ahead > 10.0 * side && side > behind,
            "{ahead} {side} {behind}"
        );
    }

    /// Froxel slices are spaced exponentially: slice 0 starts at the near
    /// distance, the last ends at the far one, and each boundary is the
    /// same factor deeper than the one before (so thin up close).
    #[test]
    fn froxel_slices_grow_geometrically() {
        let f = Froxels::new(1280, 720, 32.0);
        assert_eq!((f.columns, f.rows, f.slices), (160, 90, FROXEL_SLICES));
        assert!(close(f.slice_depth(0.0), FROXEL_NEAR, 1e-12));
        assert!(close(f.slice_depth(f64::from(f.slices)), 32.0, 1e-9));
        let r1 = f.slice_depth(2.0) / f.slice_depth(1.0);
        let r2 = f.slice_depth(31.0) / f.slice_depth(30.0);
        assert!(close(r1, r2, 1e-9));
        assert!(
            f.slice_depth(1.0) - f.slice_depth(0.0) < f.slice_depth(41.0) - f.slice_depth(40.0)
        );
        // A view that does not divide into whole tiles still gets covered.
        let odd = Froxels::new(1001, 1, 10.0);
        assert_eq!((odd.columns, odd.rows), (126, 1));
        assert_eq!(odd.count(), 126 * u64::from(FROXEL_SLICES));
    }

    fn sun() -> LightSource {
        LightSource::Sun {
            direction: Vec3::new(0.0, 1.0, 0.0),
            lux: 50_000.0,
            color: [1.0; 3],
        }
    }

    /// With zero density the medium is switched off: the march returns
    /// clear air, and applying it leaves every pixel's light exactly as it
    /// was, to within a millionth. Clear air must cost a frame nothing and
    /// change nothing.
    #[test]
    fn no_medium_leaves_the_frame_unchanged() {
        let m = Medium::dust(0.0);
        let mut zero = Medium::dust(0.2);
        zero.density = 0.0;
        let f = Froxels::new(64, 64, 20.0);
        for medium in [Medium::default(), m, zero] {
            assert!(!medium.is_active());
            let s = march(
                &medium,
                &f,
                Vec3::ZERO,
                Vec3::new(1.0, 0.0, 0.0),
                8.0,
                0.5,
                |_| 1e6,
            );
            for surface in [0.0, 0.18, 1.0, 37.5] {
                assert!(close(s.apply(surface), surface, 1e-6));
            }
        }
    }

    /// The march agrees with the closed form. In even fog lit evenly by a
    /// source S, a ray of length d gathers S · σs/σt · (1 − e^(−σt·d)) and
    /// lets e^(−σt·d) through, however the ray is sliced.
    #[test]
    fn march_matches_the_closed_form_in_even_fog() {
        let m = Medium::fog(0.1);
        let f = Froxels::new(64, 64, 40.0);
        let (s, d) = (3.0, 10.0);
        let sigma_t = m.scattering + m.absorption;
        let got = march(
            &m,
            &f,
            Vec3::ZERO,
            Vec3::new(0.0, 0.0, -1.0),
            d,
            0.37,
            |_| s,
        );
        assert!(close(got.transmittance, transmittance(sigma_t, d), 1e-12));
        let want = s * m.scattering / sigma_t * (1.0 - transmittance(sigma_t, d));
        assert!(
            close(got.in_scatter, want, 1e-9),
            "{} vs {want}",
            got.in_scatter
        );
    }

    /// Air sitting in a shadow receives no light from the light that
    /// casts it, so it scatters none toward you: a ray running wholly
    /// through the shadow of a wall gathers nothing from the sun, while the
    /// same ray in the open glows. That contrast is the edge of a sunbeam.
    #[test]
    fn shadowed_air_scatters_no_light() {
        let m = Medium::dust(0.3);
        let f = Froxels::new(64, 64, 20.0);
        let light = sun();
        let dir = Vec3::new(1.0, 0.0, 0.0);
        // Everything with z < 0 lies under a roof and is in shadow.
        let visible = |x: Vec3| if x.z < 0.0 { 0.0 } else { 1.0 };
        let source = |x: Vec3| light_source_term(&light, x, dir, m.g, visible(x));
        let shaded = march(&m, &f, Vec3::new(0.0, 1.0, -1.0), dir, 6.0, 0.5, source);
        let open = march(&m, &f, Vec3::new(0.0, 1.0, 1.0), dir, 6.0, 0.5, source);
        assert_eq!(shaded.in_scatter, 0.0);
        assert!(open.in_scatter > 0.0);
        // The shadow takes away light, not air: both rays are dimmed the same.
        assert_eq!(shaded.transmittance, open.transmittance);
    }

    /// The light's term follows the inverse-square law for a bulb and is
    /// constant for the sun: twice as far from a bulb, a quarter of the
    /// light reaches the air.
    #[test]
    fn a_bulb_lights_the_air_by_the_inverse_square_law() {
        let bulb = LightSource::Point {
            position: Vec3::ZERO,
            lumens: 800.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        };
        let view = Vec3::new(0.0, 0.0, 1.0);
        let near = light_source_term(&bulb, Vec3::new(1.0, 0.0, 0.0), view, 0.0, 1.0);
        let far = light_source_term(&bulb, Vec3::new(2.0, 0.0, 0.0), view, 0.0, 1.0);
        assert!(close(near / far, 4.0, 1e-9));
        let want = point_candela(800.0) / (4.0 * PI);
        assert!(close(near, want, 1e-9));
        let s1 = light_source_term(&sun(), Vec3::ZERO, view, 0.0, 1.0);
        let s2 = light_source_term(&sun(), Vec3::new(9.0, 9.0, 9.0), view, 0.0, 1.0);
        assert!(close(s1, s2, 1e-12));
    }

    /// A density volume adds to the air only inside its box: a dusty
    /// corner is thicker than the rest of the room, and the GPU gets its
    /// corners and density in the volume slots.
    #[test]
    fn density_volumes_thicken_only_inside() {
        let mut m = Medium::smoke(0.05);
        m.volumes.push(DensityVolume {
            min: Vec3::new(0.0, 0.0, 0.0),
            max: Vec3::new(1.0, 1.0, 1.0),
            density: 4.0,
        });
        assert_eq!(m.density_at(Vec3::new(0.5, 0.5, 0.5)), 5.0);
        assert_eq!(m.density_at(Vec3::new(1.5, 0.5, 0.5)), 1.0);
        assert!(close(
            m.extinction_at(Vec3::new(0.5, 0.5, 0.5)),
            5.0 * (m.scattering + m.absorption),
            1e-12
        ));
        let u = m.uniforms(&Froxels::new(8, 8, 12.0));
        assert_eq!(u[0], [0.05, 0.025, 0.4, 12.0]);
        assert_eq!(u[1], [1.0, FROXEL_SLICES as f32, FROXEL_NEAR as f32, 0.0]);
        assert_eq!(u[2], [0.0, 0.0, 0.0, 4.0]);
        assert_eq!(u[3], [1.0, 1.0, 1.0, 0.0]);
        assert_eq!(u[4], [0.0; 4]);
        // A medium that is clear everywhere except one box is still active.
        m.density = 0.0;
        assert!(m.is_active());
    }

    /// An even sky of E lux is a radiance of E/π from every direction,
    /// which the air passes on unchanged in total: 1000 lux of ambient
    /// light gives a source term of about 318.3.
    #[test]
    fn ambient_light_feeds_the_air_evenly() {
        assert!(close(ambient_source_term(1000.0), 318.309886, 1e-5));
        assert_eq!(ambient_source_term(-5.0), 0.0);
    }

    /// Target acceptance test: green-channel clear-air Rayleigh transmittance
    /// over a 10 km horizontal sea-level path is 0.874 ± 0.01 (`exp(-13.5e-6 * 10000) ≈ 0.8737`).
    #[test]
    fn aerial_transmittance_10km_clear_air() {
        let atmos = Atmosphere::rayleigh_only(Vec3::new(0.0, 0.7, -0.7), [1.0; 3], 100_000.0);
        let t = atmos.transmittance(10_000.0, 0.0, 0.0);
        assert!(
            close(t[1], 0.874, 0.01),
            "expected green 10 km clear-air transmittance 0.874 ± 0.01, got {}",
            t[1]
        );
        // Wavelength-dependent Rayleigh extinction (∝ λ⁻⁴): blue attenuates much faster than red.
        assert!(
            t[0] > t[1] && t[1] > t[2],
            "R={} G={} B={}",
            t[0],
            t[1],
            t[2]
        );
    }

    /// Rayleigh molecular phase function integrates to 1 over the unit sphere
    /// and is symmetric forward/backward with half strength at 90°.
    #[test]
    fn rayleigh_phase_integrates_to_one_and_is_symmetric() {
        let total = over_the_sphere(rayleigh_phase);
        assert!(close(total, 1.0, 1e-3), "total={total}");
        assert!(close(rayleigh_phase(1.0), rayleigh_phase(-1.0), 1e-12));
        assert!(close(rayleigh_phase(1.0), 2.0 * rayleigh_phase(0.0), 1e-12));
    }

    /// Higher altitudes have thinner exponential air, so optical path length
    /// decreases with altitude and remains smooth when `y0 ≈ y1`.
    #[test]
    fn atmosphere_optical_length_decreases_with_altitude() {
        let sea = Atmosphere::optical_length(0.0, 0.0, 4_000.0, RAYLEIGH_SCALE_HEIGHT);
        let peak = Atmosphere::optical_length(3_000.0, 3_000.0, 4_000.0, RAYLEIGH_SCALE_HEIGHT);
        let slant = Atmosphere::optical_length(0.0, 3_000.0, 5_000.0, RAYLEIGH_SCALE_HEIGHT);
        assert!(close(sea, 4_000.0, 1e-6));
        assert!(peak < sea && peak > 0.0);
        assert!(slant > 0.0 && slant < 5_000.0);
        assert_eq!(
            Atmosphere::optical_length(0.0, 100.0, 0.0, RAYLEIGH_SCALE_HEIGHT),
            0.0
        );
    }

    /// Combined `march_atmosphere` matches closed-form transmittance for a
    /// horizontal Rayleigh path, returns clear when inactive, and composes
    /// multiplicatively with local fog.
    #[test]
    fn march_atmosphere_matches_transmittance_and_composes_with_fog() {
        let f = Froxels::new(64, 64, 12_000.0);
        let inactive = Atmosphere::default();
        assert!(!inactive.is_active());
        assert_eq!(inactive.uniforms(0.0), [[0.0; 4]; ATMOS_UNIFORM_COUNT]);
        let clear = march_atmosphere(
            &Medium::default(),
            Some(&inactive),
            &f,
            Vec3::ZERO,
            Vec3::new(0.0, 0.0, -1.0),
            10_000.0,
            0.5,
            |_| [0.0; 3],
        );
        assert_eq!(clear, ScatterRgb::CLEAR);

        let atmos = Atmosphere::from_optical_depths(
            [0.046, 0.108, 0.264],
            [0.01, 0.012, 0.015],
            2.0,
            Vec3::new(0.0, 0.7, -0.7),
            [1.0, 0.98, 0.95],
            90_000.0,
            [0.3, 0.55, 0.95],
            3_000.0,
        );
        assert!(atmos.is_active());
        assert_eq!(atmos.uniforms(0.0)[0][3], 1.0);

        let marched = march_atmosphere(
            &Medium::default(),
            Some(&atmos),
            &f,
            Vec3::ZERO,
            Vec3::new(0.0, 0.0, -1.0),
            4_000.0,
            0.5,
            |_| [0.0; 3],
        );
        let exact = atmos.transmittance(4_000.0, 0.0, 0.0);
        for (got_t, want_t) in marched.transmittance.iter().zip(exact.iter()) {
            assert!(close(*got_t, *want_t, 1e-6));
        }
        for &s in &marched.in_scatter {
            assert!(s > 0.0);
        }
        let foggy = march_atmosphere(
            &Medium::fog(0.001),
            Some(&atmos),
            &f,
            Vec3::ZERO,
            Vec3::new(0.0, 0.0, -1.0),
            1_000.0,
            0.5,
            |_| [1.0; 3],
        );
        assert!(foggy.transmittance[1] < atmos.transmittance(1_000.0, 0.0, 0.0)[1]);
        let applied = foggy.apply([1.0, 1.0, 1.0]);
        assert!(applied.iter().all(|&v| v > 0.0));
    }
}
