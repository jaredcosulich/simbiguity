// Unit tests for site/js/early-start.js: pure startup planning, SIMD/scalar
// fallback, WebGPU vs WebGL2 shader gating, URL overrides, take-once promise
// hand-off, and browser startup execution.

import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";

import {
  clearEarlyStart,
  compileEarlyWasm,
  earlyStartPlan,
  runEarlyStart,
  setEarlyModule,
  setEarlyText,
  takeEarlyModule,
  takeEarlyText,
} from "./early-start.js";

const SAMPLE_MANIFEST = {
  wasm: ["../../pkg/simbiguity_glaciers_wasm.wasm", "../../pkg/simbiguity_glaciers_wasm.wasm"],
  executor: "auto",
  shaders: ["sky.vert", "sky.frag", "sky.vert"],
  graphs: {
    webgpu: ["../../js/webgpu-executor.js", "../../js/wgpu-pipeline-prewarm.js"],
    webgl2: ["../../js/webgl2-executor.js", "../../js/webgl2-programs.js"],
  },
};

afterEach(() => {
  clearEarlyStart();
});

describe("earlyStartPlan", () => {
  // Deduplicates WASM entries and picks the sibling .simd.wasm with scalar fallback when SIMD is enabled, or scalar only when SIMD is off.
  it("early_start_plan_compiles_each_wasm_once_with_simd_choice", () => {
    const withSimd = earlyStartPlan(SAMPLE_MANIFEST, { simd: true, gpu: false, search: "" });
    assert.equal(withSimd.enabled, true);
    assert.equal(withSimd.wasm.length, 1);
    assert.deepEqual(withSimd.wasm[0], {
      key: "../../pkg/simbiguity_glaciers_wasm.wasm",
      url: "../../pkg/simbiguity_glaciers_wasm.simd.wasm",
      fallback: "../../pkg/simbiguity_glaciers_wasm.wasm",
    });

    const scalarOnly = earlyStartPlan(SAMPLE_MANIFEST, { simd: false, gpu: false, search: "" });
    assert.equal(scalarOnly.wasm.length, 1);
    assert.deepEqual(scalarOnly.wasm[0], {
      key: "../../pkg/simbiguity_glaciers_wasm.wasm",
      url: "../../pkg/simbiguity_glaciers_wasm.wasm",
      fallback: null,
    });
  });

  // Acceptance invariant early_start_plan_skips_glsl_when_webgpu_is_chosen: plans zero GLSL shader fetches and only the WebGPU module graph when WebGPU is selected.
  it("early_start_plan_skips_glsl_when_webgpu_is_chosen", () => {
    const gpuPlan = earlyStartPlan(SAMPLE_MANIFEST, { simd: true, gpu: true, search: "" });
    assert.equal(gpuPlan.executor, "webgpu");
    assert.equal(gpuPlan.shaders.length, 0);
    assert.deepEqual(gpuPlan.shaders, []);
    assert.deepEqual(gpuPlan.modulepreloads, SAMPLE_MANIFEST.graphs.webgpu);

    const glPlan = earlyStartPlan(SAMPLE_MANIFEST, { simd: true, gpu: false, search: "" });
    assert.equal(glPlan.executor, "webgl2");
    assert.deepEqual(glPlan.shaders, ["sky.vert", "sky.frag"]);
    assert.deepEqual(glPlan.modulepreloads, SAMPLE_MANIFEST.graphs.webgl2);
  });

  // Honours ?renderer=webgl2, ?renderer=webgpu, ?webgpu=0, and ?early=0 query overrides as well as explicit webgl2 and none executors.
  it("early_start_plan_honours_renderer_and_early_overrides", () => {
    const forcedGl = earlyStartPlan(SAMPLE_MANIFEST, { simd: true, gpu: true, search: "?renderer=webgl2" });
    assert.equal(forcedGl.executor, "webgl2");
    assert.deepEqual(forcedGl.shaders, ["sky.vert", "sky.frag"]);

    const forcedGpu = earlyStartPlan(SAMPLE_MANIFEST, { simd: true, gpu: false, search: "?renderer=webgpu" });
    assert.equal(forcedGpu.executor, "webgpu");
    assert.equal(forcedGpu.shaders.length, 0);

    const legacyWebgpuOff = earlyStartPlan(SAMPLE_MANIFEST, { simd: true, gpu: true, search: "?webgpu=0" });
    assert.equal(legacyWebgpuOff.executor, "webgl2");

    const disabled = earlyStartPlan(SAMPLE_MANIFEST, { simd: true, gpu: true, search: "?early=0" });
    assert.equal(disabled.enabled, false);
    assert.equal(disabled.wasm.length, 0);
    assert.equal(disabled.shaders.length, 0);
    assert.equal(disabled.modulepreloads.length, 0);

    const fixedGl = earlyStartPlan({ ...SAMPLE_MANIFEST, executor: "webgl2" }, { simd: true, gpu: true, search: "" });
    assert.equal(fixedGl.executor, "webgl2");
    assert.equal(fixedGl.shaders.length, 2);

    const noneExec = earlyStartPlan({ ...SAMPLE_MANIFEST, executor: "none" }, { simd: true, gpu: true, search: "" });
    assert.equal(noneExec.executor, null);
    assert.equal(noneExec.shaders.length, 0);
    assert.equal(noneExec.modulepreloads.length, 0);
  });
});

describe("takeEarlyModule and takeEarlyText", () => {
  // Resolves relative and URL inputs against the same normalized key and deletes the promise on first take so a second consumer gets null.
  it("take_early_module_is_take_once_and_url_normalised", async () => {
    const base = "https://example.test/site/demos/glaciers/index.html";
    const fakeModule = { tag: "compiled-wasm" };
    const promise = Promise.resolve(fakeModule);

    setEarlyModule("../../pkg/simbiguity_glaciers_wasm.wasm", promise, base);
    const taken = takeEarlyModule(
      new URL("https://example.test/site/pkg/simbiguity_glaciers_wasm.wasm"),
      base,
    );
    assert.equal(taken, promise);
    assert.equal(await taken, fakeModule);
    assert.equal(takeEarlyModule("../../pkg/simbiguity_glaciers_wasm.wasm", base), null);

    const shaderPromise = Promise.resolve("void main() {}");
    setEarlyText("https://example.test/site/js/shaders/sky.vert", shaderPromise, base);
    const takenText = takeEarlyText("../../js/shaders/sky.vert", base);
    assert.equal(takenText, shaderPromise);
    assert.equal(await takenText, "void main() {}");
    assert.equal(takeEarlyText("../../js/shaders/sky.vert", base), null);
  });
});

describe("compileEarlyWasm and runEarlyStart", () => {
  // Falls back from missing .simd.wasm to scalar .wasm, and falls back from compileStreaming failure to arrayBuffer compilation.
  it("early_compile_falls_back_to_scalar_when_simd_missing", async () => {
    const requestedUrls = [];
    const fakeFetch = async (url) => {
      requestedUrls.push(url);
      if (url.endsWith(".simd.wasm")) {
        return { ok: false, status: 404 };
      }
      return {
        ok: true,
        status: 200,
        clone() { return this; },
        async arrayBuffer() { return new Uint8Array([0, 97, 115, 109]).buffer; },
      };
    };

    const mod = await compileEarlyWasm(
      {
        key: "https://example.test/pkg/a.wasm",
        url: "https://example.test/pkg/a.simd.wasm",
        fallback: "https://example.test/pkg/a.wasm",
      },
      {
        fetch: fakeFetch,
        compileStreaming: async () => {
          throw new TypeError("bad MIME");
        },
        compileBytes: async (buf) => ({
          compiled: "scalar",
          byteLength: buf.byteLength,
          attempts: requestedUrls.slice(),
        }),
      },
    );
    assert.equal(mod.compiled, "scalar");
    assert.equal(mod.byteLength, 4);
    assert.deepEqual(mod.attempts, [
      "https://example.test/pkg/a.simd.wasm",
      "https://example.test/pkg/a.wasm",
    ]);
  });

  // Runs the full browser startup sequence: injects executor modulepreloads, caches early WASM and shader promises, and honours ?early=0 no-op.
  it("runEarlyStart wires modulepreloads WASM compile and shader prefetches", async () => {
    const appended = [];
    const fakeDoc = {
      head: { appendChild: (el) => appended.push(el) },
      createElement: (tag) => ({ tag, rel: "", href: "" }),
    };
    const fetched = [];
    const fakeFetch = async (url) => {
      fetched.push(String(url));
      if (String(url).endsWith(".wasm")) {
        return {
          ok: true,
          status: 200,
          clone() { return this; },
          async arrayBuffer() { return new ArrayBuffer(8); },
        };
      }
      return { ok: true, status: 200, async text() { return `// ${url}`; } };
    };

    const base = "https://example.test/site/demos/glaciers/index.html";
    const shaderBase = "https://example.test/site/js/early-start.js";
    const plan = runEarlyStart(SAMPLE_MANIFEST, {
      simd: true,
      gpu: false,
      search: "",
      base,
      shaderBase,
      document: fakeDoc,
      fetch: fakeFetch,
      compileStreaming: async () => ({ streamCompiled: true }),
    });

    assert.equal(plan.enabled, true);
    assert.equal(appended.length, 2);
    assert.deepEqual(
      appended.map((el) => [el.rel, el.href]),
      [
        ["modulepreload", "../../js/webgl2-executor.js"],
        ["modulepreload", "../../js/webgl2-programs.js"],
      ],
    );

    const mod = await takeEarlyModule("../../pkg/simbiguity_glaciers_wasm.wasm", base);
    assert.deepEqual(mod, { streamCompiled: true });
    const vert = await takeEarlyText("https://example.test/site/js/shaders/sky.vert", base);
    assert.match(vert, /sky\.vert/);
    assert.ok(fetched.some((u) => u.endsWith("simbiguity_glaciers_wasm.simd.wasm")));

    const disabledPlan = runEarlyStart(SAMPLE_MANIFEST, { search: "?early=0", document: fakeDoc, fetch: fakeFetch });
    assert.equal(disabledPlan.enabled, false);
  });
});
