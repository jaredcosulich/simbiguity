// simbiguity-waves.js — the JavaScript side of the waves WASM bridge.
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
 * Fetches and instantiates the waves bridge.
 * @param {string | URL} url where simbiguity_waves_wasm.wasm is served
 */
export async function loadWaves(url) {
  const bytes = await (await fetch(url)).arrayBuffer();
  const { instance } = await WebAssembly.instantiate(bytes, {});
  return new Waves(instance.exports);
}

/** The loaded bridge: a factory for strings, pipes and tanks. */
export class Waves {
  constructor(w) {
    this.w = w;
    this.utf8 = new TextDecoder();
  }

  lastError() {
    const { w } = this;
    return this.utf8.decode(new Uint8Array(w.memory.buffer, w.waves_last_error_ptr(), w.waves_last_error_len()));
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
  draw(canvas) {
    this.waves.status(this.waves.w.waves_render_tank(this.handle));
    this.waves.blit(this.handle, canvas);
  }
  free() { this.waves.w.waves_free(this.handle); }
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
