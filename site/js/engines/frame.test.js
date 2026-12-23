import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { ABI_VERSION, ENGINE, EXPORTS, frameHostFromExports } from "./frame.js";

function makeFakeFrameExports(overrides = {}) {
  const buf = new ArrayBuffer(4096);
  const u8 = new Uint8Array(buf);
  const u32 = new Uint32Array(buf);
  const enc = new TextEncoder();

  const errMsg = enc.encode("bad frame wire");
  u8.set(errMsg, 32);
  u32.set([7, 8, 9, 10], 1024 / 4);

  const calls = [];
  return {
    memory: { buffer: buf },
    calls,
    frame_abi_version: () => ABI_VERSION,
    frame_last_error_ptr: () => 32,
    frame_last_error_len: () => errMsg.length,
    frame_new: () => {
      calls.push(["new"]);
      return 12;
    },
    frame_free: (h) => {
      calls.push(["free", h]);
    },
    frame_input_ptr: (h, len) => {
      calls.push(["input_ptr", h, len]);
      return 256;
    },
    frame_apply: (h, len) => {
      calls.push(["apply", h, len]);
      return 0;
    },
    frame_encode: (h, w, ht) => {
      calls.push(["encode", h, w, ht]);
      return 4;
    },
    frame_commands_ptr: () => 1024,
    frame_fingerprint: () => 1n,
    frame_det_probe: () => 1n,
    frame_det_replay: () => 1n,
    frame_fingerprint: () => 1n,
    ...overrides,
  };
}

describe("frameHostFromExports", () => {
  // Exposes engine metadata, copies wire bytes into WASM memory, and returns copied command words.
  it("creates handles copies wire bytes applies and encodes command words", () => {
    assert.equal(ENGINE, "frame");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("frame_apply"));

    const raw = makeFakeFrameExports();
    const host = frameHostFromExports(raw);
    const h = host.create();
    assert.equal(h, 12);

    const wire = new Uint8Array([1, 2, 3, 4, 5]);
    assert.equal(host.apply(h, wire), 0);
    assert.deepEqual(Array.from(new Uint8Array(raw.memory.buffer, 256, 5)), [1, 2, 3, 4, 5]);

    const words = host.encode(h, 640, 480);
    assert.deepEqual(Array.from(words), [7, 8, 9, 10]);

    host.free(h);
    host.free(0);
    assert.deepEqual(raw.calls, [
      ["new"],
      ["input_ptr", 12, 5],
      ["apply", 12, 5],
      ["encode", 12, 640, 480],
      ["free", 12],
    ]);
  });

  // Surfaces decoded lastError text when frame_new, frame_input_ptr, frame_apply, or frame_encode fails.
  it("throws decoded error messages on null handles or negative status codes", () => {
    const nullCreate = frameHostFromExports(makeFakeFrameExports({ frame_new: () => 0 }));
    assert.throws(() => nullCreate.create(), /bad frame wire/);

    const nullInput = frameHostFromExports(makeFakeFrameExports({ frame_input_ptr: () => 0 }));
    assert.throws(() => nullInput.apply(12, new Uint8Array([9])), /bad frame wire/);

    const badApply = frameHostFromExports(makeFakeFrameExports({ frame_apply: () => -1 }));
    assert.throws(() => badApply.apply(12, new Uint8Array([9])), /bad frame wire/);

    const badEncode = frameHostFromExports(makeFakeFrameExports({ frame_encode: () => -1 }));
    assert.throws(() => badEncode.encode(12, 320, 200), /bad frame wire/);
  });
});
