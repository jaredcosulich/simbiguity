// Dawn WebGPU vs CPU parity and walking stability integration tests for
// room caustics (`caustic_photons.wgsl` vs Rust `CausticMap::trace_cpu`).

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";

import { loadRender } from "../js/engines/render.js";
import { decodeCommands } from "../js/command-decode.js";
import { runInWebGPUBrowser, siteJsStaticDirs } from "../../scripts/webgpu-prototype/webgpu-harness.js";

const REPO_ROOT = path.resolve(new URL("../..", import.meta.url).pathname);
const RENDER_WASM_PATH = path.join(REPO_ROOT, "site/pkg/simbiguity_render_wasm.wasm");

let cachedRenderPromise = null;
function getRenderApi() {
  if (!cachedRenderPromise) {
    cachedRenderPromise = loadRender(fs.readFileSync(RENDER_WASM_PATH));
  }
  return cachedRenderPromise;
}

describe("room caustics WebGPU parity and walking stability", () => {
  // Target acceptance test: WebGPU caustic_photons.wgsl ratio map matches Rust CPU CausticMap at 256x256 within 0.02 mean abs diff.
  it("gpu_caustic_map_matches_cpu", async () => {
    const mod = await getRenderApi();
    const view = new mod.Flagship({ preset: "noon", mode: "room", seed: 101, probes: "lazy" });
    try {
      const traceBytes = view.packTraceScene();
      const cpu = view.causticMapCpu(256);
      assert.ok(cpu && cpu.width === 256 && cpu.height === 256, "CPU caustic map must produce 256x256");

      // Extract the exact light-space frame matrix emitted by Rust on frame 0.
      const frameWords = view.frame(320, 200);
      const buildCmd = decodeCommands(frameWords).find((c) => c.op === "buildCausticMap");
      assert.ok(buildCmd, "Noon Flagship Room frame 0 must emit BuildCausticMap");

      const routes = {
        "/scene.bin": { contentType: "application/octet-stream", body: Buffer.from(traceBytes) },
      };
      const gpuRun = await runInWebGPUBrowser(
        async (cfg) => {
          const { WebGpuCausticEngine } = await import("/js/wgpu-caustic-map.js");
          const adapter = await navigator.gpu.requestAdapter();
          if (!adapter) throw new Error("No WebGPU adapter in headless Chromium");
          const device = await adapter.requestDevice();
          const eng = await WebGpuCausticEngine.create(device);
          const sceneBuf = await (await fetch("/scene.bin")).arrayBuffer();
          eng.uploadTraceScene(sceneBuf);
          const enc = device.createCommandEncoder();
          eng.dispatch(enc, {
            resolution: cfg.resolution,
            passIndex: 0,
            totalPasses: 1,
            seed: 0,
            jitter: false,
            clear: true,
            frameMat: new Float32Array(cfg.frameMat),
          });
          device.queue.submit([enc.finish()]);
          const rgba = await eng.readbackRatioRgba();
          eng.destroy();
          device.destroy();
          // Return compact JSON array (256*256*3 = 196608 numbers)
          const rgb = new Array(cfg.resolution * cfg.resolution * 3);
          for (let i = 0, j = 0; i < rgba.length; i += 4, j += 3) {
            rgb[j + 0] = rgba[i + 0];
            rgb[j + 1] = rgba[i + 1];
            rgb[j + 2] = rgba[i + 2];
          }
          return { rgb };
        },
        { resolution: 256, frameMat: Array.from(buildCmd.frameMat) },
        {
          repoRoot: REPO_ROOT,
          staticDirs: siteJsStaticDirs(REPO_ROOT),
          routes,
          timeoutMs: 120_000,
        },
      );
      assert.equal(gpuRun.available, true, `Headless WebGPU unavailable: ${gpuRun.reason || ""}`);
      const gpuRes = gpuRun.value;

      let sumAbsDiff = 0;
      let count = 0;
      for (let i = 0, j = 0; i < cpu.floats.length; i += 4, j += 3) {
        sumAbsDiff += Math.abs(gpuRes.rgb[j + 0] - cpu.floats[i + 0]);
        sumAbsDiff += Math.abs(gpuRes.rgb[j + 1] - cpu.floats[i + 1]);
        sumAbsDiff += Math.abs(gpuRes.rgb[j + 2] - cpu.floats[i + 2]);
        count += 3;
      }
      const meanAbsDiff = sumAbsDiff / count;
      assert.ok(
        meanAbsDiff <= 0.02,
        `gpu_caustic_map_matches_cpu mean abs diff = ${meanAbsDiff.toFixed(5)} > 0.02`,
      );
    } finally {
      view.free();
    }
  });

  // Target acceptance test: walking forward with W for 120 frames at noon triggers 0 caustic map rebuilds.
  it("caustic_map_rebuilds_while_walking", async () => {
    const mod = await getRenderApi();
    const view = new mod.Flagship({ preset: "noon", mode: "room", seed: 101, probes: "lazy" });
    try {
      const frame0 = decodeCommands(view.frame(320, 200));
      const initialBuilds = frame0.filter((c) => c.op === "buildCausticMap").length;
      assert.equal(initialBuilds, 1, "initial noon frame must emit exactly one BuildCausticMap");

      let walkRebuilds = 0;
      for (let i = 0; i < 120; i++) {
        view.step(1, 0, 1 / 60);
        const cmds = decodeCommands(view.frame(320, 200));
        walkRebuilds += cmds.filter((c) => c.op === "buildCausticMap").length;
      }
      assert.equal(walkRebuilds, 0, `expected 0 rebuilds during 120-frame walk, got ${walkRebuilds}`);
    } finally {
      view.free();
    }
  });
});
