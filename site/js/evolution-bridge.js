// evolution-bridge.js — thin wrapper over simbiguity-evolution-wasm exports.
// All population genetics (Hardy-Weinberg, Wright-Fisher BINV/BTPE drift,
// Kimura selection, camouflage predation, spatial clines), 3D woodland meshes,
// procedural lichen/soot bark textures, and moth instancing live in Rust; this
// module only copies typed arrays and JSON readouts out of WASM linear memory.

const utf8 = new TextDecoder();

/** Preset codes matching `PresetKind` in `crates/simbiguity-evolution-wasm`. */
export const PRESETS = Object.freeze({
  "clean-1848": 0,
  "industrial-1895": 1,
  "recovery-2000": 2,
  "drift-lab": 3,
  cline: 4,
});

/** Copies all static and GPU-skinned mesh buffers out of `simbiguity-evolution-wasm` memory. */
export function readEvolutionMeshes(w, h, check) {
  const count = check(w.evolution_mesh_count(h));
  const hasSkin = typeof w.evolution_mesh_skin_len === "function"
    && typeof w.evolution_mesh_skin_ptr === "function";
  const out = [];
  for (let id = 0; id < count; id++) {
    const surfaceLen = w.evolution_mesh_surface_len(h, id);
    const skinLen = hasSkin ? w.evolution_mesh_skin_len(h, id) : 0;
    out.push({
      id,
      vertices: new Float32Array(
        w.memory.buffer,
        w.evolution_mesh_vertices_ptr(h, id),
        w.evolution_mesh_vertices_len(h, id),
      ).slice(),
      indices: new Uint32Array(
        w.memory.buffer,
        w.evolution_mesh_indices_ptr(h, id),
        w.evolution_mesh_indices_len(h, id),
      ).slice(),
      surface:
        surfaceLen > 0
          ? new Float32Array(
              w.memory.buffer,
              w.evolution_mesh_surface_ptr(h, id),
              surfaceLen,
            ).slice()
          : null,
      skin:
        skinLen > 0
          ? new Float32Array(
              w.memory.buffer,
              w.evolution_mesh_skin_ptr(h, id),
              skinLen,
            ).slice()
          : null,
    });
  }
  return out;
}

/** Copies all RGBA8 woodland and wing textures out of `simbiguity-evolution-wasm` memory. */
export function readEvolutionTextures(w, h, check) {
  const count = check(w.evolution_texture_count(h));
  const out = [];
  for (let id = 0; id < count; id++) {
    const srgb = check(w.evolution_texture_srgb(h, id)) === 1;
    out.push({
      id,
      width: w.evolution_texture_width(h, id),
      height: w.evolution_texture_height(h, id),
      srgb,
      pixels: new Uint8Array(
        w.memory.buffer,
        w.evolution_texture_pixels_ptr(h, id),
        w.evolution_texture_pixels_len(h, id),
      ).slice(),
    });
  }
  return out;
}

export class EvolutionScene {
  constructor(w, presetCode) {
    this.w = w;
    this.handle = w.evolution_new(presetCode >>> 0);
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return utf8.decode(
      new Uint8Array(
        this.w.memory.buffer,
        this.w.evolution_last_error_ptr(),
        this.w.evolution_last_error_len(),
      ),
    );
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  advance(generations) {
    return this.check(this.w.evolution_advance(this.handle, generations >>> 0));
  }

  setSoot(soot) {
    return this.check(this.w.evolution_set_soot(this.handle, soot));
  }

  setYear(year) {
    return this.check(this.w.evolution_set_year(this.handle, year));
  }

  setPredation(maxMortality) {
    return this.check(this.w.evolution_set_predation(this.handle, maxMortality));
  }

  setPopulation(n) {
    return this.check(this.w.evolution_set_population(this.handle, n >>> 0));
  }

  setDominance(dominance) {
    return this.check(this.w.evolution_set_dominance(this.handle, dominance));
  }

  setMigration(migration) {
    return this.check(this.w.evolution_set_migration(this.handle, migration));
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.evolution_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.evolution_zoom(this.handle, factor));
  }

  meshVersion() {
    return this.w.evolution_mesh_version(this.handle);
  }

  fingerprint() {
    return this.w.evolution_fingerprint(this.handle);
  }

  meshes() {
    return readEvolutionMeshes(this.w, this.handle, (code) => this.check(code));
  }

  textures() {
    return readEvolutionTextures(this.w, this.handle, (code) => this.check(code));
  }

  frame(width, height) {
    const { w, handle: h } = this;
    const words = this.check(w.evolution_encode(h, width, height));
    return new Uint32Array(w.memory.buffer, w.evolution_commands_ptr(h), words).slice();
  }

  series() {
    const { w, handle: h } = this;
    const len = w.evolution_series_len(h);
    if (len === 0) return new Float32Array(0);
    return new Float32Array(w.memory.buffer, w.evolution_series_ptr(h), len).slice();
  }

  readouts() {
    const len = this.check(this.w.evolution_readouts(this.handle));
    return JSON.parse(
      utf8.decode(
        new Uint8Array(this.w.memory.buffer, this.w.evolution_text_ptr(this.handle), len),
      ),
    );
  }

  stepClineWidth(migration, s) {
    return this.w.evolution_step_cline_width(migration, s);
  }

  stepClineFrequency(migration, s, x) {
    return this.w.evolution_step_cline_frequency(migration, s, x);
  }

  free() {
    if (this.handle) {
      this.w.evolution_free(this.handle);
      this.handle = 0;
    }
  }
}
