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

/** Crystal growth model codes matching `CrystalView::new`. */
export const CRYSTAL_MODELS = Object.freeze({
  reiter: 0,
  "gravner-griffeath": 1,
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

export class SnowCrystal {
  constructor(w, opts = {}) {
    this.w = w;
    const rawModel = opts.model ?? "reiter";
    const modelCode = typeof rawModel === "number"
      ? rawModel
      : (CRYSTAL_MODELS[rawModel] ?? CRYSTAL_MODELS.reiter);
    const tempC = opts.tempC ?? -15;
    const supersaturation = opts.supersaturation ?? 0.24;
    const radius = opts.radius ?? 48;
    const seed = BigInt(opts.seed ?? 1);
    this.handle = w.snow_crystal_new(modelCode, tempC, supersaturation, radius, seed);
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

  setConditions(tempC, supersaturation) {
    return this.check(this.w.snow_crystal_set_conditions(this.handle, tempC, supersaturation));
  }

  step(steps = 1) {
    return this.check(this.w.snow_crystal_step(this.handle, steps));
  }

  clearPath() {
    return this.check(this.w.snow_crystal_clear_path(this.handle));
  }

  pushLayer(tempC, supersaturation, steps) {
    return this.check(this.w.snow_crystal_push_layer(this.handle, tempC, supersaturation, steps));
  }

  runPath() {
    return this.check(this.w.snow_crystal_run_path(this.handle));
  }

  growThrough(layers) {
    this.clearPath();
    for (const layer of layers) {
      this.pushLayer(layer.tempC, layer.supersat, layer.steps);
    }
    return this.runPath();
  }

  reset() {
    return this.check(this.w.snow_crystal_reset(this.handle));
  }

  render(width, height) {
    const len = this.check(this.w.snow_crystal_render(this.handle, width, height));
    const ptr = this.w.snow_crystal_pixels_ptr(this.handle);
    return new Uint8ClampedArray(this.w.memory.buffer, ptr, len).slice();
  }

  readouts() {
    const len = this.check(this.w.snow_crystal_readouts(this.handle));
    return JSON.parse(
      utf8.decode(
        new Uint8Array(this.w.memory.buffer, this.w.snow_crystal_text_ptr(this.handle), len),
      ),
    );
  }

  fingerprint() {
    return this.w.snow_crystal_fingerprint(this.handle);
  }

  free() {
    if (this.handle) {
      this.w.snow_crystal_free(this.handle);
      this.handle = 0;
    }
  }
}
