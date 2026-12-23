import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  STICK_DEAD_ZONE,
  STICK_RADIUS_PX,
  STICK_REGION_H_FRAC,
  STICK_REGION_W_FRAC,
  bindTouchWalk,
  combineMoveVectors,
  regionFor,
  stickVector,
} from "./touch-walk.js";

function makeFakeCanvasAndDoc(width = 390, height = 844) {
  const listeners = new Map();
  const appended = [];
  const parentElement = {
    children: appended,
    appendChild(el) { appended.push(el); },
  };
  const captured = [];
  const canvas = {
    clientWidth: width,
    clientHeight: height,
    parentElement,
    captured,
    getBoundingClientRect: () => ({ left: 0, top: 0, width, height }),
    setPointerCapture: (id) => captured.push(id),
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, []);
      listeners.get(type).push(fn);
    },
    removeEventListener(type, fn) {
      const list = listeners.get(type);
      if (!list) return;
      const idx = list.indexOf(fn);
      if (idx >= 0) list.splice(idx, 1);
    },
    emit(type, ev) {
      for (const fn of [...(listeners.get(type) || [])]) fn(ev);
    },
    listenerCount(type) {
      return (listeners.get(type) || []).length;
    },
  };
  const doc = {
    createElement(tag) {
      let removed = false;
      const children = [];
      const attrs = {};
      return {
        tag,
        className: "",
        dataset: {},
        style: {},
        hidden: false,
        attrs,
        children,
        setAttribute(k, v) { attrs[k] = v; },
        appendChild(c) { children.push(c); },
        remove() { removed = true; },
        get removed() { return removed; },
      };
    },
  };
  return { canvas, doc, appended };
}

describe("stickVector", () => {
  // Required acceptance test touch_stick_full_deflection_forward: dragging straight up by radius gives forward 1.0, strafe 0.
  it("touch_stick_full_deflection_forward", () => {
    assert.equal(STICK_RADIUS_PX, 56);
    assert.equal(STICK_DEAD_ZONE, 0.15);
    const vec = stickVector(0, -56, 56, 0.15);
    assert.ok(Math.abs(vec.forward - 1.0) <= 0.01, `expected forward 1.0, got ${vec.forward}`);
    assert.ok(Math.abs(vec.strafe) <= 1e-9, `expected strafe 0, got ${vec.strafe}`);

    // Dragging beyond radius saturates cleanly at magnitude 1.
    const clamped = stickVector(200, 0, 56, 0.15);
    assert.equal(clamped.forward, 0);
    assert.equal(clamped.strafe, 1);

    // Dragging down moves backward; invalid inputs stay still.
    assert.equal(stickVector(0, 56, 56, 0.15).forward, -1);
    assert.deepEqual(stickVector(Number.NaN, 0, 56, 0.15), { forward: 0, strafe: 0 });
    assert.deepEqual(stickVector(10, 10, 0, 0.15), { forward: 0, strafe: 0 });
  });

  // Required acceptance test touch_stick_dead_zone_is_still: deflection below 15 percent of radius outputs zero motion.
  it("touch_stick_dead_zone_is_still", () => {
    assert.deepEqual(stickVector(0, 0, 56, 0.15), { forward: 0, strafe: 0 });
    assert.deepEqual(stickVector(0, -8, 56, 0.15), { forward: 0, strafe: 0 });
    assert.deepEqual(stickVector(5, 5, 56, 0.15), { forward: 0, strafe: 0 });

    // Just outside dead zone ramps smoothly from zero.
    const gentle = stickVector(0, -28, 56, 0.15);
    assert.ok(gentle.forward > 0 && gentle.forward < 0.6);
    assert.equal(gentle.strafe, 0);
  });
});

describe("regionFor and combineMoveVectors", () => {
  // Classifies the bottom-left 35 by 45 percent quadrant as stick and everywhere else as look.
  it("classifies bottom-left quadrant as stick and rest of viewport as look", () => {
    assert.equal(STICK_REGION_W_FRAC, 0.35);
    assert.equal(STICK_REGION_H_FRAC, 0.45);
    const w = 390;
    const h = 844;
    assert.equal(regionFor(60, 760, w, h), "stick");
    assert.equal(regionFor(0, h, w, h), "stick");
    assert.equal(regionFor(250, 760, w, h), "look");
    assert.equal(regionFor(60, 200, w, h), "look");
    assert.equal(regionFor(10, 10, 0, h), "look");
    assert.equal(regionFor(Number.NaN, 760, w, h), "look");
  });

  // Sums keyboard and touch movement axes and clamps each component to minus one through one.
  it("sums and clamps keyboard and touch movement vectors", () => {
    assert.deepEqual(combineMoveVectors(1, 0, 0.8, -0.5), [1, -0.5]);
    assert.deepEqual(combineMoveVectors(-1, -1, -0.5, -0.5), [-1, -1]);
    assert.deepEqual(combineMoveVectors(0, 0, 0.4, 0.25), [0.4, 0.25]);
    assert.deepEqual(combineMoveVectors(undefined, null, 0, 0), [0, 0]);
  });
});

describe("bindTouchWalk", () => {
  // Supports simultaneous thumb-stick walking and second-finger look while ignoring mouse pointers.
  it("tracks multi-touch stick and look independently and ignores mouse pointers", () => {
    const { canvas, doc, appended } = makeFakeCanvasAndDoc(390, 844);
    let moves = [];
    let looks = [];
    let touchStarts = 0;

    const ctrl = bindTouchWalk(canvas, {
      doc,
      visible: true,
      lookRadPerPx: 0.01,
      onTouchStart: () => { touchStarts += 1; },
      onMove: (f, s) => { moves = moves.concat([[f, s]]); },
      onLook: (dy, dp) => { looks = looks.concat([[dy, dp]]); },
    });

    // Overlay is created with >= 48 px hit size and visible when requested.
    assert.equal(appended.length, 1);
    assert.equal(ctrl.overlay, appended[0]);
    assert.equal(appended[0].hidden, false);

    // Mouse events are ignored completely so desktop mouse look never double-fires.
    canvas.emit("pointerdown", { pointerType: "mouse", pointerId: 1, clientX: 60, clientY: 760 });
    canvas.emit("pointermove", { pointerType: "mouse", pointerId: 1, clientX: 60, clientY: 700 });
    assert.equal(moves.length, 0);
    assert.equal(looks.length, 0);
    assert.equal(touchStarts, 0);

    // Finger 1 touches bottom-left stick and drags upward; finger 2 touches upper-right and drags to look.
    canvas.emit("pointerdown", { pointerType: "touch", pointerId: 10, clientX: 60, clientY: 760 });
    canvas.emit("pointermove", { pointerType: "touch", pointerId: 10, clientX: 60, clientY: 704 });
    assert.equal(ctrl.isActive(), true);
    assert.ok(Math.abs(ctrl.getVector().forward - 1.0) < 1e-9);

    canvas.emit("pointerdown", { pointerType: "touch", pointerId: 11, clientX: 280, clientY: 300 });
    canvas.emit("pointermove", { pointerType: "touch", pointerId: 11, clientX: 300, clientY: 290 });
    assert.deepEqual(looks, [[-0.2, 0.1]]);
    // Stick stays active while second finger turns the camera.
    assert.equal(ctrl.isActive(), true);
    assert.equal(touchStarts, 2);

    // Lifting look finger does not stop walking; lifting stick finger resets movement to zero.
    canvas.emit("pointerup", { pointerType: "touch", pointerId: 11 });
    assert.equal(ctrl.isActive(), true);
    canvas.emit("pointerup", { pointerType: "touch", pointerId: 10 });
    assert.equal(ctrl.isActive(), false);
    assert.deepEqual(ctrl.getVector(), { forward: 0, strafe: 0 });

    // setVisible toggles overlay visibility and destroy removes listeners and DOM node.
    ctrl.setVisible(false);
    assert.equal(appended[0].hidden, true);
    ctrl.destroy();
    assert.equal(appended[0].removed, true);
    assert.equal(canvas.listenerCount("pointerdown"), 0);
  });
});
