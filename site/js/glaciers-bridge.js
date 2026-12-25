// glaciers-bridge.js — thin wrapper over simbiguity-glaciers-wasm exports.
// All Shallow-Ice Approximation (SIA) physics, Glen's flow law (n = 3),
// elevation mass balance, Weertman basal sliding, bedrock carving, 3D mesh
// generation, and alpine surface texture baking live in Rust; this module only
// copies typed arrays and JSON readouts out of WASM linear memory.

const utf8 = new TextDecoder();

/** Scene codes matching `SceneKind` in `crates/simbiguity-glaciers-wasm`. */
export const SCENES = Object.freeze({
  grow: 0,
  retreat: 1,
  carve: 2,
});

export class GlacierScene {
  constructor(w, sceneCode, frameHost = null) {
    this.w = w;
    this.handle = w.glaciers_new(sceneCode);
    if (this.handle === 0) throw new Error(this.lastError());
    this.frameHost = frameHost;
    this.frameHandle = frameHost ? frameHost.create() : 0;
  }

  lastError() {
    return utf8.decode(
      new Uint8Array(
        this.w.memory.buffer,
        this.w.glaciers_last_error_ptr(),
        this.w.glaciers_last_error_len(),
      ),
    );
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  advance(years) {
    return this.check(this.w.glaciers_advance(this.handle, years));
  }

  setClimate(elaM, gradientPerYear, warmingC) {
    return this.check(
      this.w.glaciers_set_climate(this.handle, elaM, gradientPerYear, warmingC),
    );
  }

  setHideIce(hide) {
    return this.check(this.w.glaciers_set_hide_ice(this.handle, hide ? 1 : 0));
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.glaciers_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.glaciers_zoom(this.handle, factor));
  }

  meshVersion() {
    return this.w.glaciers_mesh_version(this.handle);
  }

  fingerprint() {
    return this.w.glaciers_fingerprint(this.handle);
  }

  meshes() {
    const { w, handle: h } = this;
    const count = this.check(w.glaciers_mesh_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const surfaceLen = w.glaciers_mesh_surface_len(h, id);
      out.push({
        id,
        vertices: new Float32Array(
          w.memory.buffer,
          w.glaciers_mesh_vertices_ptr(h, id),
          w.glaciers_mesh_vertices_len(h, id),
        ).slice(),
        indices: new Uint32Array(
          w.memory.buffer,
          w.glaciers_mesh_indices_ptr(h, id),
          w.glaciers_mesh_indices_len(h, id),
        ).slice(),
        surface: surfaceLen > 0
          ? new Float32Array(w.memory.buffer, w.glaciers_mesh_surface_ptr(h, id), surfaceLen).slice()
          : null,
      });
    }
    return out;
  }

  textures() {
    const { w, handle: h } = this;
    const count = this.check(w.glaciers_texture_count(h));
    const out = [];
    for (let id = 0; id < count; id++) {
      const srgb = this.check(w.glaciers_texture_srgb(h, id)) === 1;
      out.push({
        id,
        width: w.glaciers_texture_width(h, id),
        height: w.glaciers_texture_height(h, id),
        srgb,
        pixels: new Uint8Array(
          w.memory.buffer,
          w.glaciers_texture_pixels_ptr(h, id),
          w.glaciers_texture_pixels_len(h, id),
        ).slice(),
      });
    }
    return out;
  }

  /** Returns a view of the current delta scene-wire bytes in glaciers memory. */
  sceneWire() {
    const { w, handle: h } = this;
    const len = this.check(w.glaciers_scene_wire(h));
    return new Uint8Array(w.memory.buffer, w.glaciers_wire_ptr(h), len);
  }

  /** Pairs glaciers' scene-wire output with the shared frame module (copy only). */
  frame(width, height, frameHost = this.frameHost) {
    const host = frameHost ?? this.frameHost;
    if (!host) {
      throw new Error("GlacierScene.frame requires a shared frameHost instance");
    }
    if (host !== this.frameHost) {
      if (this.frameHost && this.frameHandle) this.frameHost.free(this.frameHandle);
      this.frameHost = host;
      this.frameHandle = host.create();
    } else if (!this.frameHandle) {
      this.frameHandle = host.create();
    }
    const wire = this.sceneWire();
    host.apply(this.frameHandle, wire);
    return host.encode(this.frameHandle, width, height);
  }

  readouts() {
    const len = this.check(this.w.glaciers_readouts(this.handle));
    return JSON.parse(
      utf8.decode(
        new Uint8Array(this.w.memory.buffer, this.w.glaciers_text_ptr(this.handle), len),
      ),
    );
  }

  free() {
    if (this.frameHost && this.frameHandle) {
      this.frameHost.free(this.frameHandle);
      this.frameHandle = 0;
    }
    if (this.handle) {
      this.w.glaciers_free(this.handle);
      this.handle = 0;
    }
  }
}
