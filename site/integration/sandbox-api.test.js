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

  // Sandbox API probe methods are exported
  it("handles probe and probeSamples", async () => {
    const s = await getSandbox();
    assert.equal(typeof s.probe, 'function');
    assert.equal(typeof s.probeSamples, 'function');
    s.destroy();
  });
});
