// gaits-bridge.js — thin wrapper over simbiguity-locomotion-wasm 3D paddock exports.
// All spring-mass locomotion physics, coupled CPG gaits, two-link leg IK,
// rigid-segment body transforms, terrain/grass generation, dust puff tweens,
// and chase camera springs live in Rust; this module only copies typed arrays
// and JSON readouts out of WASM linear memory.

const utf8 = new TextDecoder();

/** Species codes matching `simbiguity-locomotion-wasm`. */
export const PADDOCK_SPECIES = Object.freeze({
  human: 0,
  dog: 1,
  horse: 2,
  cat: 3,
});

/** Built-in terrain profile codes matching `simbiguity-locomotion-wasm`. */
export const PADDOCK_TERRAIN = Object.freeze({
  flat: 0,
  bumpy: 1,
});

/** Gait override codes matching `simbiguity-locomotion-wasm`. */
export const PADDOCK_GAITS = Object.freeze({
  auto: -1,
  walk: 0,
  run: 1,
  trot: 2,
  pace: 3,
  canter: 4,
  gallop: 5,
});

/** Curated camera view presets matching `locomotion_paddock_set_camera_preset`. */
export const PADDOCK_CAMERA_PRESETS = Object.freeze({
  side: 0,
  low: 1,
  rear: 2,
});

/** Resolves a string key or numeric enum code against `table` with `fallback`. */
export function resolveCode(value, table, fallback) {
  if (typeof value === "number" && Number.isFinite(value)) return value;
  return table[value] ?? fallback;
}

/**
 * Copies every mesh vertex, index, and optional surface buffer out of WASM linear
 * memory for a paddock handle.
 */
export function readMeshBuffers(w, handle, count) {
  const out = [];
  const hasSkin = typeof w.locomotion_paddock_mesh_skin_len === "function"
    && typeof w.locomotion_paddock_mesh_skin_ptr === "function";
  for (let id = 0; id < count; id++) {
    const surfaceLen = w.locomotion_paddock_mesh_surface_len(handle, id);
    const skinLen = hasSkin ? w.locomotion_paddock_mesh_skin_len(handle, id) : 0;
    out.push({
      id,
      vertices: new Float32Array(
        w.memory.buffer,
        w.locomotion_paddock_mesh_vertices_ptr(handle, id),
        w.locomotion_paddock_mesh_vertices_len(handle, id),
      ).slice(),
      indices: new Uint32Array(
        w.memory.buffer,
        w.locomotion_paddock_mesh_indices_ptr(handle, id),
        w.locomotion_paddock_mesh_indices_len(handle, id),
      ).slice(),
      surface:
        surfaceLen > 0
          ? new Float32Array(
              w.memory.buffer,
              w.locomotion_paddock_mesh_surface_ptr(handle, id),
              surfaceLen,
            ).slice()
          : null,
      skin:
        skinLen > 0
          ? new Float32Array(
              w.memory.buffer,
              w.locomotion_paddock_mesh_skin_ptr(handle, id),
              skinLen,
            ).slice()
          : null,
    });
  }
  return out;
}

/**
 * Copies every RGBA8 procedural texture buffer out of WASM linear memory for a
 * paddock handle.
 */
export function readTextureBuffers(w, handle, count, check) {
  const out = [];
  for (let id = 0; id < count; id++) {
    const srgb = check(w.locomotion_paddock_texture_srgb(handle, id)) === 1;
    out.push({
      id,
      width: w.locomotion_paddock_texture_width(handle, id),
      height: w.locomotion_paddock_texture_height(handle, id),
      srgb,
      pixels: new Uint8Array(
        w.memory.buffer,
        w.locomotion_paddock_texture_pixels_ptr(handle, id),
        w.locomotion_paddock_texture_pixels_len(handle, id),
      ).slice(),
    });
  }
  return out;
}

/**
 * Decodes the compact JSON readout payload emitted by `locomotion_paddock_readouts`
 * into the shape consumed by `footfall-view.js` and the DOM telemetry strips.
 */
export function decodePaddockReadouts(raw) {
  const legCount = raw?.legCount ?? 4;
  const history = Array.isArray(raw?.history)
    ? raw.history.map((row) => ({
        t: row[0] ?? 0,
        x: row[1] ?? 0,
        y: row[2] ?? 0,
        speed: row[3] ?? 0,
        contacts: row.slice(4, 4 + legCount).map((c) => c >= 0.5),
      }))
    : [];
  return {
    species: raw?.species ?? "horse",
    gait: raw?.gait ?? "walk",
    time: raw?.time ?? 0,
    speed: raw?.speed ?? 0,
    targetSpeed: raw?.targetSpeed ?? 0,
    maxSpeed: raw?.maxSpeed ?? 15,
    froude: raw?.froude ?? 0,
    dutyFactor: raw?.dutyFactor ?? 1,
    strideFreqHz: raw?.strideFreqHz ?? 0,
    legLength: raw?.legLength ?? 1.35,
    pitchRad: raw?.pitchRad ?? 0,
    position: { x: raw?.posX ?? 0, y: raw?.posY ?? 0, z: 0 },
    terrainKind: raw?.terrainKind ?? 0,
    legCount,
    activeDustPuffs: raw?.activeDustPuffs ?? 0,
    follow: raw?.follow !== false,
    legs: Array.isArray(raw?.legs) ? raw.legs : [],
    history,
  };
}

/**
 * Stateful handle wrapper around `locomotion_paddock_*` WASM exports for the
 * 3D horse, human, and dog paddock viewports.
 */
export class PaddockScene {
  constructor(w, { species = "horse", terrain = "flat", seed = 42 } = {}) {
    this.w = w;
    const spCode = resolveCode(species, PADDOCK_SPECIES, PADDOCK_SPECIES.horse);
    const terrCode = resolveCode(terrain, PADDOCK_TERRAIN, PADDOCK_TERRAIN.flat);
    this.handle = w.locomotion_paddock_new(spCode, terrCode, BigInt(seed));
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return utf8.decode(
      new Uint8Array(
        this.w.memory.buffer,
        this.w.locomotion_last_error_ptr(),
        this.w.locomotion_last_error_len(),
      ),
    );
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  advance(seconds) {
    return this.check(this.w.locomotion_paddock_advance(this.handle, seconds));
  }

  setSpeed(speedMs) {
    return this.check(this.w.locomotion_paddock_set_speed(this.handle, speedMs));
  }

  setGaitOverride(gaitOrCode) {
    const code = resolveCode(gaitOrCode, PADDOCK_GAITS, PADDOCK_GAITS.auto);
    return this.check(this.w.locomotion_paddock_set_gait_override(this.handle, code));
  }

  setTerrain(terrainOrCode) {
    const code = resolveCode(terrainOrCode, PADDOCK_TERRAIN, PADDOCK_TERRAIN.flat);
    return this.check(this.w.locomotion_paddock_set_terrain(this.handle, code));
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.locomotion_paddock_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.locomotion_paddock_zoom(this.handle, factor));
  }

  setFollow(on) {
    return this.check(this.w.locomotion_paddock_set_follow(this.handle, on ? 1 : 0));
  }

  setCameraPreset(presetOrCode) {
    const code = resolveCode(presetOrCode, PADDOCK_CAMERA_PRESETS, PADDOCK_CAMERA_PRESETS.side);
    return this.check(this.w.locomotion_paddock_set_camera_preset(this.handle, code));
  }

  meshVersion() {
    return this.w.locomotion_paddock_mesh_version(this.handle);
  }

  fingerprint() {
    return this.w.locomotion_paddock_fingerprint(this.handle);
  }

  meshes() {
    const count = this.check(this.w.locomotion_paddock_mesh_count(this.handle));
    return readMeshBuffers(this.w, this.handle, count);
  }

  textures() {
    const count = this.check(this.w.locomotion_paddock_texture_count(this.handle));
    return readTextureBuffers(this.w, this.handle, count, (code) => this.check(code));
  }

  frame(width, height) {
    const words = this.check(this.w.locomotion_paddock_encode(this.handle, width, height));
    return new Uint32Array(
      this.w.memory.buffer,
      this.w.locomotion_paddock_commands_ptr(this.handle),
      words,
    ).slice();
  }

  readouts() {
    const len = this.check(this.w.locomotion_paddock_readouts(this.handle));
    const raw = JSON.parse(
      utf8.decode(
        new Uint8Array(this.w.memory.buffer, this.w.locomotion_paddock_text_ptr(this.handle), len),
      ),
    );
    return decodePaddockReadouts(raw);
  }

  free() {
    if (this.handle) {
      this.w.locomotion_paddock_free(this.handle);
      this.handle = 0;
    }
  }
}
