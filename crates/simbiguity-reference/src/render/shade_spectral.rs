//! Band-by-band spectral direct-lighting helpers for the native CPU live renderer.

use simbiguity_colour::{Bands, BANDS};
use simbiguity_math::Vec3;
use simbiguity_render::brdf::{bands_to_linear_srgb, brdf_bands_in_frame, normalise_light_bands};
use simbiguity_render::pathtrace::TraceHit;
use simbiguity_render::probes::EPSILON;
use simbiguity_render::scene::{LightSource, Material, Texture};

/// Resolves the unit direction toward `base`, its shadow-ray `max_dist`, and
/// its linear RGB tint at `point`. Returns `None` when the hit coincides with
/// the emitter or for an unwrapped `Spectral` sentinel.
pub(super) fn direct_light_geometry(
    base: &LightSource,
    point: Vec3,
) -> Option<(Vec3, f64, [f32; 3])> {
    match *base {
        LightSource::Sun {
            direction, color, ..
        } => Some((direction.normalize().unwrap_or(Vec3::Y), 1.0e4, color)),
        LightSource::Point {
            position, color, ..
        }
        | LightSource::Spot {
            position, color, ..
        }
        | LightSource::Area {
            position, color, ..
        }
        | LightSource::Projector {
            position, color, ..
        } => {
            let to_l = position - point;
            let dist = to_l.length();
            if dist <= EPSILON {
                return None;
            }
            Some((to_l * (1.0 / dist), (dist - EPSILON).max(0.0), color))
        }
        LightSource::Spectral { .. } => None,
    }
}

/// Accumulates one spectral light's band-by-band contribution into `band_acc`.
#[allow(clippy::too_many_arguments)]
pub(super) fn accumulate_spectral_light(
    band_acc: &mut [f64; BANDS],
    hit: &TraceHit,
    v: Vec3,
    l_dir: Vec3,
    material: &Material,
    surface: &Bands,
    l_bands: &Bands,
    illuminance_lux: f64,
    proj: [f64; 3],
    ess_lut: Option<&Texture>,
) {
    let f_bands = brdf_bands_in_frame(
        hit.normal,
        hit.tangent,
        hit.bitangent,
        v,
        l_dir,
        material,
        surface,
        ess_lut,
    );
    let norm_l = normalise_light_bands(l_bands);
    let proj_lum = (0.2126 * proj[0] + 0.7152 * proj[1] + 0.0722 * proj[2]).max(0.0);
    for ((dst, &fb), &lb) in band_acc.iter_mut().zip(&f_bands.0).zip(&norm_l.0) {
        *dst += fb * lb * illuminance_lux * proj_lum;
    }
}

/// Converts accumulated 8-band radiance into linear sRGB and adds it to `total`.
pub(super) fn finalize_spectral_radiance(total: &mut [f64; 3], band_acc: &[f64; BANDS]) {
    let spec_rgb = bands_to_linear_srgb(&Bands(*band_acc));
    for c in 0..3 {
        total[c] += spec_rgb[c];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::shade::shade_direct_lights;
    use simbiguity_colour::Spectrum;
    use simbiguity_math::Mat4;
    use simbiguity_render::mesh::Mesh;
    use simbiguity_render::scene::Scene;
    use simbiguity_render::TraceScene;

    /// Verifies direct_light_geometry handles sun, point, and degenerate zero-distance lights.
    #[test]
    fn direct_light_geometry_resolves_sun_point_and_skips_coincident() {
        let sun = LightSource::Sun {
            direction: Vec3::new(0.0, 2.0, 0.0),
            lux: 50.0,
            color: [1.0, 0.9, 0.8],
        };
        let (dir, dist, col) = direct_light_geometry(&sun, Vec3::ZERO).unwrap();
        assert!((dir - Vec3::Y).length() < 1e-12);
        assert_eq!(dist, 1.0e4);
        assert_eq!(col, [1.0, 0.9, 0.8]);

        let pt = LightSource::Point {
            position: Vec3::new(0.0, 2.0, 0.0),
            lumens: 100.0,
            range: 10.0,
            color: [0.5, 0.6, 0.7],
        };
        assert!(direct_light_geometry(&pt, Vec3::new(0.0, 2.0, 0.0)).is_none());
        let (pdir, pdist, _) = direct_light_geometry(&pt, Vec3::ZERO).unwrap();
        assert!((pdir - Vec3::Y).length() < 1e-12);
        assert!((pdist - (2.0 - EPSILON)).abs() < 1e-12);
    }

    /// Verifies shade_direct_lights accumulates multiple differently coloured spectral
    /// lights band-by-band in the CPU live renderer, matching exact shade_bands sum.
    #[test]
    fn shade_direct_lights_accumulates_multi_light_spectra_band_by_band() {
        let mut scene = Scene::new();
        let mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let surface = Bands([0.85, 0.03, 0.04, 0.08, 0.20, 0.92, 0.88, 0.75]);
        let mat = Material::pbr([0.5, 0.5, 0.5], 0.85, 0.0).with_bands(surface);
        scene.add_node(mesh, Mat4::translation(Vec3::new(0.0, -5.0, 0.0)), mat);

        let d65_bands = Bands::from_spectrum(&Spectrum::d65());
        let candle_bands = Bands::from_spectrum(&Spectrum::blackbody(2000.0).unwrap());
        let d1 = Vec3::new(0.3, 0.95, 0.1).normalize().unwrap();
        let d2 = Vec3::new(-0.35, 0.92, -0.15).normalize().unwrap();
        scene.lights.push(
            LightSource::Sun {
                direction: d1,
                lux: 80.0,
                color: [1.0; 3],
            }
            .with_bands(d65_bands),
        );
        scene.lights.push(
            LightSource::Sun {
                direction: d2,
                lux: 50.0,
                color: [1.0; 3],
            }
            .with_bands(candle_bands),
        );

        let trace_scene = TraceScene::from_scene(&scene);
        let (t, b) = simbiguity_render::pathtrace::basis(Vec3::Y);
        let hit = TraceHit {
            distance: 1.0,
            point: Vec3::ZERO,
            normal: Vec3::Y,
            geo_normal: Vec3::Y,
            front_face: true,
            tangent: t,
            bitangent: b,
            triangle: 0,
            material: 0,
        };
        let v = Vec3::new(0.0, 0.96, 0.28).normalize().unwrap();
        let shaded = shade_direct_lights(&scene, &trace_scene, &[false, false], &hit, v, &mat);

        let f1 = brdf_bands_in_frame(
            Vec3::Y,
            t,
            b,
            v,
            d1,
            &mat,
            &surface,
            trace_scene.ess_lut.as_ref(),
        );
        let f2 = brdf_bands_in_frame(
            Vec3::Y,
            t,
            b,
            v,
            d2,
            &mat,
            &surface,
            trace_scene.ess_lut.as_ref(),
        );
        let n1 = normalise_light_bands(&d65_bands);
        let n2 = normalise_light_bands(&candle_bands);
        let summed = Bands(core::array::from_fn(|k| {
            f1.0[k] * n1.0[k] * (80.0 * d1.y) + f2.0[k] * n2.0[k] * (50.0 * d2.y)
        }));
        let expected = bands_to_linear_srgb(&summed);

        for k in 0..3 {
            assert!(
                (shaded[k] - expected[k]).abs() < 1e-6,
                "channel {k}: shaded={} expected {}",
                shaded[k],
                expected[k]
            );
        }
    }
}
