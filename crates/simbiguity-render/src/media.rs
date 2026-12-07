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
    let (l, e) = match *light {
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
}
