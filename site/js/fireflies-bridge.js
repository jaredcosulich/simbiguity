// fireflies-bridge.js — thin wrapper over simbiguity-fireflies-wasm exports.
// All Mirollo–Strogatz/Ermentrout pulse-coupled physics, Krisciunas–Schaefer
// moonlight, star dome, 562 nm bioluminescence, 8-bin brightness bucketing,
// cluster firelights, GrassLayer meadow, and 3D frame encoding live in Rust;
// this module only copies typed arrays and JSON readouts out of WASM memory.

const utf8 = new TextDecoder();

/** Decodes the last UTF-8 error message from WASM linear memory. */
export function readError(w) {
  return utf8.decode(
    new Uint8Array(w.memory.buffer, w.fireflies_last_error_ptr(), w.fireflies_last_error_len()),
  );
}

/** Copies all scene meshes out of WASM linear memory. */
export function readMeshes(w, handle, check) {
  const count = check(w.fireflies_mesh_count(handle));
  const out = [];
  for (let id = 0; id < count; id++) {
    const surfaceLen = w.fireflies_mesh_surface_len(handle, id);
    out.push({
      id,
      vertices: new Float32Array(
        w.memory.buffer,
        w.fireflies_mesh_vertices_ptr(handle, id),
        w.fireflies_mesh_vertices_len(handle, id),
      ).slice(),
      indices: new Uint32Array(
        w.memory.buffer,
        w.fireflies_mesh_indices_ptr(handle, id),
        w.fireflies_mesh_indices_len(handle, id),
      ).slice(),
      surface: surfaceLen > 0
        ? new Float32Array(
            w.memory.buffer,
            w.fireflies_mesh_surface_ptr(handle, id),
            surfaceLen,
          ).slice()
        : null,
    });
  }
  return out;
}

/** Copies all scene textures out of WASM linear memory. */
export function readTextures(w, handle, check) {
  const count = check(w.fireflies_texture_count(handle));
  const out = [];
  for (let id = 0; id < count; id++) {
    const srgb = check(w.fireflies_texture_srgb(handle, id)) === 1;
    out.push({
      id,
      width: w.fireflies_texture_width(handle, id),
      height: w.fireflies_texture_height(handle, id),
      srgb,
      pixels: new Uint8Array(
        w.memory.buffer,
        w.fireflies_texture_pixels_ptr(handle, id),
        w.fireflies_texture_pixels_len(handle, id),
      ).slice(),
    });
  }
  return out;
}

/** Parses the JSON telemetry readout buffer out of WASM linear memory. */
export function readReadouts(w, handle, check) {
  const len = check(w.fireflies_readouts(handle));
  return JSON.parse(utf8.decode(new Uint8Array(w.memory.buffer, w.fireflies_text_ptr(handle), len)));
}

/** Preset codes matching `PresetKind` in `crates/simbiguity-fireflies-wasm`. */
export const PRESETS = Object.freeze({
  dusk: 0,
  waves: 1,
  torch: 2,
  wall: 3,
});

/** Representative Smoky Mountains night Julian days for moon-phase selection. */
export const NIGHT_PRESETS = Object.freeze({
  full: 2460718.6666666665,
  quarter: 2460829.6458333335,
  new: 2460851.6458333335,
});

export class FirefliesScene {
  constructor(w, presetCode, seed = 0) {
    this.w = w;
    this.handle = w.fireflies_new(presetCode, BigInt(seed));
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return readError(this.w);
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  advance(seconds) {
    return this.check(this.w.fireflies_advance(this.handle, seconds));
  }

  setControls({ epsilon, radius, adapt, torchOn, torchPeriod, wallOn }) {
    return this.check(
      this.w.fireflies_set_controls(
        this.handle,
        epsilon,
        radius,
        adapt,
        torchOn ? 1 : 0,
        torchPeriod,
        wallOn ? 1 : 0,
      ),
    );
  }

  torchPulse(strength = 0.14) {
    return this.check(this.w.fireflies_torch_pulse(this.handle, strength));
  }

  pickTorch(px, py, width, height) {
    return this.check(this.w.fireflies_pick_torch(this.handle, px, py, width, height)) === 1;
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.fireflies_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.fireflies_zoom(this.handle, factor));
  }

  setEyeLevel(enabled) {
    return this.check(this.w.fireflies_set_eye_level(this.handle, enabled ? 1 : 0));
  }

  setNight(jd) {
    return this.check(this.w.fireflies_set_night(this.handle, jd));
  }

  orderR() {
    return this.w.fireflies_order_r(this.handle);
  }

  meanFrequencyHz() {
    return this.w.fireflies_mean_frequency_hz(this.handle);
  }

  moonLux() {
    return this.w.fireflies_moon_lux(this.handle);
  }

  meshVersion() {
    return this.w.fireflies_mesh_version(this.handle);
  }

  fingerprint() {
    return this.w.fireflies_fingerprint(this.handle);
  }

  meshes() {
    return readMeshes(this.w, this.handle, (c) => this.check(c));
  }

  textures() {
    return readTextures(this.w, this.handle, (c) => this.check(c));
  }

  frame(width, height) {
    const { w, handle: h } = this;
    const words = this.check(w.fireflies_encode(h, width, height));
    return new Uint32Array(w.memory.buffer, w.fireflies_commands_ptr(h), words).slice();
  }

  readouts() {
    return readReadouts(this.w, this.handle, (c) => this.check(c));
  }

  free() {
    if (this.handle) {
      this.w.fireflies_free(this.handle);
      this.handle = 0;
    }
  }
}
