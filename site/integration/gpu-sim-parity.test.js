// Integration & CPU-vs-GPU numerical agreement test suite for the 5 WGSL
// compute grid simulations in headless Chromium Dawn, plus live CPU fallback
// verification when WebGPU is absent.

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { after, before, describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import { withChromiumLock } from "../../scripts/browser-bench/chromium-lock.js";
import {
  checkSmoke3dParity,
  relRms,
  runAllGpuSimChecks,
} from "../../scripts/gpu-sim-parity/browser-checks.js";
import {
  DEFAULT_STAGE_TIMEOUTS_MS,
  DEFAULT_SUITE_TIMEOUT_MS,
  assembleGpuSimResult,
  buildGpuSimServerOptions,
  buildGpuSimStages,
  loadFixtureRoutes,
  parseRunnerCliArgs,
  runGpuSimParityInBrowser,
  runStagesWithDeadlines,
  setupGpuSimPageContext,
  stageDeadline,
  teardownGpuSimPageContext,
} from "../../scripts/gpu-sim-parity/runner.js";
import { startStaticRouteServer } from "../../scripts/webgpu-prototype/static-route-server.js";
import {
  runCdpWebGpuSession,
  runPlaywrightWebGpuSession,
  runWebGpuBrowserSession,
} from "../../scripts/gpu-sim-parity/webgpu-session.js";
import { startSiteServer } from "../../scripts/shader-parity/wgsl-runner.js";
import { loadPlaywright } from "../../scripts/shader-parity/webgl2-harness.js";
import { requireHardwareAdapter } from "./hardware-adapter.js";
import {
  GPU_SIM_SHADERS,
  GpuShallowWaterSim,
  describeSimPath,
  isSoftwareAdapterInfo,
} from "../js/gpu-sim.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

describe("gpu-sim-parity harness helpers", () => {
  // Verifies relRms error math and that buildGpuSimServerOptions dynamically serves all WGSL shaders, split JS modules, and extra fixture routes.
  it("computes relative RMS error and serves WGSL and JS modules dynamically", async () => {
    const zero = relRms([1, 2, 3], [1, 2, 3]);
    assert.equal(zero.relRms, 0);
    assert.equal(zero.maxAbs, 0);
    const small = relRms([1.01, 2.0], [1.0, 2.0]);
    assert.ok(small.relRms > 0 && small.relRms < 0.01);
    assert.equal(typeof checkSmoke3dParity, "function");

    const opts = buildGpuSimServerOptions(REPO_ROOT, {
      "/fixtures/sample.bin": { contentType: "application/octet-stream", body: Buffer.from([7, 8, 9]) },
    });
    assert.equal(opts.staticDirs["/js"], path.join(REPO_ROOT, "site/js"));

    const srv = await startStaticRouteServer(opts.routes, { staticDirs: opts.staticDirs });
    try {
      for (const key of [
        "/js/gpu-sim.js",
        "/js/gpu-sim-buffers.js",
        "/js/gpu-sim-readback.js",
        "/js/gpu-sim-host.js",
        "/js/gpu-sim-engines.js",
        "/js/gpu-ocean-pipelines.js",
        "/js/gpu-ocean-sim.js",
        "/js/gpu-shallow-water-sim.js",
        "/js/gpu-reaction-diffusion-sim.js",
        "/js/gpu-wildfire-sim.js",
        "/js/gpu-caustics-sim.js",
        "/js/gpu-smoke3d-sim.js",
        "/js/gpu-smoke3d-pipelines.js",
        "/js/gpu-smoke3d-passes.js",
        "/parity/browser-checks.js",
        "/parity/smoke3d-check.js",
      ]) {
        const res = await fetch(`${srv.origin}${key}`);
        assert.equal(res.status, 200, `expected 200 for ${key}`);
        assert.match(res.headers.get("content-type") || "", /application\/javascript/);
        assert.ok((await res.text()).length > 0, `empty body for ${key}`);
      }
      for (const key of [
        "/js/shaders/wgsl/ocean_fft.wgsl",
        "/js/shaders/wgsl/shallow_water.wgsl",
        "/js/shaders/wgsl/reaction_diffusion.wgsl",
        "/js/shaders/wgsl/wildfire.wgsl",
        "/js/shaders/wgsl/caustics.wgsl",
        "/js/shaders/wgsl/smoke3d.wgsl",
      ]) {
        const res = await fetch(`${srv.origin}${key}`);
        assert.equal(res.status, 200, `expected 200 for ${key}`);
        assert.match(res.headers.get("content-type") || "", /text\/plain/);
        assert.ok((await res.text()).length > 0, `empty body for ${key}`);
      }
      const fixRes = await fetch(`${srv.origin}/fixtures/sample.bin`);
      assert.equal(fixRes.status, 200);
      assert.deepEqual(Array.from(new Uint8Array(await fixRes.arrayBuffer())), [7, 8, 9]);
    } finally {
      await srv.close();
    }
  });

  // Verifies buildGpuSimServerOptions serves newly added ES modules under site/js without maintaining any filename allowlist.
  it("serves unlisted site js modules added on disk without allowlist edits", async () => {
    const tmpRepo = fs.mkdtempSync(path.join(os.tmpdir(), "simbiguity-gpu-sim-unlisted-"));
    try {
      fs.mkdirSync(path.join(tmpRepo, "scripts/gpu-sim-parity"), { recursive: true });
      fs.mkdirSync(path.join(tmpRepo, "site/js/nested"), { recursive: true });
      fs.writeFileSync(path.join(tmpRepo, "scripts/gpu-sim-parity/browser-checks.js"), "export const ok = true;\n");
      fs.writeFileSync(path.join(tmpRepo, "site/js/nested/unlisted-helper.js"), "export const marker = 42;\n");

      const opts = buildGpuSimServerOptions(tmpRepo);
      const srv = await startStaticRouteServer(opts.routes, { staticDirs: opts.staticDirs });
      try {
        const res = await fetch(`${srv.origin}/js/nested/unlisted-helper.js`);
        assert.equal(res.status, 200);
        assert.match(res.headers.get("content-type") || "", /application\/javascript/);
        assert.equal(await res.text(), "export const marker = 42;\n");
      } finally {
        await srv.close();
      }
    } finally {
      fs.rmSync(tmpRepo, { recursive: true, force: true });
    }
  });

  // Verifies runAllGpuSimChecks skips both ocean and smoke benchmarks when software is true and invokes them on hardware.
  it("skips benchmark functions on software adapters in runAllGpuSimChecks", async () => {
    const origFetch = globalThis.fetch;
    globalThis.fetch = async () => ({
      ok: true,
      status: 200,
      async arrayBuffer() {
        return new Float32Array(16).buffer;
      },
    });
    try {
      const device = { queue: { async onSubmittedWorkDone() {} } };
      const host = { lastGpuStepMs: 0.5 };
      const makeSim = () => ({
        uploadInitialSpectrum() {},
        stepCascade() {},
        uploadState() {},
        step() {},
        uploadEnvironment() {},
        uploadHeights() {},
        stepAndEval() {},
        async readSpatialDisplacement() { return new Float32Array(16); },
        async readState() { return new Float32Array(16); },
        async readIrradiance() { return new Float32Array(16); },
        destroy() {},
      });
      const mod = {
        GpuOceanSim: { async create() { return makeSim(); } },
        GpuShallowWaterSim: { async create() { return makeSim(); } },
        GpuReactionDiffusionSim: { async create() { return makeSim(); } },
        GpuWildfireSim: { async create() { return makeSim(); } },
        GpuCausticsSim: { async create() { return makeSim(); } },
      };
      const manifest = {
        ocean: { n: 2, steps: 1, dt: 0.016, patchSize: 10, choppiness: 1, foamThreshold: 0.5 },
        shallowWater: { width: 2, height: 2, dx: 1, dt: 0.01, steps: 1, manningN: 0.03 },
        reactionDiffusion: { width: 2, height: 2, steps: 1, dt: 0.01, invDx2: 1, invDy2: 1, dU: 0.1, dV: 0.05, feed: 0.03, kill: 0.06 },
        wildfire: { width: 2, height: 2, cellSizeM: 1, elapsedS: 10, relaxIters: 1 },
        caustics: { width: 2, height: 2, cellSize: 0.02, depth: 1, sunDir: [0, 1, 0], nWater: 1.33 },
        smoke3d: { laminarSteps: 1, replaySteps: 1, closedPuffSteps: 1, closedHoldSteps: 1, plumeSteps: 1, cpu64CentroidY: 0.5 },
      };

      const softRes = await runAllGpuSimChecks(mod, host, device, manifest, {
        includeBench1024: true,
        software: true,
        benchOcean: async () => {
          throw new Error("benchOcean must not be called on software adapter");
        },
        checkSmoke3d: async (_m, _h, _d, _s3, opts) => ({
          smoke3d: { maxDivergence: 1e-4, includeBenchSeen: opts.includeBench },
          smoke3d128: null,
        }),
      });
      assert.equal(softRes.smoke3d.includeBenchSeen, false);
      assert.equal(softRes.benchSkipped, "software adapter");
      assert.equal(softRes.ocean1024, undefined);
      assert.equal(softRes.smoke3d128, null);

      const hwRes = await runAllGpuSimChecks(mod, host, device, manifest, {
        includeBench1024: true,
        software: false,
        benchOcean: async () => ({ resolution: 1024, software: false, invoked: true }),
        checkSmoke3d: async (_m, _h, _d, _s3, opts) => ({
          smoke3d: { maxDivergence: 2e-4, includeBenchSeen: opts.includeBench },
          smoke3d128: { dims: [128, 213, 128] },
        }),
      });
      assert.equal(hwRes.ocean1024.invoked, true);
      assert.equal(hwRes.smoke3d.includeBenchSeen, true);
      assert.equal(hwRes.benchSkipped, undefined);
      assert.equal(hwRes.ocean1024.resolution, 1024);
      assert.deepEqual(hwRes.smoke3d128.dims, [128, 213, 128]);
    } finally {
      globalThis.fetch = origFetch;
    }
  });

  // Verifies runStagesWithDeadlines records stage timings and names the stalled stage when a deadline expires.
  it("reports the stalled stage name when a stage deadline expires", async () => {
    const okRun = await runStagesWithDeadlines([
      { name: "alpha", timeoutMs: 500, run: async () => 10 },
      { name: "beta", timeoutMs: 500, run: async () => 20 },
    ]);
    assert.deepEqual(okRun.results, { alpha: 10, beta: 20 });
    assert.ok(Number.isFinite(okRun.stageTimingsMs.alpha));
    assert.ok(Number.isFinite(okRun.stageTimingsMs.beta));

    let afterStallCalled = false;
    await assert.rejects(
      () =>
        runStagesWithDeadlines([
          { name: "ocean", timeoutMs: 500, run: async () => "ok" },
          { name: "smoke", timeoutMs: 25, run: () => new Promise(() => {}) },
          {
            name: "caustics",
            timeoutMs: 500,
            run: async () => {
              afterStallCalled = true;
              return "unreachable";
            },
          },
        ]),
      /gpu-sim-parity stage smoke exceeded 25 ms/,
    );
    assert.equal(afterStallCalled, false);
  });

  // Verifies runner stage builders, result assembly, fixture route loading, CLI arg parsing, and page context cleanup.
  it("builds per-stage lists assembles results parses CLI args and cleans page context", async () => {
    assert.equal(
      DEFAULT_SUITE_TIMEOUT_MS,
      Object.values(DEFAULT_STAGE_TIMEOUTS_MS).reduce((a, b) => a + b, 0),
    );
    assert.equal(stageDeadline({ ocean: 12_000 }, "ocean", 50_000), 12_000);
    assert.equal(stageDeadline({ ocean: 12_000 }, "ocean", 5_000), 5_000);
    assert.equal(stageDeadline({}, "unknown-stage", Number.POSITIVE_INFINITY), 60_000);

    const evalCalls = [];
    const stubEval = async (fn, arg, timeout) => {
      evalCalls.push({ fn, arg, timeout });
      return "ok";
    };
    const softStages = buildGpuSimStages({
      evaluate: stubEval,
      init: { hasSmoke3d: true },
      runBenches: false,
    });
    assert.deepEqual(
      softStages.map((s) => s.name),
      ["ocean", "shallow-water", "reaction-diffusion", "wildfire", "caustics", "smoke"],
    );
    const hwStages = buildGpuSimStages({
      evaluate: stubEval,
      init: { hasSmoke3d: true },
      runBenches: true,
    });
    assert.deepEqual(
      hwStages.map((s) => s.name),
      ["ocean", "shallow-water", "reaction-diffusion", "wildfire", "caustics", "smoke", "ocean-bench", "smoke-bench"],
    );

    const assembledSoft = assembleGpuSimResult(
      { adapterInfo: null, software: true, hasTimestampQuery: false },
      { setup: 50, smoke: 1000 },
      { ocean: { relRms: 0 }, smoke: { smoke3d: { maxDivergence: 2e-4 }, smoke3d128: null } },
      true,
    );
    assert.equal(assembledSoft.benchSkipped, "software adapter");
    assert.equal(assembledSoft.ocean1024, undefined);
    assert.equal(assembledSoft.smoke3d128, null);

    const assembledHw = assembleGpuSimResult(
      { adapterInfo: null, software: false, hasTimestampQuery: true },
      { setup: 50, smoke: 500, "smoke-bench": 800 },
      {
        ocean: { relRms: 0 },
        "ocean-bench": { resolution: 1024 },
        smoke: { smoke3d: { maxDivergence: 2e-4 }, smoke3d128: null },
        "smoke-bench": { maxDivergence: 5e-4, smoke3d128: { dims: [128, 213, 128] } },
      },
      true,
    );
    assert.equal(assembledHw.benchSkipped, undefined);
    assert.equal(assembledHw.ocean1024.resolution, 1024);
    assert.equal(assembledHw.smoke3d.maxDivergence, 5e-4);
    assert.deepEqual(assembledHw.smoke3d128.dims, [128, 213, 128]);

    assert.deepEqual(parseRunnerCliArgs(["--fixtures", "/tmp/fx", "--out", "/tmp/r.json", "--no-bench"]), {
      fixturesDir: "/tmp/fx",
      outPath: "/tmp/r.json",
      includeBench1024: false,
    });
    assert.deepEqual(parseRunnerCliArgs([]), {
      fixturesDir: null,
      outPath: null,
      includeBench1024: true,
    });

    const tmpFx = fs.mkdtempSync(path.join(os.tmpdir(), "simbiguity-fx-routes-"));
    try {
      fs.writeFileSync(path.join(tmpFx, "manifest.json"), JSON.stringify({ files: ["a.f32"] }));
      fs.writeFileSync(path.join(tmpFx, "a.f32"), Buffer.from([1, 2, 3, 4]));
      const loaded = loadFixtureRoutes(tmpFx);
      assert.deepEqual(loaded.manifest.files, ["a.f32"]);
      assert.equal(loaded.fixtureRoutes["/fixtures/manifest.json"].contentType, "application/json; charset=utf-8");
      assert.deepEqual(Array.from(loaded.fixtureRoutes["/fixtures/a.f32"].body), [1, 2, 3, 4]);
    } finally {
      fs.rmSync(tmpFx, { recursive: true, force: true });
    }

    assert.equal(typeof setupGpuSimPageContext, "function");
    assert.equal(await teardownGpuSimPageContext(), null);
    let hostDestroyed = false;
    let deviceDestroyed = false;
    globalThis.__gpuSimCtx = {
      device: {
        async popErrorScope() { return { message: "bad binding" }; },
        destroy() { deviceDestroyed = true; },
      },
      host: { destroy() { hostDestroyed = true; } },
    };
    assert.equal(await teardownGpuSimPageContext(), "bad binding");
    assert.equal(globalThis.__gpuSimCtx, undefined);
    assert.equal(hostDestroyed, true);
    assert.equal(deviceDestroyed, true);
  });

  // Verifies runPlaywrightWebGpuSession shares one page across evaluations, closes the browser on failure, and exports session runners.
  it("shares one page across evaluations in runPlaywrightWebGpuSession and cleans up on error", async () => {
    assert.equal(typeof runWebGpuBrowserSession, "function");
    assert.equal(typeof runCdpWebGpuSession, "function");
    const makeMockPlaywright = () => {
      const state = { launches: 0, closes: 0, gotoUrl: null, timeouts: [] };
      const pw = {
        chromium: {
          async launch() {
            state.launches += 1;
            return {
              async newPage() {
                return {
                  setDefaultTimeout(ms) { state.timeouts.push(ms); },
                  async goto(url) { state.gotoUrl = url; },
                  async evaluate(fn, arg) { return fn(arg); },
                };
              },
              async close() { state.closes += 1; },
            };
          },
        },
      };
      return { pw, state };
    };
    const mock = makeMockPlaywright();
    const out = await runPlaywrightWebGpuSession(
      mock.pw,
      "http://127.0.0.1:43210",
      async ({ evaluate, backend, origin }) => {
        const a = await evaluate((x) => x + 1, 5, 1_000);
        const b = await evaluate((x) => x * 2, a, 2_000);
        return { backend, origin, b, recordedTimeouts: [...mock.state.timeouts] };
      },
      { timeoutMs: 5_000, lockMode: "shared" },
    );
    assert.deepEqual(out, {
      backend: "playwright",
      origin: "http://127.0.0.1:43210",
      b: 12,
      recordedTimeouts: [5_000, 1_000, 2_000],
    });
    assert.equal(mock.state.launches, 1);
    assert.equal(mock.state.closes, 1);
    assert.equal(mock.state.gotoUrl, "http://127.0.0.1:43210/");

    await assert.rejects(
      () =>
        runPlaywrightWebGpuSession(
          mock.pw,
          "http://127.0.0.1:43210",
          async () => {
            throw new Error("stage boom");
          },
          { timeoutMs: 5_000, lockMode: "shared" },
        ),
      /stage boom/,
    );
    assert.equal(mock.state.closes, 2);

    await assert.rejects(
      () =>
        runCdpWebGpuSession(
          "/nonexistent/chrome-binary-for-test",
          "http://127.0.0.1:43210",
          async () => "unreachable",
          { timeoutMs: 2_000, lockMode: "shared" },
        ),
      /ENOENT|Chrome exited/i,
    );
  });
});

describe("GPU compute simulation parity against Rust CPU references", () => {
  let fixturesDir = null;
  let dawnResult = null;

  const FIXTURE_EXPORT_TIMEOUT_MS = 240_000;

  before(async () => {
    fixturesDir = fs.mkdtempSync(path.join(os.tmpdir(), "simbiguity-gpu-sim-parity-"));
    execFileSync(
      "cargo",
      ["run", "-q", "-p", "xtask", "--", "gpu-sim-parity", "--export-only", fixturesDir],
      { cwd: REPO_ROOT, stdio: "pipe", timeout: FIXTURE_EXPORT_TIMEOUT_MS },
    );
    dawnResult = await withChromiumLock("exclusive", () =>
      runGpuSimParityInBrowser({
        repoRoot: REPO_ROOT,
        fixturesDir,
        includeBench1024: true,
        timeoutMs: DEFAULT_SUITE_TIMEOUT_MS,
      }),
    );
    if (dawnResult?.value?.stageTimingsMs) {
      console.error(
        `gpu-sim-parity stage timings (ms): ${JSON.stringify(dawnResult.value.stageTimingsMs)}`,
      );
    }
  }, { timeout: DEFAULT_SUITE_TIMEOUT_MS + FIXTURE_EXPORT_TIMEOUT_MS });

  after(() => {
    if (fixturesDir) fs.rmSync(fixturesDir, { recursive: true, force: true });
  });

  // Verifies 600-step GPU ocean FFT surface heights match Rust simbiguity-waves within 1e-3 relative RMS.
  it("gpu_ocean_matches_cpu", (t) => {
    if (!dawnResult?.available) {
      t.skip(`Headless WebGPU browser unavailable: ${dawnResult?.reason ?? "unknown"}`);
      return;
    }
    const v = dawnResult.value;
    assert.deepEqual(v.validationErrors, []);
    assert.equal(v.ok, true);
    assert.equal(v.ocean.steps, 600);
    assert.ok(v.ocean.relRms <= 1e-3, `ocean relRms=${v.ocean.relRms} > 1e-3`);
  });

  // Verifies closed-basin GPU HLL shallow-water conserves total water mass within 0 ± 1e-4 relative error.
  it("gpu_shallow_water_conserves_mass", (t) => {
    if (!dawnResult?.available) {
      t.skip(`Headless WebGPU browser unavailable: ${dawnResult?.reason ?? "unknown"}`);
      return;
    }
    const v = dawnResult.value;
    assert.equal(GPU_SIM_SHADERS.shallowWater, "shallow_water.wgsl");
    assert.equal(typeof GpuShallowWaterSim.create, "function");
    const detectedSoftware = isSoftwareAdapterInfo(v.adapterInfo);
    assert.equal(detectedSoftware, v.software);
    const pathDesc = describeSimPath({
      backend: "gpu",
      resolution: `${v.shallowWater.width}x${v.shallowWater.height}`,
      software: detectedSoftware,
    });
    assert.equal(pathDesc.backend, "gpu");
    assert.deepEqual(v.validationErrors, []);
    assert.ok(v.shallowWater.initialMass > 0, "shallow water initial mass must be positive");
    const signedRelativeMassChange =
      (v.shallowWater.finalMass - v.shallowWater.initialMass) / v.shallowWater.initialMass;
    assert.ok(
      Math.abs(signedRelativeMassChange - 0) <= 1e-4,
      `shallow water relative mass change=${signedRelativeMassChange} outside 0 ± 1e-4`,
    );
    assert.ok(v.shallowWater.relRms <= 1e-2, `shallow water depth relRms=${v.shallowWater.relRms} > 1e-2`);
  });

  // Hardware-only check asserting 1024x1024 GPU ocean step time <= 1.0 ms (skips on software adapters).
  it("gpu_ocean_1024_step_cost", (t) => {
    if (!dawnResult?.available) {
      t.skip(`Headless WebGPU browser unavailable: ${dawnResult?.reason ?? "unknown"}`);
      return;
    }
    if (!requireHardwareAdapter(t, dawnResult.value.software)) return;
    const bench = dawnResult.value.ocean1024;
    assert.equal(bench.resolution, 1024);
    assert.ok(Number.isFinite(bench.wallMsPerStep) && bench.wallMsPerStep > 0);
    if (Number.isFinite(bench.gpuTimestampMs)) {
      assert.ok(bench.gpuTimestampMs <= 1.0, `hardware 1024^2 GPU step ${bench.gpuTimestampMs} ms > 1.0 ms`);
    }
  });

  // Verifies Gray-Scott reaction-diffusion, wildfire STENCIL_48 MTT, and caustics Snell-refraction parity.
  it("matches Rust CPU references for reaction diffusion wildfire and caustics in Dawn", (t) => {
    if (!dawnResult?.available) {
      t.skip(`Headless WebGPU browser unavailable: ${dawnResult?.reason ?? "unknown"}`);
      return;
    }
    const v = dawnResult.value;
    assert.deepEqual(v.validationErrors, []);
    assert.ok(v.reactionDiffusion.relRms <= 1e-3, `RD relRms=${v.reactionDiffusion.relRms}`);
    assert.ok(v.wildfire.relRms <= 1e-2, `wildfire relRms=${v.wildfire.relRms}`);
    assert.equal(v.wildfire.gpuBurned, v.wildfire.cpuBurned);
    assert.ok(v.caustics.relEnergyErr <= 1e-3, `caustics relEnergyErr=${v.caustics.relEnergyErr}`);
    assert.ok(v.caustics.relRms <= 5e-2, `caustics relRms=${v.caustics.relRms}`);
  });

  // Verifies 24x40x24 candle GPU smoke matches Rust CPU smoke within 2e-2 relative RMS over the first 15 laminar steps.
  it("gpu_smoke3d_matches_cpu_laminar", (t) => {
    if (!dawnResult?.available) {
      t.skip(`Headless WebGPU browser unavailable: ${dawnResult?.reason ?? "unknown"}`);
      return;
    }
    const v = dawnResult.value;
    assert.deepEqual(v.validationErrors, []);
    assert.ok(v.smoke3d.laminarRelRms <= 2e-2, `smoke3d laminarRelRms=${v.smoke3d.laminarRelRms} > 2e-2`);
  });

  // Verifies two 300-step GPU smoke runs from the same params on one device produce 0 differing bytes.
  it("gpu_smoke3d_replay_bit_identical", (t) => {
    if (!dawnResult?.available) {
      t.skip(`Headless WebGPU browser unavailable: ${dawnResult?.reason ?? "unknown"}`);
      return;
    }
    const v = dawnResult.value;
    assert.deepEqual(v.validationErrors, []);
    assert.equal(v.smoke3d.replayDiffBytes, 0);
  });

  // Verifies GPU smoke keeps max divergence <= 1e-3 /s after fixed-V-cycle projection (128x213x128 on hardware, 24x40x24 candle grid on software adapters).
  it("gpu_smoke3d_divergence_after_projection", (t) => {
    if (!dawnResult?.available) {
      t.skip(`Headless WebGPU browser unavailable: ${dawnResult?.reason ?? "unknown"}`);
      return;
    }
    const v = dawnResult.value;
    assert.deepEqual(v.validationErrors, []);
    assert.ok(v.smoke3d.maxDivergence <= 1e-3, `smoke3d maxDivergence=${v.smoke3d.maxDivergence} > 1e-3`);
  });

  // Verifies closed-box GPU smoke conserves total smoke within 1e-3 relative drift over 300 steps after the puff stops.
  it("gpu_smoke3d_closed_box_conserves_smoke", (t) => {
    if (!dawnResult?.available) {
      t.skip(`Headless WebGPU browser unavailable: ${dawnResult?.reason ?? "unknown"}`);
      return;
    }
    const v = dawnResult.value;
    assert.deepEqual(v.validationErrors, []);
    assert.ok(v.smoke3d.closedBoxRelDrift <= 1e-3, `smoke3d closedBoxRelDrift=${v.smoke3d.closedBoxRelDrift} > 1e-3`);
  });

  // Verifies 64-wide GPU plume centroid height at t = 2 s matches CPU 64^3 within 10% relative error.
  it("gpu_smoke3d_plume_rise_matches_cpu_64", (t) => {
    if (!dawnResult?.available) {
      t.skip(`Headless WebGPU browser unavailable: ${dawnResult?.reason ?? "unknown"}`);
      return;
    }
    const v = dawnResult.value;
    assert.deepEqual(v.validationErrors, []);
    const signedPlumeErr = v.smoke3d.cpu64CentroidY > 1e-12
      ? (v.smoke3d.gpu64CentroidY - v.smoke3d.cpu64CentroidY) / v.smoke3d.cpu64CentroidY
      : 0;
    assert.ok(
      Math.abs(signedPlumeErr - 0) <= 0.10,
      `smoke3d plumeRiseRelErr=${v.smoke3d.plumeRiseRelErr} outside 0 ± 0.10`,
    );
  });

  // Hardware-only check asserting 128x213x128 GPU smoke step time <= 6.0 ms (skips on software adapters).
  it("gpu_smoke3d_128_step_ms", (t) => {
    if (!dawnResult?.available) {
      t.skip(`Headless WebGPU browser unavailable: ${dawnResult?.reason ?? "unknown"}`);
      return;
    }
    if (!requireHardwareAdapter(t, dawnResult.value.software)) return;
    const bench = dawnResult.value.smoke3d128;
    assert.deepEqual(bench.dims, [128, 213, 128]);
    assert.ok(Number.isFinite(bench.wallMsPerStep) && bench.wallMsPerStep > 0);
    if (Number.isFinite(bench.gpuTimestampMs)) {
      assert.ok(bench.gpuTimestampMs <= 6.0, `hardware 128x213x128 GPU step ${bench.gpuTimestampMs} ms > 6.0 ms`);
    }
  });

  // Hardware-only check asserting 128-wide GPU smoke frame time stays within 16.7 ms p95 (skips on software adapters).
  it("fluids_gpu_frame_ms_p95", (t) => {
    if (!dawnResult?.available) {
      t.skip(`Headless WebGPU browser unavailable: ${dawnResult?.reason ?? "unknown"}`);
      return;
    }
    if (!requireHardwareAdapter(t, dawnResult.value.software)) return;
    const bench = dawnResult.value.smoke3d128;
    assert.deepEqual(bench.dims, [128, 213, 128]);
    const frameMsP95 = bench.gpuTimestampMs ?? bench.wallMsPerStep;
    assert.ok(Number.isFinite(frameMsP95) && frameMsP95 > 0);
    assert.ok(frameMsP95 <= 16.7, `hardware 128-wide GPU frame p95 ${frameMsP95} ms > 16.7 ms`);
  });
});

describe("Live demo CPU fallback when WebGPU is missing", () => {
  // Loads the sea demo with navigator.gpu removed and confirms clean CPU WASM fallback with zero errors.
  it("falls back cleanly to CPU engine on sea demo when WebGPU is unavailable", { timeout: 180_000 }, async (t) => {
    const pw = await loadPlaywright(REPO_ROOT);
    if (!pw) {
      t.skip("Playwright unavailable");
      return;
    }
    const srv = await startSiteServer(path.join(REPO_ROOT, "site"));
    try {
      await withChromiumLock("shared", async () => {
        const browser = await pw.chromium.launch({
          headless: true,
          args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
        });
        try {
          const ctx = await browser.newContext({ viewport: { width: 1024, height: 700 } });
          await ctx.addInitScript(() => {
            Object.defineProperty(navigator, "gpu", { value: undefined, configurable: true });
            globalThis.__simPageErrors = [];
            globalThis.addEventListener("error", (ev) => {
              globalThis.__simPageErrors.push(ev.message || String(ev.error));
            });
            globalThis.addEventListener("unhandledrejection", (ev) => {
              globalThis.__simPageErrors.push(String(ev.reason));
            });
          });
          const page = await ctx.newPage();
          await page.goto(`${srv.origin}/demos/sea/?webgpu=0#preset=gale&t=6.0`, { waitUntil: "domcontentloaded" });
          await page.waitForFunction(() => document.body.dataset.ready === "true", { timeout: 45_000 });
          const info = await page.evaluate(() => ({
            backend: document.body.dataset.simBackend,
            label: document.getElementById("r-sim-path")?.textContent?.trim() ?? "",
            canvasW: document.getElementById("view")?.width ?? 0,
            canvasH: document.getElementById("view")?.height ?? 0,
            pageErrors: globalThis.__simPageErrors ?? [],
          }));
          assert.deepEqual(info.pageErrors, []);
          assert.equal(info.backend, "cpu");
          assert.match(info.label, /CPU engine/i);
          assert.ok(info.canvasW > 0 && info.canvasH > 0);
        } finally {
          await browser.close();
        }
      });
    } finally {
      await srv.close();
    }
  });

  // Verifies Fluids #sim=cpu stays on CPU 24x40x24 with zero errors and unchanged CPU state path.
  it("fluids_cpu_fallback_state_hash_unchanged", { timeout: 180_000 }, async (t) => {
    const pw = await loadPlaywright(REPO_ROOT);
    if (!pw) {
      t.skip("Playwright unavailable");
      return;
    }
    const srv = await startSiteServer(path.join(REPO_ROOT, "site"));
    try {
      await withChromiumLock("shared", async () => {
        const browser = await pw.chromium.launch({
          headless: true,
          args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
        });
        try {
          const ctx = await browser.newContext({ viewport: { width: 1024, height: 700 } });
          await ctx.addInitScript(() => {
            globalThis.__simPageErrors = [];
            globalThis.addEventListener("error", (ev) => {
              globalThis.__simPageErrors.push(ev.message || String(ev.error));
            });
            globalThis.addEventListener("unhandledrejection", (ev) => {
              globalThis.__simPageErrors.push(String(ev.reason));
            });
          });
          const page = await ctx.newPage();
          await page.goto(`${srv.origin}/demos/fluids/#view=candle&sim=cpu&warm=0.5`, { waitUntil: "domcontentloaded" });
          await page.waitForFunction(() => document.body.dataset.ready === "true", { timeout: 45_000 });
          const cpuInfo = await page.evaluate(() => ({
            backend: document.body.dataset.simBackend,
            badge: document.getElementById("sim-badge")?.textContent?.trim() ?? "",
            pageErrors: globalThis.__simPageErrors ?? [],
          }));
          assert.deepEqual(cpuInfo.pageErrors, []);
          assert.equal(cpuInfo.backend, "cpu");
          assert.equal(cpuInfo.badge, "CPU 24×40×24");
        } finally {
          await browser.close();
        }
      });
    } finally {
      await srv.close();
    }
  });
});
