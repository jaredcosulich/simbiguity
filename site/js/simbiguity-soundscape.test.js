import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createSoundscape,
  MAX_SOUNDSCAPE_VOICES,
  SCHEDULE_LOOKAHEAD_S,
  SOUNDSCAPE_STEP_S,
} from "./simbiguity-soundscape.js";
import {
  bindVisibilityPause,
  buildSoundscapeResources,
  createAudioBuffer,
  normalizeSoundscapeReadouts,
  scheduleSoundEvent,
} from "./simbiguity-soundscape-graph.js";
import { createFlagshipSoundController } from "../demos/flagship-room/sound.js";
import { createHouseSoundController } from "../demos/house/sound.js";
import { bindWalkSound } from "../demos/walk/sound.js";

function makeFakeContext(currentTime = 1.25, sampleRate = 44100) {
  const nodes = {
    buffers: [],
    sources: [],
    gains: [],
    filters: [],
    iirs: [],
    delays: [],
    mergers: [],
    convolvers: [],
  };
  let resumed = 0;
  let suspended = 0;
  let closed = 0;

  const makeNode = (kind, extra = {}) => {
    const node = {
      kind,
      connections: [],
      disconnected: false,
      connect(target, outIdx = 0, inIdx = 0) {
        this.connections.push({ target, outIdx, inIdx });
        return target;
      },
      disconnect() {
        this.disconnected = true;
      },
      ...extra,
    };
    return node;
  };

  const ctx = {
    currentTime,
    sampleRate,
    destination: { kind: "destination" },
    createBuffer(channels, length, sr) {
      const buf = {
        channels,
        length,
        sampleRate: sr,
        copied: null,
        copyToChannel(data, ch) {
          this.copied = { data: Float32Array.from(data), ch };
        },
      };
      nodes.buffers.push(buf);
      return buf;
    },
    createBufferSource() {
      const src = makeNode("source", {
        buffer: null,
        startedAt: null,
        onended: null,
        start(t) { this.startedAt = t; },
      });
      nodes.sources.push(src);
      return src;
    },
    createGain() {
      const g = makeNode("gain", { gain: { value: 1 } });
      nodes.gains.push(g);
      return g;
    },
    createBiquadFilter() {
      const f = makeNode("biquad", { type: "allpass", frequency: { value: 0 } });
      nodes.filters.push(f);
      return f;
    },
    createIIRFilter(ff, fb) {
      const f = makeNode("iir", { feedforward: ff, feedback: fb });
      nodes.iirs.push(f);
      return f;
    },
    createDelay(maxDelay) {
      const d = makeNode("delay", { maxDelay, delayTime: { value: 0 } });
      nodes.delays.push(d);
      return d;
    },
    createChannelMerger(count) {
      const m = makeNode("merger", { inputs: count });
      nodes.mergers.push(m);
      return m;
    },
    createConvolver() {
      const c = makeNode("convolver", { buffer: null });
      nodes.convolvers.push(c);
      return c;
    },
    resume() { resumed += 1; return Promise.resolve(); },
    suspend() { suspended += 1; return Promise.resolve(); },
    close() { closed += 1; return Promise.resolve(); },
    counts: () => ({ resumed, suspended, closed }),
    nodes,
  };
  return ctx;
}

function makeFakeAcoustics(eventsToReturn = []) {
  const calls = { load: [], step: [], portal: [] };
  let nextEvents = eventsToReturn;
  return {
    calls,
    setEvents(evs) { nextEvents = evs; },
    worldLoad(layout, seed) { calls.load.push({ layout: Float64Array.from(layout), seed }); return 0; },
    worldSetPortal(idx, open) { calls.portal.push({ idx, open }); return 0; },
    sampleRate() { return 44100; },
    worldBanks() { return [new Float32Array([0.1, 0.2]), new Float32Array([0.3, -0.3])]; },
    worldImpulseResponses() { return [new Float32Array([1, 0.5]), new Float32Array([0.8, 0.2])]; },
    worldStep(x, y, z, yawDeg, grounded, curtainSpeed) {
      calls.step.push({ x, y, z, yawDeg, grounded, curtainSpeed });
      return nextEvents;
    },
  };
}

function makeFakeDoc() {
  const listeners = new Map();
  return {
    visibilityState: "visible",
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, new Set());
      listeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      listeners.get(type)?.delete(fn);
    },
    emit(type) {
      for (const fn of listeners.get(type) ?? []) fn();
    },
    listenerCount(type) {
      return listeners.get(type)?.size ?? 0;
    },
  };
}

describe("createSoundscape", () => {
  // With Sound off at page load, creating the soundscape and calling frame makes
  // zero requests for simbiguity_audio_wasm.wasm and creates no AudioContext.
  it("sound_off_fetches_no_audio_wasm", () => {
    let fetches = 0;
    let contexts = 0;
    const sc = createSoundscape({
      loadAudio: async () => { fetches += 1; return { acoustics: makeFakeAcoustics() }; },
      layout: new Float64Array([1, 0, 0, 0, 0, 0]),
      makeContext: () => { contexts += 1; return makeFakeContext(); },
      doc: makeFakeDoc(),
    });
    assert.equal(sc.isEnabled(), false);
    assert.equal(sc.frame({ x: 0, y: 1.6, z: 0, yawDeg: 0 }, SOUNDSCAPE_STEP_S), 0);
    assert.equal(fetches, 0);
    assert.equal(contexts, 0);
    assert.equal(sc.context(), null);
  });

  // Calling enable inside a click creates and resumes the AudioContext once,
  // lazily loads audio WASM, and uploads banks and room convolvers.
  it("creates and resumes AudioContext only when enabled", async () => {
    let fetches = 0;
    let contexts = 0;
    const fakeCtx = makeFakeContext();
    const acoustics = makeFakeAcoustics();
    const sc = createSoundscape({
      loadAudio: async () => { fetches += 1; return { acoustics }; },
      getLayout: () => new Float64Array([1, 1, 0, 0, 0, 0]),
      seed: 42,
      makeContext: () => { contexts += 1; return fakeCtx; },
      doc: makeFakeDoc(),
    });

    assert.equal(contexts, 0);
    await sc.enable();
    assert.equal(sc.isEnabled(), true);
    assert.equal(fetches, 1);
    assert.equal(contexts, 1);
    assert.equal(fakeCtx.counts().resumed, 1);
    assert.equal(acoustics.calls.load.length, 1);
    assert.equal(acoustics.calls.load[0].seed, 42);
    assert.equal(fakeCtx.nodes.convolvers.length, 2);

    // Disabling suspends without fetching again; re-enabling reuses loaded WASM.
    sc.disable();
    assert.equal(sc.isEnabled(), false);
    assert.equal(fakeCtx.counts().suspended, 1);
    await sc.toggle();
    assert.equal(sc.isEnabled(), true);
    assert.equal(fetches, 1);
    assert.equal(contexts, 1);
  });

  // Each Rust event maps verbatim onto AudioBufferSourceNode, optional lowpass,
  // per-ear IIRFilterNode and DelayNode into ChannelMergerNode, plus room ConvolverNode.
  it("maps Rust events to binaural Web Audio nodes with exact scheduling", async () => {
    const fakeCtx = makeFakeContext(2.0, 44100);
    const ev = {
      kind: 1,
      bank: 1,
      offsetSamples: 441,
      gain: 0.4,
      dry: 0.8,
      wet: 0.6,
      room: 1,
      cutoffHz: 1200,
      delayL: 0.000656,
      delayR: 0.0,
      lFeedforward: [0.35, -0.21],
      lFeedback: [1, -0.83],
      rFeedforward: [1.84, -1.68],
      rFeedback: [1, -0.83],
    };
    const acoustics = makeFakeAcoustics([ev]);
    const sc = createSoundscape({
      loadAudio: async () => ({ acoustics }),
      layout: new Float64Array([1, 1, 0, 0, 0, 0]),
      makeContext: () => fakeCtx,
      doc: makeFakeDoc(),
    });
    await sc.enable();

    const played = sc.frame({ eye: { x: 1, y: 1.6, z: -2 }, yawDeg: 45, curtainSpeed: 0.3 }, SOUNDSCAPE_STEP_S);
    assert.equal(played, 1);
    assert.equal(acoustics.calls.step.length, 1);
    assert.deepEqual(acoustics.calls.step[0], {
      x: 1, y: 1.6, z: -2, yawDeg: 45, grounded: true, curtainSpeed: 0.3,
    });

    const src = fakeCtx.nodes.sources[0];
    const expectedStart = 2.0 + SCHEDULE_LOOKAHEAD_S + 441 / 44100;
    assert.ok(Math.abs(src.startedAt - expectedStart) < 1e-12);
    assert.equal(fakeCtx.nodes.filters.length, 1);
    assert.equal(fakeCtx.nodes.filters[0].type, "lowpass");
    assert.equal(fakeCtx.nodes.filters[0].frequency.value, 1200);
    assert.deepEqual(fakeCtx.nodes.iirs[0].feedforward, ev.lFeedforward);
    assert.deepEqual(fakeCtx.nodes.iirs[0].feedback, ev.lFeedback);
    assert.deepEqual(fakeCtx.nodes.iirs[1].feedforward, ev.rFeedforward);
    assert.deepEqual(fakeCtx.nodes.iirs[1].feedback, ev.rFeedback);
    assert.equal(fakeCtx.nodes.delays[0].delayTime.value, 0.000656);
    assert.equal(fakeCtx.nodes.delays[1].delayTime.value, 0.0);
    assert.equal(fakeCtx.nodes.mergers.length, 1);
    assert.equal(sc.stats().ticks, 1);
    assert.equal(sc.activeVoices(), 1);

    src.onended();
    assert.equal(sc.activeVoices(), 0);
  });

  // Active voices never exceed MAX_SOUNDSCAPE_VOICES even if more than 16 events arrive.
  it("caps live Web Audio voices at 16", async () => {
    const fakeCtx = makeFakeContext();
    const baseEv = {
      kind: 0, bank: 0, offsetSamples: 0, gain: 0.5, dry: 0.9, wet: 0.3, room: 0,
      cutoffHz: 20000, delayL: 0, delayR: 0,
      lFeedforward: [1, 0], lFeedback: [1, 0], rFeedforward: [1, 0], rFeedback: [1, 0],
    };
    const many = Array.from({ length: 24 }, () => ({ ...baseEv }));
    const acoustics = makeFakeAcoustics(many);
    const sc = createSoundscape({
      loadAudio: async () => ({ acoustics }),
      layout: new Float64Array([1, 1, 0, 0, 0, 0]),
      makeContext: () => fakeCtx,
      doc: makeFakeDoc(),
    });
    await sc.enable();

    const played = sc.frame({ x: 0, y: 1.6, z: 0, yawDeg: 0 }, SOUNDSCAPE_STEP_S);
    assert.equal(played, MAX_SOUNDSCAPE_VOICES);
    assert.equal(sc.activeVoices(), MAX_SOUNDSCAPE_VOICES);
    assert.equal(fakeCtx.nodes.sources.length, MAX_SOUNDSCAPE_VOICES);
  });

  // Visibility changes suspend the AudioContext when hidden and resume it on return;
  // setPortal and setLayout forward state, and dispose cleans up listeners and context.
  it("suspends on hidden visibility, forwards portals and layouts, and disposes cleanly", async () => {
    const fakeCtx = makeFakeContext();
    const acoustics = makeFakeAcoustics();
    const doc = makeFakeDoc();
    const sc = createSoundscape({
      loadAudio: async () => ({ acoustics }),
      layout: new Float64Array([1, 1, 0, 0, 0, 0]),
      makeContext: () => fakeCtx,
      doc,
    });

    sc.setPortal(2, 0);
    await sc.enable();
    assert.deepEqual(acoustics.calls.portal[0], { idx: 2, open: 0 });
    assert.equal(doc.listenerCount("visibilitychange"), 1);

    doc.visibilityState = "hidden";
    doc.emit("visibilitychange");
    assert.equal(fakeCtx.counts().suspended, 1);

    doc.visibilityState = "visible";
    doc.emit("visibilitychange");
    assert.equal(fakeCtx.counts().resumed, 2);

    sc.setPortal(2, 1);
    assert.deepEqual(acoustics.calls.portal[1], { idx: 2, open: 1 });

    sc.setLayout(new Float64Array([1, 2, 0, 0, 0, 0]));
    assert.equal(acoustics.calls.load.length, 2);

    sc.dispose();
    assert.equal(doc.listenerCount("visibilitychange"), 0);
    assert.equal(fakeCtx.counts().closed, 1);
    assert.equal(sc.context(), null);
  });
});

describe("simbiguity-soundscape-graph helpers", () => {
  // createAudioBuffer copies mono Float32Array samples into channel 0 at sampleRate.
  it("createAudioBuffer uploads mono samples to channel 0", () => {
    const ctx = makeFakeContext();
    const buf = createAudioBuffer(ctx, new Float32Array([0.25, -0.5]), 44100);
    assert.equal(buf.channels, 1);
    assert.equal(buf.length, 2);
    assert.equal(buf.sampleRate, 44100);
    assert.deepEqual(Array.from(buf.copied.data), [0.25, -0.5]);
  });

  // normalizeSoundscapeReadouts handles both flat x/y/z and nested eye objects with defaults.
  it("normalizeSoundscapeReadouts normalises flat and nested readouts", () => {
    assert.deepEqual(
      normalizeSoundscapeReadouts({ eye: { x: 1, y: 1.5, z: -2 }, yawDeg: 30, curtainSpeed: 0.4 }),
      { x: 1, y: 1.5, z: -2, yawDeg: 30, grounded: true, curtainSpeed: 0.4 },
    );
    assert.deepEqual(
      normalizeSoundscapeReadouts({ x: 2, z: 3, yaw: -15, grounded: false }),
      { x: 2, y: 1.6, z: 3, yawDeg: -15, grounded: false, curtainSpeed: 0 },
    );
  });

  // buildSoundscapeResources and scheduleSoundEvent upload buffers and connect a binaural voice directly.
  it("buildSoundscapeResources and scheduleSoundEvent wire buffers and voices", () => {
    const ctx = makeFakeContext(1.0, 44100);
    const acoustics = makeFakeAcoustics();
    const res = buildSoundscapeResources(
      ctx,
      acoustics,
      new Float64Array([1, 1, 0, 0, 0, 0]),
      7,
      new Map([[0, 1]]),
      [],
    );
    assert.equal(res.bankBuffers.length, 2);
    assert.equal(res.convolvers.length, 2);
    let ended = 0;
    const ok = scheduleSoundEvent(
      ctx,
      {
        kind: 0, bank: 0, offsetSamples: 0, gain: 0.5, dry: 0.9, wet: 0.4, room: 0,
        cutoffHz: 20000, delayL: 0.0002, delayR: 0,
        lFeedforward: [1, 0], lFeedback: [1, 0], rFeedforward: [1, 0], rFeedback: [1, 0],
      },
      res.bankBuffers,
      res.convolvers,
      res.sampleRate,
      () => { ended += 1; },
    );
    assert.equal(ok, true);
    assert.equal(ctx.nodes.sources.length, 1);
    ctx.nodes.sources[0].onended();
    assert.equal(ended, 1);
  });

  // bindVisibilityPause suspends on hidden visibility, resumes when enabled, and detaches cleanly.
  it("bindVisibilityPause reacts to visibilitychange and detaches", () => {
    const ctx = makeFakeContext();
    const doc = makeFakeDoc();
    let enabled = true;
    const detach = bindVisibilityPause(doc, () => ctx, () => enabled);
    assert.equal(doc.listenerCount("visibilitychange"), 1);
    doc.visibilityState = "hidden";
    doc.emit("visibilitychange");
    assert.equal(ctx.counts().suspended, 1);
    doc.visibilityState = "visible";
    doc.emit("visibilitychange");
    assert.equal(ctx.counts().resumed, 1);
    enabled = false;
    doc.emit("visibilitychange");
    assert.equal(ctx.counts().resumed, 1);
    detach();
    assert.equal(doc.listenerCount("visibilitychange"), 0);
  });
});

describe("demo sound controllers", () => {
  // Demo sound controllers construct lazily with Sound off and expose layout/door/frame hooks.
  it("constructs flagship house and walk sound controllers lazily with sound off", () => {
    const doc = makeFakeDoc();
    doc.getElementById = () => ({
      addEventListener() {},
      setAttribute() {},
    });
    const layout = new Float64Array([1, 1, 0, 0, 0, 0]);

    const flagship = createFlagshipSoundController({
      getView: () => ({ acousticLayout: () => layout }),
      getSeed: () => 42,
      isBreezeActive: () => true,
      doc,
    });
    assert.equal(flagship.sound.isEnabled(), false);
    flagship.refreshLayout();

    const house = createHouseSoundController({
      getView: () => ({ acousticLayout: () => layout, doorCount: () => 2 }),
      getState: () => ({ seed: 7, closed: [1] }),
      doc,
    });
    assert.equal(house.sound.isEnabled(), false);
    house.syncDoors();
    house.refreshLayout();

    const walk = bindWalkSound({
      walk: { acousticLayout: () => layout },
      doc,
      canvas: { focus() {} },
    });
    assert.equal(walk.sound.isEnabled(), false);
    walk.onSoundFrame({ x: 0, y: 0, z: 0, yaw: 0, grounded: true }, 1 / 60);
  });
});
