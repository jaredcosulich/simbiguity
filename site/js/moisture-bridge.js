// moisture-bridge.js — thin wrapper over simbiguity-moisture-wasm exports.
// All simulation physics and texture baking live in Rust; this file only
// copies typed arrays and JSON readouts out of WASM linear memory.

const utf8 = new TextDecoder();

/** Scene codes matching `SceneKind` in `crates/simbiguity-moisture-wasm`. */
export const SCENES = Object.freeze({
  paper: 0,
  cloth: 1,
  glass: 2,
  plaster: 3,
});

/** Liquid codes matching `LiquidKind` in `crates/simbiguity-moisture-wasm`. */
export const LIQUIDS = Object.freeze({
  water: 0,
  tea: 1,
  coffee: 2,
  ink: 3,
});

export class MoistureScene {
  constructor(w, sceneCode) {
    this.w = w;
    this.handle = w.moisture_new(sceneCode);
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return utf8.decode(
      new Uint8Array(
        this.w.memory.buffer,
        this.w.moisture_last_error_ptr(),
        this.w.moisture_last_error_len(),
      ),
    );
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  advance(seconds) {
    return this.check(this.w.moisture_advance(this.handle, seconds));
  }

  drip(u, v, liquidCode) {
    return this.check(this.w.moisture_drip(this.handle, u, v, liquidCode));
  }

  dripScreen(px, py, width, height, liquidCode) {
    return this.check(
      this.w.moisture_drip_screen(this.handle, px, py, width, height, liquidCode),
    ) === 1;
  }

  setAir(tempC, relativeHumidity) {
    return this.check(this.w.moisture_set_air(this.handle, tempC, relativeHumidity));
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.moisture_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.moisture_zoom(this.handle, factor));
  }

  meshes() {
    const { w, handle: h } = this;
    const count = this.check(w.moisture_mesh_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const surfaceLen = w.moisture_mesh_surface_len(h, id);
      out.push({
        id,
        vertices: new Float32Array(
          w.memory.buffer,
          w.moisture_mesh_vertices_ptr(h, id),
          w.moisture_mesh_vertices_len(h, id),
        ).slice(),
        indices: new Uint32Array(
          w.memory.buffer,
          w.moisture_mesh_indices_ptr(h, id),
          w.moisture_mesh_indices_len(h, id),
        ).slice(),
        surface: surfaceLen > 0
          ? new Float32Array(w.memory.buffer, w.moisture_mesh_surface_ptr(h, id), surfaceLen).slice()
          : null,
      });
    }
    return out;
  }

  textures() {
    const { w, handle: h } = this;
    const count = this.check(w.moisture_texture_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const srgb = this.check(w.moisture_texture_srgb(h, id)) === 1;
      out.push({
        id,
        width: w.moisture_texture_width(h, id),
        height: w.moisture_texture_height(h, id),
        srgb,
        pixels: new Uint8Array(
          w.memory.buffer,
          w.moisture_texture_pixels_ptr(h, id),
          w.moisture_texture_pixels_len(h, id),
        ).slice(),
      });
    }
    return out;
  }

  frame(width, height) {
    const { w, handle: h } = this;
    const words = this.check(w.moisture_encode(h, width, height));
    return new Uint32Array(w.memory.buffer, w.moisture_commands_ptr(h), words).slice();
  }

  readouts() {
    const len = this.check(this.w.moisture_readouts(this.handle));
    return JSON.parse(
      utf8.decode(
        new Uint8Array(this.w.memory.buffer, this.w.moisture_text_ptr(this.handle), len),
      ),
    );
  }

  free() {
    if (this.handle) {
      this.w.moisture_free(this.handle);
      this.handle = 0;
    }
  }
}
