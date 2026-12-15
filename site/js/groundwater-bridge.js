// groundwater-bridge.js — thin wrapper over simbiguity-groundwater-wasm exports.
// All 2D Darcy aquifer physics, wells and seepage springs, Plummer & Busenberg
// carbonate chemistry, Dreybrodt-Palmer karst dissolution, speleothem growth,
// 3D mesh generation, and limestone/head texture baking live in Rust; this
// module only copies typed arrays and JSON readouts out of WASM linear memory.

const utf8 = new TextDecoder();

/** Preset codes matching `PresetKind` in `crates/simbiguity-groundwater-wasm`. */
export const PRESETS = Object.freeze({
  hillside: 0,
  well: 1,
  karst: 2,
  chamber: 3,
});

export class GroundwaterScene {
  constructor(w, presetCode) {
    this.w = w;
    this.handle = w.groundwater_new(presetCode);
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return utf8.decode(
      new Uint8Array(
        this.w.memory.buffer,
        this.w.groundwater_last_error_ptr(),
        this.w.groundwater_last_error_len(),
      ),
    );
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  setRain(rainMmYr) {
    return this.check(this.w.groundwater_set_rain(this.handle, rainMmYr));
  }

  setWell(rateLs) {
    return this.check(this.w.groundwater_set_well(this.handle, rateLs));
  }

  setPco2(soilAtm, caveAtm) {
    return this.check(this.w.groundwater_set_pco2(this.handle, soilAtm, caveAtm));
  }

  advance(years) {
    return this.check(this.w.groundwater_advance(this.handle, years));
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.groundwater_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.groundwater_zoom(this.handle, factor));
  }

  meshVersion() {
    return this.w.groundwater_mesh_version(this.handle);
  }

  fingerprint() {
    return this.w.groundwater_fingerprint(this.handle);
  }

  section() {
    const { w, handle: h } = this;
    const len = w.groundwater_section_len(h);
    if (len === 0) return new Float32Array(0);
    return new Float32Array(w.memory.buffer, w.groundwater_section_ptr(h), len).slice();
  }

  meshes() {
    const { w, handle: h } = this;
    const count = this.check(w.groundwater_mesh_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const surfaceLen = w.groundwater_mesh_surface_len(h, id);
      out.push({
        id,
        vertices: new Float32Array(
          w.memory.buffer,
          w.groundwater_mesh_vertices_ptr(h, id),
          w.groundwater_mesh_vertices_len(h, id),
        ).slice(),
        indices: new Uint32Array(
          w.memory.buffer,
          w.groundwater_mesh_indices_ptr(h, id),
          w.groundwater_mesh_indices_len(h, id),
        ).slice(),
        surface:
          surfaceLen > 0
            ? new Float32Array(w.memory.buffer, w.groundwater_mesh_surface_ptr(h, id), surfaceLen).slice()
            : null,
      });
    }
    return out;
  }

  textures() {
    const { w, handle: h } = this;
    const count = this.check(w.groundwater_texture_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const srgb = this.check(w.groundwater_texture_srgb(h, id)) === 1;
      out.push({
        id,
        width: w.groundwater_texture_width(h, id),
        height: w.groundwater_texture_height(h, id),
        srgb,
        pixels: new Uint8Array(
          w.memory.buffer,
          w.groundwater_texture_pixels_ptr(h, id),
          w.groundwater_texture_pixels_len(h, id),
        ).slice(),
      });
    }
    return out;
  }

  frame(width, height) {
    const { w, handle: h } = this;
    const words = this.check(w.groundwater_encode(h, width, height));
    return new Uint32Array(w.memory.buffer, w.groundwater_commands_ptr(h), words).slice();
  }

  readouts() {
    const len = this.check(this.w.groundwater_readouts(this.handle));
    return JSON.parse(
      utf8.decode(
        new Uint8Array(this.w.memory.buffer, this.w.groundwater_text_ptr(this.handle), len),
      ),
    );
  }

  free() {
    if (this.handle) {
      this.w.groundwater_free(this.handle);
      this.handle = 0;
    }
  }
}
