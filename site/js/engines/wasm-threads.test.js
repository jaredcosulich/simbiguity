import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { Worker as NodeWorker } from "node:worker_threads";

import { instantiate } from "./bridge.js";
import { initializeWorkerSession } from "./sim-worker-init.js";
import {
  DEFAULT_INITIAL_PAGES,
  DEFAULT_MAX_PAGES,
  MAX_AUTO_THREADS,
  WasmExit,
  canUseThreads,
  instantiateThreaded,
  isMtDisabled,
  mtDisabledReason,
  mtWasmUrlFor,
  recommendedThreads,
  wasiImports,
} from "./wasm-threads.js";
import { resolveWorkerInitPayload } from "./worker-gpu-queue.js";
import { TransferPool } from "./worker-protocol.js";
import { createFluidsBenchHook } from "../../demos/fluids/bench-hook.js";
import { evaluateMtParityResult, legConfigFor, runMtParityBench } from "../../../scripts/browser-bench/mt-parity.js";

/**
 * Hand-assembled minimal WebAssembly module with:
 * - imported shared memory (`env.memory`, min 1 page, max 16 pages, shared)
 * - imported `wasi.thread-spawn`: `(i32) -> i32`
 * - exported `wasi_thread_start`: `(tid: i32, arg: i32) -> ()`, which atomically
 *   adds `tid` to i32 at address `arg` (`i32.atomic.rmw.add`) and increments
 *   completion counter at `arg + 4` (`i32.atomic.rmw.add` +1)
 * - exported `spawn_worker`: `(arg: i32) -> i32`, forwarding to `wasi.thread-spawn`
 * - exported `_initialize`: `() -> ()` (marks address 64 with 1 via `i32.store`)
 */
function buildSharedAtomicWasmBytes() {
  const bytes = [];
  const uleb = (v) => {
    let x = v >>> 0;
    do {
      let b = x & 0x7f;
      x >>>= 7;
      if (x !== 0) b |= 0x80;
      bytes.push(b);
    } while (x !== 0);
  };
  const section = (id, payload) => {
    bytes.push(id);
    uleb(payload.length);
    bytes.push(...payload);
  };
  const str = (s) => {
    const enc = new TextEncoder().encode(s);
    return [enc.length, ...enc];
  };

  // Magic + version 1
  bytes.push(0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00);

  // Type section (id 1):
  // 0: (i32) -> i32
  // 1: (i32, i32) -> ()
  // 2: () -> ()
  section(1, [
    3,
    0x60, 1, 0x7f, 1, 0x7f,
    0x60, 2, 0x7f, 0x7f, 0,
    0x60, 0, 0,
  ]);

  // Import section (id 2):
  // 0: env.memory (shared, min=1, max=16 -> limits flag 0x03)
  // 1: wasi.thread-spawn (func type 0)
  section(2, [
    2,
    ...str("env"), ...str("memory"), 0x02, 0x03, 1, 16,
    ...str("wasi"), ...str("thread-spawn"), 0x00, 0,
  ]);

  // Function section (id 3):
  // func 1 (wasi_thread_start): type 1
  // func 2 (spawn_worker): type 0
  // func 3 (_initialize): type 2
  section(3, [3, 1, 0, 2]);

  // Export section (id 7):
  section(7, [
    4,
    ...str("memory"), 0x02, 0,
    ...str("wasi_thread_start"), 0x00, 1,
    ...str("spawn_worker"), 0x00, 2,
    ...str("_initialize"), 0x00, 3,
  ]);

  // Code section (id 10):
  // body 1 (wasi_thread_start(tid=0, arg=1)):
  //   local.get 1; local.get 0; i32.atomic.rmw.add align=2 offset=0; drop
  //   local.get 1; i32.const 1; i32.atomic.rmw.add align=2 offset=4; drop
  //   end
  const bodyThreadStart = [
    0, // 0 locals
    0x20, 1, 0x20, 0, 0xfe, 0x1e, 0x02, 0x00, 0x1a,
    0x20, 1, 0x41, 1, 0xfe, 0x1e, 0x02, 0x04, 0x1a,
    0x0b,
  ];
  // body 2 (spawn_worker(arg=0) -> i32): local.get 0; call 0; end
  const bodySpawn = [0, 0x20, 0, 0x10, 0, 0x0b];
  // body 3 (_initialize()): i32.const 64 (SLEB128: 0xc0 0x00); i32.const 1; i32.store align=2 offset=0; end
  const bodyInit = [0, 0x41, 0xc0, 0x00, 0x41, 0x01, 0x36, 0x02, 0x00, 0x0b];

  section(10, [
    3,
    bodyThreadStart.length, ...bodyThreadStart,
    bodySpawn.length, ...bodySpawn,
    bodyInit.length, ...bodyInit,
  ]);

  return new Uint8Array(bytes);
}

/** Minimal valid non-shared WASM module exporting `answer() -> i32` returning `val`. */
function buildScalarWasmBytes(val) {
  return new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7f,
    0x03, 0x02, 0x01, 0x00,
    0x07, 0x0a, 0x01, 0x06, 0x61, 0x6e, 0x73, 0x77, 0x65, 0x72, 0x00, 0x00,
    0x0a, 0x06, 0x01, 0x04, 0x00, 0x41, val & 0x7f, 0x0b,
  ]);
}

describe("mtWasmUrlFor", () => {
  // Rewrites .wasm and .simd.wasm strings and URLs to .mt.wasm while preserving query strings and hashes.
  it("rewrites scalar and simd wasm URLs to mt sibling", () => {
    assert.equal(mtWasmUrlFor("/pkg/fluids.wasm"), "/pkg/fluids.mt.wasm");
    assert.equal(mtWasmUrlFor("/pkg/fluids.simd.wasm"), "/pkg/fluids.mt.wasm");
    assert.equal(mtWasmUrlFor("/pkg/fluids.mt.wasm"), "/pkg/fluids.mt.wasm");
    assert.equal(mtWasmUrlFor("/pkg/fluids.wasm?v=2#top"), "/pkg/fluids.mt.wasm?v=2#top");
    assert.equal(mtWasmUrlFor("/pkg/fluids.simd.wasm?v=2"), "/pkg/fluids.mt.wasm?v=2");
    assert.equal(mtWasmUrlFor("/pkg/readme.txt"), "/pkg/readme.txt");

    const u1 = mtWasmUrlFor(new URL("https://example.com/pkg/fluids.wasm?x=1"));
    assert.equal(u1.href, "https://example.com/pkg/fluids.mt.wasm?x=1");
    const u2 = mtWasmUrlFor(new URL("https://example.com/pkg/fluids.simd.wasm#h"));
    assert.equal(u2.href, "https://example.com/pkg/fluids.mt.wasm#h");
    const u3 = new URL("https://example.com/pkg/fluids.mt.wasm");
    assert.equal(mtWasmUrlFor(u3), u3);
    const u4 = new URL("https://example.com/pkg/other.bin");
    assert.equal(mtWasmUrlFor(u4), u4);
  });
});

describe("canUseThreads and mtDisabledReason", () => {
  // Detects mt=0 in query or hash, enforces isolation, SharedArrayBuffer, off-main-thread, and core-count guards.
  it("checks all multithreading preconditions and reports clear reasons", () => {
    assert.equal(isMtDisabled("?mt=0", ""), true);
    assert.equal(isMtDisabled("?mt=false", ""), true);
    assert.equal(isMtDisabled("", "#candle&mt=0"), true);
    assert.equal(isMtDisabled("?mt=1", "#candle"), false);

    const okEnv = {
      crossOriginIsolated: true,
      hasSharedArrayBuffer: true,
      isMainThread: false,
      hardwareConcurrency: 8,
      mtDisabled: false,
    };
    assert.equal(canUseThreads(okEnv), true);
    assert.equal(mtDisabledReason(okEnv), null);

    assert.equal(mtDisabledReason({ ...okEnv, mtDisabled: true }), "disabled via ?mt=0");
    assert.equal(mtDisabledReason({ ...okEnv, crossOriginIsolated: false }), "page not cross-origin isolated");
    assert.equal(mtDisabledReason({ ...okEnv, hasSharedArrayBuffer: false }), "SharedArrayBuffer unavailable");
    assert.equal(mtDisabledReason({ ...okEnv, isMainThread: true }), "main thread cannot block on atomics");
    assert.equal(mtDisabledReason({ ...okEnv, hardwareConcurrency: 1 }), "single-core device");
    assert.equal(canUseThreads({ ...okEnv, crossOriginIsolated: false }), false);
  });

  // Clamps recommended thread counts between 1 and MAX_AUTO_THREADS.
  it("clamps recommendedThreads cleanly", () => {
    assert.equal(DEFAULT_INITIAL_PAGES, 256);
    assert.equal(DEFAULT_MAX_PAGES, 16384);
    assert.equal(MAX_AUTO_THREADS, 8);
    assert.equal(recommendedThreads(16), 8);
    assert.equal(recommendedThreads(4), 4);
    assert.equal(recommendedThreads(1), 1);
    assert.equal(recommendedThreads(0), 1);
    assert.equal(recommendedThreads(NaN), 1);
  });
});

describe("wasiImports", () => {
  // Implements fd_write over SharedArrayBuffer, proc_exit throwing WasmExit, random_get, clocks, and thread-spawn.
  it("handles WASI snapshot calls and thread-spawn over SharedArrayBuffer memory", () => {
    const memory = new WebAssembly.Memory({ initial: 1, maximum: 2, shared: true });
    const writes = [];
    const spawns = [];
    const imports = wasiImports(memory, (arg) => {
      spawns.push(arg);
      return 7;
    }, {
      onWrite: (fd, text) => writes.push({ fd, text }),
    });

    assert.equal(imports.env.memory, memory);
    assert.equal(imports.wasi["thread-spawn"](1234), 7);
    assert.equal(spawns.join(","), "1234");

    // Write "hello\n" into shared linear memory and invoke fd_write.
    const msg = new TextEncoder().encode("hello\n");
    new Uint8Array(memory.buffer, 128, msg.length).set(msg);
    const dv = new DataView(memory.buffer);
    dv.setUint32(64, 128, true);
    dv.setUint32(68, msg.length, true);
    assert.equal(imports.wasi_snapshot_preview1.fd_write(1, 64, 1, 80), 0);
    assert.equal(dv.getUint32(80, true), msg.length);
    assert.deepEqual(writes, [{ fd: 1, text: "hello\n" }]);

    // proc_exit throws WasmExit with code.
    assert.throws(
      () => imports.wasi_snapshot_preview1.proc_exit(42),
      (err) => err instanceof WasmExit && err.code === 42,
    );

    // clock_time_get, clock_res_get, random_get, environ/args stubs, sched_yield.
    assert.equal(imports.wasi_snapshot_preview1.clock_time_get(0, 0n, 96), 0);
    assert.ok(dv.getBigUint64(96, true) > 0n);
    assert.equal(imports.wasi_snapshot_preview1.clock_time_get(1, 0n, 104), 0);
    assert.equal(imports.wasi_snapshot_preview1.clock_res_get(1, 112), 0);
    assert.equal(dv.getBigUint64(112, true), 1000n);
    assert.equal(imports.wasi_snapshot_preview1.random_get(256, 16), 0);
    assert.equal(imports.wasi_snapshot_preview1.environ_sizes_get(200, 204), 0);
    assert.equal(dv.getUint32(200, true), 0);
    assert.equal(imports.wasi_snapshot_preview1.environ_get(), 0);
    assert.equal(imports.wasi_snapshot_preview1.args_sizes_get(208, 212), 0);
    assert.equal(imports.wasi_snapshot_preview1.args_get(), 0);
    assert.equal(imports.wasi_snapshot_preview1.sched_yield(), 0);
    assert.equal(imports.wasi_snapshot_preview1.fd_close(), 0);
    assert.equal(imports.wasi_snapshot_preview1.fd_seek(1, 0n, 0, 224), 0);
    assert.equal(imports.wasi_snapshot_preview1.fd_fdstat_get(1, 240), 0);
    assert.equal(imports.wasi_snapshot_preview1.poll_oneoff(0, 0, 0, 280), 0);
  });
});

describe("bridge instantiate fallback chain", () => {
  // Tries .mt.wasm first when threads are enabled, then falls back to .simd.wasm, then scalar .wasm.
  it("falls back from mt to simd to scalar cleanly", async () => {
    const origFetch = globalThis.fetch;
    const simdBytes = buildScalarWasmBytes(22);
    const scalarBytes = buildScalarWasmBytes(11);
    const seenUrls = [];

    try {
      // 1) .mt.wasm 404 -> falls back to .simd.wasm (22).
      globalThis.fetch = async (url) => {
        const s = String(url);
        seenUrls.push(s);
        if (s.endsWith(".mt.wasm")) return new Response("missing", { status: 404 });
        if (s.endsWith(".simd.wasm")) {
          return new Response(simdBytes, { status: 200, headers: { "Content-Type": "application/wasm" } });
        }
        return new Response(scalarBytes, { status: 200, headers: { "Content-Type": "application/wasm" } });
      };
      const instSimd = await instantiate("https://example.test/pkg/fluids.wasm", {
        threads: true,
        simd: true,
        threadEnv: {
          crossOriginIsolated: true,
          hasSharedArrayBuffer: true,
          isMainThread: false,
          hardwareConcurrency: 4,
          mtDisabled: false,
        },
      });
      assert.equal(instSimd.exports.answer(), 22);
      assert.equal(seenUrls.join(","), "https://example.test/pkg/fluids.mt.wasm,https://example.test/pkg/fluids.simd.wasm");

      // 2) Both .mt.wasm and .simd.wasm 404 -> falls back to scalar .wasm (11).
      seenUrls.length = 0;
      globalThis.fetch = async (url) => {
        const s = String(url);
        seenUrls.push(s);
        if (s.endsWith(".mt.wasm") || s.endsWith(".simd.wasm")) {
          return new Response("missing", { status: 404 });
        }
        return new Response(scalarBytes, { status: 200, headers: { "Content-Type": "application/wasm" } });
      };
      const instScalar = await instantiate("https://example.test/pkg/fluids.wasm", {
        threads: true,
        simd: true,
        threadEnv: {
          crossOriginIsolated: true,
          hasSharedArrayBuffer: true,
          isMainThread: false,
          hardwareConcurrency: 4,
          mtDisabled: false,
        },
      });
      assert.equal(instScalar.exports.answer(), 11);
      assert.equal(
        seenUrls.join(","),
        "https://example.test/pkg/fluids.mt.wasm,https://example.test/pkg/fluids.simd.wasm,https://example.test/pkg/fluids.wasm",
      );

      // 3) mtDisabled skips .mt.wasm altogether.
      seenUrls.length = 0;
      const instNoMt = await instantiate("https://example.test/pkg/fluids.wasm", {
        threads: true,
        simd: false,
        mtDisabled: true,
      });
      assert.equal(instNoMt.exports.answer(), 11);
      assert.equal(seenUrls.join(","), "https://example.test/pkg/fluids.wasm");
    } finally {
      globalThis.fetch = origFetch;
    }
  });
});

describe("instantiateThreaded in Node worker_threads", () => {
  // Spawns real Node worker_threads over shared WebAssembly.Memory and executes wasi_thread_start atomically.
  it("runs hand-assembled shared-memory module across real worker threads", async () => {
    const wasmBytes = buildSharedAtomicWasmBytes();
    const module = await WebAssembly.compile(wasmBytes);
    const workerScript = `
      const { parentPort } = require("node:worker_threads");
      let inst = null;
      parentPort.on("message", async (msg) => {
        try {
          if (msg.type === "init") {
            inst = await WebAssembly.instantiate(msg.module, {
              env: { memory: msg.memory },
              wasi: { "thread-spawn": () => -1 },
            });
            parentPort.postMessage({ type: "ready" });
            return;
          }
          if (msg.type === "start") {
            inst.exports.wasi_thread_start(msg.tid, msg.arg);
            parentPort.postMessage({ type: "done", tid: msg.tid });
          }
        } catch (err) {
          parentPort.postMessage({ type: "error", error: String(err) });
        }
      });
    `;

    const hosted = await instantiateThreaded(module, 4, {
      initialPages: 1,
      maximumPages: 16,
      createWorker: () => new NodeWorker(workerScript, { eval: true }),
    });

    try {
      const i32 = new Int32Array(hosted.memory.buffer);
      // `_initialize()` ran once on the owning instance and wrote 1 at byte offset 64 (word 16).
      assert.equal(Atomics.load(i32, 16), 1);

      // Spawn 3 worker threads targeting byte offset 128 (word 32 = tid sum, word 33 = completion count).
      const t1 = hosted.exports.spawn_worker(128);
      const t2 = hosted.exports.spawn_worker(128);
      const t3 = hosted.exports.spawn_worker(128);
      assert.deepEqual([t1, t2, t3], [1, 2, 3]);

      const deadline = Date.now() + 5000;
      while (Atomics.load(i32, 33) < 3 && Date.now() < deadline) {
        await new Promise((r) => setTimeout(r, 5));
      }
      assert.equal(Atomics.load(i32, 33), 3);
      assert.equal(Atomics.load(i32, 32), 1 + 2 + 3);
    } finally {
      hosted.terminate();
    }
  });
});

describe("worker init and bench hook helpers", () => {
  // initializeWorkerSession configures thread pool on threaded exports and reports mtReason on single-thread fallback.
  it("negotiates threads in initializeWorkerSession and resolves payloads in resolveWorkerInitPayload", async () => {
    let setThreadsArg = 0;
    const pool = new TransferPool(2);
    const session = await initializeWorkerSession({
      msg: { engine: "fluids", adapter: "raw", threads: 4, simd: true, mtDisabled: false },
      loadExports: async () => ({
        exports: {
          fluids_abi_version: () => 5,
          fluids_set_threads: (n) => {
            setThreadsArg = n;
            return n;
          },
        },
        isThreaded: true,
        threads: 4,
        terminate: () => {},
      }),
      pool,
      nowMs: () => 0,
    });
    assert.equal(setThreadsArg, 4);
    assert.equal(session.activeThreads, 4);
    assert.equal(session.mtReason, null);
    assert.equal(session.ackResult.abiVersion, 5);

    const payload = await resolveWorkerInitPayload({
      wasmUrl: new URL("https://example.test/pkg/fluids.wasm"),
      wasmBytes: new Uint8Array([1, 2, 3, 4]),
      threads: true,
      mtDisabled: true,
    });
    assert.equal(payload.resolvedUrl, "https://example.test/pkg/fluids.wasm");
    assert.equal(payload.transfer.length, 1);
    assert.equal(payload.bytesPayload.byteLength, 4);
  });

  // createFluidsBenchHook drives both worker and main-thread fixed-step parity runs.
  it("runs fixed steps via worker and main-thread fallback in createFluidsBenchHook", async () => {
    let stopped = 0;
    const cmds = [];
    const workerHook = createFluidsBenchHook({
      runtime: { stopLoops: () => { stopped += 1; } },
      fluids: null,
      isWorker: true,
      worker: {
        async cmd(op, args) {
          cmds.push(op);
          if (op === "advance") return { stepMs: 4.2 };
          if (op === "fingerprint") return { fingerprintHex: "0123456789abcdef", threads: 8 };
          return { ok: true, args };
        },
      },
      threads: 8,
      isolated: true,
    });
    const resW = await workerHook.runFixedSteps({ steps: 2, nx: 24 });
    assert.equal(stopped, 1);
    assert.equal(resW.fingerprintHex, "0123456789abcdef");
    assert.equal(resW.threads, 8);
    assert.equal(resW.stepSamplesMs.length, 2);
    assert.equal(cmds.join(","), "create,advance,advance,fingerprint");

    let freed = false;
    const mainHook = createFluidsBenchHook({
      runtime: { stopLoops: () => {} },
      fluids: {
        room: () => ({ handle: 7, advance: () => {}, free: () => { freed = true; } }),
        w: { fluids_fingerprint: () => 0x1234n },
      },
      isWorker: false,
      worker: null,
      threads: 1,
      isolated: false,
    });
    const resM = await mainHook.runFixedSteps({ steps: 2, nx: 24 });
    assert.equal(freed, true);
    assert.equal(resM.fingerprintHex, "0000000000001234");
    assert.equal(resM.threads, 1);
    assert.equal(resM.crossOriginIsolated, false);
  });

  // evaluateMtParityResult passes on matching hashes with positive timings and rejects hash mismatches or missing isolation.
  it("evaluates MT parity hashes, speedup, and isolation requirement cleanly", () => {
    const pass = evaluateMtParityResult({
      single: { fingerprintHex: "625b39e6a1f1733c", medianStepMs: 30, steps: 200 },
      mt: { fingerprintHex: "625b39e6a1f1733c", medianStepMs: 10, crossOriginIsolated: true, steps: 200 },
      isolate: true,
    });
    assert.equal(pass.ok, true);
    assert.equal(pass.differingHashes, 0);
    assert.equal(pass.speedup, 3);

    const mismatch = evaluateMtParityResult({
      single: { fingerprintHex: "aaaaaaaaaaaaaaaa", medianStepMs: 30, steps: 200 },
      mt: { fingerprintHex: "bbbbbbbbbbbbbbbb", medianStepMs: 10, crossOriginIsolated: false, steps: 200 },
      isolate: true,
    });
    assert.equal(mismatch.ok, false);
    assert.equal(mismatch.differingHashes, 1);
    assert.equal(mismatch.failures.length, 2);
  });

  // Builds demo URLs and bench globals for both sea and fluids parity legs.
  it("builds legConfigFor URLs and bench globals for sea and fluids", () => {
    assert.deepEqual(legConfigFor("sea", 8080, 64, true), {
      url: "http://127.0.0.1:8080/site/demos/sea/index.html?sim=cpu&mt=0#sim=cpu",
      benchGlobal: "__seaBench",
    });
    assert.deepEqual(legConfigFor("sea", 8080, 64, false), {
      url: "http://127.0.0.1:8080/site/demos/sea/index.html?sim=cpu#sim=cpu",
      benchGlobal: "__seaBench",
    });
    assert.deepEqual(legConfigFor("fluids", 8080, 48, true), {
      url: "http://127.0.0.1:8080/site/demos/fluids/index.html?sim=cpu&res=48&mt=0#view=candle&res=48",
      benchGlobal: "__fluidsBench",
    });
  });

  // runMtParityBench rejects unsupported slugs and runs both legs via injected Playwright to emit a verified report.
  it("runs runMtParityBench with mocked Playwright and validates output JSON", async () => {
    await assert.rejects(
      () => runMtParityBench({ mtParity: "dunes" }, process.cwd(), { loadPlaywright: () => ({}) }),
      /supports "fluids"/,
    );

    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "mt-parity-test-"));
    try {
      const report = await runMtParityBench(
        { mtParity: "fluids", mtSteps: 4, mtRes: 24, isolate: true, out: "out/parity.json" },
        tmpDir,
        {
          loadPlaywright: () => ({
            chromium: {
              async launch() {
                return {
                  version: () => "145.0",
                  async newPage() {
                    let currentUrl = "";
                    return {
                      on() {},
                      async goto(u) { currentUrl = u; },
                      async waitForFunction() {},
                      async evaluate() {
                        const isSingle = currentUrl.includes("mt=0");
                        return {
                          fingerprintHex: "64cd59a695a4c861",
                          threads: isSingle ? 1 : 8,
                          crossOriginIsolated: true,
                          stepSamplesMs: isSingle ? [30, 32, 31, 30] : [10, 11, 10, 10],
                          readout: isSingle ? "1 thread (?mt=0)" : "8 threads",
                        };
                      },
                      async close() {},
                    };
                  },
                  async close() {},
                };
              },
            },
          }),
        },
      );
      assert.equal(report.ok, true);
      assert.equal(report.differingHashes, 0);
      assert.ok(report.speedup > 2.5);
      const written = JSON.parse(fs.readFileSync(path.join(tmpDir, "out/parity.json"), "utf8"));
      assert.equal(written.single.fingerprintHex, "64cd59a695a4c861");
      assert.equal(written.mt.threads, 8);
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });
});
