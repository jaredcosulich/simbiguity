import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { loadMoisture } from "../../js/engines/moisture.js";
import { createMoistureController } from "./controller.js";
import {
  MOISTURE_DEFERRED_GL_PROGRAMS,
  MOISTURE_GL_SHADERS,
  MOISTURE_INITIAL_GL_PROGRAMS,
  MOISTURE_WGSL_SHADERS,
  createBootTimer,
  moistureDeferredPrewarmKeys,
  moistureExecutorOptions,
  moisturePrewarmKeys,
  runInitialBoot,
  scheduleDeferredPrewarm,
} from "./startup.js";
import { SCENE_SLUGS } from "./state.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");

function makeStubDoc() {
  const elements = new Map();
  return {
    body: { dataset: {} },
    getElementById(id) {
      if (!elements.has(id)) {
        elements.set(id, { id, textContent: "", value: "", hidden: false, disabled: false, classList: { toggle() {} }, dataset: {} });
      }
      return elements.get(id);
    },
    querySelectorAll() {
      return [];
    },
  };
}

describe("moisture startup shader and prewarm helpers", () => {
  // Verifies shader allowlists, prewarm keys, and executor options scope frame 0 cleanly for all moisture scenes.
  it("scopes shader lists prewarm keys and executor options for moisture frame zero", () => {
    assert.equal(MOISTURE_WGSL_SHADERS.length, 13);
    assert.equal(MOISTURE_GL_SHADERS.length, 13);
    assert.deepEqual([...MOISTURE_INITIAL_GL_PROGRAMS], [4, 5, 6, 7, 8, 9, 14, 15, 26, 32]);
    assert.deepEqual([...MOISTURE_DEFERRED_GL_PROGRAMS], [27]);

    const bgraKeys = moisturePrewarmKeys("bgra8unorm");
    const rgbaKeys = moisturePrewarmKeys("rgba8unorm");
    assert.equal(bgraKeys.length, 10);
    assert.equal(rgbaKeys.length, 10);
    assert.ok(bgraKeys.includes("7:bgra8unorm:1:1:0:0:0:0"));
    assert.ok(rgbaKeys.includes("7:rgba8unorm:1:1:0:0:0:0"));
    assert.ok(moisturePrewarmKeys("").includes("7:bgra8unorm:1:1:0:0:0:0"));
    assert.ok(!bgraKeys.includes("27:rgba16float:1:0:0:0:0:0"));
    assert.deepEqual(moistureDeferredPrewarmKeys(), ["27:rgba16float:1:0:0:0:0:0"]);

    const opts = moistureExecutorOptions();
    assert.equal(opts.verifyShaders, false);
    assert.equal(opts.wgslShaderNames, MOISTURE_WGSL_SHADERS);
    assert.equal(opts.glShaderNames, MOISTURE_GL_SHADERS);
    assert.equal(opts.eagerPrograms, MOISTURE_INITIAL_GL_PROGRAMS);
    assert.equal(opts.webglAttributes.antialias, true);
    assert.equal(opts.webglAttributes.preserveDrawingBuffer, true);
    assert.deepEqual(opts.prewarmKeys("rgba8unorm"), rgbaKeys);
  });

  // Verifies scheduleDeferredPrewarm warms deferred motion-blur pipeline on WebGPU and program 27 on WebGL2.
  it("warms deferred motion blur pipeline on WebGPU and WebGL2 and handles failures", async () => {
    assert.equal(await scheduleDeferredPrewarm(null), false);
    assert.equal(await scheduleDeferredPrewarm({ backend: "other" }), false);

    const gpuExec = {
      backend: "webgpu",
      warmed: [],
      async prewarmPipelines(keys) {
        this.warmed.push(...keys);
      },
    };
    const gpuOk = await scheduleDeferredPrewarm(gpuExec);
    assert.equal(gpuOk, true);
    assert.deepEqual(gpuExec.warmed, ["27:rgba16float:1:0:0:0:0:0"]);

    const glExec = {
      backend: "webgl2",
      programs: {},
      warmed: [],
      async ensureProgramAsync(id) {
        this.warmed.push(id);
      },
    };
    const glOk = await scheduleDeferredPrewarm(glExec);
    assert.equal(glOk, true);
    assert.deepEqual(glExec.warmed, [27]);

    const cachedGlExec = {
      backend: "webgl2",
      programs: { 27: {} },
      warmed: [],
      async ensureProgramAsync(id) {
        this.warmed.push(id);
      },
    };
    assert.equal(await scheduleDeferredPrewarm(cachedGlExec), true);
    assert.deepEqual(cachedGlExec.warmed, []);

    assert.equal(
      await scheduleDeferredPrewarm({
        backend: "webgl2",
        programs: {},
        ensureProgramAsync: async () => { throw new Error("compile failed"); },
      }),
      false,
    );
  });

  // Verifies runInitialBoot overlaps scene build, uploads, and encode with waitForPrewarm and records all boot phase measures.
  it("overlaps scene setup and encode with waitForPrewarm before executing first draw", async () => {
    const order = [];
    let releasePrewarm;
    const prewarmGate = new Promise((resolve) => { releasePrewarm = resolve; });
    const timer = createBootTimer({
      mark: (name) => order.push(`mark:${name}`),
      measure: (name) => ({ name, duration: 3.25 }),
    });

    const bootPromise = runInitialBoot({
      buildScene: () => order.push("scene"),
      uploadAssets: () => order.push("uploads"),
      syncUi: () => order.push("syncUi"),
      encodeFirstFrame: () => {
        order.push("encode");
        return new Uint32Array([42, 99]);
      },
      executeFirstFrame: (cmds) => order.push(`execute:${cmds[0]}:${cmds[1]}`),
      exec: {
        waitForPrewarm: async () => {
          order.push("wait-start");
          await prewarmGate;
          order.push("wait-end");
        },
      },
      markReady: () => order.push("ready"),
      timer,
    });

    assert.ok(order.includes("scene"));
    assert.ok(order.includes("uploads"));
    assert.ok(order.includes("encode"));
    assert.ok(order.includes("wait-start"));
    assert.equal(order.some((e) => e.startsWith("execute:")), false);
    assert.equal(order.includes("ready"), false);

    releasePrewarm();
    await bootPromise;

    assert.ok(order.indexOf("encode") < order.indexOf("wait-start"));
    assert.ok(order.indexOf("wait-end") < order.indexOf("execute:42:99"));
    assert.ok(order.indexOf("execute:42:99") < order.indexOf("ready"));
    assert.equal(timer.timings["moisture:scene"], 3.25);
    assert.equal(timer.timings["moisture:uploads"], 3.25);
    assert.equal(timer.timings["moisture:encode"], 3.25);
    assert.equal(timer.timings["moisture:prewarm-wait"], 3.25);
    assert.equal(timer.timings["moisture:execute"], 3.25);
    assert.equal(timer.timings["moisture:firstDraw"], 3.25);
    assert.equal(timer.timings["moisture:boot-total"], 3.25);
  });

  // Target acceptance test moisture_ready_only_after_first_draw: proves across all 4 scenes that 0 boots set ready before a real execute of the real scene and that uploaded textures and first-frame command words match the pre-change serial boot bit for bit.
  it("moisture_ready_only_after_first_draw", async () => {
    const wasmBytes = fs.readFileSync(
      path.join(REPO_ROOT, "site/pkg/simbiguity_moisture_wasm.wasm"),
    );
    const moisture = await loadMoisture(wasmBytes);
    let prematureReadyCount = 0;

    for (const slug of SCENE_SLUGS) {
      const doc = makeStubDoc();
      const canvas = { clientWidth: 720, clientHeight: 450, width: 0, height: 0 };
      const win = {
        devicePixelRatio: 2,
        location: { hash: `#scene=${slug}`, pathname: "/demos/moisture/", search: "" },
        history: { replaceState() {} },
      };

      const uploadedMeshes = [];
      const uploadedTextures = [];
      let executedCmds = null;
      let readyBeforeExecute = false;
      let releasePrewarm;
      const prewarmGate = new Promise((resolve) => { releasePrewarm = resolve; });

      const exec = {
        backend: "webgpu",
        uploadMesh(id, vertices, indices, surface) {
          uploadedMeshes.push({ id, vertices, indices, surface });
        },
        uploadTexture(id, width, height, pixels, srgb) {
          uploadedTextures.push({ id, width, height, pixels: new Uint8Array(pixels), srgb });
        },
        waitForPrewarm: () => prewarmGate,
        execute(cmds) {
          if (doc.body.dataset.ready === "true") readyBeforeExecute = true;
          executedCmds = new Uint32Array(cmds);
        },
      };

      const controller = createMoistureController({
        moisture,
        exec,
        canvas,
        pacer: { scale: 1 },
        doc,
        win,
        bindDom: false,
      });

      const timer = createBootTimer({ mark() {}, measure: (n) => ({ name: n, duration: 1 }) });
      const bootPromise = controller.bootInitial(timer);

      // While prewarm is pending, ready MUST remain unset.
      if (doc.body.dataset.ready === "true") prematureReadyCount += 1;
      assert.equal(executedCmds, null, `${slug}: draw ran before prewarm settled`);

      releasePrewarm();
      await bootPromise;

      if (readyBeforeExecute || !executedCmds || executedCmds.length === 0) {
        prematureReadyCount += 1;
      }
      assert.equal(doc.body.dataset.ready, "true", `${slug}: ready not set after real first draw`);
      assert.ok(win.__moistureBootTimings, `${slug}: boot timings not published on window`);

      // Compare uploaded texture bytes and first-frame command words against the direct serial WASM boot (0 differing words/bytes).
      const baselineSim = moisture.scene(slug);
      try {
        const baselineTextures = baselineSim.textures();
        const baselineCmds = baselineSim.frame(1440, 900);

        assert.equal(uploadedMeshes.length, 2, `${slug}: expected desk + sheet meshes`);
        assert.equal(uploadedTextures.length, baselineTextures.length, `${slug}: texture count mismatch`);
        for (let i = 0; i < baselineTextures.length; i++) {
          assert.equal(uploadedTextures[i].id, baselineTextures[i].id);
          assert.equal(uploadedTextures[i].width, baselineTextures[i].width);
          assert.equal(uploadedTextures[i].height, baselineTextures[i].height);
          assert.equal(uploadedTextures[i].srgb, baselineTextures[i].srgb);
          assert.deepEqual(uploadedTextures[i].pixels, baselineTextures[i].pixels);
        }
        assert.equal(executedCmds.length, baselineCmds.length, `${slug}: command word length mismatch`);
        assert.deepEqual(executedCmds, baselineCmds, `${slug}: first-frame command words differ`);
      } finally {
        baselineSim.free();
        controller.dispose();
      }
    }

    assert.equal(prematureReadyCount, 0);
  });
});
