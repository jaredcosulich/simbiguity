// ice-bridge.js — thin wrapper over simbiguity-ice-wasm exports.
// All water-column density/turnover, seawater freezing & brine rejection,
// Stefan/Anderson/Lebedev growth, snow flooding, Gold load safety, 2D sea-ice
// pack ridging/leads, 3D mesh generation, and texture baking live in Rust;
// this module only copies typed arrays and JSON readouts out of WASM memory.

const utf8 = new TextDecoder();

/** Preset codes matching `PresetKind` in `crates/simbiguity-ice-wasm`. */
export const PRESETS = Object.freeze({
  turnover: 0,
  "black-ice": 1,
  "snow-flood": 2,
  "safe-load": 3,
  "polar-sea": 4,
});

/** Load category codes for `ice_set_load`. */
export const LOADS = Object.freeze({
  all: 0,
  person: 1,
  snowmobile: 2,
  car: 3,
  truck: 4,
});

function copySceneMeshes(w, h, check) {
  const count = check(w.ice_mesh_count(h));
  const hasSkin =
    typeof w.ice_mesh_skin_len === "function" &&
    typeof w.ice_mesh_skin_ptr === "function";
  const out = [];
  for (let id = 0; id < count; id++) {
    const surfaceLen = w.ice_mesh_surface_len(h, id);
    const skinLen = hasSkin ? w.ice_mesh_skin_len(h, id) : 0;
    out.push({
      id,
      vertices: new Float32Array(
        w.memory.buffer,
        w.ice_mesh_vertices_ptr(h, id),
        w.ice_mesh_vertices_len(h, id),
      ).slice(),
      indices: new Uint32Array(
        w.memory.buffer,
        w.ice_mesh_indices_ptr(h, id),
        w.ice_mesh_indices_len(h, id),
      ).slice(),
      surface: surfaceLen > 0
        ? new Float32Array(w.memory.buffer, w.ice_mesh_surface_ptr(h, id), surfaceLen).slice()
        : null,
      skin: skinLen > 0
        ? new Float32Array(w.memory.buffer, w.ice_mesh_skin_ptr(h, id), skinLen).slice()
        : null,
    });
  }
  return out;
}

function copySceneTextures(w, h, check) {
  const count = check(w.ice_texture_count(h));
  const out = [];
  for (let id = 0; id < count; id++) {
    const srgb = check(w.ice_texture_srgb(h, id)) === 1;
    out.push({
      id,
      width: w.ice_texture_width(h, id),
      height: w.ice_texture_height(h, id),
      srgb,
      pixels: new Uint8Array(
        w.memory.buffer,
        w.ice_texture_pixels_ptr(h, id),
        w.ice_texture_pixels_len(h, id),
      ).slice(),
    });
  }
  return out;
}

export class IceScene {
  constructor(w, presetCode) {
    this.w = w;
    this.handle = w.ice_new(presetCode);
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return utf8.decode(
      new Uint8Array(
        this.w.memory.buffer,
        this.w.ice_last_error_ptr(),
        this.w.ice_last_error_len(),
      ),
    );
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  advance(days) {
    return this.check(this.w.ice_advance(this.handle, days));
  }

  setWeather(airTempC, windMS, snowfallMPerDay) {
    return this.check(
      this.w.ice_set_weather(this.handle, airTempC, windMS, snowfallMPerDay),
    );
  }

  setSalinity(salinityPsu) {
    return this.check(this.w.ice_set_salinity(this.handle, salinityPsu));
  }

  setLoad(loadCode) {
    const code = typeof loadCode === "number" ? loadCode : (LOADS[loadCode] ?? 0);
    return this.check(this.w.ice_set_load(this.handle, code));
  }

  setThicknessCm(cm) {
    return this.check(this.w.ice_set_thickness(this.handle, cm));
  }

  setSnowDepthCm(cm) {
    return this.check(this.w.ice_set_snow_depth(this.handle, cm));
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.ice_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.ice_zoom(this.handle, factor));
  }

  meshVersion() {
    return this.w.ice_mesh_version(this.handle);
  }

  textureVersion() {
    return this.w.ice_texture_version(this.handle);
  }

  fingerprint() {
    return this.w.ice_fingerprint(this.handle);
  }

  profile() {
    const len = this.w.ice_profile_len(this.handle);
    if (len === 0) return new Float32Array(0);
    return new Float32Array(
      this.w.memory.buffer,
      this.w.ice_profile_ptr(this.handle),
      len,
    ).slice();
  }

  meshes() {
    return copySceneMeshes(this.w, this.handle, (c) => this.check(c));
  }

  textures() {
    return copySceneTextures(this.w, this.handle, (c) => this.check(c));
  }

  frame(width, height) {
    const { w, handle: h } = this;
    const words = this.check(w.ice_encode(h, width, height));
    return new Uint32Array(w.memory.buffer, w.ice_commands_ptr(h), words).slice();
  }

  readouts() {
    const len = this.check(this.w.ice_readouts(this.handle));
    return JSON.parse(
      utf8.decode(
        new Uint8Array(this.w.memory.buffer, this.w.ice_text_ptr(this.handle), len),
      ),
    );
  }

  free() {
    if (this.handle) {
      this.w.ice_free(this.handle);
      this.handle = 0;
    }
  }
}
