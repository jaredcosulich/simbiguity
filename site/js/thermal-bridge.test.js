import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { ThermalScene, loadThermal } from "./thermal-bridge.js";

const encoder = new TextEncoder();

/** Fake `simbiguity-thermal-wasm` exports over a small linear memory. */
function fakeExports() {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const bytes = new Uint8Array(memory.buffer);
  const put = (at, text) => {
    const b = encoder.encode(text);
    bytes.set(b, at);
    return b.length;
  };
  const calls = [];
  let errorLen = 0;
  const readoutsLen = put(256, JSON.stringify({ time: "0 s", heater: null }));
  const labelsLen = put(512, '[["0",1,2]]');
  new Float32Array(memory.buffer, 1024, 3).set([1, 2, 3]);
  new Uint32Array(memory.buffer, 2048, 3).set([0, 1, 2]);
  new Uint32Array(memory.buffer, 3072, 2).set([7, 8]);
  const w = {
    memory,
    thermal_new: (code) => (code === 9 ? 0 : 5),
    thermal_free: (h) => calls.push(["free", h]),
    thermal_advance: (h, s) => {
      calls.push(["advance", h, s]);
      if (s < 0) {
        errorLen = put(0, "invalid parameter: seconds to advance");
        return -2;
      }
      return 3;
    },
    thermal_set_heater: (h, on) => calls.push(["heater", h, on]) && 0,
    thermal_readouts: () => readoutsLen,
    thermal_text_ptr: () => 256,
    thermal_draw: () => 0,
    thermal_mesh_count: () => 1,
    thermal_mesh_vertices_ptr: () => 1024,
    thermal_mesh_vertices_len: () => 3,
    thermal_mesh_indices_ptr: () => 2048,
    thermal_mesh_indices_len: () => 3,
    thermal_commands_ptr: () => 3072,
    thermal_commands_len: () => 2,
    thermal_labels_ptr: () => 512,
    thermal_labels_len: () => labelsLen,
    thermal_last_error_ptr: () => 0,
    thermal_last_error_len: () => errorLen,
  };
  return { w, calls, put, setErrorLen: (n) => (errorLen = n) };
}

describe("loadThermal", () => {
  // Loading streams the wasm from the given URL and hands back its exports.
  it("fetches and instantiates the thermal bridge", async () => {
    const { w } = fakeExports();
    const realFetch = globalThis.fetch;
    const realStreaming = WebAssembly.instantiateStreaming;
    const fetched = [];
    globalThis.fetch = (url) => {
      fetched.push(String(url));
      return Promise.resolve({});
    };
    WebAssembly.instantiateStreaming = async () => ({ instance: { exports: w } });
    try {
      assert.equal(await loadThermal("pkg/simbiguity_thermal_wasm.wasm"), w);
      assert.deepEqual(fetched, ["pkg/simbiguity_thermal_wasm.wasm"]);
    } finally {
      globalThis.fetch = realFetch;
      WebAssembly.instantiateStreaming = realStreaming;
    }
  });
});

describe("ThermalScene", () => {
  // A scene keeps the handle the bridge hands out and passes it to every call;
  // the heater switch goes over as 1 or 0.
  it("drives the bridge through its handle", () => {
    const { w, calls } = fakeExports();
    const scene = new ThermalScene(w, 1);
    assert.equal(scene.advance(60), 3);
    scene.setHeater(false);
    scene.free();
    assert.deepEqual(calls, [
      ["advance", 5, 60],
      ["heater", 5, 0],
      ["free", 5],
    ]);
  });

  // A handle of 0 or a negative status becomes an Error carrying the bridge's
  // own words, read out of linear memory.
  it("throws the bridge's message on failure", () => {
    const { w, put, setErrorLen } = fakeExports();
    setErrorLen(put(0, "scene kind must be 0, 1 or 2"));
    assert.throws(() => new ThermalScene(w, 9), /scene kind must be 0, 1 or 2/);
    const scene = new ThermalScene(w, 0);
    assert.throws(() => scene.advance(-1), /seconds to advance/);
  });

  // Readouts are parsed JSON, and the chart's meshes, commands and labels are
  // copies, so a later call that moves WASM memory cannot change them.
  it("copies readouts and the chart out of linear memory", () => {
    const { w } = fakeExports();
    const scene = new ThermalScene(w, 0);
    assert.deepEqual(scene.readouts(), { time: "0 s", heater: null });
    const { meshes, commands, labels } = scene.chart(800, 400);
    assert.deepEqual([...meshes[0].vertices], [1, 2, 3]);
    assert.deepEqual([...meshes[0].indices], [0, 1, 2]);
    assert.deepEqual([...commands], [7, 8]);
    assert.deepEqual(labels, [["0", 1, 2]]);
    new Uint32Array(w.memory.buffer, 3072, 2).set([0, 0]);
    assert.deepEqual([...commands], [7, 8]);
  });
});
