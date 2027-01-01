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
  "u_surface", "u_exposure", "u_ambient", "u_uvScale", "u_pass", "u_linearOut",
  "u_shadowMat[0]", "u_shadowMat[1]", "u_shadowMat[2]", "u_shadowMat[3]",
  "u_shadowParams[0]", "u_shadowParams[1]", "u_shadowParams[2]", "u_shadowParams[3]", "u_shadowLight",
  "u_reproject",
  "u_invViewProj", "u_airMedium", "u_airGrid",
  "u_airVolume0Min", "u_airVolume0Max", "u_airVolume1Min", "u_airVolume1Max",
  "u_vision",
  "u_probeOrigin", "u_probeSpacing", "u_probeCounts", "u_gi",
  "u_attenuation",
  "u_coat", "u_sheen", "u_film", "u_subsurface", "u_parallax",
  "u_cloudLayer", "u_cloudWind", "u_cloudSun", "u_cloudLight", "u_cloudSky", "u_cloudShadow",
  "u_terrainRing", "u_terrainAtlas", "u_terrainHeight",
  "u_atmosRayleigh", "u_atmosAerosol", "u_atmosScale", "u_atmosSun", "u_atmosSunColor", "u_atmosSkyColor",
  "u_impostor",
  "u_transmissionDiffuse",
  "u_grassBounds",
  "u_grassParams",
  "u_snow",
  "u_oceanCascade",
  "u_oceanScale",
  "u_oceanWater",
  "u_skySh0",
  "u_skySh1",
  "u_skySh2",
  "u_skySh3",
  "u_skySh4",
  "u_skySh5",
  "u_skySh6",
  "u_skyIblParams",
  "u_lightLutParams",
  "u_contactShadow",
  "u_cameraDof",
  "u_cameraMotion",
  "u_cameraLens",
  "u_cameraGrade",
  "u_triplanar",
  "u_shadowFrame",
  "u_shadowCascadeMat1",
  "u_shadowCascadeMat2",
  "u_shadowCascadeSplits",
  "u_shadowCascadeTexels",
  "u_shadowCascadeDir",
  "u_bakedParams",
  "u_bakedReflPos",
  "u_bakedBoxMin",
  "u_bakedBoxMax",
  "u_bakedVolOrigin",
  "u_bakedVolSpacing",
  "u_bakedVolCounts",
  "u_bakedWeight0",
  "u_bakedWeight1",
  "u_bakedWeight2",
  "u_bakedWeight3",
  "u_bakedWeight4",
  "u_bakedWeight5",
  "u_bakedWeight6",
  "u_bakedWeight7",
  "u_cloudCoverage",
  "u_surfaceDetail",
  "u_reflProbeParams",
  "u_reflProbePos0",
  "u_reflProbePos1",
  "u_reflProbePos2",
  "u_reflProbePos3",
  "u_reflProbeMin0",
  "u_reflProbeMin1",
  "u_reflProbeMin2",
  "u_reflProbeMin3",
  "u_reflProbeMax0",
  "u_reflProbeMax1",
  "u_reflProbeMax2",
  "u_reflProbeMax3",
  "u_weatherSurface",
  "u_weatherSnow",
  "u_weatherAnim",
  "u_glassRain",
  "u_foliage",
  "u_lodFade",
  "u_cameraGlare",
  "u_airFroxel",
  "u_airTemporal",
  "u_causticMap",
  "u_wearBare",
  "u_wearTint",
  "u_spectralLo",
  "u_spectralHi",
]);

/** Uniform slot indices that carry a 16-float column-major `mat4` (shared by WebGL2 and WebGPU). */
export const MAT4_UNIFORM_SLOTS = Object.freeze([0, 1, 14, 15, 16, 17, 23, 24, 81, 82, 125]);

/** Uniform slot indices that carry a single scalar `f32` (shared by WebGL2 and WebGPU). */
export const F32_UNIFORM_SLOTS = Object.freeze([6, 7, 9, 10, 13, 41, 58, 80]);

/** The texture-id word meaning "no texture in this slot" (u32::MAX). */
export const NO_TEXTURE = 0xffffffff;

/** The BindTarget word meaning "the screen" (u32::MAX). */
export const SCREEN = 0xffffffff;

/**
 * CreateTarget formats: a scene target (light + glow + depth), one colour
 * image, a 4-layer flat shadow-map array (float distances + depth) or a cube of
 * six faces for a point light.
 */
export const TARGET_SCENE = 0;
export const TARGET_COLOR = 1;
export const TARGET_SHADOW = 2;
export const TARGET_SHADOW_CUBE = 3;
/** A scene target plus its surface (3) and indirect light (4) images. */
export const TARGET_GI_SCENE = 4;

/** The most shadow-casting lights a frame may bind (BindShadow slots). */
export const MAX_SHADOWS = 4;

/** Floats per light in a SetLights command, and the most one frame may carry. */
export const LIGHT_STRIDE = 16;
/** Floats per light in a SetLightSpectra command (8 spectral bands). */
export const LIGHT_SPECTRAL_STRIDE = 8;
export const MAX_LIGHTS = 8;

/** Floats per vertex in an UpdateMesh payload: position + normal. */
export const VERTEX_STRIDE = 6;

/** Floats per instance in DrawInstancedTransforms: pos+scale, quat, tint. */
export const INSTANCE_TRANSFORM_STRIDE = 12;

/** Maximum bones in a SetBonePalette command (opcode 42). */
export const MAX_BONES = 32;

/** Floats per vertex in a skinning buffer: 4 joint indices + 4 weights. */
export const SKIN_STRIDE = 8;

/** Payload sizes in words for fixed-size opcodes (9, 13, 21, 24, 30–35 and 38–42 are variable). */
const FIXED = Object.freeze({
  1: 4, 2: 2, 3: 1, 4: 17, 5: 5, 6: 2, 7: 1, 8: 2, 10: 1, 11: 2, 14: 3, 15: 4, 16: 1, 17: 3, 18: 1, 19: 2, 20: 2, 22: 1, 23: 1, 25: 1, 26: 1, 27: 1, 28: 1, 29: 1, 36: 4, 37: 2, 43: 3, 44: 0, 45: 3, 46: 25, 47: 6, 48: 22, 49: 2,
});

/** `true` when `len` is a valid payload length for a variable-size opcode. */
function variableLengthOk(op, len) {
  if (op === 9) return len >= 1 && (len - 1) % 3 === 0;
  if (op === 13) return len % LIGHT_STRIDE === 0;
  if (op === 21) return len >= 1 && (len - 1) % VERTEX_STRIDE === 0;
  if (op === 30) return len >= 1 && (len - 1) % INSTANCE_TRANSFORM_STRIDE === 0;
  if (op === 42) return len >= 16 && len % 16 === 0;
  if (op === 51) return len % LIGHT_SPECTRAL_STRIDE === 0;
  return false;
}

/** `true` when an UploadTexture (opcode 41) payload carries valid dimensions and texel count. */
function uploadTextureLengthOk(words, p, len) {
  return len >= 4 && words[p + 1] > 0 && words[p + 2] > 0 && words[p + 1] * words[p + 2] === len - 4;
}

/** `true` when a ReplaceMesh (opcode 50) payload carries valid vertex floats and triangle indices. */
function replaceMeshLengthOk(words, p, len) {
  if (len < 2) return false;
  const vlen = words[p + 1];
  return vlen % VERTEX_STRIDE === 0 && 2 + vlen <= len && (len - 2 - vlen) % 3 === 0;
}

/** Decodes a ReplaceMesh (opcode 50) payload into vertex floats and triangle indices. */
function decodeReplaceMesh(words, f32, p, len) {
  const vlen = words[p + 1];
  return {
    op: "replaceMesh",
    id: words[p],
    vertices: f32.slice(p + 2, p + 2 + vlen),
    indices: words.slice(p + 2 + vlen, p + len),
  };
}

/** Decodes an UploadTexture (opcode 41) payload into a zero-copy RGBA8 byte view. */
function decodeUploadTexture(words, p, len, at) {
  if (words[p + 3] > 1) throw new CommandBufferError(`bad srgb flag ${words[p + 3]} at word ${at}`);
  const texelWords = words.subarray(p + 4, p + len);
  return {
    op: "uploadTexture",
    id: words[p],
    width: words[p + 1],
    height: words[p + 2],
    srgb: words[p + 3] !== 0,
    pixels: new Uint8Array(texelWords.buffer, texelWords.byteOffset, texelWords.byteLength),
  };
}

/** The variable-size opcodes. */
const VARIABLE = new Set([9, 13, 21, 24, 30, 31, 32, 33, 34, 35, 38, 39, 40, 41, 42, 50, 51]);

/** Thrown for a buffer this executor cannot replay. */
export class CommandBufferError extends Error {
  constructor(message) {
    super(message);
    this.name = "CommandBufferError";
  }
}

/** Validates the 2-word SBRC command buffer header. */
function validateHeader(words) {
  if (words.length < 2) throw new CommandBufferError("missing header");
  if (words[0] !== MAGIC) throw new CommandBufferError(`bad magic 0x${words[0].toString(16)}`);
  if (words[1] !== VERSION) throw new CommandBufferError(`unsupported version ${words[1]}`);
}

/** Validates one command word at `i` (payload at `p`, length `len`), throwing `CommandBufferError` on invalid input. */
function validateCommandAt(words, i, op, p, len) {
  if (p + len > words.length) throw new CommandBufferError(`truncated command at word ${i}`);
  const variable = VARIABLE.has(op);
  const lengthOk = (op === 24 || op === 33 || op === 34 || op === 40)
    ? len >= 2 && words[p] * words[p + 1] * 4 === len - 2
    : op === 38
      ? len >= 3 && words[p + 2] >= 1 && words[p + 2] <= MAX_LIGHTS
        && words[p] * words[p + 1] * words[p + 2] * 4 === len - 3
      : (op === 31 || op === 32)
        ? len >= 2 && words[p] * words[p + 1] === len - 2
        : (op === 35 || op === 39)
          ? len >= 1 && words[p] > 0 && words[p] * words[p] * words[p] === len - 1
          : op === 41
            ? uploadTextureLengthOk(words, p, len)
            : op === 50
              ? replaceMeshLengthOk(words, p, len)
              : variable ? variableLengthOk(op, len) : FIXED[op] === len;
  if (!lengthOk) {
    if (FIXED[op] === undefined && !variable) throw new CommandBufferError(`unknown opcode ${op} at word ${i}`);
    throw new CommandBufferError(`bad length ${len} for opcode ${op} at word ${i}`);
  }
  if (op === 13 && len / LIGHT_STRIDE > MAX_LIGHTS) {
    throw new CommandBufferError(`${len / LIGHT_STRIDE} lights at word ${i}; at most ${MAX_LIGHTS}`);
  }
  if (op === 51 && len / LIGHT_SPECTRAL_STRIDE > MAX_LIGHTS) {
    throw new CommandBufferError(`${len / LIGHT_SPECTRAL_STRIDE} light spectra at word ${i}; at most ${MAX_LIGHTS}`);
  }
  if (op === 15 && words[p + 3] > TARGET_GI_SCENE) {
    throw new CommandBufferError(`unknown target format ${words[p + 3]} at word ${i}`);
  }
  if (op === 19 && words[p + 1] >= 6) {
    throw new CommandBufferError(`cube face ${words[p + 1]} at word ${i}; faces are 0..5`);
  }
  if (op === 20 && words[p] >= MAX_SHADOWS) {
    throw new CommandBufferError(`shadow slot ${words[p]} at word ${i}; at most ${MAX_SHADOWS}`);
  }
  if (op === 25 && words[p] > 2) {
    throw new CommandBufferError(`unknown cull mode ${words[p]} at word ${i}`);
  }
  if (op === 37 && words[p + 1] >= MAX_SHADOWS) {
    throw new CommandBufferError(`shadow layer ${words[p + 1]} at word ${i}; layers are 0..${MAX_SHADOWS - 1}`);
  }
  if (op === 41 && words[p + 3] > 1) {
    throw new CommandBufferError(`bad srgb flag ${words[p + 3]} at word ${i}`);
  }
  if (op === 42 && len / 16 > MAX_BONES) {
    throw new CommandBufferError(`${len / 16} bones at word ${i}; at most ${MAX_BONES}`);
  }
  if (op === 49 && words[p + 1] > 1) {
    throw new CommandBufferError(`unknown caustic slot ${words[p + 1]} at word ${i}`);
  }
}

/**
 * Validates an entire command word stream without allocating any per-command
 * objects or typed-array slices. Optionally calls `onCommand(op, words, f32, p, len)`
 * for each validated command during the pass. Returns the shared `Float32Array`
 * view over `words`.
 * @param {Uint32Array} words
 * @param {(op: number, words: Uint32Array, f32: Float32Array, p: number, len: number) => void} [onCommand]
 * @returns {Float32Array}
 */
export function validateCommandStream(words, onCommand = null) {
  validateHeader(words);
  const f32 = new Float32Array(words.buffer, words.byteOffset, words.length);
  let i = 2;
  const n = words.length;
  while (i < n) {
    const header = words[i];
    const op = header & 0xff;
    const len = header >>> 8;
    const p = i + 1;
    validateCommandAt(words, i, op, p, len);
    if (onCommand) onCommand(op, words, f32, p, len);
    i = p + len;
  }
  return f32;
}

/**
 * Streams a validated command word buffer directly to `visitor(op, words, f32, p, len)`
 * with zero per-command object or slice allocations.
 * @param {Uint32Array} words
 * @param {(op: number, words: Uint32Array, f32: Float32Array, p: number, len: number) => void} visitor
 */
export function forEachCommand(words, visitor) {
  validateCommandStream(words, visitor);
}

/**
 * Walks an already-validated command word buffer (`validateCommandStream` has
 * already verified every opcode and payload length) and calls
 * `visitor(op, words, f32, p, len)` with zero per-command allocations.
 * @param {Uint32Array} words
 * @param {Float32Array} f32
 * @param {(op: number, words: Uint32Array, f32: Float32Array, p: number, len: number) => void} visitor
 */
export function forEachValidatedCommand(words, f32, visitor) {
  let i = 2;
  const n = words.length;
  while (i < n) {
    const header = words[i];
    const op = header & 0xff;
    const len = header >>> 8;
    const p = i + 1;
    visitor(op, words, f32, p, len);
    i = p + len;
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
  validateHeader(words);
  const f32 = new Float32Array(words.buffer, words.byteOffset, words.length);
  const out = [];
  let i = 2;
  while (i < words.length) {
    const op = words[i] & 0xff;
    const len = words[i] >>> 8;
    const p = i + 1;
    validateCommandAt(words, i, op, p, len);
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
      case 13: out.push({ op: "lights", count: len / LIGHT_STRIDE, value: f32.slice(p, p + len) }); break;
      case 14: out.push({ op: "textures", ids: [words[p], words[p + 1], words[p + 2]] }); break;
      case 15:
        out.push({ op: "target", id: words[p], width: words[p + 1], height: words[p + 2], format: words[p + 3] });
        break;
      case 16: out.push({ op: "bindTarget", id: words[p] === SCREEN ? null : words[p] }); break;
      case 17: out.push({ op: "bindTexture", unit: words[p], target: words[p + 1], attachment: words[p + 2] }); break;
      case 18: out.push({ op: "pass", id: words[p] }); break;
      case 19:
        out.push({ op: "cubeFace", target: words[p], face: words[p + 1] });
        break;
      case 20:
        out.push({ op: "shadow", slot: words[p], target: words[p + 1] });
        break;
      case 21: out.push({ op: "updateMesh", id: words[p], vertices: f32.slice(p + 1, p + len) }); break;
      case 22: out.push({ op: "volume", id: words[p] }); break;
      case 23: out.push({ op: "projector", id: words[p] }); break;
      case 24:
        out.push({ op: "probes", width: words[p], height: words[p + 1], texels: f32.subarray(p + 2, p + len) });
        break;
      case 25:
        out.push({ op: "cull", mode: words[p] });
        break;
      case 26: out.push({ op: "lut", id: words[p] }); break;
      case 27: out.push({ op: "fresnelLut", id: words[p] }); break;
      case 28: out.push({ op: "heightMap", id: words[p] }); break;
      case 29: out.push({ op: "cloudShadow", target: words[p] }); break;
      case 30: out.push({ op: "instancedXform", count: words[p], transforms: f32.slice(p + 1, p + len) }); break;
      case 31: out.push({ op: "terrain", width: words[p], height: words[p + 1], texels: words.subarray(p + 2, p + len) }); break;
      case 32: out.push({ op: "grass", width: words[p], height: words[p + 1], texels: words.subarray(p + 2, p + len) }); break;
      case 33: out.push({ op: "skyIbl", width: words[p], height: words[p + 1], texels: f32.subarray(p + 2, p + len) }); break;
      case 34: out.push({ op: "lightLut", width: words[p], height: words[p + 1], texels: f32.subarray(p + 2, p + len) }); break;
      case 35: out.push({ op: "gradingLut", size: words[p], texels: words.subarray(p + 1, p + len) }); break;
      case 36: out.push({ op: "viewportRect", x: words[p], y: words[p + 1], width: words[p + 2], height: words[p + 3] }); break;
      case 37:
        out.push({ op: "shadowLayer", target: words[p], layer: words[p + 1] });
        break;
      case 38:
        out.push({
          op: "bakedAtlas",
          width: words[p],
          height: words[p + 1],
          layers: words[p + 2],
          texels: f32.subarray(p + 3, p + len),
        });
        break;
      case 39: out.push({ op: "cloudDetail", size: words[p], texels: words.subarray(p + 1, p + len) }); break;
      case 40:
        out.push({ op: "reflProbes", width: words[p], height: words[p + 1], texels: f32.subarray(p + 2, p + len) });
        break;
      case 41:
        out.push(decodeUploadTexture(words, p, len, i));
        break;
      case 42:
        out.push({ op: "bonePalette", count: len / 16, matrices: f32.slice(p, p + len) });
        break;
      case 43:
        out.push({ op: "beginSegment", id: words[p], hashLo: words[p + 1], hashHi: words[p + 2] });
        break;
      case 44:
        out.push({ op: "endSegment" });
        break;
      case 45:
        out.push({ op: "replaySegment", id: words[p], hashLo: words[p + 1], hashHi: words[p + 2] });
        break;
      case 46:
        out.push({ op: "cullSegment", id: words[p], planes: f32.slice(p + 1, p + 25) });
        break;
      case 47:
        out.push({
          op: "drawBounds",
          min: [f32[p], f32[p + 1], f32[p + 2]],
          max: [f32[p + 3], f32[p + 4], f32[p + 5]],
        });
        break;
      case 48:
        out.push({
          op: "buildCausticMap",
          target: words[p],
          resolution: words[p + 1],
          photonsPerTexel: words[p + 2],
          seed: words[p + 3],
          revisionLo: words[p + 4],
          revisionHi: words[p + 5],
          frameMat: f32.slice(p + 6, p + 22),
        });
        break;
      case 49:
        out.push({ op: "bindCausticMap", target: words[p], slot: words[p + 1] });
        break;
      case 50:
        out.push(decodeReplaceMesh(words, f32, p, len));
        break;
      case 51:
        out.push({ op: "lightSpectra", count: len / LIGHT_SPECTRAL_STRIDE, value: f32.slice(p, p + len) });
        break;
    }
    i = p + len;
  }
  return out;
}
