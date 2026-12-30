// lava-bridge.js — thin wrapper over simbiguity-lava-wasm exports.
// All Bingham/Jeffreys gravity-current physics, Giordano et al. (2008) VFT
// viscosity, crystallinity yield stress, radiative/conductive cooling, 3D mesh
// building, and black-body texture baking live in Rust; this module only copies
// typed arrays and JSON readouts out of WASM linear memory.

const utf8 = new TextDecoder();

/** Scene codes matching `SceneKind` in `crates/simbiguity-lava-wasm`. */
export const SCENES = Object.freeze({
  channel: 0,
  stall: 1,
  compare: 2,
});

/** Magma composition codes matching `lava_set_kind` in `crates/simbiguity-lava-wasm`. */
export const LAVA_KINDS = Object.freeze({
  basalt: 0,
  andesite: 1,
});

export class LavaScene {
  constructor(w, sceneCode) {
    this.w = w;
    this.handle = w.lava_new(sceneCode);
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return utf8.decode(
      new Uint8Array(
        this.w.memory.buffer,
        this.w.lava_last_error_ptr(),
        this.w.lava_last_error_len(),
      ),
    );
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  advance(seconds) {
    return this.check(this.w.lava_advance(this.handle, seconds));
  }

  setVent(effusionRate, tempK) {
    return this.check(this.w.lava_set_vent(this.handle, effusionRate, tempK));
  }

  setKind(kindOrCode) {
    const code = typeof kindOrCode === "number"
      ? kindOrCode
      : (LAVA_KINDS[kindOrCode] ?? LAVA_KINDS.basalt);
    return this.check(this.w.lava_set_kind(this.handle, code));
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.lava_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.lava_zoom(this.handle, factor));
  }

  meshVersion() {
    return this.w.lava_mesh_version(this.handle) >>> 0;
  }

  textureVersion() {
    return this.w.lava_texture_version(this.handle) >>> 0;
  }

  fingerprint() {
    return this.w.lava_fingerprint(this.handle);
  }

  meshes() {
    const { w, handle: h } = this;
    const count = this.check(w.lava_mesh_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const surfaceLen = w.lava_mesh_surface_len(h, id);
      out.push({
        id,
        vertices: new Float32Array(
          w.memory.buffer,
          w.lava_mesh_vertices_ptr(h, id),
          w.lava_mesh_vertices_len(h, id),
        ).slice(),
        indices: new Uint32Array(
          w.memory.buffer,
          w.lava_mesh_indices_ptr(h, id),
          w.lava_mesh_indices_len(h, id),
        ).slice(),
        surface: surfaceLen > 0
          ? new Float32Array(w.memory.buffer, w.lava_mesh_surface_ptr(h, id), surfaceLen).slice()
          : null,
      });
    }
    return out;
  }

  textures() {
    const { w, handle: h } = this;
    const count = this.check(w.lava_texture_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const srgb = this.check(w.lava_texture_srgb(h, id)) === 1;
      out.push({
        id,
        width: w.lava_texture_width(h, id),
        height: w.lava_texture_height(h, id),
        srgb,
        pixels: new Uint8Array(
          w.memory.buffer,
          w.lava_texture_pixels_ptr(h, id),
          w.lava_texture_pixels_len(h, id),
        ).slice(),
      });
    }
    return out;
  }

  frame(width, height) {
    const { w, handle: h } = this;
    const words = this.check(w.lava_encode(h, width, height));
    return new Uint32Array(w.memory.buffer, w.lava_commands_ptr(h), words).slice();
  }

  readouts() {
    const len = this.check(this.w.lava_readouts(this.handle));
    return JSON.parse(
      utf8.decode(
        new Uint8Array(this.w.memory.buffer, this.w.lava_text_ptr(this.handle), len),
      ),
    );
  }

  free() {
    if (this.handle) {
      this.w.lava_free(this.handle);
      this.handle = 0;
    }
  }
}
