//! The draw-command buffer: one frame as a flat stream of `u32` words.
//!
//! ## Byte layout (version 1)
//!
//! Little-endian `u32` words (`f32` values are stored as their bit pattern):
//!
//! ```text
//! word 0      MAGIC   0x4352_4253  ("SBRC" read as bytes)
//! word 1      VERSION 1
//! then, per command:
//!   header    opcode | (payload_words << 8)
//!   payload   payload_words words, layout per opcode below
//! ```
//!
//! | op | command          | payload                                   |
//! |----|------------------|-------------------------------------------|
//! | 1  | `Clear`          | r g b a (`f32`)                           |
//! | 2  | `Viewport`       | width height (`u32`)                      |
//! | 3  | `SetProgram`     | program (`u32`, see [`Program`])          |
//! | 4  | `SetUniformMat4` | slot (`u32`), 16 × `f32` column-major      |
//! | 5  | `SetUniformVec4` | slot (`u32`), 4 × `f32`                    |
//! | 6  | `SetUniformF32`  | slot (`u32`), `f32`                        |
//! | 7  | `BindMesh`       | mesh id (`u32`)                           |
//! | 8  | `DrawIndexed`    | index count, first index (`u32`)          |
//! | 9  | `DrawInstanced`  | index count (`u32`), then 3 × `f32` per instance offset |
//! | 10 | `SetBlend`       | mode (`u32`, see [`Blend`])               |
//! | 11 | `SetDepth`       | test (`0`/`1`), write (`0`/`1`)           |
//! | 12 | `Bloom`          | none: this frame's glow spreads into its surroundings |
//! | 13 | `SetLights`      | `n × 16` `f32`, `n ≤ 8`: one packed light each (see [`Command::SetLights`]) |
//! | 14 | `BindTextures`   | albedo, metal/rough, normal texture ids (`u32`, `0xFFFF_FFFF` = none) |
//!
//! A decoder must reject a wrong magic, an unknown version and an unknown
//! opcode rather than guess; the payload length lets it skip nothing
//! silently. `site/js/webgl2-executor.js` is the reference consumer.

use alloc::vec::Vec;

/// First word of every buffer.
pub const MAGIC: u32 = 0x4352_4253;
/// The layout version this crate writes and reads.
pub const VERSION: u32 = 1;

/// The built-in shader programs, by id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Program {
    /// Flat colour.
    Unlit = 0,
    /// Lambert + Blinn-Phong + emissive.
    Lit = 1,
    /// Additive view-facing halo.
    Glow = 2,
    /// Instanced self-lit particles.
    Instanced = 3,
    /// Physically based: GGX specular + Lambert diffuse under real-unit
    /// lights ([`crate::brdf`]).
    Pbr = 4,
}

/// Uniform slots. A backend maps each slot to a named uniform
/// (`u_viewProj`, `u_model`, …) in whatever program is bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Uniform {
    /// `mat4 u_viewProj`: world → clip.
    ViewProj = 0,
    /// `mat4 u_model`: model → world.
    Model = 1,
    /// `vec4 u_color`: RGB + alpha.
    Color = 2,
    /// `vec4 u_lightDir`: direction toward the light (w unused).
    LightDir = 3,
    /// `vec4 u_lightColor`: RGB + ambient fraction in w.
    LightColor = 4,
    /// `vec4 u_eye`: camera position (w unused).
    Eye = 5,
    /// `float u_emissive`.
    Emissive = 6,
    /// `float u_scale`: instance mesh scale.
    Scale = 7,
    /// `vec4 u_surface`: PBR roughness, metallic (z, w unused).
    Surface = 8,
    /// `float u_exposure`: luminance (cd/m²) → pixel value multiplier.
    Exposure = 9,
    /// `float u_ambient`: even all-around illuminance, lux.
    Ambient = 10,
    /// `vec4 u_uvScale`: texture repeats along u and v, normal-map
    /// strength (w unused).
    UvScale = 11,
}

impl Uniform {
    /// Number of slots.
    pub const COUNT: u32 = 12;
}

/// `f32`s per light in [`Command::SetLights`].
pub const LIGHT_STRIDE: usize = 16;

/// How fragments combine with what is already drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Blend {
    /// Overwrite.
    Off = 0,
    /// `src·α + dst·(1 − α)`: glass.
    Alpha = 1,
    /// `src·α + dst`: light adding up.
    Additive = 2,
}

/// One decoded command.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Clear colour and depth.
    Clear([f32; 4]),
    /// Set the viewport, in pixels.
    Viewport(u32, u32),
    /// Bind a built-in program.
    SetProgram(Program),
    /// Set a `mat4` uniform.
    SetUniformMat4(Uniform, [f32; 16]),
    /// Set a `vec4` uniform.
    SetUniformVec4(Uniform, [f32; 4]),
    /// Set a `float` uniform.
    SetUniformF32(Uniform, f32),
    /// Bind a mesh's vertex and index buffers.
    BindMesh(u32),
    /// Draw `count` indices starting at `first`.
    DrawIndexed {
        /// Indices to draw.
        count: u32,
        /// First index.
        first: u32,
    },
    /// Draw the bound mesh once per offset.
    DrawInstanced {
        /// Indices per instance.
        count: u32,
        /// Per-instance world offsets.
        offsets: Vec<[f32; 3]>,
    },
    /// Set the blend mode.
    SetBlend(Blend),
    /// Enable/disable depth testing and depth writes.
    SetDepth {
        /// Depth test on.
        test: bool,
        /// Depth writes on.
        write: bool,
    },
    /// Render this whole frame with bloom: the light of glowing surfaces is
    /// blurred and added back on top, the way a bright bulb seems to spill
    /// light into the air around it. A frame-level flag, not a draw step: the
    /// backend reads it before drawing, wherever it appears in the frame. A
    /// frame without it draws straight to the screen, which is cheaper and
    /// looks the same when nothing glows.
    Bloom,
    /// Sets the lights the [`Program::Pbr`] shader loops over
    /// (`vec4 u_lights[32]`, `int u_lightCount`). At most
    /// [`crate::MAX_LIGHTS`]: the decoder rejects a ninth. Each light is
    /// [`LIGHT_STRIDE`] floats, as four `vec4`s:
    ///
    /// ```text
    /// 0  position.xyz (sun: direction toward it)   kind (0 sun, 1 point, 2 spot)
    /// 4  colour.rgb                                intensity (sun: lux, else candela)
    /// 8  spot axis.xyz (away from the lamp)        range (0 = none)
    /// 12 cos(outer)  cos(inner)  0  0
    /// ```
    SetLights(Vec<[f32; LIGHT_STRIDE]>),
    /// Binds the textures the [`Program::Pbr`] shader samples: albedo,
    /// metal/roughness and normal map, by the ids the backend uploaded them
    /// under ([`crate::TextureId`]). [`crate::scene::NO_TEXTURE`] in a slot
    /// binds a neutral 1×1 texture (white; or a flat normal) so the
    /// material's own values come through unchanged.
    BindTextures([u32; 3]),
}

/// A frame's commands, encoded. Decoding lives in [`crate::decode`].
#[derive(Debug, Clone, PartialEq)]
pub struct CommandBuffer {
    words: Vec<u32>,
}

impl Default for CommandBuffer {
    fn default() -> CommandBuffer {
        CommandBuffer::new()
    }
}

impl CommandBuffer {
    /// A buffer holding only the header.
    pub fn new() -> CommandBuffer {
        CommandBuffer {
            words: alloc::vec![MAGIC, VERSION],
        }
    }

    /// Empties back to the header, keeping the allocation.
    pub fn clear(&mut self) {
        self.words.truncate(2);
    }

    /// The encoded words.
    pub fn words(&self) -> &[u32] {
        &self.words
    }

    /// Appends one command.
    pub fn push(&mut self, c: &Command) {
        let w = &mut self.words;
        let header = w.len();
        w.push(0);
        let op = match c {
            Command::Clear(rgba) => {
                w.extend(rgba.iter().map(|f| f.to_bits()));
                1
            }
            Command::Viewport(x, y) => {
                w.extend([*x, *y]);
                2
            }
            Command::SetProgram(p) => {
                w.push(*p as u32);
                3
            }
            Command::SetUniformMat4(u, m) => {
                w.push(*u as u32);
                w.extend(m.iter().map(|f| f.to_bits()));
                4
            }
            Command::SetUniformVec4(u, v) => {
                w.push(*u as u32);
                w.extend(v.iter().map(|f| f.to_bits()));
                5
            }
            Command::SetUniformF32(u, f) => {
                w.extend([*u as u32, f.to_bits()]);
                6
            }
            Command::BindMesh(id) => {
                w.push(*id);
                7
            }
            Command::DrawIndexed { count, first } => {
                w.extend([*count, *first]);
                8
            }
            Command::DrawInstanced { count, offsets } => {
                w.push(*count);
                for o in offsets {
                    w.extend(o.iter().map(|f| f.to_bits()));
                }
                9
            }
            Command::SetBlend(b) => {
                w.push(*b as u32);
                10
            }
            Command::SetDepth { test, write } => {
                w.extend([u32::from(*test), u32::from(*write)]);
                11
            }
            Command::Bloom => 12,
            Command::SetLights(lights) => {
                for l in lights {
                    w.extend(l.iter().map(|f| f.to_bits()));
                }
                13
            }
            Command::BindTextures(ids) => {
                w.extend(ids);
                14
            }
        };
        let payload = (w.len() - header - 1) as u32;
        w[header] = op | (payload << 8);
    }

    /// Appends a DrawInstanced command directly.
    pub fn push_draw_instanced(&mut self, count: u32, offsets: &[[f32; 3]]) {
        let w = &mut self.words;
        let header = w.len();
        w.push(0);
        w.push(count);
        for o in offsets {
            w.extend(o.iter().map(|f| f.to_bits()));
        }
        let payload = (w.len() - header - 1) as u32;
        w[header] = 9 | (payload << 8);
    }

    /// Appends a SetLights command directly from an iterator of packed
    /// lights, without building a `Vec` first (no per-frame allocation).
    pub fn push_lights(&mut self, lights: impl Iterator<Item = [f32; LIGHT_STRIDE]>) {
        let w = &mut self.words;
        let header = w.len();
        w.push(0);
        for l in lights {
            w.extend(l.iter().map(|f| f.to_bits()));
        }
        let payload = (w.len() - header - 1) as u32;
        w[header] = 13 | (payload << 8);
    }

    /// The capacity of the underlying buffer.
    pub fn capacity(&self) -> usize {
        self.words.capacity()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each header packs the opcode in the low byte and the payload word count above it.
    #[test]
    fn headers_pack_opcode_and_length() {
        let mut b = CommandBuffer::new();
        b.push(&Command::Viewport(3, 4));
        b.push(&Command::SetDepth {
            test: true,
            write: false,
        });
        assert_eq!(&b.words()[2..], &[2 | (2 << 8), 3, 4, 11 | (2 << 8), 1, 0]);
    }

    /// Bloom is a bare flag with no payload: its header is opcode 12 with a
    /// payload length of zero, and it decodes back to itself.
    #[test]
    fn bloom_is_a_payload_free_flag() {
        let mut b = CommandBuffer::new();
        b.push(&Command::Bloom);
        assert_eq!(&b.words()[2..], &[12]);
        assert_eq!(
            CommandBuffer::decode(b.words()),
            Ok(alloc::vec![Command::Bloom])
        );
    }

    /// f32 payloads are stored as their bit patterns.
    #[test]
    fn floats_are_stored_as_bits() {
        let mut b = CommandBuffer::new();
        b.push(&Command::SetUniformF32(Uniform::Emissive, 1.5));
        assert_eq!(&b.words()[2..], &[6 | (2 << 8), 6, 1.5f32.to_bits()]);
    }

    /// clear drops every command but keeps the header, and Default equals new.
    #[test]
    fn clear_keeps_only_the_header() {
        let mut b = CommandBuffer::default();
        b.push(&Command::BindMesh(1));
        b.clear();
        assert_eq!(b, CommandBuffer::new());
        assert_eq!(Uniform::COUNT, Uniform::UvScale as u32 + 1);
    }

    /// Both forms of DrawInstanced encode identically.
    #[test]
    fn push_draw_instanced_matches_enum() {
        let offsets = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]];
        let mut b1 = CommandBuffer::new();
        b1.push_draw_instanced(12, &offsets);

        let mut b2 = CommandBuffer::new();
        b2.push(&Command::DrawInstanced {
            count: 12,
            offsets: offsets.to_vec(),
        });

        assert_eq!(b1.words(), b2.words());
    }

    /// `push_lights` streams lights straight into the buffer so a frame
    /// allocates nothing, but the words it writes must be exactly those of
    /// an ordinary `SetLights` command, including for zero lights.
    #[test]
    fn push_lights_matches_set_lights() {
        let lights = [[1.0; LIGHT_STRIDE], [2.0; LIGHT_STRIDE]];
        for n in 0..=lights.len() {
            let mut streamed = CommandBuffer::new();
            streamed.push_lights(lights[..n].iter().copied());
            let mut built = CommandBuffer::new();
            built.push(&Command::SetLights(lights[..n].to_vec()));
            assert_eq!(streamed.words(), built.words(), "{n} lights");
        }
    }
}
