// forest-stand-bridge.js — thin JS wrapper over the `plants_forest_*` WASM
// exports for individual-based forest gap dynamics and photoreal 3D encoding.

const utf8 = new TextDecoder();

/** Reads every static 3D mesh buffer owned by forest handle `h`. */
export function readForestMeshes(w, h, check) {
  const count = check(w.plants_forest_mesh_count(h));
  const out = [];
  for (let id = 0; id < count; id++) {
    const sLen = w.plants_forest_mesh_surface_len(h, id);
    out.push({
      id,
      vertices: new Float32Array(
        w.memory.buffer,
        w.plants_forest_mesh_vertices_ptr(h, id),
        w.plants_forest_mesh_vertices_len(h, id),
      ).slice(),
      indices: new Uint32Array(
        w.memory.buffer,
        w.plants_forest_mesh_indices_ptr(h, id),
        w.plants_forest_mesh_indices_len(h, id),
      ).slice(),
      surface: sLen > 0
        ? new Float32Array(
          w.memory.buffer,
          w.plants_forest_mesh_surface_ptr(h, id),
          sLen,
        ).slice()
        : null,
    });
  }
  return out;
}

/** Reads every 3D RGBA8 texture owned by forest handle `h`. */
export function readForestTextures(w, h, check) {
  const count = check(w.plants_forest_texture_count(h));
  const out = [];
  for (let id = 0; id < count; id++) {
    const len = w.plants_forest_texture_pixels_len(h, id);
    out.push({
      id,
      width: w.plants_forest_texture_width(h, id),
      height: w.plants_forest_texture_height(h, id),
      srgb: check(w.plants_forest_texture_srgb(h, id)) > 0,
      pixels: len > 0
        ? new Uint8Array(
          w.memory.buffer,
          w.plants_forest_texture_pixels_ptr(h, id),
          len,
        ).slice()
        : new Uint8Array(0),
    });
  }
  return out;
}

/** Copies a contiguous `Float32Array` view from WASM memory, or returns empty. */
function copyF32View(w, ptr, len) {
  if (!len) return new Float32Array(0);
  return new Float32Array(w.memory.buffer, ptr, len).slice();
}

/** Decodes the bridge's last UTF-8 error message from WASM linear memory. */
function readBridgeError(w) {
  return utf8.decode(
    new Uint8Array(w.memory.buffer, w.plants_last_error_ptr(), w.plants_last_error_len()),
  );
}

/** Wrapper over an individual-based forest gap-dynamics stand handle. */
export class ForestStand {
  constructor(w, presetCode = 0, seed = 42) {
    this.w = w;
    this.handle = w.plants_forest_new(presetCode, seed);
    if (this.handle === 0) throw new Error(readBridgeError(w));
  }

  check(code) {
    if (code < 0) throw new Error(readBridgeError(this.w));
    return code;
  }

  step(years = 1) { return this.check(this.w.plants_forest_step(this.handle, years)); }
  setYear(year) { return this.check(this.w.plants_forest_set_year(this.handle, year)); }
  storm(cx, cz, radius, severity = 0.95) {
    return this.check(this.w.plants_forest_storm(this.handle, cx, cz, radius, severity));
  }
  disturbRect(ix0, iz0, ix1, iz1) {
    return this.check(this.w.plants_forest_disturb_rect(this.handle, ix0, iz0, ix1, iz1));
  }
  fellAt(x, z) { return this.check(this.w.plants_forest_fell_at(this.handle, x, z)); }

  inspectTree(treeId) {
    const len = this.check(this.w.plants_forest_inspect_tree(this.handle, treeId));
    return JSON.parse(
      utf8.decode(new Uint8Array(this.w.memory.buffer, this.w.plants_forest_text_ptr(this.handle), len)),
    );
  }

  instances() {
    return copyF32View(this.w, this.w.plants_forest_instances_ptr(this.handle), this.w.plants_forest_instances_len(this.handle));
  }
  fallen() {
    return copyF32View(this.w, this.w.plants_forest_fallen_ptr(this.handle), this.w.plants_forest_fallen_len(this.handle));
  }
  lightGrid() {
    return copyF32View(this.w, this.w.plants_forest_light_grid_ptr(this.handle), this.w.plants_forest_light_grid_len(this.handle));
  }
  history() {
    return copyF32View(this.w, this.w.plants_forest_history_ptr(this.handle), this.w.plants_forest_history_len(this.handle));
  }

  readouts() {
    const len = this.check(this.w.plants_forest_readouts(this.handle));
    return JSON.parse(
      utf8.decode(new Uint8Array(this.w.memory.buffer, this.w.plants_forest_text_ptr(this.handle), len)),
    );
  }

  orbit(dYaw, dPitch) { return this.check(this.w.plants_forest_orbit(this.handle, dYaw, dPitch)); }
  zoom(factor) { return this.check(this.w.plants_forest_zoom(this.handle, factor)); }
  setCamera(yaw, pitch, distance, targetY) {
    return this.check(this.w.plants_forest_set_camera(this.handle, yaw, pitch, distance, targetY));
  }
  setSeason(dayOfYear, temperatureC) {
    return this.check(this.w.plants_forest_set_season(this.handle, dayOfYear, temperatureC));
  }
  setSunHour(hourUtc) { return this.check(this.w.plants_forest_set_sun_hour(this.handle, hourUtc)); }
  setHillside(enabled) {
    if (typeof this.w.plants_forest_set_hillside !== "function") return 0;
    return this.check(this.w.plants_forest_set_hillside(this.handle, enabled ? 1 : 0));
  }
  textureBindings() {
    if (typeof this.w.plants_forest_texture_bindings !== "function") return [];
    const len = this.check(this.w.plants_forest_texture_bindings(this.handle));
    if (!len) return [];
    return JSON.parse(
      utf8.decode(new Uint8Array(this.w.memory.buffer, this.w.plants_forest_text_ptr(this.handle), len)),
    );
  }

  pick(ndcX, ndcY) {
    const hit = this.check(this.w.plants_forest_pick(this.handle, ndcX, ndcY));
    if (hit <= 0) return null;
    return { x: this.w.plants_forest_pick_x(this.handle), z: this.w.plants_forest_pick_z(this.handle) };
  }

  meshVersion() { return this.w.plants_forest_mesh_version(this.handle) >>> 0; }
  meshes() { return readForestMeshes(this.w, this.handle, (c) => this.check(c)); }
  textureVersion() { return this.w.plants_forest_texture_version(this.handle) >>> 0; }
  textures() { return readForestTextures(this.w, this.handle, (c) => this.check(c)); }

  frame(width, height) {
    const words = this.check(this.w.plants_forest_encode(this.handle, width, height));
    return new Uint32Array(
      this.w.memory.buffer,
      this.w.plants_forest_commands_ptr(this.handle),
      words,
    ).slice();
  }

  fingerprint() { return this.w.plants_forest_fingerprint(this.handle); }

  free() {
    if (this.handle) {
      this.w.plants_forest_free(this.handle);
      this.handle = 0;
    }
  }
}
