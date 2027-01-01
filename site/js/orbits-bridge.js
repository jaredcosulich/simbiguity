// orbits-bridge.js — thin wrapper over simbiguity-orbits-wasm exports.
// All celestial mechanics, symplectic integration, Lagrange point solving,
// Hohmann transfers, mean-motion resonance classification, procedural planet
// textures, bright-star sky projection, and 3D scene encoding live in Rust;
// this module only copies typed arrays and JSON readouts out of WASM memory.

const utf8 = new TextDecoder();

/** Preset codes matching `PresetKind` in `crates/simbiguity-orbits-wasm`. */
export const PRESETS = Object.freeze({
  inner: 0,
  hohmann: 1,
  trojans: 2,
  resonance: 3,
  showdown: 4,
  kozai: 5,
});

/** Scale mode codes matching `ScaleMode` in `crates/simbiguity-orbits-wasm`. */
export const SCALES = Object.freeze({
  orrery: 0,
  true: 1,
});

/** Integrator codes matching `orbits_set_integrator`. */
export const INTEGRATORS = Object.freeze({
  yoshida4: 0,
  leapfrog: 1,
  "wisdom-holman": 2,
  rk4: 3,
});

/** Hohmann transfer target codes matching `orbits_launch_hohmann`. */
export const TARGETS = Object.freeze({
  mars: 0,
  venus: 1,
  jupiter: 2,
});

export class OrbitsScene {
  constructor(w, presetCode = 0, seed = 42) {
    this.w = w;
    this.handle = w.orbits_new(presetCode >>> 0, seed >>> 0);
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return utf8.decode(
      new Uint8Array(
        this.w.memory.buffer,
        this.w.orbits_last_error_ptr(),
        this.w.orbits_last_error_len(),
      ),
    );
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  step(days) {
    return this.check(this.w.orbits_step(this.handle, days));
  }

  setScaleMode(mode) {
    const code = typeof mode === "number" ? mode : (SCALES[mode] ?? 0);
    return this.check(this.w.orbits_set_scale_mode(this.handle, code >>> 0));
  }

  setTimeRate(daysPerSec) {
    return this.check(this.w.orbits_set_time_rate(this.handle, daysPerSec));
  }

  setIntegrator(integrator) {
    const code = typeof integrator === "number" ? integrator : (INTEGRATORS[integrator] ?? 0);
    return this.check(this.w.orbits_set_integrator(this.handle, code >>> 0));
  }

  launchHohmann(target = 0) {
    const code = typeof target === "number" ? target : (TARGETS[target] ?? 0);
    return this.check(this.w.orbits_launch_hohmann(this.handle, code >>> 0));
  }

  addTrojans(count = 48) {
    return this.check(this.w.orbits_add_trojans(this.handle, count >>> 0));
  }

  setKozaiInclination(inclinationDeg) {
    return this.check(this.w.orbits_set_kozai_inclination(this.handle, inclinationDeg));
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.orbits_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.orbits_zoom(this.handle, factor));
  }

  setCamera(yaw, pitch, dist) {
    return this.check(this.w.orbits_set_camera(this.handle, yaw, pitch, dist));
  }

  meshVersion() {
    return this.w.orbits_mesh_version(this.handle);
  }

  fingerprint() {
    return this.w.orbits_fingerprint(this.handle);
  }

  meshes() {
    const { w, handle: h } = this;
    const count = this.check(w.orbits_mesh_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const surfaceLen = w.orbits_mesh_surface_len(h, id);
      out.push({
        id,
        vertices: new Float32Array(
          w.memory.buffer,
          w.orbits_mesh_vertices_ptr(h, id),
          w.orbits_mesh_vertices_len(h, id),
        ).slice(),
        indices: new Uint32Array(
          w.memory.buffer,
          w.orbits_mesh_indices_ptr(h, id),
          w.orbits_mesh_indices_len(h, id),
        ).slice(),
        surface: surfaceLen > 0
          ? new Float32Array(w.memory.buffer, w.orbits_mesh_surface_ptr(h, id), surfaceLen).slice()
          : null,
      });
    }
    return out;
  }

  textures() {
    const { w, handle: h } = this;
    const count = this.check(w.orbits_texture_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const srgb = this.check(w.orbits_texture_srgb(h, id)) === 1;
      out.push({
        id,
        width: w.orbits_texture_width(h, id),
        height: w.orbits_texture_height(h, id),
        srgb,
        pixels: new Uint8Array(
          w.memory.buffer,
          w.orbits_texture_pixels_ptr(h, id),
          w.orbits_texture_pixels_len(h, id),
        ).slice(),
      });
    }
    return out;
  }

  frame(width, height) {
    const { w, handle: h } = this;
    const words = this.check(w.orbits_frame(h, width, height));
    return new Uint32Array(w.memory.buffer, w.orbits_commands_ptr(h), words).slice();
  }

  readouts() {
    const len = this.check(this.w.orbits_readouts(this.handle));
    return JSON.parse(
      utf8.decode(
        new Uint8Array(this.w.memory.buffer, this.w.orbits_readouts_ptr(this.handle), len),
      ),
    );
  }

  free() {
    if (this.handle) {
      this.w.orbits_free(this.handle);
      this.handle = 0;
    }
  }
}
