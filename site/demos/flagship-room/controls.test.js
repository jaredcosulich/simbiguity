import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  bindFlagshipControls,
  bindPointerLook,
  bindWalkKeys,
  LOOK_RAD_PER_PX,
  syncButtons,
  writeReadouts,
} from "./controls.js";

function makeEl(dataset = {}) {
  const listeners = new Map();
  return {
    dataset,
    attrs: {},
    textContent: "",
    captured: [],
    setAttribute(k, v) {
      this.attrs[k] = v;
    },
    addEventListener(type, fn) {
      listeners.set(type, fn);
    },
    emit(type, ev = {}) {
      listeners.get(type)?.(ev);
    },
    setPointerCapture(id) {
      this.captured.push(id);
    },
  };
}

function fakeFlagshipDoc() {
  const presets = ["noon", "golden", "lamplight", "moonlight"].map((preset) =>
    makeEl({ preset }),
  );
  const modes = ["room", "seeds"].map((mode) => makeEl({ mode }));
  const seeds = ["101", "202", "303"].map((seed) => makeEl({ seed }));
  const els = {
    "r-preset": makeEl(),
    "r-mode": makeEl(),
    "r-props": makeEl(),
    "r-tris": makeEl(),
    "r-ev": makeEl(),
    "r-scale": makeEl(),
    "r-frame": makeEl(),
    "r-seed": makeEl(),
    "breeze-toggle": makeEl(),
    reset: makeEl(),
  };
  const doc = {
    getElementById: (id) => els[id] ?? null,
    querySelectorAll: (q) => {
      if (q === "button[data-preset]") return presets;
      if (q === "button[data-mode]") return modes;
      if (q === "button[data-seed]") return seeds;
      return [];
    },
  };
  return { doc, els, presets, modes, seeds };
}

describe("syncButtons", () => {
  // Marks only the active preset, mode and seed buttons with aria-pressed true.
  it("sets aria-pressed to match active state", () => {
    const { doc, presets, modes, seeds } = fakeFlagshipDoc();
    syncButtons(doc, { preset: "lamplight", mode: "seeds", seed: 202 });
    assert.deepEqual(
      presets.map((b) => b.attrs["aria-pressed"]),
      ["false", "false", "true", "false"],
    );
    assert.deepEqual(
      modes.map((b) => b.attrs["aria-pressed"]),
      ["false", "true"],
    );
    assert.deepEqual(
      seeds.map((b) => b.attrs["aria-pressed"]),
      ["false", "true", "false"],
    );
  });
});

describe("writeReadouts", () => {
  // Writes formatted readout text into matching panel elements.
  it("populates side panel readout elements", () => {
    const { doc, els } = fakeFlagshipDoc();
    writeReadouts(
      doc,
      {
        preset: "noon",
        mode: "room",
        propCount: 22,
        triangleCount: 36314,
        ev100: 8.0,
        renderScale: 0.85,
        seed: 101,
      },
      9.5,
    );
    assert.equal(els["r-preset"].textContent, "Noon daylight");
    assert.equal(els["r-props"].textContent, "22");
    assert.equal(els["r-ev"].textContent, "EV 8.0");
    assert.equal(els["r-frame"].textContent, "9.5 ms");
  });
});

describe("bindFlagshipControls", () => {
  // Clicking preset, mode, seed, breeze toggle and reset dispatches the right callbacks.
  it("wires preset mode seed breeze and reset buttons", () => {
    const { doc, els, presets, modes, seeds } = fakeFlagshipDoc();
    const patches = [];
    let breeze = false;
    let resets = 0;
    bindFlagshipControls(doc, {
      onRebuild: (p) => patches.push(p),
      onToggleBreeze: () => {
        breeze = !breeze;
        return breeze;
      },
      onReset: () => {
        resets += 1;
      },
    });
    presets[1].emit("click");
    modes[1].emit("click");
    seeds[2].emit("click");
    els["breeze-toggle"].emit("click");
    els.reset.emit("click");
    assert.deepEqual(patches, [
      { preset: "golden", mode: "room" },
      { mode: "seeds" },
      { seed: 303 },
    ]);
    assert.equal(els["breeze-toggle"].attrs["aria-pressed"], "true");
    assert.equal(resets, 1);
  });
});

describe("bindPointerLook", () => {
  // Dragging sends scaled yaw and pitch deltas; moves before pointerdown or after pointerup are ignored.
  it("translates pointer drag into yaw and pitch look deltas", () => {
    const canvas = makeEl();
    const calls = [];
    bindPointerLook(canvas, (dyaw, dpitch) => calls.push([dyaw, dpitch]));
    canvas.emit("pointermove", { clientX: 50, clientY: 50 });
    assert.equal(calls.length, 0);
    canvas.emit("pointerdown", { clientX: 100, clientY: 200, pointerId: 7 });
    canvas.emit("pointermove", { clientX: 120, clientY: 190 });
    canvas.emit("pointerup");
    canvas.emit("pointermove", { clientX: 140, clientY: 180 });
    assert.deepEqual(canvas.captured, [7]);
    assert.deepEqual(calls, [[-20 * LOOK_RAD_PER_PX, 10 * LOOK_RAD_PER_PX]]);
  });
});

describe("bindWalkKeys", () => {
  // Adds valid walk keys, triggers onStartWalk only on the first key, and ignores unrelated keys.
  it("tracks active walk keys and starts walk loop once", () => {
    const win = makeEl();
    const keys = new Set();
    let starts = 0;
    bindWalkKeys(win, keys, () => {
      starts += 1;
    });
    win.emit("keydown", { code: "KeyQ" });
    assert.equal(keys.size, 0);
    assert.equal(starts, 0);
    win.emit("keydown", { code: "KeyW" });
    win.emit("keydown", { code: "KeyD" });
    assert.equal(starts, 1);
    assert.deepEqual([...keys], ["KeyW", "KeyD"]);
    win.emit("keyup", { code: "KeyW" });
    assert.deepEqual([...keys], ["KeyD"]);
  });
});
