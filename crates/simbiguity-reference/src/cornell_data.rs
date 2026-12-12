//! Published Cornell Box physical measurements and reference image regions.
//!
//! Source: Cornell University Program of Computer Graphics, *"Cornell Box Data"*,
//! <https://www.graphics.cornell.edu/online/box/data.html> (verified verbatim
//! against the archived `data.html`, `box.mdla`, and `box.rgbe` snapshot
//! `20240128054929` on the Internet Archive).
//!
//! Geometry coordinates in the published dataset are measured in millimetres
//! from the physical Cornell box (so surfaces are slightly non-orthogonal).
//! Reflectances are measured every 4 nm from 400 nm to 700 nm (76 samples).
//! The ceiling luminaire has constant diffuse reflectance `0.78` and a
//! piecewise-linear radiant exitance spectrum (`400 nm: 0.0`, `500 nm: 8.0`,
//! `600 nm: 15.6`, `700 nm: 18.4`).

use simbiguity_colour::Spectrum;
use simbiguity_math::{float, Vec3};

/// Shortest measured wavelength in the Cornell reflectance tables, nanometres.
pub const CORNELL_START_NM: f64 = 400.0;
/// Spacing between consecutive Cornell reflectance samples, nanometres.
pub const CORNELL_STEP_NM: f64 = 4.0;
/// Number of measured wavelengths (`400..=700 nm` in 4 nm steps).
pub const CORNELL_SAMPLES: usize = 76;

/// Measured diffuse reflectance of the Cornell box white surfaces
/// (`400..=700 nm` in 4 nm steps).
pub const CORNELL_WHITE_4NM: [f64; CORNELL_SAMPLES] = [
    0.343, 0.445, 0.551, 0.624, 0.665, 0.687, 0.708, 0.723, 0.715, 0.710, 0.745, 0.758, 0.739,
    0.767, 0.777, 0.765, 0.751, 0.745, 0.748, 0.729, 0.745, 0.757, 0.753, 0.750, 0.746, 0.747,
    0.735, 0.732, 0.739, 0.734, 0.725, 0.721, 0.733, 0.725, 0.732, 0.743, 0.744, 0.748, 0.728,
    0.716, 0.733, 0.726, 0.713, 0.740, 0.754, 0.764, 0.752, 0.736, 0.734, 0.741, 0.740, 0.732,
    0.745, 0.755, 0.751, 0.744, 0.731, 0.733, 0.744, 0.731, 0.712, 0.708, 0.729, 0.730, 0.727,
    0.707, 0.703, 0.729, 0.750, 0.760, 0.751, 0.739, 0.724, 0.730, 0.740, 0.737,
];

/// Measured diffuse reflectance of the Cornell box green right wall
/// (`400..=700 nm` in 4 nm steps).
pub const CORNELL_GREEN_4NM: [f64; CORNELL_SAMPLES] = [
    0.092, 0.096, 0.098, 0.097, 0.098, 0.095, 0.095, 0.097, 0.095, 0.094, 0.097, 0.098, 0.096,
    0.101, 0.103, 0.104, 0.107, 0.109, 0.112, 0.115, 0.125, 0.140, 0.160, 0.187, 0.229, 0.285,
    0.343, 0.390, 0.435, 0.464, 0.472, 0.476, 0.481, 0.462, 0.447, 0.441, 0.426, 0.406, 0.373,
    0.347, 0.337, 0.314, 0.285, 0.277, 0.266, 0.250, 0.230, 0.207, 0.186, 0.171, 0.160, 0.148,
    0.141, 0.136, 0.130, 0.126, 0.123, 0.121, 0.122, 0.119, 0.114, 0.115, 0.117, 0.117, 0.118,
    0.120, 0.122, 0.128, 0.132, 0.139, 0.144, 0.146, 0.150, 0.152, 0.157, 0.159,
];

/// Measured diffuse reflectance of the Cornell box red left wall
/// (`400..=700 nm` in 4 nm steps).
pub const CORNELL_RED_4NM: [f64; CORNELL_SAMPLES] = [
    0.040, 0.046, 0.048, 0.053, 0.049, 0.050, 0.053, 0.055, 0.057, 0.056, 0.059, 0.057, 0.061,
    0.061, 0.060, 0.062, 0.062, 0.062, 0.061, 0.062, 0.060, 0.059, 0.057, 0.058, 0.058, 0.058,
    0.056, 0.055, 0.056, 0.059, 0.057, 0.055, 0.059, 0.059, 0.058, 0.059, 0.061, 0.061, 0.063,
    0.063, 0.067, 0.068, 0.072, 0.080, 0.090, 0.099, 0.124, 0.154, 0.192, 0.255, 0.287, 0.349,
    0.402, 0.443, 0.487, 0.513, 0.558, 0.584, 0.620, 0.606, 0.609, 0.651, 0.612, 0.610, 0.650,
    0.638, 0.627, 0.620, 0.630, 0.628, 0.642, 0.639, 0.657, 0.639, 0.635, 0.642,
];

/// Published ceiling luminaire diffuse reflectance (constant across 400–700 nm).
pub const CORNELL_LIGHT_REFLECTANCE: f64 = 0.78;

/// Published ceiling luminaire emission control points `(wavelength_nm, exitance)`.
pub const CORNELL_LIGHT_EMISSION_POINTS: [(f64, f64); 4] =
    [(400.0, 0.0), (500.0, 8.0), (600.0, 15.6), (700.0, 18.4)];

/// Published camera parameters from Cornell `data.html` / `box.mdla`,
/// converted from millimetres to metres.
pub const CORNELL_CAMERA_EYE_M: Vec3 = Vec3::new(0.278, 0.273, -0.800);
/// Published camera viewing direction (`(0, 0, 1)`).
pub const CORNELL_CAMERA_DIR: Vec3 = Vec3::new(0.0, 0.0, 1.0);
/// Published camera up vector (`(0, 1, 0)`).
pub const CORNELL_CAMERA_UP: Vec3 = Vec3::new(0.0, 1.0, 0.0);
/// Published camera focal length (`0.035 m`).
pub const CORNELL_CAMERA_FOCAL_M: f64 = 0.035;
/// Published square image sensor width and height (`0.025 m`).
pub const CORNELL_CAMERA_SENSOR_M: f64 = 0.025;

/// Vertical field of view of the published Cornell camera, radians
/// (`2 * atan((0.025 / 2) / 0.035) ≈ 0.68605 rad`, `39.31°`).
pub fn cornell_camera_fov_y() -> f64 {
    2.0 * float::atan((0.5 * CORNELL_CAMERA_SENSOR_M) / CORNELL_CAMERA_FOCAL_M)
}

/// Evaluates one of the 76-sample 4 nm Cornell reflectance tables at `nm` by
/// linear interpolation, clamping to the boundary values outside `400..=700 nm`.
pub fn sample_cornell_4nm(table: &[f64; CORNELL_SAMPLES], nm: f64) -> f64 {
    let t = (nm - CORNELL_START_NM) / CORNELL_STEP_NM;
    if t.is_nan() || t <= 0.0 {
        return table[0];
    }
    let last = CORNELL_SAMPLES - 1;
    if t >= last as f64 {
        return table[last];
    }
    let idx = float::floor(t) as usize;
    let frac = t - idx as f64;
    table[idx] * (1.0 - frac) + table[idx + 1] * frac
}

/// Evaluates the published piecewise-linear Cornell light exitance at `nm`
/// (zero outside `400..=700 nm`, matching the 400–700 nm table domain).
pub fn cornell_light_exitance(nm: f64) -> f64 {
    if !(400.0..=700.0).contains(&nm) {
        return 0.0;
    }
    for win in CORNELL_LIGHT_EMISSION_POINTS.windows(2) {
        let (x0, y0) = win[0];
        let (x1, y1) = win[1];
        if nm >= x0 && nm <= x1 {
            let t = (nm - x0) / (x1 - x0);
            return y0 * (1.0 - t) + y1 * t;
        }
    }
    0.0
}

/// Resamples a 4 nm Cornell surface reflectance table onto simbiguity's
/// standard 81-sample (380–780 nm, 5 nm) [`Spectrum`].
pub fn cornell_reflectance_spectrum(table: &[f64; CORNELL_SAMPLES]) -> Spectrum {
    Spectrum::from_fn(|nm| sample_cornell_4nm(table, nm))
}

/// Published Cornell box white wall/floor/ceiling/block reflectance [`Spectrum`].
pub fn cornell_white_spectrum() -> Spectrum {
    cornell_reflectance_spectrum(&CORNELL_WHITE_4NM)
}

/// Published Cornell box green right wall reflectance [`Spectrum`].
pub fn cornell_green_spectrum() -> Spectrum {
    cornell_reflectance_spectrum(&CORNELL_GREEN_4NM)
}

/// Published Cornell box red left wall reflectance [`Spectrum`].
pub fn cornell_red_spectrum() -> Spectrum {
    cornell_reflectance_spectrum(&CORNELL_RED_4NM)
}

/// Published Cornell box ceiling luminaire emission [`Spectrum`] (radiance
/// `M(λ) / π`, matching Lambertian emission).
pub fn cornell_light_radiance_spectrum() -> Spectrum {
    let inv_pi = core::f64::consts::FRAC_1_PI;
    Spectrum::from_fn(|nm| cornell_light_exitance(nm) * inv_pi)
}

/// Material tag for each surface quad of the measured Cornell box geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CornellSurfaceKind {
    /// White Lambertian paint (floor, ceiling, back wall, both blocks).
    White,
    /// Red Lambertian paint (left wall, `+x`).
    Red,
    /// Green Lambertian paint (right wall, `x = 0`).
    Green,
    /// Ceiling area luminaire (emissive + diffuse reflectance `0.78`).
    Light,
}

/// One measured quadrilateral of the Cornell box (vertices in millimetres as
/// published on `data.html`, ordered counter-clockwise viewed from inside the
/// box).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CornellQuad {
    /// Surface identifier.
    pub name: &'static str,
    /// Material kind.
    pub kind: CornellSurfaceKind,
    /// Four corner vertices in millimetres `[x, y, z]`.
    pub vertices_mm: [[f64; 3]; 4],
}

/// Complete measured Cornell box geometry from `data.html` (all 19 quads:
/// floor, 4 ceiling strips framing the light hole, light panel, back wall,
/// right green wall, left red wall, 5 short-block faces, and 5 tall-block
/// faces).
pub const CORNELL_QUADS: [CornellQuad; 19] = [
    // Floor
    CornellQuad {
        name: "floor",
        kind: CornellSurfaceKind::White,
        vertices_mm: [
            [552.8, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 559.2],
            [549.6, 0.0, 559.2],
        ],
    },
    // Light panel on ceiling
    CornellQuad {
        name: "light",
        kind: CornellSurfaceKind::Light,
        vertices_mm: [
            [343.0, 548.8, 227.0],
            [343.0, 548.8, 332.0],
            [213.0, 548.8, 332.0],
            [213.0, 548.8, 227.0],
        ],
    },
    // Ceiling split cleanly around the light hole [213..343] x [227..332]
    CornellQuad {
        name: "ceiling_front",
        kind: CornellSurfaceKind::White,
        vertices_mm: [
            [556.0, 548.8, 0.0],
            [556.0, 548.8, 227.0],
            [0.0, 548.8, 227.0],
            [0.0, 548.8, 0.0],
        ],
    },
    CornellQuad {
        name: "ceiling_back",
        kind: CornellSurfaceKind::White,
        vertices_mm: [
            [556.0, 548.8, 332.0],
            [556.0, 548.8, 559.2],
            [0.0, 548.8, 559.2],
            [0.0, 548.8, 332.0],
        ],
    },
    CornellQuad {
        name: "ceiling_left",
        kind: CornellSurfaceKind::White,
        vertices_mm: [
            [556.0, 548.8, 227.0],
            [556.0, 548.8, 332.0],
            [343.0, 548.8, 332.0],
            [343.0, 548.8, 227.0],
        ],
    },
    CornellQuad {
        name: "ceiling_right",
        kind: CornellSurfaceKind::White,
        vertices_mm: [
            [213.0, 548.8, 227.0],
            [213.0, 548.8, 332.0],
            [0.0, 548.8, 332.0],
            [0.0, 548.8, 227.0],
        ],
    },
    // Back wall
    CornellQuad {
        name: "back_wall",
        kind: CornellSurfaceKind::White,
        vertices_mm: [
            [549.6, 0.0, 559.2],
            [0.0, 0.0, 559.2],
            [0.0, 548.8, 559.2],
            [556.0, 548.8, 559.2],
        ],
    },
    // Right wall (green, x = 0)
    CornellQuad {
        name: "right_wall_green",
        kind: CornellSurfaceKind::Green,
        vertices_mm: [
            [0.0, 0.0, 559.2],
            [0.0, 0.0, 0.0],
            [0.0, 548.8, 0.0],
            [0.0, 548.8, 559.2],
        ],
    },
    // Left wall (red, x ≈ 553)
    CornellQuad {
        name: "left_wall_red",
        kind: CornellSurfaceKind::Red,
        vertices_mm: [
            [552.8, 0.0, 0.0],
            [549.6, 0.0, 559.2],
            [556.0, 548.8, 559.2],
            [556.0, 548.8, 0.0],
        ],
    },
    // Short block (5 visible quads)
    CornellQuad {
        name: "short_block_top",
        kind: CornellSurfaceKind::White,
        vertices_mm: [
            [130.0, 165.0, 65.0],
            [82.0, 165.0, 225.0],
            [240.0, 165.0, 272.0],
            [290.0, 165.0, 114.0],
        ],
    },
    CornellQuad {
        name: "short_block_left",
        kind: CornellSurfaceKind::White,
        vertices_mm: [
            [290.0, 0.0, 114.0],
            [290.0, 165.0, 114.0],
            [240.0, 165.0, 272.0],
            [240.0, 0.0, 272.0],
        ],
    },
    CornellQuad {
        name: "short_block_front",
        kind: CornellSurfaceKind::White,
        vertices_mm: [
            [130.0, 0.0, 65.0],
            [130.0, 165.0, 65.0],
            [290.0, 165.0, 114.0],
            [290.0, 0.0, 114.0],
        ],
    },
    CornellQuad {
        name: "short_block_right",
        kind: CornellSurfaceKind::White,
        vertices_mm: [
            [82.0, 0.0, 225.0],
            [82.0, 165.0, 225.0],
            [130.0, 165.0, 65.0],
            [130.0, 0.0, 65.0],
        ],
    },
    CornellQuad {
        name: "short_block_back",
        kind: CornellSurfaceKind::White,
        vertices_mm: [
            [240.0, 0.0, 272.0],
            [240.0, 165.0, 272.0],
            [82.0, 165.0, 225.0],
            [82.0, 0.0, 225.0],
        ],
    },
    // Tall block (5 visible quads)
    CornellQuad {
        name: "tall_block_top",
        kind: CornellSurfaceKind::White,
        vertices_mm: [
            [423.0, 330.0, 247.0],
            [265.0, 330.0, 296.0],
            [314.0, 330.0, 456.0],
            [472.0, 330.0, 406.0],
        ],
    },
    CornellQuad {
        name: "tall_block_left",
        kind: CornellSurfaceKind::White,
        vertices_mm: [
            [423.0, 0.0, 247.0],
            [423.0, 330.0, 247.0],
            [472.0, 330.0, 406.0],
            [472.0, 0.0, 406.0],
        ],
    },
    CornellQuad {
        name: "tall_block_back",
        kind: CornellSurfaceKind::White,
        vertices_mm: [
            [472.0, 0.0, 406.0],
            [472.0, 330.0, 406.0],
            [314.0, 330.0, 456.0],
            [314.0, 0.0, 456.0],
        ],
    },
    CornellQuad {
        name: "tall_block_right",
        kind: CornellSurfaceKind::White,
        vertices_mm: [
            [314.0, 0.0, 456.0],
            [314.0, 330.0, 456.0],
            [265.0, 330.0, 296.0],
            [265.0, 0.0, 296.0],
        ],
    },
    CornellQuad {
        name: "tall_block_front",
        kind: CornellSurfaceKind::White,
        vertices_mm: [
            [265.0, 0.0, 296.0],
            [265.0, 330.0, 296.0],
            [423.0, 330.0, 247.0],
            [423.0, 0.0, 247.0],
        ],
    },
];

/// Published region sample from Cornell PCG's synthetic HDR reference
/// `box.rgbe` (`512 × 512`, `https://www.graphics.cornell.edu/online/box/box.rgbe`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CornellReferenceRegion {
    /// Human-readable surface/region name.
    pub name: &'static str,
    /// Inclusive-start, exclusive-end pixel window `(x0, x1, y0, y1)` in the
    /// `512 × 512` `box.rgbe` image.
    pub pixel_rect: (u32, u32, u32, u32),
    /// Mean floating-point linear RGB value inside `pixel_rect` from `box.rgbe`.
    pub rgbe_mean: [f64; 3],
}

/// Resolution of Cornell PCG's published `box.rgbe` reference render.
pub const CORNELL_RGBE_SIZE: u32 = 512;

/// Published region averages extracted verbatim from Cornell PCG's `box.rgbe`
/// (`512 × 512`) for the light panel, primary walls/floor/ceiling, and
/// colour-bleeding zones next to the red and green walls.
pub const CORNELL_RGBE_REGIONS: [CornellReferenceRegion; 12] = [
    CornellReferenceRegion {
        name: "light_center",
        pixel_rect: (236, 276, 68, 76),
        rgbe_mean: [5.45312500, 3.76562500, 1.26562500],
    },
    CornellReferenceRegion {
        name: "left_red_wall",
        pixel_rect: (40, 80, 200, 260),
        rgbe_mean: [0.03313711, 0.00039154, 0.00010005],
    },
    CornellReferenceRegion {
        name: "right_green_wall",
        pixel_rect: (435, 475, 200, 260),
        rgbe_mean: [0.00118348, 0.00913698, 0.00031428],
    },
    CornellReferenceRegion {
        name: "back_wall_center",
        pixel_rect: (220, 290, 145, 185),
        rgbe_mean: [0.07065800, 0.04435551, 0.01402322],
    },
    CornellReferenceRegion {
        name: "ceiling_front",
        pixel_rect: (200, 310, 30, 50),
        rgbe_mean: [0.01941143, 0.01163394, 0.00330303],
    },
    CornellReferenceRegion {
        name: "floor_front",
        pixel_rect: (210, 280, 445, 470),
        rgbe_mean: [0.03127141, 0.01823887, 0.00593691],
    },
    CornellReferenceRegion {
        name: "back_wall_near_red",
        pixel_rect: (130, 160, 155, 195),
        rgbe_mean: [0.04818604, 0.02482747, 0.00800618],
    },
    CornellReferenceRegion {
        name: "back_wall_near_green",
        pixel_rect: (350, 380, 155, 195),
        rgbe_mean: [0.03767904, 0.02741882, 0.00782277],
    },
    CornellReferenceRegion {
        name: "ceiling_near_red",
        pixel_rect: (115, 155, 45, 65),
        rgbe_mean: [0.02647392, 0.01221397, 0.00372581],
    },
    CornellReferenceRegion {
        name: "ceiling_near_green",
        pixel_rect: (355, 395, 45, 65),
        rgbe_mean: [0.01748566, 0.01351089, 0.00336784],
    },
    CornellReferenceRegion {
        name: "floor_near_red",
        pixel_rect: (95, 135, 445, 470),
        rgbe_mean: [0.04101025, 0.02246106, 0.00719470],
    },
    CornellReferenceRegion {
        name: "floor_near_green",
        pixel_rect: (375, 415, 445, 470),
        rgbe_mean: [0.00496723, 0.00644315, 0.00111273],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Published Cornell 4 nm reflectance tables stay strictly within `(0, 1)`,
    /// with red peaking above 0.60 at long wavelengths and green peaking near
    /// 528 nm.
    #[test]
    fn cornell_reflectance_tables_are_physical_and_chromatic() {
        for table in [&CORNELL_WHITE_4NM, &CORNELL_RED_4NM, &CORNELL_GREEN_4NM] {
            assert!(table.iter().all(|&r| r > 0.0 && r < 1.0));
        }
        assert!(sample_cornell_4nm(&CORNELL_WHITE_4NM, 555.0) > 0.70);
        assert!(sample_cornell_4nm(&CORNELL_RED_4NM, 660.0) > 0.60);
        assert!(sample_cornell_4nm(&CORNELL_RED_4NM, 450.0) < 0.07);
        assert!(sample_cornell_4nm(&CORNELL_GREEN_4NM, 528.0) > 0.45);
        assert!(sample_cornell_4nm(&CORNELL_GREEN_4NM, 640.0) < 0.14);
    }

    /// `sample_cornell_4nm` clamps outside `400..=700 nm` (and on NaN), hits
    /// exact 4 nm grid samples, and linearly interpolates midpoints.
    #[test]
    fn sample_cornell_4nm_interpolates_and_clamps() {
        assert_eq!(
            sample_cornell_4nm(&CORNELL_WHITE_4NM, 350.0),
            CORNELL_WHITE_4NM[0]
        );
        assert_eq!(
            sample_cornell_4nm(&CORNELL_WHITE_4NM, f64::NAN),
            CORNELL_WHITE_4NM[0]
        );
        assert_eq!(
            sample_cornell_4nm(&CORNELL_WHITE_4NM, 750.0),
            CORNELL_WHITE_4NM[CORNELL_SAMPLES - 1]
        );
        assert_eq!(
            sample_cornell_4nm(&CORNELL_WHITE_4NM, 404.0),
            CORNELL_WHITE_4NM[1]
        );
        let mid = sample_cornell_4nm(&CORNELL_WHITE_4NM, 402.0);
        let expected = 0.5 * (CORNELL_WHITE_4NM[0] + CORNELL_WHITE_4NM[1]);
        assert!((mid - expected).abs() <= 1e-12);
    }

    /// `cornell_light_exitance` and `cornell_light_radiance_spectrum` match
    /// Cornell's piecewise-linear control points and `M(λ) / π` scaling.
    #[test]
    fn cornell_light_exitance_and_radiance_match_control_points() {
        assert_eq!(cornell_light_exitance(395.0), 0.0);
        assert_eq!(cornell_light_exitance(705.0), 0.0);
        assert_eq!(cornell_light_exitance(f64::NAN), 0.0);
        for &(nm, expected) in &CORNELL_LIGHT_EMISSION_POINTS {
            assert!((cornell_light_exitance(nm) - expected).abs() <= 1e-12);
        }
        assert!((cornell_light_exitance(450.0) - 4.0).abs() <= 1e-12);
        assert!((cornell_light_exitance(550.0) - 11.8).abs() <= 1e-12);

        let spec = cornell_light_radiance_spectrum();
        assert!((spec.at(600.0) - 15.6 * core::f64::consts::FRAC_1_PI).abs() <= 1e-12);
        assert_eq!(spec.at(380.0), 0.0);
        assert_eq!(spec.at(750.0), 0.0);
    }

    /// Resampled surface spectra, camera FOV, measured quads, and `box.rgbe`
    /// region definitions satisfy basic geometric and radiometric invariants.
    #[test]
    fn cornell_geometry_camera_and_rgbe_regions_are_well_formed() {
        let fov_deg = cornell_camera_fov_y().to_degrees();
        assert!((fov_deg - 39.3076).abs() < 0.01);

        let resampled_white = cornell_reflectance_spectrum(&CORNELL_WHITE_4NM);
        assert_eq!(resampled_white, cornell_white_spectrum());
        assert!(
            (cornell_white_spectrum().at(555.0) - sample_cornell_4nm(&CORNELL_WHITE_4NM, 555.0))
                .abs()
                <= 1e-12
        );
        assert!(
            (cornell_red_spectrum().at(640.0) - sample_cornell_4nm(&CORNELL_RED_4NM, 640.0)).abs()
                <= 1e-12
        );
        assert!(
            (cornell_green_spectrum().at(520.0) - sample_cornell_4nm(&CORNELL_GREEN_4NM, 520.0))
                .abs()
                <= 1e-12
        );

        let light_count = CORNELL_QUADS
            .iter()
            .filter(|q| q.kind == CornellSurfaceKind::Light)
            .count();
        let red_count = CORNELL_QUADS
            .iter()
            .filter(|q| q.kind == CornellSurfaceKind::Red)
            .count();
        let green_count = CORNELL_QUADS
            .iter()
            .filter(|q| q.kind == CornellSurfaceKind::Green)
            .count();
        assert_eq!(CORNELL_QUADS.len(), 19);
        assert_eq!((light_count, red_count, green_count), (1, 1, 1));

        assert_eq!(CORNELL_RGBE_REGIONS.len(), 12);
        for reg in &CORNELL_RGBE_REGIONS {
            let (x0, x1, y0, y1) = reg.pixel_rect;
            assert!(x0 < x1 && x1 <= CORNELL_RGBE_SIZE);
            assert!(y0 < y1 && y1 <= CORNELL_RGBE_SIZE);
            assert!(reg.rgbe_mean.iter().all(|&c| c.is_finite() && c > 0.0));
        }
    }
}
