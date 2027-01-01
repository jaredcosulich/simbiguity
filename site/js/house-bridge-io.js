// house-bridge-io.js — WASM handle construction, linear-memory asset reads,
// and `.sbmesh` scanned model upload helpers for `house-bridge.js`.

/** Constructs a WASM house handle, using `house_new_with_seed_lazy` or `house_new_with_seed` as requested. */
export function createHouseHandle(w, seed = null, opts = null) {
  const lazy = opts?.probes === "lazy";
  if (lazy && typeof w.house_new_with_seed_lazy === "function") {
    const s = seed !== null && seed !== undefined ? Math.max(1, Math.round(Number(seed)) >>> 0) : 0;
    return w.house_new_with_seed_lazy(s);
  }
  if (seed !== null && seed !== undefined && typeof w.house_new_with_seed === "function") {
    const s = Math.max(1, Math.round(Number(seed)) >>> 0);
    return w.house_new_with_seed(s);
  }
  return w.house_new();
}

/** Uploads a CC0 `.sbmesh` byte buffer into WASM linear memory and installs it into `h`. */
export function loadHouseScannedModel(w, check, h, code, bytes) {
  if (
    typeof w.house_load_scanned_model !== "function" ||
    typeof w.house_mem_alloc !== "function" ||
    typeof w.house_mem_free !== "function"
  ) {
    return 0;
  }
  const len = bytes.byteLength;
  if (len <= 0) return 0;
  const ptr = w.house_mem_alloc(len);
  try {
    new Uint8Array(w.memory.buffer, ptr, len).set(bytes);
    return check(w.house_load_scanned_model(h, code, ptr, len));
  } finally {
    w.house_mem_free(ptr, len);
  }
}

/** Copies every mesh (vertices, indices, optional surface, optional wear) out of WASM linear memory. */
export function readHouseMeshes(w, check, h) {
  const out = [];
  const count = check(w.house_mesh_count(h));
  for (let i = 0; i < count; i++) {
    const vlen = check(w.house_mesh_vertices_len(h, i));
    const ilen = check(w.house_mesh_indices_len(h, i));
    const slen = typeof w.house_mesh_surface_len === "function"
      ? check(w.house_mesh_surface_len(h, i))
      : 0;
    const wlen = typeof w.house_mesh_wear_len === "function"
      ? check(w.house_mesh_wear_len(h, i))
      : 0;
    out.push({
      id: i,
      vertices: new Float32Array(w.memory.buffer, w.house_mesh_vertices_ptr(h, i), vlen).slice(),
      indices: new Uint32Array(w.memory.buffer, w.house_mesh_indices_ptr(h, i), ilen).slice(),
      surface: slen > 0
        ? new Float32Array(w.memory.buffer, w.house_mesh_surface_ptr(h, i), slen).slice()
        : null,
      wear: wlen > 0
        ? new Uint8Array(w.memory.buffer, w.house_mesh_wear_ptr(h, i), wlen).slice()
        : null,
    });
  }
  return out;
}

/** Copies every procedural RGBA8 texture registered on the house scene out of WASM memory. */
export function readHouseTextures(w, check, h) {
  if (typeof w.house_texture_count !== "function") return [];
  const out = [];
  const count = check(w.house_texture_count(h));
  for (let i = 0; i < count; i++) {
    const width = check(w.house_texture_width(h, i));
    const height = check(w.house_texture_height(h, i));
    const srgb = check(w.house_texture_srgb(h, i)) !== 0;
    const plen = check(w.house_texture_pixels_len(h, i));
    out.push({
      id: i,
      width,
      height,
      srgb,
      pixels: new Uint8Array(w.memory.buffer, w.house_texture_pixels_ptr(h, i), plen).slice(),
    });
  }
  return out;
}

/** Reads the progressive scanned/1024px texture binding JSON descriptor list from WASM memory. */
export function readHouseTextureBindings(w, check, h) {
  if (
    typeof w.house_texture_bindings_len !== "function" ||
    typeof w.house_texture_bindings_ptr !== "function"
  ) {
    return [];
  }
  const len = check(w.house_texture_bindings_len(h));
  if (len <= 0) return [];
  const ptr = w.house_texture_bindings_ptr(h);
  const text = new TextDecoder().decode(new Uint8Array(w.memory.buffer, ptr, len));
  return JSON.parse(text);
}

/** Reads the per-binding requested texture tier array (`Uint32Array`) from the house residency planner. */
export function readHouseTextureNeeds(w, check, h) {
  if (
    typeof w.house_texture_needs_len !== "function" ||
    typeof w.house_texture_needs_ptr !== "function"
  ) {
    return new Uint32Array(0);
  }
  const len = check(w.house_texture_needs_len(h));
  if (len <= 0) return new Uint32Array(0);
  const ptr = w.house_texture_needs_ptr(h);
  return new Uint32Array(w.memory.buffer, ptr, len).slice();
}

/** Configures the house texture residency planner's GPU byte budget and format density multiplier. */
export function setHouseTextureBudget(w, check, h, bytes, bytesPerTexelX4 = 4) {
  if (typeof w.house_set_texture_budget !== "function") return;
  const clamped = Math.max(0, Math.floor(Number(bytes) || 0));
  const lo = clamped >>> 0;
  const hi = Math.floor(clamped / 4294967296) >>> 0;
  const mult = Math.max(1, Math.round(Number(bytesPerTexelX4) || 4)) >>> 0;
  check(w.house_set_texture_budget(h, lo, hi, mult));
}

/** Encodes one culled house frame and copies its command words out of WASM linear memory. */
export function readHouseCommands(w, check, h, width, height) {
  const len = check(w.house_encode(h, width, height));
  return new Uint32Array(w.memory.buffer, w.house_commands_ptr(h), len).slice();
}

/** Reads the player's `{ x, z, yaw, pitch }` pose out of WASM linear memory. */
export function readHousePose(w, check, h) {
  check(w.house_pose(h));
  const r = new Float64Array(w.memory.buffer, w.house_readouts_ptr(h), 4);
  return { x: r[0], z: r[1], yaw: r[2], pitch: r[3] };
}

/** Reads and parses the house readout buffer from WASM linear memory. */
export function readHouseReadouts(w, check, h, parseReadouts) {
  const len = check(w.house_readouts(h));
  return parseReadouts(new Float64Array(w.memory.buffer, w.house_readouts_ptr(h), len));
}

/** Copies the house's encoded `AcousticLayout` `Float64Array` out of WASM linear memory. */
export function readHouseAcousticLayout(w, check, h) {
  if (
    typeof w.house_acoustic_layout_len !== "function" ||
    typeof w.house_acoustic_layout_ptr !== "function"
  ) {
    return new Float64Array(0);
  }
  const len = check(w.house_acoustic_layout_len(h));
  if (len <= 0) return new Float64Array(0);
  return new Float64Array(w.memory.buffer, w.house_acoustic_layout_ptr(h), len).slice();
}

/** Copies the 28-float WebGPU Photo Mode camera block out of house WASM linear memory. */
export function readHouseTraceCamera(w, check, h, width, height) {
  const len = check(w.house_trace_camera(h, width, height));
  return new Float32Array(w.memory.buffer, w.house_trace_camera_ptr(h), len).slice();
}

/**
 * Copies two interleaved linear HDR RGB `Float32Array` buffers into house-wasm
 * linear memory and computes Rust's doubling noise estimate.
 */
export function computeHousePhotoNoise(w, halfF32, fullF32, width, height) {
  if (
    typeof w.house_photo_noise_estimate !== "function" ||
    typeof w.house_mem_alloc !== "function" ||
    typeof w.house_mem_free !== "function"
  ) {
    return -1;
  }
  const expected = (width | 0) * (height | 0) * 3;
  if (expected <= 0 || !halfF32 || !fullF32 || halfF32.length < expected || fullF32.length < expected) {
    return -1;
  }
  const byteLen = expected * 4;
  const halfPtr = w.house_mem_alloc(byteLen);
  const fullPtr = w.house_mem_alloc(byteLen);
  try {
    const halfBytes = new Uint8Array(halfF32.buffer, halfF32.byteOffset, byteLen);
    const fullBytes = new Uint8Array(fullF32.buffer, fullF32.byteOffset, byteLen);
    new Uint8Array(w.memory.buffer, halfPtr, byteLen).set(halfBytes);
    new Uint8Array(w.memory.buffer, fullPtr, byteLen).set(fullBytes);
    return w.house_photo_noise_estimate(halfPtr, fullPtr, width >>> 0, height >>> 0);
  } finally {
    w.house_mem_free(fullPtr, byteLen);
    w.house_mem_free(halfPtr, byteLen);
  }
}

/** Reads `PHOTO_NOISE_TARGET` from house-wasm. */
export function readHousePhotoNoiseTarget(w) {
  return typeof w.house_photo_noise_target === "function" ? w.house_photo_noise_target() : 0.02;
}

/** Reads `PHOTO_MAX_SPP` from house-wasm. */
export function readHousePhotoMaxSpp(w) {
  return typeof w.house_photo_max_spp === "function" ? w.house_photo_max_spp() : 256;
}

/**
 * Copies a flat interleaved `[r, g, b, ...]` GPU luminance-reduction
 * `Float32Array` into house-wasm linear memory and steps Rust auto-exposure.
 */
export function stepHouseExposureRgb(w, check, h, rgb, dt) {
  if (
    typeof w.house_step_exposure_rgb !== "function" ||
    typeof w.house_mem_alloc !== "function" ||
    typeof w.house_mem_free !== "function" ||
    !rgb ||
    rgb.length < 3
  ) {
    return false;
  }
  const byteLen = rgb.length * 4;
  const ptr = w.house_mem_alloc(byteLen);
  try {
    const srcBytes = new Uint8Array(rgb.buffer, rgb.byteOffset, byteLen);
    new Uint8Array(w.memory.buffer, ptr, byteLen).set(srcBytes);
    check(w.house_step_exposure_rgb(h, ptr, rgb.length >>> 0, dt));
    return true;
  } finally {
    w.house_mem_free(ptr, byteLen);
  }
}
