// A thin wrapper over the simbiguity-thermal-wasm exports
// (crates/simbiguity-thermal-wasm). Every number and word comes from Rust;
// this file only copies bytes out of WASM memory.

export async function loadThermal(source) {
  const { instance } = await WebAssembly.instantiateStreaming(fetch(source), {});
  return instance.exports;
}

const utf8 = new TextDecoder();

export class ThermalScene {
  constructor(w, code) {
    this.w = w;
    this.handle = w.th_new(code);
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return utf8.decode(new Uint8Array(this.w.memory.buffer, this.w.th_last_error_ptr(), this.w.th_last_error_len()));
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  advance(seconds) { return this.check(this.w.th_advance(this.handle, seconds)); }
  setHeater(on) { this.check(this.w.th_set_heater(this.handle, on ? 1 : 0)); }
  free() { this.w.th_free(this.handle); }

  readouts() {
    const len = this.check(this.w.th_readouts(this.handle));
    return JSON.parse(utf8.decode(new Uint8Array(this.w.memory.buffer, this.w.th_text_ptr(this.handle), len)));
  }

  // Builds the chart in WASM and returns { meshes, commands, labels }, copied
  // out of linear memory so later calls cannot move them.
  chart(width, height) {
    const { w, handle: h } = this;
    this.check(w.th_draw(h, width, height));
    const meshes = [];
    for (let i = 0; i < w.th_mesh_count(h); i++) {
      meshes.push({
        vertices: new Float32Array(w.memory.buffer, w.th_mesh_vertices_ptr(h, i), w.th_mesh_vertices_len(h, i)).slice(),
        indices: new Uint32Array(w.memory.buffer, w.th_mesh_indices_ptr(h, i), w.th_mesh_indices_len(h, i)).slice(),
      });
    }
    const commands = new Uint32Array(w.memory.buffer, w.th_commands_ptr(h), w.th_commands_len(h)).slice();
    const labels = JSON.parse(utf8.decode(new Uint8Array(w.memory.buffer, w.th_labels_ptr(h), w.th_labels_len(h))));
    return { meshes, commands, labels };
  }
}
