//! Spectral shading in 8 bands, so metamerism shows on screen.
//!
//! The renderer normally works in red, green and blue: a light has an RGB
//! tint, a surface an RGB albedo, and the shader multiplies them channel
//! by channel. That is fine until two paints that match under one lamp
//! should look different under another: RGB has already thrown away the
//! spectral detail that makes them part ([`simbiguity_colour::metamerism`]).
//!
//! A light or a surface can opt in to carrying a spectrum, cut to 8 bands
//! ([`simbiguity_colour::Bands`]). For a spectral surface lit by spectral
//! lights, the light reaching the eye is worked out band by band
//!
//! ```text
//! XYZ = Σ_b  L_b · R_b · w_b          (w_b = the band's colour-matching weights)
//! ```
//!
//! and only then turned into linear sRGB. Surfaces and lights without a
//! spectrum stay plain RGB.
//!
//! **Where the bands are multiplied.** The shader still multiplies a
//! light's RGB tint by an albedo. For each spectral surface,
//! [`Scene::shade_spectral`] computes the *effective albedo* that makes
//! that product come out at the band-by-band answer ([`effective_albedo`])
//! and writes it into the node's material: exact for a surface lit by one
//! spectral light (or several of the same colour), and a
//! brightness-weighted blend when lamps of different colours meet on the
//! same object. Call it after changing a spectral light or moving a
//! spectral object. This keeps the GPU program, its JavaScript executor and
//! the frame encoder unchanged (scenes without spectra pay nothing, not
//! even in code size), costs a few dozen multiplications per spectral
//! object, and stays deterministic.

use simbiguity_colour::{Bands, Spectrum};

use crate::brdf::illuminance;
use crate::projector::projected_color;
use crate::scene::{LightSource, NodeId, Scene, Texture};

/// The lights and surfaces in a scene that carry spectra. Empty by
/// default: every surface is plain RGB.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Spectral {
    /// `(index into Scene::lights, its spectrum in bands)`.
    pub lights: alloc::vec::Vec<(usize, Bands)>,
    /// `(node, its reflectance in bands)`.
    pub surfaces: alloc::vec::Vec<(NodeId, Bands)>,
}

/// Linear sRGB of `xyz`, white-balanced to daylight, with colours the
/// screen cannot show clipped at 0.
///
/// Cutting a spectrum to 8 bands blurs it slightly, so banded daylight
/// comes out about 3 % off neutral. Each channel is divided by banded
/// daylight's own RGB ([`daylight_rgb`]), the way a camera's white
/// balance works, so a white wall in daylight is exactly white on screen.
fn rgb(xyz: simbiguity_colour::Xyz) -> [f64; 3] {
    let raw = xyz.to_linear_srgb();
    let white = daylight_rgb();
    let mut out = [0.0; 3];
    for k in 0..3 {
        out[k] = (raw[k] / white[k]).max(0.0);
    }
    out
}

/// Precomputed linear sRGB of CIE daylight (D65) cut to 8 bands, at luminance 1.
const DAYLIGHT_RGB: [f64; 3] = [
    1.004_881_011_098_201_8,
    1.001_468_609_675_286_7,
    0.971_676_443_375_681_6,
];

/// Pre-multiplied 8 × 3 matrix converting 8-band radiance directly to
/// daylight-white-balanced linear sRGB (`BAND_XYZ × XYZ_TO_LINEAR_SRGB / DAYLIGHT_RGB`).
///
/// Mirrors the shader constants in `site/js/shaders/pbr.frag` and
/// `site/js/shaders/wgsl/pbr.wgsl` so CPU band-by-band shading
/// ([`crate::brdf::bands_to_linear_srgb`]) and per-pixel GPU shading agree.
pub const BAND_TO_LINEAR_SRGB: [[f64; 3]; simbiguity_colour::BANDS] = [
    [
        0.043_955_452_464_096_3,
        -0.038_094_800_650_686_3,
        0.276_105_809_043_754,
    ],
    [
        1.036_225_113_859_019,
        -1.493_192_751_528_037_2,
        19.492_449_557_488_186,
    ],
    [
        -5.619_482_350_747_851,
        6.059_009_443_155_127,
        2.669_898_248_921_496_6,
    ],
    [
        -2.186_944_663_814_963,
        12.618_012_292_404_986,
        -1.385_445_899_351_203_3,
    ],
    [
        10.341_054_049_916_65,
        3.975_157_849_762_546_4,
        -0.721_054_116_027_502_8,
    ],
    [
        16.965_592_888_762_38,
        -0.386_682_347_672_944_7,
        -0.303_692_183_320_645_1,
    ],
    [
        4.939_125_633_368_117,
        -0.484_207_291_087_464_5,
        -0.041_092_613_978_871_8,
    ],
    [
        0.104_114_168_837_822_5,
        -0.011_340_277_228_242_2,
        -0.000_720_414_228_905_4,
    ],
];

/// Linear sRGB of CIE daylight (D65) cut to 8 bands, at luminance 1:
/// close to `[1, 1, 1]`, and the white every spectral colour here is
/// balanced to.
pub fn daylight_rgb() -> [f64; 3] {
    DAYLIGHT_RGB
}

/// The RGB tint of a light with spectrum `light`, scaled so its
/// luminance (Y) is 1: brightness stays with the light's lux or lumens.
/// A light with no visible light gives black.
#[inline(never)]
pub fn light_tint(light: &Bands) -> [f64; 3] {
    rgb(light.xyz().normalised())
}

/// The linear sRGB of a surface with reflectance `surface` lit by
/// `light`, relative to the light's own luminance: the full band-by-band
/// product. A perfect white surface gives [`light_tint`].
#[inline(never)]
pub fn lit_surface_rgb(surface: &Bands, light: &Bands) -> [f64; 3] {
    match surface.surface_xyz(light) {
        Ok(xyz) => rgb(xyz),
        Err(_) => [0.0; 3],
    }
}

/// The albedo that, multiplied channel by channel by each light's
/// [`light_tint`], gives the band-by-band colour of `surface`.
///
/// `lights` pairs each light's bands with how strongly it lights the
/// surface (any consistent unit, such as lux). With one light this is
/// exactly `lit_surface_rgb / light_tint`, so the shader's product is the
/// full answer. With several, each light's answer is weighted by its
/// strength. `None` when no light reaches the surface.
pub fn effective_albedo(surface: &Bands, lights: &[(Bands, f64)]) -> Option<[f32; 3]> {
    let mut num = [0.0; 3];
    let mut den = [0.0; 3];
    for (light, weight) in lights {
        if !(*weight > 0.0 && weight.is_finite()) {
            continue;
        }
        let lit = lit_surface_rgb(surface, light);
        let tint = light_tint(light);
        for k in 0..3 {
            num[k] += weight * lit[k];
            den[k] += weight * tint[k];
        }
    }
    finish_albedo(num, den)
}

/// Normalises accumulated `(num, den)` channel sums into an RGB albedo, or
/// `None` when no positive light reached the surface.
fn finish_albedo(num: [f64; 3], den: [f64; 3]) -> Option<[f32; 3]> {
    if den.iter().all(|d| *d <= 0.0) {
        return None;
    }
    Some([0, 1, 2].map(|k| {
        if den[k] > 0.0 {
            (num[k] / den[k]) as f32
        } else {
            0.0
        }
    }))
}

impl Scene {
    /// Gives light `index` (in [`Scene::lights`]) the spectrum `light`:
    /// stores its 8 bands and sets its RGB tint to match
    /// ([`light_tint`]), so plain-RGB surfaces see the same colour of
    /// light. Does nothing for an index with no light.
    #[inline(never)]
    pub fn set_light_spectrum(&mut self, index: usize, light: &Spectrum) {
        let Some(source) = self.lights.get_mut(index) else {
            return;
        };
        let bands = Bands::from_spectrum(light);
        let tint = light_tint(&bands);
        *source.color_mut() = tint.map(|c| c as f32);
        #[cfg(feature = "spectral-shading")]
        if let LightSource::Spectral { spectrum, .. } = source {
            *spectrum = bands;
        }
        self.spectral.lights.retain(|(i, _)| *i != index);
        self.spectral.lights.push((index, bands));
    }

    /// Gives node `node` the reflectance `reflectance`: from now on it is
    /// shaded band by band under spectral lights. Its RGB colour is set to
    /// how it looks in daylight (D65), for everything that is not
    /// spectral. Does nothing for a node that does not exist.
    pub fn set_surface_reflectance(&mut self, node: NodeId, reflectance: &Spectrum) {
        if node.0 >= self.nodes.len() {
            return;
        }
        let bands = Bands::from_spectrum(reflectance);
        let daylight = Bands::from_spectrum(&Spectrum::d65());
        let colour = lit_surface_rgb(&bands, &daylight);
        self.nodes[node.0].material.color = colour.map(|c| c.min(1.0) as f32);
        #[cfg(feature = "spectral-shading")]
        {
            self.nodes[node.0].material.spectrum = Some(bands);
        }
        self.spectral.surfaces.retain(|(n, _)| *n != node);
        self.spectral.surfaces.push((node, bands));
    }

    /// Returns the 8-band emission spectrum of light `index`, checking an
    /// explicit [`LightSource::Spectral`] first and falling back to
    /// [`Scene::spectral`].
    pub fn light_spectrum(&self, index: usize) -> Option<Bands> {
        if let Some(bands) = self.lights.get(index).and_then(LightSource::spectrum) {
            return Some(bands);
        }
        self.spectral
            .lights
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, b)| *b)
    }

    /// Returns the 8-band reflectance spectrum of `node`, checking
    /// [`crate::Material::spectrum`] first and falling back to
    /// [`Scene::spectral`].
    pub fn surface_spectrum(&self, node: NodeId) -> Option<Bands> {
        if let Some(bands) = self.nodes.get(node.0).and_then(|n| n.material.spectrum()) {
            return Some(bands);
        }
        self.spectral
            .surfaces
            .iter()
            .find(|(n, _)| *n == node)
            .map(|(_, b)| *b)
    }

    /// `true` when this scene has at least one spectral surface and at least
    /// one spectral light (via either [`crate::Material::spectrum`] /
    /// [`LightSource::Spectral`] or [`Scene::spectral`]).
    pub fn has_spectral_shading(&self) -> bool {
        let has_surface = !self.spectral.surfaces.is_empty()
            || self.nodes.iter().any(|n| n.material.spectrum().is_some());
        if !has_surface {
            return false;
        }
        !self.spectral.lights.is_empty() || self.lights.iter().any(|l| l.spectrum().is_some())
    }

    /// The albedo node `node` is drawn with under this scene's spectral
    /// lights ([`effective_albedo`]), each weighted by the illuminance it
    /// puts on the node's centre. `None` if the node has no spectrum or no
    /// spectral light reaches it, and it keeps its RGB colour.
    pub fn spectral_albedo(&self, node: NodeId) -> Option<[f32; 3]> {
        let surface = self.surface_spectrum(node)?;
        let centre = self.world_bounds(node).centre();
        let mut lights = alloc::vec::Vec::new();
        for (index, source) in self.lights.iter().enumerate() {
            let Some(bands) = self.light_spectrum(index) else {
                continue;
            };
            lights.push((bands, strength_at(source, centre, &self.textures)));
        }
        effective_albedo(&surface, &lights)
    }

    /// Shades every spectral surface band by band under the current
    /// spectral lights: each node's material colour becomes its
    /// [`Scene::spectral_albedo`] (a node no spectral light reaches keeps
    /// its colour). Call after changing a spectral light or moving a
    /// spectral object; returns how many nodes were shaded.
    pub fn shade_spectral(&mut self) -> usize {
        if !self.has_spectral_shading() {
            return 0;
        }
        let prepared: alloc::vec::Vec<PreparedLight> = (0..self.lights.len())
            .filter_map(|index| {
                let bands = self.light_spectrum(index)?;
                let xyz = bands.xyz();
                Some(PreparedLight {
                    index,
                    bands,
                    white_y: xyz.y,
                    tint: rgb(xyz.normalised()),
                })
            })
            .collect();
        if prepared.is_empty() {
            return 0;
        }
        let mut shaded = 0;
        let mut seen = alloc::vec![false; self.nodes.len()];
        for &(node, ref surface) in &self.spectral.surfaces {
            if node.0 >= self.nodes.len() || seen[node.0] {
                continue;
            }
            seen[node.0] = true;
            let centre = self.world_bounds(node).centre();
            if let Some(albedo) =
                effective_albedo_prepared(surface, centre, &prepared, &self.lights, &self.textures)
            {
                self.nodes[node.0].material.color = albedo;
                shaded += 1;
            }
        }
        #[cfg(feature = "spectral-shading")]
        for (idx, was_seen) in seen.iter().enumerate() {
            if *was_seen {
                continue;
            }
            let Some(surface) = self.nodes[idx].material.spectrum() else {
                continue;
            };
            let centre = self.world_bounds(NodeId(idx)).centre();
            if let Some(albedo) =
                effective_albedo_prepared(&surface, centre, &prepared, &self.lights, &self.textures)
            {
                self.nodes[idx].material.color = albedo;
                shaded += 1;
            }
        }
        shaded
    }
}

/// Per-light tristimulus terms precomputed once per [`Scene::shade_spectral`]
/// call so each spectral surface avoids recomputing `light_tint` and `white_y`.
struct PreparedLight {
    index: usize,
    bands: Bands,
    white_y: f64,
    tint: [f64; 3],
}

/// Computes a surface's effective albedo using precomputed per-light terms,
/// matching [`effective_albedo`] without allocating per surface.
fn effective_albedo_prepared(
    surface: &Bands,
    centre: simbiguity_math::Vec3,
    prepared: &[PreparedLight],
    lights: &[LightSource],
    textures: &[Texture],
) -> Option<[f32; 3]> {
    let mut num = [0.0; 3];
    let mut den = [0.0; 3];
    for light in prepared {
        let weight = strength_at(&lights[light.index], centre, textures);
        if !(weight > 0.0 && weight.is_finite()) {
            continue;
        }
        let lit = if light.white_y > 0.0 && light.white_y.is_finite() {
            let c = light.bands.product(surface).xyz();
            rgb(simbiguity_colour::Xyz::new(
                c.x / light.white_y,
                c.y / light.white_y,
                c.z / light.white_y,
            ))
        } else {
            [0.0; 3]
        };
        for k in 0..3 {
            num[k] += weight * lit[k];
            den[k] += weight * light.tint[k];
        }
    }
    finish_albedo(num, den)
}

/// How strongly `light` lights a point, facing it head on, lux.
///
/// For a [`LightSource::Projector`], weights the frustum illuminance by the
/// luminance of the projected picture texel at `point` (including its blur
/// radius) so dark regions of the slide do not overpower other spectral lights.
fn strength_at(light: &LightSource, point: simbiguity_math::Vec3, textures: &[Texture]) -> f64 {
    let base = light.without_spectrum();
    let normal = match base {
        LightSource::Sun { direction, .. } => direction,
        _ => match base.position() {
            Some(p) => (p - point).normalize().unwrap_or(simbiguity_math::Vec3::Y),
            None => simbiguity_math::Vec3::Y,
        },
    };
    let e = illuminance(&base, point, normal);
    if e <= 0.0 {
        return 0.0;
    }
    if matches!(base, LightSource::Projector { .. }) {
        let proj = projected_color(&base, textures, point);
        let lum = 0.2126 * proj[0] + 0.7152 * proj[1] + 0.0722 * proj[2];
        e * lum.max(0.0)
    } else {
        e
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::scene::Material;
    use simbiguity_colour::{lamplight_greens, Spectrum};
    use simbiguity_math::{Mat4, Vec3};

    fn bands(s: &Spectrum) -> Bands {
        Bands::from_spectrum(s)
    }

    /// Under daylight a perfect white surface is white on screen, and the
    /// daylight's tint is white too (each channel within 0.01 of 1): the
    /// white balance in [`rgb`] makes daylight the reference white.
    #[test]
    fn daylight_is_white() {
        let d65 = bands(&Spectrum::d65());
        for c in light_tint(&d65) {
            assert!((c - 1.0).abs() < 0.01, "{c}");
        }
        let white = lit_surface_rgb(&Bands([1.0; 8]), &d65);
        for c in white {
            assert!((c - 1.0).abs() < 0.01, "{c}");
        }
    }

    /// The shader multiplies a light's tint by an albedo. With one light,
    /// the effective albedo makes that product equal the band-by-band
    /// colour exactly (to f32 precision): the shader draws the full answer.
    #[test]
    fn one_light_is_exact() {
        let lamp = bands(&Spectrum::blackbody(2200.0).unwrap());
        let surface = bands(
            &simbiguity_colour::pigment_by_id("vermilion")
                .unwrap()
                .reflectance,
        );
        let albedo = effective_albedo(&surface, &[(lamp, 500.0)]).unwrap();
        let tint = light_tint(&lamp);
        let want = lit_surface_rgb(&surface, &lamp);
        for k in 0..3 {
            assert!((albedo[k] as f64 * tint[k] - want[k]).abs() < 1e-6);
        }
        assert_eq!(effective_albedo(&surface, &[(lamp, 0.0)]), None);
    }

    /// Metamerism on screen: the two greens are drawn much closer together
    /// under the 2200 K lamp they were matched under than in daylight,
    /// where they part. Plain RGB would give them one colour under every
    /// light. (Eight bands blur the fine spectral detail metamers differ
    /// in, so the lamp match is close, not exact: about ΔE₀₀ 1.7.)
    #[test]
    fn metamers_split_under_daylight_on_screen() {
        let pair = lamplight_greens().unwrap();
        let (a, b) = (bands(&pair.original), bands(&pair.copy));
        let lamp = bands(&Spectrum::blackbody(2200.0).unwrap());
        let day = bands(&Spectrum::d65());
        let under = |l: Bands| {
            let x = effective_albedo(&a, &[(l, 1.0)]).unwrap();
            let y = effective_albedo(&b, &[(l, 1.0)]).unwrap();
            (0..3).map(|k| (x[k] - y[k]).abs()).fold(0.0f32, f32::max)
        };
        assert!(
            under(lamp) < under(day),
            "lamp {} day {}",
            under(lamp),
            under(day)
        );
        assert!(under(day) > 0.005, "day {}", under(day));
    }

    /// `color_mut` reaches the tint of every kind of light, so a spectrum
    /// can recolour a sun, a bulb or a spot alike: writing through it
    /// changes the light's colour in place.
    #[test]
    fn color_mut_recolours_any_light() {
        let mut lights = [
            LightSource::Point {
                position: Vec3::new(0.0, 2.0, 0.0),
                lumens: 800.0,
                range: f64::INFINITY,
                color: [1.0; 3],
            },
            LightSource::Sun {
                direction: Vec3::new(0.0, -1.0, 0.0),
                lux: 1000.0,
                color: [1.0; 3],
            },
        ];
        for light in &mut lights {
            *light.color_mut() = [1.0, 0.5, 0.2];
            assert_eq!(*light.color_mut(), [1.0, 0.5, 0.2]);
        }
    }

    /// Eight bands are an approximation: banded daylight lands within 5 %
    /// of neutral in every channel, which is why [`rgb`] white-balances
    /// against it rather than trusting it to be exactly white.
    #[test]
    fn banded_daylight_is_nearly_neutral() {
        let computed = Bands::from_spectrum(&Spectrum::d65())
            .xyz()
            .normalised()
            .to_linear_srgb();
        for (c, want) in daylight_rgb().into_iter().zip(computed) {
            assert!((c - want).abs() < 1e-12, "{c} vs {want}");
            assert!((c - 1.0).abs() < 0.05, "{c}");
        }
    }

    /// A scene wires it together: setting a lamp's spectrum tints the
    /// light, setting a node's reflectance gives it a spectral albedo, and
    /// a node without a spectrum has none.
    #[test]
    fn scene_spectral_albedo() {
        let mut scene = Scene::new();
        let mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let node = scene.add_node(mesh, Mat4::IDENTITY, Material::pbr([0.5; 3], 0.8, 0.0));
        let plain = scene.add_node(mesh, Mat4::IDENTITY, Material::pbr([0.5; 3], 0.8, 0.0));
        scene.lights.push(LightSource::Point {
            position: Vec3::new(0.0, 2.0, 0.0),
            lumens: 800.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        });
        let lamp = Spectrum::blackbody(2200.0).unwrap();
        scene.set_light_spectrum(0, &lamp);
        let tint = light_tint(&bands(&lamp));
        if let LightSource::Point { color, .. } = scene.lights[0] {
            assert!(color[0] > color[2], "a warm lamp is redder than blue");
            assert_eq!(color, tint.map(|c| c as f32));
        }
        let green = lamplight_greens().unwrap().original;
        scene.set_surface_reflectance(node, &green);
        let albedo = scene.spectral_albedo(node).unwrap();
        let want = effective_albedo(&bands(&green), &[(bands(&lamp), 1.0)]).unwrap();
        for k in 0..3 {
            assert!((albedo[k] - want[k]).abs() < 1e-6);
        }
        assert_eq!(scene.spectral_albedo(plain), None);
        // Shading writes the band-by-band albedo into the material, and
        // leaves the plain node alone.
        assert_eq!(scene.shade_spectral(), 1);
        assert_eq!(scene.node(node).material.color, albedo);
        assert_eq!(scene.node(plain).material.color, [0.5; 3]);
        // Setting again replaces rather than duplicating.
        scene.set_light_spectrum(0, &lamp);
        scene.set_surface_reflectance(node, &green);
        assert_eq!(scene.spectral.lights.len(), 1);
        assert_eq!(scene.spectral.surfaces.len(), 1);
        // Out-of-range ids are ignored.
        scene.set_light_spectrum(9, &lamp);
        scene.set_surface_reflectance(NodeId(99), &green);
        assert_eq!(scene.spectral.lights.len(), 1);
    }

    /// A spectral `LightSource::Projector` separates metamers under daylight vs
    /// warm blackbody spectra, and weights `strength_at` by projected texel
    /// luminance so dark slide regions and outside-frustum points contribute zero.
    #[test]
    fn spectral_projector_produces_metamerism_and_weights_by_projected_luminance() {
        let pair = lamplight_greens().unwrap();
        let lamp = Spectrum::blackbody(2200.0).unwrap();
        let day = Spectrum::d65();

        let make_scene = |spec: &Spectrum| {
            let mut scene = Scene::new();
            // 2×1 slide: left half white, right half black.
            let slide = scene.add_texture(Texture {
                width: 2,
                height: 1,
                pixels: alloc::vec![255, 255, 255, 255, 0, 0, 0, 255],
                srgb: false,
            });
            let mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(0.2, 0.2, 0.2)));
            // Both metamers sit in the lit (left) half of the projector frustum.
            let lit_a = scene.add_node(
                mesh,
                Mat4::translation(Vec3::new(-0.6, 0.0, -2.0)),
                Material::pbr([0.5; 3], 0.8, 0.0),
            );
            let lit_b = scene.add_node(
                mesh,
                Mat4::translation(Vec3::new(-0.6, 0.25, -2.0)),
                Material::pbr([0.5; 3], 0.8, 0.0),
            );
            // Dark slide half (right side of frustum) and outside frustum.
            let dark_half = scene.add_node(
                mesh,
                Mat4::translation(Vec3::new(0.6, 0.0, -2.0)),
                Material::pbr([0.5; 3], 0.8, 0.0),
            );
            let outside = scene.add_node(
                mesh,
                Mat4::translation(Vec3::new(4.0, 0.0, -2.0)),
                Material::pbr([0.5; 3], 0.8, 0.0),
            );
            scene.lights.push(LightSource::Projector {
                position: Vec3::ZERO,
                direction: -Vec3::Z,
                lux: 200.0,
                throw: 2.0,
                half_width: 0.5,
                half_height: 0.5,
                image: slide,
                blur: 0.0,
                range: f64::INFINITY,
                color: [1.0; 3],
            });
            scene.set_light_spectrum(0, spec);
            scene.set_surface_reflectance(lit_a, &pair.original);
            scene.set_surface_reflectance(lit_b, &pair.copy);
            scene.set_surface_reflectance(dark_half, &pair.original);
            scene.set_surface_reflectance(outside, &pair.original);
            (scene, lit_a, lit_b, dark_half, outside)
        };

        let (mut s_lamp, la, lb, dark_half, outside) = make_scene(&lamp);
        let (mut s_day, da, db, _, _) = make_scene(&day);

        // Dark slide texel and outside-frustum nodes receive zero projector weight.
        assert_eq!(s_lamp.spectral_albedo(dark_half), None);
        assert_eq!(s_lamp.spectral_albedo(outside), None);
        assert_eq!(s_lamp.shade_spectral(), 2);
        assert_eq!(s_day.shade_spectral(), 2);

        let lamp_a = s_lamp.node(la).material.color;
        let lamp_b = s_lamp.node(lb).material.color;
        let day_a = s_day.node(da).material.color;
        let day_b = s_day.node(db).material.color;
        let diff_lamp = (lamp_a[0] - lamp_b[0])
            .abs()
            .max((lamp_a[1] - lamp_b[1]).abs())
            .max((lamp_a[2] - lamp_b[2]).abs());
        let diff_day = (day_a[0] - day_b[0])
            .abs()
            .max((day_a[1] - day_b[1]).abs())
            .max((day_a[2] - day_b[2]).abs());
        assert!(
            diff_lamp < diff_day && diff_day > 0.005,
            "projector metamers must split more in daylight: lamp={diff_lamp} day={diff_day}"
        );

        // Adding a weak D65 sun lights the dark slide half purely with D65 (zero
        // contamination from the 2200 K projector's black texel).
        s_lamp.lights.push(LightSource::Sun {
            direction: Vec3::Y,
            lux: 10.0,
            color: [1.0; 3],
        });
        s_lamp.set_light_spectrum(1, &day);
        let dark_albedo = s_lamp.spectral_albedo(dark_half).unwrap();
        let pure_d65 = effective_albedo(&bands(&pair.original), &[(bands(&day), 1.0)]).unwrap();
        for k in 0..3 {
            assert!((dark_albedo[k] - pure_d65[k]).abs() < 1e-6);
        }
    }

    /// `Scene::shade_spectral` with precomputed per-light tristimulus terms
    /// produces the exact same albedo as `Scene::spectral_albedo` across mixed
    /// spectra, zero-luminance dark lights, and stale light indices.
    #[test]
    fn shade_spectral_matches_spectral_albedo_across_mixed_and_dark_lights() {
        let mut scene = Scene::new();
        let mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(0.2, 0.2, 0.2)));
        let n0 = scene.add_node(
            mesh,
            Mat4::translation(Vec3::new(-0.3, 0.5, -1.0)),
            Material::pbr([0.5; 3], 0.8, 0.0),
        );
        let n1 = scene.add_node(
            mesh,
            Mat4::translation(Vec3::new(0.3, 0.5, -1.0)),
            Material::pbr([0.5; 3], 0.8, 0.0),
        );
        scene.lights.push(LightSource::Sun {
            direction: Vec3::Y,
            lux: 200.0,
            color: [1.0; 3],
        });
        scene.lights.push(LightSource::Point {
            position: Vec3::new(0.0, 1.5, -0.5),
            lumens: 500.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        });
        scene.lights.push(LightSource::Point {
            position: Vec3::new(0.0, 1.0, -0.5),
            lumens: 500.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        });

        let pair = lamplight_greens().unwrap();
        scene.set_surface_reflectance(n0, &pair.original);
        scene.set_surface_reflectance(n1, &pair.copy);
        scene.set_light_spectrum(0, &Spectrum::d65());
        scene.set_light_spectrum(1, &Spectrum::blackbody(2200.0).unwrap());
        scene.set_light_spectrum(2, &Spectrum::constant(0.0));
        // Push a stale out-of-range spectral light entry to exercise skipping.
        scene.spectral.lights.push((99, bands(&Spectrum::d65())));

        let expected_0 = scene.spectral_albedo(n0).unwrap();
        let expected_1 = scene.spectral_albedo(n1).unwrap();
        assert_eq!(scene.shade_spectral(), 2);
        assert_eq!(scene.node(n0).material.color, expected_0);
        assert_eq!(scene.node(n1).material.color, expected_1);
    }

    /// Verifies Scene::light_spectrum, Scene::surface_spectrum, and
    /// Scene::has_spectral_shading read both inline Material/LightSource
    /// spectra and Scene::spectral tables, returning false until both exist.
    #[test]
    fn scene_spectral_accessors_report_surfaces_lights_and_active_flag() {
        let mut scene = Scene::new();
        let mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let node = scene.add_node(mesh, Mat4::IDENTITY, Material::pbr([0.5; 3], 0.8, 0.0));
        scene.lights.push(LightSource::Sun {
            direction: Vec3::Y,
            lux: 500.0,
            color: [1.0; 3],
        });

        assert_eq!(scene.surface_spectrum(node), None);
        assert_eq!(scene.light_spectrum(0), None);
        assert!(!scene.has_spectral_shading());

        let day = Spectrum::d65();
        let vermilion = simbiguity_colour::pigment_by_id("vermilion")
            .unwrap()
            .reflectance;
        scene.set_surface_reflectance(node, &vermilion);
        assert_eq!(scene.surface_spectrum(node), Some(bands(&vermilion)));
        assert!(!scene.has_spectral_shading());

        scene.set_light_spectrum(0, &day);
        assert_eq!(scene.light_spectrum(0), Some(bands(&day)));
        assert!(scene.has_spectral_shading());
    }
}
