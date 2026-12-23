import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createFrameScheduler } from "../../js/frame-scheduler.js";
import {
  applyLightMixing,
  clearBakeCache,
  createFlagshipHandlers,
  effectiveDpr,
  fetchBakeBytes,
  stateChangedForRebuild,
  syncBakedState,
} from "./baked.js";

function makeFakeView() {
  const calls = [];
  return {
    calls,
    loadBake: (bytes) => calls.push(["loadBake", bytes.length]),
    setBakeEnabled: (en) => calls.push(["setBakeEnabled", en]),
    setLightScales: (...s) => calls.push(["setLightScales", ...s]),
    setEv100: (ev) => calls.push(["setEv100", ev]),
    setCarriedBox: (t) => calls.push(["setCarriedBox", t]),
    setAirEnabled: (en) => calls.push(["setAirEnabled", en]),
    reset: () => calls.push(["reset"]),
  };
}

describe("fetchBakeBytes", () => {
  // Fetches the noon and lamplight sbbake assets and caches bytes per preset.
  it("fetches and caches sbbake payloads per preset", async () => {
    clearBakeCache();
    const urls = [];
    const fakeFetch = async (url) => {
      urls.push(String(url));
      return { ok: true, arrayBuffer: async () => new Uint8Array([83, 66, 66, 75]).buffer };
    };
    const base = "http://localhost:8080/demos/flagship-room/demo.js";
    const first = await fetchBakeBytes("lamplight", base, fakeFetch);
    const second = await fetchBakeBytes("lamplight", base, fakeFetch);
    const noon = await fetchBakeBytes("noon", base, fakeFetch);
    assert.deepEqual([...first], [83, 66, 66, 75]);
    assert.equal(second, first);
    assert.equal(noon.length, 4);
    assert.deepEqual(urls, [
      "http://localhost:8080/demos/flagship-room/ref/flagship-room-lamplight.sbbake",
      "http://localhost:8080/demos/flagship-room/ref/flagship-room-noon.sbbake",
    ]);
  });

  // Returns null cleanly without caching when the bake file returns an HTTP error.
  it("returns null on HTTP error responses", async () => {
    clearBakeCache();
    let count = 0;
    const fakeFetch = async () => {
      count += 1;
      return { ok: false };
    };
    const base = "http://localhost:8080/demos/flagship-room/demo.js";
    assert.equal(await fetchBakeBytes("noon", base, fakeFetch), null);
    assert.equal(await fetchBakeBytes("noon", base, fakeFetch), null);
    assert.equal(count, 2);
  });
});

describe("applyLightMixing", () => {
  // Isolates the table lamp channel and sets night exposure when lampOnly is active.
  it("isolates table lamp channel when lampOnly is enabled", () => {
    const view = makeFakeView();
    applyLightMixing(view, { mode: "room", preset: "lamplight", lampOnly: true, lamp: 0.3, carry: 0.7 });
    assert.deepEqual(view.calls, [
      ["setLightScales", 0, 0.3, 0, 0, 0],
      ["setEv100", 2.4],
      ["setCarriedBox", 0.7],
      ["setAirEnabled", true],
    ]);
  });

  // Keeps all channels active while dimming the table lamp under normal lamplight preset.
  it("scales only the lamp channel in full lamplight mode", () => {
    const view = makeFakeView();
    applyLightMixing(view, { mode: "room", preset: "lamplight", lampOnly: false, lamp: 0.5, carry: 0 });
    assert.deepEqual(view.calls, [
      ["setLightScales", 1, 0.5, 1, 1, 1],
      ["setEv100", 3.8],
      ["setCarriedBox", 0],
      ["setAirEnabled", true],
    ]);
  });

  // Resets unit light scales for noon daylight and skips non-room showcase modes.
  it("uses unit scales for noon and no-ops outside room mode", () => {
    const roomView = makeFakeView();
    applyLightMixing(roomView, { mode: "room", preset: "noon", lamp: 0.2, carry: 0.4, air: false });
    assert.deepEqual(roomView.calls, [
      ["setLightScales", 1, 1, 1, 1, 1],
      ["setCarriedBox", 0.4],
      ["setAirEnabled", false],
    ]);
    const seedsView = makeFakeView();
    applyLightMixing(seedsView, { mode: "seeds", preset: "lamplight", lampOnly: true, lamp: 0.2 });
    assert.deepEqual(seedsView.calls, []);
  });
});

describe("syncBakedState", () => {
  // Loads and enables baked lightmaps in room mode for supported presets and disables otherwise.
  it("loads bake when enabled and disables when off or unsupported", async () => {
    clearBakeCache();
    const view = makeFakeView();
    const fakeFetch = async () => ({ ok: true, arrayBuffer: async () => new Uint8Array([1, 2, 3]).buffer });
    let yielded = 0;
    await syncBakedState(
      view,
      { mode: "room", preset: "noon", baked: true, lamp: 1, carry: 0 },
      {
        baseUrl: "http://localhost:8080/demos/flagship-room/demo.js",
        fetchImpl: fakeFetch,
        yieldTask: async () => {
          yielded += 1;
        },
      },
    );
    assert.equal(yielded, 1);
    assert.deepEqual(view.calls.slice(0, 2), [
      ["loadBake", 3],
      ["setBakeEnabled", true],
    ]);

    const liveView = makeFakeView();
    await syncBakedState(liveView, { mode: "room", preset: "golden", baked: true, lamp: 1, carry: 0 });
    assert.deepEqual(liveView.calls[0], ["setBakeEnabled", false]);
  });
});

describe("stateChangedForRebuild", () => {
  // Detects changes across preset, mode, seed, baked toggle, lampOnly, dimmer and carry state.
  it("detects every field that requires a room or mixing rebuild", () => {
    const base = { preset: "noon", mode: "room", seed: 101, baked: false, lampOnly: false, lamp: 1, carry: 0 };
    assert.equal(stateChangedForRebuild(base, { ...base }), false);
    assert.equal(stateChangedForRebuild(base, { ...base, baked: true }), true);
    assert.equal(stateChangedForRebuild(base, { ...base, lampOnly: true }), true);
    assert.equal(stateChangedForRebuild(base, { ...base, lamp: 0.4 }), true);
    assert.equal(stateChangedForRebuild(base, { ...base, carry: 0.8 }), true);
  });
});

describe("createFlagshipHandlers", () => {
  // Wires baked toggle, lamp-only toggle, dimmer, carry slider, breeze and reset into state and view updates.
  it("handles baked switch, dimmer, carry box and reset callbacks", async () => {
    let state = { preset: "golden", mode: "room", seed: 101, baked: false, lampOnly: false, lamp: 1, carry: 0 };
    const view = makeFakeView();
    const rebuilds = [];
    const hashes = [];
    let syncs = 0;
    let uploads = 0;
    let draws = 0;
    let drawSyncs = 0;
    const handlers = createFlagshipHandlers({
      getState: () => state,
      setState: (next) => {
        state = next;
      },
      getView: () => view,
      rebuild: async (patch) => {
        rebuilds.push(patch);
        state = { ...state, ...patch };
      },
      syncBaked: async () => {
        syncs += 1;
      },
      uploadAssets: () => {
        uploads += 1;
      },
      syncUi: () => {},
      draw: async () => {
        draws += 1;
      },
      drawSync: () => {
        drawSyncs += 1;
      },
      loop: { toggleBreeze: () => true },
      replaceHash: (h) => hashes.push(h),
    });

    await handlers.onSetBaked(true);
    assert.deepEqual(rebuilds[0], { preset: "lamplight", mode: "room", baked: true });

    await handlers.onSetBaked(false);
    assert.equal(state.baked, false);
    assert.equal(syncs, 1);
    assert.equal(uploads, 1);
    assert.equal(draws, 1);

    await handlers.onToggleLampOnly();
    assert.equal(state.lampOnly, true);
    assert.equal(state.baked, true);

    handlers.onLampDimmer(0.35);
    assert.equal(state.lamp, 0.35);
    assert.equal(drawSyncs, 1);
    assert.ok(hashes[hashes.length - 1].includes("lamp=0.35"));

    handlers.onCarryBox(0.8);
    assert.equal(state.carry, 0.8);
    assert.equal(drawSyncs, 2);
    assert.ok(hashes[hashes.length - 1].includes("carry=0.80"));

    assert.equal(handlers.onToggleBreeze(), true);
    assert.equal(handlers.onToggleAir(), false);
    assert.equal(state.air, false);
    assert.equal(handlers.onToggleAir(), true);
    assert.equal(state.air, true);
    assert.equal(
      stateChangedForRebuild({ preset: "noon", mode: "room", air: true }, { preset: "noon", mode: "room", air: false }),
      true,
    );
    handlers.onReset();
    await Promise.resolve();
    assert.equal(state.carry, 0);
    assert.equal(state.lamp, 1);
    assert.equal(state.lampOnly, false);
    assert.ok(view.calls.some(([op]) => op === "reset"));
  });

  // Routes rapid lamp dimmer and carry box slider drags through requestRedraw with one coalesced scene refit per frame.
  it("coalesces rapid lamp dimmer and carry box drags with one scene refit per frame", () => {
    let state = { preset: "lamplight", mode: "room", seed: 101, baked: false, lampOnly: false, lamp: 1, carry: 0 };
    const view = makeFakeView();
    const pendingRaf = [];
    let order = [];
    const scheduler = createFrameScheduler({
      draw: () => { order = order.concat(["draw"]); },
      raf: (fn) => {
        pendingRaf.push(fn);
        return pendingRaf.length;
      },
      cancelRaf: () => {},
    });
    const onSceneRefit = () => { order = order.concat(["refit"]); };
    const handlers = createFlagshipHandlers({
      getState: () => state,
      setState: (next) => { state = next; },
      getView: () => view,
      rebuild: async () => {},
      syncBaked: async () => {},
      uploadAssets: () => {},
      onSceneRefit,
      syncUi: () => {},
      draw: async () => {},
      requestRedraw: scheduler.requestRedraw,
      loop: { toggleBreeze: () => false },
      replaceHash: () => {},
    });

    for (let i = 1; i <= 10; i += 1) {
      handlers.onLampDimmer(i / 10);
      handlers.onCarryBox(i / 20);
    }
    assert.equal(state.lamp, 1);
    assert.equal(state.carry, 0.5);
    assert.deepEqual(order, []);
    assert.equal(pendingRaf.length, 1);

    pendingRaf.shift()(16.6);
    assert.deepEqual(order, ["refit", "draw"]);
  });
});

describe("effectiveDpr", () => {
  // Caps backing-store DPR to 1 on software WebGL2 rasterisers while preserving HiDPI on hardware GPUs.
  it("caps dpr on software rasterisers and keeps full dpr on hardware gpus", () => {
    const swGl = {
      RENDERER: 1,
      getExtension: () => ({ UNMASKED_RENDERER_WEBGL: 2 }),
      getParameter: (k) => (k === 2 ? "ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device), SwiftShader driver)" : "WebKit"),
    };
    const hwGl = {
      RENDERER: 1,
      getExtension: () => ({ UNMASKED_RENDERER_WEBGL: 2 }),
      getParameter: (k) => (k === 2 ? "ANGLE (Apple, Apple M3 Pro, OpenGL)" : "WebKit"),
    };
    assert.equal(effectiveDpr(swGl, 2), 1);
    assert.equal(effectiveDpr(hwGl, 2), 2);
    assert.equal(effectiveDpr(null, 2), 2);
    assert.equal(effectiveDpr(hwGl, 3, 2.0), 2);
    assert.equal(effectiveDpr(hwGl, 3, 1.5), 1.5);
  });
});
