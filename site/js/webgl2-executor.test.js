import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  CommandBufferError, MAGIC, NO_TEXTURE, TEXTURE_SLOTS, UNIFORMS, VERSION, decodeCommands, WebGL2Executor,
} from "./webgl2-executor.js";

const f = (x) => new Uint32Array(Float32Array.of(x).buffer)[0];
const head = (op, len) => op | (len << 8);

/** A buffer of header + the given command words. */
const words = (...cmds) => Uint32Array.from([MAGIC, VERSION, ...cmds.flat()]);

describe("decodeCommands", () => {
  // A header-only buffer decodes to no commands.
  it("decodes an empty frame", () => {
    assert.deepEqual(decodeCommands(words()), []);
  });

  // Every opcode decodes to its named command with its payload.
  it("decodes every opcode", () => {
    const mat = Array.from({ length: 16 }, (_, i) => f(i));
    const cmds = decodeCommands(words(
      [head(1, 4), f(0.5), f(0.25), f(0), f(1)],
      [head(2, 2), 640, 400],
      [head(3, 1), 1],
      [head(4, 17), 0, ...mat],
      [head(5, 5), 2, f(1), f(0.5), f(0.25), f(1)],
      [head(6, 2), 6, f(1.5)],
      [head(7, 1), 9],
      [head(8, 2), 36, 0],
      [head(9, 4), 12, f(1), f(2), f(3)],
      [head(10, 1), 2],
      [head(11, 2), 1, 0],
    ));
    assert.deepEqual(cmds.map((c) => c.op), [
      "clear", "viewport", "program", "mat4", "vec4", "f32", "mesh", "draw", "instanced", "blend", "depth",
    ]);
    assert.deepEqual(cmds[0].rgba, [0.5, 0.25, 0, 1]);
    assert.deepEqual(cmds[1], { op: "viewport", width: 640, height: 400 });
    assert.deepEqual(Array.from(cmds[3].value), Array.from({ length: 16 }, (_, i) => i));
    assert.equal(cmds[5].value, 1.5);
    assert.deepEqual(cmds[7], { op: "draw", count: 36, first: 0 });
    assert.deepEqual(Array.from(cmds[8].offsets), [1, 2, 3]);
    assert.deepEqual(cmds[10], { op: "depth", test: true, write: false });
  });

  // A missing header, wrong magic or unknown version is refused.
  it("rejects bad headers", () => {
    assert.throws(() => decodeCommands(Uint32Array.of(MAGIC)), /missing header/);
    assert.throws(() => decodeCommands(Uint32Array.of(1, VERSION)), /bad magic 0x1/);
    assert.throws(() => decodeCommands(Uint32Array.of(MAGIC, 9)), /unsupported version 9/);
  });

  // An opcode the executor does not know is refused, naming the word.
  it("rejects an unknown opcode", () => {
    assert.throws(() => decodeCommands(words([head(42, 0)])), /unknown opcode 42 at word 2/);
  });

  // A payload length that does not fit the opcode is refused.
  it("rejects a wrong payload length", () => {
    assert.throws(() => decodeCommands(words([head(7, 2), 1, 2])), /bad length 2 for opcode 7/);
    assert.throws(() => decodeCommands(words([head(9, 3), 1, 2, 3])), /bad length 3 for opcode 9/);
    assert.throws(() => decodeCommands(words([head(9, 0)])), /bad length 0 for opcode 9/);
  });

  // A payload that runs past the end is truncated.
  it("rejects a truncated command", () => {
    assert.throws(() => decodeCommands(words([head(1, 4), 0, 0])), /truncated command at word 2/);
  });

  // Every decoding failure is a CommandBufferError.
  it("throws CommandBufferError", () => {
    assert.throws(() => decodeCommands(Uint32Array.of(0, 0)), (e) => e instanceof CommandBufferError && e.name === "CommandBufferError");
  });
});

describe("UNIFORMS", () => {
  // Uniform names are in the slot order Rust writes (crates/simbiguity-render/src/commands.rs).
  it("lists the twelve slots in Rust order", () => {
    assert.equal(UNIFORMS.length, 12);
    assert.equal(UNIFORMS[0], "u_viewProj");
    assert.equal(UNIFORMS[7], "u_scale");
    assert.equal(UNIFORMS[8], "u_surface");
    assert.equal(UNIFORMS[10], "u_ambient");
    assert.equal(UNIFORMS[11], "u_uvScale");
  });
});

describe("decodeCommands textures", () => {
  // Opcode 14 binds three textures (albedo, metal/rough, normal) by id;
  // 0xFFFFFFFF is NO_TEXTURE, "use the neutral texture in this slot".
  it("decodes the three texture ids", () => {
    assert.deepEqual(decodeCommands(words([head(14, 3), 4, NO_TEXTURE, 0])), [
      { op: "textures", ids: [4, NO_TEXTURE, 0] },
    ]);
    assert.equal(NO_TEXTURE, 0xffffffff);
  });

  // Two ids is not a whole BindTextures: refused, like Rust's decoder.
  it("rejects a short texture bind", () => {
    assert.throws(() => decodeCommands(words([head(14, 2), 1, 2])), /bad length 2 for opcode 14/);
  });
});

describe("WebGL2Executor", () => {
  // Verified test behavior
  it("executes GL calls from decoded commands", async () => {
    const originalFetch = global.fetch;
    let fetched = false;
    global.fetch = async () => {
      fetched = true;
      return new Response("fake shader text");
    };

    try {
      let clearArgs = null;
      let clearCalled = false;
      const gl = {
        CULL_FACE: 1, BACK: 2, VERTEX_SHADER: 3, FRAGMENT_SHADER: 4, LINK_STATUS: 5, COMPILE_STATUS: 6,
        ARRAY_BUFFER: 7, STATIC_DRAW: 8, FLOAT: 9, ELEMENT_ARRAY_BUFFER: 10, TRIANGLES: 11, UNSIGNED_INT: 12,
        COLOR_BUFFER_BIT: 13, DEPTH_BUFFER_BIT: 14, BLEND: 15, SRC_ALPHA: 16, ONE_MINUS_SRC_ALPHA: 17, ONE: 18,
        DEPTH_TEST: 19,
        enable: () => {}, cullFace: () => {}, createShader: () => ({}),
        getExtension: () => {},
        createTexture: () => {},
        createFramebuffer: () => {},
        createRenderbuffer: () => {},
        bindFramebuffer: () => {},
        bindRenderbuffer: () => {},
        bindTexture: () => {},
        texImage2D: () => {},
        texParameteri: () => {},
        renderbufferStorage: () => {},
        framebufferTexture2D: () => {},
        framebufferRenderbuffer: () => {},
        drawBuffers: () => {},
        checkFramebufferStatus: () => 36053,
        shaderSource: () => {}, compileShader: () => {},
        getShaderParameter: () => true, createProgram: () => ({}),
        attachShader: () => {}, linkProgram: () => {},
        getProgramParameter: () => true, getUniformLocation: () => ({}),
        createVertexArray: () => {}, bindVertexArray: () => {},
        createBuffer: () => {}, bindBuffer: () => {}, bufferData: () => {},
        enableVertexAttribArray: () => {}, vertexAttribPointer: () => {},
        disableVertexAttribArray: () => {}, vertexAttribDivisor: () => {},
        drawElementsInstanced: () => {}, drawElements: () => {},
        clearColor: (r, g, b, a) => { clearArgs = [r, g, b, a]; },
        clear: () => { clearCalled = true; }, clearBufferfv: () => {}, viewport: () => {},
        useProgram: () => {}, uniformMatrix4fv: () => {},
        uniform4fv: () => {}, uniform1f: () => {}, uniform1i: () => {}, uniform2f: () => {},
        disable: () => {}, blendFunc: () => {}, depthMask: () => {},
        activeTexture: () => {}, drawArrays: () => {},
        vertexAttrib2f: () => {}, vertexAttrib4f: () => {},
        pixelStorei: () => {}, generateMipmap: () => {}
      };
      
      const exec = await WebGL2Executor.create(gl);
      
      const words = new Uint32Array(8);
      words[0] = MAGIC;
      words[1] = VERSION;
      words[2] = 0x00000401; // op=1 (clear), len=4
      const f32 = new Float32Array(words.buffer);
      f32[3] = 0.1; f32[4] = 0.2; f32[5] = 0.3; f32[6] = 1.0;
      
      exec.execute(words.slice(0, 7));
      
      assert.ok(fetched, "should fetch shaders");
      assert.ok(clearCalled, "should call gl.clear");
      assert.ok(Math.abs(clearArgs[0] - 0.1) < 0.0001);
      assert.ok(Math.abs(clearArgs[1] - 0.2) < 0.0001);
      assert.ok(Math.abs(clearArgs[2] - 0.3) < 0.0001);
      assert.equal(clearArgs[3], 1.0);
    } finally {
      global.fetch = originalFetch;
    }
  });

  // WebGL only clears the depth buffer while depth writes are on. The bloom
  // post-pass turns them off at the end of every frame, so a clear on the
  // NEXT frame must turn them back on first — otherwise the old frame's depth
  // survives and every new fragment fails the depth test (a blank canvas).
  it("clears depth on every frame, even after the post-pass", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      let mask = true;
      const clearsWithMaskOff = [];
      const noop = () => {};
      const gl = new Proxy({
        COLOR_BUFFER_BIT: 1, DEPTH_BUFFER_BIT: 2,
        depthMask: (on) => { mask = on; },
        clear: (bits) => { if (bits & 2 && !mask) clearsWithMaskOff.push(bits); },
        getShaderParameter: () => true, getProgramParameter: () => true,
        getUniformLocation: () => ({}), createShader: () => ({}), createProgram: () => ({}),
      }, { get: (t, k) => (k in t ? t[k] : noop) });

      const exec = await WebGL2Executor.create(gl);
      const frame = words(
        [head(2, 2), 640, 400],
        [head(1, 4), f(0), f(0), f(0), f(1)],
        [head(11, 2), 1, 1],
        [head(12, 0)],
      );
      exec.execute(frame);
      exec.execute(frame);
      assert.deepEqual(clearsWithMaskOff, [], "a depth clear ran while depth writes were off");
    } finally {
      global.fetch = originalFetch;
    }
  });

  // Bloom adds the blurred emissive target on top of the scene. A frame's
  // clear colour is background, not light, so after a clear the emissive
  // target (draw buffer 1) must be reset to black — otherwise the background
  // glows and the whole scene is washed out roughly twice as bright.
  it("keeps the background out of the bloom target", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      const calls = [];
      const noop = () => {};
      const gl = new Proxy({
        COLOR: 6144,
        clear: () => calls.push("clear"),
        clearBufferfv: (buffer, index, value) => calls.push(`clearBufferfv ${buffer} ${index} ${Array.from(value)}`),
        getShaderParameter: () => true, getProgramParameter: () => true,
        getUniformLocation: () => ({}), createShader: () => ({}), createProgram: () => ({}),
      }, { get: (t, k) => (k in t ? t[k] : noop) });

      const exec = await WebGL2Executor.create(gl);
      exec.execute(words([head(2, 2), 640, 400], [head(1, 4), f(0.1), f(0.1), f(0.12), f(1)], [head(12, 0)]));
      const lastClear = calls.lastIndexOf("clear");
      assert.ok(lastClear >= 0, "the frame's clear ran");
      assert.equal(calls[lastClear + 1], "clearBufferfv 6144 1 0,0,0,0");
    } finally {
      global.fetch = originalFetch;
    }
  });

  /** A fake GL that records framebuffer binds, full-screen draws and uniform lookups. */
  const recordingGl = () => {
    const log = { binds: [], fullscreen: 0, lookups: 0, clearBuffers: 0 };
    const noop = () => {};
    let fbo = 0;
    const gl = new Proxy({
      createFramebuffer: () => ({ fbo: ++fbo }),
      bindFramebuffer: (_target, fb) => log.binds.push(fb),
      drawArrays: () => { log.fullscreen += 1; },
      clearBufferfv: () => { log.clearBuffers += 1; },
      getUniformLocation: () => { log.lookups += 1; return {}; },
      getShaderParameter: () => true, getProgramParameter: () => true,
      createShader: () => ({}), createProgram: () => ({}),
    }, { get: (t, k) => (k in t ? t[k] : noop) });
    return { gl, log };
  };

  const plainFrame = () => words([head(2, 2), 640, 400], [head(1, 4), f(0), f(0), f(0), f(1)]);

  // Opcode 12 is the Bloom flag Rust writes when something in the frame glows.
  it("decodes the bloom flag", () => {
    assert.deepEqual(decodeCommands(words([head(12, 0)])), [{ op: "bloom" }]);
    assert.throws(() => decodeCommands(words([head(12, 1), 0])), /bad length 1 for opcode 12/);
  });

  // A frame where nothing glows has nothing to bloom, so it is drawn straight
  // to the screen: no off-screen framebuffer, no blur, no composite. That is
  // what keeps a scene like the physics pendulum as fast as it was before
  // bloom existed, and the picture is identical.
  it("draws straight to the screen when nothing glows", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      const { gl, log } = recordingGl();
      const exec = await WebGL2Executor.create(gl);
      log.binds.length = 0;
      exec.execute(plainFrame());
      assert.ok(log.binds.every((fb) => fb === null), "bound an off-screen framebuffer");
      assert.equal(log.fullscreen, 0, "ran a full-screen post-pass");
      assert.equal(log.clearBuffers, 0, "the screen has no bloom target to reset");
    } finally {
      global.fetch = originalFetch;
    }
  });

  // A frame that asks for bloom renders off-screen, blurs the emissive light
  // in six passes and composites it back: seven full-screen draws, ending on
  // the screen.
  it("blooms a frame that asks for it", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      const { gl, log } = recordingGl();
      const exec = await WebGL2Executor.create(gl);
      log.binds.length = 0;
      exec.execute(words([head(2, 2), 640, 400], [head(1, 4), f(0), f(0), f(0), f(1)], [head(12, 0)]));
      assert.ok(log.binds.some((fb) => fb !== null), "never rendered off-screen");
      assert.equal(log.fullscreen, 7);
      assert.equal(log.binds.at(-1), null, "the composite must land on the screen");
    } finally {
      global.fetch = originalFetch;
    }
  });

  // Asking GL for a uniform's location is a round trip to the driver. The
  // post-pass uniforms never move, so they are looked up once when the
  // executor is built, not again on every frame.
  it("looks up post-pass uniforms once, not every frame", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      const { gl, log } = recordingGl();
      const exec = await WebGL2Executor.create(gl);
      const bloomFrame = words([head(2, 2), 640, 400], [head(12, 0)]);
      exec.execute(bloomFrame);
      const afterFirst = log.lookups;
      exec.execute(bloomFrame);
      exec.execute(bloomFrame);
      assert.equal(log.lookups, afterFirst);
    } finally {
      global.fetch = originalFetch;
    }
  });
});

describe("WebGL2Executor textures", () => {
  /** A fake GL that hands out numbered textures and records texture calls. */
  const textureGl = () => {
    const log = { binds: [], deleted: [], samplers: [] };
    let next = 0;
    let unit = 0;
    const noop = () => {};
    const gl = new Proxy({
      TEXTURE0: 33984,
      createTexture: () => ({ tex: next++ }),
      deleteTexture: (t) => log.deleted.push(t.tex),
      activeTexture: (u) => { unit = u - 33984; },
      bindTexture: (_target, t) => { if (t) log.binds.push([unit, t.tex]); },
      getUniformLocation: (_prog, name) => name,
      uniform1i: (loc, v) => { if (TEXTURE_SLOTS.includes(loc)) log.samplers.push([loc, v]); },
      getShaderParameter: () => true, getProgramParameter: () => true,
      createShader: () => ({}), createProgram: () => ({}),
    }, { get: (t, k) => (k in t ? t[k] : noop) });
    return { gl, log };
  };

  const withShaders = async (fn) => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      await fn();
    } finally {
      global.fetch = originalFetch;
    }
  };

  // Each texture slot reads its own texture unit: albedo on unit 0,
  // metal/rough on 1, normal on 2. The executor points every program's
  // samplers at those units once, when it is built.
  it("points the samplers at units 0, 1 and 2", () => withShaders(async () => {
    const { gl, log } = textureGl();
    await WebGL2Executor.create(gl);
    assert.deepEqual(TEXTURE_SLOTS, ["u_albedoMap", "u_metalRoughMap", "u_normalMap"]);
    for (const [k, name] of TEXTURE_SLOTS.entries()) {
      assert.ok(log.samplers.some(([n, v]) => n === name && v === k), `${name} → unit ${k}`);
    }
  }));

  // A textures command binds each uploaded texture to its slot's unit, and
  // NO_TEXTURE binds that slot's own neutral 1×1 texture (white for colour
  // and metal/rough, flat for normals).
  it("binds uploaded and neutral textures by slot", () => withShaders(async () => {
    const { gl, log } = textureGl();
    const exec = await WebGL2Executor.create(gl);
    exec.uploadTexture(5, 1, 1, new Uint8Array(4), true);
    log.binds.length = 0;
    exec.execute(words([head(14, 3), 5, NO_TEXTURE, NO_TEXTURE]));
    assert.deepEqual(log.binds, [[0, exec.textures.get(5).tex], [1, exec.neutral[1].tex], [2, exec.neutral[2].tex]]);
    assert.notEqual(exec.neutral[1].tex, exec.neutral[2].tex);
  }));

  // Uploading a texture under an id that is already taken replaces it and
  // frees the old one on the GPU, so rebuilding a scene does not leak.
  it("replaces a texture and frees the old one", () => withShaders(async () => {
    const { gl, log } = textureGl();
    const exec = await WebGL2Executor.create(gl);
    exec.uploadTexture(0, 1, 1, new Uint8Array(4), false);
    const first = exec.textures.get(0).tex;
    exec.uploadTexture(0, 1, 1, new Uint8Array(4), false);
    assert.deepEqual(log.deleted, [first]);
    assert.notEqual(exec.textures.get(0).tex, first);
  }));

  // Binding an id that was never uploaded is a bug in the caller, reported
  // by name rather than drawn with whatever texture happened to be bound.
  it("refuses a texture that was never uploaded", () => withShaders(async () => {
    const { gl } = textureGl();
    const exec = await WebGL2Executor.create(gl);
    assert.throws(() => exec.execute(words([head(14, 3), 9, NO_TEXTURE, NO_TEXTURE])), /texture 9 was never uploaded/);
  }));
});
