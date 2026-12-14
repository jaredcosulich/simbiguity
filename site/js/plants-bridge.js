// plants-bridge.js — thin wrapper over simbiguity-plants-wasm exports.
// All botanical growth, shadow-voxel light competition, Leonardo's pipe model,
// golden-angle phyllotaxis, PROSPECT leaf optics and 3D scene encoding live in
// Rust; this module only reads typed views from WASM memory.

const utf8 = new TextDecoder();

/** Scene codes matching `SceneKind` in `crates/simbiguity-plants-wasm`. */
export const SCENES = Object.freeze({
  "field-oak": 0,
  "crowded-stand": 1,
  "birch-seasons": 2,
  "autumn-maple": 3,
  "birch-breeze": 4,
  "storm-sapling": 5,
  "meadow-gusts": 6,
  "autumn-fall": 7,
  "samara-dispersal": 8,
  "root-taproot": 9,
  "root-hydrotropism": 10,
  "root-drought": 11,
  "root-competition": 12,
});

/** Fall batch mode codes matching `FallMode` in `crates/simbiguity-plants-wasm`. */
export const FALL_MODES = Object.freeze({
  mixed: 0,
  leaves: 1,
  samaras: 2,
  compare: 3,
});

/** Single-drop trajectory probe codes matching `ProbeKind`. */
export const PROBE_KINDS = Object.freeze({
  "light-leaf": 0,
  "heavy-leaf": 1,
  samara: 2,
  compare: 3,
});

/** Root-and-soil preset codes matching `RootMode` in `crates/simbiguity-plants-wasm`. */
export const ROOT_MODES = Object.freeze({
  taproot: 0,
  hydrotropism: 1,
  drought: 2,
  competition: 3,
});

/** Species codes matching `species_from_code` in `crates/simbiguity-plants-wasm`. */
export const SPECIES = Object.freeze({
  oak: 0,
  birch: 1,
  maple: 2,
  pine: 3,
  apple: 4,
  hedge: 5,
  beech: 6,
});

/** Forest gap-dynamics preset codes matching `ForestPreset` in `crates/simbiguity-plants-wasm`. */
export const FOREST_PRESETS = Object.freeze({
  succession: 0,
  "storm-gap": 1,
  plantation: 2,
});

/** Competition mode codes matching `CompetitionMode` in `crates/simbiguity-plants-wasm`. */
export const COMPETITION = Object.freeze({
  alone: 0,
  pair: 1,
  stand: 2,
});

/** Decodes the bridge's last UTF-8 error message from WASM linear memory. */
export function readLastError(w) {
  return utf8.decode(
    new Uint8Array(
      w.memory.buffer,
      w.plants_last_error_ptr(),
      w.plants_last_error_len(),
    ),
  );
}

/** Reads every static 3D mesh buffer owned by plants handle `h`. */
export function readMeshes(w, h, check) {
  const count = check(w.plants_mesh_count(h));
  const out = [];
  for (let id = 0; id < count; id++) {
    out.push({
      id,
      vertices: new Float32Array(
        w.memory.buffer,
        w.plants_mesh_vertices_ptr(h, id),
        w.plants_mesh_vertices_len(h, id),
      ).slice(),
      indices: new Uint32Array(
        w.memory.buffer,
        w.plants_mesh_indices_ptr(h, id),
        w.plants_mesh_indices_len(h, id),
      ).slice(),
    });
  }
  return out;
}

/** Builds and reads the `simbiguity-plot` leaf spectrum chart buffers for handle `h`. */
export function readChart(w, h, width, height, check) {
  check(w.plants_chart_draw(h, width, height));
  const meshCount = check(w.plants_chart_mesh_count(h));
  const meshes = [];
  for (let id = 0; id < meshCount; id++) {
    meshes.push({
      vertices: new Float32Array(
        w.memory.buffer,
        w.plants_chart_mesh_vertices_ptr(h, id),
        w.plants_chart_mesh_vertices_len(h, id),
      ).slice(),
      indices: new Uint32Array(
        w.memory.buffer,
        w.plants_chart_mesh_indices_ptr(h, id),
        w.plants_chart_mesh_indices_len(h, id),
      ).slice(),
    });
  }
  const commands = new Uint32Array(
    w.memory.buffer,
    w.plants_chart_commands_ptr(h),
    w.plants_chart_commands_len(h),
  ).slice();
  const labels = JSON.parse(
    utf8.decode(
      new Uint8Array(
        w.memory.buffer,
        w.plants_chart_labels_ptr(h),
        w.plants_chart_labels_len(h),
      ),
    ),
  );
  return { meshes, commands, labels };
}

/** Reads and parses the UTF-8 readout JSON produced by `plants_readouts(h)`. */
export function readReadoutsJson(w, h, check) {
  const len = check(w.plants_readouts(h));
  return JSON.parse(
    utf8.decode(new Uint8Array(w.memory.buffer, w.plants_text_ptr(h), len)),
  );
}

export class GardenScene {
  constructor(w, sceneCode, speciesCode = 0xffffffff, age = 0, seed = 42) {
    this.w = w;
    this.handle = w.plants_new(sceneCode, speciesCode, age, seed);
    if (this.handle === 0) throw new Error(readLastError(w));
  }

  lastError() {
    return readLastError(this.w);
  }

  check(code) {
    if (code < 0) throw new Error(readLastError(this.w));
    return code;
  }

  growYear() {
    return this.check(this.w.plants_grow_year(this.handle));
  }

  setAge(age) {
    return this.check(this.w.plants_set_age(this.handle, age));
  }

  setSpecies(species) {
    const code = typeof species === "number" ? species : (SPECIES[species] ?? 0);
    return this.check(this.w.plants_set_species(this.handle, code));
  }

  setCompetition(mode) {
    const code = typeof mode === "number" ? mode : (COMPETITION[mode] ?? 0);
    return this.check(this.w.plants_set_competition(this.handle, code));
  }

  setSeason(dayOfYear, temperatureC) {
    return this.check(this.w.plants_set_season(this.handle, dayOfYear, temperatureC));
  }

  setSunHour(hourUtc) {
    return this.check(this.w.plants_set_sun_hour(this.handle, hourUtc));
  }

  setWind(speedMs) {
    return this.check(this.w.plants_set_wind(this.handle, speedMs));
  }

  stepWind(dt) {
    return this.check(this.w.plants_step_wind(this.handle, dt));
  }

  stepFall(dt) {
    return this.check(this.w.plants_fall_step(this.handle, dt));
  }

  setFallMode(mode) {
    const code = typeof mode === "number" ? mode : (FALL_MODES[mode] ?? 0);
    return this.check(this.w.plants_fall_set_mode(this.handle, code));
  }

  dropSingle(kind) {
    const code = typeof kind === "number" ? kind : (PROBE_KINDS[kind] ?? 0);
    return this.check(this.w.plants_fall_drop_single(this.handle, code));
  }

  fallInstanceCount() {
    return this.w.plants_fall_instance_count(this.handle);
  }

  fallInstances() {
    const len = this.w.plants_fall_instances_len(this.handle);
    if (!len) return new Float32Array(0);
    return new Float32Array(
      this.w.memory.buffer,
      this.w.plants_fall_instances_ptr(this.handle),
      len,
    ).slice();
  }

  fallTrajectory() {
    const len = this.w.plants_fall_trajectory_len(this.handle);
    if (!len) return new Float32Array(0);
    return new Float32Array(
      this.w.memory.buffer,
      this.w.plants_fall_trajectory_ptr(this.handle),
      len,
    ).slice();
  }

  stepRoots(dtDays) {
    return this.check(this.w.plants_step_roots(this.handle, dtDays));
  }

  waterSoil(xFrac, depthFrac, amount = 1.0) {
    return this.check(this.w.plants_water_soil(this.handle, xFrac, depthFrac, amount));
  }

  setDrought(drought) {
    return this.check(this.w.plants_set_drought(this.handle, drought));
  }

  resetRoots(mode) {
    const code = typeof mode === "number" ? mode : (ROOT_MODES[mode] ?? 0);
    return this.check(this.w.plants_reset_roots(this.handle, code));
  }

  soilGrid() {
    const dims = this.w.plants_soil_dims(this.handle) >>> 0;
    const nx = dims >>> 16;
    const ny = dims & 0xffff;
    const ptr = this.w.plants_soil_moisture_ptr(this.handle);
    const len = this.w.plants_soil_moisture_len(this.handle);
    const moisture = len > 0
      ? new Float32Array(this.w.memory.buffer, ptr, len).slice()
      : new Float32Array(0);
    return { nx, ny, moisture };
  }

  rootSegments() {
    const ptr = this.w.plants_root_segments_ptr(this.handle);
    const len = this.w.plants_root_segments_len(this.handle);
    return len > 0
      ? new Float32Array(this.w.memory.buffer, ptr, len).slice()
      : new Float32Array(0);
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.plants_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.plants_zoom(this.handle, factor));
  }

  meshVersion() {
    return this.w.plants_mesh_version(this.handle);
  }

  meshes() {
    return readMeshes(this.w, this.handle, (c) => this.check(c));
  }

  frame(width, height) {
    const words = this.check(this.w.plants_encode(this.handle, width, height));
    return new Uint32Array(
      this.w.memory.buffer,
      this.w.plants_commands_ptr(this.handle),
      words,
    ).slice();
  }

  chart(width, height) {
    return readChart(this.w, this.handle, width, height, (c) => this.check(c));
  }

  readouts() {
    return readReadoutsJson(this.w, this.handle, (c) => this.check(c));
  }

  /**
   * Computes a deterministic valley climate chronology and cross-dates a
   * shifted companion tree, returning the parsed ring-chronology JSON.
   */
  computeRings({
    species = "oak",
    years = 100,
    droughtStart = 40,
    droughtLen = 10,
    droughtSeverity = 0.85,
    sampleOffset = 24,
    seed = 42,
  } = {}) {
    const spCode = typeof species === "number" ? species : (SPECIES[species] ?? 0);
    const len = this.check(
      this.w.plants_rings_compute(
        this.handle,
        spCode,
        years,
        droughtStart,
        droughtLen,
        droughtSeverity,
        sampleOffset,
        seed,
      ),
    );
    return JSON.parse(
      utf8.decode(new Uint8Array(this.w.memory.buffer, this.w.plants_text_ptr(this.handle), len)),
    );
  }

  /** Bakes the concentric end-grain disc RGBA8 pixel buffer (`size × size × 4`). */
  bakeEndGrain(size = 320) {
    const len = this.check(this.w.plants_rings_bake_end_grain(this.handle, size));
    return new Uint8ClampedArray(
      this.w.memory.buffer,
      this.w.plants_rings_pixels_ptr(this.handle),
      len,
    ).slice();
  }

  /** Bakes the sawn plank grain RGBA8 pixel buffer (`size × size × 4`). */
  bakePlank(size = 320) {
    const len = this.check(this.w.plants_rings_bake_plank(this.handle, size));
    return new Uint8ClampedArray(
      this.w.memory.buffer,
      this.w.plants_rings_pixels_ptr(this.handle),
      len,
    ).slice();
  }

  free() {
    if (this.handle) {
      this.w.plants_free(this.handle);
      this.handle = 0;
    }
  }
}

export class ForestStand {
  constructor(w, presetCode = 0, seed = 42) {
    this.w = w;
    this.handle = w.plants_forest_new(presetCode, seed);
    if (this.handle === 0) throw new Error(readLastError(w));
  }

  check(code) {
    if (code < 0) throw new Error(readLastError(this.w));
    return code;
  }

  step(years = 1) {
    return this.check(this.w.plants_forest_step(this.handle, years));
  }

  setYear(year) {
    return this.check(this.w.plants_forest_set_year(this.handle, year));
  }

  storm(cx, cz, radius, severity = 0.95) {
    return this.check(this.w.plants_forest_storm(this.handle, cx, cz, radius, severity));
  }

  disturbRect(ix0, iz0, ix1, iz1) {
    return this.check(this.w.plants_forest_disturb_rect(this.handle, ix0, iz0, ix1, iz1));
  }

  fellAt(x, z) {
    return this.check(this.w.plants_forest_fell_at(this.handle, x, z));
  }

  inspectTree(treeId) {
    const len = this.check(this.w.plants_forest_inspect_tree(this.handle, treeId));
    return JSON.parse(
      utf8.decode(new Uint8Array(this.w.memory.buffer, this.w.plants_forest_text_ptr(this.handle), len)),
    );
  }

  instances() {
    const len = this.w.plants_forest_instances_len(this.handle);
    if (!len) return new Float32Array(0);
    return new Float32Array(
      this.w.memory.buffer,
      this.w.plants_forest_instances_ptr(this.handle),
      len,
    ).slice();
  }

  fallen() {
    const len = this.w.plants_forest_fallen_len(this.handle);
    if (!len) return new Float32Array(0);
    return new Float32Array(
      this.w.memory.buffer,
      this.w.plants_forest_fallen_ptr(this.handle),
      len,
    ).slice();
  }

  lightGrid() {
    const len = this.w.plants_forest_light_grid_len(this.handle);
    if (!len) return new Float32Array(0);
    return new Float32Array(
      this.w.memory.buffer,
      this.w.plants_forest_light_grid_ptr(this.handle),
      len,
    ).slice();
  }

  history() {
    const len = this.w.plants_forest_history_len(this.handle);
    if (!len) return new Float32Array(0);
    return new Float32Array(
      this.w.memory.buffer,
      this.w.plants_forest_history_ptr(this.handle),
      len,
    ).slice();
  }

  readouts() {
    const len = this.check(this.w.plants_forest_readouts(this.handle));
    return JSON.parse(
      utf8.decode(new Uint8Array(this.w.memory.buffer, this.w.plants_forest_text_ptr(this.handle), len)),
    );
  }

  free() {
    if (this.handle) {
      this.w.plants_forest_free(this.handle);
      this.handle = 0;
    }
  }
}
