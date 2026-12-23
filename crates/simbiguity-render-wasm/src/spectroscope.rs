//! 60° optical-glass spectroscope scene and Snell's-law minimum-deviation
//! measurement for the materials demo.

use std::vec::Vec;

use simbiguity_math::{float, Mat4, Quat, Vec3};
use simbiguity_render::brdf::dispersed_ior;
use simbiguity_render::camera::Camera;
use simbiguity_render::{Look, Material, Mesh, OrbitCamera, Scene};

use crate::glass_scenes::triangular_prism_mesh;
use crate::surface_weather_scenes::{add_at, add_block, add_unit_cube, cat_raw, cat_raw_tinted};

/// Preset `29`: 60° optical-glass spectroscope looking through a prism at an
/// emissive slit 2 m away, measuring deviation angle against Snell's law.
pub const PRESET_SPECTROSCOPE: u32 = 29;

/// Schott N-SF11 catalog d-line refractive index (`589.3 nm`).
pub const SF11_IOR_D: f64 = 1.78472;
/// Schott N-SF11 two-point Cauchy dispersion slope `B` (`µm²`).
pub const SF11_CAUCHY_B: f64 = 0.01600;
/// Schott N-BK7 catalog d-line refractive index (`589.3 nm`).
pub const BK7_IOR_D: f64 = 1.5168;
/// Schott N-BK7 two-point Cauchy dispersion slope `B` (`µm²`).
pub const BK7_CAUCHY_B: f64 = 0.00422;

const SPECTROSCOPE_PRISM_SIDE: f64 = 0.60;
const SPECTROSCOPE_PRISM_HEIGHT: f64 = 0.50;
const SPECTROSCOPE_DISTANCE_M: f64 = 2.0;

/// Minimum deviation angle in degrees predicted by Snell's law for a 60°
/// equilateral prism of glass `(n_d, b_um2)` at wavelength `nm`:
/// `D_min(λ) = 2 · asin(n(λ) · sin 30°) − 60°`.
pub fn glass_min_deviation_deg(n_d: f64, b_um2: f64, nm: f64) -> f64 {
    let n = dispersed_ior(n_d, b_um2, nm);
    let s = (0.5 * n).clamp(-1.0, 1.0);
    (2.0 * float::asin(s)).to_degrees() - 60.0
}

fn spectroscope_glass_params(glass_id: &str) -> (f64, f64) {
    match glass_id {
        "bk7" => (BK7_IOR_D, BK7_CAUCHY_B),
        _ => (SF11_IOR_D, SF11_CAUCHY_B),
    }
}

fn spectroscope_geometry(glass_id: &str) -> (f64, f64, f64, f64) {
    let (n_d, b_um2) = spectroscope_glass_params(glass_id);
    let h = SPECTROSCOPE_PRISM_SIDE * 0.866_025_403_784_438_6;
    let z_0 = 0.5 * h;
    let x_0 = z_0 * 0.577_350_269_189_625_7;
    let y_mid = 0.5 * SPECTROSCOPE_PRISM_HEIGHT;
    let delta_d = 0.5 * glass_min_deviation_deg(n_d, b_um2, 589.3).to_radians();
    (x_0, y_mid, z_0, delta_d)
}

/// Camera placed on the exit side of [`spectroscope_scene`] mirror-symmetric
/// with the emissive slit across `x = 0`, looking directly through the 60°
/// prism at the sodium d-line minimum-deviation angle.
pub fn spectroscope_camera(glass_id: &str) -> OrbitCamera {
    let (x_0, y_mid, z_0, delta_d) = spectroscope_geometry(glass_id);
    OrbitCamera {
        target: Vec3::new(x_0, y_mid, z_0),
        yaw: core::f64::consts::FRAC_PI_2 - delta_d,
        pitch: 0.0,
        distance: SPECTROSCOPE_DISTANCE_M,
        fov_y: 6f64.to_radians(),
        min_pitch: -0.5,
        max_pitch: 1.2,
        min_distance: 0.5,
        max_distance: 6.0,
        ..OrbitCamera::default()
    }
}

/// 60° optical-glass spectroscope scene: a vertical equilateral prism of
/// `glass_id` (`"sf11"` or `"bk7"`) oriented at minimum deviation for 589.3 nm
/// with an unlit emissive slit 2 m away on the entry side.
#[inline(never)]
pub fn spectroscope_scene(glass_id: &str) -> Scene {
    let mut s = Scene::new();
    s.ev100 = 2.0;
    s.ambient_lux = 0.0;
    s.clear = [0.0, 0.0, 0.0, 1.0];

    let h = SPECTROSCOPE_PRISM_SIDE * 0.866_025_403_784_438_6;
    let (x_0, y_mid, z_0, delta_d) = spectroscope_geometry(glass_id);
    let (sd, cd) = float::sin_cos(delta_d);

    let prism_mesh = s.add_mesh(triangular_prism_mesh(
        SPECTROSCOPE_PRISM_SIDE,
        SPECTROSCOPE_PRISM_HEIGHT,
    ));
    let baffle_mesh = add_unit_cube(&mut s);
    let slit_mesh = s.add_mesh(Mesh::cylinder(0.0035, 0.30, 16));

    let glass_mat = cat_raw(glass_id, 0.0).with_transmission(1.0);
    let prism_xf = Mat4::translation(Vec3::new(0.0, y_mid, h))
        * Mat4::rotation(Quat::from_axis_angle(
            Vec3::X,
            -core::f64::consts::FRAC_PI_2,
        ));
    s.add_node(prism_mesh, prism_xf, glass_mat);

    // Ground/blackened matte baffle seated slightly inside the prism's non-optical
    // base face (z = h) so internal rays cannot undergo total internal reflection
    // off the base glass-air interface and form ghost slits alongside the
    // minimum-deviation image.
    add_block(
        &mut s,
        baffle_mesh,
        Vec3::new(0.0, y_mid, h - 0.004),
        Vec3::new(
            SPECTROSCOPE_PRISM_SIDE + 0.06,
            SPECTROSCOPE_PRISM_HEIGHT + 0.06,
            0.02,
        ),
        cat_raw_tinted("slate", 1.0, [0.0, 0.0, 0.0]),
    );

    let slit_pos = Vec3::new(
        -x_0 - SPECTROSCOPE_DISTANCE_M * cd,
        y_mid,
        z_0 + SPECTROSCOPE_DISTANCE_M * sd,
    );
    add_at(
        &mut s,
        slit_mesh,
        slit_pos,
        Material::unlit([1.0, 1.0, 1.0]),
    );
    Look::realistic().apply_to_scene(&mut s);
    s
}

/// Measures the prism deviation angle in degrees from the luminance-weighted
/// slit centroid column of a linear HDR RGB image (`width × height × 3` `f32`
/// values) rendered from `camera` in [`spectroscope_scene`].
///
/// Returns `f64::NAN` if the image has no visible slit luminance.
pub fn measured_deviation_deg_from_rgb(
    rgb: &[f32],
    width: u32,
    height: u32,
    camera: &impl Camera,
) -> f64 {
    let aspect = f64::from(width.max(1)) / f64::from(height.max(1));
    let Some(inv_vp) = camera.view_projection(aspect).inverse() else {
        return f64::NAN;
    };
    measured_deviation_deg_from_rgb_inv_vp(rgb, width, height, inv_vp)
}

/// Non-generic core for [`measured_deviation_deg_from_rgb`] so WASM bridges do
/// not monomorphise centroid extraction per camera type.
#[inline(never)]
pub(crate) fn measured_deviation_deg_from_rgb_inv_vp(
    rgb: &[f32],
    width: u32,
    height: u32,
    inv_vp: Mat4,
) -> f64 {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || rgb.len() < w * h * 3 {
        return f64::NAN;
    }
    deviation_deg_from_sampler(width, height, inv_vp, &|x, y| {
        let off = ((y as usize) * w + (x as usize)) * 3;
        [
            f64::from(rgb[off]),
            f64::from(rgb[off + 1]),
            f64::from(rgb[off + 2]),
        ]
    })
}

/// Shared column-luminance centroid extractor over any `(x, y) -> [r, g, b]`
/// radiance source.
#[inline(never)]
pub(crate) fn deviation_deg_from_sampler(
    width: u32,
    height: u32,
    inv_vp: Mat4,
    sample: &dyn Fn(u32, u32) -> [f64; 3],
) -> f64 {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 {
        return f64::NAN;
    }
    let y0 = h / 4;
    let y1 = (3 * h / 4).max(y0 + 1).min(h);
    let mut col_luma = Vec::with_capacity(w);
    let mut peak = 0.0f64;
    for x in 0..width {
        let mut sum = 0.0;
        for y in (y0 as u32)..(y1 as u32) {
            let rad = sample(x, y);
            let luma = (0.2126 * rad[0] + 0.7152 * rad[1] + 0.0722 * rad[2]).max(0.0);
            sum += luma;
        }
        if sum > peak {
            peak = sum;
        }
        col_luma.push(sum);
    }
    if !(peak > 1e-12 && peak.is_finite()) {
        return f64::NAN;
    }
    let thresh = peak * 0.01;
    let x_peak = col_luma.iter().position(|&l| l >= peak).unwrap_or(0);
    let mut lo = x_peak;
    while lo > 0 && (col_luma[lo - 1] >= thresh || (lo >= 2 && col_luma[lo - 2] >= thresh)) {
        lo -= 1;
    }
    let mut hi = x_peak;
    while hi + 1 < w && (col_luma[hi + 1] >= thresh || (hi + 2 < w && col_luma[hi + 2] >= thresh)) {
        hi += 1;
    }
    let mut wsum = 0.0;
    let mut xsum = 0.0;
    for (x, &l) in col_luma.iter().enumerate().take(hi + 1).skip(lo) {
        if l >= thresh {
            wsum += l;
            xsum += (x as f64 + 0.5) * l;
        }
    }
    if wsum <= 0.0 {
        return f64::NAN;
    }
    let ndc_x = 2.0 * (xsum / wsum) / w as f64 - 1.0;
    let near = inv_vp.transform_point(Vec3::new(ndc_x, 0.0, -1.0));
    let far = inv_vp.transform_point(Vec3::new(ndc_x, 0.0, 1.0));
    let Some(dir) = (far - near).normalize() else {
        return f64::NAN;
    };
    2.0 * float::atan2(-dir.z, -dir.x).to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::trace::SpectralMode;
    use simbiguity_render::{PhotoRenderer, TraceScene};

    fn render_spectroscope_deviation(glass_id: &str, nm: f64) -> f64 {
        let scene = spectroscope_scene(glass_id);
        let cam = spectroscope_camera(glass_id);
        let mut trace = TraceScene::from_scene(&scene);
        trace.spectral = SpectralMode::Hero;
        trace.fixed_wavelength_nm = Some(nm);
        let (w, h) = (96u32, 64u32);
        let mut photo = PhotoRenderer::new(trace, &cam, w, h);
        while photo.progress() < 64.0 {
            photo.step_tiles(64);
        }
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for y in 0..h {
            for x in 0..w {
                let rad = photo.radiance_at(x, y);
                rgb.push(rad[0] as f32);
                rgb.push(rad[1] as f32);
                rgb.push(rad[2] as f32);
            }
        }
        measured_deviation_deg_from_rgb(&rgb, w, h, &cam)
    }

    /// BK7 60° prism at fixed Fraunhofer F line (486.13 nm) bends the slit to 39.149° ± 0.02°.
    #[test]
    fn prism_deviation_bk7_f_line() {
        let deg = render_spectroscope_deviation("bk7", 486.13);
        let expected = glass_min_deviation_deg(BK7_IOR_D, BK7_CAUCHY_B, 486.13);
        assert!((expected - 39.149).abs() < 0.002, "expected={expected:.4}");
        assert!(
            (deg - 39.149).abs() <= 0.02,
            "BK7 F line measured {deg:.4}°, expected 39.149° ± 0.02°"
        );
    }

    /// BK7 60° prism at fixed Fraunhofer d line (589.3 nm) bends the slit to 38.647° ± 0.02°.
    #[test]
    fn prism_deviation_bk7_d_line() {
        let deg = render_spectroscope_deviation("bk7", 589.3);
        let expected = glass_min_deviation_deg(BK7_IOR_D, BK7_CAUCHY_B, 589.3);
        assert!((expected - 38.647).abs() < 0.002, "expected={expected:.4}");
        assert!(
            (deg - 38.647).abs() <= 0.02,
            "BK7 d line measured {deg:.4}°, expected 38.647° ± 0.02°"
        );
    }

    /// BK7 60° prism at fixed Fraunhofer C line (656.27 nm) bends the slit to 38.440° ± 0.02°.
    #[test]
    fn prism_deviation_bk7_c_line() {
        let deg = render_spectroscope_deviation("bk7", 656.27);
        let expected = glass_min_deviation_deg(BK7_IOR_D, BK7_CAUCHY_B, 656.27);
        assert!((expected - 38.440).abs() < 0.002, "expected={expected:.4}");
        assert!(
            (deg - 38.440).abs() <= 0.02,
            "BK7 C line measured {deg:.4}°, expected 38.440° ± 0.02°"
        );
    }

    /// SF11 60° prism at fixed Fraunhofer F line (486.13 nm) bends the slit to 69.157° ± 0.02°.
    #[test]
    fn prism_deviation_sf11_f_line() {
        let deg = render_spectroscope_deviation("sf11", 486.13);
        let expected = glass_min_deviation_deg(SF11_IOR_D, SF11_CAUCHY_B, 486.13);
        assert!((expected - 69.157).abs() < 0.002, "expected={expected:.4}");
        assert!(
            (deg - 69.157).abs() <= 0.02,
            "SF11 F line measured {deg:.4}°, expected 69.157° ± 0.02°"
        );
    }

    /// SF11 60° prism at fixed Fraunhofer C line (656.27 nm) bends the slit to 65.221° ± 0.02°.
    #[test]
    fn prism_deviation_sf11_c_line() {
        let deg = render_spectroscope_deviation("sf11", 656.27);
        let expected = glass_min_deviation_deg(SF11_IOR_D, SF11_CAUCHY_B, 656.27);
        assert!((expected - 65.221).abs() < 0.002, "expected={expected:.4}");
        assert!(
            (deg - 65.221).abs() <= 0.02,
            "SF11 C line measured {deg:.4}°, expected 65.221° ± 0.02°"
        );
    }

    /// SF11 60° prism angular dispersion spread between F (486.13 nm) and C (656.27 nm) matches 3.937° ± 0.03°.
    #[test]
    fn prism_spread_sf11_f_minus_c() {
        let deg_f = render_spectroscope_deviation("sf11", 486.13);
        let deg_c = render_spectroscope_deviation("sf11", 656.27);
        let spread = deg_f - deg_c;
        assert!(
            (spread - 3.937).abs() <= 0.03,
            "SF11 F-C spread measured {spread:.4}° (F={deg_f:.4}°, C={deg_c:.4}°), expected 3.937° ± 0.03°"
        );
    }

    /// Empty or zero-luminance buffers return NaN instead of dividing by zero.
    #[test]
    fn measured_deviation_returns_nan_for_empty_or_dark_buffers() {
        let cam = spectroscope_camera("sf11");
        assert!(measured_deviation_deg_from_rgb(&[], 0, 0, &cam).is_nan());
        let dark = vec![0.0f32; 16 * 8 * 3];
        assert!(measured_deviation_deg_from_rgb(&dark, 16, 8, &cam).is_nan());
    }
}
