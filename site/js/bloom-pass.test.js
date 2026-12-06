import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BLUR_PASSES, runBloomPass } from "./bloom-pass.js";

/** A fake WebGL2 context recording calls as [name, ...args]. */
function recordingGl() {
  const calls = [];
  const consts = { TEXTURE0: "T0", TEXTURE1: "T1", TEXTURE_2D: "2D", FRAMEBUFFER: "FB", TRIANGLES: "TRI", DEPTH_TEST: "DT", BLEND: "BL" };
  const gl = new Proxy(consts, {
    get(target, name) {
      if (name in target) return target[name];
      return (...args) => calls.push([name, ...args]);
    },
  });
  return { gl, calls };
}

const targets = () => ({
  blur: "blur", composite: "composite",
  post: { image: "u_image", dir: "u_dir", main: "u_main", bloom: "u_bloom" },
  mainTex: "main", emissiveTex: "emissive",
  pingpongFbos: ["fbo0", "fbo1"], pingpongTexs: ["tex0", "tex1"],
});

describe("runBloomPass", () => {
  // Six blur passes plus one composite: seven full-screen triangles per blooming frame.
  it("draws each blur pass then the composite", () => {
    const { gl, calls } = recordingGl();
    runBloomPass(gl, targets());
    assert.equal(calls.filter((c) => c[0] === "drawArrays").length, BLUR_PASSES + 1);
  });

  // The blur starts from the emissive buffer, the glowing parts only, and alternates horizontal and vertical.
  it("starts from the emissive buffer and alternates direction", () => {
    const { gl, calls } = recordingGl();
    runBloomPass(gl, targets());
    const firstBind = calls.find((c) => c[0] === "bindTexture");
    assert.deepEqual(firstBind, ["bindTexture", "2D", "emissive"]);
    const dirs = calls.filter((c) => c[0] === "uniform2f").map((c) => [c[2], c[3]]);
    assert.deepEqual(dirs.slice(0, 2), [[1, 0], [0, 1]]);
  });

  // The composite draws to the screen with the main image and the last blurred texture.
  it("composites to the screen", () => {
    const { gl, calls } = recordingGl();
    runBloomPass(gl, targets());
    const i = calls.findIndex((c) => c[0] === "useProgram" && c[1] === "composite");
    assert.deepEqual(calls[i - 1], ["bindFramebuffer", "FB", null]);
    assert.deepEqual(calls.at(-1), ["drawArrays", "TRI", 0, 3]);
  });
});
