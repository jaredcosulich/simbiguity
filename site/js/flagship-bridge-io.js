// flagship-bridge-io.js — WASM handle construction, linear-memory asset reads,
// and `.sbbake` upload helpers for `flagship-bridge.js`.

/** Constructs a WASM flagship handle, skipping eager CPU probe prebaking when `probes === "lazy"` or baked startup applies. */
export function createFlagshipHandle(
  w,
  { preset = "noon", mode = "room", seed = 101, baked = false, probes = "eager" },
  presets,
  modes,
) {
  const presetCode = presets[preset] ?? 0;
  const modeCode = modes[mode] ?? 0;
  const seedInt = Math.max(1, Math.round(seed) | 0);
  const useFastBaked =
    mode === "room" &&
    Boolean(w.render_flagship_new_baked) &&
    (probes === "lazy" || (baked && (preset === "noon" || preset === "lamplight")));
  return useFastBaked
    ? w.render_flagship_new_baked(presetCode, modeCode, seedInt)
    : w.render_flagship_new(presetCode, modeCode, seedInt);
}

/** Lazily bakes live irradiance and reflection probes when deferred at construction; no-op when already present. */
export function bakeFlagshipProbes(w, check, h) {
  if (typeof w.render_flagship_bake_probes === "function") {
    check(w.render_flagship_bake_probes(h));
  }
}

/** Copies every mesh (vertices, indices, surface, optional lightmap UVs, optional wear) out of WASM memory. */
export function readFlagshipMeshes(w, check, h) {
  const count = check(w.render_flagship_mesh_count(h));
  const out = [];
  for (let i = 0; i < count; i++) {
    const vlen = check(w.render_flagship_mesh_vertices_len(h, i));
    const ilen = check(w.render_flagship_mesh_indices_len(h, i));
    const slen = check(w.render_flagship_mesh_surface_len(h, i));
    const lmlen = w.render_flagship_mesh_lightmap_uv_len
      ? check(w.render_flagship_mesh_lightmap_uv_len(h, i))
      : 0;
    const wlen = w.render_flagship_mesh_wear_len
      ? check(w.render_flagship_mesh_wear_len(h, i))
      : 0;
    out.push({
      id: i,
      vertices: new Float32Array(
        w.memory.buffer,
        w.render_flagship_mesh_vertices_ptr(h, i),
        vlen,
      ).slice(),
      indices: new Uint32Array(
        w.memory.buffer,
        w.render_flagship_mesh_indices_ptr(h, i),
        ilen,
      ).slice(),
      surface:
        slen > 0
          ? new Float32Array(
              w.memory.buffer,
              w.render_flagship_mesh_surface_ptr(h, i),
              slen,
            ).slice()
          : null,
      lightmapUvs:
        lmlen > 0
          ? new Float32Array(
              w.memory.buffer,
              w.render_flagship_mesh_lightmap_uv_ptr(h, i),
              lmlen,
            ).slice()
          : null,
      wear:
        wlen > 0
          ? new Uint8Array(
              w.memory.buffer,
              w.render_flagship_mesh_wear_ptr(h, i),
              wlen,
            ).slice()
          : null,
    });
  }
  return out;
}

/** Copies only the per-vertex RGBA8 wear byte stream for every mesh that has one. */
export function readFlagshipMeshWears(w, check, h) {
  if (
    typeof w.render_flagship_mesh_wear_len !== "function" ||
    typeof w.render_flagship_mesh_wear_ptr !== "function"
  ) {
    return [];
  }
  const count = check(w.render_flagship_mesh_count(h));
  const out = [];
  for (let i = 0; i < count; i++) {
    const wlen = check(w.render_flagship_mesh_wear_len(h, i));
    if (wlen > 0) {
      out.push({
        id: i,
        wear: new Uint8Array(
          w.memory.buffer,
          w.render_flagship_mesh_wear_ptr(h, i),
          wlen,
        ).slice(),
      });
    }
  }
  return out;
}

/** Copies every procedural RGBA8 texture out of WASM linear memory. */
export function readFlagshipTextures(w, check, h) {
  const count = check(w.render_flagship_texture_count(h));
  const out = [];
  for (let i = 0; i < count; i++) {
    const width = check(w.render_flagship_texture_width(h, i));
    const height = check(w.render_flagship_texture_height(h, i));
    const srgb = check(w.render_flagship_texture_srgb(h, i)) !== 0;
    const len = check(w.render_flagship_texture_pixels_len(h, i));
    out.push({
      id: i,
      width,
      height,
      srgb,
      pixels: new Uint8Array(
        w.memory.buffer,
        w.render_flagship_texture_pixels_ptr(h, i),
        len,
      ).slice(),
    });
  }
  return out;
}

/** Reads the JSON progressive texture-binding table (`scanned` CC0 sets and 1024px procedural jobs). */
export function readFlagshipTextureBindings(w, check, h) {
  if (
    typeof w.render_flagship_texture_bindings_len !== "function" ||
    typeof w.render_flagship_texture_bindings_ptr !== "function"
  ) {
    return [];
  }
  const len = check(w.render_flagship_texture_bindings_len(h));
  if (len <= 0) return [];
  const ptr = w.render_flagship_texture_bindings_ptr(h);
  const text = new TextDecoder().decode(new Uint8Array(w.memory.buffer, ptr, len));
  return JSON.parse(text);
}

/** Reads the per-binding requested texture tier array (`Uint32Array`) from the Rust residency planner. */
export function readFlagshipTextureNeeds(w, check, h) {
  if (
    typeof w.render_flagship_texture_needs_len !== "function" ||
    typeof w.render_flagship_texture_needs_ptr !== "function"
  ) {
    return new Uint32Array(0);
  }
  const len = check(w.render_flagship_texture_needs_len(h));
  if (len <= 0) return new Uint32Array(0);
  const ptr = w.render_flagship_texture_needs_ptr(h);
  return new Uint32Array(w.memory.buffer, ptr, len).slice();
}

/** Configures the Rust texture residency planner's GPU byte budget and format density multiplier. */
export function setFlagshipTextureBudget(w, check, h, bytes, bytesPerTexelX4 = 4) {
  if (typeof w.render_flagship_set_texture_budget !== "function") return;
  const clamped = Math.max(0, Math.floor(Number(bytes) || 0));
  const lo = clamped >>> 0;
  const hi = Math.floor(clamped / 4294967296) >>> 0;
  const mult = Math.max(1, Math.round(Number(bytesPerTexelX4) || 4)) >>> 0;
  check(w.render_flagship_set_texture_budget(h, lo, hi, mult));
}

/** Uploads a `.sbbake` byte buffer into WASM linear memory and loads it into `h`. */
export function loadFlagshipBake(w, check, h, bytes) {
  if (!w.render_flagship_load_bake || !w.render_mem_alloc || !w.render_mem_free) {
    return;
  }
  const len = bytes.byteLength;
  const ptr = w.render_mem_alloc(len);
  try {
    new Uint8Array(w.memory.buffer, ptr, len).set(bytes);
    check(w.render_flagship_load_bake(h, ptr, len));
  } finally {
    w.render_mem_free(ptr, len);
  }
}

/** Uploads a CC0 `.sbmesh` byte buffer into WASM memory and installs it into `h`. */
export function loadFlagshipScannedModel(w, check, h, kindCode, bytes) {
  if (!w.render_flagship_load_model || !w.render_mem_alloc || !w.render_mem_free) {
    return 0;
  }
  const len = bytes.byteLength;
  if (len <= 0) return 0;
  const ptr = w.render_mem_alloc(len);
  try {
    new Uint8Array(w.memory.buffer, ptr, len).set(bytes);
    return check(w.render_flagship_load_model(h, kindCode, ptr, len));
  } finally {
    w.render_mem_free(ptr, len);
  }
}

/** Encodes one flagship frame and copies its command words out of WASM memory. */
export function readFlagshipCommands(w, check, h, width, height) {
  const len = check(w.render_flagship_encode(h, width, height));
  return new Uint32Array(w.memory.buffer, w.render_flagship_commands_ptr(h), len).slice();
}

/** Reads the flagship readout buffer from WASM linear memory and parses it. */
export function readFlagshipReadouts(w, check, h, parseReadouts) {
  const len = check(w.render_flagship_readouts(h));
  return parseReadouts(new Float64Array(w.memory.buffer, w.render_flagship_readouts_ptr(h), len));
}

/** Copies the flagship room's encoded `AcousticLayout` `Float64Array` out of WASM linear memory. */
export function readFlagshipAcousticLayout(w, check, h) {
  if (
    typeof w.render_flagship_acoustic_layout_len !== "function" ||
    typeof w.render_flagship_acoustic_layout_ptr !== "function"
  ) {
    return new Float64Array(0);
  }
  const len = check(w.render_flagship_acoustic_layout_len(h));
  if (len <= 0) return new Float64Array(0);
  return new Float64Array(w.memory.buffer, w.render_flagship_acoustic_layout_ptr(h), len).slice();
}

/** Returns a zero-copy WASM linear-memory view of the packed `WGPT` `TraceScene` bytes (valid until the next WASM call). */
export function readFlagshipTraceSceneView(w, check, h) {
  const len = check(w.render_flagship_trace_scene_pack(h));
  return new Uint8Array(w.memory.buffer, w.render_flagship_trace_scene_pack_ptr(h), len);
}

/** Copies the packed `WGPT` `TraceScene` bytes out of WASM linear memory. */
export function readFlagshipTraceScene(w, check, h) {
  return readFlagshipTraceSceneView(w, check, h).slice();
}

/** Returns a zero-copy WASM linear-memory view of a compact `WGRF` refit packet (or `WGPT` fallback). */
export function readFlagshipTraceSceneRefitView(w, check, h) {
  if (typeof w.render_flagship_trace_scene_refit !== "function") {
    return readFlagshipTraceSceneView(w, check, h);
  }
  const len = check(w.render_flagship_trace_scene_refit(h));
  return new Uint8Array(w.memory.buffer, w.render_flagship_trace_scene_pack_ptr(h), len);
}

/** Copies a compact `WGRF` refit packet (or `WGPT` fallback) out of WASM linear memory. */
export function readFlagshipTraceSceneRefit(w, check, h) {
  return readFlagshipTraceSceneRefitView(w, check, h).slice();
}

/** Copies the 28-float WebGPU Photo Mode camera block out of WASM linear memory. */
export function readFlagshipTraceCamera(w, check, h, width, height) {
  const len = check(w.render_flagship_trace_camera(h, width, height));
  return new Float32Array(w.memory.buffer, w.render_flagship_trace_camera_ptr(h), len).slice();
}

/** Copies the current RGBA8 CPU fallback photo buffer out of WASM linear memory. */
export function readFlagshipPhotoPixels(w, check, h) {
  const len = check(w.render_flagship_photo_pixels_len(h));
  return new Uint8ClampedArray(w.memory.buffer, w.render_flagship_photo_pixels_ptr(h), len).slice();
}

/** Traces the CPU light-space caustic ratio map (RGBA `Float32Array`) for WebGL2 fallback. */
export function readFlagshipCausticMapCpu(w, check, h, resolution = 256) {
  if (
    typeof w.render_flagship_caustic_map_cpu !== "function" ||
    typeof w.render_flagship_caustic_map_cpu_ptr !== "function"
  ) {
    return null;
  }
  const len = check(w.render_flagship_caustic_map_cpu(h, resolution >>> 0));
  if (len <= 0) return null;
  const ptr = w.render_flagship_caustic_map_cpu_ptr(h);
  if (!ptr) return null;
  const floats = new Float32Array(w.memory.buffer, ptr, len).slice();
  const side = Math.round(Math.sqrt(len / 4));
  return { width: side, height: side, floats };
}

/**
 * Copies two interleaved linear HDR RGB `Float32Array` buffers into render-wasm
 * linear memory and computes Rust's doubling noise estimate.
 */
export function computeRenderPhotoNoise(w, halfF32, fullF32, width, height) {
  if (
    typeof w.render_photo_noise_estimate !== "function" ||
    typeof w.render_mem_alloc !== "function" ||
    typeof w.render_mem_free !== "function"
  ) {
    return -1;
  }
  const expected = (width | 0) * (height | 0) * 3;
  if (expected <= 0 || !halfF32 || !fullF32 || halfF32.length < expected || fullF32.length < expected) {
    return -1;
  }
  const byteLen = expected * 4;
  const halfPtr = w.render_mem_alloc(byteLen);
  const fullPtr = w.render_mem_alloc(byteLen);
  try {
    const halfBytes = new Uint8Array(halfF32.buffer, halfF32.byteOffset, byteLen);
    const fullBytes = new Uint8Array(fullF32.buffer, fullF32.byteOffset, byteLen);
    new Uint8Array(w.memory.buffer, halfPtr, byteLen).set(halfBytes);
    new Uint8Array(w.memory.buffer, fullPtr, byteLen).set(fullBytes);
    return w.render_photo_noise_estimate(halfPtr, fullPtr, width >>> 0, height >>> 0);
  } finally {
    w.render_mem_free(fullPtr, byteLen);
    w.render_mem_free(halfPtr, byteLen);
  }
}

/** Reads `PHOTO_NOISE_TARGET` from render-wasm. */
export function readRenderPhotoNoiseTarget(w) {
  return typeof w.render_photo_noise_target === "function" ? w.render_photo_noise_target() : 0.02;
}

/** Reads `PHOTO_MAX_SPP` from render-wasm. */
export function readRenderPhotoMaxSpp(w) {
  return typeof w.render_photo_max_spp === "function" ? w.render_photo_max_spp() : 256;
}
