// snow-bridge.js — thin wrapper over simbiguity-snow-wasm exports.
// All snowpack accumulation, compaction, energy-balance melting, Stefan ice
// growth, and snow-mask texture baking live in Rust; this module only copies
// typed arrays and JSON readouts out of WASM linear memory.

const utf8 = new TextDecoder();

/** Scene codes matching `SceneKind` in `crates/simbiguity-snow-wasm`. */
export const SCENES = Object.freeze({
  overnight: 0,
  thaw: 1,
  pond: 2,
  steep: 3,
  warm: 4,
});

export class SnowScene {
  constructor(w, sceneCode) {
    this.w = w;
    this.handle = w.snow_new(sceneCode);
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return utf8.decode(
      new Uint8Array(
        this.w.memory.buffer,
        this.w.snow_last_error_ptr(),
        this.w.snow_last_error_len(),
      ),
    );
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  advance(seconds) {
    return this.check(this.w.snow_advance(this.handle, seconds));
  }

  setTemp(tempC) {
    return this.check(this.w.snow_set_temp(this.handle, tempC));
  }

  setPrecip(mmPerH) {
    return this.check(this.w.snow_set_precip(this.handle, mmPerH));
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.snow_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.snow_zoom(this.handle, factor));
  }

  fingerprint() {
    return this.w.snow_fingerprint(this.handle);
  }

  meshes() {
    const { w, handle: h } = this;
    const count = this.check(w.snow_mesh_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const surfaceLen = w.snow_mesh_surface_len(h, id);
      out.push({
        id,
        vertices: new Float32Array(
          w.memory.buffer,
          w.snow_mesh_vertices_ptr(h, id),
          w.snow_mesh_vertices_len(h, id),
        ).slice(),
        indices: new Uint32Array(
          w.memory.buffer,
          w.snow_mesh_indices_ptr(h, id),
          w.snow_mesh_indices_len(h, id),
        ).slice(),
        surface: surfaceLen > 0
          ? new Float32Array(w.memory.buffer, w.snow_mesh_surface_ptr(h, id), surfaceLen).slice()
          : null,
      });
    }
    return out;
  }

  textures() {
    const { w, handle: h } = this;
    const count = this.check(w.snow_texture_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const srgb = this.check(w.snow_texture_srgb(h, id)) === 1;
      out.push({
        id,
        width: w.snow_texture_width(h, id),
        height: w.snow_texture_height(h, id),
        srgb,
        pixels: new Uint8Array(
          w.memory.buffer,
          w.snow_texture_pixels_ptr(h, id),
          w.snow_texture_pixels_len(h, id),
        ).slice(),
      });
    }
    return out;
  }

  frame(width, height) {
    const { w, handle: h } = this;
    const words = this.check(w.snow_encode(h, width, height));
    return new Uint32Array(w.memory.buffer, w.snow_commands_ptr(h), words).slice();
  }

  readouts() {
    const len = this.check(this.w.snow_readouts(this.handle));
    return JSON.parse(
      utf8.decode(
        new Uint8Array(this.w.memory.buffer, this.w.snow_text_ptr(this.handle), len),
      ),
    );
  }

  free() {
    if (this.handle) {
      this.w.snow_free(this.handle);
      this.handle = 0;
    }
  }
}
