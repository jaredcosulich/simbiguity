import "../demos/sandbox/setup.js";
import { test, describe, it, beforeEach } from "node:test";
import assert from "node:assert";
import fs from 'node:fs/promises';
import { Sandbox } from "../demos/sandbox/sandbox-api.js";

let wasmBytes;
async function getSandbox() {
  if (!wasmBytes) {
    wasmBytes = await fs.readFile(new URL('../pkg/simbiguity_circuits_view_wasm.wasm', import.meta.url));
  }
  return await Sandbox.load(wasmBytes);
}

describe("Sandbox API", () => {
  // Sandbox API initialization succeeds
  it("initializes without errors", async () => {
    const s = await getSandbox();
    assert.ok(s);
    s.destroy();
  });

  // Sandbox API place pickCell and remove work
  it("handles place, pickCell, and remove", async () => {
    const s = await getSandbox();
    s.place(1, 0, 0, 0);
    const p = s.pickCell(0, 0, 100, 100);
    s.remove(0, 0);
    assert.ok(p);
    s.destroy();
  });

  // Sandbox API values can be set and undone
  it("handles setValue, undo, redo, reset", async () => {
    const s = await getSandbox();
    s.setValue(0, 0, 10.0);
    s.undo();
    s.redo();
    s.reset();
    assert.ok(s);
    s.destroy();
  });

  // Sandbox API text methods work
  it("handles issueText and share", async () => {
    const s = await getSandbox();
    assert.equal(typeof s.issueText(), 'string');
    assert.equal(typeof s.share(), 'string');
    s.destroy();
  });

  // Sandbox API cell data accesses work
  it("handles partCell and partInfo", async () => {
    const s = await getSandbox();
    s.place(1, 0, 0, 0); // place a battery
    const cell = s.partCell(1);
    assert.ok(cell);
    const info = s.partInfo(1);
    assert.ok(info);
    s.destroy();
  });

  // Real WASM partInfo reports live 1/3 A and 9 V for a 9 V battery and 9 V 3 W bulb and null for invalid ids
  it("partInfo reports solved current and voltage for battery and bulb", async () => {
    const s = await getSandbox();
    s.place(1, 0, 0, 90); // 9 V battery
    s.place(3, 1, 0, 90); // 9 V 3 W bulb
    s.place(4, 0, 0, 0);  // wire (0,0)->(1,0)
    s.place(4, 0, 1, 0);  // wire (0,1)->(1,1)

    const wire = s.partInfo(1);
    assert.ok(wire);
    assert.equal(wire.kind, 4);
    assert.equal(wire.v1, 0);
    assert.ok(Math.abs(Math.abs(wire.current) - 1 / 3) < 1e-4, `expected 1/3 A wire current, got ${wire.current}`);

    const battery = s.partInfo(3);
    assert.ok(battery);
    assert.equal(battery.kind, 1);
    assert.equal(battery.v1, 9);
    assert.ok(Math.abs(battery.current - 1 / 3) < 1e-4, `expected 1/3 A battery current, got ${battery.current}`);

    const bulb = s.partInfo(4);
    assert.ok(bulb);
    assert.equal(bulb.kind, 3);
    assert.equal(bulb.v1, 9);
    assert.ok(Math.abs(bulb.current - 1 / 3) < 1e-4, `expected 1/3 A bulb current, got ${bulb.current}`);
    assert.ok(Math.abs(bulb.voltage - 9) < 1e-3, `expected 9 V bulb voltage, got ${bulb.voltage}`);

    assert.equal(s.partInfo(0), null);
    assert.equal(s.partInfo(99), null);
    s.destroy();
  });

  // Real WASM partInfo reflects resistor setValue edits and undo
  it("partInfo reflects resistor setValue and undo", async () => {
    const s = await getSandbox();
    s.place(1, 0, 0, 90); // 9 V battery
    s.place(5, 1, 0, 90); // 100 ohm resistor
    s.place(4, 0, 0, 0);
    s.place(4, 0, 1, 0);

    const before = s.partInfo(4);
    assert.equal(before.kind, 5);
    assert.equal(before.v1, 100);
    assert.ok(Math.abs(before.current - 0.09) < 1e-5, `expected 0.09 A, got ${before.current}`);

    s.setValue(1, 0, 220);
    const updated = s.partInfo(4);
    assert.equal(updated.v1, 220);
    assert.ok(Math.abs(updated.current - 9 / 220) < 1e-5, `expected 9/220 A, got ${updated.current}`);

    s.undo();
    const undone = s.partInfo(4);
    assert.equal(undone.v1, 100);
    assert.ok(Math.abs(undone.current - 0.09) < 1e-5, `expected 0.09 A, got ${undone.current}`);
    s.destroy();
  });

  // Sandbox API probe methods are exported
  it("handles probe and probeSamples", async () => {
    const s = await getSandbox();
    assert.equal(typeof s.probe, 'function');
    assert.equal(typeof s.probeSamples, 'function');
    s.destroy();
  });
});
