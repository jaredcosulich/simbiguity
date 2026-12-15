// surf-bridge.js — thin wrapper over simbiguity-surf-wasm exports.
// All coastal hydrodynamics (dispersion, shoaling, Snell refraction, Iribarren
// breaking, radiation stress, rip currents, swash wetness), 3D curling wave
// geometry, and PBR texture baking live in Rust; this module only copies typed
// arrays and JSON readouts out of WASM linear memory.

const utf8 = new TextDecoder();

/** Preset codes matching `PresetKind` in `crates/simbiguity-surf-wasm`. */
export const PRESETS = Object.freeze({
  spilling: 0,
  plunging: 1,
  rip: 2,
  longshore: 3,
});

export class SurfScene {
  constructor(w, presetCode) {
    this.w = w;
    this.handle = w.surf_new(presetCode);
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return utf8.decode(
      new Uint8Array(
        this.w.memory.buffer,
        this.w.surf_last_error_ptr(),
        this.w.surf_last_error_len(),
      ),
    );
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  step(dt) {
    return this.check(this.w.surf_step(this.handle, dt));
  }

  setParams(offshoreHeight, wavePeriod, angleDeg, beachSlope, hour) {
    return this.check(
      this.w.surf_set_params(
        this.handle,
        offshoreHeight,
        wavePeriod,
        angleDeg,
        beachSlope,
        hour,
      ),
    );
  }

  setCamera(yaw, pitch, distance) {
    return this.check(this.w.surf_set_camera(this.handle, yaw, pitch, distance));
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.surf_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.surf_zoom(this.handle, factor));
  }

  dropDyeAtPixel(px, py, width, height) {
    return this.check(
      this.w.surf_drop_dye_at_pixel(this.handle, px, py, width, height),
    ) === 1;
  }

  dropDyeDefault() {
    return this.check(this.w.surf_drop_dye_default(this.handle));
  }

  clearDye() {
    return this.check(this.w.surf_clear_dye(this.handle));
  }

  meshVersion() {
    return this.w.surf_mesh_version(this.handle);
  }

  fingerprint() {
    return this.w.surf_fingerprint(this.handle);
  }

  meshes() {
    const { w, handle: h } = this;
    const count = this.check(w.surf_mesh_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const surfaceLen = w.surf_mesh_surface_len(h, id);
      out.push({
        id,
        vertices: new Float32Array(
          w.memory.buffer,
          w.surf_mesh_vertices_ptr(h, id),
          w.surf_mesh_vertices_len(h, id),
        ).slice(),
        indices: new Uint32Array(
          w.memory.buffer,
          w.surf_mesh_indices_ptr(h, id),
          w.surf_mesh_indices_len(h, id),
        ).slice(),
        surface: surfaceLen > 0
          ? new Float32Array(w.memory.buffer, w.surf_mesh_surface_ptr(h, id), surfaceLen).slice()
          : null,
      });
    }
    return out;
  }

  textures() {
    const { w, handle: h } = this;
    const count = this.check(w.surf_texture_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const srgb = this.check(w.surf_texture_srgb(h, id)) === 1;
      out.push({
        id,
        width: w.surf_texture_width(h, id),
        height: w.surf_texture_height(h, id),
        srgb,
        pixels: new Uint8Array(
          w.memory.buffer,
          w.surf_texture_pixels_ptr(h, id),
          w.surf_texture_pixels_len(h, id),
        ).slice(),
      });
    }
    return out;
  }

  frame(width, height) {
    const { w, handle: h } = this;
    const words = this.check(w.surf_encode(h, width, height));
    return new Uint32Array(w.memory.buffer, w.surf_commands_ptr(h), words).slice();
  }

  readouts() {
    const len = this.check(this.w.surf_readouts(this.handle));
    return JSON.parse(
      utf8.decode(
        new Uint8Array(this.w.memory.buffer, this.w.surf_text_ptr(this.handle), len),
      ),
    );
  }

  free() {
    if (this.handle) {
      this.w.surf_free(this.handle);
      this.handle = 0;
    }
  }
}
