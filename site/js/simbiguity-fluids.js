// simbiguity-fluids.js — the `Fluids` wrapper reused by `./engines/fluids.js`.
// Outside callers and demos load the bridge through `./engines/fluids.js`
// (`loadFluids`).
//
// No bundler, no npm, no generated glue. The Rust side
// (crates/simbiguity-fluids-wasm) does all the physics, builds every frame's
// draw commands and draws the tank's pixels; this file only wraps handles in
// small classes and copies finished bytes out of linear memory.

/** Thrown when the bridge refuses a call; `message` is the engine's reason. */
export class FluidsError extends Error {
  constructor(message) {
    super(message);
    this.name = "FluidsError";
  }
}

/** The pressure preconditioners, by the number the bridge expects. */
export const PRECONDITIONERS = Object.freeze({ multigrid: 0, mic0: 1 });

/** Maps a preconditioner name ("multigrid" or "mic0") to its bridge code, defaulting to multigrid. */
export function preconditionerCode(name) {
  return PRECONDITIONERS[name ?? "multigrid"] ?? PRECONDITIONERS.multigrid;
}

/** The 3D scenes, by the number the bridge expects. */
export const ROOMS = Object.freeze({ candle: 0, draught: 1, kettle: 2 });

/** `f64`s in the readouts buffer (READOUT_COUNT in the bridge). */
export const READOUT_COUNT = 6;

/**
 * Names the readouts buffer's slots. Pure.
 * @param {ArrayLike<number>} r at least `READOUT_COUNT` numbers
 */
export function readoutsFromArray(r) {
  if (r.length < READOUT_COUNT) {
    throw new RangeError(`fluid readouts need ${READOUT_COUNT} numbers, got ${r.length}`);
  }
  return { time: r[0], steps: r[1], iterations: r[2], divergence: r[3], smoke: r[4], fastest: r[5] };
}

/** The liquid scenes, by the number the bridge expects. */
export const POOLS = Object.freeze({ fill: 0, drain: 1, ripple: 2 });

/**
 * Names a pool's readouts buffer slots (POOL_READOUT_COUNT in the bridge). Pure.
 * `litres` is per centimetre of tank depth (the 2D tank is one 1 cm cell deep);
 * `level` is the water's height above the basin floor, the hole, or the still pond;
 * `jet` and `torricelli` are only set for the tank with a hole.
 * @param {ArrayLike<number>} r at least `READOUT_COUNT` numbers
 */
export function poolReadoutsFromArray(r) {
  if (r.length < READOUT_COUNT) {
    throw new RangeError(`pool readouts need ${READOUT_COUNT} numbers, got ${r.length}`);
  }
  return { time: r[0], litres: r[1], level: r[2], jet: r[3], torricelli: r[4], fastest: r[5] };
}

/** The loaded bridge: a factory for rooms and tanks. */
export class Fluids {
  constructor(w) {
    this.w = w;
    this.utf8 = new TextDecoder();
  }

  lastError() {
    const { w } = this;
    return this.utf8.decode(
      new Uint8Array(w.memory.buffer, w.fluids_last_error_ptr(), w.fluids_last_error_len()).slice(),
    );
  }

  /** Configures worker threads for the fluids solver (returns active thread count). */
  setThreads(n) {
    return typeof this.w.fluids_set_threads === "function"
      ? (this.w.fluids_set_threads(n >>> 0) >>> 0)
      : 1;
  }

  /** Active thread count for the fluids solver (`1` when single-threaded). */
  threads() {
    return typeof this.w.fluids_threads === "function"
      ? (this.w.fluids_threads() >>> 0)
      : 1;
  }

  check(code) {
    if (code < 0) throw new FluidsError(this.lastError());
    return code;
  }

  handle(h) {
    if (!h) throw new FluidsError(this.lastError());
    return h;
  }

  /**
   * A 3D scene: "candle", "draught" or "kettle".
   * Optional `options`: `{ nx, preconditioner }` to choose resolution (8..=64)
   * and solver ("multigrid" or "mic0").
   */
  room(name, options = null) {
    if (!(name in ROOMS)) throw new FluidsError(`no scene "${name}"`);
    if (options && typeof this.w.fluids_room_new_scaled === "function") {
      const nx = options.nx ?? 24;
      const precon = preconditionerCode(options.preconditioner);
      return new Room(this, this.handle(this.w.fluids_room_new_scaled(ROOMS[name], nx, precon)));
    }
    return new Room(this, this.handle(this.w.fluids_room_new(ROOMS[name])));
  }

  /**
   * The 2D tank to stir.
   * Optional `options`: `{ scale, preconditioner }` (`scale` 1 or 2).
   */
  tank(options = null) {
    if (options && typeof this.w.fluids_tank_new_scaled === "function") {
      const scale = options.scale ?? 1;
      const precon = preconditionerCode(options.preconditioner);
      return new Tank(this, this.handle(this.w.fluids_tank_new_scaled(scale, precon)));
    }
    return new Tank(this, this.handle(this.w.fluids_tank_new()));
  }

  /**
   * The 2D cylinder-wake tank preset with uniform inflow, upstream dye, and
   * live Strouhal tracking.
   * Optional `options`: `{ re, scale, preconditioner }` (`re` 40..=150, `scale` 1 or 2).
   */
  cylinderWake(options = null) {
    const re = options?.re ?? 100;
    const scale = options?.scale ?? 1;
    const precon = preconditionerCode(options?.preconditioner);
    return new Tank(this, this.handle(this.w.fluids_tank_new_cylinder(re, scale, precon)));
  }

  /**
   * A 2D liquid scene seen from the side: "fill", "drain" or "ripple".
   * Optional `options`: `{ scale, preconditioner, narrowBand }`.
   */
  pool(name, options = null) {
    if (!(name in POOLS)) throw new FluidsError(`no pool scene "${name}"`);
    if (options && typeof this.w.fluids_pool_new_scaled === "function") {
      const scale = options.scale ?? 1;
      const precon = preconditionerCode(options.preconditioner);
      const band = options.narrowBand ?? 3;
      return new Pool(
        this,
        this.handle(this.w.fluids_pool_new_scaled(POOLS[name], scale, precon, band)),
      );
    }
    return new Pool(this, this.handle(this.w.fluids_pool_new(POOLS[name])));
  }

  /**
   * A 3D free-surface liquid scene ("fill", "drain" or "ripple") whose
   * marching-tetrahedra water mesh is replaced each frame via `ReplaceMesh`.
   * Optional `options`: `{ scale, preconditioner }`.
   */
  surface(name, options = null) {
    if (!(name in POOLS)) throw new FluidsError(`no pool scene "${name}"`);
    if (options && typeof this.w.fluids_surface_new_scaled === "function") {
      const scale = options.scale ?? 1;
      const precon = preconditionerCode(options.preconditioner);
      return new Surface(
        this,
        this.handle(this.w.fluids_surface_new_scaled(POOLS[name], scale, precon)),
      );
    }
    return new Surface(this, this.handle(this.w.fluids_surface_new(POOLS[name])));
  }
}

/** Reads every static/placeholder mesh for a 3D room or liquid surface session. */
function readSessionMeshes(w, fluids, handle) {
  const check = (c) => fluids.check(c);
  const out = [];
  const count = check(w.fluids_mesh_count(handle));
  for (let i = 0; i < count; i++) {
    out.push({
      id: i,
      vertices: new Float32Array(w.memory.buffer, w.fluids_mesh_vertices_ptr(handle, i), check(w.fluids_mesh_vertices_len(handle, i))).slice(),
      indices: new Uint32Array(w.memory.buffer, w.fluids_mesh_indices_ptr(handle, i), check(w.fluids_mesh_indices_len(handle, i))).slice(),
    });
  }
  return out;
}

/** Copies a session's finished RGBA picture onto `canvas`. */
function blit(w, fluids, h, canvas) {
  const width = fluids.check(w.fluids_image_width(h));
  const height = fluids.check(w.fluids_image_height(h));
  const bytes = new Uint8ClampedArray(w.memory.buffer, w.fluids_image_ptr(h), width * height * 4).slice();
  if (canvas.width !== width) canvas.width = width;
  if (canvas.height !== height) canvas.height = height;
  canvas.getContext("2d").putImageData(new ImageData(bytes, width, height), 0, 0);
}

/** What rooms and tanks share. */
class Session {
  constructor(fluids, handle) {
    this.fluids = fluids;
    this.w = fluids.w;
    this.handle = handle;
  }
  advance(steps) { this.fluids.check(this.w.fluids_advance(this.handle, steps)); }
  dt() { return this.w.fluids_dt(this.handle); }
  lastIterations() {
    return typeof this.w.fluids_last_iterations === "function"
      ? this.fluids.check(this.w.fluids_last_iterations(this.handle))
      : 0;
  }
  readouts() {
    const n = this.fluids.check(this.w.fluids_readouts(this.handle));
    return readoutsFromArray(new Float64Array(this.w.memory.buffer, this.w.fluids_readouts_ptr(this.handle), n));
  }
  free() { this.fluids.check(this.w.fluids_free(this.handle)); }
}

/** Smoke or steam in a 3D box, drawn by the shared WebGL2 executor. */
class Room extends Session {
  /** Every mesh's vertex floats and indices, copied out for upload. */
  meshes() {
    return readSessionMeshes(this.w, this.fluids, this.handle);
  }

  /** The smoke volume's cell counts, `[x, y, z]`. */
  volumeDims() {
    return [0, 1, 2].map((a) => this.fluids.check(this.w.fluids_room_volume_dim(this.handle, a)));
  }

  /** The smoke as one byte per cell (a view into WASM memory: upload it at once). */
  volume() {
    const n = this.fluids.check(this.w.fluids_room_volume(this.handle));
    return new Uint8Array(this.w.memory.buffer, this.w.fluids_room_volume_ptr(this.handle), n);
  }

  /** One frame's command words, copied out of linear memory. */
  frame(width, height) {
    const n = this.fluids.check(this.w.fluids_room_encode(this.handle, width, height));
    return new Uint32Array(this.w.memory.buffer, this.w.fluids_room_commands_ptr(this.handle), n).slice();
  }

  /**
   * Packs the room's GPU compute parameters for horizontal resolution `nx`
   * (or clears the GPU volume dimension override when `nx === 0`).
   */
  gpuParams(nx) {
    if (typeof this.w.fluids_room_gpu_params !== "function") return null;
    const n = this.fluids.check(this.w.fluids_room_gpu_params(this.handle, nx));
    if (n === 0) return null;
    return new Float32Array(this.w.memory.buffer, this.w.fluids_room_gpu_params_ptr(this.handle), n).slice();
  }

  orbit(dYawDeg, dPitchDeg) { this.fluids.check(this.w.fluids_room_orbit(this.handle, dYawDeg, dPitchDeg)); }
  zoom(factor) { this.fluids.check(this.w.fluids_room_zoom(this.handle, factor)); }
}

/** The 2D tank: stirred by dragging, drawn as pixels by Rust. */
class Tank extends Session {
  /** Stir at picture fractions (fx, fy) with a drag velocity in picture-widths per second. */
  stir(fx, fy, vx, vy, dye = 0) {
    this.fluids.check(this.w.fluids_tank_stir(this.handle, fx, fy, vx, vy, dye));
  }

  /** Sets the tank turning like a whirlpool at `speed` m/s. */
  swirl(speed = 0.3) { this.fluids.check(this.w.fluids_tank_swirl(this.handle, speed)); }

  /** Updates the Reynolds number (40..=150) of a cylinder-wake tank in place. */
  setReynolds(re) {
    if (typeof this.w.fluids_tank_set_reynolds === "function") {
      this.fluids.check(this.w.fluids_tank_set_reynolds(this.handle, re));
    }
  }

  /** Live measured Strouhal number (`0` while steady or settling). */
  strouhal() {
    return typeof this.w.fluids_tank_strouhal === "function"
      ? this.w.fluids_tank_strouhal(this.handle)
      : 0;
  }

  /** Williamson (1996) reference Strouhal number at the current Reynolds number (`0` if Re < 47). */
  williamsonStrouhal() {
    return typeof this.w.fluids_tank_williamson_strouhal === "function"
      ? this.w.fluids_tank_williamson_strouhal(this.handle)
      : 0;
  }

  /** Draws the dye and copies the picture onto `canvas`. */
  draw(canvas) {
    this.fluids.check(this.w.fluids_tank_render(this.handle));
    blit(this.w, this.fluids, this.handle, canvas);
  }
}

/** Liquid water seen from the side, drawn as pixels by Rust. */
class Pool extends Session {
  /** The pool's own readouts (see `poolReadoutsFromArray`). */
  readouts() {
    const n = this.fluids.check(this.w.fluids_readouts(this.handle));
    return poolReadoutsFromArray(new Float64Array(this.w.memory.buffer, this.w.fluids_readouts_ptr(this.handle), n));
  }

  /** Drops a pebble at `fx`, a fraction of the picture's width. */
  drop(fx) { this.fluids.check(this.w.fluids_pool_drop(this.handle, fx)); }

  /** Toggles the narrow-band debug overlay (narrow band, interior, particles). */
  setDebug(enabled) {
    if (typeof this.w.fluids_pool_set_debug === "function") {
      this.fluids.check(this.w.fluids_pool_set_debug(this.handle, enabled ? 1 : 0));
    }
  }

  /** Draws the water and copies the picture onto `canvas`. */
  draw(canvas) {
    this.fluids.check(this.w.fluids_pool_render(this.handle));
    blit(this.w, this.fluids, this.handle, canvas);
  }
}

/** 3D free-surface liquid rendered via `Command::ReplaceMesh`. */
class Surface extends Session {
  /** Static basin meshes plus the placeholder water mesh, copied out for upload. */
  meshes() {
    return readSessionMeshes(this.w, this.fluids, this.handle);
  }

  /** The 3D simulation grid cell counts `[nx, ny, nz]`. */
  gridDims() {
    return [0, 1, 2].map((a) => this.fluids.check(this.w.fluids_surface_dim(this.handle, a)));
  }

  /** The surface's liquid readouts (see `poolReadoutsFromArray`). */
  readouts() {
    const n = this.fluids.check(this.w.fluids_readouts(this.handle));
    return poolReadoutsFromArray(new Float64Array(this.w.memory.buffer, this.w.fluids_readouts_ptr(this.handle), n));
  }

  /** One 3D frame's command words (including `ReplaceMesh`), copied out of linear memory. */
  frame(width, height) {
    const n = this.fluids.check(this.w.fluids_surface_encode(this.handle, width, height));
    return new Uint32Array(this.w.memory.buffer, this.w.fluids_surface_commands_ptr(this.handle), n).slice();
  }

  orbit(dYawDeg, dPitchDeg) { this.fluids.check(this.w.fluids_surface_orbit(this.handle, dYawDeg, dPitchDeg)); }
  zoom(factor) { this.fluids.check(this.w.fluids_surface_zoom(this.handle, factor)); }

  /** Drops a pebble at `(fx, fz)` fractions across the 3D tank. */
  drop(fx, fz = 0.5) { this.fluids.check(this.w.fluids_surface_drop(this.handle, fx, fz)); }
}
