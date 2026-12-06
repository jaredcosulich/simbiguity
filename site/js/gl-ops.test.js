import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createMeshVao, drawInstanced, setBlend, setDepth } from "./gl-ops.js";

/** A fake WebGL2 context that records every call as [name, ...args]. */
function recordingGl() {
  const calls = [];
  const consts = {
    BLEND: "BLEND", DEPTH_TEST: "DEPTH_TEST", SRC_ALPHA: "SRC_ALPHA", ONE_MINUS_SRC_ALPHA: "1-SRC_ALPHA", ONE: "ONE",
    ARRAY_BUFFER: "ARRAY", ELEMENT_ARRAY_BUFFER: "ELEMENTS", STATIC_DRAW: "STATIC", DYNAMIC_DRAW: "DYNAMIC",
    FLOAT: "FLOAT", TRIANGLES: "TRIANGLES", UNSIGNED_INT: "U32",
  };
  const gl = new Proxy(consts, {
    get(target, name) {
      if (name in target) return target[name];
      return (...args) => {
        calls.push([name, ...args]);
        return name === "createVertexArray" ? { vao: true } : {};
      };
    },
  });
  return { gl, calls };
}

describe("setBlend", () => {
  // Mode 0 turns blending off: opaque surfaces overwrite what is behind them.
  it("turns blending off for mode 0", () => {
    const { gl, calls } = recordingGl();
    setBlend(gl, 0);
    assert.deepEqual(calls, [["disable", "BLEND"]]);
  });

  // Mode 1 is ordinary transparency: new colour × alpha over the old colour × (1 − alpha).
  it("uses alpha blending for mode 1", () => {
    const { gl, calls } = recordingGl();
    setBlend(gl, 1);
    assert.deepEqual(calls, [["enable", "BLEND"], ["blendFunc", "SRC_ALPHA", "1-SRC_ALPHA"]]);
  });

  // Mode 2 adds light to light, the way glows and sparks brighten what is behind them.
  it("adds colours for mode 2", () => {
    const { gl, calls } = recordingGl();
    setBlend(gl, 2);
    assert.deepEqual(calls, [["enable", "BLEND"], ["blendFunc", "ONE", "ONE"]]);
  });
});

describe("setDepth", () => {
  // Depth testing and depth writing are separate switches, so glass can be tested against solids without hiding what is behind it.
  it("sets test and write independently", () => {
    const { gl, calls } = recordingGl();
    setDepth(gl, true, false);
    setDepth(gl, false, true);
    assert.deepEqual(calls, [
      ["enable", "DEPTH_TEST"], ["depthMask", false],
      ["disable", "DEPTH_TEST"], ["depthMask", true],
    ]);
  });
});

describe("createMeshVao", () => {
  // Positions and normals share one buffer with a 24-byte stride: three floats of position, then three of normal.
  it("interleaves position and normal attributes", () => {
    const { gl, calls } = recordingGl();
    const vao = createMeshVao(gl, new Float32Array(6), new Uint32Array(3));
    assert.deepEqual(vao, { vao: true });
    const pointers = calls.filter((c) => c[0] === "vertexAttribPointer");
    assert.deepEqual(pointers, [
      ["vertexAttribPointer", 0, 3, "FLOAT", false, 24, 0],
      ["vertexAttribPointer", 1, 3, "FLOAT", false, 24, 12],
    ]);
    assert.deepEqual(calls.at(-1), ["bindVertexArray", null]);
  });
});

describe("drawInstanced", () => {
  // Two xyz offsets draw the mesh twice in one call, and the per-instance attribute is switched off again afterwards.
  it("draws once per offset", () => {
    const { gl, calls } = recordingGl();
    drawInstanced(gl, {}, { count: 36, offsets: Float32Array.of(1, 0, 0, 0, 1, 0) });
    assert.ok(calls.some((c) => c[0] === "drawElementsInstanced" && c[1] === "TRIANGLES" && c[2] === 36 && c[5] === 2));
    assert.deepEqual(calls.at(-1), ["disableVertexAttribArray", 2]);
  });
});
