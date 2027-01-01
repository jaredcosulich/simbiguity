// avalanche-bridge.js — thin wrapper over simbiguity-avalanche-wasm exports.
// All Voellmy-Salm / Savage-Hutter shallow granular flow, Rankine earth
// pressure, basal snowpack entrainment, coupled powder-snow cloud plumes,
// 3D alpine terrain + chalet geometry, ray-picking, and HDR/PBR draw-command
// encoding live in Rust; this module copies typed arrays and JSON readouts
// out of WASM linear memory.

const utf8 = new TextDecoder();

/** Preset codes matching `PresetKind` in `crates/simbiguity-avalanche-wasm`. */
export const PRESETS = Object.freeze({
  dry: 0,
  wet: 1,
  berm: 2,
  rock: 3,
});

/** Click interaction modes for `avalanche_click`. */
export const CLICK_MODES = Object.freeze({
  slab: 0,
  berm: 1,
});

function readSceneMeshes(w, h, check) {
  const count = check(w.avalanche_mesh_count(h));
  const out = [];
  for (let id = 0; id < count; id++) {
    const surfaceLen = w.avalanche_mesh_surface_len(h, id);
    out.push({
      id,
      vertices: new Float32Array(
        w.memory.buffer,
        w.avalanche_mesh_vertices_ptr(h, id),
        w.avalanche_mesh_vertices_len(h, id),
      ).slice(),
      indices: new Uint32Array(
        w.memory.buffer,
        w.avalanche_mesh_indices_ptr(h, id),
        w.avalanche_mesh_indices_len(h, id),
      ).slice(),
      surface: surfaceLen > 0
        ? new Float32Array(w.memory.buffer, w.avalanche_mesh_surface_ptr(h, id), surfaceLen).slice()
        : null,
    });
  }
  return out;
}

function readSceneTextures(w, h, check) {
  const count = check(w.avalanche_texture_count(h));
  const out = [];
  for (let id = 0; id < count; id++) {
    const srgb = check(w.avalanche_texture_srgb(h, id)) === 1;
    out.push({
      id,
      width: w.avalanche_texture_width(h, id),
      height: w.avalanche_texture_height(h, id),
      srgb,
      pixels: new Uint8Array(
        w.memory.buffer,
        w.avalanche_texture_pixels_ptr(h, id),
        w.avalanche_texture_pixels_len(h, id),
      ).slice(),
    });
  }
  return out;
}

export class AvalancheScene {
  constructor(w, presetCode, slabDepthM = null, warmupS = null, preallocatedHandle = null) {
    this.w = w;
    if (preallocatedHandle !== null) {
      this.handle = preallocatedHandle;
    } else if (slabDepthM !== null && warmupS !== null) {
      this.handle = w.avalanche_new_custom(presetCode, slabDepthM, warmupS);
    } else {
      this.handle = w.avalanche_new(presetCode);
    }
    if (this.handle === 0) throw new Error(this.lastError());
  }

  /**
   * Builds a scene with custom rheology (`mu`, `xi`, `entrainmentOn`) and
   * initial `slabDepthM`, warming the field (`min(warmupS, 20)`) before a
   * single visual bake.
   */
  static warmed(w, presetCode, slabDepthM, mu, xi, entrainmentOn, warmupS) {
    const handle = w.avalanche_new_warmed(
      presetCode,
      slabDepthM,
      mu,
      xi,
      entrainmentOn ? 1 : 0,
      warmupS,
    );
    return new AvalancheScene(w, presetCode, slabDepthM, warmupS, handle);
  }

  lastError() {
    return utf8.decode(
      new Uint8Array(
        this.w.memory.buffer,
        this.w.avalanche_last_error_ptr(),
        this.w.avalanche_last_error_len(),
      ),
    );
  }

  check(code) {
    if (code < 0) throw new Error(this.lastError());
    return code;
  }

  step(dtSeconds) {
    return this.check(this.w.avalanche_step(this.handle, dtSeconds));
  }

  setParams(mu, xi, slabDepthM, entrainmentOn) {
    return this.check(
      this.w.avalanche_set_params(this.handle, mu, xi, slabDepthM, entrainmentOn ? 1 : 0),
    );
  }

  triggerSlab(xM, zM) {
    return this.check(this.w.avalanche_trigger_slab(this.handle, xM, zM));
  }

  placeBerm(xM, zM) {
    return this.check(this.w.avalanche_place_berm(this.handle, xM, zM));
  }

  click(px, py, width, height, mode = CLICK_MODES.slab) {
    const modeCode = typeof mode === "number" ? mode : (CLICK_MODES[mode] ?? CLICK_MODES.slab);
    return this.check(this.w.avalanche_click(this.handle, px, py, width, height, modeCode)) === 1;
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.avalanche_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.avalanche_zoom(this.handle, factor));
  }

  setCamera(yaw, pitch, distance) {
    return this.check(this.w.avalanche_set_camera(this.handle, yaw, pitch, distance));
  }

  meshVersion() {
    return this.w.avalanche_mesh_version(this.handle);
  }

  textureVersion() {
    return this.w.avalanche_texture_version(this.handle);
  }

  fingerprint() {
    return this.w.avalanche_fingerprint(this.handle);
  }

  meshes() {
    return readSceneMeshes(this.w, this.handle, (code) => this.check(code));
  }

  textures() {
    return readSceneTextures(this.w, this.handle, (code) => this.check(code));
  }

  frame(width, height) {
    const { w, handle: h } = this;
    const words = this.check(w.avalanche_encode(h, width, height));
    return new Uint32Array(w.memory.buffer, w.avalanche_commands_ptr(h), words).slice();
  }

  readouts() {
    const len = this.check(this.w.avalanche_readouts(this.handle));
    return JSON.parse(
      utf8.decode(
        new Uint8Array(this.w.memory.buffer, this.w.avalanche_text_ptr(this.handle), len),
      ),
    );
  }

  free() {
    if (this.handle) {
      this.w.avalanche_free(this.handle);
      this.handle = 0;
    }
  }
}
