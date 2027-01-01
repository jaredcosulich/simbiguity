import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import { Worker as NodeWorker } from "node:worker_threads";

import { instantiateThreaded } from "../js/engines/wasm-threads.js";
import { Waves } from "../js/simbiguity-waves.js";

async function runOceanFixture(relPath) {
  const wasmBytes = fs.readFileSync(new URL(relPath, import.meta.url));
  const { instance } = await WebAssembly.instantiate(wasmBytes, {});
  const ocean = new Waves(instance.exports).ocean({
    windSpeed: 9.0,
    depth: 80.0,
    fetch: 250000.0,
    hour: 18.85,
    seed: 42,
  });
  for (let i = 0; i < 8; i++) ocean.step(0.25);
  const samples = [
    ocean.heightAt(0.0, 0.0),
    ocean.heightAt(7.5, -13.25),
    ocean.velocityYAt(7.5, -13.25),
    ocean.significantHeight(),
    ocean.dominantWavelength(),
    ocean.phaseSpeed(),
    ocean.buoyHeight(),
    ocean.buoyTiltDeg(),
    ocean.foamCoverage(),
  ];
  const fingerprint = ocean.fingerprint();
  ocean.free();
  let hash = 0xcbf29ce484222325n;
  const buf = new ArrayBuffer(8);
  const f64 = new Float64Array(buf);
  const u8 = new Uint8Array(buf);
  for (const v of samples) {
    f64[0] = v;
    for (let i = 0; i < 8; i++) {
      hash ^= BigInt(u8[i]);
      hash = BigInt.asUintN(64, hash * 0x100000001b3n);
    }
  }
  return { samples, hash, fingerprint };
}

function createNodeWasmThreadWorker(wasiModuleUrl) {
  const script = `
    const { parentPort } = require("node:worker_threads");
    let inst = null;
    async function ensureInst(module, memory) {
      if (inst) return inst;
      const { wasiImports } = await import(${JSON.stringify(wasiModuleUrl)});
      inst = await WebAssembly.instantiate(module, wasiImports(memory, () => -1));
      return inst;
    }
    parentPort.on("message", async (msg) => {
      try {
        if (msg.type === "init") {
          await ensureInst(msg.module, msg.memory);
          parentPort.postMessage({ type: "ready" });
          return;
        }
        if (msg.type === "start") {
          inst.exports.wasi_thread_start(msg.tid, msg.arg);
          parentPort.postMessage({ type: "done", tid: msg.tid });
          return;
        }
        if (msg.type === "run") {
          const i = await ensureInst(msg.module, msg.memory);
          i.exports.wasi_thread_start(msg.tid, msg.arg);
          parentPort.postMessage({ type: "done", tid: msg.tid });
        }
      } catch (err) {
        parentPort.postMessage({ type: "error", error: err?.message ?? String(err) });
      }
    });
  `;
  return new NodeWorker(script, { eval: true });
}

describe("Ocean", () => {
  // Plan acceptance test: compiled scalar and SIMD WASM ocean builds produce
  // identical wave samples and the exact bit-identical FNV-1a sample hash as
  // the native Rust ocean_deterministic test.
  it("ocean_deterministic matches native Rust bit-for-bit in WASM", async () => {
    const { samples: scalarSamples, hash, fingerprint: scalarFp } = await runOceanFixture(
      "../pkg/simbiguity_waves_wasm.wasm",
    );
    assert.equal(hash.toString(), "467032317834247188");
    const { samples: simdSamples, hash: simdHash, fingerprint: simdFp } = await runOceanFixture(
      "../pkg/simbiguity_waves_wasm.simd.wasm",
    );
    assert.deepEqual(simdSamples, scalarSamples);
    assert.equal(simdHash.toString(), hash.toString());
    assert.equal(simdFp, scalarFp);
  });

  // Verifies compiled multithreaded waves WASM matches serial bit-for-bit across 1, 2, and 4 Node worker threads.
  it("simbiguity_waves_wasm.mt.wasm matches serial fingerprint across 1 2 and 4 threads", async () => {
    const mtUrl = new URL("../pkg/simbiguity_waves_wasm.mt.wasm", import.meta.url);
    const mtBytes = fs.readFileSync(mtUrl);
    const module = await WebAssembly.compile(mtBytes);
    const wasiUrl = new URL("../js/engines/wasm-threads.js", import.meta.url).href;
    const hosted = await instantiateThreaded(module, 4, {
      createWorker: () => createNodeWasmThreadWorker(wasiUrl),
    });
    try {
      const waves = new Waves(hosted.exports);

      const runAt = async (requested, expected) => {
        assert.equal(waves.setThreads(requested), expected);
        assert.equal(waves.threads(), expected);
        const ocean = waves.ocean({
          windSpeed: 9.0,
          depth: 80.0,
          fetch: 250000.0,
          hour: 18.85,
          seed: 42,
        });
        for (let i = 0; i < 30; i++) ocean.step(1 / 60);
        const fp = ocean.fingerprint();
        ocean.free();
        // Yield briefly so exiting ThreadPool workers post their "done" message
        // back to the idle pool before the next thread count is configured.
        waves.setThreads(1);
        await new Promise((r) => setTimeout(r, 20));
        return fp;
      };

      const fp1 = await runAt(1, 1);
      const fp2 = await runAt(2, 2);
      const fp4 = await runAt(8, 4);
      assert.notEqual(fp1, 0n);
      assert.equal(fp2, fp1);
      assert.equal(fp4, fp1);

      // Compare against single-threaded SIMD WASM over the exact same 30 steps.
      const simdBytes = fs.readFileSync(new URL("../pkg/simbiguity_waves_wasm.simd.wasm", import.meta.url));
      const { instance: simdInst } = await WebAssembly.instantiate(simdBytes, {});
      const simdOcean = new Waves(simdInst.exports).ocean({
        windSpeed: 9.0,
        depth: 80.0,
        fetch: 250000.0,
        hour: 18.85,
        seed: 42,
      });
      for (let i = 0; i < 30; i++) simdOcean.step(1 / 60);
      const fpSimd = simdOcean.fingerprint();
      simdOcean.free();
      assert.equal(fp4, fpSimd);
    } finally {
      hosted.terminate();
    }
  });
});
