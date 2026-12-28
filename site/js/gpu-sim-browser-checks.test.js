import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  benchOcean1024,
  benchSmoke3d128,
  checkCausticsParity,
  checkOceanParity,
  checkReactionDiffusionParity,
  checkShallowWaterParity,
  checkSmoke3dParity,
  checkWildfireParity,
  fetchF32Fixture,
  relRms,
  runAllGpuSimChecks,
} from "../../scripts/gpu-sim-parity/browser-checks.js";
import {
  checkSmoke3dClosedBox,
  checkSmoke3dLaminarAndReplay,
  checkSmoke3dPlumeRise,
} from "../../scripts/gpu-sim-parity/smoke3d-check.js";

function withMockFixtures(fixtureMap, fn) {
  const origFetch = globalThis.fetch;
  globalThis.fetch = async (url) => {
    const key = String(url).replace(/^\/fixtures\//, "");
    const arr = fixtureMap[key];
    if (!arr) return { ok: false, status: 404, async arrayBuffer() { return new ArrayBuffer(0); } };
    const copy = new Float32Array(arr);
    return { ok: true, status: 200, async arrayBuffer() { return copy.buffer; } };
  };
  return Promise.resolve().then(fn).finally(() => {
    globalThis.fetch = origFetch;
  });
}

function makeMockHarness() {
  const device = { queue: { async onSubmittedWorkDone() {} } };
  const host = { lastGpuStepMs: 0.42 };
  const makeOceanSim = () => ({
    uploadInitialSpectrum() {},
    initCascadesOnGpu() {},
    stepCascade() {},
    async readSpatialDisplacement() {
      // 2x2 grid: y channel matches cpu_heights [0.5, -0.5, 1.0, -1.0] + 1e-4 offset
      return new Float32Array([
        0, 0.5001, 0, 0,
        0, -0.4999, 0, 0,
        0, 1.0001, 0, 0,
        0, -0.9999, 0, 0,
      ]);
    },
    destroy() {},
  });
  const makeSwSim = () => ({
    uploadState() {},
    step() {},
    async readState() {
      // 2x2 depths sum to 3.00003 vs initial 3.0 -> relativeMassChange = 1e-5
      return new Float32Array([
        1.00001, 0, 0, 0,
        1.00001, 0, 0, 0,
        0.50001, 0, 0, 0,
        0.5, 0, 0, 0,
      ]);
    },
    destroy() {},
  });
  const makeRdSim = () => ({
    uploadState() {},
    step() {},
    async readState() {
      return new Float32Array([
        0.8, 0.2001, 0, 1,
        0.7, 0.2501, 0, 1,
        0.9, 0.1001, 0, 1,
        0.6, 0.3001, 0, 1,
      ]);
    },
    destroy() {},
  });
  const makeWfSim = () => ({
    uploadEnvironment() {},
    step() {},
    async readState() {
      // Arrivals: two cells reached <= 80s, two unreached (1e20)
      return new Float32Array([
        0.0, 1, 35, 0,
        24.05, 1, 59, 0,
        1e20, 0, 1e20, 0,
        1e20, 0, 1e20, 0,
      ]);
    },
    destroy() {},
  });
  const makeCaSim = () => ({
    uploadHeights() {},
    stepAndEval() {},
    async readIrradiance() {
      // Green channel (index 1) holds irradiance
      return new Float32Array([
        0, 1.01, 0, 1,
        0, 0.99, 0, 1,
        0, 1.50, 0, 1,
        0, 0.50, 0, 1,
      ]);
    },
    destroy() {},
  });
  const mod = {
    GpuOceanSim: { async create() { return makeOceanSim(); } },
    GpuShallowWaterSim: { async create() { return makeSwSim(); } },
    GpuReactionDiffusionSim: { async create() { return makeRdSim(); } },
    GpuWildfireSim: { async create() { return makeWfSim(); } },
    GpuCausticsSim: { async create() { return makeCaSim(); } },
  };
  const fixtures = {
    "ocean_h0.f32": new Float32Array(16),
    "ocean_meta.f32": new Float32Array(16),
    "ocean_cpu_heights.f32": new Float32Array([0.5, -0.5, 1.0, -1.0]),
    "sw_init.f32": new Float32Array([1, 0, 0, 0, 1, 0, 0, 0, 0.5, 0, 0, 0, 0.5, 0, 0, 0]),
    "sw_cpu_depth.f32": new Float32Array([1.0, 1.0, 0.5, 0.5]),
    "rd_init.f32": new Float32Array(16),
    "rd_cpu_v.f32": new Float32Array([0.2, 0.25, 0.1, 0.3]),
    "wf_spread_env.f32": new Float32Array(16),
    "wf_terrain_env.f32": new Float32Array(16),
    "wf_state_init.f32": new Float32Array(16),
    "wf_cpu_arrival.f32": new Float32Array([0.0, 24.0, 1e20, 1e20]),
    "caustics_heights.f32": new Float32Array(4),
    "caustics_cpu_irrad.f32": new Float32Array([1.0, 1.0, 1.5, 0.5]),
  };
  const manifest = {
    ocean: { n: 2, steps: 200, dt: 1 / 60, patchSize: 180, choppiness: 1.1, foamThreshold: 0.6 },
    shallowWater: { width: 2, height: 2, dx: 2.0, dt: 0.02, steps: 10, manningN: 0.03 },
    reactionDiffusion: { width: 2, height: 2, steps: 10, dt: 0.02, invDx2: 1, invDy2: 1, dU: 0.16, dV: 0.08, feed: 0.028, kill: 0.062 },
    wildfire: { width: 2, height: 2, cellSizeM: 6.0, elapsedS: 80.0, relaxIters: 4 },
    caustics: { width: 2, height: 2, cellSize: 0.02, depth: 1.0, sunDir: [0, 1, 0], nWater: 1.335 },
  };
  return { mod, host, device, fixtures, manifest };
}

describe("gpu-sim-parity browser-checks", () => {
  // Decodes little-endian Float32Array fixtures and rejects HTTP error responses.
  it("fetches binary float32 fixtures and rejects missing paths", async () => {
    const sample = new Float32Array([1.25, -3.5, 42.0]);
    await withMockFixtures({ "sample.f32": sample }, async () => {
      const got = await fetchF32Fixture("sample.f32");
      assert.deepEqual(Array.from(got), [1.25, -3.5, 42.0]);
      await assert.rejects(() => fetchF32Fixture("missing.f32"), /HTTP 404/);
    });
  });

  // Exercises each individual engine parity checker, the 1024 benchmark helper, and runAllGpuSimChecks.
  it("computes parity metrics across all five engines and aggregates results", async () => {
    const { mod, host, device, fixtures, manifest } = makeMockHarness();
    const zeroErr = relRms([2.0, 4.0], [2.0, 4.0]);
    assert.equal(zeroErr.relRms, 0);

    await withMockFixtures(fixtures, async () => {
      const oc = await checkOceanParity(mod, host, device, manifest.ocean);
      assert.equal(oc.steps, 200);
      assert.ok(oc.relRms > 0 && oc.relRms < 1e-3);

      const softBench = await benchOcean1024(mod, host, device, true);
      assert.equal(softBench.resolution, 1024);
      assert.equal(softBench.iterations, 2);
      assert.equal(softBench.gpuTimestampMs, 0.42);
      assert.equal(softBench.software, true);

      const hwBench = await benchOcean1024(mod, host, device, false);
      assert.equal(hwBench.iterations, 8);
      assert.equal(hwBench.software, false);

      const sw = await checkShallowWaterParity(mod, host, device, manifest.shallowWater);
      assert.equal(sw.initialMass, 12.0);
      assert.ok(Math.abs(sw.relativeMassChange - 1e-5) < 1e-6);

      const rd = await checkReactionDiffusionParity(mod, host, device, manifest.reactionDiffusion);
      assert.equal(rd.steps, 10);
      assert.ok(rd.relRms > 0 && rd.relRms < 1e-3);

      const wf = await checkWildfireParity(mod, host, device, manifest.wildfire);
      assert.equal(wf.gpuBurned, 2);
      assert.equal(wf.cpuBurned, 2);
      assert.equal(wf.reachedCompared, 2);
      assert.ok(wf.relRms > 0 && wf.relRms < 1e-2);

      const ca = await checkCausticsParity(mod, host, device, manifest.caustics);
      assert.ok(ca.relEnergyErr < 1e-6);
      assert.ok(ca.relRms > 0 && ca.relRms < 0.02);

      const allNoBench = await runAllGpuSimChecks(mod, host, device, manifest, {
        includeBench1024: false,
        software: true,
      });
      assert.equal(allNoBench.ocean1024, undefined);
      assert.equal(allNoBench.benchSkipped, undefined);
      assert.equal(allNoBench.wildfire.gpuBurned, 2);

      const allSoftSkipped = await runAllGpuSimChecks(mod, host, device, manifest, {
        includeBench1024: true,
        software: true,
      });
      assert.equal(allSoftSkipped.ocean1024, undefined);
      assert.equal(allSoftSkipped.benchSkipped, "software adapter");
      assert.ok(allSoftSkipped.ocean.relRms < 1e-3);
      assert.ok(allSoftSkipped.shallowWater.relativeMassChange < 1e-4);

      const allHardwareBench = await runAllGpuSimChecks(mod, host, device, manifest, {
        includeBench1024: true,
        software: false,
      });
      assert.equal(allHardwareBench.ocean1024.resolution, 1024);
      assert.equal(allHardwareBench.ocean1024.software, false);
      assert.equal(allHardwareBench.benchSkipped, undefined);
    });
  });

  // Verifies smoke3d sub-checks and benchSmoke3d128 skip the 128-wide volume on software runs and run it on hardware.
  it("runs smoke3d parity sub-checks and skips 128-wide benchmark when includeBench is false", async () => {
    const makeSmokeMock = () => {
      const state = { createdParams: [], destroyed: [], stepped: [] };
      const device = { queue: { async onSubmittedWorkDone() {} } };
      const host = {};
      const mod = {
        GpuSmoke3dSim: {
          async create(_host, { params }) {
            const tag = params[0];
            state.createdParams.push(tag);
            let statsCalls = 0;
            return {
              nx: tag === 128 ? 128 : 24,
              ny: tag === 128 ? 213 : 40,
              nz: tag === 128 ? 128 : 24,
              step(n, opts) {
                state.stepped.push({ tag, n, opts });
              },
              resetFields() {},
              async readSmoke() {
                return new Float32Array([1.0, 2.0, 3.0, 4.0]);
              },
              async readStats() {
                statsCalls += 1;
                if (tag === 128) return { divergence: 4.5e-4, smoke: 10, centroidY: 0.5 };
                if (tag === 64) return { divergence: 2.0e-3, smoke: 10, centroidY: 0.51 };
                if (tag === 2) return { divergence: 0, smoke: statsCalls === 1 ? 10.0 : 9.999, centroidY: 0.5 };
                return { divergence: 2.4e-4, smoke: 10, centroidY: 0.5 };
              },
              lastGpuStepMs() {
                return 3.2;
              },
              destroy() {
                state.destroyed.push(tag);
              },
            };
          },
        },
      };
      return { mod, host, device, state };
    };
    const mock = makeSmokeMock();
    const { mod, host, device } = mock;
    const smokeFixtures = {
      "smoke3d_candle24_params.f32": new Float32Array([24]),
      "smoke3d_candle24_cpu_smoke.f32": new Float32Array([1.0, 2.0, 3.0, 4.0]),
      "smoke3d_closed_params.f32": new Float32Array([2]),
      "smoke3d_candle64_params.f32": new Float32Array([64]),
      "smoke3d_candle128_params.f32": new Float32Array([128]),
    };
    const s3 = {
      laminarSteps: 15,
      replaySteps: 300,
      closedPuffSteps: 30,
      closedHoldSteps: 300,
      plumeSteps: 60,
      cpu64CentroidY: 0.5,
    };

    await withMockFixtures(smokeFixtures, async () => {
      const lam = await checkSmoke3dLaminarAndReplay(mod, host, device, s3, {
        fetchF32Fixture,
        relRms,
      });
      assert.equal(lam.laminar.relRms, 0);
      assert.equal(lam.replayDiffBytes, 0);
      assert.equal(lam.candle24Divergence, 2.4e-4);

      const closed = await checkSmoke3dClosedBox(mod, host, device, s3, { fetchF32Fixture });
      assert.equal(closed.closedInitSmoke, 10.0);
      assert.ok(closed.closedBoxRelDrift < 1e-3);

      const plume = await checkSmoke3dPlumeRise(mod, host, device, s3, { fetchF32Fixture });
      assert.ok(Math.abs(plume.plumeRiseRelErr - 0.02) < 1e-6);

      mock.state.createdParams.length = 0;
      mock.state.destroyed.length = 0;
      const skipped = await checkSmoke3dParity(mod, host, device, s3, {
        includeBench: false,
        software: true,
      });
      assert.equal(skipped.smoke3d128, null);
      assert.equal(skipped.smoke3d.maxDivergence, 2.4e-4);
      assert.ok(!mock.state.createdParams.includes(128), "128-wide sim must not be allocated when includeBench is false");
      assert.deepEqual(mock.state.destroyed, [24, 2, 64]);

      mock.state.createdParams.length = 0;
      mock.state.stepped.length = 0;
      const hw = await checkSmoke3dParity(mod, host, device, s3, {
        includeBench: true,
        software: false,
      });
      assert.deepEqual(hw.smoke3d128.dims, [128, 213, 128]);
      assert.equal(hw.smoke3d128.steps, 300);
      assert.equal(hw.smoke3d128.gpuTimestampMs, 3.2);
      assert.equal(hw.smoke3d.maxDivergence, 4.5e-4);
      assert.ok(mock.state.createdParams.includes(128));

      const softBench = await benchSmoke3d128(mod, host, device, { software: true });
      assert.equal(softBench.smoke3d128.steps, 4);
      assert.equal(softBench.smoke3d128.software, true);
    });
  });
});
