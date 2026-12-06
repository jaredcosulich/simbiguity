import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { TARGET_COLOR, TARGET_SCENE, UNIFORMS } from "./command-decode.js";
import { createTarget, deleteTarget, linkProgram } from "./gl-setup.js";

/**
 * A fake WebGL2 context; `compiles` and `links` decide whether the driver
 * reports success, `complete` whether framebuffers are complete.
 */
function fakeGl({ compiles = true, links = true, complete = true } = {}) {
  const calls = [];
  const consts = {
    VERTEX_SHADER: "VS", FRAGMENT_SHADER: "FS", COMPILE_STATUS: "CS", LINK_STATUS: "LS",
    COLOR_ATTACHMENT0: 0x8ce0, FRAMEBUFFER_COMPLETE: 0x8cd5,
  };
  const gl = new Proxy(consts, {
    get(target, name) {
      if (name in target) return target[name];
      return (...args) => {
        calls.push([name, ...args]);
        if (name === "getShaderParameter") return compiles;
        if (name === "getProgramParameter") return links;
        if (name === "getShaderInfoLog" || name === "getProgramInfoLog") return "driver says no";
        if (name === "getUniformLocation") return `loc:${args[1]}`;
        if (name === "checkFramebufferStatus") return complete ? 0x8cd5 : 0x8cd6;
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

describe("deleteTarget", () => {
  // Freeing a scene target releases both of its images, its depth buffer
  // and its framebuffer, so a resize never leaks GPU memory.
  it("frees every image, the depth buffer and the framebuffer", () => {
    const { gl, calls } = fakeGl();
    const t = { fbo: "fb", textures: ["light", "glow"], depth: "depth" };
    deleteTarget(gl, t);
    assert.deepEqual(calls, [["deleteTexture", "light"], ["deleteTexture", "glow"], ["deleteRenderbuffer", "depth"], ["deleteFramebuffer", "fb"]]);
  });

  // A colour target has no depth buffer; nothing is deleted in its place.
  it("skips the depth buffer a colour target lacks", () => {
    const { gl, calls } = fakeGl();
    deleteTarget(gl, { fbo: "fb", textures: ["img"], depth: null });
    assert.deepEqual(calls.map((c) => c[0]), ["deleteTexture", "deleteFramebuffer"]);
  });
});

describe("createTarget", () => {
  // A scene target holds two half-float images at the requested size (the
  // light and the glow), both drawn into at once, plus a depth buffer.
  it("gives a scene target two images and a depth buffer", () => {
    const { gl, calls } = fakeGl();
    const t = createTarget(gl, 320, 200, TARGET_SCENE);
    const images = calls.filter((c) => c[0] === "texImage2D");
    assert.equal(images.length, 2);
    assert.ok(images.every((c) => c[4] === 320 && c[5] === 200));
    assert.ok(calls.some((c) => c[0] === "renderbufferStorage" && c[3] === 320 && c[4] === 200));
    assert.deepEqual(calls.find((c) => c[0] === "drawBuffers")[1], [0x8ce0, 0x8ce1]);
    assert.equal(t.textures.length, 2);
    assert.notEqual(t.depth, null);
    assert.deepEqual([t.width, t.height, t.format], [320, 200, TARGET_SCENE]);
  });

  // A colour target for a full-screen pass is one image and no depth.
  it("gives a colour target one image and no depth", () => {
    const { gl, calls } = fakeGl();
    const t = createTarget(gl, 80, 50, TARGET_COLOR);
    assert.equal(calls.filter((c) => c[0] === "texImage2D").length, 1);
    assert.ok(!calls.some((c) => c[0] === "renderbufferStorage"));
    assert.equal(t.depth, null);
  });

  // Afterwards the screen is bound again, so creating a target mid-frame
  // never redirects later draws by accident.
  it("binds the screen again afterwards", () => {
    const { gl, calls } = fakeGl();
    createTarget(gl, 16, 16, TARGET_COLOR);
    const last = calls.filter((c) => c[0] === "bindFramebuffer").at(-1);
    assert.equal(last[2], null);
  });

  // An incomplete framebuffer is freed and reported, instead of leaving
  // the frame to draw into nothing.
  it("frees and throws on an incomplete framebuffer", () => {
    const { gl, calls } = fakeGl({ complete: false });
    assert.throws(() => createTarget(gl, 16, 16, TARGET_SCENE), /16×16 is incomplete \(status 0x8cd6\)/);
    assert.ok(calls.some((c) => c[0] === "deleteFramebuffer"));
    assert.equal(calls.filter((c) => c[0] === "deleteTexture").length, 2);
  });
});
