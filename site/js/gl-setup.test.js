import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  TARGET_COLOR, TARGET_GI_SCENE, TARGET_SCENE, TARGET_SHADOW, TARGET_SHADOW_CUBE, UNIFORMS,
} from "./command-decode.js";
import {
  checkShader, colorImages, createTarget, deleteTarget, finishProgram, getOrStartShader,
  linkProgram, startProgram, startShader, uploadProbeTexture,
} from "./gl-setup.js";

/**
 * A fake WebGL2 context; `compiles` and `links` decide whether the driver
 * reports success, `complete` whether framebuffers are complete.
 */
function fakeGl({ compiles = true, links = true, complete = true } = {}) {
  const calls = [];
  const consts = {
    VERTEX_SHADER: "VS", FRAGMENT_SHADER: "FS", COMPILE_STATUS: "CS", LINK_STATUS: "LS",
    COLOR_ATTACHMENT0: 0x8ce0, FRAMEBUFFER_COMPLETE: 0x8cd5,
    TEXTURE_2D: "2D", TEXTURE_2D_ARRAY: "2D_ARRAY", TEXTURE_CUBE_MAP: "CUBE", TEXTURE_CUBE_MAP_POSITIVE_X: 34069, R32F: "R32F",
    DEPTH_ATTACHMENT: 0x8d00, DEPTH_COMPONENT24: 0x81a6,
    RGBA: "RGBA", RGBA16F: "RGBA16F", FLOAT: "FLOAT", LINEAR: "LINEAR",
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

describe("startShader checkShader startProgram finishProgram getOrStartShader", () => {
  // Starting a shader compiles without querying COMPILE_STATUS, and checkShader verifies it afterwards.
  it("starts shader compilation without blocking and verifies status in checkShader", () => {
    const { gl, calls } = fakeGl();
    const s = startShader(gl, gl.VERTEX_SHADER, "void main(){}");
    assert.ok(!calls.some((c) => c[0] === "getShaderParameter"));
    assert.equal(checkShader(gl, s, "mesh.vert"), s);
    assert.ok(calls.some((c) => c[0] === "getShaderParameter"));

    const bad = fakeGl({ compiles: false });
    const badShader = startShader(bad.gl, bad.gl.FRAGMENT_SHADER, "broken");
    assert.throws(() => checkShader(bad.gl, badShader, "bad.frag"), /shader bad\.frag failed to compile/);
  });

  // getOrStartShader caches compiled shader handles by stage and filename so shared stages compile once.
  it("caches shader handles across calls in getOrStartShader", () => {
    const { gl, calls } = fakeGl();
    const cache = new Map();
    const sources = { "mesh.vert": "vs", "pbr.frag": "fs" };
    const first = getOrStartShader(gl, cache, gl.VERTEX_SHADER, "mesh.vert", sources);
    const second = getOrStartShader(gl, cache, gl.VERTEX_SHADER, "mesh.vert", sources);
    const frag = getOrStartShader(gl, cache, gl.FRAGMENT_SHADER, "pbr.frag", sources);
    assert.equal(first, second);
    assert.notEqual(first, frag);
    assert.equal(calls.filter((c) => c[0] === "compileShader").length, 2);
  });

  // startProgram attaches and links without blocking, and finishProgram checks link status and uniform slots.
  it("links asynchronously via startProgram and resolves uniforms in finishProgram", () => {
    const { gl, calls } = fakeGl();
    const vs = startShader(gl, gl.VERTEX_SHADER, "vs");
    const fs = startShader(gl, gl.FRAGMENT_SHADER, "fs");
    const prog = startProgram(gl, vs, fs);
    assert.ok(!calls.some((c) => c[0] === "getProgramParameter"));
    const finished = finishProgram(gl, prog, "vs+fs");
    assert.equal(finished.prog, prog);
    assert.equal(finished.loc.length, UNIFORMS.length);
    assert.equal(finished.loc[79], "loc:u_triplanar");

    const bad = fakeGl({ links: false });
    const badProg = startProgram(bad.gl, {}, {});
    assert.throws(() => finishProgram(bad.gl, badProg, "bad"), /program bad failed to link/);
  });
});

describe("deleteTarget", () => {
  // Freeing a scene target releases its light, glow and depth images and
  // its framebuffer, so a resize never leaks GPU memory.
  it("frees every image, the depth image and the framebuffer", () => {
    const { gl, calls } = fakeGl();
    const t = { fbo: "fb", textures: ["light", "glow", "depth"] };
    deleteTarget(gl, t);
    assert.deepEqual(calls, [["deleteTexture", "light"], ["deleteTexture", "glow"], ["deleteTexture", "depth"], ["deleteFramebuffer", "fb"]]);
  });

  // A colour target has no depth image; nothing is deleted in its place.
  it("skips the depth image a colour target lacks", () => {
    const { gl, calls } = fakeGl();
    deleteTarget(gl, { fbo: "fb", textures: ["img"] });
    assert.deepEqual(calls.map((c) => c[0]), ["deleteTexture", "deleteFramebuffer"]);
  });
});

describe("createTarget", () => {
  // A scene target holds two half-float images at the requested size (the
  // light and the glow), both drawn into at once, plus a depth image as a
  // texture (attachment 2), so the TAA pass can read each pixel's depth.
  it("gives a scene target two images and a readable depth image", () => {
    const { gl, calls } = fakeGl();
    const t = createTarget(gl, 320, 200, TARGET_SCENE);
    const images = calls.filter((c) => c[0] === "texImage2D");
    assert.equal(images.length, 3);
    assert.ok(images.every((c) => c[4] === 320 && c[5] === 200));
    assert.equal(images[2][3], 0x81a6);
    assert.ok(calls.some((c) => c[0] === "framebufferTexture2D" && c[2] === 0x8d00));
    assert.ok(!calls.some((c) => c[0] === "renderbufferStorage"));
    assert.deepEqual(calls.find((c) => c[0] === "drawBuffers")[1], [0x8ce0, 0x8ce1]);
    assert.equal(t.textures.length, 3);
    assert.deepEqual([t.width, t.height, t.format], [320, 200, TARGET_SCENE]);
  });

  // A colour target for a full-screen pass is one image and no depth.
  it("gives a colour target one image and no depth", () => {
    const { gl, calls } = fakeGl();
    const t = createTarget(gl, 80, 50, TARGET_COLOR);
    assert.equal(calls.filter((c) => c[0] === "texImage2D").length, 1);
    assert.ok(!calls.some((c) => c[0] === "framebufferTexture2D" && c[2] === 0x8d00));
    assert.equal(t.textures.length, 1);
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
    assert.equal(calls.filter((c) => c[0] === "deleteTexture").length, 3);
  });

  // Flat shadow maps share one 4-layer 32-bit float TEXTURE_2D_ARRAY (R32F,
  // read texel by texel) plus a depth renderbuffer, with layer 0 attached
  // initially and BindShadowLayer switching layers during the pass.
  it("gives a shadow map a four-layer float array and a depth buffer", () => {
    const { gl, calls } = fakeGl();
    const t = createTarget(gl, 1024, 1024, TARGET_SHADOW);
    const arrays = calls.filter((c) => c[0] === "texImage3D");
    assert.equal(arrays.length, 1);
    assert.equal(arrays[0][1], "2D_ARRAY");
    assert.equal(arrays[0][3], "R32F");
    assert.equal(arrays[0][4], 1024);
    assert.equal(arrays[0][5], 1024);
    assert.equal(arrays[0][6], 4);
    assert.ok(calls.some((c) => c[0] === "framebufferTextureLayer" && c[5] === 0));
    assert.ok(calls.some((c) => c[0] === "renderbufferStorage" && c[3] === 1024));
    assert.equal(t.cube, false);
    assert.equal(t.array, true);
    assert.notEqual(t.depth, null);
  });

  // A bulb's shadow cube allocates all six faces, +x first, and starts
  // with the +x face attached; BindCubeFace switches faces later.
  it("gives a shadow cube six faces", () => {
    const { gl, calls } = fakeGl();
    const t = createTarget(gl, 512, 512, TARGET_SHADOW_CUBE);
    const faces = calls.filter((c) => c[0] === "texImage2D").map((c) => c[1]);
    assert.deepEqual(faces, [0, 1, 2, 3, 4, 5].map((k) => 34069 + k));
    assert.equal(calls.find((c) => c[0] === "framebufferTexture2D")[3], 34069);
    assert.equal(t.cube, true);
    assert.equal(t.array, false);
    assert.equal(t.textures.length, 1);
  });

  // A GI scene target is a scene target plus two more half-float images:
  // the surface (normals and depth for the screen-space passes) and the
  // indirect light. They draw through colour attachments 2 and 3, all
  // four colour images at once, while in `textures` they sit after the
  // depth image, at 3 and 4.
  it("gives a GI scene target four colour images and a depth image", () => {
    const { gl, calls } = fakeGl();
    const t = createTarget(gl, 320, 200, TARGET_GI_SCENE);
    const images = calls.filter((c) => c[0] === "texImage2D");
    assert.equal(images.length, 5);
    assert.ok(images.every((c) => c[4] === 320 && c[5] === 200));
    const attached = calls.filter((c) => c[0] === "framebufferTexture2D").map((c) => c[2]);
    assert.deepEqual(attached, [0x8ce0, 0x8ce1, 0x8d00, 0x8ce2, 0x8ce3]);
    assert.deepEqual(calls.find((c) => c[0] === "drawBuffers")[1], [0x8ce0, 0x8ce1, 0x8ce2, 0x8ce3]);
    assert.equal(t.textures.length, 5);
    assert.equal(t.format, TARGET_GI_SCENE);
  });

  // An incomplete GI scene framebuffer frees all five of its images, not
  // just the three a plain scene target has.
  it("frees every GI scene image on an incomplete framebuffer", () => {
    const { gl, calls } = fakeGl({ complete: false });
    assert.throws(() => createTarget(gl, 8, 8, TARGET_GI_SCENE), /is incomplete/);
    assert.equal(calls.filter((c) => c[0] === "deleteTexture").length, 5);
  });

  // Once a target format passes checkFramebufferStatus on a GL context,
  // subsequent targets of the same format skip the synchronous stall while
  // different formats are still checked once.
  it("caches verified framebuffer formats per GL context", () => {
    let statusChecks = 0;
    const { gl } = fakeGl();
    const origCheck = gl.checkFramebufferStatus;
    gl.checkFramebufferStatus = (target) => {
      statusChecks += 1;
      return origCheck(target);
    };
    createTarget(gl, 64, 64, TARGET_COLOR);
    createTarget(gl, 32, 32, TARGET_COLOR);
    assert.equal(statusChecks, 1);
    createTarget(gl, 64, 64, TARGET_SCENE);
    assert.equal(statusChecks, 2);
  });
});

describe("colorImages", () => {
  // How many colour images each target format draws into at once: a
  // colour target one, a scene two (light and glow), a GI scene four
  // (light, glow, surface and indirect light); shadow maps one.
  it("counts the colour images of each target format", () => {
    assert.equal(colorImages(TARGET_COLOR), 1);
    assert.equal(colorImages(TARGET_SCENE), 2);
    assert.equal(colorImages(TARGET_GI_SCENE), 4);
    assert.equal(colorImages(TARGET_SHADOW), 1);
    assert.equal(colorImages(TARGET_SHADOW_CUBE), 1);
  });
});

describe("uploadProbeTexture", () => {
  // The first upload makes a new half-float RGBA texture of the atlas's
  // size from 32-bit floats, filtered bilinearly so the shader can blend
  // between neighbouring probe texels, and returns it.
  it("allocates a new bilinear half-float texture for a new size", () => {
    const { gl, calls } = fakeGl();
    const texels = new Float32Array(2 * 3 * 4);
    const tex = uploadProbeTexture(gl, 2, 3, texels);
    assert.ok(calls.some((c) => c[0] === "createTexture"));
    assert.deepEqual(calls.find((c) => c[0] === "bindTexture"), ["bindTexture", "2D", tex]);
    assert.deepEqual(calls.find((c) => c[0] === "texImage2D"), ["texImage2D", "2D", 0, "RGBA16F", 2, 3, 0, "RGBA", "FLOAT", texels]);
    const filters = calls.filter((c) => c[0] === "texParameteri").map((c) => c[3]);
    assert.deepEqual(filters.slice(0, 2), ["LINEAR", "LINEAR"]);
    assert.ok(!calls.some((c) => c[0] === "texSubImage2D"));
  });

  // When the atlas keeps its size, the existing texture is rewritten in
  // place with texSubImage2D: no new texture, no reallocation, so a probe
  // update every frame costs only the copy.
  it("rewrites a same-sized texture in place", () => {
    const { gl, calls } = fakeGl();
    const texels = new Float32Array(4);
    const old = { name: "probes" };
    const tex = uploadProbeTexture(gl, 1, 1, texels, old, true);
    assert.equal(tex, old);
    assert.deepEqual(calls.map((c) => c[0]), ["bindTexture", "texSubImage2D"]);
    assert.deepEqual(calls[1], ["texSubImage2D", "2D", 0, 0, 0, 1, 1, "RGBA", "FLOAT", texels]);
  });
});
