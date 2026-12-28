import { describe, it, before, after } from "node:test";
import assert from "node:assert/strict";

import { FULL_SCALE_DB, gainFor, Mixer } from "./simbiguity-audio-mixer.js";

describe("gainFor", () => {
  // A sound at the full-scale level plays at gain 1.
  it("plays full scale at gain 1", () => {
    assert.equal(gainFor(FULL_SCALE_DB), 1);
  });

  // Every 20 dB quieter is ten times less amplitude: 20·log10(0.1) = −20.
  it("drops ten times per 20 dB", () => {
    assert.ok(Math.abs(gainFor(FULL_SCALE_DB - 20) - 0.1) < 1e-12);
    assert.ok(Math.abs(gainFor(FULL_SCALE_DB - 40) - 0.01) < 1e-12);
  });

  // Very loud levels are capped at gain 2 so nothing blasts the speakers.
  it("caps loud levels at gain 2", () => {
    assert.equal(gainFor(FULL_SCALE_DB + 40), 2);
  });
});

/** Minimal WebAudio stand-ins that record which nodes were made and joined. */
function fakeAudio() {
  const made = [];
  const node = (kind, opts = {}) => {
    const n = { kind, opts, to: [], connect(next) { this.to.push(next); return next; } };
    made.push(n);
    return n;
  };
  const ctx = {
    sampleRate: 48000,
    destination: { kind: "destination" },
    createBuffer: (channels, length, rate) => ({ channels, length, rate, data: null, copyToChannel(s) { this.data = s; } }),
    createBufferSource: () => Object.assign(node("source"), { started: false, startArgs: null, start(...args) { this.started = true; this.startArgs = args; } }),
  };
  const globals = {
    GainNode: function (c, o) { return node("gain", o); },
    BiquadFilterNode: function (c, o) { return node("lowpass", o); },
    StereoPannerNode: function (c, o) { return node("pan", o); },
    ConvolverNode: function (c, o) { return node("convolver", o); },
  };
  return { ctx, made, globals };
}

describe("Mixer", () => {
  const fake = fakeAudio();
  before(() => Object.assign(globalThis, fake.globals));
  after(() => { for (const k of Object.keys(fake.globals)) delete globalThis[k]; });

  // Buffers are made at the bridge's sample rate, not the device's, so a
  // 44.1 kHz impulse response is not played back at the wrong speed.
  it("makes buffers at the bridge's sample rate", () => {
    const m = new Mixer(fake.ctx, 44100);
    const b = m.buffer(new Float32Array(10));
    assert.equal(b.rate, 44100);
    assert.equal(b.length, 10);
  });

  // With a reverb set for the room, the sound splits: √direct goes dry,
  // √(1 − direct) through the convolver, so the two energies add to 1. The
  // low-pass frequency is capped at half the device's sample rate.
  it("splits dry and reverb by how direct the sound is", () => {
    fake.made.length = 0;
    const m = new Mixer(fake.ctx, 44100);
    m.setReverb(1, new Float32Array(4));
    m.play(new Float32Array(4), { gain: 0.5, direct: 0.25, pan: -1, cutoffHz: 30000, room: 1 });
    const gains = fake.made.filter((n) => n.kind === "gain").map((n) => n.opts.gain);
    assert.deepEqual(gains, [0.5, Math.sqrt(0.75), 0.5]);
    assert.equal(fake.made.filter((n) => n.kind === "convolver").length, 1);
    assert.equal(fake.made.find((n) => n.kind === "lowpass").opts.frequency, 24000);
    assert.equal(fake.made.find((n) => n.kind === "pan").opts.pan, -1);
    assert.ok(fake.made.find((n) => n.kind === "source").started);
  });

  // Without an impulse response for the room yet, only the dry path plays.
  it("plays dry when the room has no reverb yet", () => {
    fake.made.length = 0;
    new Mixer(fake.ctx, 44100).play(new Float32Array(4), { gain: 1, direct: 1, pan: 0, cutoffHz: 20000, room: 0 });
    assert.equal(fake.made.filter((n) => n.kind === "convolver").length, 0);
    assert.deepEqual(fake.made.find((n) => n.kind === "source").startArgs, []);
  });

  // When a timestamp is supplied, the buffer source starts at that exact AudioContext time.
  it("schedules playback at an explicit timestamp when provided", () => {
    fake.made.length = 0;
    new Mixer(fake.ctx, 44100).play(new Float32Array(4), { gain: 1, direct: 1, pan: 0, cutoffHz: 20000, room: 0, when: 1.75 });
    assert.deepEqual(fake.made.find((n) => n.kind === "source").startArgs, [1.75]);
  });
});
