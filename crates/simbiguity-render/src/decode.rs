//! Reading a draw-command buffer back into [`Command`]s.
//!
//! The layout is documented in [`crate::commands`]. A decoder must reject a
//! wrong magic, an unknown version and an unknown opcode rather than guess.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::commands::{
    Blend, Command, CommandBuffer, Cull, Program, TargetFormat, Uniform, INSTANCE_TRANSFORM_STRIDE,
    LIGHT_SPECTRAL_STRIDE, LIGHT_STRIDE, MAGIC, SCREEN, VERSION,
};
use crate::scene::MAX_LIGHTS;

/// Why a buffer could not be decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    /// Shorter than the two header words.
    MissingHeader,
    /// Word 0 is not [`MAGIC`].
    BadMagic(u32),
    /// Word 1 is a version this decoder does not know.
    UnsupportedVersion(u32),
    /// An opcode this version does not define, at word `at`.
    UnknownOp {
        /// The opcode.
        op: u32,
        /// Word index of its header.
        at: usize,
    },
    /// A known opcode with the wrong payload length, at word `at`.
    BadLength {
        /// The opcode.
        op: u32,
        /// Word index of its header.
        at: usize,
    },
    /// A command's payload runs past the end of the buffer.
    Truncated,
    /// An enum value (program, uniform, blend) out of range, at word `at`.
    BadValue {
        /// Word index of the command header.
        at: usize,
    },
    /// A `SetLights` with more than [`MAX_LIGHTS`] lights, at word `at`.
    /// The shader's light array has a fixed size; a ninth light would be
    /// silently dropped on the GPU, so it is refused here instead.
    TooManyLights {
        /// How many lights the command carried.
        count: usize,
        /// Word index of the command header.
        at: usize,
    },
}

impl CommandBuffer {
    /// Decodes a buffer back into commands.
    pub fn decode(words: &[u32]) -> Result<Vec<Command>, DecodeError> {
        if words.len() < 2 {
            return Err(DecodeError::MissingHeader);
        }
        if words[0] != MAGIC {
            return Err(DecodeError::BadMagic(words[0]));
        }
        if words[1] != VERSION {
            return Err(DecodeError::UnsupportedVersion(words[1]));
        }
        let mut out = Vec::new();
        let mut i = 2;
        while i < words.len() {
            let (op, len) = (words[i] & 0xff, (words[i] >> 8) as usize);
            let p = words
                .get(i + 1..i + 1 + len)
                .ok_or(DecodeError::Truncated)?;
            out.push(decode_one(op, p, i)?);
            i += 1 + len;
        }
        Ok(out)
    }
}

fn decode_one(op: u32, p: &[u32], at: usize) -> Result<Command, DecodeError> {
    let f = |k: usize| f32::from_bits(p[k]);
    let need = |n: usize| {
        if p.len() == n {
            Ok(())
        } else {
            Err(DecodeError::BadLength { op, at })
        }
    };
    let bad = DecodeError::BadValue { at };
    Ok(match op {
        1 => {
            need(4)?;
            Command::Clear([f(0), f(1), f(2), f(3)])
        }
        2 => {
            need(2)?;
            Command::Viewport(p[0], p[1])
        }
        3 => {
            need(1)?;
            Command::SetProgram(program(p[0]).ok_or(bad)?)
        }
        4 => {
            need(17)?;
            let mut m = [0.0; 16];
            for (k, v) in m.iter_mut().enumerate() {
                *v = f(k + 1);
            }
            Command::SetUniformMat4(uniform(p[0]).ok_or(bad)?, m)
        }
        5 => {
            need(5)?;
            Command::SetUniformVec4(uniform(p[0]).ok_or(bad)?, [f(1), f(2), f(3), f(4)])
        }
        6 => {
            need(2)?;
            Command::SetUniformF32(uniform(p[0]).ok_or(bad)?, f(1))
        }
        7 => {
            need(1)?;
            Command::BindMesh(p[0])
        }
        8 => {
            need(2)?;
            Command::DrawIndexed {
                count: p[0],
                first: p[1],
            }
        }
        9 => {
            if p.is_empty() || (p.len() - 1) % 3 != 0 {
                return Err(DecodeError::BadLength { op, at });
            }
            let offsets = p[1..]
                .chunks(3)
                .map(|c| {
                    [
                        f32::from_bits(c[0]),
                        f32::from_bits(c[1]),
                        f32::from_bits(c[2]),
                    ]
                })
                .collect();
            Command::DrawInstanced {
                count: p[0],
                offsets,
            }
        }
        10 => {
            need(1)?;
            Command::SetBlend(match p[0] {
                0 => Blend::Off,
                1 => Blend::Alpha,
                2 => Blend::Additive,
                _ => return Err(bad),
            })
        }
        11 => {
            need(2)?;
            Command::SetDepth {
                test: p[0] != 0,
                write: p[1] != 0,
            }
        }
        13 => {
            if p.len() % LIGHT_STRIDE != 0 {
                return Err(DecodeError::BadLength { op, at });
            }
            let count = p.len() / LIGHT_STRIDE;
            if count > MAX_LIGHTS {
                return Err(DecodeError::TooManyLights { count, at });
            }
            let lights = p
                .chunks(LIGHT_STRIDE)
                .map(|c| {
                    let mut l = [0.0f32; LIGHT_STRIDE];
                    for (o, w) in l.iter_mut().zip(c) {
                        *o = f32::from_bits(*w);
                    }
                    l
                })
                .collect();
            Command::SetLights(lights)
        }
        14 => {
            need(3)?;
            Command::BindTextures([p[0], p[1], p[2]])
        }
        15 => {
            need(4)?;
            Command::CreateTarget {
                id: p[0],
                width: p[1],
                height: p[2],
                format: match p[3] {
                    0 => TargetFormat::Scene,
                    1 => TargetFormat::Color,
                    2 => TargetFormat::ShadowMap,
                    3 => TargetFormat::ShadowCube,
                    4 => TargetFormat::GiScene,
                    _ => return Err(bad),
                },
            }
        }
        16 => {
            need(1)?;
            Command::BindTarget((p[0] != SCREEN).then_some(p[0]))
        }
        17 => {
            need(3)?;
            Command::BindTexture {
                unit: p[0],
                target: p[1],
                attachment: p[2],
            }
        }
        18 => {
            need(1)?;
            match program(p[0]) {
                Some(prog) if prog.is_fullscreen() => Command::FullscreenPass(prog),
                _ => return Err(bad),
            }
        }
        19 => {
            need(2)?;
            if p[1] >= 6 {
                return Err(bad);
            }
            Command::BindCubeFace {
                target: p[0],
                face: p[1],
            }
        }
        20 => {
            need(2)?;
            if p[0] as usize >= crate::shadow::MAX_SHADOWS {
                return Err(bad);
            }
            Command::BindShadow {
                slot: p[0],
                target: p[1],
            }
        }
        21 => {
            if p.is_empty() || (p.len() - 1) % crate::mesh::VERTEX_STRIDE != 0 {
                return Err(DecodeError::BadLength { op, at });
            }
            Command::UpdateMesh {
                mesh: p[0],
                vertices: p[1..].iter().map(|w| f32::from_bits(*w)).collect(),
            }
        }
        22 => {
            need(1)?;
            Command::BindVolume(p[0])
        }
        23 => {
            need(1)?;
            Command::BindProjector(p[0])
        }
        24 => {
            let length = DecodeError::BadLength { op, at };
            let texels = p.len().checked_sub(2).ok_or(length)?;
            let (width, height) = (p[0], p[1]);
            if (width as usize)
                .checked_mul(height as usize)
                .and_then(|n| n.checked_mul(4))
                != Some(texels)
            {
                return Err(length);
            }
            Command::UploadProbes {
                width,
                height,
                texels: p[2..].iter().map(|w| f32::from_bits(*w)).collect(),
            }
        }
        25 => {
            need(1)?;
            Command::SetCull(match p[0] {
                0 => Cull::Back,
                1 => Cull::Front,
                2 => Cull::Off,
                _ => return Err(bad),
            })
        }
        26 => {
            need(1)?;
            Command::BindLut(p[0])
        }
        27 => {
            need(1)?;
            Command::BindFresnelLut(p[0])
        }
        28 => {
            need(1)?;
            Command::BindHeightMap(p[0])
        }
        29 => {
            need(1)?;
            Command::BindCloudShadow(p[0])
        }
        30 => {
            if p.is_empty() || (p.len() - 1) % INSTANCE_TRANSFORM_STRIDE != 0 {
                return Err(DecodeError::BadLength { op, at });
            }
            let transforms = p[1..]
                .chunks(INSTANCE_TRANSFORM_STRIDE)
                .map(|c| {
                    let mut out = [0.0f32; INSTANCE_TRANSFORM_STRIDE];
                    for (o, w) in out.iter_mut().zip(c) {
                        *o = f32::from_bits(*w);
                    }
                    out
                })
                .collect();
            Command::DrawInstancedTransforms {
                count: p[0],
                transforms,
            }
        }
        31 => {
            let length = DecodeError::BadLength { op, at };
            let texels = p.len().checked_sub(2).ok_or(length)?;
            let (width, height) = (p[0], p[1]);
            if (width as usize).checked_mul(height as usize) != Some(texels) {
                return Err(length);
            }
            Command::UploadTerrain {
                width,
                height,
                texels: p[2..].to_vec(),
            }
        }
        32 => {
            let length = DecodeError::BadLength { op, at };
            let texels = p.len().checked_sub(2).ok_or(length)?;
            let (width, height) = (p[0], p[1]);
            if (width as usize).checked_mul(height as usize) != Some(texels) {
                return Err(length);
            }
            Command::UploadGrass {
                width,
                height,
                texels: p[2..].to_vec(),
            }
        }
        33 => {
            let length = DecodeError::BadLength { op, at };
            let texels = p.len().checked_sub(2).ok_or(length)?;
            let (width, height) = (p[0], p[1]);
            if (width as usize)
                .checked_mul(height as usize)
                .and_then(|n| n.checked_mul(4))
                != Some(texels)
            {
                return Err(length);
            }
            Command::UploadSkyIbl {
                width,
                height,
                texels: p[2..].iter().map(|w| f32::from_bits(*w)).collect(),
            }
        }
        34 => {
            let length = DecodeError::BadLength { op, at };
            let texels = p.len().checked_sub(2).ok_or(length)?;
            let (width, height) = (p[0], p[1]);
            if (width as usize)
                .checked_mul(height as usize)
                .and_then(|n| n.checked_mul(4))
                != Some(texels)
            {
                return Err(length);
            }
            Command::UploadLightLut {
                width,
                height,
                texels: p[2..].iter().map(|w| f32::from_bits(*w)).collect(),
            }
        }
        35 | 39 => {
            let length = DecodeError::BadLength { op, at };
            let texels = p.len().checked_sub(1).ok_or(length)?;
            let size = p[0];
            let s = size as usize;
            let expected = s.checked_mul(s).and_then(|n| n.checked_mul(s));
            if size == 0 || expected != Some(texels) {
                return Err(length);
            }
            let data = p[1..].to_vec();
            if op == 35 {
                Command::UploadGradingLut { size, texels: data }
            } else {
                Command::UploadCloudDetail { size, texels: data }
            }
        }
        36 => {
            need(4)?;
            Command::ViewportRect {
                x: p[0],
                y: p[1],
                width: p[2],
                height: p[3],
            }
        }
        37 => {
            need(2)?;
            if p[1] as usize >= crate::shadow::MAX_SHADOWS {
                return Err(bad);
            }
            Command::BindShadowLayer {
                target: p[0],
                layer: p[1],
            }
        }
        38 => {
            let length = DecodeError::BadLength { op, at };
            let texels = p.len().checked_sub(3).ok_or(length)?;
            let (width, height, layers) = (p[0], p[1], p[2]);
            let expected = (width as usize)
                .checked_mul(height as usize)
                .and_then(|n| n.checked_mul(layers as usize))
                .and_then(|n| n.checked_mul(4));
            if expected != Some(texels)
                || layers == 0
                || layers as usize > crate::bake::MAX_BAKED_LIGHTS
            {
                return Err(length);
            }
            Command::UploadBakedAtlas {
                width,
                height,
                layers,
                texels: p[3..].iter().map(|w| f32::from_bits(*w)).collect(),
            }
        }
        40 => {
            let length = DecodeError::BadLength { op, at };
            let texels = p.len().checked_sub(2).ok_or(length)?;
            let (width, height) = (p[0], p[1]);
            if (width as usize)
                .checked_mul(height as usize)
                .and_then(|n| n.checked_mul(4))
                != Some(texels)
            {
                return Err(length);
            }
            Command::UploadReflectionProbes {
                width,
                height,
                texels: p[2..].iter().map(|w| f32::from_bits(*w)).collect(),
            }
        }
        41 => decode_upload_texture(p, at)?,
        42 => decode_bone_palette(p, at)?,
        43 => {
            need(3)?;
            Command::BeginSegment {
                id: p[0],
                hash: u64::from(p[1]) | (u64::from(p[2]) << 32),
            }
        }
        44 => {
            need(0)?;
            Command::EndSegment
        }
        45 => {
            need(3)?;
            Command::ReplaySegment {
                id: p[0],
                hash: u64::from(p[1]) | (u64::from(p[2]) << 32),
            }
        }
        46 => {
            need(25)?;
            let mut planes = Box::new([[0.0f32; 4]; 6]);
            for (k, pl) in planes.iter_mut().enumerate() {
                let base = 1 + k * 4;
                *pl = [f(base), f(base + 1), f(base + 2), f(base + 3)];
            }
            Command::CullSegment { id: p[0], planes }
        }
        47 => {
            need(6)?;
            Command::DrawBounds {
                min: [f(0), f(1), f(2)],
                max: [f(3), f(4), f(5)],
            }
        }
        #[cfg(feature = "caustics")]
        48 => {
            need(22)?;
            let mut m = Box::new([0.0f32; 16]);
            for (k, dst) in m.iter_mut().enumerate() {
                *dst = f(6 + k);
            }
            Command::BuildCausticMap {
                target: p[0],
                resolution: p[1],
                photons_per_texel: p[2],
                seed: p[3],
                revision: u64::from(p[4]) | (u64::from(p[5]) << 32),
                frame_mat: m,
            }
        }
        #[cfg(feature = "caustics")]
        49 => {
            need(2)?;
            if p[1] > 1 {
                return Err(bad);
            }
            Command::BindCausticMap {
                target: p[0],
                slot: p[1],
            }
        }
        50 => decode_replace_mesh(p, at)?,
        51 => decode_light_spectra(p, at)?,
        _ => return Err(DecodeError::UnknownOp { op, at }),
    })
}

fn decode_light_spectra(p: &[u32], at: usize) -> Result<Command, DecodeError> {
    if p.len() % LIGHT_SPECTRAL_STRIDE != 0 {
        return Err(DecodeError::BadLength { op: 51, at });
    }
    let count = p.len() / LIGHT_SPECTRAL_STRIDE;
    if count > MAX_LIGHTS {
        return Err(DecodeError::TooManyLights { count, at });
    }
    let spectra = p
        .chunks(LIGHT_SPECTRAL_STRIDE)
        .map(|c| {
            let mut s = [0.0f32; LIGHT_SPECTRAL_STRIDE];
            for (o, w) in s.iter_mut().zip(c) {
                *o = f32::from_bits(*w);
            }
            s
        })
        .collect();
    Ok(Command::SetLightSpectra(spectra))
}

fn decode_replace_mesh(p: &[u32], at: usize) -> Result<Command, DecodeError> {
    let length = DecodeError::BadLength { op: 50, at };
    if p.len() < 2 {
        return Err(length);
    }
    let mesh = p[0];
    let vlen = p[1] as usize;
    if vlen % crate::mesh::VERTEX_STRIDE != 0 || 2usize.saturating_add(vlen) > p.len() {
        return Err(length);
    }
    let idx_slice = &p[2 + vlen..];
    if idx_slice.len() % 3 != 0 {
        return Err(length);
    }
    let vertices = p[2..2 + vlen].iter().map(|w| f32::from_bits(*w)).collect();
    Ok(Command::ReplaceMesh {
        mesh,
        vertices,
        indices: idx_slice.to_vec(),
    })
}

fn decode_upload_texture(p: &[u32], at: usize) -> Result<Command, DecodeError> {
    let length = DecodeError::BadLength { op: 41, at };
    let texels = p.len().checked_sub(4).ok_or(length)?;
    let (id, width, height, srgb_word) = (p[0], p[1], p[2], p[3]);
    if srgb_word > 1 {
        return Err(DecodeError::BadValue { at });
    }
    if width == 0 || height == 0 || (width as usize).checked_mul(height as usize) != Some(texels) {
        return Err(length);
    }
    let byte_len = texels.checked_mul(4).ok_or(length)?;
    let mut pixels = Vec::with_capacity(byte_len);
    for &word in &p[4..] {
        pixels.extend_from_slice(&word.to_le_bytes());
    }
    Ok(Command::UploadTexture {
        id,
        width,
        height,
        srgb: srgb_word != 0,
        pixels,
    })
}

fn decode_bone_palette(p: &[u32], at: usize) -> Result<Command, DecodeError> {
    if p.is_empty() || p.len() % 16 != 0 {
        return Err(DecodeError::BadLength { op: 42, at });
    }
    let count = p.len() / 16;
    if count > crate::skinning::MAX_BONES {
        return Err(DecodeError::BadValue { at });
    }
    let mut matrices = Vec::with_capacity(count);
    for chunk in p.chunks_exact(16) {
        let mut m = [0.0f32; 16];
        for (dst, &word) in m.iter_mut().zip(chunk) {
            *dst = f32::from_bits(word);
        }
        matrices.push(m);
    }
    Ok(Command::SetBonePalette(matrices))
}

fn program(v: u32) -> Option<Program> {
    Some(match v {
        0 => Program::Unlit,
        1 => Program::Lit,
        2 => Program::Glow,
        3 => Program::Instanced,
        4 => Program::Pbr,
        5 => Program::BloomDown,
        6 => Program::BloomUp,
        7 => Program::Tonemap,
        8 => Program::Depth,
        9 => Program::Taa,
        10 => Program::Air,
        11 => Program::AirApply,
        12 => Program::Motes,
        13 => Program::Volume,
        14 => Program::Gtao,
        15 => Program::Ssr,
        16 => Program::Transmission,
        17 => Program::Sss,
        18 => Program::Clouds,
        19 => Program::CloudApply,
        20 => Program::CloudShadow,
        21 => Program::Terrain,
        22 => Program::InstancedXform,
        23 => Program::Impostor,
        24 => Program::Grass,
        25 => Program::Ocean,
        26 => Program::Dof,
        27 => Program::MotionBlur,
        28 => Program::Velocity,
        29 => Program::InstancedDepth,
        30 => Program::PbrSkinned,
        31 => Program::DepthSkinned,
        32 => Program::Glare,
        33 => Program::AirInject,
        34 => Program::AirIntegrate,
        _ => return None,
    })
}

fn uniform(v: u32) -> Option<Uniform> {
    use Uniform::*;
    [
        ViewProj,
        Model,
        Color,
        LightDir,
        LightColor,
        Eye,
        Emissive,
        Scale,
        Surface,
        Exposure,
        Ambient,
        UvScale,
        Pass,
        LinearOut,
        ShadowMat0,
        ShadowMat1,
        ShadowMat2,
        ShadowMat3,
        ShadowParams0,
        ShadowParams1,
        ShadowParams2,
        ShadowParams3,
        ShadowLight,
        Reproject,
        InvViewProj,
        AirMedium,
        AirGrid,
        AirVolume0Min,
        AirVolume0Max,
        AirVolume1Min,
        AirVolume1Max,
        Vision,
        ProbeOrigin,
        ProbeSpacing,
        ProbeCounts,
        Gi,
        Volume,
        Coat,
        Sheen,
        Film,
        Subsurface,
        Parallax,
        CloudLayer,
        CloudWind,
        CloudSun,
        CloudLight,
        CloudSky,
        CloudShadow,
        TerrainRing,
        TerrainAtlas,
        TerrainHeight,
        AtmosRayleigh,
        AtmosAerosol,
        AtmosScale,
        AtmosSun,
        AtmosSunColor,
        AtmosSkyColor,
        Impostor,
        TransmissionDiffuse,
        GrassBounds,
        GrassParams,
        Snow,
        OceanCascade,
        OceanScale,
        OceanWater,
        SkySh0,
        SkySh1,
        SkySh2,
        SkySh3,
        SkySh4,
        SkySh5,
        SkySh6,
        SkyIblParams,
        LightLutParams,
        ContactShadow,
        CameraDof,
        CameraMotion,
        CameraLens,
        CameraGrade,
        Triplanar,
        ShadowFrame,
        ShadowCascadeMat1,
        ShadowCascadeMat2,
        ShadowCascadeSplits,
        ShadowCascadeTexels,
        ShadowCascadeDir,
        BakedParams,
        BakedReflPos,
        BakedBoxMin,
        BakedBoxMax,
        BakedVolOrigin,
        BakedVolSpacing,
        BakedVolCounts,
        BakedWeight0,
        BakedWeight1,
        BakedWeight2,
        BakedWeight3,
        BakedWeight4,
        BakedWeight5,
        BakedWeight6,
        BakedWeight7,
        CloudCoverage,
        SurfaceDetail,
        ReflProbeParams,
        ReflProbePos0,
        ReflProbePos1,
        ReflProbePos2,
        ReflProbePos3,
        ReflProbeMin0,
        ReflProbeMin1,
        ReflProbeMin2,
        ReflProbeMin3,
        ReflProbeMax0,
        ReflProbeMax1,
        ReflProbeMax2,
        ReflProbeMax3,
        WeatherSurface,
        WeatherSnow,
        WeatherAnim,
        GlassRain,
        Foliage,
        LodFade,
        CameraGlare,
        AirFroxel,
        AirTemporal,
        CausticMap,
        WearBare,
        WearTint,
        SpectralLo,
        SpectralHi,
    ]
    .get(v as usize)
    .copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn every_command() -> Vec<Command> {
        let mut m = [0.0f32; 16];
        for (i, v) in m.iter_mut().enumerate() {
            *v = i as f32 * 0.5;
        }
        vec![
            Command::Clear([0.1, 0.2, 0.3, 1.0]),
            Command::Viewport(640, 400),
            Command::SetProgram(Program::Unlit),
            Command::SetProgram(Program::Lit),
            Command::SetProgram(Program::Glow),
            Command::SetProgram(Program::Instanced),
            Command::SetUniformMat4(Uniform::ViewProj, m),
            Command::SetUniformVec4(Uniform::Color, [1.0, 0.5, 0.25, 0.75]),
            Command::SetUniformF32(Uniform::Scale, 0.085),
            Command::BindMesh(7),
            Command::DrawIndexed {
                count: 36,
                first: 0,
            },
            Command::DrawInstanced {
                count: 12,
                offsets: vec![[1.0, 2.0, 3.0], [-1.0, 0.0, 4.5]],
            },
            Command::DrawInstanced {
                count: 3,
                offsets: vec![],
            },
            Command::SetBlend(Blend::Off),
            Command::SetBlend(Blend::Alpha),
            Command::SetBlend(Blend::Additive),
            Command::SetDepth {
                test: true,
                write: false,
            },
            Command::SetProgram(Program::Pbr),
            Command::SetUniformVec4(Uniform::Surface, [0.75, 0.0, 0.0, 0.0]),
            Command::SetUniformF32(Uniform::Exposure, 0.052),
            Command::SetUniformF32(Uniform::Ambient, 3.0),
            Command::SetLights(vec![]),
            Command::SetLights(vec![[1.5; LIGHT_STRIDE], [-2.0; LIGHT_STRIDE]]),
            Command::SetUniformVec4(Uniform::UvScale, [4.0, 2.0, 0.5, 0.0]),
            Command::BindTextures([0, 7, crate::NO_TEXTURE]),
            Command::CreateTarget {
                id: 0,
                width: 1280,
                height: 800,
                format: TargetFormat::Scene,
            },
            Command::CreateTarget {
                id: 1,
                width: 640,
                height: 400,
                format: TargetFormat::Color,
            },
            Command::BindTarget(Some(1)),
            Command::BindTarget(None),
            Command::BindTexture {
                unit: 1,
                target: 0,
                attachment: 1,
            },
            Command::SetProgram(Program::BloomDown),
            Command::SetUniformVec4(Uniform::Pass, [0.5, 1.0, 1.0 / 640.0, 1.0 / 400.0]),
            Command::SetUniformF32(Uniform::LinearOut, 1.0),
            Command::FullscreenPass(Program::BloomDown),
            Command::FullscreenPass(Program::BloomUp),
            Command::FullscreenPass(Program::Tonemap),
            Command::SetProgram(Program::Depth),
            Command::CreateTarget {
                id: 16,
                width: 1024,
                height: 1024,
                format: TargetFormat::ShadowMap,
            },
            Command::CreateTarget {
                id: 17,
                width: 512,
                height: 512,
                format: TargetFormat::ShadowCube,
            },
            Command::BindCubeFace {
                target: 17,
                face: 5,
            },
            Command::BindShadowLayer {
                target: 20,
                layer: 2,
            },
            Command::BindShadow {
                slot: 3,
                target: 17,
            },
            Command::SetUniformMat4(Uniform::shadow_mat(2), m),
            Command::SetUniformVec4(Uniform::shadow_params(1), [0.01, 0.03, 2.0, 512.0]),
            Command::SetUniformVec4(Uniform::ShadowLight, [0.0, 1.6, 0.1, 1.0]),
            Command::SetProgram(Program::Volume),
            Command::BindVolume(3),
            Command::BindProjector(5),
            Command::SetProgram(Program::Gtao),
            Command::FullscreenPass(Program::Ssr),
            Command::SetUniformVec4(Uniform::ProbeOrigin, [0.5, 0.5, -5.5, 0.15]),
            Command::SetUniformVec4(Uniform::ProbeSpacing, [1.2, 1.0, 1.2, 25.0]),
            Command::SetUniformVec4(Uniform::ProbeCounts, [5.0, 3.0, 5.0, 1.0]),
            Command::SetUniformVec4(Uniform::Gi, [1.0, 0.6, 8.0, 1.0]),
            Command::CreateTarget {
                id: 2,
                width: 1280,
                height: 800,
                format: TargetFormat::GiScene,
            },
            Command::UploadProbes {
                width: 2,
                height: 1,
                texels: vec![1.0, 2.0, 3.0, 1.0, 0.5, 0.25, 0.0, 1.0],
            },
            Command::SetUniformVec4(Uniform::Coat, [1.0, 0.1, 0.7, 0.5]),
            Command::SetUniformVec4(Uniform::Sheen, [0.9, 0.3, 0.4, 0.35]),
            Command::SetUniformVec4(Uniform::Subsurface, [0.008, 0.005, 0.003, -1.0]),
            Command::SetUniformVec4(Uniform::Snow, [0.85, 0.85, 0.6, 1.0]),
            Command::SetUniformVec4(Uniform::Triplanar, [0.25, 0.5, 2.0, 1.0]),
            Command::SetProgram(Program::Sss),
            Command::FullscreenPass(Program::Sss),
            Command::BindLut(4),
            Command::SetProgram(Program::Clouds),
            Command::FullscreenPass(Program::Clouds),
            Command::SetProgram(Program::CloudApply),
            Command::FullscreenPass(Program::CloudApply),
            Command::SetProgram(Program::CloudShadow),
            Command::FullscreenPass(Program::CloudShadow),
            Command::SetUniformVec4(Uniform::CloudLayer, [1250.0, 2850.0, 0.5, 2.0]),
            Command::SetUniformVec4(Uniform::CloudShadow, [0.0, 0.0, 1.0 / 7000.0, 1.0]),
            Command::BindCloudShadow(34),
            Command::SetProgram(Program::Terrain),
            Command::SetProgram(Program::InstancedXform),
            Command::SetProgram(Program::Impostor),
            Command::SetProgram(Program::Grass),
            Command::SetUniformVec4(Uniform::TerrainRing, [0.0, 0.0, 2.5, 24.0]),
            Command::SetUniformVec4(Uniform::TerrainAtlas, [0.0, 0.0, 52.0, 0.0]),
            Command::SetUniformVec4(Uniform::TerrainHeight, [-20.0, 380.0, 7.0, 0.0]),
            Command::SetUniformVec4(Uniform::AtmosRayleigh, [5.8e-6, 13.5e-6, 33.1e-6, 1.0]),
            Command::SetUniformVec4(Uniform::AtmosAerosol, [1e-5, 1.2e-5, 1.5e-5, 0.76]),
            Command::SetUniformVec4(Uniform::AtmosScale, [7994.0, 1200.0, 0.0, 90000.0]),
            Command::SetUniformVec4(Uniform::AtmosSun, [0.0, 0.7, -0.7, 2.0]),
            Command::SetUniformVec4(Uniform::AtmosSunColor, [1.0, 0.98, 0.95, 3000.0]),
            Command::SetUniformVec4(Uniform::AtmosSkyColor, [0.3, 0.55, 0.95, 0.0]),
            Command::SetUniformVec4(Uniform::Impostor, [8.0, 1.2, 0.0, 0.0]),
            Command::SetUniformF32(Uniform::TransmissionDiffuse, 0.55),
            Command::SetUniformVec4(Uniform::GrassBounds, [-14.0, -10.0, 1.0 / 28.0, 1.0 / 22.0]),
            Command::SetUniformVec4(Uniform::GrassParams, [0.92, 0.0, 0.0, 0.0]),
            Command::DrawInstancedTransforms {
                count: 60,
                transforms: vec![
                    [1.0, 2.0, 3.0, 1.5, 0.0, 0.0, 0.0, 1.0, 0.8, 0.7, 0.6, 1.0],
                    [
                        -4.0, 5.0, -6.0, 2.2, 0.0, 0.70710677, 0.0, 0.70710677, 1.0, 1.0, 1.0, 1.0,
                    ],
                ],
            },
            Command::UploadTerrain {
                width: 2,
                height: 2,
                texels: vec![0xFF00_0102, 0xFF00_0304, 0xFF00_0506, 0xFF00_0708],
            },
            Command::UploadGrass {
                width: 2,
                height: 2,
                texels: vec![0xFF00_8080, 0xFF20_9080, 0xFF40_A080, 0xFF60_B080],
            },
            Command::SetProgram(Program::Dof),
            Command::FullscreenPass(Program::Dof),
            Command::SetProgram(Program::MotionBlur),
            Command::FullscreenPass(Program::MotionBlur),
            Command::SetProgram(Program::Velocity),
            Command::SetUniformVec4(Uniform::CameraDof, [2.0, 12.0, 1.0, 0.1]),
            Command::SetUniformVec4(Uniform::CameraMotion, [1.0, 28.0, 0.0, 20.0]),
            Command::SetUniformVec4(Uniform::CameraLens, [0.5, 0.2, 0.05, 0.0]),
            Command::SetUniformVec4(Uniform::CameraGrade, [0.001, 1.0, 1.6, 0.0]),
            Command::UploadGradingLut {
                size: 2,
                texels: vec![1, 2, 3, 4, 5, 6, 7, 8],
            },
            Command::UploadCloudDetail {
                size: 2,
                texels: vec![0x8080_8011, 2, 3, 4, 5, 6, 7, 8],
            },
            Command::ViewportRect {
                x: 1024,
                y: 0,
                width: 1024,
                height: 1024,
            },
            Command::SetUniformF32(Uniform::ShadowFrame, 7.0),
            Command::SetUniformMat4(Uniform::ShadowCascadeMat1, [1.0; 16]),
            Command::SetUniformMat4(Uniform::ShadowCascadeMat2, [2.0; 16]),
            Command::SetUniformVec4(Uniform::ShadowCascadeSplits, [3.9, 14.0, 40.0, 1.0]),
            Command::SetUniformVec4(Uniform::ShadowCascadeTexels, [0.004, 0.015, 0.06, 1024.0]),
            Command::SetUniformVec4(Uniform::ShadowCascadeDir, [0.0, 0.0, -1.0, 0.1]),
        ]
    }

    /// The probe atlas (opcode 24) is a width, a height and then exactly
    /// width × height × 4 floats. A 2 × 1 atlas with only one texel's
    /// worth of floats is a length error, not a half-filled texture.
    #[test]
    fn upload_probes_needs_every_texel() {
        let mut b = CommandBuffer::new();
        b.push_upload_probes(2, 1, &[0.0; 8]);
        let good = b.words().to_vec();
        assert!(matches!(
            CommandBuffer::decode(&good).unwrap()[0],
            Command::UploadProbes {
                width: 2,
                height: 1,
                ..
            }
        ));
        let short = [MAGIC, VERSION, 24 | (6 << 8), 2, 1, 0, 0, 0, 0];
        assert_eq!(
            CommandBuffer::decode(&short),
            Err(DecodeError::BadLength { op: 24, at: 2 })
        );
        let empty = [MAGIC, VERSION, 24 | (1 << 8), 2];
        assert_eq!(
            CommandBuffer::decode(&empty),
            Err(DecodeError::BadLength { op: 24, at: 2 })
        );
    }

    fn lights(n: usize) -> Vec<u32> {
        let mut b = CommandBuffer::new();
        b.push(&Command::SetLights(vec![[0.5; LIGHT_STRIDE]; n]));
        b.words().to_vec()
    }

    /// The PBR shader has room for exactly eight lights. Eight decode
    /// fine; a ninth is refused with an error that says how many there
    /// were, instead of the GPU silently dropping one and the room going
    /// mysteriously darker.
    #[test]
    fn eight_lights_decode_and_a_ninth_is_rejected() {
        let eight = CommandBuffer::decode(&lights(MAX_LIGHTS)).unwrap();
        assert!(matches!(&eight[0], Command::SetLights(l) if l.len() == 8));
        assert_eq!(
            CommandBuffer::decode(&lights(MAX_LIGHTS + 1)),
            Err(DecodeError::TooManyLights { count: 9, at: 2 })
        );
    }

    /// A light is always 16 floats; a payload that is not a whole number
    /// of lights is a length error.
    #[test]
    fn partial_light_is_a_length_error() {
        let mut w = lights(1);
        w.pop();
        w[2] = 13 | (15 << 8);
        assert_eq!(
            CommandBuffer::decode(&w),
            Err(DecodeError::BadLength { op: 13, at: 2 })
        );
    }

    fn encode(cs: &[Command]) -> CommandBuffer {
        let mut b = CommandBuffer::new();
        for c in cs {
            b.push(c);
        }
        b
    }

    /// Every command survives an encode and decode round trip unchanged.
    #[test]
    fn every_command_round_trips() {
        let cs = every_command();
        assert_eq!(CommandBuffer::decode(encode(&cs).words()), Ok(cs));
    }

    /// The header is the magic word then the version, and an empty buffer decodes to nothing.
    #[test]
    fn header_is_magic_then_version() {
        let b = CommandBuffer::new();
        assert_eq!(b.words(), &[MAGIC, VERSION]);
        assert_eq!(CommandBuffer::decode(b.words()), Ok(vec![]));
    }

    /// A short buffer, wrong magic or unknown version is rejected.
    #[test]
    fn bad_headers_are_rejected() {
        assert_eq!(
            CommandBuffer::decode(&[MAGIC]),
            Err(DecodeError::MissingHeader)
        );
        assert_eq!(
            CommandBuffer::decode(&[1, VERSION]),
            Err(DecodeError::BadMagic(1))
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, 9]),
            Err(DecodeError::UnsupportedVersion(9))
        );
    }

    /// An opcode this version does not define is an error naming the word.
    #[test]
    fn unknown_opcode_is_rejected() {
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 52]),
            Err(DecodeError::UnknownOp { op: 52, at: 2 })
        );
    }

    /// A payload length that does not fit the opcode is an error.
    #[test]
    fn wrong_payload_length_is_rejected() {
        let bind_two = 7 | (2 << 8);
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, bind_two, 1, 2]),
            Err(DecodeError::BadLength { op: 7, at: 2 })
        );
        let instanced_bad = 9 | (3 << 8);
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, instanced_bad, 1, 2, 3]),
            Err(DecodeError::BadLength { op: 9, at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 9]),
            Err(DecodeError::BadLength { op: 9, at: 2 })
        );
    }

    /// A payload that runs past the end of the buffer is truncated.
    #[test]
    fn truncated_payload_is_rejected() {
        let clear = 1 | (4 << 8);
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, clear, 0, 0]),
            Err(DecodeError::Truncated)
        );
    }

    /// Out-of-range program, uniform and blend values are rejected.
    /// Program 34 is the froxel air integrate pass, the last one; 35 does not exist.
    #[test]
    fn out_of_range_enum_values_are_rejected() {
        let bad = Err(DecodeError::BadValue { at: 2 });
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 16]),
            Ok(alloc::vec![Command::SetProgram(Program::Transmission)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 17]),
            Ok(alloc::vec![Command::SetProgram(Program::Sss)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 18]),
            Ok(alloc::vec![Command::SetProgram(Program::Clouds)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 19]),
            Ok(alloc::vec![Command::SetProgram(Program::CloudApply)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 20]),
            Ok(alloc::vec![Command::SetProgram(Program::CloudShadow)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 21]),
            Ok(alloc::vec![Command::SetProgram(Program::Terrain)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 22]),
            Ok(alloc::vec![Command::SetProgram(Program::InstancedXform)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 23]),
            Ok(alloc::vec![Command::SetProgram(Program::Impostor)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 24]),
            Ok(alloc::vec![Command::SetProgram(Program::Grass)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 25]),
            Ok(alloc::vec![Command::SetProgram(Program::Ocean)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 26]),
            Ok(alloc::vec![Command::SetProgram(Program::Dof)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 27]),
            Ok(alloc::vec![Command::SetProgram(Program::MotionBlur)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 28]),
            Ok(alloc::vec![Command::SetProgram(Program::Velocity)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 29]),
            Ok(alloc::vec![Command::SetProgram(Program::InstancedDepth)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 30]),
            Ok(alloc::vec![Command::SetProgram(Program::PbrSkinned)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 31]),
            Ok(alloc::vec![Command::SetProgram(Program::DepthSkinned)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 32]),
            Ok(alloc::vec![Command::SetProgram(Program::Glare)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 33]),
            Ok(alloc::vec![Command::SetProgram(Program::AirInject)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 34]),
            Ok(alloc::vec![Command::SetProgram(Program::AirIntegrate)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 3 | (1 << 8), 35]),
            bad
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 6 | (2 << 8), Uniform::COUNT, 0]),
            bad
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 10 | (1 << 8), 3]),
            bad
        );
    }

    /// Any nonzero depth word means true.
    #[test]
    fn depth_flags_treat_nonzero_as_true() {
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 11 | (2 << 8), 5, 0]),
            Ok(vec![Command::SetDepth {
                test: true,
                write: false
            }])
        );
    }

    /// BindTextures (opcode 14) carries exactly three texture ids: albedo,
    /// metal/rough, normal. The words decode back in that order, with
    /// 0xFFFF_FFFF meaning "no texture"; a payload of two words is a length
    /// error, not a guess at the missing slot.
    #[test]
    fn bind_textures_carries_three_ids() {
        let words = [MAGIC, VERSION, 14 | (3 << 8), 2, 0xFFFF_FFFF, 5];
        assert_eq!(
            CommandBuffer::decode(&words),
            Ok(vec![Command::BindTextures([2, 0xFFFF_FFFF, 5])])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 14 | (2 << 8), 2, 3]),
            Err(DecodeError::BadLength { op: 14, at: 2 })
        );
    }

    /// Uniform slot 11 is the texture repeat `u_uvScale`; slot 12 does not
    /// exist and is refused.
    #[test]
    fn uv_scale_is_uniform_eleven() {
        assert_eq!(uniform(11), Some(Uniform::UvScale));
        assert_eq!(uniform(Uniform::COUNT), None);
    }

    /// Opcode 12 used to be a bare `Bloom` flag. Post-processing is now a
    /// sequence of real passes, so 12 is retired: an old buffer that still
    /// carries it is refused loudly instead of silently drawing no bloom.
    #[test]
    fn retired_bloom_opcode_is_unknown() {
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 12]),
            Err(DecodeError::UnknownOp { op: 12, at: 2 })
        );
    }

    /// A render target's format word must name a known format (0 the
    /// scene, 1 a colour image, 2 a shadow map, 3 a shadow cube); format 4
    /// is refused, and so is a CreateTarget with only three of its four
    /// words.
    #[test]
    fn create_target_checks_format_and_length() {
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 15 | (4 << 8), 3, 64, 32, 1]),
            Ok(vec![Command::CreateTarget {
                id: 3,
                width: 64,
                height: 32,
                format: TargetFormat::Color
            }])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 15 | (4 << 8), 3, 64, 32, 3]),
            Ok(vec![Command::CreateTarget {
                id: 3,
                width: 64,
                height: 32,
                format: TargetFormat::ShadowCube
            }])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 15 | (4 << 8), 3, 64, 32, 4]),
            Ok(vec![Command::CreateTarget {
                id: 3,
                width: 64,
                height: 32,
                format: TargetFormat::GiScene
            }])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 15 | (4 << 8), 3, 64, 32, 5]),
            Err(DecodeError::BadValue { at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 15 | (3 << 8), 3, 64, 32]),
            Err(DecodeError::BadLength { op: 15, at: 2 })
        );
    }

    /// A full-screen pass may only name a full-screen program. Asking for
    /// the PBR mesh shader as a full-screen pass would draw nonsense, so
    /// the decoder refuses it; the tone-map program (7) is accepted.
    #[test]
    fn fullscreen_pass_refuses_mesh_programs() {
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 18 | (1 << 8), 7]),
            Ok(vec![Command::FullscreenPass(Program::Tonemap)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 18 | (1 << 8), 4]),
            Err(DecodeError::BadValue { at: 2 })
        );
    }

    /// Uniform slots 12 and 13 are the full-screen pass parameters and
    /// the PBR shader's "write linear light" switch.
    #[test]
    fn pass_and_linear_out_are_uniforms_twelve_and_thirteen() {
        assert_eq!(uniform(12), Some(Uniform::Pass));
        assert_eq!(uniform(13), Some(Uniform::LinearOut));
    }

    /// The shadow uniforms follow: four matrices (14–17), four parameter
    /// sets (18–21), one per shadow slot, then the light a depth pass
    /// measures from (22). TAA's reprojection matrix is 23.
    #[test]
    fn shadow_uniforms_are_fourteen_to_twenty_two() {
        assert_eq!(uniform(14), Some(Uniform::shadow_mat(0)));
        assert_eq!(uniform(17), Some(Uniform::shadow_mat(3)));
        assert_eq!(uniform(18), Some(Uniform::shadow_params(0)));
        assert_eq!(uniform(21), Some(Uniform::shadow_params(3)));
        assert_eq!(uniform(22), Some(Uniform::ShadowLight));
        assert_eq!(uniform(23), Some(Uniform::Reproject));
    }

    /// The light-in-the-air uniforms: the clip-to-world matrix the air
    /// pass turns pixels into rays with (24), the medium (25), the froxel
    /// grid (26), then two density boxes as min/max pairs (27–30).
    #[test]
    fn air_uniforms_are_twenty_four_to_thirty() {
        assert_eq!(uniform(24), Some(Uniform::InvViewProj));
        assert_eq!(uniform(25), Some(Uniform::AirMedium));
        assert_eq!(uniform(26), Some(Uniform::AirGrid));
        assert_eq!(uniform(27), Some(Uniform::AirVolume0Min));
        assert_eq!(uniform(30), Some(Uniform::AirVolume1Max));
    }

    /// The night-vision stage's parameters (1 / exposure and pixels per
    /// degree) take slot 31, straight after the air's last density box.
    #[test]
    fn vision_uniform_is_slot_thirty_one() {
        assert_eq!(uniform(31), Some(Uniform::Vision));
    }

    /// The indirect light uniforms sit at 32..=35, volumetric attenuation sits
    /// at 36, layered surface uniforms `u_coat` (37) and `u_sheen` (38) follow,
    /// spectral Fresnel / thin-film control `u_film` sits at 39, subsurface
    /// scattering `u_subsurface` sits at 40, and parallax occlusion mapping
    /// `u_parallax` sits at 41. Slots continue contiguously through 129
    /// (`u_spectralHi`); slot 130 (`Uniform::COUNT`) does not exist.
    #[test]
    fn gi_uniforms_are_thirty_two_to_thirty_five() {
        assert_eq!(uniform(32), Some(Uniform::ProbeOrigin));
        assert_eq!(uniform(33), Some(Uniform::ProbeSpacing));
        assert_eq!(uniform(34), Some(Uniform::ProbeCounts));
        assert_eq!(uniform(35), Some(Uniform::Gi));
        assert_eq!(uniform(36), Some(Uniform::Volume));
        assert_eq!(uniform(37), Some(Uniform::Coat));
        assert_eq!(uniform(38), Some(Uniform::Sheen));
        assert_eq!(uniform(39), Some(Uniform::Film));
        assert_eq!(uniform(40), Some(Uniform::Subsurface));
        assert_eq!(uniform(41), Some(Uniform::Parallax));
        assert_eq!(uniform(42), Some(Uniform::CloudLayer));
        assert_eq!(uniform(43), Some(Uniform::CloudWind));
        assert_eq!(uniform(44), Some(Uniform::CloudSun));
        assert_eq!(uniform(45), Some(Uniform::CloudLight));
        assert_eq!(uniform(46), Some(Uniform::CloudSky));
        assert_eq!(uniform(47), Some(Uniform::CloudShadow));
        assert_eq!(uniform(48), Some(Uniform::TerrainRing));
        assert_eq!(uniform(49), Some(Uniform::TerrainAtlas));
        assert_eq!(uniform(50), Some(Uniform::TerrainHeight));
        assert_eq!(uniform(51), Some(Uniform::AtmosRayleigh));
        assert_eq!(uniform(52), Some(Uniform::AtmosAerosol));
        assert_eq!(uniform(53), Some(Uniform::AtmosScale));
        assert_eq!(uniform(54), Some(Uniform::AtmosSun));
        assert_eq!(uniform(55), Some(Uniform::AtmosSunColor));
        assert_eq!(uniform(56), Some(Uniform::AtmosSkyColor));
        assert_eq!(uniform(57), Some(Uniform::Impostor));
        assert_eq!(uniform(58), Some(Uniform::TransmissionDiffuse));
        assert_eq!(uniform(59), Some(Uniform::GrassBounds));
        assert_eq!(uniform(60), Some(Uniform::GrassParams));
        assert_eq!(uniform(61), Some(Uniform::Snow));
        assert_eq!(uniform(62), Some(Uniform::OceanCascade));
        assert_eq!(uniform(63), Some(Uniform::OceanScale));
        assert_eq!(uniform(64), Some(Uniform::OceanWater));
        assert_eq!(uniform(65), Some(Uniform::SkySh0));
        assert_eq!(uniform(66), Some(Uniform::SkySh1));
        assert_eq!(uniform(67), Some(Uniform::SkySh2));
        assert_eq!(uniform(68), Some(Uniform::SkySh3));
        assert_eq!(uniform(69), Some(Uniform::SkySh4));
        assert_eq!(uniform(70), Some(Uniform::SkySh5));
        assert_eq!(uniform(71), Some(Uniform::SkySh6));
        assert_eq!(uniform(72), Some(Uniform::SkyIblParams));
        assert_eq!(uniform(73), Some(Uniform::LightLutParams));
        assert_eq!(uniform(74), Some(Uniform::ContactShadow));
        assert_eq!(uniform(75), Some(Uniform::CameraDof));
        assert_eq!(uniform(76), Some(Uniform::CameraMotion));
        assert_eq!(uniform(77), Some(Uniform::CameraLens));
        assert_eq!(uniform(78), Some(Uniform::CameraGrade));
        assert_eq!(uniform(79), Some(Uniform::Triplanar));
        assert_eq!(uniform(80), Some(Uniform::ShadowFrame));
        assert_eq!(uniform(81), Some(Uniform::ShadowCascadeMat1));
        assert_eq!(uniform(82), Some(Uniform::ShadowCascadeMat2));
        assert_eq!(uniform(83), Some(Uniform::ShadowCascadeSplits));
        assert_eq!(uniform(84), Some(Uniform::ShadowCascadeTexels));
        assert_eq!(uniform(85), Some(Uniform::ShadowCascadeDir));
        assert_eq!(uniform(86), Some(Uniform::BakedParams));
        assert_eq!(uniform(100), Some(Uniform::BakedWeight7));
        assert_eq!(uniform(101), Some(Uniform::CloudCoverage));
        assert_eq!(uniform(102), Some(Uniform::SurfaceDetail));
        assert_eq!(uniform(103), Some(Uniform::ReflProbeParams));
        assert_eq!(uniform(115), Some(Uniform::ReflProbeMax3));
        assert_eq!(uniform(116), Some(Uniform::WeatherSurface));
        assert_eq!(uniform(117), Some(Uniform::WeatherSnow));
        assert_eq!(uniform(118), Some(Uniform::WeatherAnim));
        assert_eq!(uniform(119), Some(Uniform::GlassRain));
        assert_eq!(uniform(120), Some(Uniform::Foliage));
        assert_eq!(uniform(121), Some(Uniform::LodFade));
        assert_eq!(uniform(122), Some(Uniform::CameraGlare));
        assert_eq!(uniform(123), Some(Uniform::AirFroxel));
        assert_eq!(uniform(124), Some(Uniform::AirTemporal));
        assert_eq!(uniform(125), Some(Uniform::CausticMap));
        assert_eq!(uniform(126), Some(Uniform::WearBare));
        assert_eq!(uniform(127), Some(Uniform::WearTint));
        assert_eq!(uniform(128), Some(Uniform::SpectralLo));
        assert_eq!(uniform(129), Some(Uniform::SpectralHi));
        assert_eq!(uniform(130), None);
        assert_eq!(Uniform::COUNT, 130);
    }

    /// SetLightSpectra (opcode 51) roundtrips for 0..=MAX_LIGHTS entries and
    /// rejects partial band payloads or more than MAX_LIGHTS entries.
    #[test]
    fn set_light_spectra_roundtrips_and_rejects_invalid_payloads() {
        let mut buf = CommandBuffer::new();
        let s0 = [0.1f32, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
        let s1 = [0.8f32, 0.7, 0.6, 0.5, 0.4, 0.3, 0.2, 0.1];
        buf.push(&Command::SetLightSpectra(vec![s0, s1]));
        buf.push(&Command::SetLightSpectra(vec![]));
        buf.push(&Command::SetUniformVec4(
            Uniform::SpectralLo,
            [0.1, 0.2, 0.3, 0.4],
        ));
        buf.push(&Command::SetUniformVec4(
            Uniform::SpectralHi,
            [0.5, 0.6, 0.7, 0.8],
        ));
        let decoded = CommandBuffer::decode(buf.words()).expect("decode light spectra");
        assert_eq!(
            decoded,
            vec![
                Command::SetLightSpectra(vec![s0, s1]),
                Command::SetLightSpectra(vec![]),
                Command::SetUniformVec4(Uniform::SpectralLo, [0.1, 0.2, 0.3, 0.4]),
                Command::SetUniformVec4(Uniform::SpectralHi, [0.5, 0.6, 0.7, 0.8]),
            ]
        );

        let partial = [MAGIC, VERSION, 51 | (5 << 8), 0, 0, 0, 0, 0];
        assert_eq!(
            CommandBuffer::decode(&partial),
            Err(DecodeError::BadLength { op: 51, at: 2 })
        );

        let mut too_many = vec![
            MAGIC,
            VERSION,
            51 | (((MAX_LIGHTS + 1) * LIGHT_SPECTRAL_STRIDE) as u32) << 8,
        ];
        too_many.resize(too_many.len() + (MAX_LIGHTS + 1) * LIGHT_SPECTRAL_STRIDE, 0);
        assert_eq!(
            CommandBuffer::decode(&too_many),
            Err(DecodeError::TooManyLights {
                count: MAX_LIGHTS + 1,
                at: 2,
            })
        );
    }

    /// BuildCausticMap (opcode 48) and BindCausticMap (opcode 49) roundtrip cleanly
    /// and reject wrong payload lengths.
    #[cfg(feature = "caustics")]
    #[test]
    fn caustic_map_opcodes_roundtrip_and_reject_bad_length() {
        let mut buf = CommandBuffer::new();
        let frame_mat = [
            1.0f32, 0.0, 0.0, -0.5, 0.0, 1.0, 0.0, -0.5, 0.0, 1.0, 0.0, 3.0, 1.0, 512.0, 2.0, 2.0,
        ];
        buf.push_build_caustic_map(31, 512, 1, 0, 0x1122_3344_5566_7788, &frame_mat);
        buf.push_bind_caustic_map(31, 0);
        buf.push_bind_caustic_map(31, 1);
        let decoded = CommandBuffer::decode(buf.words()).expect("caustic commands decode");
        assert_eq!(decoded.len(), 3);
        assert_eq!(
            decoded[0],
            Command::BuildCausticMap {
                target: 31,
                resolution: 512,
                photons_per_texel: 1,
                seed: 0,
                revision: 0x1122_3344_5566_7788,
                frame_mat: alloc::boxed::Box::new(frame_mat),
            }
        );
        assert_eq!(
            decoded[1],
            Command::BindCausticMap {
                target: 31,
                slot: 0
            }
        );
        assert_eq!(
            decoded[2],
            Command::BindCausticMap {
                target: 31,
                slot: 1
            }
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 48 | (2 << 8), 0, 0]),
            Err(DecodeError::BadLength { op: 48, at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 49 | (1 << 8), 0]),
            Err(DecodeError::BadLength { op: 49, at: 2 })
        );
    }

    /// BindFresnelLut (opcode 27) carries one texture id word and rejects
    /// empty or extra-word payloads.
    #[test]
    fn bind_fresnel_lut_decodes_and_rejects_bad_length() {
        let mut buf = CommandBuffer::new();
        buf.push(&Command::BindFresnelLut(7));
        assert_eq!(
            CommandBuffer::decode(buf.words()),
            Ok(vec![Command::BindFresnelLut(7)])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 27]),
            Err(DecodeError::BadLength { op: 27, at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 27 | (2 << 8), 1, 2]),
            Err(DecodeError::BadLength { op: 27, at: 2 })
        );
    }

    /// A cube map has six faces and a frame has four shadow slots: face 6
    /// or slot 4 would draw into, or read from, memory that is not there,
    /// so they are refused.
    #[test]
    fn cube_faces_and_shadow_slots_are_range_checked() {
        let face = |f: u32| CommandBuffer::decode(&[MAGIC, VERSION, 19 | (2 << 8), 16, f]);
        assert_eq!(
            face(5),
            Ok(vec![Command::BindCubeFace {
                target: 16,
                face: 5
            }])
        );
        assert_eq!(face(6), Err(DecodeError::BadValue { at: 2 }));
        let slot = |s: u32| CommandBuffer::decode(&[MAGIC, VERSION, 20 | (2 << 8), s, 16]);
        assert!(slot(3).is_ok());
        assert_eq!(slot(4), Err(DecodeError::BadValue { at: 2 }));
    }

    /// A deforming mesh's new vertices travel as UpdateMesh (opcode 21):
    /// the mesh id, then the floats bit for bit. Encoding the command and
    /// encoding straight from a slice with `push_update_mesh` give the same
    /// words, and decoding either gives the command back unchanged.
    #[test]
    fn update_mesh_round_trips_from_either_encoder() {
        let vertices = vec![0.5, -1.25, 2.0, 0.0, 1.0, 0.0, 3.0, 4.0, 5.0, 0.6, 0.8, 0.0];
        let cmd = Command::UpdateMesh {
            mesh: 9,
            vertices: vertices.clone(),
        };
        let mut a = CommandBuffer::new();
        a.push(&cmd);
        let mut b = CommandBuffer::new();
        b.push_update_mesh(9, &vertices);
        assert_eq!(a.words(), b.words());
        assert_eq!(CommandBuffer::decode(a.words()), Ok(vec![cmd]));
    }

    /// A vertex is six floats (position and normal), so an UpdateMesh
    /// payload must be a mesh id plus a whole number of vertices. Seven
    /// floats, or no mesh id at all, is a length error rather than a
    /// half-drawn surface.
    #[test]
    fn update_mesh_with_partial_vertex_is_a_length_error() {
        let header = |n: u32| 21 | (n << 8);
        let mut words = vec![MAGIC, VERSION, header(8), 3];
        words.extend([0u32; 7]);
        assert_eq!(
            CommandBuffer::decode(&words),
            Err(DecodeError::BadLength { op: 21, at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(0)]),
            Err(DecodeError::BadLength { op: 21, at: 2 })
        );
    }

    /// Unknown opcodes, invalid render-target formats, and malformed probe
    /// uploads are rejected with the matching `DecodeError` variant.
    #[test]
    fn decode_rejects_unknown_op_bad_target_format_and_bad_probe_length() {
        let header = |op: u32, n: u32| op | (n << 8);
        // Unknown opcode 99.
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(99, 0)]),
            Err(DecodeError::UnknownOp { op: 99, at: 2 })
        );
        // CreateTarget (op 15) with unknown format code 99.
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(15, 4), 1, 64, 64, 99]),
            Err(DecodeError::BadValue { at: 2 })
        );
        // UploadProbes (op 24) with too few words (missing width/height) and mismatched texel count.
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(24, 1), 4]),
            Err(DecodeError::BadLength { op: 24, at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(24, 4), 2, 2, 0, 0]),
            Err(DecodeError::BadLength { op: 24, at: 2 })
        );
        // BindTarget(SCREEN) decodes to None; BindVolume and BindProjector round-trip ids.
        assert_eq!(
            CommandBuffer::decode(&[
                MAGIC,
                VERSION,
                header(16, 1),
                SCREEN,
                header(22, 1),
                7,
                header(23, 1),
                11,
                header(26, 1),
                3,
            ]),
            Ok(vec![
                Command::BindTarget(None),
                Command::BindVolume(7),
                Command::BindProjector(11),
                Command::BindLut(3),
            ])
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(26, 0)]),
            Err(DecodeError::BadLength { op: 26, at: 2 })
        );
    }

    /// Transmission program (16), volume/attenuation uniform (36), and SetCull
    /// (opcode 25) round-trip cleanly; invalid cull modes and wrong lengths fail.
    #[test]
    fn transmission_program_uniform_and_cull_round_trip() {
        let cmds = vec![
            Command::SetProgram(Program::Transmission),
            Command::SetUniformVec4(Uniform::Volume, [1.0, 2.0, 3.0, 1.5]),
            Command::SetCull(Cull::Back),
            Command::SetCull(Cull::Front),
            Command::SetCull(Cull::Off),
        ];
        let mut buf = CommandBuffer::new();
        for c in &cmds {
            buf.push(c);
        }
        assert_eq!(CommandBuffer::decode(buf.words()), Ok(cmds));
        assert!(!Program::Transmission.is_fullscreen());
        // Bad cull mode 3 and wrong length 0 are rejected.
        let header = |op: u32, n: u32| op | (n << 8);
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(25, 1), 3]),
            Err(DecodeError::BadValue { at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(25, 0)]),
            Err(DecodeError::BadLength { op: 25, at: 2 })
        );
    }

    /// `BindHeightMap` (opcode 28) and `Uniform::Parallax` (slot 41, scalar `f32`)
    /// round-trip through the command buffer, and wrong payload lengths are rejected.
    #[test]
    fn bind_height_map_and_parallax_uniform_round_trip() {
        let cmds = vec![
            Command::BindHeightMap(6),
            Command::SetUniformF32(Uniform::Parallax, 0.04),
        ];
        let mut buf = CommandBuffer::new();
        for c in &cmds {
            buf.push(c);
        }
        assert_eq!(CommandBuffer::decode(buf.words()), Ok(cmds));
        let header = |op: u32, n: u32| op | (n << 8);
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(28, 0)]),
            Err(DecodeError::BadLength { op: 28, at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(28, 2), 1, 2]),
            Err(DecodeError::BadLength { op: 28, at: 2 })
        );
    }

    /// Every `Program` id in `0..=34` and every `Uniform` id in `0..=129`
    /// decodes contiguously with exact round-trip discriminants, and
    /// `Program::is_fullscreen()` matches the 17 fullscreen pass ids.
    #[test]
    fn all_programs_and_uniforms_are_contiguous_and_fullscreen_set_is_exact() {
        let mut fullscreen_ids = Vec::new();
        let mut buf = CommandBuffer::new();
        let mut expected = Vec::new();
        for id in 0..=34u32 {
            let p = program(id).expect("contiguous program id");
            assert_eq!(p as u32, id);
            buf.push(&Command::SetProgram(p));
            expected.push(Command::SetProgram(p));
            if p.is_fullscreen() {
                fullscreen_ids.push(id);
                buf.push(&Command::FullscreenPass(p));
                expected.push(Command::FullscreenPass(p));
            }
        }
        assert_eq!(program(35), None);
        assert_eq!(
            fullscreen_ids,
            vec![5, 6, 7, 9, 10, 11, 14, 15, 17, 18, 19, 20, 26, 27, 32, 33, 34]
        );
        assert_eq!(CommandBuffer::decode(buf.words()), Ok(expected));

        for id in 0..Uniform::COUNT {
            let u = uniform(id).expect("contiguous uniform id");
            assert_eq!(u as u32, id);
        }
        assert_eq!(uniform(Uniform::COUNT), None);
        assert_eq!(Uniform::COUNT, 130);
    }

    /// `BindCloudShadow` (opcode 29) and cloud uniform slots round-trip through
    /// the command buffer, and wrong payload lengths are rejected.
    #[test]
    fn bind_cloud_shadow_and_cloud_programs_round_trip() {
        let cmds = vec![
            Command::BindCloudShadow(34),
            Command::SetProgram(Program::Clouds),
            Command::FullscreenPass(Program::CloudShadow),
            Command::SetUniformVec4(Uniform::CloudLayer, [1250.0, 2850.0, 0.5, 2.0]),
        ];
        let mut buf = CommandBuffer::new();
        for c in &cmds {
            buf.push(c);
        }
        assert_eq!(CommandBuffer::decode(buf.words()), Ok(cmds));
        let header = |op: u32, n: u32| op | (n << 8);
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(29, 0)]),
            Err(DecodeError::BadLength { op: 29, at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(29, 2), 1, 2]),
            Err(DecodeError::BadLength { op: 29, at: 2 })
        );
    }

    /// `DrawInstancedTransforms` (opcode 30) and `UploadTerrain` (opcode 31)
    /// reject malformed payload lengths and round-trip valid payloads.
    #[test]
    fn instanced_transforms_and_upload_terrain_validate_lengths() {
        let header = |op: u32, n: u32| op | (n << 8);
        // Op 30: needs 1 + k * 12 words.
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(30, 0)]),
            Err(DecodeError::BadLength { op: 30, at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(30, 5), 12, 0, 0, 0, 0]),
            Err(DecodeError::BadLength { op: 30, at: 2 })
        );
        // Op 31: needs 2 + width * height words.
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(31, 1), 2]),
            Err(DecodeError::BadLength { op: 31, at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(31, 5), 2, 2, 1, 2, 3]),
            Err(DecodeError::BadLength { op: 31, at: 2 })
        );
        // Op 32: needs 2 + width * height words.
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(32, 1), 2]),
            Err(DecodeError::BadLength { op: 32, at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(32, 5), 2, 2, 1, 2, 3]),
            Err(DecodeError::BadLength { op: 32, at: 2 })
        );
        // Op 35: needs 1 + size^3 words.
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(35, 0)]),
            Err(DecodeError::BadLength { op: 35, at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(35, 5), 2, 1, 2, 3, 4]),
            Err(DecodeError::BadLength { op: 35, at: 2 })
        );
        // Op 37: BindShadowLayer needs target + layer (0..4).
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(37, 1), 20]),
            Err(DecodeError::BadLength { op: 37, at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(37, 2), 20, 4]),
            Err(DecodeError::BadValue { at: 2 })
        );
    }

    /// `UploadSkyIbl` (opcode 33), `UploadLightLut` (opcode 34), and the sky
    /// IBL / lighting LUT / contact-shadow uniform slots round-trip through
    /// the command buffer and reject malformed payload lengths.
    #[test]
    fn upload_sky_ibl_and_light_lut_round_trip_and_validate_lengths() {
        let cmds = vec![
            Command::UploadSkyIbl {
                width: 2,
                height: 1,
                texels: vec![1.0, 2.0, 3.0, 1.0, 4.0, 5.0, 6.0, 1.0],
            },
            Command::UploadLightLut {
                width: 1,
                height: 2,
                texels: vec![0.5, 0.25, 0.75, 1.0, 1.0, 0.0, 0.0, 1.0],
            },
            Command::SetUniformVec4(Uniform::SkySh0, [0.1, 0.2, 0.3, 0.4]),
            Command::SetUniformVec4(Uniform::SkySh6, [0.5, 0.6, 0.7, 1.0]),
            Command::SetUniformVec4(Uniform::SkyIblParams, [5.0, 32.0, 34.0, 1.0]),
            Command::SetUniformVec4(Uniform::LightLutParams, [16.0, 18.0, 2.0, 1.0]),
            Command::SetUniformVec4(Uniform::ContactShadow, [0.25, 0.06, 0.85, 1.0]),
        ];
        let mut buf = CommandBuffer::new();
        for c in &cmds {
            buf.push(c);
        }
        assert_eq!(CommandBuffer::decode(buf.words()), Ok(cmds));

        let header = |op: u32, n: u32| op | (n << 8);
        for op in [33u32, 34u32] {
            assert_eq!(
                CommandBuffer::decode(&[MAGIC, VERSION, header(op, 1), 2]),
                Err(DecodeError::BadLength { op, at: 2 })
            );
            assert_eq!(
                CommandBuffer::decode(&[MAGIC, VERSION, header(op, 5), 2, 1, 0, 0, 0]),
                Err(DecodeError::BadLength { op, at: 2 })
            );
        }
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(36, 3), 0, 0, 1024]),
            Err(DecodeError::BadLength { op: 36, at: 2 })
        );
    }

    /// `Command::UploadTexture` (opcode 41) round-trips rectangular sRGB and
    /// linear RGBA8 payloads via `decode_upload_texture` and leaves the stream
    /// aligned for subsequent commands.
    #[test]
    fn upload_texture_round_trips_srgb_and_linear_pixels() {
        let pixels_2x3: Vec<u8> = (0..24u8).map(|i| i.wrapping_mul(11)).collect();
        let cmds = vec![
            Command::UploadTexture {
                id: 5,
                width: 2,
                height: 3,
                srgb: true,
                pixels: pixels_2x3,
            },
            Command::UploadTexture {
                id: 6,
                width: 1,
                height: 1,
                srgb: false,
                pixels: vec![128, 129, 255, 255],
            },
            Command::BindTextures([5, 6, crate::NO_TEXTURE]),
        ];
        let mut buf = CommandBuffer::new();
        for c in &cmds {
            buf.push(c);
        }
        assert_eq!(CommandBuffer::decode(buf.words()), Ok(cmds));
    }

    /// `decode_upload_texture` rejects truncated headers, zero dimensions,
    /// mismatched texel counts, overflowing dimensions, and `srgb > 1`.
    #[test]
    fn upload_texture_rejects_bad_lengths_zero_dims_overflow_and_bad_srgb() {
        let header = |n: u32| 41 | (n << 8);
        // Header shorter than 4 words.
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(0)]),
            Err(DecodeError::BadLength { op: 41, at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(3), 0, 1, 1]),
            Err(DecodeError::BadLength { op: 41, at: 2 })
        );
        // Zero width or zero height.
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(4), 0, 0, 1, 1]),
            Err(DecodeError::BadLength { op: 41, at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(4), 0, 1, 0, 0]),
            Err(DecodeError::BadLength { op: 41, at: 2 })
        );
        // Texel count too short or too long.
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(5), 0, 2, 1, 1, 0xff00_00ff]),
            Err(DecodeError::BadLength { op: 41, at: 2 })
        );
        assert_eq!(
            CommandBuffer::decode(&[
                MAGIC,
                VERSION,
                header(7),
                0,
                2,
                1,
                0,
                0x0102_0304,
                0x0506_0708,
                0x090a_0b0c,
            ]),
            Err(DecodeError::BadLength { op: 41, at: 2 })
        );
        // Overflowing width * height.
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(4), 0, u32::MAX, u32::MAX, 0]),
            Err(DecodeError::BadLength { op: 41, at: 2 })
        );
        // Invalid srgb flag (> 1).
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, header(5), 0, 1, 1, 2, 0xff00_00ff]),
            Err(DecodeError::BadValue { at: 2 })
        );
        assert_eq!(
            decode_upload_texture(&[0, 1, 1, u32::MAX, 0], 10),
            Err(DecodeError::BadValue { at: 10 })
        );
    }

    /// Opcodes 43–47 (`BeginSegment`, `EndSegment`, `ReplaySegment`,
    /// `CullSegment`, `DrawBounds`) round-trip bit-identically and reject
    /// malformed payload lengths.
    #[test]
    fn static_segment_and_cull_opcodes_roundtrip_and_reject_bad_lengths() {
        let planes = [
            [1.0, 0.0, 0.0, 2.5],
            [-1.0, 0.0, 0.0, 2.5],
            [0.0, 1.0, 0.0, 1.5],
            [0.0, -1.0, 0.0, 3.0],
            [0.0, 0.0, 1.0, 0.1],
            [0.0, 0.0, -1.0, 50.0],
        ];
        let hash = 0x1234_5678_9abc_def0u64;
        let cmds = vec![
            Command::CullSegment {
                id: 7,
                planes: alloc::boxed::Box::new(planes),
            },
            Command::BeginSegment { id: 7, hash },
            Command::DrawBounds {
                min: [-1.5, 0.0, -2.25],
                max: [1.5, 2.75, 2.25],
            },
            Command::DrawIndexed {
                count: 36,
                first: 0,
            },
            Command::EndSegment,
            Command::ReplaySegment { id: 7, hash },
        ];
        let mut buf = CommandBuffer::new();
        for c in &cmds {
            buf.push(c);
        }
        assert_eq!(CommandBuffer::decode(buf.words()), Ok(cmds));

        // Direct push helpers match Command::push word-for-word.
        let mut direct = CommandBuffer::new();
        direct.push_cull_segment(7, &planes);
        direct.push_begin_segment(7, hash);
        direct.push_draw_bounds([-1.5, 0.0, -2.25], [1.5, 2.75, 2.25]);
        direct.push_op2(8, 36, 0);
        direct.push_end_segment();
        direct.push_replay_segment(7, hash);
        assert_eq!(direct.words(), buf.words());

        // Malformed lengths are refused for every new opcode.
        for &(op, bad_len) in &[(43u32, 2u32), (44, 1), (45, 4), (46, 24), (47, 5)] {
            let mut bad = vec![MAGIC, VERSION, op | (bad_len << 8)];
            bad.extend(core::iter::repeat_n(0u32, bad_len as usize));
            assert_eq!(
                CommandBuffer::decode(&bad),
                Err(DecodeError::BadLength { op, at: 2 })
            );
        }
    }

    /// Opcode 50 (`ReplaceMesh`) round-trips variable vertex and index counts,
    /// matches `push_replace_mesh` word-for-word, and rejects malformed payloads.
    #[test]
    fn replace_mesh_roundtrips_and_rejects_bad_lengths() {
        let verts = vec![
            0.0, 0.0, 0.0, 0.0, 1.0, 0.0, // v0
            1.0, 0.0, 0.0, 0.0, 1.0, 0.0, // v1
            0.0, 0.0, 1.0, 0.0, 1.0, 0.0, // v2
        ];
        let indices = vec![0u32, 1, 2];
        let cmds = vec![
            Command::ReplaceMesh {
                mesh: 3,
                vertices: verts.clone(),
                indices: indices.clone(),
            },
            Command::ReplaceMesh {
                mesh: 4,
                vertices: vec![],
                indices: vec![],
            },
        ];
        let mut buf = CommandBuffer::new();
        for c in &cmds {
            buf.push(c);
        }
        assert_eq!(CommandBuffer::decode(buf.words()), Ok(cmds));

        let mut direct = CommandBuffer::new();
        direct.push_replace_mesh(3, &verts, &indices);
        direct.push_replace_mesh(4, &[], &[]);
        assert_eq!(direct.words(), buf.words());

        // Fewer than 2 header words.
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 50 | (1 << 8), 3]),
            Err(DecodeError::BadLength { op: 50, at: 2 })
        );
        // Vertex float count not a multiple of VERTEX_STRIDE (6).
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 50 | (5 << 8), 3, 3, 0, 0, 0]),
            Err(DecodeError::BadLength { op: 50, at: 2 })
        );
        // Declared vertex float count exceeds payload length.
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 50 | (2 << 8), 3, 6]),
            Err(DecodeError::BadLength { op: 50, at: 2 })
        );
        // Trailing index count not a multiple of 3.
        assert_eq!(
            CommandBuffer::decode(&[MAGIC, VERSION, 50 | (4 << 8), 3, 0, 0, 1]),
            Err(DecodeError::BadLength { op: 50, at: 2 })
        );
    }
}
