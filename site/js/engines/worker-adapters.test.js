// Unit tests for worker adapter factories and worker engine wrappers:
// worker-adapter-forest.js, worker-adapter-quakes.js, worker-adapter-fireflies.js,
// worker-adapter-gaits.js, worker-adapter-sea.js, quakes-worker.js, locomotion-worker.js.

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { instantiate } from "./bridge.js";
import { createWorkerPaddockScene, workerLocomotionApi } from "./locomotion-worker.js";
import { unpackQuakesSnap, wrapWorkerQuakesBridge } from "./quakes-worker.js";
import { createFirefliesAdapter } from "./worker-adapter-fireflies.js";
import { createFluidsAdapter } from "./worker-adapter-fluids.js";
import { createForestAdapter } from "./worker-adapter-forest.js";
import { createGaitsAdapter } from "./worker-adapter-gaits.js";
import { createLightningAdapter } from "./worker-adapter-lightning.js";
import { createQuakesAdapter } from "./worker-adapter-quakes.js";
import { createSeaAdapter } from "./worker-adapter-sea.js";
import { WorkerGpuAssetQueue } from "./worker-gpu-queue.js";
import { TransferPool } from "./worker-protocol.js";

const PKG_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..", "pkg");

describe("engine worker adapters", () => {
  // Exercises createForestAdapter commands, input orbit/zoom, loopStep completion, unknown cmd errors, and dispose.
  it("runs createForestAdapter commands inputs loopStep and dispose", async () => {
    const { exports } = await instantiate(await readFile(path.join(PKG_DIR, "simbiguity_plants_wasm.wasm")));
    const adapter = createForestAdapter(exports, new TransferPool(4), () => 1);
    assert.deepEqual(adapter.encodeOnly([]), { empty: true });
    assert.deepEqual(adapter.loopStep({}, []), { done: true });
    assert.equal(adapter.applyInput({ dYaw: 0.1 }), false);

    const created = adapter.handleCmd("create", { preset: "succession", seed: 42, year: 10, width: 160, height: 100 }, []);
    assert.equal(created.readouts.year, 10);
    assert.ok(created.buffers.commands.length > 0);
    assert.equal(adapter.applyInput({ dYaw: 0.1, zoomFactor: 1.1 }), true);
    const enc = adapter.encodeOnly([]);
    assert.ok(enc.buffers.commands.length > 0);
    const step = adapter.loopStep({ stepYears: 2, maxYear: 12 }, []);
    assert.equal(step.done, true);
    assert.equal(step.state.readouts.year, 12);
    assert.throws(() => adapter.handleCmd("nope", {}, []), /unknown cmd/);
    adapter.dispose();
  });

  // Exercises createQuakesAdapter commands, camera input, loopStep, and unknown cmd errors.
  it("runs createQuakesAdapter commands inputs loopStep and dispose", async () => {
    const { exports } = await instantiate(await readFile(path.join(PKG_DIR, "simbiguity_quakes_wasm.wasm")));
    const adapter = createQuakesAdapter(exports, new TransferPool(4), () => 1);
    const init = adapter.handleCmd("createScene", { scene: "block", paramA: 1, paramB: 0.2, seed: 7, width: 160, height: 100 }, []);
    assert.equal(init.meta.readouts.sceneCode, 0);
    assert.equal(adapter.applyInput({ dYaw: 0.1, zoomFactor: 1.05 }), true);
    assert.equal(adapter.applyInput(null), false);
    const tick = adapter.loopStep({ scene: "block" }, []);
    assert.equal(tick.done, false);
    assert.ok(tick.state.buffers.commands.length > 0);
    // Quiet re-encode after scene sync transfers no redundant meshes or textures
    const quiet = adapter.encodeOnly([]);
    assert.equal(quiet.meshes, null);
    assert.equal(quiet.textures, null);
    assert.throws(() => adapter.handleCmd("badOp", {}, []), /unknown cmd/);
    adapter.dispose();
  });

  // Exercises createFirefliesAdapter create, torchPulse, input controls, loopStep, and dispose.
  it("runs createFirefliesAdapter commands inputs loopStep and dispose", async () => {
    const { exports } = await instantiate(await readFile(path.join(PKG_DIR, "simbiguity_fireflies_wasm.wasm")));
    const adapter = createFirefliesAdapter(exports, new TransferPool(4), () => 1);
    assert.deepEqual(adapter.encodeOnly([]), { empty: true });
    assert.deepEqual(adapter.loopStep({}, []), { done: true });
    const created = adapter.handleCmd("create", { scene: "dusk", seed: 1, seekT: 0.1, width: 160, height: 100 }, []);
    assert.ok(created.buffers.commands.length > 0);
    assert.equal(adapter.applyInput({ dYaw: 0.05, eyeLevel: true }), true);
    const pulsed = adapter.handleCmd("torchPulse", { strength: 0.2 }, []);
    assert.ok(pulsed.readouts.time >= 0);
    const tick = adapter.loopStep({ dt: 1 / 60 }, []);
    assert.equal(tick.done, false);
    assert.throws(() => adapter.handleCmd("invalid", {}, []), /unknown cmd/);
    adapter.dispose();
  });

  // Exercises createGaitsAdapter paddock lifecycle, diagram RPC, slowmo loopStep, and dispose.
  it("runs createGaitsAdapter commands inputs loopStep and dispose", async () => {
    const { exports } = await instantiate(await readFile(path.join(PKG_DIR, "simbiguity_locomotion_wasm.wasm")));
    const adapter = createGaitsAdapter(exports, new TransferPool(4), () => 1);
    assert.deepEqual(adapter.loopStep({}, []), { done: true });
    const created = adapter.handleCmd("createPaddock", { species: "horse", terrain: "flat", seed: 42, speed: 2.0, warmup: 0.1, width: 160, height: 100 }, []);
    assert.ok(created.buffers.commands.length > 0);
    assert.equal(adapter.applyInput({ speed: 3.0, slowmo: true }), true);
    const tick = adapter.loopStep({ dt: 1 / 60 }, []);
    assert.equal(tick.done, false);
    const diagrams = adapter.handleCmd("evalDiagrams", { dt: 1 / 60, seed: 42 }, []);
    assert.equal(diagrams.data.length, 4);
    assert.throws(() => adapter.handleCmd("unknownCmd", {}, []), /unknown cmd/);
    adapter.dispose();
  });

  // Exercises createSeaAdapter create, setParams, heightAt, camera input, loopStep, and dispose.
  it("runs createSeaAdapter commands inputs loopStep and dispose", async () => {
    const { exports } = await instantiate(await readFile(path.join(PKG_DIR, "simbiguity_waves_wasm.wasm")));
    const adapter = createSeaAdapter(exports, new TransferPool(4), () => 1);
    assert.deepEqual(adapter.loopStep({}, []), { done: true });
    const created = adapter.handleCmd("create", { windSpeed: 8, depth: 60, fetch: 100000, settleSeconds: 0.25, shoreSlope: 0.05, shoreZ: -8.0, width: 160, height: 100 }, []);
    assert.ok(created.meshes.length > 0);
    assert.ok(created.buffers.atlas.length > 0);
    assert.equal(created.textureMeta.isFloatAtlas, true);
    assert.equal(created.buffers.atlas.dtype, "u16");
    assert.ok(created.buffers.foam && created.buffers.foam.length === 256 * 256 * 4);
    const shoreSnap = adapter.handleCmd("setShore", { slope: 0.0, shoreZ: -12.0 }, []);
    assert.ok(shoreSnap.buffers.commands.length > 0);
    assert.equal(adapter.applyInput({ camera: { yaw: 0.3, pitch: 0.2, distance: 20, targetY: 0 } }), true);
    const h = adapter.handleCmd("heightAt", { x: 0, z: 0 }, []);
    assert.equal(typeof h.value, "number");
    const tick = adapter.loopStep({ dt: 1 / 60 }, []);
    assert.equal(tick.done, false);
    assert.equal(tick.state.buffers.foam, undefined);
    assert.equal(adapter.handleCmd("setThreads", { threads: 4 }, []).threads, 1);
    const stepNoEncode = adapter.handleCmd("step", { dt: 1 / 60, encode: false }, []);
    assert.equal(stepNoEncode.buffers.commands, undefined);
    assert.equal(stepNoEncode.fingerprintHex.length, 16);
    assert.equal(stepNoEncode.threads, 1);
    const fpRes = adapter.handleCmd("fingerprint", {}, []);
    assert.equal(fpRes.fingerprintHex, stepNoEncode.fingerprintHex);
    assert.equal(fpRes.threads, 1);
    assert.deepEqual(adapter.handleCmd("free", {}, []), { freed: true });
    assert.equal(adapter.handleCmd("fingerprint", {}, []).fingerprint, 0n);
    assert.throws(() => adapter.handleCmd("badSea", {}, []), /unknown cmd/);
    adapter.dispose();
  });

  // Exercises createLightningAdapter incremental growth, strike, batch, camera inputs, loopStep, fingerprint, and dispose.
  it("runs createLightningAdapter commands inputs loopStep and dispose", async () => {
    const { exports } = await instantiate(await readFile(path.join(PKG_DIR, "simbiguity_lightning_wasm.wasm")));
    const adapter = createLightningAdapter(exports, new TransferPool(4), () => 1);
    assert.deepEqual(adapter.encodeOnly([]), { empty: true });
    assert.deepEqual(adapter.loopStep({}, []), { done: true });
    assert.equal(adapter.applyInput({ dYawRad: 0.1 }), false);

    const created = adapter.handleCmd(
      "createScene",
      { scene: "storm", eta: 2.0, seed: 42, incremental: true, width: 160, height: 100 },
      [],
    );
    assert.equal(created.growthDone, false);
    assert.ok(created.buffers.commands.length > 0);
    assert.ok(created.cloudVolume && created.buffers.cloudVolume.length > 0);
    assert.ok(created.meshes.length > 0);

    const grown = adapter.handleCmd("stepGrowth", { steps: 16, width: 160, height: 100 }, []);
    assert.equal(grown.growthSteps, 16);
    assert.equal(adapter.applyInput({ dYawRad: 0.05, zoomFactor: 1.05, flashTimeS: 0.02 }), true);
    const enc = adapter.encodeOnly([]);
    assert.ok(enc.buffers.commands.length > 0);
    const loopGrow = adapter.loopStep({ mode: "grow", stepsPerFrame: 16 }, []);
    assert.ok(loopGrow.state.buffers.commands.length > 0);
    const loopTick = adapter.loopStep({ mode: "tick", dtS: 1 / 60 }, []);
    assert.equal(loopTick.done, false);
    const fp = adapter.handleCmd("fingerprint", {}, []);
    assert.ok(fp.fingerprint !== 0n);
    assert.throws(() => adapter.handleCmd("badLightning", {}, []), /unknown cmd/);
    adapter.dispose();
  });

  // Exercises createFluidsAdapter room, tank, and pool lifecycles, inputs, loopStep, fingerprint, and dispose.
  it("runs createFluidsAdapter commands inputs loopStep and dispose", async () => {
    const { exports } = await instantiate(await readFile(path.join(PKG_DIR, "simbiguity_fluids_wasm.wasm")));
    const adapter = createFluidsAdapter(exports, new TransferPool(4), () => 1);
    assert.deepEqual(adapter.encodeOnly([]), { empty: true });
    assert.deepEqual(adapter.loopStep({}, []), { done: true });
    assert.equal(adapter.applyInput({ dYawDeg: 5 }), false);

    const tank = adapter.handleCmd("create", { view: "tank", swirl: true, encode: true }, []);
    assert.equal(tank.kind, "tank");
    assert.ok(tank.imageWidth > 0 && tank.buffers.image.length === tank.imageWidth * tank.imageHeight * 4);
    assert.equal(adapter.applyInput({ stir: { fx: 0.5, fy: 0.5, vx: 0.2, vy: 0.1, dye: 1 }, swirl: 0.2 }), true);
    const stepped = adapter.loopStep({ steps: 1 }, []);
    assert.equal(stepped.done, false);
    assert.ok(stepped.state.fingerprint !== 0n);

    const cyl = adapter.handleCmd("create", { view: "tank", preset: "cylinder", re: 100, encode: true }, []);
    assert.equal(cyl.kind, "tank");
    assert.equal(cyl.readouts.reynolds, 100);
    assert.ok(Math.abs(cyl.readouts.williamsonStrouhal - 0.164335) < 1e-5);
    const cyl150 = adapter.handleCmd("setReynolds", { re: 150, encode: true }, []);
    assert.equal(cyl150.readouts.reynolds, 150);
    assert.ok(Math.abs(cyl150.readouts.williamsonStrouhal - 0.183423) < 1e-5);
    assert.equal(adapter.applyInput({ reynolds: 40 }), true);
    const cyl40 = adapter.encodeOnly([]);
    assert.equal(cyl40.readouts.reynolds, 40);
    assert.equal(cyl40.readouts.williamsonStrouhal, 0);

    adapter.applyInput({ paused: true });
    assert.deepEqual(adapter.loopStep({ steps: 1 }, []), { state: null, done: false });
    adapter.applyInput({ paused: false });

    const pool = adapter.handleCmd("create", { view: "ripple", surface: false, debugBand: true, encode: true }, []);
    assert.equal(pool.kind, "pool");
    assert.equal(adapter.applyInput({ drop: 0.5, debugBand: false }), true);

    const surface = adapter.handleCmd("create", { view: "ripple", surface: true, width: 160, height: 100, encode: true }, []);
    assert.equal(surface.kind, "surface");
    assert.deepEqual(surface.gridDims, [12, 10, 12]);
    assert.ok(surface.meshes.length >= 6);
    assert.ok(surface.buffers.commands.length > 0);
    assert.equal(adapter.applyInput({ dYawDeg: 6, zoomFactor: 0.95, drop: { fx: 0.4, fz: 0.6 } }), true);
    const surfTick = adapter.loopStep({ steps: 1 }, []);
    assert.equal(surfTick.done, false);
    assert.ok(surfTick.state.buffers.commands.length > 0);

    const room = adapter.handleCmd("create", { view: "candle", width: 160, height: 100, encode: true }, []);
    assert.equal(room.kind, "room");
    assert.ok(room.meshes.length > 0);
    assert.ok(room.buffers.volume.length > 0);
    assert.ok(room.buffers.commands.length > 0);
    assert.equal(adapter.applyInput({ dYawDeg: 5, zoomFactor: 1.05 }), true);
    assert.equal(adapter.handleCmd("setThreads", { threads: 4 }, []).threads, 1);
    const fpRes = adapter.handleCmd("fingerprint", {}, []);
    assert.equal(fpRes.threads, 1);
    assert.equal(fpRes.fingerprintHex.length, 16);
    assert.throws(() => adapter.handleCmd("badFluids", {}, []), /unknown cmd/);
    adapter.dispose();
  });
});

describe("quakes-worker and locomotion-worker proxies", () => {
  // Unpacks quakes entries safely and forwards wrapWorkerQuakesBridge commands through a fake client.
  it("unpacks quakes snapshots and proxies wrapWorkerQuakesBridge commands", async () => {
    assert.equal(unpackQuakesSnap(null), null);
    const unpacked = unpackQuakesSnap({
      meta: { readouts: { timeS: 1.5 }, gridWidth: 4 },
      buffers: { stress: new Float32Array([0.5]) },
      commands: new Uint32Array([1, 2]),
      stepMs: 2,
      encodeMs: 1,
    });
    assert.equal(unpacked.readouts.timeS, 1.5);
    assert.equal(unpacked.stress[0], 0.5);
    assert.equal(unpacked.blocks.length, 0);

    const calls = [];
    const client = {
      cmd: async (op, args) => {
        calls.push([op, args]);
        if (op === "pick") return { hit: { xKm: 1, yKm: 2 } };
        return { meta: { readouts: { timeS: 2.0 } }, buffers: {}, commands: new Uint32Array([9]) };
      },
      sendInput: (inp) => calls.push(["input", inp]),
      onState: () => () => {},
      clearState: () => {},
      resetGpuAssets: () => {},
      sample: () => null,
      startLoop: () => Promise.resolve(),
      stopLoop: () => Promise.resolve(),
      flushGpuAssets: () => false,
    };
    const api = wrapWorkerQuakesBridge({ client, terminate: () => calls.push(["terminate"]) });
    api.setViewport(400, 300);
    const snap = await api.createScene({ scene: "town" });
    assert.equal(snap.readouts.timeS, 2.0);
    assert.deepEqual(await api.pick(0, 0), { xKm: 1, yKm: 2 });
    api.orbit(0.1, 0.2);
    api.zoom(1.1);
    assert.deepEqual(Array.from(api.frame()), [9]);
    api.terminate();
    assert.ok(calls.some((c) => c[0] === "terminate"));
  });

  // Forwards createWorkerPaddockScene and workerLocomotionApi RPCs through a fake client.
  it("proxies createWorkerPaddockScene and workerLocomotionApi commands", async () => {
    const calls = [];
    const client = {
      cmd: async (op, args) => {
        calls.push([op, args]);
        if (op === "fingerprint") return { fingerprint: 42n };
        if (op === "groundHeight") return { data: 0.75 };
        return { readouts: { time: 1.2 }, commands: new Uint32Array([5, 6]) };
      },
      sendInput: (inp) => calls.push(["input", inp]),
      onState: () => () => {},
      clearState: () => {},
      resetGpuAssets: () => {},
      sample: () => null,
      startLoop: () => Promise.resolve(),
      stopLoop: () => Promise.resolve(),
      flushGpuAssets: () => false,
    };
    const api = workerLocomotionApi({ client, abiVersion: 1, terminate: () => calls.push(["terminate"]) });
    assert.equal(await api.groundHeight("bumpy", 2), 0.75);
    const pad = createWorkerPaddockScene(client, { species: "dog" });
    const init = await pad.init({ speed: 2.5 });
    assert.equal(init.readouts.time, 1.2);
    assert.equal(await pad.fingerprint(), 42n);
    pad.orbit(0.2, -0.1);
    pad.zoom(0.9);
    assert.deepEqual(Array.from(pad.frame()), [5, 6]);
    pad.free();
    api.terminate();
    assert.ok(calls.some((c) => c[0] === "freePaddock"));
  });

  // Skips re-uploading fallback textures marked as streamed while still recycling their buffers.
  it("preserves streamed texture ids in WorkerGpuAssetQueue across version bumps", () => {
    const recycled = [];
    const uploaded = [];
    const uploadedMeshes = [];
    const queue = new WorkerGpuAssetQueue((entries) => recycled.push(...entries));
    const exec = {
      uploadMesh: (id, v, i) => uploadedMeshes.push(`${id}:${v.length}:${i.length}`),
      uploadTexture: (id) => uploaded.push(id),
    };

    // Initially-empty variable-topology meshes (such as an empty Fill basin water mesh) are still uploaded so ReplaceMesh finds their slot.
    queue.enqueue({
      meshes: [{ id: 8, vertices: new Float32Array(0), indices: new Uint32Array(0) }],
    });
    assert.equal(queue.flush(exec), true);
    assert.equal(uploadedMeshes.join(","), "8:0:0");

    queue.enqueue({
      textureVersion: 1,
      textures: [
        { id: 10, width: 2, height: 2, srgb: true, pixels: new Uint8Array(16) },
        { id: 11, width: 2, height: 2, srgb: false, pixels: new Uint8Array(16) },
      ],
    });
    assert.equal(queue.flush(exec), true);
    assert.deepEqual(Array.from(queue.uploadedTextureIds), [10, 11]);
    assert.equal(uploaded.join(","), "10,11");

    queue.markStreamedTextureIds([10]);
    assert.equal(queue.streamedTextureIds.has(10), true);
    queue.enqueue({
      textureVersion: 2,
      textures: [
        { id: 10, width: 2, height: 2, srgb: true, pixels: new Uint8Array(16) },
      ],
    });
    assert.equal(queue.flush(exec), false);
    queue.enqueue({
      textureVersion: 3,
      textures: [
        { id: 10, width: 2, height: 2, srgb: true, pixels: new Uint8Array(16) },
        { id: 11, width: 2, height: 2, srgb: false, pixels: new Uint8Array(16) },
      ],
    });
    assert.equal(queue.flush(exec), true);
    assert.equal(uploaded.join(","), "10,11,11");
    assert.equal(recycled.length, 5);
  });
});
