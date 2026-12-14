// flagship-bridge-io.js — WASM handle construction, linear-memory asset reads,
// and `.sbbake` upload helpers for `flagship-bridge.js`.

/** Constructs a WASM flagship handle, choosing the fast baked-room entry when appropriate. */
export function createFlagshipHandle(
  w,
  { preset = "noon", mode = "room", seed = 101, baked = false },
  presets,
  modes,
) {
  const presetCode = presets[preset] ?? 0;
  const modeCode = modes[mode] ?? 0;
  const seedInt = Math.max(1, Math.round(seed) | 0);
  const useFastBaked =
    baked &&
    mode === "room" &&
    (preset === "noon" || preset === "lamplight") &&
    w.render_flagship_new_baked;
  return useFastBaked
    ? w.render_flagship_new_baked(presetCode, modeCode, seedInt)
    : w.render_flagship_new(presetCode, modeCode, seedInt);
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
