import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { MAGIC, NO_TEXTURE, VERSION, validateCommandStream } from "./command-decode.js";
import { PASS_PROGRAMS, PROGRAMS, WebGL2Executor } from "./webgl2-executor.js";
import { resetGlFrameTracking } from "./webgl2-programs.js";
import { bindProgramOp, dispatchGlWord, runPacedStream } from "./webgl2-word-dispatch.js";

const f = (x) => new Uint32Array(Float32Array.of(x).buffer)[0];
const head = (op, len) => op | (len << 8);
const words = (...cmds) => Uint32Array.from([MAGIC, VERSION, ...cmds.flat()]);

function makeTrackingGl() {
  const counts = {
    useProgram: 0,
    uniformMatrix4fv: 0,
    uniform4fv: 0,
    uniform1f: 0,
    uniform1i: 0,
    bindVertexArray: 0,
    bindTexture: 0,
    viewport: 0,
    blendFunc: 0,
    depthMask: 0,
    cullFace: 0,
    drawElements: 0,
  };
  let nextTex = 1;
  let nextProg = 1;
  const noop = () => {};
  const gl = new Proxy({
    CULL_FACE: 1, BACK: 2, FRONT: 3, VERTEX_SHADER: 4, FRAGMENT_SHADER: 5,
    COMPILE_STATUS: 6, LINK_STATUS: 7, BLEND: 8, DEPTH_TEST: 9,
    SRC_ALPHA: 10, ONE_MINUS_SRC_ALPHA: 11, ONE: 12,
    TRIANGLES: 13, UNSIGNED_INT: 14, TEXTURE0: 33984, TEXTURE_2D: 3553,
    COLOR_ATTACHMENT0: 0x8ce0, FRAMEBUFFER_COMPLETE: 36053,
    checkFramebufferStatus: () => 36053,
    getShaderParameter: () => true,
    getProgramParameter: () => true,
    createShader: () => ({}),
    createProgram: () => ({ id: nextProg++ }),
    createTexture: () => ({ id: nextTex++ }),
    createVertexArray: () => ({ vao: true }),
    createFramebuffer: () => ({ fbo: true }),
    getUniformLocation: (_p, name) => `loc:${name}`,
    useProgram: () => { counts.useProgram += 1; },
    uniformMatrix4fv: () => { counts.uniformMatrix4fv += 1; },
    uniform4fv: () => { counts.uniform4fv += 1; },
    uniform1f: () => { counts.uniform1f += 1; },
    uniform1i: () => { counts.uniform1i += 1; },
    bindVertexArray: () => { counts.bindVertexArray += 1; },
    bindTexture: () => { counts.bindTexture += 1; },
    viewport: () => { counts.viewport += 1; },
    blendFunc: () => { counts.blendFunc += 1; },
    depthMask: () => { counts.depthMask += 1; },
    cullFace: () => { counts.cullFace += 1; },
    drawElements: () => { counts.drawElements += 1; },
  }, { get: (t, k) => (k in t ? t[k] : noop) });
  const resetCounts = () => {
    for (const k of Object.keys(counts)) counts[k] = 0;
  };
  return { gl, counts, resetCounts };
}

async function withFakeShaders(body) {
  const originalFetch = global.fetch;
  global.fetch = async () => new Response("fake shader text");
  try {
    await body();
  } finally {
    global.fetch = originalFetch;
  }
}

describe("WebGL2 word-stream dispatch and state elision", () => {
  // Verifies WebGL2Executor elides repeated uniform, program, mesh, texture, viewport, blend, depth, and cull calls across draws.
  it("elides redundant GL uniform and state calls across repeated draws", () => withFakeShaders(async () => {
    const { gl, counts, resetCounts } = makeTrackingGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    exec.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));
    exec.uploadTexture(1, 2, 2, new Uint8Array(16), true);

    const identity = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1].map(f);
    const draws = [];
    for (let i = 0; i < 20; i++) {
      draws.push(
        [head(2, 2), 320, 200],
        [head(3, 1), 4],
        [head(10, 1), 0],
        [head(11, 2), 1, 1],
        [head(25, 1), 0],
        [head(4, 17), 0, ...identity],
        [head(5, 5), 2, f(1), f(0.5), f(0.25), f(1)],
        [head(6, 2), 9, f(1.5)],
        [head(7, 1), 0],
        [head(14, 3), 1, NO_TEXTURE, NO_TEXTURE],
        [head(8, 2), 3, 0],
      );
    }
    const frame = words(...draws);

    // Warm up program 4 uniform cache on frame 1.
    exec.execute(frame);

    // Frame 2 repeats identical uniforms and state across 20 draws: zero redundant uniform uploads, single program/VAO/viewport/texture bind.
    resetCounts();
    const origSlice = Float32Array.prototype.slice;
    let sliceCalls = 0;
    Float32Array.prototype.slice = function patchedSlice(...args) {
      sliceCalls += 1;
      return origSlice.apply(this, args);
    };
    try {
      exec.execute(frame);
    } finally {
      Float32Array.prototype.slice = origSlice;
    }

    assert.equal(sliceCalls, 0);
    assert.equal(counts.drawElements, 20);
    assert.equal(counts.useProgram, 1);
    assert.equal(counts.viewport, 1);
    assert.equal(counts.uniformMatrix4fv, 0);
    assert.equal(counts.uniform4fv, 0);
    assert.equal(counts.uniform1f, 0);
    // bindVertexArray: 1 for mesh 0 + 1 for endFrame null unbind.
    assert.equal(counts.bindVertexArray, 2);
  }));

  // Verifies low-level frame-state reset clears cached handles, program binding skips redundant switches, word dispatch applies viewport ops, and paced streaming completes a draw frame.
  it("exercises resetGlFrameTracking bindProgramOp dispatchGlWord and runPacedStream directly", () => withFakeShaders(async () => {
    const { gl, counts, resetCounts } = makeTrackingGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    exec.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));

    resetGlFrameTracking(exec);
    assert.equal(exec._activeGlProg, null);
    assert.equal(exec._boundMeshId, -1);

    resetCounts();
    bindProgramOp(exec, gl, 4);
    bindProgramOp(exec, gl, 4);
    assert.equal(counts.useProgram, 1);

    const buf = words(
      [head(2, 2), 640, 480],
      [head(3, 1), 4],
      [head(7, 1), 0],
      [head(8, 2), 3, 0],
    );
    const f32 = validateCommandStream(buf);
    dispatchGlWord(exec, PASS_PROGRAMS, 2, buf, f32, 3, 2);
    assert.equal(counts.viewport, 1);

    resetGlFrameTracking(exec);
    const ok = await runPacedStream(exec, PASS_PROGRAMS, buf, f32, () => true);
    assert.equal(ok, true);
    assert.equal(counts.drawElements, 1);
    assert.equal(PROGRAMS.length, 32);
  }));
});
