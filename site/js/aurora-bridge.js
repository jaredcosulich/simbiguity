// aurora-bridge.js — thin wrapper over simbiguity-aurora-wasm exports.
// All magnetic dipole field evaluation, symplectic Boris charged-particle
// integration, Chapman spectral emission & collisional quenching,
// Kelvin-Helmholtz curtain folding, 3D arctic fjord geometry, and HDR/PBR
// draw-command encoding live in Rust; this module only copies typed arrays
// and JSON readouts out of WASM linear memory.

const utf8 = new TextDecoder();

/** Preset codes matching `PresetKind` in `crates/simbiguity-aurora-wasm`. */
export const PRESETS = Object.freeze({
  quiet: 0,
  substorm: 1,
  sar: 2,
  dipole: 3,
});

export class AuroraScene {
  constructor(w, presetCode) {
    this.w = w;
    this.handle = w.aurora_new(presetCode);
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return utf8.decode(
      new Uint8Array(
        this.w.memory.buffer,
        this.w.aurora_last_error_ptr(),
        this.w.aurora_last_error_len(),
      ),
    );
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  step(dtSeconds) {
    return this.check(this.w.aurora_step(this.handle, dtSeconds));
  }

  setParams(kp, energyKev) {
    return this.check(this.w.aurora_set_params(this.handle, kp, energyKev));
  }

  triggerSubstorm(strength = 1.6) {
    return this.check(this.w.aurora_trigger_substorm(this.handle, strength));
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.aurora_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.aurora_zoom(this.handle, factor));
  }

  setCamera(yaw, pitch, distance) {
    return this.check(this.w.aurora_set_camera(this.handle, yaw, pitch, distance));
  }

  meshVersion() {
    return this.w.aurora_mesh_version(this.handle);
  }

  meshCount() {
    return this.check(this.w.aurora_mesh_count(this.handle));
  }

  meshVersionAt(id) {
    return this.w.aurora_mesh_version_at(this.handle, id);
  }

  mesh(id) {
    const { w, handle: h } = this;
    const surfaceLen = w.aurora_mesh_surface_len(h, id);
    return {
      id,
      vertices: new Float32Array(
        w.memory.buffer,
        w.aurora_mesh_vertices_ptr(h, id),
        w.aurora_mesh_vertices_len(h, id),
      ).slice(),
      indices: new Uint32Array(
        w.memory.buffer,
        w.aurora_mesh_indices_ptr(h, id),
        w.aurora_mesh_indices_len(h, id),
      ).slice(),
      surface: surfaceLen > 0
        ? new Float32Array(w.memory.buffer, w.aurora_mesh_surface_ptr(h, id), surfaceLen).slice()
        : null,
    };
  }

  textureCount() {
    return this.check(this.w.aurora_texture_count(this.handle));
  }

  textureVersion(id) {
    return this.w.aurora_texture_version(this.handle, id);
  }

  texture(id) {
    const { w, handle: h } = this;
    const srgb = this.check(w.aurora_texture_srgb(h, id)) === 1;
    return {
      id,
      width: w.aurora_texture_width(h, id),
      height: w.aurora_texture_height(h, id),
      srgb,
      pixels: new Uint8Array(
        w.memory.buffer,
        w.aurora_texture_pixels_ptr(h, id),
        w.aurora_texture_pixels_len(h, id),
      ).slice(),
    };
  }

  fingerprint() {
    return this.w.aurora_fingerprint(this.handle);
  }

  meshes() {
    const count = this.meshCount();
    const out = [];
    for (let id = 0; id < count; id++) {
      out.push(this.mesh(id));
    }
    return out;
  }

  textures() {
    const count = this.textureCount();
    const out = [];
    for (let id = 0; id < count; id++) {
      out.push(this.texture(id));
    }
    return out;
  }

  frame(width, height) {
    const { w, handle: h } = this;
    const words = this.check(w.aurora_encode(h, width, height));
    return new Uint32Array(w.memory.buffer, w.aurora_commands_ptr(h), words).slice();
  }

  readouts() {
    const len = this.check(this.w.aurora_readouts(this.handle));
    return JSON.parse(
      utf8.decode(
        new Uint8Array(this.w.memory.buffer, this.w.aurora_text_ptr(this.handle), len),
      ),
    );
  }

  free() {
    if (this.handle) {
      this.w.aurora_free(this.handle);
      this.handle = 0;
    }
  }
}
