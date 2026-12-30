import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import { loadRender } from "../../js/engines/render.js";
import { WebGPUExecutor, parsePipelineKey } from "../../js/webgpu-executor.js";
import {
  AIR_WGSL_SHADERS,
  airDeferredGlPrograms,
  airDeferredPrewarmKeys,
  airExecutorOptions,
  airInitialGlPrograms,
  airPrewarmKeys,
  createBootTimer,
  scheduleDeferredPrewarm,
} from "./startup.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const RENDER_WASM_PATH = path.join(REPO_ROOT, "site/pkg/simbiguity_render_wasm.wasm");

function makeMockGpuEnv() {
  globalThis.GPUBufferUsage = {
    MAP_READ: 0x0001,
    COPY_SRC: 0x0004,
    COPY_DST: 0x0008,
    INDEX: 0x0010,
    VERTEX: 0x0020,
    UNIFORM: 0x0040,
    STORAGE: 0x0080,
    QUERY_RESOLVE: 0x0200,
  };
  globalThis.GPUTextureUsage = {
    COPY_SRC: 0x01,
    COPY_DST: 0x02,
    TEXTURE_BINDING: 0x04,
    RENDER_ATTACHMENT: 0x10,
  };
  globalThis.GPUShaderStage = { VERTEX: 1, FRAGMENT: 2, COMPUTE: 4 };
  globalThis.GPUMapMode = { READ: 1, WRITE: 2 };

  const syncCreates = [];
  const device = {
    features: new Set(),
    queue: {
      writeBuffer() {},
      writeTexture() {},
      submit() {},
      async onSubmittedWorkDone() {},
    },
    createBindGroupLayout(desc) { return { kind: "bgl", desc }; },
    createPipelineLayout(desc) { return { kind: "pl", desc }; },
    createSampler(desc) { return { kind: "sampler", desc }; },
    createBuffer(desc) { return { kind: "buffer", desc, destroy() {} }; },
    createTexture(desc) {
      return {
        kind: "texture",
        desc,
        createView(vdesc) { return { kind: "view", desc, vdesc }; },
        destroy() {},
      };
    },
    createShaderModule(desc) {
      return {
        kind: "module",
        desc,
        async getCompilationInfo() { return { messages: [] }; },
      };
    },
    createRenderPipeline(desc) {
      syncCreates.push(desc.label);
      return { kind: "pipeline", sync: true, desc };
    },
    createRenderPipelineAsync(desc) {
      return Promise.resolve({ kind: "pipeline", async: true, desc });
    },
    createBindGroup(desc) { return { kind: "bg", desc }; },
    createCommandEncoder() {
      return {
        beginRenderPass() {
          return {
            setPipeline() {},
            setViewport() {},
            setBindGroup() {},
            setVertexBuffer() {},
            setIndexBuffer() {},
            draw() {},
            drawIndexed() {},
            end() {},
          };
        },
        copyTextureToTexture() {},
        finish() { return { kind: "cmdbuf" }; },
      };
    },
  };
  const context = {
    configure() {},
    getCurrentTexture() { return { createView() { return { kind: "screenView" }; } }; },
  };
  const canvas = {
    width: 640,
    height: 400,
    getContext(kind) { return kind === "webgpu" ? context : null; },
  };
  const sources = Object.fromEntries(AIR_WGSL_SHADERS.map((name) => [name, "// mock wgsl"]));
  return { device, canvas, sources, syncCreates };
}

function makeMockPerf() {
  const marks = [];
  return {
    marks,
    mark(name) { marks.push(name); },
    measure(name, start, end) {
      if (name === "nan") return { duration: Number.NaN };
      return { name, start, end, duration: 12.3456 };
    },
  };
}

function makeMockGlExec(readyPrograms = {}) {
  const compiled = [];
  return {
    backend: "webgl2",
    programs: readyPrograms,
    compiled,
    async ensureProgramAsync(id) { compiled.push(id); },
  };
}

describe("air startup helpers", () => {
  // Keeps the scoped WGSL shader list frozen, deduplicated, and covering all air room shaders including motion blur.
  it("exports frozen deduplicated scoped WGSL shader list", () => {
    assert.equal(Object.isFrozen(AIR_WGSL_SHADERS), true);
    assert.equal(AIR_WGSL_SHADERS.length, 20);
    assert.equal(new Set(AIR_WGSL_SHADERS).size, AIR_WGSL_SHADERS.length);
    for (const name of AIR_WGSL_SHADERS) {
      assert.ok(name.endsWith(".wgsl"), `expected .wgsl shader name, got ${name}`);
    }
    assert.ok(AIR_WGSL_SHADERS.includes("motion_blur.wgsl"));
    assert.ok(AIR_WGSL_SHADERS.includes("motes.wgsl"));
    assert.ok(AIR_WGSL_SHADERS.includes("air_inject.wgsl"));
    assert.ok(AIR_WGSL_SHADERS.includes("air_integrate.wgsl"));
  });

  // Computes exact parseable WebGPU pipeline keys per room, air toggle, and swapchain format.
  it("computes valid room-scoped WebGPU prewarm and deferred keys", () => {
    const sunAir = airPrewarmKeys("rgba8unorm", { room: "sunbeam", air: true });
    assert.ok(sunAir.includes("7:rgba8unorm:1:1:0:0:0:0"));
    assert.ok(sunAir.includes("12:rgba16float:4:1:2:1:0:0"));
    assert.ok(sunAir.includes("17:rgba16float:1:0:0:0:0:0"));
    assert.ok(!sunAir.includes("14:rgba16float:1:0:0:0:0:0"));

    const sunClear = airPrewarmKeys("", { room: "sunbeam", air: false });
    assert.ok(sunClear.includes("7:bgra8unorm:1:1:0:0:0:0"));
    assert.ok(!sunClear.includes("12:rgba16float:4:1:2:1:0:0"));
    assert.ok(!sunClear.includes("10:rgba16float:1:0:0:0:0:0"));

    const studyAir = airPrewarmKeys("bgra8unorm", { room: "study", air: true });
    assert.ok(studyAir.includes("14:rgba16float:1:0:0:0:0:0"));
    assert.ok(studyAir.includes("15:rgba16float:1:0:0:0:0:0"));
    assert.ok(!studyAir.includes("12:rgba16float:4:1:2:1:0:0"));

    for (const key of [...sunAir, ...sunClear, ...studyAir]) {
      assert.ok(parsePipelineKey(key), `invalid prewarm key: ${key}`);
    }

    const defSun = airDeferredPrewarmKeys({ room: "sunbeam", air: true });
    assert.ok(defSun.includes("27:rgba16float:1:0:0:0:0:0"));
    assert.ok(defSun.includes("14:rgba16float:1:0:0:0:0:0"));
    assert.ok(defSun.includes("15:rgba16float:1:0:0:0:0:0"));

    const defHallClear = airDeferredPrewarmKeys({ room: "hallway", air: false });
    assert.equal(new Set(defHallClear).size, defHallClear.length);
    assert.ok(defHallClear.includes("12:rgba16float:4:1:2:1:0:0"));
    assert.ok(defHallClear.includes("10:rgba16float:1:0:0:0:0:0"));
    for (const key of [...defSun, ...defHallClear]) {
      assert.ok(parsePipelineKey(key), `invalid deferred key: ${key}`);
    }
  });

  // Computes initial and deferred WebGL2 program lists and skips all GL shaders under noFloat.
  it("computes WebGL2 program subsets and executor options including noFloat", () => {
    assert.deepEqual(airInitialGlPrograms({ room: "sunbeam", air: true, noFloat: true }), []);
    assert.deepEqual(airDeferredGlPrograms({ room: "sunbeam", air: true, noFloat: true }), []);

    const initSun = airInitialGlPrograms({ room: "sunbeam", air: true, noFloat: false });
    assert.ok(initSun.includes(12));
    assert.ok(initSun.includes(17));
    assert.ok(initSun.includes(33));
    assert.ok(!initSun.includes(14));

    const defStudyClear = airDeferredGlPrograms({ room: "study", air: false, noFloat: false });
    assert.equal(new Set(defStudyClear).size, defStudyClear.length);
    assert.ok(defStudyClear.includes(27));
    assert.ok(defStudyClear.includes(12));
    assert.ok(defStudyClear.includes(10));

    const normalOpts = airExecutorOptions({ room: "sunbeam", air: true, noFloat: false });
    assert.equal(normalOpts.verifyShaders, false);
    assert.equal(normalOpts.wgslShaderNames, AIR_WGSL_SHADERS);
    assert.equal(typeof normalOpts.prewarmKeys, "function");
    assert.equal("floatTargets" in normalOpts, false);
    assert.equal("glShaderNames" in normalOpts, false);
    assert.ok(normalOpts.prewarmKeys("rgba8unorm").includes("7:rgba8unorm:1:1:0:0:0:0"));

    const noFloatOpts = airExecutorOptions({ room: "sunbeam", air: true, noFloat: true });
    assert.equal(noFloatOpts.floatTargets, false);
    assert.deepEqual(noFloatOpts.glShaderNames, []);
    assert.deepEqual(noFloatOpts.eagerPrograms, []);
  });

  // Records rounded performance marks and measures while tolerating missing or throwing Performance APIs.
  it("records boot phase timings and tolerates unavailable or throwing performance APIs", () => {
    const perf = makeMockPerf();
    const timer = createBootTimer(perf);
    timer.mark("air:boot-start");
    timer.mark("air:ready");
    timer.measure("air:boot-total", "air:boot-start", "air:ready");
    timer.measure("nan", "air:boot-start", "air:ready");
    assert.deepEqual(perf.marks, ["air:boot-start", "air:ready"]);
    assert.deepEqual(timer.timings, { "air:boot-total": 12.35 });

    const silent = createBootTimer(null);
    assert.doesNotThrow(() => {
      silent.mark("x");
      silent.measure("m", "x", "y");
    });
    assert.deepEqual(silent.timings, {});

    const throwing = createBootTimer({
      mark() { throw new Error("mark failed"); },
      measure() { throw new Error("measure failed"); },
    });
    assert.doesNotThrow(() => {
      throwing.mark("x");
      throwing.measure("m", "x", "y");
    });
    assert.deepEqual(throwing.timings, {});
  });

  // Schedules non-blocking deferred prewarm for WebGPU and WebGL2 executors and handles errors or missing executors cleanly.
  it("schedules deferred prewarm across WebGPU WebGL2 and edge cases", async () => {
    assert.equal(await scheduleDeferredPrewarm(null, { room: "sunbeam", air: true }), false);

    let warmedKeys = null;
    const gpuExec = {
      backend: "webgpu",
      async prewarmPipelines(keys) { warmedKeys = keys; },
    };
    assert.equal(await scheduleDeferredPrewarm(gpuExec, { room: "sunbeam", air: true }), true);
    assert.ok(Array.isArray(warmedKeys) && warmedKeys.includes("27:rgba16float:1:0:0:0:0:0"));

    const glExec = makeMockGlExec({ 14: { prog: "already-ready" } });
    assert.equal(await scheduleDeferredPrewarm(glExec, { room: "sunbeam", air: true }), true);
    assert.deepEqual(glExec.compiled, [27, 15]);
    assert.equal(await scheduleDeferredPrewarm(glExec, { room: "sunbeam", air: true, noFloat: true }), false);

    const failingGl = {
      backend: "webgl2",
      programs: {},
      async ensureProgramAsync() { throw new Error("context lost"); },
    };
    assert.equal(await scheduleDeferredPrewarm(failingGl, { room: "sunbeam", air: true }), false);
  });

  // Verifies airPrewarmKeys covers every frame-zero WebGPU pipeline across all three rooms and air toggles with zero synchronous compiles.
  it("air_prewarm_covers_frame_zero_pipelines", async () => {
    const { Air } = await loadRender(fs.readFileSync(RENDER_WASM_PATH));
    for (const room of ["sunbeam", "study", "hallway"]) {
      for (const air of [true, false]) {
        const state = { room, air, noFloat: false };
        const env = makeMockGpuEnv();
        const opts = airExecutorOptions(state);
        const exec = await WebGPUExecutor.create(
          env.canvas,
          { info: { vendor: "mock" } },
          env.device,
          { ...opts, sources: env.sources, format: "bgra8unorm" },
        );
        const view = new Air(state);
        try {
          for (const m of view.meshes()) {
            exec.uploadMesh(m.id, m.vertices, m.indices);
          }
          const words = view.frame(640, 400);
          await exec.waitForPrewarm();
          exec.execute(words);
          assert.equal(
            exec.syncPipelineCreateCount,
            0,
            `${room} air=${air} triggered sync pipeline compiles: ${env.syncCreates.join(", ")}`,
          );
        } finally {
          view.free();
          exec.destroy();
        }
      }
    }
  });
});
