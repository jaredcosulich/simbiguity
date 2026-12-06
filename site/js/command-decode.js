// command-decode.js — reads a simbiguity draw-command buffer into plain
// objects. Pure: no GL, so it runs (and is tested) in Node.
//
// The byte layout is documented in crates/simbiguity-render/src/commands.rs;
// crates/simbiguity-render/src/decode.rs is the Rust twin of this decoder.

export const MAGIC = 0x43524253; // "SBRC"
export const VERSION = 1;

/** Uniform names, indexed by the slot numbers Rust writes. */
export const UNIFORMS = Object.freeze([
  "u_viewProj", "u_model", "u_color", "u_lightDir", "u_lightColor", "u_eye", "u_emissive", "u_scale",
  "u_surface", "u_exposure", "u_ambient", "u_uvScale",
]);

/** The texture-id word meaning "no texture in this slot" (u32::MAX). */
export const NO_TEXTURE = 0xffffffff;

/** Floats per light in a SetLights command, and the most one frame may carry. */
export const LIGHT_STRIDE = 16;
export const MAX_LIGHTS = 8;

/** Payload sizes in words for fixed-size opcodes (9 and 13 are variable). */
const FIXED = Object.freeze({ 1: 4, 2: 2, 3: 1, 4: 17, 5: 5, 6: 2, 7: 1, 8: 2, 10: 1, 11: 2, 12: 0, 14: 3 });

/** `true` when `len` is a valid payload length for a variable-size opcode. */
function variableLengthOk(op, len) {
  if (op === 9) return len >= 1 && (len - 1) % 3 === 0;
  if (op === 13) return len % LIGHT_STRIDE === 0;
  return false;
}

/** Thrown for a buffer this executor cannot replay. */
export class CommandBufferError extends Error {
  constructor(message) {
    super(message);
    this.name = "CommandBufferError";
  }
}

/**
 * Decodes a command buffer into plain objects. Pure: no GL, so it can be
 * tested in Node. Rejects a bad header, an unknown opcode or a wrong
 * payload length instead of guessing.
 * @param {Uint32Array} words
 * @returns {Array<object>}
 */
export function decodeCommands(words) {
  if (words.length < 2) throw new CommandBufferError("missing header");
  if (words[0] !== MAGIC) throw new CommandBufferError(`bad magic 0x${words[0].toString(16)}`);
  if (words[1] !== VERSION) throw new CommandBufferError(`unsupported version ${words[1]}`);
  const f32 = new Float32Array(words.buffer, words.byteOffset, words.length);
  const out = [];
  let i = 2;
  while (i < words.length) {
    const op = words[i] & 0xff;
    const len = words[i] >>> 8;
    const p = i + 1;
    if (p + len > words.length) throw new CommandBufferError(`truncated command at word ${i}`);
    const variable = op === 9 || op === 13;
    if (variable ? !variableLengthOk(op, len) : FIXED[op] !== len) {
      if (FIXED[op] === undefined && !variable) throw new CommandBufferError(`unknown opcode ${op} at word ${i}`);
      throw new CommandBufferError(`bad length ${len} for opcode ${op} at word ${i}`);
    }
    if (op === 13 && len / LIGHT_STRIDE > MAX_LIGHTS) {
      throw new CommandBufferError(`${len / LIGHT_STRIDE} lights at word ${i}; at most ${MAX_LIGHTS}`);
    }
    switch (op) {
      case 1: out.push({ op: "clear", rgba: Array.from(f32.subarray(p, p + 4)) }); break;
      case 2: out.push({ op: "viewport", width: words[p], height: words[p + 1] }); break;
      case 3: out.push({ op: "program", id: words[p] }); break;
      case 4: out.push({ op: "mat4", slot: words[p], value: f32.slice(p + 1, p + 17) }); break;
      case 5: out.push({ op: "vec4", slot: words[p], value: f32.slice(p + 1, p + 5) }); break;
      case 6: out.push({ op: "f32", slot: words[p], value: f32[p + 1] }); break;
      case 7: out.push({ op: "mesh", id: words[p] }); break;
      case 8: out.push({ op: "draw", count: words[p], first: words[p + 1] }); break;
      case 9: out.push({ op: "instanced", count: words[p], offsets: f32.slice(p + 1, p + len) }); break;
      case 10: out.push({ op: "blend", mode: words[p] }); break;
      case 11: out.push({ op: "depth", test: words[p] !== 0, write: words[p + 1] !== 0 }); break;
      case 12: out.push({ op: "bloom" }); break;
      case 13: out.push({ op: "lights", count: len / LIGHT_STRIDE, value: f32.slice(p, p + len) }); break;
      case 14: out.push({ op: "textures", ids: [words[p], words[p + 1], words[p + 2]] }); break;
    }
    i = p + len;
  }
  return out;
}
