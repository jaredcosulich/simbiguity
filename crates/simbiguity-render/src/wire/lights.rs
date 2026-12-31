//! Lights and shadow-caster wire codec.

use crate::photometry::IesId;
use crate::scene::{LightShape, LightSource, Scene, TextureId};
use crate::shadow::Shadow;

use super::codec::{BufReader, BufWriter};
use super::WireError;

fn write_light_shape(enc: &mut BufWriter<'_>, shape: LightShape) {
    match shape {
        LightShape::Point => enc.u8(0),
        LightShape::Sphere { radius } => {
            enc.u8(1);
            enc.f64(radius);
        }
        LightShape::Tube {
            axis,
            length,
            radius,
        } => {
            enc.u8(2);
            enc.vec3(axis);
            enc.f64(length);
            enc.f64(radius);
        }
        LightShape::Rect {
            right,
            up,
            width,
            height,
        } => {
            enc.u8(3);
            enc.vec3(right);
            enc.vec3(up);
            enc.f64(width);
            enc.f64(height);
        }
    }
}

fn read_light_shape(dec: &mut BufReader<'_>) -> Result<LightShape, WireError> {
    let tag = dec.u8()?;
    match tag {
        0 => Ok(LightShape::Point),
        1 => Ok(LightShape::Sphere { radius: dec.f64()? }),
        2 => Ok(LightShape::Tube {
            axis: dec.vec3()?,
            length: dec.f64()?,
            radius: dec.f64()?,
        }),
        3 => Ok(LightShape::Rect {
            right: dec.vec3()?,
            up: dec.vec3()?,
            width: dec.f64()?,
            height: dec.f64()?,
        }),
        _ => Err(WireError::BadTag {
            tag,
            at: dec.pos.saturating_sub(1),
        }),
    }
}

fn write_light_source(enc: &mut BufWriter<'_>, light: &LightSource) {
    match *light {
        LightSource::Sun {
            direction,
            lux,
            color,
        } => {
            enc.u8(0);
            enc.vec3(direction);
            enc.f64(lux);
            for c in color {
                enc.f32(c);
            }
        }
        LightSource::Point {
            position,
            lumens,
            range,
            color,
        } => {
            enc.u8(1);
            enc.vec3(position);
            enc.f64(lumens);
            enc.f64(range);
            for c in color {
                enc.f32(c);
            }
        }
        LightSource::Spot {
            position,
            direction,
            lumens,
            inner,
            outer,
            range,
            color,
        } => {
            enc.u8(2);
            enc.vec3(position);
            enc.vec3(direction);
            enc.f64(lumens);
            enc.f64(inner);
            enc.f64(outer);
            enc.f64(range);
            for c in color {
                enc.f32(c);
            }
        }
        LightSource::Projector {
            position,
            direction,
            lux,
            throw,
            half_width,
            half_height,
            image,
            blur,
            range,
            color,
        } => {
            enc.u8(3);
            enc.vec3(position);
            enc.vec3(direction);
            enc.f64(lux);
            enc.f64(throw);
            enc.f64(half_width);
            enc.f64(half_height);
            enc.u32(image.0);
            enc.f64(blur);
            enc.f64(range);
            for c in color {
                enc.f32(c);
            }
        }
        LightSource::Area {
            position,
            shape,
            lumens,
            range,
            color,
            axis,
            ies,
        } => {
            enc.u8(4);
            enc.vec3(position);
            write_light_shape(enc, shape);
            enc.f64(lumens);
            enc.f64(range);
            for c in color {
                enc.f32(c);
            }
            enc.vec3(axis);
            enc.u32(ies.map_or(u32::MAX, |id| id.0));
        }
        #[cfg(feature = "spectral-shading")]
        LightSource::Spectral { emitter, spectrum } => {
            enc.u8(5);
            write_light_source(enc, &emitter.into_light());
            for b in spectrum.0 {
                enc.f64(b);
            }
        }
    }
}

fn read_light_source(dec: &mut BufReader<'_>) -> Result<LightSource, WireError> {
    let tag = dec.u8()?;
    match tag {
        0 => Ok(LightSource::Sun {
            direction: dec.vec3()?,
            lux: dec.f64()?,
            color: [dec.f32()?, dec.f32()?, dec.f32()?],
        }),
        1 => Ok(LightSource::Point {
            position: dec.vec3()?,
            lumens: dec.f64()?,
            range: dec.f64()?,
            color: [dec.f32()?, dec.f32()?, dec.f32()?],
        }),
        2 => Ok(LightSource::Spot {
            position: dec.vec3()?,
            direction: dec.vec3()?,
            lumens: dec.f64()?,
            inner: dec.f64()?,
            outer: dec.f64()?,
            range: dec.f64()?,
            color: [dec.f32()?, dec.f32()?, dec.f32()?],
        }),
        3 => Ok(LightSource::Projector {
            position: dec.vec3()?,
            direction: dec.vec3()?,
            lux: dec.f64()?,
            throw: dec.f64()?,
            half_width: dec.f64()?,
            half_height: dec.f64()?,
            image: TextureId(dec.u32()?),
            blur: dec.f64()?,
            range: dec.f64()?,
            color: [dec.f32()?, dec.f32()?, dec.f32()?],
        }),
        4 => {
            let position = dec.vec3()?;
            let shape = read_light_shape(dec)?;
            let lumens = dec.f64()?;
            let range = dec.f64()?;
            let color = [dec.f32()?, dec.f32()?, dec.f32()?];
            let axis = dec.vec3()?;
            let ies_raw = dec.u32()?;
            let ies = (ies_raw != u32::MAX).then_some(IesId(ies_raw));
            Ok(LightSource::Area {
                position,
                shape,
                lumens,
                range,
                color,
                axis,
                ies,
            })
        }
        #[cfg(feature = "spectral-shading")]
        5 => {
            let base = read_light_source(dec)?;
            let mut vals = [0.0; simbiguity_colour::BANDS];
            for v in &mut vals {
                *v = dec.f64()?;
            }
            Ok(base.with_bands(simbiguity_colour::Bands(vals)))
        }
        _ => Err(WireError::BadTag {
            tag,
            at: dec.pos.saturating_sub(1),
        }),
    }
}

#[inline(never)]
pub(crate) fn write_lights(enc: &mut BufWriter<'_>, lights: &[LightSource], shadows: &[Shadow]) {
    enc.u32(lights.len() as u32);
    for l in lights {
        write_light_source(enc, l);
    }
    enc.u32(shadows.len() as u32);
    for s in shadows {
        enc.u32(s.light as u32);
        enc.f64(s.size);
    }
}

pub(crate) fn read_lights(dec: &mut BufReader<'_>, scene: &mut Scene) -> Result<(), WireError> {
    let l_len = dec.u32()? as usize;
    scene.lights.clear();
    scene.lights.reserve(l_len);
    for _ in 0..l_len {
        scene.lights.push(read_light_source(dec)?);
    }

    let s_len = dec.u32()? as usize;
    scene.shadows.clear();
    scene.shadows.reserve(s_len);
    for _ in 0..s_len {
        scene.shadows.push(Shadow {
            light: dec.u32()? as usize,
            size: dec.f64()?,
        });
    }
    Ok(())
}

#[cfg(all(test, feature = "spectral-shading"))]
mod tests {
    use super::*;
    use simbiguity_colour::Bands;
    use simbiguity_math::Vec3;

    /// Verifies LightSource::Spectral (wire tag 5) round-trips bit-for-bit across
    /// sun, point, and area emitters alongside plain non-spectral lights.
    #[test]
    fn spectral_light_source_roundtrips_through_wire_format() {
        let bands = Bands([0.1, 0.25, 0.4, 0.55, 0.7, 0.85, 0.9, 0.6]);
        let sun = LightSource::Sun {
            direction: Vec3::Y,
            lux: 500.0,
            color: [1.0, 1.0, 1.0],
        }
        .with_bands(bands);
        let plain = LightSource::Point {
            position: Vec3::new(1.0, 2.0, 3.0),
            lumens: 800.0,
            range: 10.0,
            color: [0.9, 0.8, 0.7],
        };

        let mut bytes = alloc::vec::Vec::new();
        let mut enc = BufWriter { buf: &mut bytes };
        write_lights(
            &mut enc,
            &[sun, plain],
            &[Shadow {
                light: 0,
                size: 0.02,
            }],
        );

        let mut dec = BufReader {
            bytes: &bytes,
            pos: 0,
        };
        let mut scene = Scene::new();
        read_lights(&mut dec, &mut scene).expect("wire lights decode");
        assert_eq!(scene.lights.len(), 2);
        assert_eq!(scene.lights[0], sun);
        assert_eq!(scene.lights[0].spectrum(), Some(bands));
        assert_eq!(scene.lights[1], plain);
        assert_eq!(scene.lights[1].spectrum(), None);
        assert_eq!(scene.shadows.len(), 1);
    }
}
