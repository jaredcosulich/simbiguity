import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { CHARTS, ChemistryScene, FLAME_CHARTS, FlameScene, loadChemistry } from "./chemistry-bridge.js";

const encoder = new TextEncoder();

/** Fake `simbiguity-chemistry-wasm` exports over a small linear memory. */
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
  const readoutsLen = put(256, JSON.stringify({ time: "0 s", lamp: "on" }));
  const labelsLen = put(512, '[["0",1,2]]');
  new Float32Array(memory.buffer, 1024, 3).set([1, 2, 3]);
  new Uint32Array(memory.buffer, 2048, 3).set([0, 1, 2]);
  new Uint32Array(memory.buffer, 3072, 2).set([7, 8]);
  const w = {
    memory,
    chemistry_new: (code) => (code === 9 ? 0 : 4),
    chemistry_free: (h) => calls.push(["free", h]),
    chemistry_advance: (h, s) => {
      calls.push(["advance", h, s]);
      if (s < 0) {
        errorLen = put(0, "invalid parameter: seconds to advance");
        return -2;
      }
      return 60;
    },
    chemistry_set_lamp: (h, on) => calls.push(["lamp", h, on]) && 0,
    chemistry_readouts: () => readoutsLen,
    chemistry_text_ptr: () => 256,
    chemistry_draw: (h, which, width, height) => {
      calls.push(["draw", h, which, width, height]);
      return 0;
    },
    chemistry_mesh_count: () => 1,
    chemistry_mesh_vertices_ptr: () => 1024,
    chemistry_mesh_vertices_len: () => 3,
    chemistry_mesh_indices_ptr: () => 2048,
    chemistry_mesh_indices_len: () => 3,
    chemistry_commands_ptr: () => 3072,
    chemistry_commands_len: () => 2,
    chemistry_labels_ptr: () => 512,
    chemistry_labels_len: () => labelsLen,
    chemistry_last_error_ptr: () => 0,
    chemistry_last_error_len: () => errorLen,
  };
  return { w, calls, put, setErrorLen: (n) => (errorLen = n) };
}

describe("loadChemistry", () => {
  // Loading streams the wasm from the given URL and hands back its exports.
  it("fetches and instantiates the chemistry bridge", async () => {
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
      assert.equal(await loadChemistry("pkg/simbiguity_chemistry_wasm.wasm"), w);
      assert.deepEqual(fetched, ["pkg/simbiguity_chemistry_wasm.wasm"]);
    } finally {
      globalThis.fetch = realFetch;
      WebAssembly.instantiateStreaming = realStreaming;
    }
  });
});

describe("ChemistryScene", () => {
  // The chart numbers match the bridge's: 0 progress, 1 condition.
  it("numbers the charts as the bridge does", () => {
    assert.deepEqual(CHARTS, { progress: 0, condition: 1 });
  });

  // A scene keeps the handle the bridge hands out and passes it to every
  // call; the lamp switch goes over as 1 or 0.
  it("drives the chemistry bridge through its handle", () => {
    const { w, calls } = fakeExports();
    const scene = new ChemistryScene(w, 0);
    assert.equal(scene.advance(60), 60);
    scene.setLamp(false);
    scene.setLamp(true);
    scene.free();
    assert.deepEqual(calls, [
      ["advance", 4, 60],
      ["lamp", 4, 0],
      ["lamp", 4, 1],
      ["free", 4],
    ]);
  });

  // A handle of 0 or a negative status becomes an Error carrying the
  // bridge's own words, read out of linear memory.
  it("throws the chemistry bridge's message on failure", () => {
    const { w, put, setErrorLen } = fakeExports();
    setErrorLen(put(0, "scene kind must be 0, 1 or 2"));
    assert.throws(() => new ChemistryScene(w, 9), /scene kind must be 0, 1 or 2/);
    const scene = new ChemistryScene(w, 0);
    assert.throws(() => scene.advance(-1), /seconds to advance/);
  });

  // Readouts are parsed JSON, and the chart's meshes, commands and labels
  // are copies, so a later call that moves WASM memory cannot change them.
  // The chart asked for is passed through with the canvas size.
  it("copies chemistry readouts and the chosen chart out of linear memory", () => {
    const { w, calls } = fakeExports();
    const scene = new ChemistryScene(w, 0);
    assert.deepEqual(scene.readouts(), { time: "0 s", lamp: "on" });
    const { meshes, commands, labels } = scene.chart(CHARTS.condition, 800, 400);
    assert.deepEqual(calls.at(-1), ["draw", 4, 1, 800, 400]);
    assert.deepEqual([...meshes[0].vertices], [1, 2, 3]);
    assert.deepEqual([...meshes[0].indices], [0, 1, 2]);
    assert.deepEqual([...commands], [7, 8]);
    assert.deepEqual(labels, [["0", 1, 2]]);
    new Uint32Array(w.memory.buffer, 3072, 2).set([0, 0]);
    assert.deepEqual([...commands], [7, 8]);
  });
});

/** The fake bridge plus the flame exports, recording each call. */
function fakeFlameExports() {
  const fake = fakeExports();
  Object.assign(fake.w, {
    chemistry_flame_new: (code) => (code === 3 ? 0 : 5),
    chemistry_set_door: (h, open) => fake.calls.push(["door", h, open]) && 0,
    chemistry_set_wick: (h, setting) => {
      fake.calls.push(["wick", h, setting]);
      if (setting < 0.1) {
        fake.setErrorLen(fake.put(0, "invalid parameter: wick setting"));
        return -2;
      }
      return 0;
    },
  });
  return fake;
}

describe("FlameScene", () => {
  // The flame charts match the bridge's: 0 light, 1 second number, 2 picture.
  it("numbers the flame charts as the bridge does", () => {
    assert.deepEqual(FLAME_CHARTS, { light: 0, second: 1, picture: 2 });
  });

  // A flame scene is built with chemistry_flame_new, then driven through
  // its handle like any scene; the door goes over as 1 or 0 and the wick
  // as the setting.
  it("builds with chemistry_flame_new and drives the door and wick", () => {
    const { w, calls } = fakeFlameExports();
    const scene = new FlameScene(w, 1);
    assert.equal(scene.handle, 5);
    scene.setDoor(true);
    scene.setDoor(false);
    scene.setWick(0.6);
    scene.chart(FLAME_CHARTS.picture, 400, 300);
    assert.deepEqual(calls, [
      ["door", 5, 1],
      ["door", 5, 0],
      ["wick", 5, 0.6],
      ["draw", 5, 2, 400, 300],
    ]);
  });

  // An unknown flame scene and a refused wick both throw the bridge's
  // own words.
  it("throws the bridge's message for a bad scene or wick", () => {
    const { w, put, setErrorLen } = fakeFlameExports();
    setErrorLen(put(0, "flame scene must be 0, 1 or 2"));
    assert.throws(() => new FlameScene(w, 3), /flame scene must be 0, 1 or 2/);
    const scene = new FlameScene(w, 2);
    assert.throws(() => scene.setWick(0), /wick setting/);
  });
});
