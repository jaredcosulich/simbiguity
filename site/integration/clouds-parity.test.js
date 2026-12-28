// Volumetric cloud WebGPU-vs-WebGL2 parity and advisory 1080p half-res pass cost.

import assert from "node:assert/strict";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import {
  isSoftwareAdapterInfo,
  runCloudsParityAndCostInBrowser,
} from "../../scripts/shader-parity/clouds-bench.js";
import { requireHardwareAdapter } from "./hardware-adapter.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const MAX_CLOUDS_BACKEND_FLIP = 0.02;
const ADVISORY_CLOUDS_PASS_MS = 3.0;

let sharedPromise = null;
function getSharedCloudsRun() {
  if (!sharedPromise) {
    sharedPromise = runCloudsParityAndCostInBrowser({
      repoRoot: REPO_ROOT,
      width: 160,
      height: 100,
      benchWidth: 1920,
      benchHeight: 1080,
    });
  }
  return sharedPromise;
}

describe("isSoftwareAdapterInfo", () => {
  // Classifies fallback and SwiftShader adapters as software while treating discrete GPU adapters as hardware.
  it("distinguishes software fallback adapters from hardware GPU adapters", () => {
    assert.equal(isSoftwareAdapterInfo(null), true);
    assert.equal(isSoftwareAdapterInfo({ isFallbackAdapter: true, vendor: "nvidia" }), true);
    assert.equal(isSoftwareAdapterInfo({ isFallbackAdapter: false, vendor: "Google", device: "SwiftShader" }), true);
    assert.equal(isSoftwareAdapterInfo({ isFallbackAdapter: false, vendor: "apple", architecture: "metal-3" }), false);
  });
});

describe("Volumetric clouds WebGPU parity and pass cost", () => {
  // Verifies WebGPU clouds.wgsl, cloud_apply.wgsl, and cloud_shadow.wgsl match WebGL2 within FLIP <= 0.02 on full and checkerboard frames.
  it("matches WebGL2 volumetric clouds within 0.02 FLIP on full and temporal frames", { timeout: 480_000 }, async (t) => {
    const res = await getSharedCloudsRun();
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    assert.ok(
      res.frame0.flipMean <= MAX_CLOUDS_BACKEND_FLIP,
      `frame0 clouds WebGPU vs WebGL2 flipMean=${res.frame0.flipMean.toFixed(5)} > ${MAX_CLOUDS_BACKEND_FLIP}`,
    );
    assert.ok(
      res.frame1.flipMean <= MAX_CLOUDS_BACKEND_FLIP,
      `frame1 temporal clouds WebGPU vs WebGL2 flipMean=${res.frame1.flipMean.toFixed(5)} > ${MAX_CLOUDS_BACKEND_FLIP}`,
    );
  });

  // Advisory check measuring steady-state 1080p half-resolution checkerboard cloud pass cost against the 3 ms hardware reference budget.
  it("clouds_pass_cost", { timeout: 480_000 }, async (t) => {
    const res = await getSharedCloudsRun();
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    const b = res.bench;
    assert.ok(b, "1080p clouds benchmark payload missing");
    assert.equal(b.width, 1920);
    assert.equal(b.height, 1080);
    assert.equal(b.cloudWidth, 960);
    assert.equal(b.cloudHeight, 540);
    assert.ok(Number.isFinite(b.wallMs) && b.wallMs > 0, `invalid wallMs=${b.wallMs}`);
  });

  // Hardware-GPU pass budget for clouds_pass_cost: enforces <= 3 ms on hardware GPUs and skips on software adapters.
  it("clouds_pass_cost_hardware_budget", { timeout: 480_000 }, async (t) => {
    const res = await getSharedCloudsRun();
    if (!res.available) {
      t.skip(`Headless WebGPU browser unavailable: ${res.reason}`);
      return;
    }
    if (!requireHardwareAdapter(t, res.software)) return;
    const b = res.bench;
    assert.ok(b, "1080p clouds benchmark payload missing");
    if (Number.isFinite(b.gpuMs)) {
      assert.ok(
        b.gpuMs <= ADVISORY_CLOUDS_PASS_MS,
        `hardware 1080p clouds pass ${b.gpuMs.toFixed(3)} ms > ${ADVISORY_CLOUDS_PASS_MS} ms`,
      );
    }
  });
});
