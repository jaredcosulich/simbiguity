// wind-bridge.js — thin wrapper over simbiguity-wind-wasm exports.
// All mass-consistent 3D wind solving, Kaimal frozen turbulence, meadow grass
// oscillation, streamline integration, and terrain gust-patch texture baking
// live in Rust; this module only copies typed arrays and JSON readouts out of
// WASM linear memory.

const utf8 = new TextDecoder();

/** Scene codes matching `SceneKind` in `crates/simbiguity-wind-wasm`. */
export const SCENES = Object.freeze({
  calm: 0,
  gusty: 1,
  ridge: 2,
  forest: 3,
});

export class WindScene {
  constructor(w, sceneCode, config = null) {
    this.w = w;
    if (
      config &&
      typeof w.wind_new_with === "function" &&
      Number.isFinite(config.speed) &&
      Number.isFinite(config.dir) &&
      Number.isFinite(config.roughness)
    ) {
      this.handle = w.wind_new_with(sceneCode, config.speed, config.dir, config.roughness);
    } else {
      this.handle = w.wind_new(sceneCode);
    }
    if (this.handle === 0) throw new Error(this.lastError());
  }

  lastError() {
    return utf8.decode(
      new Uint8Array(
        this.w.memory.buffer,
        this.w.wind_last_error_ptr(),
        this.w.wind_last_error_len(),
      ),
    );
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  advance(seconds) {
    return this.check(this.w.wind_advance(this.handle, seconds));
  }

  setWind(speedMs, fromDeg) {
    return this.check(this.w.wind_set_wind(this.handle, speedMs, fromDeg));
  }

  setRoughness(z0m) {
    return this.check(this.w.wind_set_roughness(this.handle, z0m));
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.wind_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.wind_zoom(this.handle, factor));
  }

  meshVersion() {
    return this.w.wind_mesh_version(this.handle);
  }

  fingerprint() {
    return BigInt.asUintN(64, this.w.wind_fingerprint(this.handle));
  }

  meshes() {
    const { w, handle: h } = this;
    const count = this.check(w.wind_mesh_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const surfaceLen = w.wind_mesh_surface_len(h, id);
      out.push({
        id,
        vertices: new Float32Array(
          w.memory.buffer,
          w.wind_mesh_vertices_ptr(h, id),
          w.wind_mesh_vertices_len(h, id),
        ).slice(),
        indices: new Uint32Array(
          w.memory.buffer,
          w.wind_mesh_indices_ptr(h, id),
          w.wind_mesh_indices_len(h, id),
        ).slice(),
        surface: surfaceLen > 0
          ? new Float32Array(w.memory.buffer, w.wind_mesh_surface_ptr(h, id), surfaceLen).slice()
          : null,
      });
    }
    return out;
  }

  textures() {
    const { w, handle: h } = this;
    const count = this.check(w.wind_texture_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const srgb = this.check(w.wind_texture_srgb(h, id)) === 1;
      out.push({
        id,
        width: w.wind_texture_width(h, id),
        height: w.wind_texture_height(h, id),
        srgb,
        pixels: new Uint8Array(
          w.memory.buffer,
          w.wind_texture_pixels_ptr(h, id),
          w.wind_texture_pixels_len(h, id),
        ).slice(),
      });
    }
    return out;
  }

  packFieldTexture(heightAgl = 10) {
    const { w, handle: h } = this;
    const len = this.check(w.wind_pack_field_texture(h, heightAgl));
    return new Uint8Array(w.memory.buffer, w.wind_packed_field_ptr(h), len).slice();
  }

  frame(width, height) {
    const { w, handle: h } = this;
    const words = this.check(w.wind_encode(h, width, height));
    return new Uint32Array(w.memory.buffer, w.wind_commands_ptr(h), words).slice();
  }

  readouts() {
    const len = this.check(this.w.wind_readouts(this.handle));
    return JSON.parse(
      utf8.decode(
        new Uint8Array(this.w.memory.buffer, this.w.wind_text_ptr(this.handle), len),
      ),
    );
  }

  free() {
    if (this.handle) {
      this.w.wind_free(this.handle);
      this.handle = 0;
    }
  }
}
