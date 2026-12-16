// life-bridge.js — thin wrapper over simbiguity-life-wasm exports.
// All RK4 population integration, garden extinction thresholds, Punnett-square
// enumeration, seeded offspring draws, and chi-squared calculations live in Rust.

const utf8 = new TextDecoder();

/** Scene codes matching `SceneKind` in `crates/simbiguity-life-wasm`. */
export const SCENES = Object.freeze({
  cycles: 0,
  garden: 1,
  vines: 2,
  mendel: 3,
  daisyworld: 4,
  spatial: 5,
});

/** Built-in presets for the spatial landscape scene. */
export const SPATIAL_PRESETS_CODE = Object.freeze({
  invasion: 0,
  spirals: 1,
  refuge: 2,
  migration: 3,
});

/** Interactive brush tools for the spatial landscape canvas. */
export const SPATIAL_TOOLS = Object.freeze({
  rabbits: 0,
  foxes: 1,
  refuge: 2,
  erase: 3,
});

/** Cross modes for `setCross`. */
export const CROSS_MODES = Object.freeze({
  vines: 0,
  monohybrid: 1,
  dihybrid: 2,
  mendel1866: 3,
});

/** Decodes the bridge's last UTF-8 error message from WASM linear memory. */
export function readLastError(w) {
  return utf8.decode(
    new Uint8Array(
      w.memory.buffer,
      w.life_last_error_ptr(),
      w.life_last_error_len(),
    ),
  );
}

/** Builds and reads `simbiguity-plot` chart `which` (`0` or `1`) for handle `h`. */
export function readChart(w, h, which, width, height, check) {
  check(w.life_draw(h, which, width, height));
  const meshCount = check(w.life_mesh_count(h));
  const meshes = [];
  for (let id = 0; id < meshCount; id++) {
    meshes.push({
      vertices: new Float32Array(
        w.memory.buffer,
        w.life_mesh_vertices_ptr(h, id),
        w.life_mesh_vertices_len(h, id),
      ).slice(),
      indices: new Uint32Array(
        w.memory.buffer,
        w.life_mesh_indices_ptr(h, id),
        w.life_mesh_indices_len(h, id),
      ).slice(),
    });
  }
  const commands = new Uint32Array(
    w.memory.buffer,
    w.life_commands_ptr(h),
    w.life_commands_len(h),
  ).slice();
  const labels = JSON.parse(
    utf8.decode(
      new Uint8Array(
        w.memory.buffer,
        w.life_labels_ptr(h),
        w.life_labels_len(h),
      ),
    ),
  );
  return { meshes, commands, labels };
}

/** Reads and parses the UTF-8 readout JSON produced by `life_readouts(h)`. */
export function readReadoutsJson(w, h, check) {
  const len = check(w.life_readouts(h));
  return JSON.parse(
    utf8.decode(new Uint8Array(w.memory.buffer, w.life_text_ptr(h), len)),
  );
}

export class LifeScene {
  constructor(w, sceneCode, seed = 42) {
    this.w = w;
    this.handle = w.life_new(sceneCode, seed);
    if (this.handle === 0) throw new Error(readLastError(w));
  }

  lastError() {
    return readLastError(this.w);
  }

  check(code) {
    if (code < 0) throw new Error(readLastError(this.w));
    return code;
  }

  step(dt) {
    return this.check(this.w.life_step(this.handle, dt));
  }

  runSeason(duration) {
    return this.check(this.w.life_run_season(this.handle, duration));
  }

  setCycles(prey, predators, alpha = 1.1, beta = 0.4, delta = 0.1, gamma = 0.4) {
    return this.check(
      this.w.life_set_cycles(this.handle, prey, predators, alpha, beta, delta, gamma),
    );
  }

  setGarden(aphids, ladybirds, birds) {
    return this.check(this.w.life_set_garden(this.handle, aphids, ladybirds, birds));
  }

  setCross(mode, parentA, parentB, count, seed) {
    return this.check(
      this.w.life_set_cross(this.handle, mode, parentA, parentB, count, seed),
    );
  }

  setDaisyworld(luminosity, lifeless = false) {
    return this.check(
      this.w.life_set_daisyworld(this.handle, luminosity, lifeless ? 1 : 0),
    );
  }

  setSpatial(preset, diffusion = 0.25, advection = 0.0, stochastic = false) {
    const code =
      typeof preset === "number" ? preset : (SPATIAL_PRESETS_CODE[preset] ?? 0);
    return this.check(
      this.w.life_set_spatial(
        this.handle,
        code,
        diffusion,
        advection,
        stochastic ? 1 : 0,
      ),
    );
  }

  spatialAction(tool, u, v, radius = 0.1) {
    const code = typeof tool === "number" ? tool : (SPATIAL_TOOLS[tool] ?? 0);
    return this.check(
      this.w.life_spatial_action(this.handle, code, u, v, radius),
    );
  }

  spatialRgba() {
    const ptr = this.w.life_spatial_rgba_ptr(this.handle);
    const len = this.w.life_spatial_rgba_len(this.handle);
    if (!ptr || !len) return new Uint8ClampedArray(0);
    return new Uint8ClampedArray(this.w.memory.buffer, ptr, len).slice();
  }

  chart(which, width, height) {
    return readChart(this.w, this.handle, which, width, height, (c) => this.check(c));
  }

  readouts() {
    return readReadoutsJson(this.w, this.handle, (c) => this.check(c));
  }

  free() {
    if (this.handle) {
      this.w.life_free(this.handle);
      this.handle = 0;
    }
  }
}
