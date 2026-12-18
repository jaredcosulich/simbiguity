// Unit tests for worker runtime modules: sim-worker.js, sim-worker-loop.js,
// worker-client.js, worker-gpu-queue.js, worker-adapter-shared.js,
// worker-adapters.js, and loadBridge worker mode in bridge.js.

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { MessageChannel } from "node:worker_threads";

import { loadBridge } from "./bridge.js";
import { buildProbeInitScript } from "../../../scripts/browser-bench/probe.js";
import { createSimWorkerHost } from "./sim-worker.js";
import { createWorkerLoopController } from "./sim-worker-loop.js";
import {
  createAssetPacker,
  formatFingerprintHex,
  hashTextureBytes,
  packAllTextures,
  packDirtyTextures,
  packMeshes,
} from "./worker-adapter-shared.js";
import { createWorkerAdapter } from "./worker-adapters.js";
import {
  SimWorkerClient,
  createWorkerBridge,
  preferWorker,
  supportsWorker,
  unpackWorkerState,
} from "./worker-client.js";
import {
  WorkerGpuAssetQueue,
  cloneTransferableWasmBytes,
  reportBenchWorkerSample,
} from "./worker-gpu-queue.js";
import { TransferPool } from "./worker-protocol.js";

function createChannelWorkerPair(loadExports) {
  const { port1, port2 } = new MessageChannel();
  const host = createSimWorkerHost({
    postMessage: (msg, transfer) => port2.postMessage(msg, transfer),
    loadExports,
  });
  port2.on("message", (msg) => { void host.handleMessage(msg); });

  const workerShim = {
    postMessage: (msg, transfer) => port1.postMessage(msg, transfer),
    addEventListener: (type, fn) => { if (type === "message") port1.on("message", (data) => fn({ data })); },
    terminate: () => { port1.close(); port2.close(); },
  };
  return { workerShim, host, close: () => { port1.close(); port2.close(); } };
}

describe("worker-adapter-shared", () => {
  // Hashes texture bytes deterministically and formats 64-bit BigInt and numeric fingerprints.
  it("hashes texture bytes and formats fingerprints in hex", () => {
    const a = new Uint8Array([1, 2, 3, 4]);
    const b = new Uint8Array([1, 2, 3, 5]);
    assert.equal(hashTextureBytes(a), hashTextureBytes(new Uint8Array([1, 2, 3, 4])));
    assert.notEqual(hashTextureBytes(a), hashTextureBytes(b));
    assert.equal(formatFingerprintHex(0x299533903ec6cff1n), "299533903ec6cff1");
    assert.equal(formatFingerprintHex(0x1a2b), "00001a2b");
    assert.equal(formatFingerprintHex(null), "");
  });

  // Packs meshes and tracks dirty vs unchanged textures across repeated frames via createAssetPacker.
  it("packs meshes and only transfers changed textures across frames", () => {
    const pool = new TransferPool(4);
    const meshes = packMeshes(
      [{ id: 1, vertices: new Float32Array([1, 2, 3]), indices: new Uint32Array([0, 1, 2]), surface: null }],
      pool,
      [],
    );
    assert.equal(meshes.length, 1);
    assert.equal(meshes[0].surface, null);

    const tex1 = { id: 0, width: 1, height: 1, srgb: true, pixels: new Uint8Array([10, 20, 30, 255]) };
    const all = packAllTextures([tex1], pool, []);
    assert.equal(all.length, 1);
    assert.equal(all[0].srgb, true);

    const hashes = new Map();
    assert.equal(packDirtyTextures([tex1], hashes, pool, [], true).length, 1);
    assert.equal(packDirtyTextures([tex1], hashes, pool, [], false).length, 0);
    tex1.pixels[0] = 99;
    assert.equal(packDirtyTextures([tex1], hashes, pool, [], false).length, 1);

    let mv = 1;
    let tv = 1;
    const fakeScene = {
      frame: () => new Uint32Array([1, 2, 3]),
      meshVersion: () => mv,
      meshes: () => [{ id: 0, vertices: new Float32Array([0, 1, 2]), indices: new Uint32Array([0, 1, 2]), surface: null }],
      textureVersion: () => tv,
      textures: () => [tex1],
    };
    const packer = createAssetPacker(pool, () => 10, { versionedTextures: true });
    packer.updateViewport({ width: 320, height: 200 });
    const buffers = {};
    const f1 = packer.packFrame(fakeScene, buffers, true, []);
    assert.equal(f1.meshes.length, 1);
    assert.equal(f1.textures.length, 1);
    const f2 = packer.packFrame(fakeScene, {}, true, []);
    assert.equal(f2.meshes, null);
    assert.equal(f2.textures, null);
    packer.reset();
    const f3 = packer.packFrame(fakeScene, {}, true, []);
    assert.equal(f3.meshes.length, 1);
    assert.equal(f3.textures.length, 1);
  });
});

describe("worker-gpu-queue", () => {
  // Queues meshes/textures, recycles superseded textures before upload, and uploads on flush.
  it("queues gpu assets recycles superseded textures and flushes into executor", () => {
    const recycled = [];
    const queue = new WorkerGpuAssetQueue((entries) => recycled.push(...entries));

    const texBuf1 = new ArrayBuffer(16);
    const texBuf2 = new ArrayBuffer(16);
    const raw1 = unpackWorkerState({
      buffers: {},
      meshVersion: 1,
      textureVersion: 1,
      meshes: [{
        id: 2,
        vertices: { dtype: "f32", length: 3, buffer: new Float32Array([1, 2, 3]).buffer },
        indices: { dtype: "u32", length: 3, buffer: new Uint32Array([0, 1, 2]).buffer },
        surface: null,
      }],
      textures: [{ id: 5, width: 2, height: 2, srgb: false, pixels: { dtype: "u8", length: 16, buffer: texBuf1 } }],
    });
    const raw2 = unpackWorkerState({
      buffers: {},
      textureVersion: 2,
      textures: [{ id: 5, width: 2, height: 2, srgb: true, pixels: { dtype: "u8", length: 16, buffer: texBuf2 } }],
    });

    queue.enqueue(raw1);
    queue.enqueue(raw2);
    assert.equal(recycled.length, 1);
    assert.equal(recycled[0].buffer, texBuf1);

    const uploads = { meshes: 0, textures: 0 };
    const exec = {
      uploadMesh: () => { uploads.meshes += 1; },
      uploadTexture: () => { uploads.textures += 1; },
    };
    assert.equal(queue.flush(null), false);
    assert.equal(queue.flush(exec), true);
    assert.equal(uploads.meshes, 1);
    assert.equal(uploads.textures, 1);
    assert.equal(recycled.length, 2);
    assert.equal(recycled[1].buffer, texBuf2);

    const xfer = [];
    const cloned = cloneTransferableWasmBytes(new Uint8Array([0, 97, 115, 109]), xfer);
    assert.equal(cloned.byteLength, 4);
    assert.equal(xfer.length, 1);
    assert.equal(cloneTransferableWasmBytes(null, xfer), null);

    queue.reset();
    assert.equal(queue.lastMeshVersion, -1);
  });
});

describe("preferWorker and supportsWorker", () => {
  // Respects explicit boolean options, query/hash overrides, and runtime Worker availability.
  it("respects explicit options and query or hash worker overrides", () => {
    const origWorker = globalThis.Worker;
    const origLoc = globalThis.location;
    globalThis.Worker = function FakeWorker() {};
    try {
      assert.equal(supportsWorker(), true);
      assert.equal(preferWorker({ worker: false }), false);
      assert.equal(preferWorker({ worker: true }), true);

      globalThis.location = { search: "?worker=0", hash: "" };
      assert.equal(preferWorker(), false);
      globalThis.location = { search: "", hash: "#preset=succession&worker=0" };
      assert.equal(preferWorker(), false);
      globalThis.location = { search: "?worker=1", hash: "" };
      assert.equal(preferWorker(), true);

      delete globalThis.Worker;
      assert.equal(supportsWorker(), false);
      assert.equal(preferWorker({ worker: true }), false);
    } finally {
      if (origWorker === undefined) delete globalThis.Worker;
      else globalThis.Worker = origWorker;
      if (origLoc === undefined) delete globalThis.location;
      else globalThis.location = origLoc;
    }
  });
});

describe("createWorkerLoopController and SimWorkerClient end-to-end", () => {
  // Steps autonomously under frameAck backpressure, handles coalesced input encodes, and stops cleanly.
  it("enforces frameAck backpressure and coalesces input encodes in createWorkerLoopController", () => {
    const posted = [];
    const timers = [];
    let now = 0;
    let steps = 0;
    const pool = new TransferPool(4);
    const adapter = {
      applyInput: (inp) => Boolean(inp?.dirty),
      encodeOnly: (transfer) => ({
        buffers: { commands: pool.pack("commands", new Uint32Array([7]), transfer) },
        encodeMs: 0.2,
      }),
      loopStep: (_args, transfer) => {
        steps += 1;
        return {
          state: { buffers: { commands: pool.pack("commands", new Uint32Array([steps]), transfer) }, stepMs: 1.0 },
          done: steps >= 2,
        };
      },
    };
    const loop = createWorkerLoopController({
      pool,
      postMessage: (msg) => posted.push(msg),
      nowMs: () => now,
      setTimer: (fn) => { timers.push(fn); return timers.length; },
      clearTimer: () => {},
      getAdapter: () => adapter,
    });

    loop.start({ intervalMs: 16, maxSteps: 5, immediate: true, maxInFlight: 1 });
    assert.equal(timers.length, 1);
    timers.shift()();
    assert.equal(posted.filter((m) => m.type === "state").length, 1);

    // Input while inFlight == maxInFlight queues until frameAck clears backpressure.
    loop.onInput({ input: { dirty: true }, encode: true });
    assert.equal(posted.filter((m) => m.type === "state").length, 1);
    loop.onFrameAck({});
    assert.equal(posted.filter((m) => m.type === "state").length, 2);

    // Second frameAck resumes loop tick and completes at step 2.
    now = 32;
    loop.onFrameAck({});
    assert.equal(timers.length, 1);
    timers.shift()();
    assert.equal(posted.some((m) => m.type === "loopDone"), true);
    assert.equal(loop.snapshotStats().running, false);
  });

  // Drives raw adapter, SimWorkerClient, createWorkerBridge, and loadBridge worker mode across a real MessageChannel.
  it("runs raw adapter and loadBridge worker mode across MessageChannel with buffer recycling", async () => {
    const mem = new WebAssembly.Memory({ initial: 1 });
    let counter = 0;
    const fakeExports = {
      memory: mem,
      raw_abi_version: () => 1,
      raw_step: (inc) => {
        counter += inc;
        new Uint32Array(mem.buffer, 64, 4).set([counter, counter + 1, counter + 2, counter + 3]);
        return counter;
      },
      raw_ptr: () => 64,
      raw_len: () => 4,
    };

    // Direct createWorkerAdapter unknown cmd error check.
    const rawAdapter = createWorkerAdapter("raw", fakeExports, new TransferPool(2));
    assert.throws(() => rawAdapter.handleCmd("bogus", {}, []), /unknown cmd/);

    const { workerShim, close } = createChannelWorkerPair(async () => fakeExports);
    try {
      const bridge = await loadBridge(
        new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]),
        { engine: "raw", abiVersion: 1, exports: ["raw_step", "raw_ptr", "raw_len"] },
        { worker: true, adapter: "raw", workerInstance: workerShim },
      );
      assert.equal(bridge.isWorker, true);
      assert.equal(bridge.abiVersion, 1);
      assert.equal(await bridge.call("raw_step", 5), 5);
      const viewRes = await bridge.readView({ ptrFn: "raw_ptr", lenFn: "raw_len", dtype: "u32", channel: "vals" });
      assert.deepEqual(Array.from(viewRes.buffers.vals), [5, 6, 7, 8]);

      const seenStates = [];
      bridge.client.onState((entry) => seenStates.push(entry));
      let doneEvent = null;
      const donePromise = new Promise((resolve) => bridge.client.onLoopDone((ev) => { doneEvent = ev; resolve(); }));
      await bridge.startLoop({
        intervalMs: 5,
        maxSteps: 4,
        immediate: true,
        loopArgs: { stepFn: "raw_step", stepArgs: [2], encodeFn: "raw_len", ptrFn: "raw_ptr", dtype: "u32" },
      });
      await donePromise;
      assert.ok(doneEvent && doneEvent.stepsRun >= 4);
      assert.equal(seenStates.length, 4);
      const stats = await bridge.client.stats();
      assert.ok(stats.pool.reused > 0, `expected ping-pong buffer reuse, got ${JSON.stringify(stats.pool)}`);
      bridge.terminate();
      await assert.rejects(() => bridge.call("raw_step", 1), /terminated/);
    } finally {
      close();
    }

    // Also verify createWorkerBridge directly with SimWorkerClient.
    const pair2 = createChannelWorkerPair(async () => fakeExports);
    try {
      const client = await createWorkerBridge(
        new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]),
        { engine: "raw", abiVersion: 1, exports: ["raw_step"] },
        { adapter: "raw", workerInstance: pair2.workerShim },
      );
      assert.ok(client instanceof SimWorkerClient);
      assert.equal((await client.cmd("call", { fn: "raw_step", args: [1] })).value, counter);
      client.terminate();
    } finally {
      pair2.close();
    }
  });

  // Verifies browser-bench probe init script records positive worker step/encode samples and ignores invalid values.
  it("records worker step and encode samples in browser-bench probe", () => {
    const script = buildProbeInitScript({ slowMs: 0 });
    const fakeWin = { requestAnimationFrame: (cb) => { cb(0); return 1; } };
    const origWin = globalThis.window;
    const origInst = WebAssembly.instantiate;
    const origStream = WebAssembly.instantiateStreaming;
    globalThis.window = fakeWin;
    try {
      new Function(script)();
      assert.equal(typeof fakeWin.__browserBenchProbe.recordWorkerSample, "function");
      reportBenchWorkerSample(1.5, 0.5);
      fakeWin.__browserBenchProbe.recordWorkerSample(2.5, 0.75);
      fakeWin.__browserBenchProbe.recordWorkerSample(-1, NaN);
      const snap = fakeWin.__browserBenchProbe.readSnapshot();
      assert.deepEqual(snap.stepSamples, [1.5, 2.5]);
      assert.deepEqual(snap.encodeSamples, [0.5, 0.75]);
    } finally {
      globalThis.window = origWin;
      WebAssembly.instantiate = origInst;
      WebAssembly.instantiateStreaming = origStream;
    }
  });
});
