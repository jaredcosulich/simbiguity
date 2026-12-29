// simbiguity-audio-mixer.js — playing the audio bridge's sounds through WebAudio.
//
// Kept apart from simbiguity-audio.js because it is the only part that
// touches the browser's audio graph. Every number it uses (level, how
// direct, pan, low-pass cutoff, the impulse response) comes from the Rust
// bridge; this file only wires nodes and sets their parameters.

/** The level, in dB, that plays at full volume. */
export const FULL_SCALE_DB = 62;

/** Linear gain for a level in dB: 0 dB below full scale is 1, every 20 dB less is ten times quieter. */
export function gainFor(levelDb) {
  return Math.min(2, Math.pow(10, (levelDb - FULL_SCALE_DB) / 20));
}

/**
 * The WebAudio graph: a dry path and a convolution-reverb path, mixed by
 * how direct the sound is, then low-passed, panned and scaled. Every
 * parameter comes from the bridge; nothing is computed here.
 */
export class Mixer {
  constructor(ctx, sampleRate) {
    this.ctx = ctx;
    this.sampleRate = sampleRate;
    this.reverbs = new Map();
  }

  buffer(samples) {
    const b = this.ctx.createBuffer(1, samples.length, this.sampleRate);
    b.copyToChannel(samples, 0);
    return b;
  }

  /** Remembers room `room`'s impulse response under `key` (rebuilt when the room changes). */
  setReverb(room, samples) { this.reverbs.set(room, this.buffer(samples)); }

  /**
   * Plays `samples` as heard: `gain` overall, `direct` 0–1 dry, the rest
   * through `room`'s reverb, low-passed above `cutoffHz`, panned to `pan`.
   * When `when` is provided, starts at that AudioContext timestamp (seconds).
   */
  play(samples, { gain, direct, pan, cutoffHz, room, when }) {
    const { ctx } = this;
    const src = ctx.createBufferSource();
    src.buffer = this.buffer(samples);
    const dry = new GainNode(ctx, { gain: Math.sqrt(direct) });
    const wet = new GainNode(ctx, { gain: Math.sqrt(1 - direct) });
    const filter = new BiquadFilterNode(ctx, { type: "lowpass", frequency: Math.min(cutoffHz, ctx.sampleRate / 2) });
    const panner = new StereoPannerNode(ctx, { pan });
    const out = new GainNode(ctx, { gain });
    src.connect(dry).connect(filter);
    const ir = this.reverbs.get(room);
    if (ir) {
      const conv = new ConvolverNode(ctx, { buffer: ir });
      src.connect(conv).connect(wet).connect(filter);
    }
    filter.connect(panner).connect(out).connect(ctx.destination);
    if (when !== undefined) src.start(when);
    else src.start();
  }
}
