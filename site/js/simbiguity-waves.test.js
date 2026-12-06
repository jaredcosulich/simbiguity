import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { Waves, WavesError, loadWaves, play } from "./simbiguity-waves.js";

/**
 * A stand-in for the WASM exports: 64 KB of memory with an error message at
 * byte 0 and four f32 audio samples at byte 1024, and every call recorded.
 */
function fakeBridge(overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const message = new TextEncoder().encode("time step too large");
  new Uint8Array(memory.buffer).set(message, 0);
  new Float32Array(memory.buffer, 1024, 4).set([0.1, -0.2, 0.3, -0.4]);
  const calls = [];
  const log = (name, value) => (...args) => {
    calls.push([name, ...args]);
    return typeof value === "function" ? value(...args) : value;
  };
  const w = {
    memory,
    waves_last_error_ptr: () => 0,
    waves_last_error_len: () => message.length,
    waves_sample_rate: () => 4,
    waves_string_new: log("waves_string_new", 1),
    waves_pipe_new: log("waves_pipe_new", 2),
    waves_tank_double_slit: log("waves_tank_double_slit", 3),
    waves_excite: log("waves_excite", 0),
    waves_record: log("waves_record", (h, n) => n),
    waves_audio_ptr: () => 1024,
    waves_free: log("waves_free", 0),
    waves_tank_advance: log("waves_tank_advance", -2),
    waves_tank_predicted_spacing: () => 0.18,
    waves_image_width: () => 0,
    waves_image_height: () => 0,
    ...overrides,
  };
  return { w, calls };
}

describe("Waves", () => {
  // A refused build (handle 0) becomes a WavesError carrying the engine's
  // own explanation, read out of WASM memory as UTF-8.
  it("turns a refused build into a WavesError with the engine's message", () => {
    const { w } = fakeBridge({ waves_tank_double_slit: () => 0 });
    const waves = new Waves(w);
    assert.throws(
      () => waves.doubleSlit({ separation: 0.2, wavelength: 0.04, courant: 1 }),
      (err) => err instanceof WavesError && err.message === "time step too large",
    );
  });

  // A pipe's open/closed choice crosses the bridge as 1 for closed, 0 for open.
  it("passes a closed pipe as 1 and an open one as 0", () => {
    const { w, calls } = fakeBridge();
    const waves = new Waves(w);
    waves.pipe({ length: 0.6, radius: 0.02, closed: true });
    waves.pipe({ length: 0.6, radius: 0.02, closed: false, damping: 2 });
    assert.deepEqual(calls.filter((c) => c[0] === "waves_pipe_new"), [
      ["waves_pipe_new", 0.6, 0.02, 1, 0],
      ["waves_pipe_new", 0.6, 0.02, 0, 2],
    ]);
  });

  // A negative status from any call is an error, not a number to display.
  it("throws on a negative status", () => {
    const { w } = fakeBridge();
    const tank = new Waves(w).doubleSlit({ separation: 0.2, wavelength: 0.04, courant: 0.6 });
    assert.equal(tank.predictedSpacing(), 0.18);
    assert.throws(() => tank.advance(10), WavesError);
  });

  // Recording one second at the fake 4 Hz rate asks for 4 samples and
  // returns a copy, so later WASM writes cannot change audio already queued.
  it("records the right number of samples and copies them out", () => {
    const { w, calls } = fakeBridge();
    const s = new Waves(w).string({ length: 0.65, waveSpeed: 143 });
    const samples = s.record(1);
    assert.deepEqual(calls.at(-1), ["waves_record", 1, 4]);
    assert.deepEqual([...samples].map((x) => Math.round(x * 10) / 10), [0.1, -0.2, 0.3, -0.4]);
    new Float32Array(w.memory.buffer, 1024, 4).fill(0);
    assert.notEqual(samples[0], 0);
  });

  // Nothing is drawn before the bridge has rendered a picture.
  it("skips blitting an image that has no size yet", () => {
    const { w } = fakeBridge();
    const canvas = { width: 7, height: 7, getContext: () => assert.fail("should not draw") };
    new Waves(w).blit(1, canvas);
    assert.equal(canvas.width, 7);
  });
});

describe("loadWaves", () => {
  // The loader fetches the .wasm file, instantiates it and wraps its exports.
  // Here fetch returns the smallest valid WebAssembly module (just the magic
  // number and version), so the Waves object it returns has no exports.
  it("fetches and instantiates the bridge", async (t) => {
    const empty = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
    const asked = [];
    t.mock.method(globalThis, "fetch", async (url) => {
      asked.push(String(url));
      return { arrayBuffer: async () => empty.buffer };
    });
    const waves = await loadWaves("pkg/simbiguity_waves_wasm.wasm");
    assert.deepEqual(asked, ["pkg/simbiguity_waves_wasm.wasm"]);
    assert.ok(waves instanceof Waves);
    assert.deepEqual(Object.keys(waves.w), []);
  });
});

describe("play", () => {
  // The samples go into a one-channel buffer at the recording's rate,
  // wired to the speakers and started.
  it("queues the samples in a mono buffer and starts it", () => {
    const log = [];
    const context = {
      destination: "speakers",
      createBuffer: (channels, length, rate) => {
        log.push(["buffer", channels, length, rate]);
        return { copyToChannel: (s, ch) => log.push(["copy", s.length, ch]) };
      },
      createBufferSource: () => ({
        connect: (d) => log.push(["connect", d]),
        start: () => log.push(["start"]),
      }),
    };
    play(context, new Float32Array(3), 44100);
    assert.deepEqual(log, [["buffer", 1, 3, 44100], ["copy", 3, 0], ["connect", "speakers"], ["start"]]);
  });
});
