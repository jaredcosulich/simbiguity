// house-bridge-io.js — WASM handle construction, linear-memory asset reads,
// and `.sbmesh` scanned model upload helpers for `house-bridge.js`.

/** Constructs a WASM house handle, using `house_new_with_seed` when a seed is provided. */
export function createHouseHandle(w, seed = null) {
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

/** Copies every mesh (vertices, indices, optional surface) out of WASM linear memory. */
export function readHouseMeshes(w, check, h) {
  const out = [];
  const count = check(w.house_mesh_count(h));
  for (let i = 0; i < count; i++) {
    const vlen = check(w.house_mesh_vertices_len(h, i));
    const ilen = check(w.house_mesh_indices_len(h, i));
    const slen = typeof w.house_mesh_surface_len === "function"
      ? check(w.house_mesh_surface_len(h, i))
      : 0;
    out.push({
      id: i,
      vertices: new Float32Array(w.memory.buffer, w.house_mesh_vertices_ptr(h, i), vlen).slice(),
      indices: new Uint32Array(w.memory.buffer, w.house_mesh_indices_ptr(h, i), ilen).slice(),
      surface: slen > 0
        ? new Float32Array(w.memory.buffer, w.house_mesh_surface_ptr(h, i), slen).slice()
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
