import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  MAX_CONSECUTIVE_ERROR_REDRAWS,
  createGpuErrorRecovery,
} from "./gpu-error-recovery.js";

function makeFakeDevice() {
  const listeners = new Map();
  return {
    listeners,
    addEventListener(type, fn) {
      listeners.set(type, fn);
    },
    removeEventListener(type, fn) {
      if (listeners.get(type) === fn) listeners.delete(type);
    },
    emit(type, ev = {}) {
      listeners.get(type)?.(ev);
    },
  };
}

describe("createGpuErrorRecovery", () => {
  // Increments error count, invokes onGpuError, flags needsRedraw, and triggers onRequestRedraw on uncapturederror.
  it("counts uncapturederror events and schedules a recovery redraw", () => {
    const device = makeFakeDevice();
    let seen = [];
    let requests = 0;
    const rec = createGpuErrorRecovery({
      device,
      onGpuError: (count, ev) => {
        seen = seen.concat([[count, ev.message]]);
      },
      onRequestRedraw: () => {
        requests += 1;
      },
    });
    assert.equal(rec.count(), 0);
    assert.equal(rec.needsRedraw(), false);
    assert.equal(rec.consumeRedraw(), false);

    device.emit("uncapturederror", { message: "submit rejected" });
    assert.equal(rec.count(), 1);
    assert.deepEqual(seen, [[1, "submit rejected"]]);
    assert.equal(rec.needsRedraw(), true);
    assert.equal(requests, 1);

    assert.equal(rec.consumeRedraw(), true);
    assert.equal(rec.needsRedraw(), false);
    assert.equal(rec.consumeRedraw(), false);
  });

  // Caps consecutive error-triggered redraws without intervening active frames and resets the cap on noteActiveFrame.
  it("caps consecutive error redraws until noteActiveFrame resets the counter", () => {
    const device = makeFakeDevice();
    let requests = 0;
    const rec = createGpuErrorRecovery({
      device,
      maxErrorRedraws: 2,
      onRequestRedraw: () => {
        requests += 1;
      },
    });

    device.emit("uncapturederror", {});
    assert.equal(rec.consumeRedraw(), true);
    device.emit("uncapturederror", {});
    assert.equal(rec.consumeRedraw(), true);
    assert.equal(requests, 2);

    // Third consecutive error increments count but does not spin endlessly.
    device.emit("uncapturederror", {});
    assert.equal(rec.count(), 3);
    assert.equal(rec.needsRedraw(), false);
    assert.equal(requests, 2);

    // Normal active frame resets consecutive error cap so future errors can recover again.
    rec.noteActiveFrame();
    device.emit("uncapturederror", {});
    assert.equal(rec.count(), 4);
    assert.equal(rec.needsRedraw(), true);
    assert.equal(requests, 3);
  });

  // Allows markDirty to clear the consecutive cap and request a fresh redraw even after cap exhaustion.
  it("resets error cap and requests redraw on markDirty", () => {
    const device = makeFakeDevice();
    let requests = 0;
    const rec = createGpuErrorRecovery({
      device,
      maxErrorRedraws: 1,
      onRequestRedraw: () => {
        requests += 1;
      },
    });
    device.emit("uncapturederror", {});
    assert.equal(rec.consumeRedraw(), true);
    device.emit("uncapturederror", {});
    assert.equal(rec.needsRedraw(), false);

    rec.markDirty();
    assert.equal(rec.needsRedraw(), true);
    assert.equal(requests, 2);
    assert.equal(rec.consumeRedraw(), true);
  });

  // Detaches the device listener on dispose and handles missing devices or invalid cap values safely.
  it("detaches device listener on dispose and handles null device or invalid cap", () => {
    const device = makeFakeDevice();
    const rec = createGpuErrorRecovery({ device, maxErrorRedraws: 0 });
    assert.equal(device.listeners.has("uncapturederror"), true);
    rec.dispose();
    assert.equal(device.listeners.has("uncapturederror"), false);
    device.emit("uncapturederror", {});
    assert.equal(rec.count(), 0);

    const noDev = createGpuErrorRecovery();
    assert.equal(MAX_CONSECUTIVE_ERROR_REDRAWS, 4);
    assert.equal(noDev.count(), 0);
    noDev.markDirty();
    assert.equal(noDev.consumeRedraw(), true);
    noDev.dispose();
  });
});
