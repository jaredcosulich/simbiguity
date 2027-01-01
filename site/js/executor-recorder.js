// executor-recorder.js — lightweight proxy that records one settled frame's
// GPU uploads and draw-command stream so the same frame can be replayed
// deterministically on fresh WebGL2 and WebGPU executors for parity and timing.

import { MAGIC, VERSION } from "./command-decode.js";

const OP_CREATE_TARGET = 15;

function copyTypedArray(arr) {
  if (!arr) return null;
  if (ArrayBuffer.isView(arr)) return new arr.constructor(arr);
  return arr;
}

function copyMips(mips) {
  if (!Array.isArray(mips)) return [];
  return mips.map((m) => ({
    width: m.width,
    height: m.height,
    data: copyTypedArray(m.data),
  }));
}

/**
 * Parses whether the URL query string requests executor frame recording
 * (`?record`, `?record=1`, or `?record=true`, and not `?record=0`/`false`).
 * @param {string} [search]
 * @returns {boolean}
 */
export function wantsExecutorRecording(search = undefined) {
  let raw = search;
  if (raw === undefined) {
    try {
      raw = typeof globalThis.location === "object" ? globalThis.location?.search ?? "" : "";
    } catch {
      raw = "";
    }
  }
  if (typeof raw !== "string" || raw.length === 0) return false;
  const params = new URLSearchParams(raw.startsWith("?") ? raw : `?${raw}`);
  if (!params.has("record")) return false;
  const val = (params.get("record") ?? "").trim().toLowerCase();
  return val !== "0" && val !== "false" && val !== "off";
}

function createRecorderState() {
  return {
    meshes: new Map(),
    textures: new Map(),
    volumes: new Map(),
    frames: [],
    createdTargets: new Map(),
    lastFramePinned: false,
    paused: false,
    lastWords: null,
    frameCount: 0,
    canvasWidth: 0,
    canvasHeight: 0,
  };
}

const MAX_RECORDED_FRAMES = 6;
const MAX_SETUP_FRAMES = 32;
const SBRC_MAGIC = 0x43524253;
const PERSISTENT_SETUP_OPS = new Set([15, 24, 31, 32, 33, 34, 35, 38, 39, 40, 41, 43]);

function hasPersistentSetupOp(words) {
  if (!words || words.length < 2 || words[0] !== SBRC_MAGIC) return false;
  let i = 2;
  const n = words.length;
  while (i < n) {
    const header = words[i];
    const op = header & 0xff;
    const len = header >>> 8;
    if (PERSISTENT_SETUP_OPS.has(op)) return true;
    const next = i + 1 + len;
    if (next <= i || next > n) return false;
    i = next;
  }
  return false;
}

/**
 * Wraps an executor in a forwarding Proxy that records every GPU asset upload
 * (keyed by resource id, last write winning) and the recorded `execute` /
 * `executePaced` command buffers. Reports no compressed texture formats so both
 * backends receive identical uncompressed RGBA8 mip chains on replay.
 * @param {object} exec
 */
export function recordExecutor(exec) {
  const st = createRecorderState();

  const introducesNewTarget = (words) => {
    if (!words || words.length < 2 || words[0] !== MAGIC || words[1] !== VERSION) return false;
    let created = false;
    let i = 2;
    while (i < words.length) {
      const hdr = words[i];
      const op = hdr & 0xff;
      const len = hdr >>> 8;
      if (op === OP_CREATE_TARGET && len >= 4 && i + 4 < words.length) {
        const id = words[i + 1];
        const sig = `${words[i + 2]}x${words[i + 3]}:${words[i + 4]}`;
        if (st.createdTargets.get(id) !== sig) {
          st.createdTargets.set(id, sig);
          created = true;
        }
      }
      i += 1 + len;
    }
    return created;
  };

  const recordExecute = (words) => {
    if (st.paused) return;
    if (words && words.length > 0 && (!ArrayBuffer.isView(words) || words.buffer.byteLength > 0)) {
      const snap = copyTypedArray(words);
      st.lastWords = snap;
      const createsTarget = introducesNewTarget(snap);
      const preservePrev =
        st.lastFramePinned ||
        (st.frames.length < MAX_SETUP_FRAMES &&
          hasPersistentSetupOp(st.frames[st.frames.length - 1]));
      if (st.frames.length < MAX_RECORDED_FRAMES || preservePrev) {
        st.frames.push(snap);
      } else {
        st.frames[st.frames.length - 1] = snap;
      }
      st.lastFramePinned = createsTarget;
      st.frameCount += 1;
      const c = exec.gl?.canvas ?? exec.canvas ?? null;
      if (c && c.width > 0 && c.height > 0) {
        st.canvasWidth = c.width;
        st.canvasHeight = c.height;
      }
    }
  };

  const overrides = {
    setRecordingPaused(paused) {
      st.paused = Boolean(paused);
    },
    uploadMesh(id, vertices, indices, surface = null, lightmapUvs = null, skin = null, wear = null) {
      if (!st.paused) {
        st.meshes.set(id, {
          id,
          vertices: copyTypedArray(vertices),
          indices: copyTypedArray(indices),
          surface: copyTypedArray(surface),
          lightmapUvs: copyTypedArray(lightmapUvs),
          skin: copyTypedArray(skin),
          wear: copyTypedArray(wear),
        });
      }
      return exec.uploadMesh(id, vertices, indices, surface, lightmapUvs, skin, wear);
    },
    updateMeshWear(id, wear) {
      if (!st.paused) {
        const entry = st.meshes.get(id);
        if (entry) entry.wear = copyTypedArray(wear);
      }
      return exec.updateMeshWear?.(id, wear) ?? false;
    },
    uploadTexture(id, width, height, pixels, srgb) {
      if (!st.paused) {
        st.textures.set(id, { kind: "texture", id, width, height, pixels: copyTypedArray(pixels), srgb: Boolean(srgb) });
      }
      return exec.uploadTexture(id, width, height, pixels, srgb);
    },
    uploadHalfFloatTexture(id, width, height, halfPixels) {
      if (!st.paused) {
        st.textures.set(id, { kind: "halfFloat", id, width, height, halfPixels: copyTypedArray(halfPixels) });
      }
      return exec.uploadHalfFloatTexture(id, width, height, halfPixels);
    },
    uploadMipChainTexture(id, mips, srgb) {
      if (!st.paused) {
        st.textures.set(id, { kind: "mipChain", id, mips: copyMips(mips), srgb: Boolean(srgb) });
      }
      return exec.uploadMipChainTexture(id, mips, srgb);
    },
    uploadCompressedTexture(id, mips, formatTag, srgb) {
      if (!st.paused) {
        st.textures.set(id, { kind: "compressed", id, mips: copyMips(mips), formatTag, srgb: Boolean(srgb) });
      }
      return exec.uploadCompressedTexture(id, mips, formatTag, srgb);
    },
    uploadVolume(id, width, height, depth, data, repeat = false) {
      if (!st.paused) {
        st.volumes.set(id, { id, width, height, depth, data: copyTypedArray(data), repeat: Boolean(repeat) });
      }
      return exec.uploadVolume(id, width, height, depth, data, repeat);
    },
    execute(words) {
      recordExecute(words);
      return exec.execute(words);
    },
    executePaced(words) {
      recordExecute(words);
      return exec.executePaced(words);
    },
    supportedCompressedFormats() {
      return { bc3: false, etc2: false, astc: false };
    },
    getRecording() {
      return {
        meshes: [...st.meshes.values()],
        textures: [...st.textures.values()],
        volumes: [...st.volumes.values()],
        frames: st.frames.slice(),
        words: st.lastWords,
        frameCount: st.frameCount,
        canvasWidth: st.canvasWidth,
        canvasHeight: st.canvasHeight,
      };
    },
  };

  return new Proxy(exec, {
    get(target, prop) {
      if (Object.prototype.hasOwnProperty.call(overrides, prop)) return overrides[prop];
      const value = Reflect.get(target, prop, target);
      return typeof value === "function" ? value.bind(target) : value;
    },
    set(target, prop, value) {
      return Reflect.set(target, prop, value, target);
    },
  });
}

/**
 * Replays a recorded frame into `exec`: uploads all recorded meshes, textures,
 * and volumes, then executes the recorded draw-command word buffer.
 * @param {{ meshes?: Array<object>, textures?: Array<object>, volumes?: Array<object>, words?: Uint32Array | null }} recording
 * @param {object} exec
 */
export function replayRecording(recording, exec) {
  if (!recording || !exec) return;
  for (const m of recording.meshes ?? []) {
    exec.uploadMesh(m.id, m.vertices, m.indices, m.surface ?? null, m.lightmapUvs ?? null, m.skin ?? null, m.wear ?? null);
  }
  for (const t of recording.textures ?? []) {
    if (t.kind === "halfFloat") {
      exec.uploadHalfFloatTexture(t.id, t.width, t.height, t.halfPixels);
    } else if (t.kind === "mipChain") {
      exec.uploadMipChainTexture(t.id, t.mips, t.srgb);
    } else if (t.kind === "compressed") {
      exec.uploadCompressedTexture(t.id, t.mips, t.formatTag, t.srgb);
    } else {
      exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    }
  }
  for (const v of recording.volumes ?? []) {
    exec.uploadVolume(v.id, v.width, v.height, v.depth, v.data, v.repeat);
  }
  const stream = Array.isArray(recording.frames) && recording.frames.length > 0
    ? recording.frames
    : (recording.words ? [recording.words] : []);
  for (const words of stream) {
    exec.execute(words);
  }
}
