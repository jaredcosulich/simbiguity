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

/** Copies every mesh (vertices, indices, surface, optional lightmap UVs) out of WASM memory. */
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
    });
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
