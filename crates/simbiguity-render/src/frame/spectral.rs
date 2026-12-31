//! Per-pixel 8-band spectral uniform emission for live frame encoding.
//!
//! Gated behind the `spectral-shading` Cargo feature so `default-features = false`
//! WASM bridges pay zero code-size overhead, and non-spectral scenes emit zero
//! extra command words.

use simbiguity_colour::Bands;

use crate::commands::{CommandBuffer, Uniform, LIGHT_SPECTRAL_STRIDE};
use crate::scene::{Scene, MAX_LIGHTS};

/// Updates the frame-buffer spectral latch and returns whether spectral uniforms
/// must be emitted this frame (either active now, or emitting one clearing frame
/// right after spectral lights/surfaces were removed).
pub(super) fn update_spectral_active(scene: &Scene, prev_active: &mut bool) -> bool {
    let active = scene.has_spectral_shading();
    let emit = active || *prev_active;
    *prev_active = active;
    emit
}

/// Emits [`crate::commands::Command::SetLightSpectra`] (opcode 51) for the
/// lights selected in the current pass (`pick`), aligned 1:1 with `SetLights`.
pub(super) fn emit_light_spectra(scene: &Scene, pick: Option<&[usize]>, out: &mut CommandBuffer) {
    let mut spectra = [[0.0f32; LIGHT_SPECTRAL_STRIDE]; MAX_LIGHTS];
    let mut s_count = 0usize;
    for (i, _l) in scene.lights.iter().enumerate() {
        if let Some(p) = pick {
            if !p.contains(&i) {
                continue;
            }
        }
        if let Some(bands) = scene.light_spectrum(i) {
            let norm = crate::brdf::normalise_light_bands(&bands);
            for (dst, &src) in spectra[s_count].iter_mut().zip(&norm.0) {
                *dst = src as f32;
            }
        }
        s_count += 1;
        if s_count == MAX_LIGHTS {
            break;
        }
    }
    out.push_light_spectra_slice(&spectra[..s_count]);
}

/// Emits [`Uniform::SpectralLo`] and [`Uniform::SpectralHi`] for one draw or
/// instance set, or zeroes both slots when the surface carries no spectrum.
pub(super) fn emit_surface_spectrum(bands: Option<Bands>, out: &mut CommandBuffer) {
    if let Some(bands) = bands {
        out.push_vec4s(
            &[Uniform::SpectralLo, Uniform::SpectralHi],
            &[
                [
                    bands.0[0] as f32,
                    bands.0[1] as f32,
                    bands.0[2] as f32,
                    bands.0[3] as f32,
                ],
                [
                    bands.0[4] as f32,
                    bands.0[5] as f32,
                    bands.0[6] as f32,
                    bands.0[7] as f32,
                ],
            ],
        );
    } else {
        out.push_vec4_zero(Uniform::SpectralLo);
        out.push_vec4_zero(Uniform::SpectralHi);
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_colour::{Bands, Spectrum};
    use simbiguity_math::{Mat4, Vec3};

    use crate::camera::OrbitCamera;
    use crate::commands::{Command, CommandBuffer, Uniform};
    use crate::frame::{encode_frame, FrameBuf};
    use crate::mesh::Mesh;
    use crate::scene::{LightSource, Material, Scene};

    fn test_camera() -> OrbitCamera {
        OrbitCamera {
            target: Vec3::ZERO,
            distance: 4.0,
            yaw: 0.4,
            pitch: 0.3,
            ..OrbitCamera::default()
        }
    }

    /// Verifies a plain RGB scene emits zero SetLightSpectra commands and zero
    /// SpectralLo/SpectralHi uniform writes.
    #[test]
    fn non_spectral_scene_emits_zero_spectral_commands_or_uniforms() {
        let mut scene = Scene::new();
        let mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        scene.add_node(mesh, Mat4::IDENTITY, Material::lit([0.5, 0.5, 0.5]));
        scene.lights.push(LightSource::Sun {
            direction: Vec3::Y,
            lux: 500.0,
            color: [1.0, 1.0, 1.0],
        });

        let mut buf = FrameBuf::new();
        let mut out = CommandBuffer::new();
        encode_frame(&scene, &test_camera(), 320, 240, &mut buf, &mut out);
        let cmds = CommandBuffer::decode(out.words()).expect("decode plain frame");

        assert!(
            !cmds
                .iter()
                .any(|c| matches!(c, Command::SetLightSpectra(_))),
            "plain scene must not emit SetLightSpectra"
        );
        assert!(
            !cmds.iter().any(|c| matches!(
                c,
                Command::SetUniformVec4(Uniform::SpectralLo | Uniform::SpectralHi, _)
            )),
            "plain scene must not emit SpectralLo/SpectralHi"
        );
    }

    /// Verifies a spectral scene emits SetLightSpectra and per-node SpectralLo/SpectralHi
    /// (with zeros for non-spectral sibling nodes), emits one clearing frame when spectra
    /// are removed, and then emits zero spectral commands again.
    #[test]
    fn spectral_scene_emits_light_spectra_and_surface_uniforms_and_clears_when_removed() {
        let mut scene = Scene::new();
        let mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let surf_bands = Bands([0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8]);
        let spec_node = scene.add_node(
            mesh,
            Mat4::IDENTITY,
            Material::pbr([0.5, 0.5, 0.5], 0.8, 0.0).with_bands(surf_bands),
        );
        let _plain_node = scene.add_node(
            mesh,
            Mat4::translation(Vec3::new(1.5, 0.0, 0.0)),
            Material::pbr([0.4, 0.4, 0.4], 0.8, 0.0),
        );
        let d65 = Spectrum::d65();
        scene.lights.push(
            LightSource::Sun {
                direction: Vec3::Y,
                lux: 500.0,
                color: [1.0, 1.0, 1.0],
            }
            .with_spectrum(&d65),
        );

        let mut buf = FrameBuf::new();
        let mut out = CommandBuffer::new();
        encode_frame(&scene, &test_camera(), 320, 240, &mut buf, &mut out);
        let cmds = CommandBuffer::decode(out.words()).expect("decode spectral frame");

        let light_spectra = cmds
            .iter()
            .find_map(|c| match c {
                Command::SetLightSpectra(s) => Some(s),
                _ => None,
            })
            .expect("expected SetLightSpectra");
        assert_eq!(light_spectra.len(), 1);
        assert!(light_spectra[0].iter().any(|&v| v > 0.0));

        let lo_writes: alloc::vec::Vec<[f32; 4]> = cmds
            .iter()
            .filter_map(|c| match *c {
                Command::SetUniformVec4(Uniform::SpectralLo, v) => Some(v),
                _ => None,
            })
            .collect();
        let hi_writes: alloc::vec::Vec<[f32; 4]> = cmds
            .iter()
            .filter_map(|c| match *c {
                Command::SetUniformVec4(Uniform::SpectralHi, v) => Some(v),
                _ => None,
            })
            .collect();
        assert!(lo_writes.contains(&[0.1, 0.2, 0.3, 0.4]));
        assert!(hi_writes.contains(&[0.5, 0.6, 0.7, 0.8]));
        assert!(lo_writes.contains(&[0.0; 4]));
        assert!(hi_writes.contains(&[0.0; 4]));

        // Strip spectral data: first frame after removal clears uniforms once; second emits none.
        scene.nodes[spec_node.0].material.spectrum = None;
        scene.lights[0] = scene.lights[0].without_spectrum();
        out.clear();
        encode_frame(&scene, &test_camera(), 320, 240, &mut buf, &mut out);
        let clear_cmds = CommandBuffer::decode(out.words()).expect("decode clearing frame");
        assert!(clear_cmds
            .iter()
            .any(|c| matches!(c, Command::SetLightSpectra(_))));

        out.clear();
        encode_frame(&scene, &test_camera(), 320, 240, &mut buf, &mut out);
        let quiet_cmds = CommandBuffer::decode(out.words()).expect("decode quiet frame");
        assert!(!quiet_cmds
            .iter()
            .any(|c| matches!(c, Command::SetLightSpectra(_))));
    }
}
