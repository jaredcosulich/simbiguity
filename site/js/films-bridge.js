// films-bridge.js — thin wrapper over simbiguity-films-wasm exports.
// All soap-film drainage, Airy interference colourimetry, minimal-surface
// relaxation, Plateau angle measurement, 2D circular-arc foam coarsening, and
// 3D studio scene construction live in Rust; this module only copies typed
// arrays and JSON readouts out of WASM linear memory.

const utf8 = new TextDecoder();

/** Scene codes matching `SceneKind` in `crates/simbiguity-films-wasm`. */
export const SCENES = Object.freeze({
  bubble: 0,
  catenoid: 1,
  plateau: 2,
  foam: 3,
});

export class FilmsScene {
  constructor(w, sceneCode, seed = 42) {
    this.w = w;
    this.handle = w.films_new(sceneCode >>> 0, seed >>> 0);
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return utf8.decode(
      new Uint8Array(
        this.w.memory.buffer,
        this.w.films_last_error_ptr(),
        this.w.films_last_error_len(),
      ),
    );
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  step(dt) {
    return this.check(this.w.films_step(this.handle, dt));
  }

  setRatio(ratio) {
    return this.check(this.w.films_set_ratio(this.handle, ratio));
  }

  setEvaporation(evapNmS) {
    return this.check(this.w.films_set_evaporation(this.handle, evapNmS));
  }

  pop() {
    return this.check(this.w.films_pop(this.handle));
  }

  blowFresh() {
    return this.check(this.w.films_blow_fresh(this.handle));
  }

  setCamera(yaw, pitch, distance) {
    return this.check(this.w.films_set_camera(this.handle, yaw, pitch, distance));
  }

  setLens(focal35mm, ev100) {
    if (typeof this.w.films_set_lens === "function") {
      return this.check(this.w.films_set_lens(this.handle, focal35mm, ev100));
    }
    return 0;
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.films_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.films_zoom(this.handle, factor));
  }

  meshVersion() {
    return this.w.films_mesh_version(this.handle);
  }

  textureVersion() {
    return this.w.films_texture_version(this.handle);
  }

  fingerprint() {
    return this.w.films_fingerprint(this.handle);
  }

  meshes() {
    const { w, handle: h } = this;
    const count = this.check(w.films_mesh_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const surfaceLen = w.films_mesh_surface_len(h, id);
      out.push({
        id,
        vertices: new Float32Array(
          w.memory.buffer,
          w.films_mesh_vertices_ptr(h, id),
          w.films_mesh_vertices_len(h, id),
        ).slice(),
        indices: new Uint32Array(
          w.memory.buffer,
          w.films_mesh_indices_ptr(h, id),
          w.films_mesh_indices_len(h, id),
        ).slice(),
        surface: surfaceLen > 0
          ? new Float32Array(w.memory.buffer, w.films_mesh_surface_ptr(h, id), surfaceLen).slice()
          : null,
      });
    }
    return out;
  }

  textures() {
    const { w, handle: h } = this;
    const count = this.check(w.films_texture_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const srgb = this.check(w.films_texture_srgb(h, id)) === 1;
      out.push({
        id,
        width: w.films_texture_width(h, id),
        height: w.films_texture_height(h, id),
        srgb,
        pixels: new Uint8Array(
          w.memory.buffer,
          w.films_texture_pixels_ptr(h, id),
          w.films_texture_pixels_len(h, id),
        ).slice(),
      });
    }
    return out;
  }

  frame(width, height) {
    const { w, handle: h } = this;
    const words = this.check(w.films_encode(h, width, height));
    return new Uint32Array(w.memory.buffer, w.films_commands_ptr(h), words).slice();
  }

  readouts() {
    const len = this.check(this.w.films_readouts(this.handle));
    return JSON.parse(
      utf8.decode(
        new Uint8Array(this.w.memory.buffer, this.w.films_text_ptr(this.handle), len),
      ),
    );
  }

  free() {
    if (this.handle) {
      this.w.films_free(this.handle);
      this.handle = 0;
    }
  }
}
