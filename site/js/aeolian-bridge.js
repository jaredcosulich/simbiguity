// aeolian-bridge.js — thin wrapper over simbiguity-aeolian-wasm exports.
// All Bagnold threshold/flux physics, Werner cellular slab hopping, 15° lee
// shadow zones, angle-of-repose avalanching, 3D mesh building, and surface
// texture baking live in Rust; this module only copies typed arrays and JSON
// readouts out of WASM linear memory.

const utf8 = new TextDecoder();

/** Scene codes matching `SceneKind` in `crates/simbiguity-aeolian-wasm`. */
export const SCENES = Object.freeze({
  barchans: 0,
  threshold: 1,
  snowfence: 2,
  reversal: 3,
});

/** Grain material codes matching `MaterialKind` in `crates/simbiguity-aeolian-wasm`. */
export const MATERIALS = Object.freeze({
  sand: 0,
  "fine-sand": 1,
  "fresh-snow": 2,
  "old-snow": 3,
});

export class AeolianScene {
  constructor(w, sceneCode) {
    this.w = w;
    this.handle = w.aeolian_new(sceneCode);
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return utf8.decode(
      new Uint8Array(
        this.w.memory.buffer,
        this.w.aeolian_last_error_ptr(),
        this.w.aeolian_last_error_len(),
      ),
    );
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  advance(hours) {
    return this.check(this.w.aeolian_advance(this.handle, hours));
  }

  setWind(uStar, fromDeg) {
    return this.check(this.w.aeolian_set_wind(this.handle, uStar, fromDeg));
  }

  flipWind() {
    return this.check(this.w.aeolian_flip_wind(this.handle));
  }

  setMaterial(materialCodeOrSlug) {
    const code = typeof materialCodeOrSlug === "number"
      ? materialCodeOrSlug
      : (MATERIALS[materialCodeOrSlug] ?? MATERIALS.sand);
    return this.check(this.w.aeolian_set_material(this.handle, code));
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.aeolian_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.aeolian_zoom(this.handle, factor));
  }

  meshVersion() {
    return this.w.aeolian_mesh_version(this.handle);
  }

  fingerprint() {
    return this.w.aeolian_fingerprint(this.handle);
  }

  meshes() {
    const { w, handle: h } = this;
    const count = this.check(w.aeolian_mesh_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const surfaceLen = w.aeolian_mesh_surface_len(h, id);
      out.push({
        id,
        vertices: new Float32Array(
          w.memory.buffer,
          w.aeolian_mesh_vertices_ptr(h, id),
          w.aeolian_mesh_vertices_len(h, id),
        ).slice(),
        indices: new Uint32Array(
          w.memory.buffer,
          w.aeolian_mesh_indices_ptr(h, id),
          w.aeolian_mesh_indices_len(h, id),
        ).slice(),
        surface: surfaceLen > 0
          ? new Float32Array(w.memory.buffer, w.aeolian_mesh_surface_ptr(h, id), surfaceLen).slice()
          : null,
      });
    }
    return out;
  }

  textures() {
    const { w, handle: h } = this;
    const count = this.check(w.aeolian_texture_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const srgb = this.check(w.aeolian_texture_srgb(h, id)) === 1;
      out.push({
        id,
        width: w.aeolian_texture_width(h, id),
        height: w.aeolian_texture_height(h, id),
        srgb,
        pixels: new Uint8Array(
          w.memory.buffer,
          w.aeolian_texture_pixels_ptr(h, id),
          w.aeolian_texture_pixels_len(h, id),
        ).slice(),
      });
    }
    return out;
  }

  frame(width, height) {
    const { w, handle: h } = this;
    const words = this.check(w.aeolian_encode(h, width, height));
    return new Uint32Array(w.memory.buffer, w.aeolian_commands_ptr(h), words).slice();
  }

  readouts() {
    const len = this.check(this.w.aeolian_readouts(this.handle));
    return JSON.parse(
      utf8.decode(
        new Uint8Array(this.w.memory.buffer, this.w.aeolian_text_ptr(this.handle), len),
      ),
    );
  }

  free() {
    if (this.handle) {
      this.w.aeolian_free(this.handle);
      this.handle = 0;
    }
  }
}
