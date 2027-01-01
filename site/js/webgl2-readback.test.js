// Unit tests for WebGL2Executor pre-tonemap HDR and tone-mapped canvas readback
// hooks used by the headless GPU realism capture harness.

import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { WebGL2Executor } from "./webgl2-executor.js";
import { dispatchCommand } from "./webgl2-dispatch.js";
import {
  LUM_REDUCE_TARGET_ID,
  readCanvasRgbaFrame,
  readLuminanceReductionFrame,
  readPreTonemapHdrFrame,
} from "./gl-readback.js";

function makeReadbackMockGl() {
  const fboBinds = [];
  const gl = {
    FRAMEBUFFER: 0x8d40,
    RGBA: 0x1908,
    FLOAT: 0x1406,
    UNSIGNED_BYTE: 0x1401,
    CULL_FACE: 0x0b44,
    BACK: 0x0405,
    TEXTURE0: 0x84c0,
    TEXTURE_2D: 0x0de1,
    TEXTURE_2D_ARRAY: 0x8c1a,
    TEXTURE_MIN_FILTER: 0x2801,
    TEXTURE_MAG_FILTER: 0x2800,
    TEXTURE_WRAP_S: 0x2802,
    TEXTURE_WRAP_T: 0x2803,
    LINEAR: 0x2601,
    NEAREST: 0x2600,
    CLAMP_TO_EDGE: 0x812f,
    RGBA32F: 0x8814,
    SRGB8_ALPHA8: 0x8c43,
    RGBA8: 0x8058,
    drawingBufferWidth: 2,
    drawingBufferHeight: 2,
    getExtension(name) {
      return name === "EXT_color_buffer_float" ? {} : null;
    },
    enable() {},
    cullFace() {},
    vertexAttrib2f() {},
    vertexAttrib4f() {},
    createBuffer() { return {}; },
    createTexture() { return {}; },
    activeTexture() {},
    bindTexture() {},
    pixelStorei() {},
    texParameteri() {},
    texImage2D() {},
    texImage3D() {},
    generateMipmap() {},
    bindFramebuffer(_target, fbo) { fboBinds.push(fbo); },
    readPixels(_x, _y, _w, _h, _fmt, type, out) {
      if (type === gl.FLOAT) {
        // Bottom row (y=0 in GL) = pixel (2.0, 3.0, 4.0); top row (y=1 in GL) = (5.0, 6.0, 7.0).
        out.set([
          2.0, 3.0, 4.0, 1.0, 2.5, 3.5, 4.5, 1.0,
          5.0, 6.0, 7.0, 1.0, 5.5, 6.5, 7.5, 1.0,
        ]);
      } else {
        // Bottom row = [10, 20, 30, 255]; top row = [110, 120, 130, 255].
        out.set([
          10, 20, 30, 255, 11, 21, 31, 255,
          110, 120, 130, 255, 111, 121, 131, 255,
        ]);
      }
    },
  };
  return { gl, fboBinds };
}

describe("WebGL2Executor HDR and canvas readback", () => {
  // Verifies readPreTonemapHdr and readCanvasRgba flip GL rows top-down, track the composite input target, and restore FBO state.
  it("reads pre-tonemap HDR float target and tone-mapped canvas RGBA top-down", () => {
    const { gl, fboBinds } = makeReadbackMockGl();
    const exec = new WebGL2Executor(gl, {}, { lazyPrograms: true, samplersBound: true });
    assert.equal(globalThis.__simbiguityLastExecutor, exec);
    assert.equal(exec.readPreTonemapHdr(), null);

    const hdrFbo = { tag: "hdr-fbo-25" };
    exec.targets.set(25, { fbo: hdrFbo, width: 2, height: 2, textures: [{}] });
    exec.currentId = 7;
    dispatchCommand(exec, new Set(), { op: "bindTexture", target: 25, unit: 0, attachment: 0 });
    assert.equal(exec.lastPreTonemapTargetId, 25);

    const hdr = exec.readPreTonemapHdr();
    assert.equal(hdr.width, 2);
    assert.equal(hdr.height, 2);
    assert.equal(hdr.targetId, 25);
    // Top row in returned buffer must come from GL's top row (y=1).
    assert.deepEqual(Array.from(hdr.rgb.slice(0, 3)), [5.0, 6.0, 7.0]);
    assert.deepEqual(Array.from(hdr.rgb.slice(6, 9)), [2.0, 3.0, 4.0]);
    assert.equal(fboBinds[fboBinds.length - 1], null);

    const canvas = exec.readCanvasRgba();
    assert.equal(canvas.width, 2);
    assert.equal(canvas.height, 2);
    assert.deepEqual(Array.from(canvas.rgba.slice(0, 4)), [110, 120, 130, 255]);
    assert.deepEqual(Array.from(canvas.rgba.slice(8, 12)), [10, 20, 30, 255]);

    const directHdr = readPreTonemapHdrFrame(exec);
    assert.equal(directHdr.targetId, 25);
    assert.deepEqual(Array.from(directHdr.rgb.slice(0, 3)), [5.0, 6.0, 7.0]);
    const directCanvas = readCanvasRgbaFrame(exec);
    assert.deepEqual(Array.from(directCanvas.rgba.slice(0, 4)), [110, 120, 130, 255]);
  });

  // Verifies readLuminanceReductionFrame reads target 48 top-down, reuses scratch buffers, and returns null when unavailable.
  it("reads luminance reduction target top-down and reuses scratch buffers", () => {
    const { gl, fboBinds } = makeReadbackMockGl();
    const exec = new WebGL2Executor(gl, {}, { lazyPrograms: true, samplersBound: true });
    assert.equal(exec.readLuminanceReduction(), null);
    assert.equal(readLuminanceReductionFrame(exec), null);

    const lumFbo = { tag: "lum-fbo-48" };
    exec.targets.set(LUM_REDUCE_TARGET_ID, { fbo: lumFbo, width: 2, height: 2, textures: [{}] });
    const first = exec.readLuminanceReduction();
    assert.equal(first.targetId, LUM_REDUCE_TARGET_ID);
    assert.equal(first.width, 2);
    assert.equal(first.height, 2);
    assert.deepEqual(Array.from(first.rgb.slice(0, 3)), [5.0, 6.0, 7.0]);
    assert.deepEqual(Array.from(first.rgb.slice(6, 9)), [2.0, 3.0, 4.0]);
    assert.equal(fboBinds[fboBinds.length - 1], null);

    const second = readLuminanceReductionFrame(exec);
    assert.equal(second.rgb, first.rgb);

    exec.supportsHdr = false;
    assert.equal(readLuminanceReductionFrame(exec), null);
  });
});
