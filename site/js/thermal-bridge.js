// A thin wrapper over the simbiguity-thermal-wasm exports
// (crates/simbiguity-thermal-wasm), reused by `./engines/thermal.js`.
// Outside callers and demos load the bridge through `./engines/thermal.js`.
// Every number and word comes from Rust; this file only copies bytes out of
// WASM memory.

const utf8 = new TextDecoder();

export class ThermalScene {
  constructor(w, code) {
    this.w = w;
    this.handle = w.thermal_new(code);
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return utf8.decode(new Uint8Array(this.w.memory.buffer, this.w.thermal_last_error_ptr(), this.w.thermal_last_error_len()));
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  advance(seconds) { return this.check(this.w.thermal_advance(this.handle, seconds)); }
  setHeater(on) { this.check(this.w.thermal_set_heater(this.handle, on ? 1 : 0)); }
  setFinParams(length, convection, conductivity) {
    this.check(this.w.thermal_set_fin_params(this.handle, length, convection, conductivity));
  }
  free() { this.w.thermal_free(this.handle); }

  readouts() {
    const len = this.check(this.w.thermal_readouts(this.handle));
    return JSON.parse(utf8.decode(new Uint8Array(this.w.memory.buffer, this.w.thermal_text_ptr(this.handle), len)));
  }

  // Builds the chart in WASM and returns { meshes, commands, labels }, copied
  // out of linear memory so later calls cannot move them.
  chart(width, height) {
    const { w, handle: h } = this;
    this.check(w.thermal_draw(h, width, height));
    const meshes = [];
    for (let i = 0; i < w.thermal_mesh_count(h); i++) {
      meshes.push({
        vertices: new Float32Array(w.memory.buffer, w.thermal_mesh_vertices_ptr(h, i), w.thermal_mesh_vertices_len(h, i)).slice(),
        indices: new Uint32Array(w.memory.buffer, w.thermal_mesh_indices_ptr(h, i), w.thermal_mesh_indices_len(h, i)).slice(),
      });
    }
    const commands = new Uint32Array(w.memory.buffer, w.thermal_commands_ptr(h), w.thermal_commands_len(h)).slice();
    const labels = JSON.parse(utf8.decode(new Uint8Array(w.memory.buffer, w.thermal_labels_ptr(h), w.thermal_labels_len(h))));
    return { meshes, commands, labels };
  }
}
