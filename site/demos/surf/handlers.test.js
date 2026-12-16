import assert from "node:assert/strict";
import { describe, test } from "node:test";

import { buildPresetPatch, buildResetPatch, createSurfHandlers } from "./handlers.js";
import { PRESET_INFO, stateFromHash } from "./state.js";

describe("buildPresetPatch", () => {
  // Verifies buildPresetPatch loads preset defaults while preserving current paused state
  test("returns preset defaults while preserving paused flag and clearing overrides", () => {
    const patch = buildPresetPatch("rip", true);
    assert.equal(patch.preset, "rip");
    assert.equal(patch.height, PRESET_INFO.rip.height);
    assert.equal(patch.dye, true);
    assert.equal(patch.still, true);
    assert.equal(patch.yaw, null);
    assert.equal(patch.fixedTime, null);

    const fallback = buildPresetPatch("unknown", false);
    assert.equal(fallback.preset, "plunging");
    assert.equal(fallback.still, false);
  });
});

describe("buildResetPatch", () => {
  // Verifies buildResetPatch restores preset parameters and always resumes live playback
  test("restores active preset defaults with still set to false", () => {
    const patch = buildResetPatch("spilling");
    assert.equal(patch.height, PRESET_INFO.spilling.height);
    assert.equal(patch.slope, PRESET_INFO.spilling.slope);
    assert.equal(patch.still, false);
  });
});

describe("createSurfHandlers", () => {
  // Verifies createSurfHandlers delegates preset, param, dye, pause, and reset transitions cleanly
  test("handles preset, param, dye, pause toggle, and reset interactions", () => {
    let state = stateFromHash("#preset=plunging&still=1");
    let paused = true;
    const calls = [];
    const sim = {
      setParams: (...args) => calls.push(["setParams", ...args]),
      dropDyeDefault: () => calls.push(["dropDyeDefault"]),
      clearDye: () => calls.push(["clearDye"]),
    };
    const fakeDoc = {
      querySelectorAll: () => [],
      getElementById: () => null,
    };

    const handlers = createSurfHandlers({
      doc: fakeDoc,
      getState: () => state,
      setState: (next) => {
        state = next;
      },
      getPaused: () => paused,
      setPaused: (next) => {
        paused = next;
      },
      getSim: () => sim,
      go: (patch) => {
        calls.push(["go", patch]);
        state = { ...state, ...patch };
        paused = state.still;
      },
      updateHash: () => calls.push(["updateHash"]),
      refreshFrame: () => calls.push(["refreshFrame"]),
      clearStepTimer: () => calls.push(["clearStepTimer"]),
      scheduleNextStep: () => calls.push(["scheduleNextStep"]),
    });

    handlers.onPreset("rip");
    assert.equal(state.preset, "rip");
    assert.equal(paused, true);

    handlers.onParam("height", 2.4);
    assert.equal(state.height, 2.4);
    assert.ok(calls.some((c) => c[0] === "setParams" && c[1] === 2.4));

    handlers.onDropDye();
    assert.equal(state.dye, true);
    handlers.onClearDye();
    assert.equal(state.dye, false);

    handlers.onTogglePause();
    assert.equal(paused, false);
    assert.ok(calls.some((c) => c[0] === "scheduleNextStep"));

    handlers.onTogglePause();
    assert.equal(paused, true);
    assert.ok(calls.some((c) => c[0] === "clearStepTimer"));

    handlers.onReset();
    assert.equal(paused, false);
  });
});
