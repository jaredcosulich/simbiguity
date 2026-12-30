// quakes-bridge.js — thin copy layer over simbiguity-quakes-wasm exports.
// All fault mechanics, Newmark-beta SDOF building dynamics, wave propagation,
// 3D cutaway mesh building, and PBR scene encoding live in Rust; this module
// only copies typed arrays out of WASM linear memory.

const utf8 = new TextDecoder();

/** Scene codes matching `crates/simbiguity-quakes-wasm`. */
export const SCENES = Object.freeze({
  block: 0,
  ofc: 1,
  triangulate: 2,
  waves: 3,
  town: 4,
});

/** Copies a single 3D mesh descriptor from WASM linear memory. */
export function readMeshDescriptor(w, id) {
  const vLen = w.quakes_mesh_vertices_len(id) >>> 0;
  const iLen = w.quakes_mesh_indices_len(id) >>> 0;
  const sLen = w.quakes_mesh_surface_len(id) >>> 0;
  return {
    id,
    vertices:
      vLen > 0
        ? new Float32Array(w.memory.buffer, w.quakes_mesh_vertices_ptr(id), vLen).slice()
        : new Float32Array(0),
    indices:
      iLen > 0
        ? new Uint32Array(w.memory.buffer, w.quakes_mesh_indices_ptr(id), iLen).slice()
        : new Uint32Array(0),
    surface:
      sLen > 0
        ? new Float32Array(w.memory.buffer, w.quakes_mesh_surface_ptr(id), sLen).slice()
        : null,
  };
}

/** Copies all 3D mesh vertex, index, and surface descriptors from WASM linear memory. */
export function readMeshDescriptors(w, check) {
  const count = check(w.quakes_mesh_count());
  const out = [];
  for (let id = 0; id < count; id++) {
    out.push(readMeshDescriptor(w, id));
  }
  return out;
}

/** Copies only 3D meshes whose per-item version changed relative to `seenVersions`. */
export function readChangedMeshDescriptors(w, check, seenVersions) {
  if (typeof w.quakes_mesh_item_version !== "function") {
    return readMeshDescriptors(w, check);
  }
  const count = check(w.quakes_mesh_count());
  const out = [];
  for (let id = 0; id < count; id++) {
    const ver = w.quakes_mesh_item_version(id >>> 0) >>> 0;
    if (seenVersions.get(id) !== ver) {
      seenVersions.set(id, ver);
      out.push(readMeshDescriptor(w, id));
    }
  }
  return out;
}

/** Copies a single 3D texture descriptor from WASM linear memory. */
export function readTextureDescriptor(w, check, id) {
  const srgb = check(w.quakes_texture_srgb(id)) === 1;
  const pLen = w.quakes_texture_pixels_len(id) >>> 0;
  return {
    id,
    width: w.quakes_texture_width(id) >>> 0,
    height: w.quakes_texture_height(id) >>> 0,
    srgb,
    pixels:
      pLen > 0
        ? new Uint8Array(w.memory.buffer, w.quakes_texture_pixels_ptr(id), pLen).slice()
        : new Uint8Array(0),
  };
}

/** Copies all 3D texture metadata and RGBA8 pixel arrays from WASM linear memory. */
export function readTextureDescriptors(w, check) {
  const count = check(w.quakes_texture_count());
  const out = [];
  for (let id = 0; id < count; id++) {
    out.push(readTextureDescriptor(w, check, id));
  }
  return out;
}

/** Copies only 3D textures whose per-item version changed relative to `seenVersions`. */
export function readChangedTextureDescriptors(w, check, seenVersions) {
  if (typeof w.quakes_texture_item_version !== "function") {
    return readTextureDescriptors(w, check);
  }
  const count = check(w.quakes_texture_count());
  const out = [];
  for (let id = 0; id < count; id++) {
    const ver = w.quakes_texture_item_version(id >>> 0) >>> 0;
    if (seenVersions.get(id) !== ver) {
      seenVersions.set(id, ver);
      out.push(readTextureDescriptor(w, check, id));
    }
  }
  return out;
}

/** Decodes the packed `Float64Array` building readout buffer (`5 * N` values). */
export function readBuildingSummaries(w) {
  const len = w.quakes_buildings_len() >>> 0;
  if (len < 5) return [];
  const raw = new Float64Array(w.memory.buffer, w.quakes_buildings_ptr(), len).slice();
  const out = [];
  for (let i = 0; i + 4 < raw.length; i += 5) {
    out.push({
      storeys: Math.round(raw[i]),
      periodS: raw[i + 1],
      roofDriftM: raw[i + 2],
      driftRatio: raw[i + 3],
      peakDriftRatio: raw[i + 4],
    });
  }
  return out;
}

export class QuakesBridge {
  constructor(w) {
    this.w = w;
  }

  lastError() {
    return utf8.decode(
      new Uint8Array(
        this.w.memory.buffer,
        this.w.quakes_last_error_ptr(),
        this.w.quakes_last_error_len(),
      ),
    );
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError() || "quakes WASM error");
    return code;
  }

  createScene(sceneCode, paramA = 6.0, paramB = 10.0, seed = 42) {
    const code = typeof sceneCode === "number" ? sceneCode : (SCENES[sceneCode] ?? SCENES.town);
    return this.check(this.w.quakes_new(code, paramA, paramB, seed >>> 0));
  }

  step(steps = 1, dt = 1 / 30) {
    return this.check(this.w.quakes_step(steps >>> 0, dt));
  }

  setParams(paramA, paramB = -1, paramC = -1) {
    return this.check(this.w.quakes_set_params(paramA, paramB, paramC));
  }

  dragDriver(value, isAbsolute = false) {
    return this.check(this.w.quakes_drag_driver(value, isAbsolute ? 1 : 0));
  }

  triggerQuake(xKm, yKm, magnitude = -1) {
    return this.check(this.w.quakes_trigger_quake(xKm, yKm, magnitude));
  }

  setStation(index, xKm, yKm) {
    return this.check(this.w.quakes_set_station(index >>> 0, xKm, yKm));
  }

  setTimeScale(scale) {
    return this.check(this.w.quakes_set_time_scale(scale));
  }

  setVisualGain(gain) {
    return this.check(this.w.quakes_set_visual_gain(gain));
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.quakes_orbit(dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.quakes_zoom(factor));
  }

  setCamera(tx, ty, tz, yaw, pitch, distance) {
    return this.check(this.w.quakes_set_camera(tx, ty, tz, yaw, pitch, distance));
  }

  pick(ndcX, ndcY) {
    const hit = this.check(this.w.quakes_pick(ndcX, ndcY));
    if (hit !== 1) return null;
    return {
      xKm: this.w.quakes_pick_x(),
      yKm: this.w.quakes_pick_y(),
    };
  }

  meshVersion() { return this.w.quakes_mesh_version() >>> 0; }
  meshCount() { return this.check(this.w.quakes_mesh_count()); }
  meshItemVersion(id) { return this.w.quakes_mesh_item_version(id >>> 0) >>> 0; }
  meshAt(id) { return readMeshDescriptor(this.w, id >>> 0); }
  changedMeshes(seenVersions) { return readChangedMeshDescriptors(this.w, (c) => this.check(c), seenVersions); }
  meshes() { return readMeshDescriptors(this.w, (c) => this.check(c)); }

  textureVersion() { return this.w.quakes_texture_version() >>> 0; }
  textureCount() { return this.check(this.w.quakes_texture_count()); }
  textureItemVersion(id) { return this.w.quakes_texture_item_version(id >>> 0) >>> 0; }
  textureAt(id) { return readTextureDescriptor(this.w, (c) => this.check(c), id >>> 0); }
  changedTextures(seenVersions) { return readChangedTextureDescriptors(this.w, (c) => this.check(c), seenVersions); }
  textures() { return readTextureDescriptors(this.w, (c) => this.check(c)); }

  frame(width, height) {
    const { w } = this;
    const words = this.check(w.quakes_encode(width >>> 0, height >>> 0));
    if (words <= 0) return new Uint32Array(0);
    return new Uint32Array(w.memory.buffer, w.quakes_commands_ptr(), words).slice();
  }

  buildings() { return readBuildingSummaries(this.w); }
  fingerprint() { return this.w.quakes_fingerprint(); }
}
