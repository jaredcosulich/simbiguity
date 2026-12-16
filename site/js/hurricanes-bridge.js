// hurricanes-bridge.js — thin wrapper over simbiguity-hurricanes-wasm exports.
// All tropical-cyclone physics (Coriolis, gradient-wind balance, Holland 1980
// profile, Emanuel potential intensity via simbiguity-weather, Kaplan-DeMaria
// landfall decay, storm surge, spiral cloud coverage, and 3D scene encoding)
// live in Rust; this module only copies typed arrays and JSON readouts out of
// WASM linear memory.

const utf8 = new TextDecoder();

/** Preset codes matching `PresetKind` in `crates/simbiguity-hurricanes-wasm`. */
export const PRESETS = Object.freeze({
  orbit: 0,
  eye: 1,
  "sst-warm": 2,
  landfall: 3,
  southern: 4,
  equator: 5,
});

/** Camera mode codes matching `CameraMode` in `crates/simbiguity-hurricanes-wasm`. */
export const CAMERA_MODES = Object.freeze({
  orbit: 0,
  eye: 1,
});

function readLastError(w) {
  return utf8.decode(
    new Uint8Array(w.memory.buffer, w.hurricanes_last_error_ptr(), w.hurricanes_last_error_len()),
  );
}

function readMeshes(w, h, check) {
  const count = check(w.hurricanes_mesh_count(h));
  const out = [];
  for (let id = 0; id < count; id++) {
    const surfaceLen = w.hurricanes_mesh_surface_len(h, id);
    out.push({
      id,
      vertices: new Float32Array(
        w.memory.buffer,
        w.hurricanes_mesh_vertices_ptr(h, id),
        w.hurricanes_mesh_vertices_len(h, id),
      ).slice(),
      indices: new Uint32Array(
        w.memory.buffer,
        w.hurricanes_mesh_indices_ptr(h, id),
        w.hurricanes_mesh_indices_len(h, id),
      ).slice(),
      surface: surfaceLen > 0
        ? new Float32Array(w.memory.buffer, w.hurricanes_mesh_surface_ptr(h, id), surfaceLen).slice()
        : null,
    });
  }
  return out;
}

function readTextures(w, h, check) {
  const count = check(w.hurricanes_texture_count(h));
  const out = [];
  for (let id = 0; id < count; id++) {
    const srgb = check(w.hurricanes_texture_srgb(h, id)) === 1;
    out.push({
      id,
      width: w.hurricanes_texture_width(h, id),
      height: w.hurricanes_texture_height(h, id),
      srgb,
      pixels: new Uint8Array(
        w.memory.buffer,
        w.hurricanes_texture_pixels_ptr(h, id),
        w.hurricanes_texture_pixels_len(h, id),
      ).slice(),
    });
  }
  return out;
}

function readCloudVolume(w, h) {
  const size = w.hurricanes_cloud_volume_size(h);
  const len = w.hurricanes_cloud_volume_len(h);
  if (!size || !len) return null;
  return {
    size,
    data: new Uint8Array(w.memory.buffer, w.hurricanes_cloud_volume_ptr(h), len).slice(),
  };
}

export class HurricaneScene {
  constructor(w, presetCode = PRESETS.orbit) {
    this.w = w;
    this.handle = w.hurricanes_new(presetCode >>> 0);
    if (this.handle === 0) throw new Error(readLastError(w));
  }

  lastError() {
    return readLastError(this.w);
  }

  check(code) {
    if (code < 0) throw new Error(readLastError(this.w));
    return code;
  }

  setPreset(presetCode) {
    return this.check(this.w.hurricanes_preset(this.handle, presetCode >>> 0));
  }

  step(hours) {
    return this.check(this.w.hurricanes_step(this.handle, hours));
  }

  setSst(sstC) {
    return this.check(this.w.hurricanes_set_sst(this.handle, sstC));
  }

  setOutflow(outflowC) {
    return this.check(this.w.hurricanes_set_outflow(this.handle, outflowC));
  }

  setLatitude(latDeg) {
    return this.check(this.w.hurricanes_set_latitude(this.handle, latDeg));
  }

  setTrack(steerX, steerY) {
    return this.check(this.w.hurricanes_set_track(this.handle, steerX, steerY));
  }

  setLandfall(enable) {
    return this.check(this.w.hurricanes_landfall(this.handle, enable ? 1 : 0));
  }

  setCameraMode(modeCode) {
    return this.check(this.w.hurricanes_set_camera_mode(this.handle, modeCode >>> 0));
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.hurricanes_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.hurricanes_zoom(this.handle, factor));
  }

  meshVersion() {
    return this.w.hurricanes_mesh_version(this.handle);
  }

  textureVersion() {
    return this.w.hurricanes_texture_version(this.handle);
  }

  fingerprint() {
    return this.w.hurricanes_fingerprint(this.handle);
  }

  meshes() {
    return readMeshes(this.w, this.handle, (c) => this.check(c));
  }

  textures() {
    return readTextures(this.w, this.handle, (c) => this.check(c));
  }

  cloudVolume() {
    return readCloudVolume(this.w, this.handle);
  }

  frame(width, height) {
    const words = this.check(this.w.hurricanes_encode(this.handle, width, height));
    return new Uint32Array(this.w.memory.buffer, this.w.hurricanes_commands_ptr(this.handle), words).slice();
  }

  readouts() {
    const len = this.check(this.w.hurricanes_readouts(this.handle));
    if (len === 0) return null;
    const bytes = new Uint8Array(this.w.memory.buffer, this.w.hurricanes_text_ptr(this.handle), len);
    return JSON.parse(utf8.decode(bytes));
  }

  free() {
    if (this.handle !== 0) {
      this.w.hurricanes_free(this.handle);
      this.handle = 0;
    }
  }
}
