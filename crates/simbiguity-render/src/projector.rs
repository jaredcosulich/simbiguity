//! The projected-image light: where in its picture a point of the scene
//! falls, and how much light reaches it.
//!
//! A projector (or the hole in a camera obscura's shutter) is a small
//! source whose light differs by direction. Set up a little frame at the
//! light: its `axis` points into the scene, `right` is horizontal and `up`
//! completes the set. A point `q` in front of the light, at depth
//! `z = q·axis`, lands in the picture at
//!
//! ```text
//! u = ½ + ½ · (q·right) / (z · tan half-width)
//! v = ½ + ½ · (q·up)    / (z · tan half-height)
//! ```
//!
//! — a pinhole camera run backwards. `u` and `v` run 0..1 across the
//! picture, `v = 0` being the first row of the texture. Points outside
//! that square, or behind the light, get no light.
//!
//! Brightness is that of any small source, `E = I · cos θ / d²`, with the
//! intensity `I = E₀ · throw²` chosen so a surface facing the light
//! `throw` metres away receives exactly `E₀` at the picture's centre.
//! `pbr.frag`, `pbr.wgsl`, `pathtrace.wgsl`, and the CPU spectral and
//! reference paths all evaluate the same projection and 13-tap disc blur,
//! multiplying by the picture's texel there.

use simbiguity_math::{clamp_f64, float, Vec3};

use crate::scene::{srgb_u8_to_linear, LightSource, Texture};

/// Decodes one RGBA8 texel at `(x, y)` into linear RGB, decoding sRGB when
/// `texture.srgb` is set.
#[inline(never)]
fn decode_texel(texture: &Texture, x: usize, y: usize) -> [f64; 3] {
    let base = (y * texture.width as usize + x) * 4;
    let Some(&[r, g, b, _]) = texture.pixels.get(base..base + 4) else {
        return [0.0; 3];
    };
    let bytes = [r, g, b];
    let mut out = [0.0; 3];
    for k in 0..3 {
        out[k] = if texture.srgb {
            srgb_u8_to_linear(bytes[k])
        } else {
            f64::from(bytes[k]) / 255.0
        };
    }
    out
}

/// Bilinearly samples linear RGB from an RGBA8 [`Texture`] at `uv` with
/// `CLAMP_TO_EDGE` addressing, decoding sRGB when `texture.srgb` is set.
/// Returns `[0.0; 3]` if the texture's pixel buffer is invalid.
#[inline(never)]
pub fn sample_texture(texture: &Texture, uv: [f64; 2]) -> [f64; 3] {
    if !texture.has_valid_rgba8_pixels() {
        return [0.0; 3];
    }
    let w = texture.width as usize;
    let h = texture.height as usize;
    let fx = clamp_f64(uv[0] * w as f64 - 0.5, 0.0, (w - 1) as f64);
    let fy = clamp_f64(uv[1] * h as f64 - 0.5, 0.0, (h - 1) as f64);
    let x0 = float::floor(fx) as usize;
    let y0 = float::floor(fy) as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = fx - x0 as f64;
    let ty = fy - y0 as f64;
    let xs = [x0, x1];
    let ys = [y0, y1];
    let wx = [1.0 - tx, tx];
    let wy = [1.0 - ty, ty];
    let mut out = [0.0; 3];
    for yi in 0..2 {
        for xi in 0..2 {
            let c = decode_texel(texture, xs[xi], ys[yi]);
            let weight = wx[xi] * wy[yi];
            for k in 0..3 {
                out[k] += c[k] * weight;
            }
        }
    }
    out
}

/// Precomputed 12-tap inner+outer ring offsets for the 13-tap projector blur disc.
const BLUR_RING: [(f32, f32); 12] = [
    (0.5, 0.0),
    (0.25, 0.433_012_7),
    (-0.25, 0.433_012_7),
    (-0.5, 0.0),
    (-0.25, -0.433_012_7),
    (0.25, -0.433_012_7),
    (0.866_025_4, 0.5),
    (0.0, 1.0),
    (-0.866_025_4, 0.5),
    (-0.866_025_4, -0.5),
    (0.0, -1.0),
    (0.866_025_4, -0.5),
];

/// Samples a projector's `texture` at picture coordinates `uv` with the
/// 13-tap disc blur matching `pbr.frag`, `pbr.wgsl`, and `pathtrace.wgsl`.
///
/// `blur` is the blur disc's radius as a fraction of the picture's width;
/// the vertical radius is scaled by `half_width / half_height` so the disc
/// stays round on the lit surface.
#[inline(never)]
pub fn sample_projected(
    texture: &Texture,
    uv: [f64; 2],
    half_width: f64,
    half_height: f64,
    blur: f64,
) -> [f64; 3] {
    if !blur.is_finite() || blur <= 0.0 || half_width <= 0.0 || half_height <= 0.0 {
        return sample_texture(texture, uv);
    }
    let rx = blur;
    let ry = blur * half_width / half_height;
    let mut sum = sample_texture(texture, uv);
    for &(dx, dy) in &BLUR_RING {
        let tap = sample_texture(
            texture,
            [uv[0] + f64::from(dx) * rx, uv[1] + f64::from(dy) * ry],
        );
        for c in 0..3 {
            sum[c] += tap[c];
        }
    }
    [sum[0] / 13.0, sum[1] / 13.0, sum[2] / 13.0]
}

/// Linear RGB colour projected onto `point` by a projector with optional
/// `texture`, or `[0.0; 3]` outside its frustum / behind the light. Missing
/// or invalid textures default to neutral white `[1.0; 3]` inside the frame,
/// matching an unbound GPU projector slot.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn projected_color_with_tex(
    position: Vec3,
    direction: Vec3,
    half_width: f64,
    half_height: f64,
    blur: f64,
    texture: Option<&Texture>,
    point: Vec3,
) -> [f64; 3] {
    let Some(uv) = picture_coords(position, direction, half_width, half_height, point) else {
        return [0.0; 3];
    };
    match texture {
        Some(tex) if tex.has_valid_rgba8_pixels() => {
            sample_projected(tex, uv, half_width, half_height, blur)
        }
        _ => [1.0; 3],
    }
}

/// Linear RGB texel multiplier a `light` throws onto `point`, using `textures`
/// to look up a [`LightSource::Projector`]'s image and applying its blur disc.
/// Returns `[1.0; 3]` for non-projector lights, and `[0.0; 3]` for a projector
/// when `point` falls outside its frustum or behind the light.
#[inline(never)]
pub fn projected_color(light: &LightSource, textures: &[Texture], point: Vec3) -> [f64; 3] {
    match light.without_spectrum() {
        LightSource::Projector {
            position,
            direction,
            half_width,
            half_height,
            image,
            blur,
            ..
        } => projected_color_with_tex(
            position,
            direction,
            half_width,
            half_height,
            blur,
            textures.get(image.0 as usize),
            point,
        ),
        _ => [1.0; 3],
    }
}

/// The light's frame: `(right, up)` for an `axis` pointing into the
/// scene, with `right` horizontal. `None` when the axis is vertical (or
/// zero), where "horizontal" means nothing.
pub fn frame(axis: Vec3) -> Option<(Vec3, Vec3)> {
    let a = axis.normalize()?;
    let right = a.cross(Vec3::Y).normalize()?;
    Some((right, right.cross(a)))
}

/// Where `point` lands in the picture of a projector at `position`
/// looking along `axis` with half-angle tangents `half_width` and
/// `half_height`: `[u, v]` in `0..=1`, or `None` outside the picture or
/// behind the light.
pub fn picture_coords(
    position: Vec3,
    axis: Vec3,
    half_width: f64,
    half_height: f64,
    point: Vec3,
) -> Option<[f64; 2]> {
    let a = axis.normalize()?;
    let (right, up) = frame(a)?;
    let q = point - position;
    let z = q.dot(a);
    if z <= 0.0 || half_width <= 0.0 || half_height <= 0.0 {
        return None;
    }
    let u = 0.5 + 0.5 * q.dot(right) / (z * half_width);
    let v = 0.5 + 0.5 * q.dot(up) / (z * half_height);
    ((0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v)).then_some([u, v])
}

/// The projector's intensity toward its picture's centre, candela: the
/// one that gives `lux` on a facing surface `throw` metres away.
pub fn centre_candela(lux: f64, throw: f64) -> f64 {
    lux * throw * throw
}

/// The illuminance (lux) a projector puts on a surface at `point` with
/// unit `normal`, before the picture's colour: `I · cos θ / d²` inside
/// the picture, zero outside it.
#[allow(clippy::too_many_arguments)]
pub fn illuminance(
    position: Vec3,
    axis: Vec3,
    lux: f64,
    throw: f64,
    half_width: f64,
    half_height: f64,
    point: Vec3,
    normal: Vec3,
) -> f64 {
    if picture_coords(position, axis, half_width, half_height, point).is_none() {
        return 0.0;
    }
    let to_light = position - point;
    let d2 = to_light.length_squared();
    if d2 <= 0.0 {
        return 0.0;
    }
    let cos = normal.dot(to_light * (1.0 / float::sqrt(d2))).max(0.0);
    centre_candela(lux, throw) * cos / d2
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A projector at the origin looking down −Z (into the room) has its
    /// right along +X and its up along +Y, so the picture is the right way
    /// up on the far wall.
    #[test]
    fn the_frame_is_level() {
        let (r, u) = frame(-Vec3::Z).unwrap();
        assert!((r.x - 1.0).abs() < 1e-12 && (u.y - 1.0).abs() < 1e-12);
        assert!(frame(Vec3::Y).is_none());
    }

    /// The point straight ahead lands in the picture's centre; one at the
    /// edge of the frame (3 m away, half-width tan = 0.5, so 1.5 m to the
    /// right) lands on its right edge; one behind the light or outside the
    /// frame gets none of it.
    #[test]
    fn points_map_into_the_picture() {
        let p = Vec3::new(0.0, 1.0, 0.0);
        let at = |q: Vec3| picture_coords(p, -Vec3::Z, 0.5, 0.25, q);
        assert_eq!(at(Vec3::new(0.0, 1.0, -3.0)), Some([0.5, 0.5]));
        let edge = at(Vec3::new(1.5, 1.0, -3.0)).unwrap();
        assert!((edge[0] - 1.0).abs() < 1e-12);
        let top = at(Vec3::new(0.0, 1.75, -3.0)).unwrap();
        assert!((top[1] - 1.0).abs() < 1e-12);
        assert_eq!(at(Vec3::new(0.0, 1.0, 3.0)), None);
        assert_eq!(at(Vec3::new(2.0, 1.0, -3.0)), None);
    }

    /// The brightness is the one the optics gave: exactly `lux` at the
    /// picture's centre on a wall facing the light `throw` metres away,
    /// and a quarter of it on a wall twice as far (inverse square).
    #[test]
    fn the_centre_gets_the_given_lux() {
        let wall = Vec3::Z;
        let e = |z: f64| {
            illuminance(
                Vec3::ZERO,
                -Vec3::Z,
                0.05,
                3.0,
                0.5,
                0.5,
                Vec3::new(0.0, 0.0, -z),
                wall,
            )
        };
        assert!((e(3.0) - 0.05).abs() < 1e-15);
        assert!((e(6.0) - 0.0125).abs() < 1e-15);
        assert_eq!(e(-1.0), 0.0);
    }

    /// The intensity that gives 0.05 lux on a wall 3 m away is 0.05 × 3²
    /// = 0.45 candela, by the inverse-square law E = I / d². Twice the
    /// throw needs four times the intensity for the same lux.
    #[test]
    fn centre_candela_is_lux_times_throw_squared() {
        assert!((centre_candela(0.05, 3.0) - 0.45).abs() < 1e-15);
        assert!((centre_candela(0.05, 6.0) - 4.0 * centre_candela(0.05, 3.0)).abs() < 1e-15);
        assert_eq!(centre_candela(0.0, 3.0), 0.0);
    }

    /// `decode_texel` and `sample_texture` bilinearly interpolate RGBA8 textures
    /// with edge clamping, decode sRGB curves when flagged, and return black on
    /// invalid pixel buffers.
    #[test]
    fn sample_texture_handles_linear_srgb_clamping_and_invalid_buffers() {
        let linear = Texture {
            width: 2,
            height: 2,
            pixels: alloc::vec![
                255, 0, 0, 255, 0, 255, 0, 255, // row 0: red, green
                0, 0, 255, 255, 255, 255, 255, 255, // row 1: blue, white
            ],
            srgb: false,
        };
        assert_eq!(decode_texel(&linear, 0, 0), [1.0, 0.0, 0.0]);
        assert_eq!(decode_texel(&linear, 99, 99), [0.0, 0.0, 0.0]);
        // Texel centres sit at 0.25 and 0.75; clamping keeps out-of-range UVs on edges.
        let top_left = sample_texture(&linear, [-0.5, -0.5]);
        assert!((top_left[0] - 1.0).abs() < 1e-12 && top_left[1].abs() < 1e-12);
        let mid = sample_texture(&linear, [0.5, 0.5]);
        assert!((mid[0] - 0.5).abs() < 1e-12);
        assert!((mid[1] - 0.5).abs() < 1e-12);
        assert!((mid[2] - 0.5).abs() < 1e-12);

        // Mid-grey 128 decodes much darker in sRGB (~0.2159) than linear (~0.502).
        let grey_srgb = Texture {
            width: 1,
            height: 1,
            pixels: alloc::vec![128, 128, 128, 255],
            srgb: true,
        };
        let grey_lin = Texture {
            width: 1,
            height: 1,
            pixels: alloc::vec![128, 128, 128, 255],
            srgb: false,
        };
        let s = sample_texture(&grey_srgb, [0.5, 0.5]);
        let l = sample_texture(&grey_lin, [0.5, 0.5]);
        assert!(s[0] < 0.25 && s[0] > 0.20, "sRGB 128 -> {}", s[0]);
        assert!((l[0] - 128.0 / 255.0).abs() < 1e-12);

        // Invalid/truncated pixel buffer yields black without panicking.
        let broken = Texture {
            width: 2,
            height: 2,
            pixels: alloc::vec![255, 255, 255],
            srgb: false,
        };
        assert_eq!(sample_texture(&broken, [0.5, 0.5]), [0.0; 3]);
    }

    /// `sample_projected` returns the unblurred bilinear sample when `blur <= 0`
    /// or non-finite, and blends neighbouring regions with the 13-tap disc when
    /// `blur > 0`.
    #[test]
    fn sample_projected_blurs_across_disc_and_preserves_sharp_when_zero() {
        // 4×1 horizontal split: left half red, right half blue.
        let tex = Texture {
            width: 4,
            height: 1,
            pixels: alloc::vec![255, 0, 0, 255, 255, 0, 0, 255, 0, 0, 255, 255, 0, 0, 255, 255,],
            srgb: false,
        };
        let sharp = sample_projected(&tex, [0.2, 0.5], 0.5, 0.5, 0.0);
        assert!((sharp[0] - 1.0).abs() < 1e-12 && sharp[2].abs() < 1e-12);
        let nan_blur = sample_projected(&tex, [0.2, 0.5], 0.5, 0.5, f64::NAN);
        assert_eq!(nan_blur, sharp);

        // With blur radius 0.35, sampling at u=0.25 reaches across the seam into blue.
        let blurred = sample_projected(&tex, [0.25, 0.5], 0.5, 0.25, 0.35);
        assert!(blurred[0] < 0.95 && blurred[0] > 0.5, "red={}", blurred[0]);
        assert!(blurred[2] > 0.05 && blurred[2] < 0.5, "blue={}", blurred[2]);
    }

    /// `projected_color` and `projected_color_with_tex` return the sampled slide
    /// colour inside the frustum, black outside or behind, white `[1; 3]` for an
    /// unbound texture slot, and `[1; 3]` for non-projector lights.
    #[test]
    fn projected_color_handles_frustum_missing_texture_and_non_projectors() {
        use crate::scene::TextureId;
        let tex = Texture {
            width: 2,
            height: 1,
            pixels: alloc::vec![255, 0, 0, 255, 0, 0, 255, 255],
            srgb: false,
        };
        let proj = LightSource::Projector {
            position: Vec3::ZERO,
            direction: -Vec3::Z,
            lux: 10.0,
            throw: 2.0,
            half_width: 0.5,
            half_height: 0.5,
            image: TextureId(0),
            blur: 0.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        };
        // Left side of frustum (x < 0) maps to u < 0.5 -> red; right side (x > 0) -> blue.
        let left = projected_color(
            &proj,
            core::slice::from_ref(&tex),
            Vec3::new(-0.8, 0.0, -2.0),
        );
        let right = projected_color(
            &proj,
            core::slice::from_ref(&tex),
            Vec3::new(0.8, 0.0, -2.0),
        );
        assert!(left[0] > 0.95 && left[2] < 0.05, "left={left:?}");
        assert!(right[2] > 0.95 && right[0] < 0.05, "right={right:?}");
        // Outside frustum and behind light yield black.
        assert_eq!(
            projected_color(
                &proj,
                core::slice::from_ref(&tex),
                Vec3::new(3.0, 0.0, -2.0)
            ),
            [0.0; 3]
        );
        assert_eq!(
            projected_color(&proj, core::slice::from_ref(&tex), Vec3::new(0.0, 0.0, 2.0)),
            [0.0; 3]
        );
        // Missing texture falls back to neutral white inside frustum.
        assert_eq!(
            projected_color(&proj, &[], Vec3::new(0.0, 0.0, -2.0)),
            [1.0; 3]
        );
        // Non-projector lights always return neutral [1; 3].
        let sun = LightSource::Sun {
            direction: Vec3::Y,
            lux: 100.0,
            color: [1.0; 3],
        };
        assert_eq!(
            projected_color(&sun, core::slice::from_ref(&tex), Vec3::ZERO),
            [1.0; 3]
        );
    }
}
