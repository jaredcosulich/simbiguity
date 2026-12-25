import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createFrameScheduler } from "../../js/frame-scheduler.js";
import {
  bindFlagshipControls,
  bindPointerLook,
  bindWalkKeys,
  initComparePanel,
  LOOK_RAD_PER_PX,
  setLoadStage,
  syncButtons,
  syncCausticsReadout,
  syncGpuErrorsReadout,
  syncIndirectReadout,
  writeReadouts,
} from "./controls.js";

function makeEl(dataset = {}) {
  const listeners = new Map();
  return {
    dataset,
    attrs: {},
    textContent: "",
    title: "",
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
  const modes = ["room", "seeds", "open", "studio"].map((mode) => makeEl({ mode }));
  const seeds = ["101", "202", "303"].map((seed) => makeEl({ seed }));
  const indirects = ["probes", "baked"].map((indirect) => makeEl({ indirect }));
  const textures = ["scanned", "legacy"].map((texturesMode) => makeEl({ textures: texturesMode }));
  const els = {
    "r-preset": makeEl(),
    "r-indirect": makeEl(),
    "r-gi-passes": makeEl(),
    "r-mode": makeEl(),
    "r-props": makeEl(),
    "r-tris": makeEl(),
    "r-ev": makeEl(),
    "r-adapt": makeEl(),
    "r-quality": makeEl(),
    "r-scale": makeEl(),
    "r-frame": makeEl(),
    "r-seed": makeEl(),
    "lamp-only-toggle": makeEl(),
    "lamp-dimmer": makeEl(),
    "lamp-dimmer-val": makeEl(),
    "carry-box": makeEl(),
    "carry-box-val": makeEl(),
    "air-toggle": makeEl(),
    "wear-age": makeEl(),
    "wear-age-val": makeEl(),
    "wear-use": makeEl(),
    "wear-use-val": makeEl(),
    "breeze-toggle": makeEl(),
    "photo-toggle": makeEl(),
    reset: makeEl(),
  };
  const doc = {
    body: { dataset: {} },
    getElementById: (id) => els[id] ?? null,
    querySelectorAll: (q) => {
      if (q === "button[data-preset]") return presets;
      if (q === "button[data-mode]") return modes;
      if (q === "button[data-seed]") return seeds;
      if (q === "button[data-indirect]") return indirects;
      if (q === "button[data-textures]") return textures;
      return [];
    },
  };
  return { doc, els, presets, modes, seeds, indirects, textures };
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
      ["false", "true", "false", "false"],
    );
    assert.deepEqual(
      seeds.map((b) => b.attrs["aria-pressed"]),
      ["false", "true", "false"],
    );
  });

  // Syncs baked indirect buttons, lamp-only pressed state, dimmer percentage, carry label and indirect readout.
  it("syncs baked indirect buttons sliders and readouts", () => {
    const { doc, els, indirects, textures } = fakeFlagshipDoc();
    syncButtons(doc, {
      preset: "lamplight",
      mode: "room",
      seed: 101,
      baked: true,
      lampOnly: true,
      lamp: 0.3,
      carry: 1,
      textures: "legacy",
    });
    assert.deepEqual(
      indirects.map((b) => b.attrs["aria-pressed"]),
      ["false", "true"],
    );
    assert.deepEqual(
      textures.map((b) => b.attrs["aria-pressed"]),
      ["false", "true"],
    );
    assert.equal(els["lamp-only-toggle"].attrs["aria-pressed"], "true");
    assert.equal(els["air-toggle"].attrs["aria-pressed"], "true");
    assert.equal(els["lamp-dimmer"].value, "30");
    assert.equal(els["lamp-dimmer-val"].textContent, "30%");
    assert.equal(els["carry-box"].value, "100");
    assert.equal(els["carry-box-val"].textContent, "Bookcase");
    assert.equal(els["wear-age"].value, "40");
    assert.equal(els["wear-age-val"].textContent, "40 yrs");
    assert.equal(els["wear-use"].value, "50");
    assert.equal(els["wear-use-val"].textContent, "Lived in (0.50)");
    assert.equal(els["r-indirect"].textContent, "Baked lightmaps");
    syncButtons(doc, { preset: "noon", mode: "room", seed: 101, air: false });
    assert.equal(els["air-toggle"].attrs["aria-pressed"], "false");
  });

  // Syncs lived-in Age/Use slider labels across New/Shut-up/Family-home presets and dispatches onLivedIn on input.
  it("syncs and dispatches lived-in age and use controls", () => {
    const { doc, els } = fakeFlagshipDoc();
    syncButtons(doc, { preset: "noon", mode: "room", seed: 101, age: 0, use: 0.1 });
    assert.equal(els["wear-age"].value, "0");
    assert.equal(els["wear-age-val"].textContent, "New");
    assert.equal(els["wear-use"].value, "10");
    assert.equal(els["wear-use-val"].textContent, "Shut up (0.10)");

    let lastAge = -1;
    let lastUse = -1;
    let dispatchCount = 0;
    bindFlagshipControls(doc, {
      onRebuild: () => {},
      onToggleBreeze: () => false,
      onReset: () => {},
      onLivedIn: (age, use) => {
        lastAge = age;
        lastUse = use;
        dispatchCount += 1;
      },
    });
    els["wear-age"].value = "100";
    els["wear-use"].value = "90";
    els["wear-age"].emit("input");
    els["wear-use"].emit("input");
    assert.equal(dispatchCount, 2);
    assert.equal(lastAge, 100);
    assert.equal(lastUse, 0.9);
    syncButtons(doc, { preset: "noon", mode: "room", seed: 101, age: lastAge, use: lastUse });
    assert.equal(els["wear-age-val"].textContent, "100 yrs");
    assert.equal(els["wear-use-val"].textContent, "Family home (0.90)");
  });

  // Displays governor probe fallback status in r-indirect when useProbeGi is active.
  it("reflects governor probe GI fallback in indirect readout", () => {
    const { doc, els } = fakeFlagshipDoc();
    const rtExec = { isRtGiFrameActive: () => true };
    syncButtons(doc, { preset: "noon", mode: "room", seed: 101, baked: false }, rtExec, {
      useProbeGi: true,
    });
    assert.equal(els["r-indirect"].textContent, "Live probes (governor)");
  });
});

describe("syncIndirectReadout", () => {
  // Formats live WebGPU ReSTIR GI milliseconds and stage tooltip breakdown while resetting title for baked or probe modes.
  it("writes live WebGPU GI timing readout and stage breakdown tooltip", () => {
    const { doc, els } = fakeFlagshipDoc();
    const rtExec = {
      backend: "webgpu",
      isRtGiFrameActive: () => true,
      lastGiGpuMs: () => 2.84,
      lastGiStageMs: () => ({
        restirMs: 1.5,
        denoiseMs: 0.9,
        upsampleMs: 0.2,
        probesMs: 0.24,
        refitMs: 0.7,
        totalMs: 2.84,
        perPassMs: {
          "gi-probe-trace": 0.24,
          "gi-restir-initial": 1.0,
          "gi-restir-temporal": 0.2,
          "gi-restir-spatial": 0.3,
          "dn-temporal": 0.3,
          "dn-atrous-0": 0.15,
          "dn-atrous-1": 0.15,
          "dn-atrous-2": 0.15,
          "dn-atrous-3": 0.15,
          "dn-upsample": 0.2,
        },
      }),
    };
    syncIndirectReadout(doc, { baked: false }, rtExec);
    assert.equal(els["r-indirect"].textContent, "WebGPU ReSTIR GI (2.8 ms)");
    assert.equal(
      els["r-indirect"].title,
      "trace 1.5 ms · denoise 0.9 ms · upsample 0.2 ms · probes 0.2 ms · refit 0.7 ms",
    );
    assert.equal(
      els["r-gi-passes"].textContent,
      "probes 0.2 · init 1.0 · temp 0.2 · spat 0.3 · dnT 0.3 · atr×4 0.6 · up 0.2 ms",
    );
    assert.equal(doc.body.dataset.giGpuMs, "2.84");
    assert.equal(JSON.parse(doc.body.dataset.giPerPassMs)["gi-restir-initial"], 1.0);

    syncIndirectReadout(doc, { baked: true }, rtExec);
    assert.equal(els["r-indirect"].textContent, "Baked lightmaps");
    assert.equal(els["r-indirect"].title, "");
    assert.equal(els["r-gi-passes"].textContent, "–");

    syncIndirectReadout(doc, { baked: false }, { backend: "webgl2" });
    assert.equal(els["r-indirect"].textContent, "Live probes");
    assert.equal(els["r-indirect"].title, "");
    assert.equal(els["r-gi-passes"].textContent, "–");
  });
});

describe("syncCausticsReadout", () => {
  // Formats off, WebGPU with and without GPU timing, and WebGL2 CPU caustic HUD states.
  it("writes WebGPU WebGL2 and off caustic HUD lines plus dataset telemetry", () => {
    const el = { textContent: "" };
    const doc = {
      body: { dataset: {} },
      getElementById: (id) => (id === "r-caustics" ? el : null),
    };
    syncCausticsReadout(doc, { backend: "webgpu", causticStats: () => ({ active: false, rebuildCount: 0 }) }, null, { mode: "room", preset: "lamplight" });
    assert.equal(el.textContent, "Caustics: off");

    syncCausticsReadout(
      doc,
      { backend: "webgpu", causticStats: () => ({ active: true, resolution: 512, rebuildCount: 1, lastRebuildGpuMs: 2.14 }) },
      null,
      { mode: "room", preset: "noon" },
    );
    assert.equal(el.textContent, "Caustics: live · WebGPU 512² · rebuilt 2.1 ms");
    assert.equal(doc.body.dataset.causticRebuilds, "1");
    assert.equal(doc.body.dataset.causticRebuildMs, "2.14");

    syncCausticsReadout(
      doc,
      { backend: "webgpu", causticStats: () => ({ active: true, resolution: 512, rebuildCount: 1, lastRebuildGpuMs: null }) },
      null,
      { mode: "room", preset: "noon" },
    );
    assert.equal(el.textContent, "Caustics: live · WebGPU 512²");

    syncCausticsReadout(
      doc,
      { backend: "webgl2", causticStats: () => ({ active: true, resolution: 256, rebuildCount: 1, lastRebuildGpuMs: null }) },
      null,
      { mode: "room", preset: "golden" },
    );
    assert.equal(el.textContent, "Caustics: CPU (WebGL2) · 256²");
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
        adaptationLuminance: 6.4,
        qualityRung: "shadows",
        useProbeGi: false,
        renderScale: 0.85,
        seed: 101,
      },
      9.5,
    );
    assert.equal(els["r-preset"].textContent, "Noon daylight");
    assert.equal(els["r-props"].textContent, "22");
    assert.equal(els["r-ev"].textContent, "EV 8.0");
    assert.equal(els["r-adapt"].textContent, "6.40 cd/m²");
    assert.equal(els["r-quality"].textContent, "Shadows 1024px");
    assert.equal(els["r-frame"].textContent, "9.5 ms");
    assert.equal(doc.body.dataset.qualityRung, "shadows");
    assert.equal(doc.body.dataset.useProbeGi, "false");
    assert.equal(doc.body.dataset.frameMs, "9.50");
  });
});

describe("bindFlagshipControls", () => {
  // Clicking preset, mode, seed, breeze toggle and reset dispatches the right callbacks.
  it("wires preset mode seed breeze and reset buttons", () => {
    const { doc, els, presets, modes, seeds } = fakeFlagshipDoc();
    const patches = [];
    let breeze = false;
    let air = true;
    let photoClicks = 0;
    let resets = 0;
    bindFlagshipControls(doc, {
      onRebuild: (p) => patches.push(p),
      onToggleBreeze: () => {
        breeze = !breeze;
        return breeze;
      },
      onToggleAir: () => {
        air = !air;
        return air;
      },
      onTogglePhoto: () => {
        photoClicks += 1;
      },
      onReset: () => {
        resets += 1;
      },
    });
    presets[1].emit("click");
    modes[1].emit("click");
    modes[2].emit("click");
    modes[3].emit("click");
    seeds[2].emit("click");
    els["breeze-toggle"].emit("click");
    els["air-toggle"].emit("click");
    els["photo-toggle"].emit("click");
    els.reset.emit("click");
    assert.deepEqual(patches, [
      { preset: "golden", mode: "room" },
      { mode: "seeds" },
      { mode: "open" },
      { mode: "studio" },
      { seed: 303 },
    ]);
    assert.equal(els["breeze-toggle"].attrs["aria-pressed"], "true");
    assert.equal(els["air-toggle"].attrs["aria-pressed"], "false");
    assert.equal(photoClicks, 1);
    assert.equal(resets, 1);
  });

  // Wires indirect baked toggle, lamp-only button, lamp dimmer slider and carry-box slider callbacks.
  it("wires baked indirect lampOnly dimmer and carry box controls", () => {
    const { doc, els, indirects, textures } = fakeFlagshipDoc();
    let bakedCalls = [];
    let textureCalls = [];
    let lampOnlyClicks = 0;
    let dimmers = [];
    let carries = [];
    bindFlagshipControls(doc, {
      onRebuild: () => {},
      onToggleBreeze: () => false,
      onReset: () => {},
      onSetBaked: (v) => {
        bakedCalls = bakedCalls.concat([v]);
      },
      onSetTextures: (m) => {
        textureCalls = textureCalls.concat([m]);
      },
      onToggleLampOnly: () => {
        lampOnlyClicks += 1;
      },
      onLampDimmer: (v) => {
        dimmers = dimmers.concat([v]);
      },
      onCarryBox: (v) => {
        carries = carries.concat([v]);
      },
    });
    indirects[1].emit("click");
    indirects[0].emit("click");
    textures[1].emit("click");
    textures[0].emit("click");
    els["lamp-only-toggle"].emit("click");
    els["lamp-dimmer"].value = "40";
    els["lamp-dimmer"].emit("input");
    els["carry-box"].value = "65";
    els["carry-box"].emit("input");
    assert.deepEqual(bakedCalls, [true, false]);
    assert.deepEqual(textureCalls, ["legacy", "scanned"]);
    assert.equal(lampOnlyClicks, 1);
    assert.deepEqual(dimmers, [0.4]);
    assert.deepEqual(carries, [0.65]);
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

    // Invokes optional onPointerDown callback immediately on pointerdown before any drag movement.
    const canvas2 = makeEl();
    let downCalls = 0;
    bindPointerLook(canvas2, () => {}, () => { downCalls += 1; });
    canvas2.emit("pointerdown", { clientX: 10, clientY: 10, pointerId: 2 });
    assert.equal(downCalls, 1);
  });

  // Accumulates every pointer drag delta across coalesced move events into a single animation frame redraw.
  it("pointer_look_accumulates_deltas_across_coalesced_events", () => {
    const canvas = makeEl();
    const pendingRaf = [];
    let yaw = 0;
    let pitch = 0;
    let draws = 0;
    const scheduler = createFrameScheduler({
      draw: () => {
        draws += 1;
      },
      raf: (fn) => {
        pendingRaf.push(fn);
        return pendingRaf.length;
      },
      cancelRaf: () => {},
    });

    bindPointerLook(canvas, (dyaw, dpitch) => {
      yaw += dyaw;
      pitch += dpitch;
      scheduler.requestRedraw();
    });

    const deltas = [
      [5, -2], [13, 4], [-7, 9], [21, -11], [3, 6],
      [-14, -3], [8, 2], [17, -5], [-9, 1], [12, 8],
    ];
    let x = 100;
    let y = 100;
    canvas.emit("pointerdown", { clientX: x, clientY: y, pointerId: 3 });
    let expectedYaw = 0;
    let expectedPitch = 0;
    for (const [dx, dy] of deltas) {
      x += dx;
      y += dy;
      expectedYaw += -dx * LOOK_RAD_PER_PX;
      expectedPitch += -dy * LOOK_RAD_PER_PX;
      canvas.emit("pointermove", { clientX: x, clientY: y });
    }
    canvas.emit("pointerup");

    assert.equal(draws, 0);
    assert.equal(pendingRaf.length, 1);
    pendingRaf.shift()(16.6);
    assert.equal(draws, 1);
    assert.ok(Math.abs(yaw - expectedYaw) <= 1e-12, `yaw error ${Math.abs(yaw - expectedYaw)}`);
    assert.ok(Math.abs(pitch - expectedPitch) <= 1e-12, `pitch error ${Math.abs(pitch - expectedPitch)}`);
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

    // Forwards valid walk keydown events to onInput while ignoring unrelated keys.
    let seen = [];
    const win2 = makeEl();
    bindWalkKeys(win2, new Set(), () => {}, (e) => {
      seen = seen.concat([e.code]);
    });
    win2.emit("keydown", { code: "KeyQ" });
    win2.emit("keydown", { code: "KeyW" });
    assert.deepEqual(seen, ["KeyW"]);
  });
});

describe("initComparePanel", () => {
  // Resolves data-ref image URLs relative to module base and toggles show-compare class and aria-pressed.
  it("hydrates reference images and toggles compare panel state", () => {
    const imgLive = makeEl({ ref: "ref/flagship-room-live.png" });
    const imgFlip = makeEl({ ref: "ref/flagship-room-flip.png" });
    const compareBtn = makeEl();
    const classes = new Set();
    const doc = {
      body: {
        classList: {
          toggle(cls, force) {
            if (force) classes.add(cls);
            else classes.delete(cls);
          },
        },
      },
      getElementById: (id) => (id === "compare-toggle" ? compareBtn : null),
      querySelectorAll: (q) => (q === "img[data-ref]" ? [imgLive, imgFlip] : []),
    };
    const seen = [];
    const panel = initComparePanel(
      doc,
      "http://localhost:8080/demos/flagship-room/demo.js",
      true,
      (open) => seen.push(open),
    );
    assert.equal(imgLive.src, "http://localhost:8080/demos/flagship-room/ref/flagship-room-live.png");
    assert.equal(imgFlip.src, "http://localhost:8080/demos/flagship-room/ref/flagship-room-flip.png");
    assert.equal(panel.isOpen(), true);
    assert.equal(classes.has("show-compare"), true);
    assert.equal(compareBtn.attrs["aria-pressed"], "true");

    compareBtn.emit("click");
    assert.equal(panel.isOpen(), false);
    assert.equal(classes.has("show-compare"), false);
    assert.equal(compareBtn.attrs["aria-pressed"], "false");
    assert.deepEqual(seen, [false]);
  });
});

describe("setLoadStage", () => {
  // Writes formatted stage text to #load-status-text, stamps row and body dataset stage attributes, and handles fallback DOM shapes safely.
  it("updates load status text and dataset stage attributes across full and fallback DOMs", () => {
    const rowEl = makeEl();
    const textEl = makeEl();
    const doc = {
      body: { dataset: {} },
      getElementById: (id) => (id === "load-status" ? rowEl : id === "load-status-text" ? textEl : null),
    };
    const out1 = setLoadStage(doc, "compiling");
    assert.equal(out1, "Compiling shaders…");
    assert.equal(textEl.textContent, "Compiling shaders…");
    assert.equal(rowEl.dataset.stage, "compiling");
    assert.equal(doc.body.dataset.loadStage, "compiling");

    const out2 = setLoadStage(doc, "settling-gi", { completed: 5, total: 16 });
    assert.equal(out2, "Settling GI (5/16)…");
    assert.equal(textEl.textContent, "Settling GI (5/16)…");
    assert.equal(rowEl.dataset.stage, "settling-gi");
    assert.equal(doc.body.dataset.loadStage, "settling-gi");

    // Falls back to setting row textContent directly when #load-status-text is absent, and ignores null document safely.
    const rowOnly = makeEl();
    const docFallback = {
      body: { dataset: {} },
      getElementById: (id) => (id === "load-status" ? rowOnly : null),
    };
    assert.equal(setLoadStage(docFallback, "ready"), "Ready");
    assert.equal(rowOnly.textContent, "Ready");
    assert.equal(setLoadStage(null, "first-frame"), "First frame…");
  });
});

describe("syncGpuErrorsReadout", () => {
  // Writes non-negative rounded GPU error counts to #r-gpu-errors and body.dataset.gpuErrors.
  it("writes GPU error counts to DOM readout and body dataset", () => {
    const errEl = makeEl();
    const doc = {
      body: { dataset: {} },
      getElementById: (id) => (id === "r-gpu-errors" ? errEl : null),
    };
    assert.equal(syncGpuErrorsReadout(doc, 0), 0);
    assert.equal(errEl.textContent, "0");
    assert.equal(doc.body.dataset.gpuErrors, "0");

    assert.equal(syncGpuErrorsReadout(doc, 3), 3);
    assert.equal(errEl.textContent, "3");
    assert.equal(doc.body.dataset.gpuErrors, "3");
  });

  // Clamps negative, NaN, and missing counts to 0 and ignores absent DOM nodes safely.
  it("clamps invalid counts to zero and tolerates missing elements", () => {
    const errEl = makeEl();
    const doc = {
      body: { dataset: {} },
      getElementById: (id) => (id === "r-gpu-errors" ? errEl : null),
    };
    assert.equal(syncGpuErrorsReadout(doc, -5), 0);
    assert.equal(syncGpuErrorsReadout(doc, Number.NaN), 0);
    assert.equal(syncGpuErrorsReadout(doc, 2.6), 3);
    assert.equal(errEl.textContent, "3");
    assert.equal(syncGpuErrorsReadout(null, 4), 4);
    assert.equal(syncGpuErrorsReadout({ body: {} }, 1), 1);
  });
});
