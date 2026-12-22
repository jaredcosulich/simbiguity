// Unit tests for site/demos/circuit-3d-parallel/demo.js:
// verifies wireParallelFrameLoop advances and presents once per rAF without
// double-presenting on orbit/camera drags and meets the 60 fps p95 budget.

import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import { loadCircuitsView } from "../../js/engines/circuits-view.js";
import { FramePacer } from "../../js/frame-pacer.js";
import { wireParallelFrameLoop } from "./demo.js";

const PKG_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..", "pkg");

function buildParallelCircuitView(Circuit3D, w) {
  const buf = new Uint32Array(200);
  let pos = 0;
  buf[pos++] = 5;
  buf[pos++] = 9;
  const putF64 = (v) => {
    const u32 = new Uint32Array(new Float64Array([v]).buffer);
    buf[pos++] = u32[0];
    buf[pos++] = u32[1];
  };
  buf[pos++] = 1; buf[pos++] = 1; buf[pos++] = 0; buf[pos++] = -2 >>> 0; buf[pos++] = 0; buf[pos++] = 0; putF64(24.0);
  buf[pos++] = 3; buf[pos++] = 1; buf[pos++] = 2; buf[pos++] = 0; buf[pos++] = 0; buf[pos++] = 0; putF64(12.0); putF64(6.0);
  buf[pos++] = 2; buf[pos++] = 2; buf[pos++] = 4; buf[pos++] = 2; buf[pos++] = -2 >>> 0; buf[pos++] = 0; buf[pos++] = 1;
  buf[pos++] = 3; buf[pos++] = 4; buf[pos++] = 0; buf[pos++] = 4; buf[pos++] = -2 >>> 0; buf[pos++] = 0; putF64(12.0); putF64(6.0);
  buf[pos++] = 3; buf[pos++] = 2; buf[pos++] = 0; buf[pos++] = 4; buf[pos++] = 2; buf[pos++] = 0; putF64(12.0); putF64(6.0);
  buf[pos++] = 4; buf[pos++] = 0; buf[pos++] = 0; buf[pos++] = 4;
  buf[pos++] = -2 >>> 0; buf[pos++] = 0; buf[pos++] = 4; buf[pos++] = 2; buf[pos++] = 4; buf[pos++] = 0; buf[pos++] = 4; buf[pos++] = -2 >>> 0;
  buf[pos++] = 4; buf[pos++] = 1; buf[pos++] = 1; buf[pos++] = 2;
  buf[pos++] = -2 >>> 0; buf[pos++] = 0; buf[pos++] = 0; buf[pos++] = 0;
  buf[pos++] = 4; buf[pos++] = 2; buf[pos++] = 2; buf[pos++] = 3;
  buf[pos++] = 0; buf[pos++] = 0; buf[pos++] = 2; buf[pos++] = -2 >>> 0; buf[pos++] = 4; buf[pos++] = 2;
  buf[pos++] = 4; buf[pos++] = 4; buf[pos++] = 4; buf[pos++] = 2;
  buf[pos++] = 2; buf[pos++] = -2 >>> 0; buf[pos++] = 4; buf[pos++] = -2 >>> 0;

  const ptr = w.circuits_view_mem_alloc(pos * 4);
  new Uint32Array(w.memory.buffer, ptr, pos).set(buf.subarray(0, pos));
  const handle = w.circuits_view_new_from_layout(ptr, pos);
  w.circuits_view_mem_free(ptr, pos * 4);
  assert.ok(handle > 0, "parallel circuit layout handle must be non-zero");
  const view = new Circuit3D({ handle });
  view.setCamera(25, 38, 15);
  return view;
}

function makeFakeCanvas() {
  const listeners = new Map();
  return {
    clientWidth: 640,
    clientHeight: 400,
    width: 640,
    height: 400,
    listeners,
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 640, height: 400 }),
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, []);
      listeners.get(type).push(fn);
    },
    setPointerCapture() {},
    releasePointerCapture() {},
    focus() {},
    emit(type, ev) {
      for (const fn of listeners.get(type) || []) fn(ev);
    },
  };
}

function makeFakeView() {
  return {
    advanced: [],
    seeks: [],
    orbits: [],
    toggled: 0,
    advance(dt) { this.advanced.push(dt); },
    seek(t) { this.seeks.push(t); },
    orbit(dx, dy) { this.orbits.push([dx, dy]); },
    zoom() {},
    setCamera() {},
    toggle() { this.toggled += 1; },
    pick() { return null; },
  };
}

describe("wireParallelFrameLoop", () => {
  // Renders once initially and once per rAF while animated, without double-drawing during orbit drags.
  it("renders once per rAF and avoids double-present on orbit while animated", () => {
    const canvas = makeFakeCanvas();
    const view = makeFakeView();
    const rafs = [];
    let clock = 0;
    let draws = 0;

    const handle = wireParallelFrameLoop({
      canvas,
      view,
      draw: () => { draws += 1; },
      frozen: false,
      fixedTime: null,
      pacer: new FramePacer({ budgetMs: 1000 / 60 }),
      raf: (cb) => rafs.push(cb),
      now: () => clock,
    });

    assert.equal(draws, 1);
    assert.equal(rafs.length, 1);

    // Orbit drag during live animation must not trigger an extra synchronous draw.
    canvas.emit("pointerdown", { button: 0, pointerId: 1, clientX: 100, clientY: 100 });
    canvas.emit("pointermove", { buttons: 1, pointerId: 1, clientX: 140, clientY: 110 });
    canvas.emit("pointerup", { pointerId: 1, clientX: 140, clientY: 110 });
    assert.ok(view.orbits.length > 0);
    assert.equal(draws, 1);

    // Prime first rAF timestamp at t = 0, then advance one 60 Hz frame.
    rafs.shift()(0);
    clock = 16.67;
    rafs.shift()(clock);
    assert.equal(view.advanced.length, 1);
    assert.equal(draws, 3);

    handle.stop();
  });

  // In frozen #t= mode, seeks fixedTime and redraws synchronously on orbit and Space key toggle without starting rAF.
  it("handles frozen mode redraws on orbit and key toggle without rAF loop", () => {
    const canvas = makeFakeCanvas();
    const view = makeFakeView();
    const rafs = [];
    let draws = 0;

    wireParallelFrameLoop({
      canvas,
      view,
      draw: () => { draws += 1; },
      frozen: true,
      fixedTime: 1.5,
      raf: (cb) => rafs.push(cb),
    });

    assert.equal(draws, 1);
    assert.equal(rafs.length, 0);

    canvas.emit("keydown", { key: " ", code: "Space", preventDefault() {} });
    assert.equal(view.toggled, 1);
    assert.deepEqual(view.seeks, [1.5]);
    assert.equal(draws, 2);
  });

  // Target acceptance test circuit_3d_parallel_frame_ms_p95: drives 60 real simbiguity_circuits_view_wasm advance + frame encode cycles through wireParallelFrameLoop and pins p95 frame time <= 16.7 ms with exactly one draw per rAF.
  it("circuit_3d_parallel_frame_ms_p95", async () => {
    const wasmBytes = await readFile(path.join(PKG_DIR, "simbiguity_circuits_view_wasm.wasm"));
    const { Circuit3D, bridge: { exports: w } } = await loadCircuitsView(wasmBytes);
    const view = buildParallelCircuitView(Circuit3D, w);
    const canvas = makeFakeCanvas();
    const rafs = [];
    let clock = 0;
    let draws = 0;
    let lastWords = 0;
    const pacer = new FramePacer({ budgetMs: 1000 / 60 });

    const handle = wireParallelFrameLoop({
      canvas,
      view,
      draw: () => {
        const cmds = view.frame(640, 400);
        lastWords = cmds.length;
        draws += 1;
      },
      frozen: false,
      fixedTime: null,
      pacer,
      raf: (cb) => rafs.push(cb),
      now: () => clock,
    });

    // Prime rAF baseline at t = 0, then measure 60 consecutive 60 Hz WASM advance + encode frames.
    rafs.shift()(0);
    const frameCosts = [];
    for (let i = 1; i <= 60; i++) {
      clock = i * (1000 / 60);
      const t0 = performance.now();
      const cb = rafs.shift();
      assert.equal(typeof cb, "function");
      cb(clock);
      frameCosts.push(performance.now() - t0);
    }

    // 1 initial paint + 1 prime frame + 60 rAF frames = 62 draws (1 per rAF, never doubled).
    assert.equal(draws, 62);
    assert.ok(lastWords > 0, "expected real WebGL2 draw command buffer from Circuit3D.frame");

    const sorted = frameCosts.slice().sort((a, b) => a - b);
    const p95 = sorted[Math.floor(sorted.length * 0.95)];
    assert.ok(p95 <= 16.7, `expected real WASM p95 frame <= 16.7 ms, got ${p95.toFixed(3)} ms`);
    handle.stop();
    view.free();
  });
});
