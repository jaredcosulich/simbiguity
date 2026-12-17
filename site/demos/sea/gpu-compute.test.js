import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { MAGIC, UNIFORMS, VERSION } from "../../js/command-decode.js";
import {
  createSeaGpuBridge,
  extractOceanScale,
  renderCpuCompareFrame,
  updateSeaSimBadge,
} from "./gpu-compute.js";

function encodeOceanScale(x, y, z, w) {
  const slot = UNIFORMS.indexOf("u_oceanScale");
  const f = new Float32Array([x, y, z, w]);
  const u = new Uint32Array(f.buffer);
  // op 5 = SET_VEC4 (slot + 4 f32 words = 5 payload words)
  return new Uint32Array([MAGIC, VERSION, 5 | (5 << 8), slot, u[0], u[1], u[2], u[3]]);
}

describe("extractOceanScale", () => {
  // Decodes u_oceanScale vec4 uniforms and falls back cleanly on short or invalid buffers.
  it("extracts ocean displacement height and foam scale or returns defaults", () => {
    assert.deepEqual(extractOceanScale(encodeOceanScale(6.2, 5.4, 0, 1.8)), {
      maxDispXz: Math.fround(6.2),
      maxHeight: Math.fround(5.4),
      foamStrength: Math.fround(1.8),
    });
    assert.deepEqual(extractOceanScale(new Uint32Array([1, 2])), {
      maxDispXz: 4.5,
      maxHeight: 4.5,
      foamStrength: 1.2,
    });
  });
});

describe("updateSeaSimBadge and renderCpuCompareFrame", () => {
  // Updates DOM compare visibility, titles, and CPU fallback badges, and renders compare pane frames.
  it("updates sea compare badges and renders CPU comparison pane", () => {
    const els = {};
    const makeEl = () => ({
      hidden: true,
      textContent: "",
      title: "",
      dataset: {},
      classList: {
        classes: new Set(),
        toggle(name, on) { if (on) this.classes.add(name); else this.classes.delete(name); },
      },
    });
    const doc = {
      body: { dataset: {} },
      getElementById(id) { return (els[id] ??= makeEl()); },
    };

    updateSeaSimBadge(doc, {
      activeGpu: true,
      gpuActiveRes: 1024,
      requestedRes: 1024,
      simMode: "auto",
      compare: true,
      gpuCtx: { sharedDevice: true, software: false },
      fallbackReason: null,
      gpuStepMs: 0.45,
      cpuStepMs: 4.2,
    });
    assert.equal(doc.body.dataset.simBackend, "gpu");
    assert.equal(els["view-grid"].classList.classes.has("comparing"), true);
    assert.equal(els["cpu-compare-pane"].hidden, false);
    assert.match(els["compare-gpu-title"].textContent, /1024² FFT/);
    assert.match(els["compare-timing-note"].textContent, /16× CPU 256²/);

    updateSeaSimBadge(doc, {
      activeGpu: false,
      gpuActiveRes: 0,
      requestedRes: 1024,
      simMode: "cpu",
      compare: true,
      gpuCtx: null,
      fallbackReason: null,
      gpuStepMs: null,
      cpuStepMs: 3.1,
    });
    assert.equal(doc.body.dataset.simBackend, "cpu");
    assert.match(els["compare-timing-note"].textContent, /CPU WASM/);

    const drawLog = (() => {
      const items = [];
      return { record(item) { items.push(item); }, entries() { return items.slice(); } };
    })();
    const cpuCanvas = { clientWidth: 400, clientHeight: 300, width: 0, height: 0 };
    const ocean = {
      uploadTextures(exec) { drawLog.record(["upload", exec.id]); },
      encode(w, h) { drawLog.record(["encode", w, h]); return new Uint32Array([1]); },
    };
    renderCpuCompareFrame({
      cpuCanvas,
      ocean,
      cpuExec: { id: "cpu" },
      fallbackDims: [640, 480],
      drawFrame: (exec, words) => drawLog.record(["draw", exec.id, words.length]),
      unsupported: {},
    });
    assert.equal(cpuCanvas.width, 400);
    assert.equal(cpuCanvas.height, 300);
    assert.deepEqual(drawLog.entries(), [["upload", "cpu"], ["encode", 400, 300], ["draw", "cpu", 1]]);
  });
});

describe("createSeaGpuBridge", () => {
  // Falls back to CPU texture uploads when WebGPU context is absent or forced to CPU mode.
  it("uploads CPU textures and reports CPU badge state when WebGPU is unavailable", async () => {
    const uploaded = [];
    const bridge = createSeaGpuBridge({ exec: { backend: "webgl2" }, gpuCtx: null, waves: {} });
    const state = { simMode: "auto", gpuRes: 1024, compare: false, wind: 9, depth: 80, fetch: 250000 };
    assert.equal(await bridge.ensureOcean(state), null);
    const usedGpu = bridge.stepOrFallback(state, { uploadTextures: () => uploaded.push(true) }, new Uint32Array([0]), 1.0);
    assert.equal(usedGpu, false);
    assert.equal(uploaded.length, 1);
    assert.equal(bridge.badgeState(state, 2.0).activeGpu, false);
  });
});
