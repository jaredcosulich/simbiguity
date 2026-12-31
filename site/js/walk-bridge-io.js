// walk-bridge-io.js — WASM linear-memory mesh, texture, acoustic layout, and
// GPU luminance-reduction RGB upload helpers for `walk-bridge.js`.

/** Copies every mesh (vertices, indices, optional surface) out of walk WASM memory. */
export function readWalkMeshes(w, check, h) {
  const out = [];
  const count = check(w.walk_mesh_count(h));
  for (let i = 0; i < count; i++) {
    const vlen = check(w.walk_mesh_vertices_len(h, i));
    const ilen = check(w.walk_mesh_indices_len(h, i));
    const slen = typeof w.walk_mesh_surface_len === "function"
      ? check(w.walk_mesh_surface_len(h, i))
      : 0;
    out.push({
      id: i,
      vertices: new Float32Array(w.memory.buffer, w.walk_mesh_vertices_ptr(h, i), vlen).slice(),
      indices: new Uint32Array(w.memory.buffer, w.walk_mesh_indices_ptr(h, i), ilen).slice(),
      surface: slen > 0
        ? new Float32Array(w.memory.buffer, w.walk_mesh_surface_ptr(h, i), slen).slice()
        : null,
    });
  }
  return out;
}

/** Copies every procedural RGBA8 texture registered on the walk scene out of WASM memory. */
export function readWalkTextures(w, check, h) {
  if (typeof w.walk_texture_count !== "function") return [];
  const out = [];
  const count = check(w.walk_texture_count(h));
  for (let i = 0; i < count; i++) {
    const width = check(w.walk_texture_width(h, i));
    const height = check(w.walk_texture_height(h, i));
    const srgb = check(w.walk_texture_srgb(h, i)) !== 0;
    const plen = check(w.walk_texture_pixels_len(h, i));
    out.push({
      id: i,
      width,
      height,
      srgb,
      pixels: new Uint8Array(w.memory.buffer, w.walk_texture_pixels_ptr(h, i), plen).slice(),
    });
  }
  return out;
}

/**
 * Copies a flat interleaved `[r, g, b, ...]` GPU luminance-reduction RGB frame
 * into the walk bridge's scratch buffer and steps Rust auto-exposure. Returns
 * `true` when stepped via GPU pixels, `false` when the caller should fall back.
 */
export function stepWalkExposureRgb(w, check, h, rgb, dt) {
  if (
    typeof w.walk_lum_buf_ptr !== "function" ||
    typeof w.walk_step_exposure_rgb !== "function" ||
    !rgb ||
    rgb.length < 3
  ) {
    return false;
  }
  const len = Math.min(rgb.length, 16 * 16 * 3);
  const ptr = w.walk_lum_buf_ptr(h);
  if (!ptr) return false;
  new Float32Array(w.memory.buffer, ptr, len).set(rgb.subarray(0, len));
  check(w.walk_step_exposure_rgb(h, len >>> 0, dt));
  return true;
}

/** Copies the walk scene's encoded `AcousticLayout` `Float64Array` out of WASM memory. */
export function readWalkAcousticLayout(w, check, h) {
  if (
    typeof w.walk_acoustic_layout_len !== "function" ||
    typeof w.walk_acoustic_layout_ptr !== "function"
  ) {
    return new Float64Array(0);
  }
  const len = check(w.walk_acoustic_layout_len(h));
  if (len <= 0) return new Float64Array(0);
  return new Float64Array(w.memory.buffer, w.walk_acoustic_layout_ptr(h), len).slice();
}
