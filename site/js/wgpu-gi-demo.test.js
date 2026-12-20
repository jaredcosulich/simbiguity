import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  formatGiBackendLabel,
  readGiOptsFromLocation,
  settleDemoRtGi,
  shouldUseRtGi,
  syncDemoRtGi,
} from "./wgpu-gi-demo.js";

describe("readGiOptsFromLocation", () => {
  // Verifies default parsing returns probe override disabled and null frame count when URL params are empty.
  it("returns defaults for empty search and hash strings", () => {
    assert.deepEqual(readGiOptsFromLocation("", ""), { forceProbes: false, giFrames: null });
  });

  // Verifies hash parameters override query parameters and clamp giFrames into 1..256.
  it("parses gi mode and clamps giFrames with hash taking precedence", () => {
    assert.deepEqual(readGiOptsFromLocation("?gi=probes&giFrames=999", ""), {
      forceProbes: true,
      giFrames: 256,
    });
    assert.deepEqual(readGiOptsFromLocation("?gi=probes&giFrames=4", "#gi=rt&giFrames=20"), {
      forceProbes: false,
      giFrames: 20,
    });
    assert.deepEqual(readGiOptsFromLocation("?giFrames=0", "#giFrames=bad"), {
      forceProbes: false,
      giFrames: null,
    });
  });
});

describe("syncDemoRtGi", () => {
  // Verifies WebGL2 executors are untouched and return false without packing trace scenes.
  it("returns false immediately for non-WebGPU executors", async () => {
    let packed = 0;
    const ok = await syncDemoRtGi(
      { backend: "webgl2" },
      { packTraceScene: () => { packed += 1; return new Uint8Array(128); } },
    );
    assert.equal(ok, false);
    assert.equal(packed, 0);
  });

  // Verifies full and refit uploads respect forceProbes and enabled flags on WebGPU executors.
  it("uploads full or refit trace packets on WebGPU and disables RT GI when overridden", async () => {
    const exec = {
      backend: "webgpu",
      rtGiEnabled: false,
      uploadCount: 0,
      lastUploadBytes: 0,
      setRtGiEnabled(v) { this.rtGiEnabled = v; },
      async uploadTraceScene(b) {
        this.uploadCount += 1;
        this.lastUploadBytes = b.byteLength;
      },
    };
    const view = {
      packTraceScene: () => new Uint8Array(160),
      refitTraceScene: () => new Uint8Array(96),
    };

    const fullOk = await syncDemoRtGi(exec, view, "full", { location: { search: "", hash: "" } });
    assert.equal(fullOk, true);
    assert.equal(exec.rtGiEnabled, true);
    assert.equal(exec.uploadCount, 1);
    assert.equal(exec.lastUploadBytes, 160);

    const refitOk = await syncDemoRtGi(exec, view, "refit", { location: { search: "", hash: "" } });
    assert.equal(refitOk, true);
    assert.equal(exec.rtGiEnabled, true);
    assert.equal(exec.uploadCount, 2);
    assert.equal(exec.lastUploadBytes, 96);

    const probeOk = await syncDemoRtGi(exec, view, "full", { location: { search: "?gi=probes", hash: "" } });
    assert.equal(probeOk, false);
    assert.equal(exec.rtGiEnabled, false);
    assert.equal(exec.uploadCount, 2);

    const offOk = await syncDemoRtGi(exec, view, "full", { enabled: false, location: { search: "", hash: "" } });
    assert.equal(offOk, false);
    assert.equal(exec.rtGiEnabled, false);
    assert.equal(exec.uploadCount, 2);
  });

  // Verifies shouldUseRtGi reflects WebGPU backend, uploadTraceScene support, enabled flag, and gi=probes override.
  it("reports shouldUseRtGi accurately for WebGPU WebGL2 enabled and probe overrides", () => {
    const wgpu = { backend: "webgpu", uploadTraceScene: async () => {} };
    assert.equal(shouldUseRtGi(wgpu, { location: { search: "", hash: "" } }), true);
    assert.equal(shouldUseRtGi(wgpu, { enabled: false, location: { search: "", hash: "" } }), false);
    assert.equal(shouldUseRtGi(wgpu, { location: { search: "?gi=probes", hash: "" } }), false);
    assert.equal(shouldUseRtGi(wgpu, { location: { search: "", hash: "#gi=probes" } }), false);
    assert.equal(shouldUseRtGi({ backend: "webgl2", uploadTraceScene: async () => {} }), false);
    assert.equal(shouldUseRtGi({ backend: "webgpu" }), false);
  });

  // Verifies syncDemoRtGi triggers lazy bakeProbes on gi=probes, uses pre-packed traceBytes, and prefers zero-copy views.
  it("triggers lazy bakeProbes accepts pre-packed traceBytes and uses zero-copy views", async () => {
    const exec = {
      backend: "webgpu",
      rtHistory: [],
      ensureCount: 0,
      uploadSizes: [],
      setRtGiEnabled(v) { this.rtHistory.push(v); },
      async ensureGiEngine() { this.ensureCount += 1; },
      async uploadTraceScene(b) { this.uploadSizes.push(b.byteLength); },
    };
    const view = {
      bakedCount: 0,
      packViewCount: 0,
      refitViewCount: 0,
      async bakeProbes() { this.bakedCount += 1; },
      packTraceSceneView() { this.packViewCount += 1; return new Uint8Array(128); },
      refitTraceSceneView() { this.refitViewCount += 1; return new Uint8Array(96); },
      packTraceScene() { throw new Error("should prefer traceBytes or zero-copy view"); },
    };

    assert.equal(
      await syncDemoRtGi(exec, view, "full", { location: { search: "", hash: "#gi=probes" } }),
      false,
    );
    assert.equal(view.bakedCount, 1);
    assert.equal(
      await syncDemoRtGi(exec, view, "full", {
        traceBytes: new Uint8Array(112),
        location: { search: "", hash: "" },
      }),
      true,
    );
    assert.equal(await syncDemoRtGi(exec, view, "full", { location: { search: "", hash: "" } }), true);
    assert.equal(await syncDemoRtGi(exec, view, "refit", { location: { search: "", hash: "" } }), true);
    assert.deepEqual(exec.rtHistory, [false, true, true, true]);
    assert.equal(exec.ensureCount, 2);
    assert.equal(view.packViewCount, 1);
    assert.equal(view.refitViewCount, 1);
    assert.deepEqual(exec.uploadSizes, [112, 128, 96]);
  });
});

describe("settleDemoRtGi and formatGiBackendLabel", () => {
  // Verifies settleDemoRtGi runs the expected number of convergence frames for software, hardware, and URL overrides.
  it("runs convergence frames based on adapter kind, alreadyRendered, and giFrames override", async () => {
    const swExec = {
      backend: "webgpu",
      adapterInfo: { isFallbackAdapter: true },
      isRtGiFrameActive: () => true,
    };
    const hwExec = {
      backend: "webgpu",
      adapterInfo: { isFallbackAdapter: false },
      isRtGiFrameActive: () => true,
    };
    let count = 0;
    const step = () => { count += 1; };

    assert.equal(await settleDemoRtGi(swExec, step, { location: { search: "", hash: "" } }), 6);
    assert.equal(await settleDemoRtGi(swExec, step, { alreadyRendered: true, location: { search: "", hash: "" } }), 5);
    assert.equal(await settleDemoRtGi(hwExec, step, { location: { search: "", hash: "#giFrames=10" } }), 10);
    assert.equal(await settleDemoRtGi(hwExec, step, { skip: true, location: { search: "", hash: "" } }), 0);
    assert.equal(count, 21);
  });

  // Verifies formatGiBackendLabel formats WebGPU ReSTIR GI timings, WebGPU probes, and WebGL2 fallbacks.
  it("formats concise backend labels with optional GPU milliseconds", () => {
    assert.equal(
      formatGiBackendLabel({ backend: "webgpu", isRtGiFrameActive: () => true, lastGiGpuMs: () => 2.46 }),
      "WebGPU ReSTIR GI (2.5 ms)",
    );
    assert.equal(
      formatGiBackendLabel({ backend: "webgpu", isRtGiFrameActive: () => true, lastGiGpuMs: () => null }),
      "WebGPU ReSTIR GI",
    );
    assert.equal(
      formatGiBackendLabel({ backend: "webgpu", isRtGiFrameActive: () => false }),
      "WebGPU probes",
    );
    assert.equal(formatGiBackendLabel({ backend: "webgl2" }), "CPU probes (WebGL2)");
  });
});
