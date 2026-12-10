// flocks-bridge.js — thin wrapper over simbiguity-flocks-wasm exports.
// All collective motion physics, spatial hashing, instanced scene encoding and
// Vicsek plotting live in Rust; this module only reads typed views from WASM memory.

const utf8 = new TextDecoder();

/** Scene codes matching `SceneKind` in `crates/simbiguity-flocks-wasm`. */
export const SCENES = Object.freeze({
  murmuration: 0,
  sardines: 1,
  vicsek: 2,
  single: 3,
});

/** Decodes the bridge's last UTF-8 error message from WASM linear memory. */
export function readLastError(w) {
  return utf8.decode(
    new Uint8Array(
      w.memory.buffer,
      w.flocks_last_error_ptr(),
      w.flocks_last_error_len(),
    ),
  );
}

/** Reads every static 3D mesh buffer owned by flocks handle `h`. */
export function readMeshes(w, h, check) {
  const count = check(w.flocks_mesh_count(h));
  const out = [];
  for (let id = 0; id < count; id++) {
    out.push({
      id,
      vertices: new Float32Array(
        w.memory.buffer,
        w.flocks_mesh_vertices_ptr(h, id),
        w.flocks_mesh_vertices_len(h, id),
      ).slice(),
      indices: new Uint32Array(
        w.memory.buffer,
        w.flocks_mesh_indices_ptr(h, id),
        w.flocks_mesh_indices_len(h, id),
      ).slice(),
    });
  }
  return out;
}

/** Builds and reads the `simbiguity-plot` order-parameter chart buffers for handle `h`. */
export function readChart(w, h, width, height, check) {
  check(w.flocks_chart_draw(h, width, height));
  const meshCount = check(w.flocks_chart_mesh_count(h));
  const meshes = [];
  for (let id = 0; id < meshCount; id++) {
    meshes.push({
      vertices: new Float32Array(
        w.memory.buffer,
        w.flocks_chart_mesh_vertices_ptr(h, id),
        w.flocks_chart_mesh_vertices_len(h, id),
      ).slice(),
      indices: new Uint32Array(
        w.memory.buffer,
        w.flocks_chart_mesh_indices_ptr(h, id),
        w.flocks_chart_mesh_indices_len(h, id),
      ).slice(),
    });
  }
  const commands = new Uint32Array(
    w.memory.buffer,
    w.flocks_chart_commands_ptr(h),
    w.flocks_chart_commands_len(h),
  ).slice();
  const labels = JSON.parse(
    utf8.decode(
      new Uint8Array(
        w.memory.buffer,
        w.flocks_chart_labels_ptr(h),
        w.flocks_chart_labels_len(h),
      ),
    ),
  );
  return { meshes, commands, labels };
}

/** Reads and parses the UTF-8 readout JSON produced by `flocks_readouts(h)`. */
export function readReadoutsJson(w, h, check) {
  const len = check(w.flocks_readouts(h));
  return JSON.parse(
    utf8.decode(new Uint8Array(w.memory.buffer, w.flocks_text_ptr(h), len)),
  );
}

export class FlockScene {
  constructor(w, sceneCode, count = 0, seed = 42) {
    this.w = w;
    this.handle = w.flocks_new(sceneCode, count, seed);
    if (this.handle === 0) throw new Error(readLastError(w));
  }

  lastError() {
    return readLastError(this.w);
  }

  check(code) {
    if (code < 0) throw new Error(readLastError(this.w));
    return code;
  }

  step(dt) {
    return this.check(this.w.flocks_step(this.handle, dt));
  }

  orderParameter() {
    return this.w.flocks_order_parameter(this.handle);
  }

  /** Packed `[tx, ty, tz, scale, qx, qy, qz, qw, r, g, b, a]` per agent. */
  transforms() {
    const len = this.w.flocks_transforms_len(this.handle);
    if (len === 0) return new Float32Array(0);
    return new Float32Array(
      this.w.memory.buffer,
      this.w.flocks_transforms_ptr(this.handle),
      len,
    ).slice();
  }

  setPredatorActive(active) {
    return this.check(this.w.flocks_set_predator_active(this.handle, active ? 1 : 0));
  }

  steerPredator(x, y, z) {
    return this.check(this.w.flocks_steer_predator(this.handle, x, y, z));
  }

  steerPredatorScreen(px, py, width, height) {
    return this.check(
      this.w.flocks_steer_predator_screen(this.handle, px, py, width, height),
    );
  }

  setPredatorPursue() {
    return this.check(this.w.flocks_set_predator_pursue(this.handle));
  }

  setNoise(eta) {
    return this.check(this.w.flocks_set_noise(this.handle, eta));
  }

  setWind(scale) {
    return this.check(this.w.flocks_set_wind(this.handle, scale));
  }

  orbit(dYaw, dPitch) {
    return this.check(this.w.flocks_orbit(this.handle, dYaw, dPitch));
  }

  zoom(factor) {
    return this.check(this.w.flocks_zoom(this.handle, factor));
  }

  meshes() {
    return readMeshes(this.w, this.handle, (c) => this.check(c));
  }

  frame(width, height) {
    const words = this.check(this.w.flocks_encode(this.handle, width, height));
    return new Uint32Array(
      this.w.memory.buffer,
      this.w.flocks_commands_ptr(this.handle),
      words,
    ).slice();
  }

  chart(width, height) {
    return readChart(this.w, this.handle, width, height, (c) => this.check(c));
  }

  readouts() {
    return readReadoutsJson(this.w, this.handle, (c) => this.check(c));
  }

  free() {
    if (this.handle) {
      this.w.flocks_free(this.handle);
      this.handle = 0;
    }
  }
}
