// simbiguity-waves.js — the `Waves` wrapper reused by `./engines/waves.js`.
// Outside callers and demos load the bridge through `./engines/waves.js`
// (`loadWaves`).
//
// No bundler, no npm, no generated glue. The Rust side
// (crates/simbiguity-waves-wasm) does all the physics, the sound and the
// drawing; this file only wraps handles in small classes, copies finished
// pixels to a canvas and queues finished samples into WebAudio.

/** Thrown when the bridge refuses a call; `message` is the engine's reason. */
export class WavesError extends Error {
  constructor(message) {
    super(message);
    this.name = "WavesError";
  }
}

/**
 * Returns a typed-array view into WASM linear memory, copying out when backed
 * by a `SharedArrayBuffer` so WebGL/WebGPU texture uploads never reject it.
 */
export function unsharedView(TypedArrayCtor, buffer, ptr, len) {
  const view = new TypedArrayCtor(buffer, ptr, len);
  const isShared = typeof SharedArrayBuffer === "function" && buffer instanceof SharedArrayBuffer;
  return isShared ? view.slice() : view;
}

/** The loaded bridge: a factory for strings, pipes and tanks. */
export class Waves {
  constructor(w) {
    this.w = w;
    this.utf8 = new TextDecoder();
  }

  lastError() {
    const { w } = this;
    return this.utf8.decode(
      new Uint8Array(w.memory.buffer, w.waves_last_error_ptr(), w.waves_last_error_len()).slice(),
    );
  }

  /** Configures worker threads for the four-cascade ocean stepper (returns active thread count). */
  setThreads(n) {
    return typeof this.w.waves_set_threads === "function"
      ? (this.w.waves_set_threads(n >>> 0) >>> 0)
      : 1;
  }

  /** Active thread count for the four-cascade ocean stepper (`1` when single-threaded). */
  threads() {
    return typeof this.w.waves_threads === "function"
      ? (this.w.waves_threads() >>> 0)
      : 1;
  }

  check(handle) {
    if (!handle) throw new WavesError(this.lastError());
    return handle;
  }

  string({ length, waveSpeed, damping = 0, stiffness = 0 }) {
    return new Instrument(this, this.check(this.w.waves_string_new(length, waveSpeed, damping, stiffness)));
  }

  pipe({ length, radius, closed, damping = 0 }) {
    return new Instrument(this, this.check(this.w.waves_pipe_new(length, radius, closed ? 1 : 0, damping)));
  }

  doubleSlit({ separation, wavelength, courant }) {
    return new Tank(this, this.check(this.w.waves_tank_double_slit(separation, wavelength, courant)));
  }

  drum({ radius = 0.45, strikeOffset = 0.48, courant = 0.5 } = {}) {
    return new Tank(this, this.check(this.w.waves_tank_drum(radius, strikeOffset, courant)));
  }

  closedRect({ width = 1.0, height = 0.8, courant = 0.5 } = {}) {
    return new Tank(this, this.check(this.w.waves_tank_closed_rect(width, height, courant)));
  }

  ocean({ windSpeed = 9, depth = 80, fetch = 250000, hour = 17.65, seed = 42 } = {}) {
    return new Ocean(this, this.check(this.w.waves_ocean_new(windSpeed, depth, fetch, hour, seed >>> 0)));
  }

  /** Copies the handle's last rendered RGBA image onto `canvas`. */
  blit(handle, canvas) {
    const { w } = this;
    const width = w.waves_image_width(handle);
    const height = w.waves_image_height(handle);
    if (!width || !height) return;
    const bytes = new Uint8ClampedArray(w.memory.buffer, w.waves_image_ptr(handle), width * height * 4).slice();
    if (canvas.width !== width) canvas.width = width;
    if (canvas.height !== height) canvas.height = height;
    canvas.getContext("2d").putImageData(new ImageData(bytes, width, height), 0, 0);
  }

  status(code) {
    if (code < 0) throw new WavesError(this.lastError());
    return code;
  }
}

/** A string or a pipe. */
class Instrument {
  constructor(waves, handle) {
    this.waves = waves;
    this.handle = handle;
  }
  excite(position, amplitude) { this.waves.status(this.waves.w.waves_excite(this.handle, position, amplitude)); }
  advance(steps) { this.waves.status(this.waves.w.waves_advance(this.handle, steps)); }
  resonance(n) { return this.waves.w.waves_resonance(this.handle, n); }
  measuredFundamental() { return this.waves.w.waves_measured_fundamental(this.handle); }
  measuredPartial(n) { return this.waves.w.waves_measured_partial(this.handle, n); }

  /** Steps `seconds` of sound and returns the samples (a copy). */
  record(seconds) {
    const { w } = this.waves;
    const n = this.waves.status(w.waves_record(this.handle, Math.round(seconds * w.waves_sample_rate())));
    return new Float32Array(w.memory.buffer, w.waves_audio_ptr(this.handle), n).slice();
  }

  drawShape(canvas) {
    this.waves.status(this.waves.w.waves_render_line(this.handle, canvas.width, canvas.height));
    this.waves.blit(this.handle, canvas);
  }

  drawSpectrum(canvas, maxFrequency, bins) {
    const { w } = this.waves;
    this.waves.status(w.waves_spectrum(this.handle, maxFrequency, bins));
    this.waves.status(w.waves_render_spectrum(this.handle, canvas.width, canvas.height));
    this.waves.blit(this.handle, canvas);
  }

  free() { this.waves.w.waves_free(this.handle); }
}

/** A two-slit ripple tank. */
class Tank {
  constructor(waves, handle) {
    this.waves = waves;
    this.handle = handle;
  }
  advance(steps) { this.waves.status(this.waves.w.waves_tank_advance(this.handle, steps)); }
  time() { return this.waves.w.waves_tank_time(this.handle); }
  settleTime() { return this.waves.w.waves_tank_settle_time(this.handle); }
  predictedSpacing() { return this.waves.w.waves_tank_predicted_spacing(this.handle); }
  measuredSpacing() { return this.waves.w.waves_tank_measured_spacing(this.handle); }
  predictedOvertoneRatio() { return this.waves.w.waves_tank_predicted_overtone_ratio(this.handle); }
  measuredOvertoneRatio() { return this.waves.w.waves_tank_measured_overtone_ratio(this.handle); }
  draw(canvas) {
    this.waves.status(this.waves.w.waves_render_tank(this.handle));
    this.waves.blit(this.handle, canvas);
  }
  free() { this.waves.w.waves_free(this.handle); }
}

/** A 4-cascade spectral ocean with floating buoy and sky-lit 3D rendering. */
class Ocean {
  constructor(waves, handle) {
    this.waves = waves;
    this.handle = handle;
    this.foamUploaded = new WeakSet();
  }

  setParams({ windSpeed, depth, fetch, hour }) {
    this.waves.status(this.waves.w.waves_ocean_set_params(this.handle, windSpeed, depth, fetch, hour));
  }

  setShore(slope, shoreZ = -12.0) {
    if (typeof this.waves.w.waves_ocean_set_shore === "function") {
      this.waves.status(this.waves.w.waves_ocean_set_shore(this.handle, slope, shoreZ));
    }
  }

  setWeatherWind(enabled) {
    this.waves.status(this.waves.w.waves_ocean_set_weather_wind(this.handle, enabled ? 1 : 0));
  }

  setCamera({ yaw, pitch, distance, targetY = 0.9 }) {
    this.waves.status(this.waves.w.waves_ocean_set_camera(this.handle, yaw, pitch, distance, targetY));
  }

  step(dt) {
    this.waves.status(this.waves.w.waves_ocean_step(this.handle, dt));
  }

  /** Uploads every static scene mesh (clipmap rings, buoy parts, spray, beach) once. */
  uploadMeshes(exec) {
    const { w } = this.waves;
    const count = w.waves_ocean_mesh_count(this.handle);
    for (let i = 0; i < count; i++) {
      if (exec.hasMesh(i)) continue;
      const vPtr = w.waves_ocean_mesh_vertices_ptr(this.handle, i);
      const vLen = w.waves_ocean_mesh_vertices_len(this.handle, i);
      const iPtr = w.waves_ocean_mesh_indices_ptr(this.handle, i);
      const iLen = w.waves_ocean_mesh_indices_len(this.handle, i);
      const verts = new Float32Array(w.memory.buffer, vPtr, vLen).slice();
      const idx = new Uint32Array(w.memory.buffer, iPtr, iLen).slice();
      exec.uploadMesh(i, verts, idx);
    }
  }

  /** Uploads the static seamless cellular foam texture once per executor. */
  uploadFoamTexture(exec) {
    if (!exec || this.foamUploaded.has(exec)) return;
    const { w } = this.waves;
    if (
      typeof w.waves_ocean_foam_tex_id !== "function"
      || typeof w.waves_ocean_foam_tex_ptr !== "function"
      || typeof w.waves_ocean_foam_tex_size !== "function"
    ) {
      return;
    }
    const fn = w.waves_ocean_foam_tex_size(this.handle);
    if (fn <= 0) return;
    const foam = unsharedView(Uint8Array, w.memory.buffer, w.waves_ocean_foam_tex_ptr(this.handle), fn * fn * 4);
    exec.uploadTexture(w.waves_ocean_foam_tex_id(this.handle), fn, fn, foam, false);
    this.foamUploaded.add(exec);
  }

  /** Uploads the current frame's 4-cascade half-float ocean atlas, detail maps, and static foam map. */
  uploadTextures(exec) {
    const { w } = this.waves;
    const aw = w.waves_ocean_atlas_width(this.handle);
    const ah = w.waves_ocean_atlas_height(this.handle);
    const useFloat = typeof w.waves_ocean_is_float_atlas === "function"
      && w.waves_ocean_is_float_atlas(this.handle) === 1
      && typeof w.waves_ocean_atlas_f16_ptr === "function"
      && typeof exec.uploadHalfFloatTexture === "function";
    if (useFloat) {
      const f16 = unsharedView(Uint16Array, w.memory.buffer, w.waves_ocean_atlas_f16_ptr(this.handle), aw * ah * 4);
      exec.uploadHalfFloatTexture(w.waves_ocean_atlas_tex_id(this.handle), aw, ah, f16);
    } else {
      const atlas = unsharedView(Uint8Array, w.memory.buffer, w.waves_ocean_atlas_ptr(this.handle), aw * ah * 4);
      exec.uploadTexture(w.waves_ocean_atlas_tex_id(this.handle), aw, ah, atlas, false);
    }

    const dn = w.waves_ocean_detail_size(this.handle);
    const norm = unsharedView(Uint8Array, w.memory.buffer, w.waves_ocean_normal_map_ptr(this.handle), dn * dn * 4);
    exec.uploadTexture(w.waves_ocean_normal_tex_id(this.handle), dn, dn, norm, false);

    const mr = unsharedView(Uint8Array, w.memory.buffer, w.waves_ocean_roughness_map_ptr(this.handle), dn * dn * 4);
    exec.uploadTexture(w.waves_ocean_roughness_tex_id(this.handle), dn, dn, mr, false);

    this.uploadFoamTexture(exec);
  }

  /** Returns the texture IDs owned by this ocean handle. */
  textureIds() {
    const { w } = this.waves;
    return {
      atlasTexId: w.waves_ocean_atlas_tex_id(this.handle),
      normalTexId: w.waves_ocean_normal_tex_id(this.handle),
      mrTexId: w.waves_ocean_roughness_tex_id(this.handle),
      foamTexId: typeof w.waves_ocean_foam_tex_id === "function" ? w.waves_ocean_foam_tex_id(this.handle) : 3,
    };
  }

  /** Encodes one WebGL2 command buffer frame for `width × height` pixels. */
  encode(width, height) {
    const { w } = this.waves;
    const len = this.waves.status(w.waves_ocean_encode(this.handle, width, height));
    return new Uint32Array(w.memory.buffer, w.waves_ocean_cmd_ptr(this.handle), len).slice();
  }

  heightAt(x, z) { return this.waves.w.waves_ocean_height_at(this.handle, x, z); }
  velocityYAt(x, z) { return this.waves.w.waves_ocean_velocity_y_at(this.handle, x, z); }
  significantHeight() { return this.waves.w.waves_ocean_significant_height(this.handle); }
  dominantWavelength() { return this.waves.w.waves_ocean_dominant_wavelength(this.handle); }
  phaseSpeed() { return this.waves.w.waves_ocean_phase_speed(this.handle); }
  buoyHeight() { return this.waves.w.waves_ocean_buoy_height(this.handle); }
  buoyTiltDeg() { return this.waves.w.waves_ocean_buoy_tilt_deg(this.handle); }
  foamCoverage() { return this.waves.w.waves_ocean_foam_coverage(this.handle); }
  windSpeed() { return this.waves.w.waves_ocean_wind_speed(this.handle); }
  fingerprint() {
    return typeof this.waves.w.waves_ocean_fingerprint === "function"
      ? this.waves.w.waves_ocean_fingerprint(this.handle)
      : 0n;
  }

  free() { this.waves.w.waves_ocean_free(this.handle); }
}

/**
 * Plays `samples` (already computed at `sampleRate`) through WebAudio.
 * Browsers only allow sound after a click, so call this from one.
 */
export function play(context, samples, sampleRate) {
  const buffer = context.createBuffer(1, samples.length, sampleRate);
  buffer.copyToChannel(samples, 0);
  const source = context.createBufferSource();
  source.buffer = buffer;
  source.connect(context.destination);
  source.start();
  return source;
}
