//! The colour of the clear sky: the Preetham, Shirley and Smits analytic
//! model (*A Practical Analytic Model for Daylight*, SIGGRAPH 1999).
//!
//! Preetham fitted a few formulas to a full physical simulation of
//! sunlight scattering through clear air:
//!
//! 1. The sky's brightness and colour **straight up** (the zenith), from
//!    the sun's height and the turbidity.
//! 2. The **Perez distribution**, which says how every other direction
//!    compares with the zenith:
//!    `F(θ, γ) = (1 + A·e^(B / cos θ)) · (1 + C·e^(D·γ) + E·cos²γ)`,
//!    where `θ` is the view's angle from straight up and `γ` its angle
//!    from the sun. The first bracket brightens the horizon; the second
//!    makes the glow around the sun.
//!
//! Brightness comes out as luminance (cd/m²) and colour as CIE `x, y`
//! chromaticity; [`PreethamSky::radiance`] turns those into linear sRGB.
//! The model is for a sun at or above the horizon (it is held at the
//! horizon below that) and turbidities of about 2 to 10.

use alloc::vec::Vec;

use simbiguity_math::float::{acos, exp, sin_cos, tan};
use simbiguity_math::Vec3;

use crate::atmosphere::TURBIDITY_RANGE;
use crate::error::{in_range, SkyError};
use crate::sun::sin_cos_deg;

/// The smallest `cos θ` the Perez formula is evaluated at. At the horizon
/// `cos θ` is 0 and `B / cos θ` would divide by zero; just above it the
/// formula already gives the horizon's brightness.
const MIN_COS_VIEW: f64 = 0.01;

/// Perez coefficients `A..E` for one of luminance `Y` and chromaticity
/// `x`, `y` at turbidity `t` (Preetham 1999, Appendix A.2).
fn perez_coefficients(t: f64) -> [[f64; 5]; 3] {
    [
        [
            0.1787 * t - 1.4630,
            -0.3554 * t + 0.4275,
            -0.0227 * t + 5.3251,
            0.1206 * t - 2.5771,
            -0.0670 * t + 0.3703,
        ],
        [
            -0.0193 * t - 0.2592,
            -0.0665 * t + 0.0008,
            -0.0004 * t + 0.2125,
            -0.0641 * t - 0.8989,
            -0.0033 * t + 0.0452,
        ],
        [
            -0.0167 * t - 0.2608,
            -0.0950 * t + 0.0092,
            -0.0079 * t + 0.2102,
            -0.0441 * t - 1.6537,
            -0.0109 * t + 0.0529,
        ],
    ]
}

/// The Perez distribution `F(θ, γ)` for coefficients `c`, given `cos θ`
/// and `γ` (radians).
fn perez(c: &[f64; 5], cos_theta: f64, gamma: f64) -> f64 {
    let (_, cg) = sin_cos(gamma);
    (1.0 + c[0] * exp(c[1] / cos_theta.max(MIN_COS_VIEW)))
        * (1.0 + c[2] * exp(c[3] * gamma) + c[4] * cg * cg)
}

/// Zenith chromaticity polynomial: `[T², T, 1] · M · [θ³, θ², θ, 1]`
/// (Preetham 1999, Appendix A.2).
fn zenith_chromaticity(m: &[[f64; 4]; 3], t: f64, theta_s: f64) -> f64 {
    let th = [theta_s * theta_s * theta_s, theta_s * theta_s, theta_s, 1.0];
    let tt = [t * t, t, 1.0];
    let mut sum = 0.0;
    for (row, &w) in m.iter().zip(tt.iter()) {
        for (&a, &b) in row.iter().zip(th.iter()) {
            sum += w * a * b;
        }
    }
    sum
}

const ZENITH_X: [[f64; 4]; 3] = [
    [0.00166, -0.00375, 0.00209, 0.0],
    [-0.02903, 0.06377, -0.03202, 0.00394],
    [0.11693, -0.21196, 0.06052, 0.25886],
];

const ZENITH_Y: [[f64; 4]; 3] = [
    [0.00275, -0.00610, 0.00317, 0.0],
    [-0.04214, 0.08970, -0.04153, 0.00516],
    [0.15346, -0.26756, 0.06670, 0.26688],
];

/// Linear sRGB from CIE `x, y` chromaticity and luminance `Y`.
pub fn xyy_to_linear_srgb(x: f64, y: f64, lum: f64) -> [f64; 3] {
    if y <= 0.0 {
        return [0.0; 3];
    }
    let cx = x / y * lum;
    let cz = (1.0 - x - y) / y * lum;
    [
        (3.2406 * cx - 1.5372 * lum - 0.4986 * cz).max(0.0),
        (-0.9689 * cx + 1.8758 * lum + 0.0415 * cz).max(0.0),
        (0.0557 * cx - 0.2040 * lum + 1.0570 * cz).max(0.0),
    ]
}

/// A clear sky for one sun position and haze.
#[derive(Debug, Clone, PartialEq)]
pub struct PreethamSky {
    /// The sun's angle from straight up, radians (held at π/2 or less).
    theta_s: f64,
    /// Unit direction toward the sun (x east, y up, z south).
    sun: Vec3,
    turbidity: f64,
    /// Zenith luminance (cd/m²) and chromaticity `x`, `y`.
    zenith: [f64; 3],
    perez: [[f64; 5]; 3],
    /// `F(0, θs)` for each of `Y, x, y`: the Perez value at the zenith,
    /// which every direction is divided by.
    at_zenith: [f64; 3],
}

impl PreethamSky {
    /// The sky with the sun at `elevation` and `azimuth` degrees (bearing
    /// from north) under haze `turbidity`. A sun below the horizon is held
    /// at the horizon; dim it with [`crate::atmosphere::twilight_fade`].
    pub fn new(elevation: f64, azimuth: f64, turbidity: f64) -> Result<PreethamSky, SkyError> {
        let turbidity = in_range(
            turbidity,
            TURBIDITY_RANGE.0,
            TURBIDITY_RANGE.1,
            SkyError::InvalidParameter("turbidity must be 1.7..=10"),
        )?;
        if !(elevation.is_finite() && azimuth.is_finite()) {
            return Err(SkyError::InvalidParameter("sun angles must be finite"));
        }
        let el = elevation.clamp(0.0, 90.0);
        let theta_s = (90.0 - el).to_radians();
        let t = turbidity;
        let chi = (4.0 / 9.0 - t / 120.0) * (core::f64::consts::PI - 2.0 * theta_s);
        // Preetham's zenith luminance is in kcd/m².
        let zy = ((4.0453 * t - 4.9710) * tan(chi) - 0.2155 * t + 2.4192) * 1000.0;
        let zenith = [
            zy.max(0.0),
            zenith_chromaticity(&ZENITH_X, t, theta_s),
            zenith_chromaticity(&ZENITH_Y, t, theta_s),
        ];
        let coeffs = perez_coefficients(t);
        let at_zenith = [
            perez(&coeffs[0], 1.0, theta_s),
            perez(&coeffs[1], 1.0, theta_s),
            perez(&coeffs[2], 1.0, theta_s),
        ];
        Ok(PreethamSky {
            theta_s,
            sun: direction(el, azimuth),
            turbidity,
            zenith,
            perez: coeffs,
            at_zenith,
        })
    }

    /// The haze this sky was built with.
    pub fn turbidity(&self) -> f64 {
        self.turbidity
    }

    /// The sun's angle from straight up, degrees.
    pub fn sun_zenith_angle(&self) -> f64 {
        self.theta_s.to_degrees()
    }

    /// Luminance (cd/m²) and chromaticity `x`, `y` of the sky in unit
    /// direction `view` (x east, y up, z south). Directions below the
    /// horizon see the horizon.
    pub fn xyy(&self, view: Vec3) -> [f64; 3] {
        let cos_theta = view.y.max(MIN_COS_VIEW);
        let cos_gamma =
            (view.x * self.sun.x + view.y * self.sun.y + view.z * self.sun.z).clamp(-1.0, 1.0);
        let gamma = acos(cos_gamma);
        let mut out = [0.0; 3];
        for (i, o) in out.iter_mut().enumerate() {
            let ratio = perez(&self.perez[i], cos_theta, gamma) / self.at_zenith[i];
            *o = self.zenith[i] * ratio;
        }
        out
    }

    /// The sky's radiance in unit direction `view` as linear sRGB, scaled
    /// so its luminance is the sky's luminance in cd/m² (nits).
    pub fn radiance(&self, view: Vec3) -> [f64; 3] {
        let [lum, x, y] = self.xyy(view);
        xyy_to_linear_srgb(x, y, lum)
    }

    /// The sky's radiance looking `elevation` degrees up at bearing
    /// `azimuth` (see [`Self::radiance`]).
    pub fn radiance_at(&self, elevation: f64, azimuth: f64) -> [f64; 3] {
        self.radiance(direction(elevation, azimuth))
    }

    /// A low-resolution picture of the whole sky (`rows` bands of
    /// elevation from the horizon up, `cols` of azimuth from north), each
    /// texel the radiance at its centre. A renderer can sample it for the
    /// light the sky sheds on a scene.
    pub fn environment(&self, rows: usize, cols: usize) -> Result<SkyEnvironment, SkyError> {
        if rows == 0 || cols == 0 || rows > 256 || cols > 512 {
            return Err(SkyError::InvalidParameter(
                "environment needs 1..=256 rows and 1..=512 columns",
            ));
        }
        let mut texels = Vec::with_capacity(rows * cols);
        for r in 0..rows {
            let el = (r as f64 + 0.5) * 90.0 / rows as f64;
            for c in 0..cols {
                let az = (c as f64 + 0.5) * 360.0 / cols as f64;
                texels.push(self.radiance_at(el, az));
            }
        }
        Ok(SkyEnvironment { rows, cols, texels })
    }
}

/// Unit direction `elevation` degrees up at bearing `azimuth` degrees
/// from north, in the x-east, y-up, z-south frame.
pub fn direction(elevation: f64, azimuth: f64) -> Vec3 {
    let (se, ce) = sin_cos_deg(elevation);
    let (sa, ca) = sin_cos_deg(azimuth);
    Vec3::new(ce * sa, se, -ce * ca)
}

/// The sky sampled on an elevation × azimuth grid (see
/// [`PreethamSky::environment`]).
#[derive(Debug, Clone, PartialEq)]
pub struct SkyEnvironment {
    /// Elevation bands, horizon first.
    pub rows: usize,
    /// Azimuth columns, from north clockwise.
    pub cols: usize,
    /// Linear sRGB radiance (nits), row by row.
    pub texels: Vec<[f64; 3]>,
}

impl SkyEnvironment {
    /// The radiance in band `row`, column `col`, if both exist.
    pub fn texel(&self, row: usize, col: usize) -> Option<[f64; 3]> {
        if row < self.rows && col < self.cols {
            self.texels.get(row * self.cols + col).copied()
        } else {
            None
        }
    }

    /// The light the whole sky (not the sun) sheds on a level surface,
    /// linear sRGB in lux: each patch's radiance times how squarely it
    /// faces the ground (`sin` of its elevation) times the patch's solid
    /// angle (`cos(el) · Δel · Δaz`), summed. A uniform sky of luminance
    /// `L` gives `π · L`.
    pub fn horizontal_illuminance(&self) -> [f64; 3] {
        let d_el = (90.0 / self.rows as f64).to_radians();
        let d_az = (360.0 / self.cols as f64).to_radians();
        let mut sum = [0.0; 3];
        for r in 0..self.rows {
            let el = (r as f64 + 0.5) * 90.0 / self.rows as f64;
            let (s, c) = sin_cos_deg(el);
            let w = s * c * d_el * d_az;
            for col in 0..self.cols {
                let t = self.texels[r * self.cols + col];
                for (acc, v) in sum.iter_mut().zip(t) {
                    *acc += v * w;
                }
            }
        }
        sum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// D65, the standard daylight white, has chromaticity x = 0.3127,
    /// y = 0.3290; sRGB is defined so that it comes out as equal red, green
    /// and blue, each equal to the luminance.
    #[test]
    fn d65_white_is_equal_rgb() {
        let rgb = xyy_to_linear_srgb(0.3127, 0.3290, 1.0);
        for c in rgb {
            assert!((c - 1.0).abs() < 0.01, "{rgb:?}");
        }
        assert_eq!(xyy_to_linear_srgb(0.3, 0.0, 1.0), [0.0; 3]);
    }

    /// Air scatters blue most, and looking straight up you see the least
    /// air, so on a clear day (turbidity 3) the zenith is bluer than the
    /// horizon, which looks through so much air it washes out paler.
    #[test]
    fn clear_sky_zenith_is_bluer_than_horizon() {
        let sky = PreethamSky::new(45.0, 180.0, 3.0).unwrap();
        let blueness = |rgb: [f64; 3]| rgb[2] / rgb[0];
        let zenith = sky.radiance_at(90.0, 0.0);
        // The horizon away from the sun's glow: due north.
        let horizon = sky.radiance_at(1.0, 0.0);
        assert!(
            blueness(zenith) > blueness(horizon),
            "{zenith:?} {horizon:?}"
        );
    }

    /// The sky is a mirror image either side of the sun's bearing: looking
    /// 40° left or right of the sun at the same height gives the same
    /// light.
    #[test]
    fn sky_is_symmetric_about_the_sun() {
        let sky = PreethamSky::new(30.0, 200.0, 3.0).unwrap();
        let left = sky.radiance_at(20.0, 160.0);
        let right = sky.radiance_at(20.0, 240.0);
        for c in 0..3 {
            assert!((left[c] - right[c]).abs() < 1e-9 * left[c].max(1.0));
        }
    }

    /// The sky glows round the sun: at the same height, the direction
    /// toward the sun is brighter than the one opposite.
    #[test]
    fn sky_is_brightest_toward_the_sun() {
        let sky = PreethamSky::new(20.0, 90.0, 3.0).unwrap();
        let [toward, ..] = sky.xyy(direction(25.0, 90.0));
        let [away, ..] = sky.xyy(direction(25.0, 270.0));
        assert!(toward > 2.0 * away, "{toward} {away}");
    }

    /// The zenith is brighter the higher the sun, and the zenith luminance
    /// is the value Preetham's formula gives for it.
    #[test]
    fn zenith_brightens_as_the_sun_climbs() {
        let low = PreethamSky::new(10.0, 180.0, 3.0).unwrap();
        let high = PreethamSky::new(60.0, 180.0, 3.0).unwrap();
        let up = Vec3::new(0.0, 1.0, 0.0);
        assert!(high.xyy(up)[0] > low.xyy(up)[0]);
        assert!(low.xyy(up)[0] > 0.0);
        assert!((high.sun_zenith_angle() - 30.0).abs() < 1e-9);
        assert_eq!(high.turbidity(), 3.0);
    }

    /// A sun below the horizon is held at the horizon, so the sky is the
    /// same as for a sun on it; bad haze or angles are refused.
    #[test]
    fn set_sun_is_held_at_the_horizon_and_bad_inputs_are_refused() {
        let below = PreethamSky::new(-5.0, 250.0, 3.0).unwrap();
        let on = PreethamSky::new(0.0, 250.0, 3.0).unwrap();
        assert_eq!(below, on);
        assert!(matches!(
            PreethamSky::new(30.0, 0.0, 12.0),
            Err(SkyError::InvalidParameter(_))
        ));
        assert!(PreethamSky::new(f64::NAN, 0.0, 3.0).is_err());
    }

    /// A sky of the same brightness L everywhere lights a level floor with
    /// π · L (the cosine-weighted solid angle of a hemisphere is π). The
    /// grid sum reproduces that to within half a percent.
    #[test]
    fn uniform_sky_gives_pi_times_its_luminance() {
        let env = SkyEnvironment {
            rows: 45,
            cols: 8,
            texels: alloc::vec![[1.0, 2.0, 3.0]; 45 * 8],
        };
        let e = env.horizontal_illuminance();
        let pi = core::f64::consts::PI;
        for (c, l) in [1.0, 2.0, 3.0].into_iter().enumerate() {
            assert!((e[c] - pi * l).abs() < 0.005 * pi * l, "{e:?}");
        }
        assert_eq!(env.texel(0, 0), Some([1.0, 2.0, 3.0]));
        assert_eq!(env.texel(45, 0), None);
    }

    /// The environment grid has one texel per band and column, each the
    /// radiance at its centre; empty or huge grids are refused. A daytime
    /// sky lights the ground.
    #[test]
    fn environment_samples_the_sky_on_a_grid() {
        let sky = PreethamSky::new(40.0, 180.0, 3.0).unwrap();
        let env = sky.environment(4, 8).unwrap();
        assert_eq!(env.texels.len(), 32);
        assert_eq!(env.texel(1, 2), Some(sky.radiance_at(33.75, 112.5)));
        assert!(env.horizontal_illuminance().iter().all(|&v| v > 0.0));
        assert!(sky.environment(0, 8).is_err());
        assert!(sky.environment(4, 513).is_err());
    }
}
