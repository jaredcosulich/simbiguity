//! Camera and scene global parameters (`Post`, `ScreenGi`, `Medium`) wire codec.

use alloc::vec::Vec;

use crate::camera::{ExposureMode, FirstPersonCamera, OrbitCamera, PhysicalCamera};
use crate::media::{DensityVolume, Medium};
use crate::pipeline::{CameraPost, Post, Tone};
use crate::scene::{Light, Scene};
use crate::screen_gi::ScreenGi;
use crate::tonemap::GradingPreset;

use super::codec::{BufReader, BufWriter};
use super::{WireCamera, WireError};

pub(crate) fn write_camera(enc: &mut BufWriter<'_>, cam: &WireCamera) {
    match *cam {
        WireCamera::Orbit(c) => {
            enc.u8(0);
            enc.vec3(c.target);
            enc.f64(c.yaw);
            enc.f64(c.pitch);
            enc.f64(c.distance);
            enc.f64(c.fov_y);
            enc.f64(c.near);
            enc.f64(c.far);
            enc.f64(c.min_pitch);
            enc.f64(c.max_pitch);
            enc.f64(c.min_distance);
            enc.f64(c.max_distance);
        }
        WireCamera::FirstPerson(c) => {
            enc.u8(1);
            enc.vec3(c.position);
            enc.f64(c.yaw);
            enc.f64(c.pitch);
            enc.f64(c.fov_y);
            enc.f64(c.near);
            enc.f64(c.far);
            enc.f64(c.max_pitch);
            enc.f64(c.head_bob);
            enc.f64(c.bob_phase);
        }
    }
}

pub(crate) fn read_camera(dec: &mut BufReader<'_>) -> Result<WireCamera, WireError> {
    let tag = dec.u8()?;
    match tag {
        0 => Ok(WireCamera::Orbit(OrbitCamera {
            target: dec.vec3()?,
            yaw: dec.f64()?,
            pitch: dec.f64()?,
            distance: dec.f64()?,
            fov_y: dec.f64()?,
            near: dec.f64()?,
            far: dec.f64()?,
            min_pitch: dec.f64()?,
            max_pitch: dec.f64()?,
            min_distance: dec.f64()?,
            max_distance: dec.f64()?,
        })),
        1 => Ok(WireCamera::FirstPerson(FirstPersonCamera {
            position: dec.vec3()?,
            yaw: dec.f64()?,
            pitch: dec.f64()?,
            fov_y: dec.f64()?,
            near: dec.f64()?,
            far: dec.f64()?,
            max_pitch: dec.f64()?,
            head_bob: dec.f64()?,
            bob_phase: dec.f64()?,
        })),
        _ => Err(WireError::BadTag {
            tag,
            at: dec.pos.saturating_sub(1),
        }),
    }
}

#[inline(never)]
pub(crate) fn write_globals(enc: &mut BufWriter<'_>, g: &Scene) {
    for c in g.clear {
        enc.f32(c);
    }
    enc.vec3(g.floating_origin);
    enc.vec3(g.light.direction);
    for c in g.light.color {
        enc.f32(c);
    }
    enc.f32(g.light.ambient);
    enc.f64(g.ambient_lux);
    enc.f64(g.ev100);
    enc.f64(g.render_scale);
    enc.u32(g.shadow_cascade_size);
    enc.opt_tex(g.energy_lut);

    enc.u8(match g.post.tone {
        Tone::Display => 0,
        Tone::Filmic => 1,
    });
    enc.f32(g.post.bloom);
    enc.f32(g.post.spread);
    enc.f32(g.post.glow);
    enc.bool(g.post.taa);
    enc.bool(g.post.vision);
    enc.bool(g.post.air);
    enc.bool(g.post.auto_exposure);

    let cp = &g.post.camera;
    enc.bool(cp.enabled);
    enc.f64(cp.lens.focal_length_mm);
    enc.f64(cp.lens.sensor_mm);
    enc.f64(cp.lens.f_number);
    enc.f64(cp.lens.shutter_s);
    enc.f64(cp.lens.iso);
    enc.f64(cp.lens.focus_m);
    enc.u8(cp.lens.exposure_mode as u8);
    enc.u8(cp.lens.blades);
    enc.f64(cp.lens.blade_roundness);
    enc.bool(cp.dof);
    enc.bool(cp.motion_blur);
    enc.bool(cp.vignette);
    enc.bool(cp.grain);
    enc.f32(cp.glare_share);
    enc.f32(cp.chromatic_aberration);
    enc.u8(cp.grading as u8);
    enc.f64(cp.frame_dt_s);
    enc.u32(cp.frame_index);

    enc.bool(g.screen_gi.ao);
    enc.bool(g.screen_gi.reflections);
    enc.bool(g.screen_gi.contact_shadows);
    enc.f64(g.screen_gi.ao_radius);
    enc.f64(g.screen_gi.reflection_distance);
    enc.f64(g.screen_gi.contact_shadow_distance);

    enc.f64(g.medium.density);
    enc.f64(g.medium.scattering);
    enc.f64(g.medium.absorption);
    enc.f64(g.medium.g);
    enc.f64(g.medium.far);
    enc.u32(g.medium.volumes.len() as u32);
    for v in &g.medium.volumes {
        enc.vec3(v.min);
        enc.vec3(v.max);
        enc.f64(v.density);
    }
}

fn read_post(dec: &mut BufReader<'_>) -> Result<Post, WireError> {
    let tone_tag = dec.u8()?;
    let tone = match tone_tag {
        0 => Tone::Display,
        1 => Tone::Filmic,
        _ => {
            return Err(WireError::BadTag {
                tag: tone_tag,
                at: dec.pos.saturating_sub(1),
            })
        }
    };
    let bloom = dec.f32()?;
    let spread = dec.f32()?;
    let glow = dec.f32()?;
    let taa = dec.bool()?;
    let vision = dec.bool()?;
    let air = dec.bool()?;
    let auto_exposure = dec.bool()?;

    let enabled = dec.bool()?;
    let focal_length_mm = dec.f64()?;
    let sensor_mm = dec.f64()?;
    let f_number = dec.f64()?;
    let shutter_s = dec.f64()?;
    let iso = dec.f64()?;
    let focus_m = dec.f64()?;
    let exposure_mode = ExposureMode::from_u32(u32::from(dec.u8()?));
    let blades = dec.u8()?;
    let blade_roundness = dec.f64()?;
    let dof = dec.bool()?;
    let motion_blur = dec.bool()?;
    let vignette = dec.bool()?;
    let grain = dec.bool()?;
    let glare_share = dec.f32()?;
    let chromatic_aberration = dec.f32()?;
    let grading = GradingPreset::from_u32(u32::from(dec.u8()?));
    let frame_dt_s = dec.f64()?;
    let frame_index = dec.u32()?;

    Ok(Post {
        tone,
        bloom,
        spread,
        glow,
        taa,
        vision,
        air,
        auto_exposure,
        camera: CameraPost {
            enabled,
            lens: PhysicalCamera {
                focal_length_mm,
                sensor_mm,
                f_number,
                shutter_s,
                iso,
                focus_m,
                exposure_mode,
                blades,
                blade_roundness,
            },
            dof,
            motion_blur,
            vignette,
            grain,
            glare_share,
            chromatic_aberration,
            grading,
            frame_dt_s,
            frame_index,
        },
    })
}

pub(crate) fn read_globals(dec: &mut BufReader<'_>, scene: &mut Scene) -> Result<(), WireError> {
    scene.clear = [dec.f32()?, dec.f32()?, dec.f32()?, dec.f32()?];
    scene.floating_origin = dec.vec3()?;
    scene.light = Light {
        direction: dec.vec3()?,
        color: [dec.f32()?, dec.f32()?, dec.f32()?],
        ambient: dec.f32()?,
    };
    scene.ambient_lux = dec.f64()?;
    scene.ev100 = dec.f64()?;
    scene.render_scale = dec.f64()?;
    scene.shadow_cascade_size = dec.u32()?;
    scene.energy_lut = dec.opt_tex()?;
    scene.post = read_post(dec)?;
    scene.screen_gi = ScreenGi {
        ao: dec.bool()?,
        reflections: dec.bool()?,
        contact_shadows: dec.bool()?,
        ao_radius: dec.f64()?,
        reflection_distance: dec.f64()?,
        contact_shadow_distance: dec.f64()?,
    };

    let density = dec.f64()?;
    let scattering = dec.f64()?;
    let absorption = dec.f64()?;
    let g = dec.f64()?;
    let far = dec.f64()?;
    let v_len = dec.u32()? as usize;
    let mut volumes = Vec::with_capacity(v_len);
    for _ in 0..v_len {
        volumes.push(DensityVolume {
            min: dec.vec3()?,
            max: dec.vec3()?,
            density: dec.f64()?,
        });
    }
    scene.medium = Medium {
        density,
        scattering,
        absorption,
        g,
        volumes,
        far,
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `write_globals` / `read_globals` preserve `post.auto_exposure` across
    /// wire serialisation for both enabled and disabled states.
    #[test]
    fn post_auto_exposure_round_trips_over_wire() {
        for flag in [false, true] {
            let mut src = Scene::new();
            src.post = Post::filmic();
            src.post.auto_exposure = flag;
            let mut buf = Vec::new();
            let mut enc = BufWriter { buf: &mut buf };
            write_globals(&mut enc, &src);
            let mut dst = Scene::new();
            let mut dec = BufReader {
                bytes: &buf,
                pos: 0,
            };
            read_globals(&mut dec, &mut dst).expect("globals decode");
            assert_eq!(dst.post.auto_exposure, flag);
            assert_eq!(dst.post.tone, src.post.tone);
        }
    }
}
