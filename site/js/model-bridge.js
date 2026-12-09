// model-bridge.js — the imported-model demo's side of the 3D view bridge
// (crates/simbiguity-render-wasm/src/models.rs): an `.sbmesh` file standing
// in a plaster room under one bulb. `loadCircuit3D` builds the class with
// `modelClass(exports, check)` and returns it as `Model`.

/** `f64`s in the model readouts buffer (MDL_READOUT_COUNT in models.rs). */
export const MDL_READOUT_COUNT = 6;

/** The status `render_model_new` stands for when it hands back handle 0 (ERR_BAD_MODEL). */
export const ERR_BAD_MODEL = -7;

/**
 * Names the slots of the buffer `render_model_readouts` fills. Pure.
 * @param {ArrayLike<number>} r at least `MDL_READOUT_COUNT` numbers
 * @returns {{ parts: number, vertices: number, triangles: number, size: number[] }}
 *   size is the model's bounding box `[width, height, depth]` in metres
 */
export function modelReadoutsFromArray(r) {
  if (r.length < MDL_READOUT_COUNT) {
    throw new RangeError(`model readouts need ${MDL_READOUT_COUNT} numbers, got ${r.length}`);
  }
  return { parts: r[0], vertices: r[1], triangles: r[2], size: [r[3], r[4], r[5]] };
}

/**
 * The `Model` class over instantiated bridge exports `w`; `check` turns a
 * negative status into a thrown error with the bridge's message. Build one
 * with `Model.load(url)` or `Model.fromBytes(bytes)`; a corrupt file throws
 * a `SimbiguityError` carrying the decoder's sentence.
 * @param {object} w the wasm instance's exports
 * @param {(code: number) => number} check
 */
export function modelClass(w, check) {
  return class Model {
    constructor(handle) { this.handle = handle; }

    /** Copies `.sbmesh` bytes into linear memory and decodes them there. */
    static fromBytes(bytes) {
      const src = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
      const len = src.length;
      const ptr = w.render_mem_alloc(len);
      new Uint8Array(w.memory.buffer, ptr, len).set(src);
      const handle = w.render_model_new(ptr, len);
      w.render_mem_free(ptr, len);
      if (handle === 0) check(ERR_BAD_MODEL);
      return new Model(handle);
    }

    /** Fetches an `.sbmesh` file and decodes it. */
    static async load(url) {
      const response = await fetch(url);
      if (!response.ok) throw new Error(`could not fetch ${url}: ${response.status}`);
      return Model.fromBytes(new Uint8Array(await response.arrayBuffer()));
    }

    /** Every part's mesh, copied out of linear memory for upload. */
    meshes() {
      const h = this.handle;
      const out = [];
      const count = check(w.render_model_mesh_count(h));
      for (let i = 0; i < count; i++) {
        const vlen = check(w.render_model_mesh_vertices_len(h, i));
        const ilen = check(w.render_model_mesh_indices_len(h, i));
        const slen = typeof w.render_model_mesh_surface_len === "function"
          ? check(w.render_model_mesh_surface_len(h, i))
          : 0;
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.render_model_mesh_vertices_ptr(h, i), vlen).slice(),
          indices: new Uint32Array(w.memory.buffer, w.render_model_mesh_indices_ptr(h, i), ilen).slice(),
          surface: slen > 0
            ? new Float32Array(w.memory.buffer, w.render_model_mesh_surface_ptr(h, i), slen).slice()
            : null,
        });
      }
      return out;
    }

    /** Every procedural texture registered on the model scene, copied out for upload. */
    textures() {
      const h = this.handle;
      if (typeof w.render_model_texture_count !== "function") return [];
      const out = [];
      const count = check(w.render_model_texture_count(h));
      for (let i = 0; i < count; i++) {
        const width = check(w.render_model_texture_width(h, i));
        const height = check(w.render_model_texture_height(h, i));
        const srgb = check(w.render_model_texture_srgb(h, i)) !== 0;
        const plen = check(w.render_model_texture_pixels_len(h, i));
        out.push({
          id: i,
          width,
          height,
          srgb,
          pixels: new Uint8Array(w.memory.buffer, w.render_model_texture_pixels_ptr(h, i), plen).slice(),
        });
      }
      return out;
    }

    orbit(dYawDeg, dPitchDeg) { check(w.render_model_orbit(this.handle, dYawDeg, dPitchDeg)); }
    zoom(factor) { check(w.render_model_zoom(this.handle, factor)); }

    frame(width, height) {
      const len = check(w.render_model_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.render_model_commands_ptr(this.handle), len).slice();
    }

    /** `{ parts, vertices, triangles, size: [w, h, d] }` of the model, metres. */
    readouts() {
      const len = check(w.render_model_readouts(this.handle));
      return modelReadoutsFromArray(new Float64Array(w.memory.buffer, w.render_model_readouts_ptr(this.handle), len));
    }

    free() { check(w.render_model_free(this.handle)); }
  };
}
