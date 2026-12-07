// A thin wrapper over the simbiguity-chemistry-wasm exports
// (crates/simbiguity-chemistry-wasm). Every number and word comes from Rust;
// this file only copies bytes out of WASM memory.

export async function loadChemistry(source) {
  const { instance } = await WebAssembly.instantiateStreaming(fetch(source), {});
  return instance.exports;
}

const utf8 = new TextDecoder();

// Which chart `chart()` builds, as the bridge numbers them.
export const CHARTS = Object.freeze({ progress: 0, condition: 1 });

export class ChemistryScene {
  constructor(w, code) {
    this.w = w;
    this.handle = w.chemistry_new(code);
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return utf8.decode(new Uint8Array(this.w.memory.buffer, this.w.chemistry_last_error_ptr(), this.w.chemistry_last_error_len()));
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  advance(seconds) { return this.check(this.w.chemistry_advance(this.handle, seconds)); }
  setLamp(on) { this.check(this.w.chemistry_set_lamp(this.handle, on ? 1 : 0)); }
  free() { this.w.chemistry_free(this.handle); }

  readouts() {
    const len = this.check(this.w.chemistry_readouts(this.handle));
    return JSON.parse(utf8.decode(new Uint8Array(this.w.memory.buffer, this.w.chemistry_text_ptr(this.handle), len)));
  }

  // Builds chart `which` (CHARTS.progress or CHARTS.condition) in WASM and
  // returns { meshes, commands, labels }, copied out of linear memory so later
  // calls cannot move them.
  chart(which, width, height) {
    const { w, handle: h } = this;
    this.check(w.chemistry_draw(h, which, width, height));
    const meshes = [];
    for (let i = 0; i < w.chemistry_mesh_count(h); i++) {
      meshes.push({
        vertices: new Float32Array(w.memory.buffer, w.chemistry_mesh_vertices_ptr(h, i), w.chemistry_mesh_vertices_len(h, i)).slice(),
        indices: new Uint32Array(w.memory.buffer, w.chemistry_mesh_indices_ptr(h, i), w.chemistry_mesh_indices_len(h, i)).slice(),
      });
    }
    const commands = new Uint32Array(w.memory.buffer, w.chemistry_commands_ptr(h), w.chemistry_commands_len(h)).slice();
    const labels = JSON.parse(utf8.decode(new Uint8Array(w.memory.buffer, w.chemistry_labels_ptr(h), w.chemistry_labels_len(h))));
    return { meshes, commands, labels };
  }
}
