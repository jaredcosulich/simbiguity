import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { UNIFORMS } from "./command-decode.js";
import { linkProgram, sizeRenderTargets } from "./gl-setup.js";

/** A fake WebGL2 context; `compiles` and `links` decide whether the driver reports success. */
function fakeGl({ compiles = true, links = true } = {}) {
  const calls = [];
  const consts = { VERTEX_SHADER: "VS", FRAGMENT_SHADER: "FS", COMPILE_STATUS: "CS", LINK_STATUS: "LS" };
  const gl = new Proxy(consts, {
    get(target, name) {
      if (name in target) return target[name];
      return (...args) => {
        calls.push([name, ...args]);
        if (name === "getShaderParameter") return compiles;
        if (name === "getProgramParameter") return links;
        if (name === "getShaderInfoLog" || name === "getProgramInfoLog") return "driver says no";
        if (name === "getUniformLocation") return `loc:${args[1]}`;
        return {};
      };
    },
  });
  return { gl, calls };
}

describe("linkProgram", () => {
  // A linked program knows where every uniform slot Rust can name lives, plus the PBR light array and its count.
  it("looks up every uniform slot and the light array", () => {
    const { gl } = fakeGl();
    const p = linkProgram(gl, "vs", "fs", "mesh.vert+pbr.frag");
    assert.equal(p.loc.length, UNIFORMS.length);
    assert.equal(p.loc[9], "loc:u_exposure");
    assert.equal(p.lights, "loc:u_lights[0]");
    assert.equal(p.lightCount, "loc:u_lightCount");
  });

  // A shader that fails to compile throws with the program's name and the driver's log, so the broken file is obvious.
  it("throws the compile log", () => {
    const { gl } = fakeGl({ compiles: false });
    assert.throws(() => linkProgram(gl, "vs", "fs", "mesh.vert+pbr.frag"), /shader mesh.vert\+pbr.frag failed to compile: driver says no/);
  });

  // Shaders that compile but do not fit together throw a link error instead.
  it("throws the link log", () => {
    const { gl } = fakeGl({ links: false });
    assert.throws(() => linkProgram(gl, "vs", "fs", "a+b"), /program a\+b failed to link: driver says no/);
  });
});

describe("sizeRenderTargets", () => {
  // All four textures are reallocated at the new size and the depth buffer follows, so bloom never samples a stale-sized image.
  it("allocates every target at the new size", () => {
    const { gl, calls } = fakeGl();
    const t = { mrtFbo: {}, mainTex: {}, emissiveTex: {}, depthRenderbuffer: {}, pingpongFbos: [{}, {}], pingpongTexs: [{}, {}] };
    sizeRenderTargets(gl, t, 320, 200);
    const images = calls.filter((c) => c[0] === "texImage2D");
    assert.equal(images.length, 4);
    assert.ok(images.every((c) => c[4] === 320 && c[5] === 200));
    assert.ok(calls.some((c) => c[0] === "renderbufferStorage" && c[3] === 320 && c[4] === 200));
    const last = calls.at(-1);
    assert.equal(last[0], "bindFramebuffer");
    assert.equal(last[2], null, "the screen is bound again afterwards");
  });
});
