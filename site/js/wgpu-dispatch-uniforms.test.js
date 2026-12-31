import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { CommandBufferError, LIGHT_SPECTRAL_STRIDE } from "./command-decode.js";
import { dispatchWgpuUniformCommand, dispatchWgpuUniformWord } from "./wgpu-dispatch-uniforms.js";
import {
  LIGHT_BANDS_FLOAT_OFFSET, SLOT_LAYOUT, createUniformBank, isDrawUniformSlot,
} from "./wgpu-uniforms.js";

function markUniformDirty(frame, slot, changed) {
  if (!changed) return;
  if (isDrawUniformSlot(slot)) frame.drawDirty = true;
  else frame.passDirty = true;
}

function makeExec(currentId = 0) {
  return {
    state: { currentId, bonePalette: null },
    uniformBank: createUniformBank(2),
  };
}

describe("wgpu-dispatch-uniforms", () => {
  // Verifies opcode 51 lightSpectra updates pass uniform bank and passDirty flag via word stream.
  it("dispatches word-stream lightSpectra and vec4 spectral slots", () => {
    const exec = makeExec(0);
    const frame = { passDirty: false, drawDirty: false };
    const bands = new Float32Array([0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8]);
    const words = new Uint32Array(bands.buffer);

    assert.equal(dispatchWgpuUniformWord(exec, frame, 51, words, bands, 0, LIGHT_SPECTRAL_STRIDE, markUniformDirty), true);
    assert.equal(frame.passDirty, true);
    assert.deepEqual(
      Array.from(exec.uniformBank[0].subarray(LIGHT_BANDS_FLOAT_OFFSET, LIGHT_BANDS_FLOAT_OFFSET + 8)).map((x) => Math.round(x * 10) / 10),
      [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8],
    );

    // Identical write leaves passDirty unchanged.
    frame.passDirty = false;
    assert.equal(dispatchWgpuUniformWord(exec, frame, 51, words, bands, 0, LIGHT_SPECTRAL_STRIDE, markUniformDirty), true);
    assert.equal(frame.passDirty, false);

    // SpectralLo (128) vec4 uniform write sets passDirty.
    const vecBuf = new ArrayBuffer(5 * 4);
    const vecU32 = new Uint32Array(vecBuf);
    const vecF32 = new Float32Array(vecBuf);
    vecU32[0] = 128;
    vecF32.set([0.25, 0.5, 0.75, 1.0], 1);
    assert.equal(dispatchWgpuUniformWord(exec, frame, 5, vecU32, vecF32, 0, 5, markUniformDirty), true);
    assert.equal(frame.passDirty, true);
    assert.deepEqual(
      Array.from(exec.uniformBank[0].subarray(SLOT_LAYOUT[128].floatOffset, SLOT_LAYOUT[128].floatOffset + 4)),
      [0.25, 0.5, 0.75, 1.0],
    );

    // Unrelated opcode returns false without touching state.
    assert.equal(dispatchWgpuUniformWord(exec, frame, 8, words, bands, 0, 2, markUniformDirty), false);
  });

  // Verifies decoded-command dispatch handles lightSpectra and rejects commands before any program.
  it("dispatches decoded lightSpectra and throws when no program is bound", () => {
    const exec = makeExec(1);
    const frame = { passDirty: false, drawDirty: false };
    const value = new Float32Array([0.9, 0.8, 0.7, 0.6, 0.5, 0.4, 0.3, 0.2]);

    assert.equal(
      dispatchWgpuUniformCommand(exec, frame, { op: "lightSpectra", count: 1, value }, markUniformDirty),
      true,
    );
    assert.equal(frame.passDirty, true);
    assert.equal(Math.round(exec.uniformBank[1][LIGHT_BANDS_FLOAT_OFFSET] * 10) / 10, 0.9);
    assert.equal(dispatchWgpuUniformCommand(exec, frame, { op: "draw" }, markUniformDirty), false);

    const unbound = makeExec(-1);
    assert.throws(
      () => dispatchWgpuUniformWord(unbound, frame, 51, new Uint32Array(8), new Float32Array(8), 0, 8, markUniformDirty),
      CommandBufferError,
    );
    assert.throws(
      () => dispatchWgpuUniformCommand(unbound, frame, { op: "lightSpectra", count: 1, value }, markUniformDirty),
      CommandBufferError,
    );
  });
});
