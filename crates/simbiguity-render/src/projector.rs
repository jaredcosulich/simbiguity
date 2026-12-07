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
//! `pbr.frag` does the same per pixel and multiplies by the picture's
//! texel there.

use simbiguity_math::{float, Vec3};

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
}
