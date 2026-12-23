import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  awaitExecutorIdle,
  describeRendererBackend,
  exposeRendererBackend,
  isSoftwareExecutor,
  parseRendererOverride,
  pickExecutor,
  prewarmProgram,
} from "./renderer-select.js";
import {
  awaitExecutorIdle as bridgeAwaitExecutorIdle,
  pickExecutor as bridgePickExecutor,
  prewarmProgram as bridgePrewarmProgram,
} from "./engines/bridge.js";

function makeFakeDoc() {
  const el = { textContent: "" };
  return {
    body: { dataset: {} },
    el,
    getElementById(id) {
      return id === "r-renderer" ? el : null;
    },
  };
}

describe("parseRendererOverride", () => {
  // Verifies empty and unrelated search strings leave backend selection in auto mode.
  it("returns auto for empty or unrelated query strings", () => {
    assert.equal(parseRendererOverride(""), "auto");
    assert.equal(parseRendererOverride("?preset=noon&simd=0"), "auto");
  });

  // Verifies ?webgpu=0 and ?renderer=webgl2 force the WebGL2 fallback backend.
  it("forces webgl2 on webgpu=0 or renderer=webgl2", () => {
    assert.equal(parseRendererOverride("?webgpu=0"), "webgl2");
    assert.equal(parseRendererOverride("webgpu=false"), "webgl2");
    assert.equal(parseRendererOverride("?renderer=webgl2"), "webgl2");
    assert.equal(parseRendererOverride("?renderer=webgl"), "webgl2");
  });

  // Verifies ?webgpu=1 and ?renderer=webgpu request the WebGPU backend.
  it("forces webgpu on webgpu=1 or renderer=webgpu", () => {
    assert.equal(parseRendererOverride("?webgpu=1"), "webgpu");
    assert.equal(parseRendererOverride("?webgpu=true"), "webgpu");
    assert.equal(parseRendererOverride("?renderer=webgpu"), "webgpu");
  });
});

describe("isSoftwareExecutor", () => {
  // Verifies software fallback detection for WebGPU fallback adapters and WebGL2 SwiftShader contexts.
  it("detects software WebGPU adapters and WebGL2 SwiftShader contexts", () => {
    assert.equal(isSoftwareExecutor(null), false);
    assert.equal(
      isSoftwareExecutor({ backend: "webgpu", adapterInfo: { isFallbackAdapter: true } }),
      true,
    );
    assert.equal(
      isSoftwareExecutor({
        backend: "webgpu",
        adapterInfo: { isFallbackAdapter: false, vendor: "apple", architecture: "metal-3" },
      }),
      false,
    );
    const swiftGl = {
      RENDERER: 0x1f01,
      getExtension: () => null,
      getParameter: () => "ANGLE (Google, SwiftShader Device)",
    };
    assert.equal(isSoftwareExecutor({ backend: "webgl2", gl: swiftGl }), true);
    assert.equal(isSoftwareExecutor(swiftGl), true);
  });
});

describe("describeRendererBackend and exposeRendererBackend", () => {
  // Verifies describeRendererBackend formats labels for hardware and software WebGPU and WebGL2 backends.
  it("formats readable labels and detail strings for each backend", () => {
    const hwGpu = describeRendererBackend({
      backend: "webgpu",
      adapterInfo: { vendor: "apple", architecture: "m2", isFallbackAdapter: false },
    });
    assert.equal(hwGpu.backend, "webgpu");
    assert.equal(hwGpu.label, "WebGPU");
    assert.equal(hwGpu.software, false);
    assert.match(hwGpu.detail, /apple/);

    const swGpu = describeRendererBackend({
      backend: "webgpu",
      adapterInfo: { vendor: "google", architecture: "swiftshader", isFallbackAdapter: true },
    });
    assert.equal(swGpu.label, "WebGPU (software)");
    assert.equal(swGpu.software, true);

    const hwGl = describeRendererBackend({
      backend: "webgl2",
      gl: { RENDERER: 1, getExtension: () => null, getParameter: () => "RTX 3060" },
    });
    assert.equal(hwGl.backend, "webgl2");
    assert.equal(hwGl.label, "WebGL2");
    assert.equal(hwGl.detail, "RTX 3060");
  });

  // Verifies exposeRendererBackend writes body dataset attributes and updates the renderer readout element.
  it("exposes backend metadata on document body and renderer readout element", () => {
    const doc = makeFakeDoc();
    const info = exposeRendererBackend(doc, {
      backend: "webgpu",
      adapterInfo: { vendor: "nvidia", isFallbackAdapter: false },
    });
    assert.equal(info.backend, "webgpu");
    assert.equal(doc.body.dataset.renderer, "webgpu");
    assert.equal(doc.body.dataset.rendererLabel, "WebGPU");
    assert.equal(doc.el.textContent, "WebGPU");
  });
});

describe("pickExecutor", () => {
  // Verifies bridge.js re-exports the exact pickExecutor function.
  it("is re-exported from engines bridge module", () => {
    assert.equal(bridgePickExecutor, pickExecutor);
  });

  // Verifies WebGPU is chosen when navigator.gpu yields an adapter and device without touching webgl2 context.
  it("picks WebGPU when adapter and device succeed and exposes backend on document", async () => {
    const canvas = {
      getContext(kind) {
        if (kind === "webgl2") throw new Error("unexpected webgl2 context acquisition");
        return { kind };
      },
    };
    const fakeDevice = { fake: true };
    const fakeAdapter = {
      info: { vendor: "apple", isFallbackAdapter: false },
      features: new Set(["timestamp-query"]),
      async requestDevice(desc) {
        assert.deepEqual(desc, { requiredFeatures: ["timestamp-query"] });
        return fakeDevice;
      },
    };
    const doc = makeFakeDoc();
    const exec = await pickExecutor(canvas, {
      search: "",
      document: doc,
      gpu: { async requestAdapter() { return fakeAdapter; } },
      loadWebGPU: async () => ({
        WebGPUExecutor: {
          async create(c, a, d) {
            return {
              canvas: c,
              context: c.getContext("webgpu"),
              adapter: a,
              device: d,
              adapterInfo: a.info,
              backend: "webgpu",
            };
          },
        },
      }),
      loadWebGL2: async () => {
        throw new Error("should not load WebGL2 when WebGPU succeeds");
      },
    });
    assert.equal(exec.backend, "webgpu");
    assert.equal(exec.context.kind, "webgpu");
    assert.equal(doc.body.dataset.renderer, "webgpu");
    assert.equal(doc.el.textContent, "WebGPU");
  });

  // Verifies webgpu_fallback_when_unavailable falls back cleanly to WebGL2 when navigator.gpu is absent or adapter is null.
  it("falls back to WebGL2 when WebGPU is unavailable or disabled by URL", async () => {
    const canvas = {
      getContext(kind, attrs) {
        return { kind, attrs, RENDERER: 1, getExtension: () => null, getParameter: () => "MockGL" };
      },
    };
    const loadWebGL2 = async () => ({
      WebGL2Executor: {
        async create(gl) {
          return { gl };
        },
      },
    });
    const doc1 = makeFakeDoc();
    const execMissing = await pickExecutor(canvas, {
      search: "",
      gpu: null,
      document: doc1,
      loadWebGL2,
    });
    assert.equal(execMissing.backend, "webgl2");
    assert.equal(doc1.body.dataset.renderer, "webgl2");
    assert.equal(doc1.el.textContent, "WebGL2");

    const doc2 = makeFakeDoc();
    const execNullAdapter = await pickExecutor(canvas, {
      search: "",
      gpu: { async requestAdapter() { return null; } },
      document: doc2,
      loadWebGL2,
    });
    assert.equal(execNullAdapter.backend, "webgl2");

    let gpuProbed = false;
    const execOverride = await pickExecutor(canvas, {
      search: "?webgpu=0",
      gpu: {
        async requestAdapter() {
          gpuProbed = true;
          return {};
        },
      },
      document: makeFakeDoc(),
      loadWebGL2,
    });
    assert.equal(execOverride.backend, "webgl2");
    assert.equal(gpuProbed, false);
  });

  // Verifies pickExecutor falls back to WebGL2 if WebGPU initialization throws and respects floatTargets=false.
  it("falls back cleanly to WebGL2 on WebGPU init failure or floatTargets false", async () => {
    const canvas = {
      getContext() {
        return { RENDERER: 1, getExtension: () => null, getParameter: () => "MockGL" };
      },
    };
    const loadWebGL2 = async () => ({
      WebGL2Executor: {
        async create(gl, opts) {
          return { gl, floatTargets: opts.floatTargets };
        },
      },
    });
    const execRecover = await pickExecutor(canvas, {
      search: "",
      gpu: {
        async requestAdapter() {
          return {
            async requestDevice() {
              throw new Error("device creation refused");
            },
          };
        },
      },
      document: makeFakeDoc(),
      loadWebGL2,
    });
    assert.equal(execRecover.backend, "webgl2");

    const execNoFloat = await pickExecutor(canvas, {
      search: "?webgpu=1",
      floatTargets: false,
      gpu: {
        async requestAdapter() {
          throw new Error("must not probe gpu when floatTargets is false");
        },
      },
      document: makeFakeDoc(),
      loadWebGL2,
    });
    assert.equal(execNoFloat.backend, "webgl2");
    assert.equal(execNoFloat.floatTargets, false);
  });

  // Verifies software WebGPU adapters fall back to WebGL2 by default unless ?webgpu=1 explicitly allows fallback.
  it("rejects software WebGPU adapters in auto mode and allows them when webgpu override is set", async () => {
    const swAdapter = {
      info: { vendor: "google", architecture: "swiftshader", isFallbackAdapter: true },
      features: new Set(),
      async requestDevice() { return { fake: true }; },
    };
    const canvas = {
      getContext(kind) {
        return { kind, RENDERER: 1, getExtension: () => null, getParameter: () => "MockGL" };
      },
    };
    const loadWebGL2 = async () => ({ WebGL2Executor: { async create(gl) { return { gl }; } } });
    const loadWebGPU = async () => ({
      WebGPUExecutor: {
        async create(c, a, d) {
          return { canvas: c, adapter: a, device: d, adapterInfo: a.info, backend: "webgpu" };
        },
      },
    });
    const gpu = { async requestAdapter() { return swAdapter; } };

    const autoExec = await pickExecutor(canvas, {
      search: "",
      gpu,
      document: makeFakeDoc(),
      loadWebGPU,
      loadWebGL2,
    });
    assert.equal(autoExec.backend, "webgl2");

    const forcedExec = await pickExecutor(canvas, {
      search: "?webgpu=1",
      gpu,
      document: makeFakeDoc(),
      loadWebGPU,
      loadWebGL2,
    });
    assert.equal(forcedExec.backend, "webgpu");
  });

  // Verifies ?record wraps the returned executor in a recording proxy and publishes __simbiguityLastExecutor.
  it("wraps executor with recorder proxy when record query flag is set", async () => {
    const prevLast = globalThis.__simbiguityLastExecutor;
    try {
      const canvas = {
        getContext() {
          return { canvas: { width: 160, height: 100 }, RENDERER: 1, getExtension: () => null, getParameter: () => "MockGL" };
        },
      };
      const exec = await pickExecutor(canvas, {
        search: "?webgpu=0&record",
        gpu: null,
        document: makeFakeDoc(),
        loadWebGL2: async () => ({
          WebGL2Executor: {
            async create(gl) {
              return { gl, execute: () => {}, supportedCompressedFormats: () => ({ bc3: true, etc2: true, astc: true }) };
            },
          },
        }),
      });
      assert.equal(typeof exec.getRecording, "function");
      assert.deepEqual(exec.supportedCompressedFormats(), { bc3: false, etc2: false, astc: false });
      assert.equal(globalThis.__simbiguityLastExecutor, exec);
    } finally {
      globalThis.__simbiguityLastExecutor = prevLast;
    }
  });
});

describe("awaitExecutorIdle", () => {
  // Verifies await_executor_idle_resolves_on_both_backends on WebGPU queue work done, WebGL2 fence, timeout, and fallback.
  it("await_executor_idle_resolves_on_both_backends", async () => {
    assert.equal(bridgeAwaitExecutorIdle, awaitExecutorIdle);
    assert.equal(await awaitExecutorIdle(null), "fallback");
    assert.equal(await awaitExecutorIdle({ backend: "webgpu" }), "fallback");

    // WebGPU path: resolves when onSubmittedWorkDone finishes.
    let resolveGpu = null;
    const gpuExec = {
      backend: "webgpu",
      device: {
        queue: {
          onSubmittedWorkDone() {
            return new Promise((r) => { resolveGpu = r; });
          },
        },
      },
    };
    const gpuWait = awaitExecutorIdle(gpuExec, { timeoutMs: 2000 });
    resolveGpu();
    assert.equal(await gpuWait, "signaled");

    // WebGPU timeout path: resolves with timeout when queue stalls.
    const stalledGpu = {
      backend: "webgpu",
      device: { queue: { onSubmittedWorkDone: () => new Promise(() => {}) } },
    };
    assert.equal(await awaitExecutorIdle(stalledGpu, { timeoutMs: 15 }), "timeout");

    // WebGL2 path: delegates to flushAndAwaitFence on exec.gl.
    const fakeGl = {
      SYNC_GPU_COMMANDS_COMPLETE: 0x9117,
      SYNC_FLUSH_COMMANDS_BIT: 1,
      ALREADY_SIGNALED: 0x911a,
      CONDITION_SATISFIED: 0x911c,
      TIMEOUT_EXPIRED: 0x911b,
      WAIT_FAILED: 0x911d,
      fenceSync: () => ({}),
      flush: () => {},
      deleteSync: () => {},
      clientWaitSync: () => 0x911a,
    };
    const glStatus = await awaitExecutorIdle({ backend: "webgl2", gl: fakeGl }, { timeoutMs: 500, pollMs: 5 });
    assert.equal(glStatus, "signaled");
  });
});

describe("prewarmProgram", () => {
  // Verifies prewarm_program_is_safe_on_both_backends calls getProgram on WebGL2 and prewarmPipelines once on WebGPU.
  it("prewarm_program_is_safe_on_both_backends", () => {
    assert.equal(bridgePrewarmProgram, prewarmProgram);
    assert.equal(prewarmProgram(null, 22), null);

    let getProgramCount = 0;
    const glExec = {
      backend: "webgl2",
      getProgram: (id) => {
        getProgramCount += 1;
        return `prog-${id}-${getProgramCount}`;
      },
    };
    assert.equal(prewarmProgram(glExec, 22), "prog-22-1");
    assert.equal(prewarmProgram(glExec, 29), "prog-29-2");
    assert.equal(getProgramCount, 2);

    let prewarmCalls = 0;
    const gpuExec = { backend: "webgpu", prewarmPipelines: () => { prewarmCalls += 1; return "ok"; } };
    assert.equal(prewarmProgram(gpuExec, 22), "ok");
    assert.equal(prewarmProgram(gpuExec, 29), null);
    assert.equal(prewarmCalls, 1);

    // WebGPU executor without prewarmPipelines never throws.
    assert.equal(prewarmProgram({ backend: "webgpu" }, 22), null);
  });
});
