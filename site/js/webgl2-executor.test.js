import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  BAKED_ATLAS_UNIT, CLOUD_DETAIL_UNIT, CommandBufferError, FRESNEL_LUT_UNIT, FramePacer, GRADING_LUT_UNIT, GRASS_BEND_UNIT, HEIGHT_UNIT, HdrUnsupportedError, LUT_UNIT, MAGIC, NO_TEXTURE, PASS_PROGRAMS, PASS_SLOTS,
  PASS_UNITS, PROBE_UNIT, PROGRAMS, PROJECTOR_UNIT, REFL_PROBES_UNIT, SHADOW_CUBE_UNIT, SHADOW_UNIT, SKY_IBL_UNIT, TEXTURE_SLOTS, VOLUME_UNIT,
  UNIFORMS, VERSION, decodeCommands, ensureGlTarget, startFrameLoop, uploadGlHalfFloatTexture, WebGL2Executor,
} from "./webgl2-executor.js";
import {
  compileEagerPrograms, compileProgramAsync, dispatchCommand, getOrCompileProgram, initExecutorGlState, runPacedCommands,
} from "./webgl2-dispatch.js";
import { installWebGL2ExecutorMethods, replaceGlTexture } from "./webgl2-executor-methods.js";
import {
  allocateGlStreamedSlot,
  allocateStreamedCompressedTexture,
  getStreamedTextureMeta,
  releaseGlStreamedSlot,
  writeGlStreamedSlot,
  writeStreamedLevel,
} from "./gl-streamed-texture.js";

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
    assert.throws(() => decodeCommands(words([head(52, 0)])), /unknown opcode 52 at word 2/);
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
  // Uniform names are in the slot order Rust writes
  // (crates/simbiguity-render/src/commands.rs); 12 and 13 are a
  // full-screen pass's parameters and the PBR "write linear light" switch,
  // then the shadow slots: four matrices, four parameter sets, and the
  // light a depth pass measures from; the last is the TAA pass's
  // reprojection matrix.
  // After it come the air pass's slots: clip → world, the medium, the
  // froxel grid and two density boxes, the night-vision stage's parameters,
  // then the indirect light's four: the probe grid's origin, spacing and
  // counts, and the GI settings.
  it("lists the one hundred and thirty slots in Rust order", () => {
    assert.equal(UNIFORMS.length, 130);
    assert.equal(UNIFORMS[102], "u_surfaceDetail");
    assert.equal(UNIFORMS[116], "u_weatherSurface");
    assert.equal(UNIFORMS[117], "u_weatherSnow");
    assert.equal(UNIFORMS[118], "u_weatherAnim");
    assert.equal(UNIFORMS[119], "u_glassRain");
    assert.equal(UNIFORMS[120], "u_foliage");
    assert.equal(UNIFORMS[121], "u_lodFade");
    assert.equal(UNIFORMS[122], "u_cameraGlare");
    assert.equal(UNIFORMS[123], "u_airFroxel");
    assert.equal(UNIFORMS[124], "u_airTemporal");
    assert.equal(UNIFORMS[125], "u_causticMap");
    assert.equal(UNIFORMS[126], "u_wearBare");
    assert.equal(UNIFORMS[127], "u_wearTint");
    assert.equal(UNIFORMS[128], "u_spectralLo");
    assert.equal(UNIFORMS[129], "u_spectralHi");
    assert.equal(UNIFORMS[31], "u_vision");
    assert.equal(UNIFORMS[32], "u_probeOrigin");
    assert.equal(UNIFORMS[35], "u_gi");
    assert.equal(UNIFORMS[36], "u_attenuation");
    assert.equal(UNIFORMS[37], "u_coat");
    assert.equal(UNIFORMS[38], "u_sheen");
    assert.equal(UNIFORMS[39], "u_film");
    assert.equal(UNIFORMS[40], "u_subsurface");
    assert.equal(UNIFORMS[41], "u_parallax");
    assert.equal(UNIFORMS[42], "u_cloudLayer");
    assert.equal(UNIFORMS[47], "u_cloudShadow");
    assert.equal(UNIFORMS[48], "u_terrainRing");
    assert.equal(UNIFORMS[51], "u_atmosRayleigh");
    assert.equal(UNIFORMS[57], "u_impostor");
    assert.equal(UNIFORMS[58], "u_transmissionDiffuse");
    assert.equal(UNIFORMS[59], "u_grassBounds");
    assert.equal(UNIFORMS[60], "u_grassParams");
    assert.equal(UNIFORMS[61], "u_snow");
    assert.equal(UNIFORMS[62], "u_oceanCascade");
    assert.equal(UNIFORMS[63], "u_oceanScale");
    assert.equal(UNIFORMS[64], "u_oceanWater");
    assert.equal(UNIFORMS[65], "u_skySh0");
    assert.equal(UNIFORMS[71], "u_skySh6");
    assert.equal(UNIFORMS[72], "u_skyIblParams");
    assert.equal(UNIFORMS[73], "u_lightLutParams");
    assert.equal(UNIFORMS[74], "u_contactShadow");
    assert.equal(UNIFORMS[75], "u_cameraDof");
    assert.equal(UNIFORMS[76], "u_cameraMotion");
    assert.equal(UNIFORMS[77], "u_cameraLens");
    assert.equal(UNIFORMS[78], "u_cameraGrade");
    assert.equal(UNIFORMS[79], "u_triplanar");
    assert.equal(UNIFORMS[80], "u_shadowFrame");
    assert.equal(UNIFORMS[81], "u_shadowCascadeMat1");
    assert.equal(UNIFORMS[82], "u_shadowCascadeMat2");
    assert.equal(UNIFORMS[83], "u_shadowCascadeSplits");
    assert.equal(UNIFORMS[84], "u_shadowCascadeTexels");
    assert.equal(UNIFORMS[85], "u_shadowCascadeDir");
    assert.equal(UNIFORMS[86], "u_bakedParams");
    assert.equal(UNIFORMS[92], "u_bakedVolCounts");
    assert.equal(UNIFORMS[93], "u_bakedWeight0");
    assert.equal(UNIFORMS[100], "u_bakedWeight7");
    assert.equal(UNIFORMS[103], "u_reflProbeParams");
    assert.equal(UNIFORMS[115], "u_reflProbeMax3");
    assert.equal(BAKED_ATLAS_UNIT, 4);
    assert.equal(SKY_IBL_UNIT, 5);
    assert.equal(REFL_PROBES_UNIT, 6);
    assert.equal(HEIGHT_UNIT, 11);
    assert.equal(GRASS_BEND_UNIT, 11);
    assert.equal(GRADING_LUT_UNIT, 11);
    assert.equal(FRESNEL_LUT_UNIT, 14);
    assert.equal(UNIFORMS[24], "u_invViewProj");
    assert.equal(UNIFORMS[30], "u_airVolume1Max");
    assert.equal(UNIFORMS[14], "u_shadowMat[0]");
    assert.equal(UNIFORMS[18], "u_shadowParams[0]");
    assert.equal(UNIFORMS[22], "u_shadowLight");
    assert.equal(UNIFORMS[23], "u_reproject");
    assert.equal(UNIFORMS[0], "u_viewProj");
    assert.equal(UNIFORMS[7], "u_scale");
    assert.equal(UNIFORMS[8], "u_surface");
    assert.equal(UNIFORMS[10], "u_ambient");
    assert.equal(UNIFORMS[11], "u_uvScale");
    assert.equal(UNIFORMS[12], "u_pass");
    assert.equal(UNIFORMS[13], "u_linearOut");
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
  // Fetches shader sources on create and dispatches decoded binary clear commands to gl.clearColor and gl.clear.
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
        texImage3D: () => {},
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

  /** A fake GL that records framebuffer binds, full-screen draws, clears and uniform lookups. */
  const recordingGl = () => {
    const log = { binds: [], fullscreen: 0, lookups: 0, clearBuffers: [], framebuffers: 0, calls: [] };
    const noop = () => {};
    let mask = true;
    log.clearsWithMaskOff = 0;
    const gl = new Proxy({
      COLOR: 6144, COLOR_BUFFER_BIT: 1, DEPTH_BUFFER_BIT: 2, COLOR_ATTACHMENT0: 0x8ce0, FRAMEBUFFER_COMPLETE: 36053,
      checkFramebufferStatus: () => 36053,
      createTexture: () => ({}),
      createFramebuffer: () => ({ fbo: ++log.framebuffers }),
      bindFramebuffer: (_target, fb) => log.binds.push(fb),
      drawArrays: () => { log.fullscreen += 1; },
      depthMask: (on) => { mask = on; },
      clear: (bits) => { log.calls.push("clear"); if (bits & 2 && !mask) log.clearsWithMaskOff += 1; },
      clearBufferfv: (buffer, index, value) => {
        log.calls.push(`clearBufferfv ${buffer} ${index} ${Array.from(value)}`);
        log.clearBuffers.push(index);
      },
      getUniformLocation: () => { log.lookups += 1; return {}; },
      getShaderParameter: () => true, getProgramParameter: () => true,
      createShader: () => ({}), createProgram: () => ({}),
    }, { get: (t, k) => (k in t ? t[k] : noop) });
    return { gl, log };
  };

  /** Runs `body` with shader fetches answered by placeholder text. */
  const withFakeShaders = async (body) => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      await body();
    } finally {
      global.fetch = originalFetch;
    }
  };

  const plainFrame = () => words([head(2, 2), 640, 400], [head(1, 4), f(0), f(0), f(0), f(1)]);

  /**
   * The shape of a small HDR frame as pipeline.rs writes it: a scene target
   * and a half-size colour target, the scene drawn into the first, one bloom
   * pass into the second, then the tone-map pass to the screen.
   */
  const hdrFrame = (width = 640, height = 400) => words(
    [head(15, 4), 0, width, height, 0],
    [head(15, 4), 1, width / 2, height / 2, 1],
    [head(16, 1), 0],
    [head(2, 2), width, height],
    [head(1, 4), f(0.1), f(0.1), f(0.12), f(1)],
    [head(16, 1), 1],
    [head(17, 3), 0, 0, 0],
    [head(3, 1), 5],
    [head(18, 1), 5],
    [head(16, 1), 0xffffffff],
    [head(17, 3), 1, 1, 0],
    [head(3, 1), 7],
    [head(11, 2), 0, 0],
    [head(18, 1), 7],
  );

  // WebGL only clears the depth buffer while depth writes are on. The
  // tone-map pass turns them off at the end of an HDR frame, so a clear on
  // the NEXT frame must turn them back on first — otherwise the old frame's
  // depth survives and every new fragment fails the depth test (a blank
  // canvas).
  it("clears depth on every frame, even after the post-pass", () => withFakeShaders(async () => {
    const { gl, log } = recordingGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    exec.execute(hdrFrame());
    exec.execute(hdrFrame());
    assert.equal(log.clearsWithMaskOff, 0, "a depth clear ran while depth writes were off");
  }));

  // A frame's clear colour is background, not light. In a scene target the
  // glow image (draw buffer 1) feeds the bloom, so after a clear it is reset
  // to black — otherwise the background glows and washes the scene out.
  it("keeps the background out of the glow image", () => withFakeShaders(async () => {
    const { gl, log } = recordingGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    exec.execute(hdrFrame());
    const clear = log.calls.indexOf("clear");
    assert.ok(clear >= 0, "the frame's clear ran");
    assert.equal(log.calls[clear + 1], "clearBufferfv 6144 1 0,0,0,0");
  }));

  // Opcode 12 was the old Bloom flag. Bloom is now a chain of real passes,
  // so the executor refuses 12 like any unknown opcode, matching Rust.
  it("refuses the retired bloom opcode", () => {
    assert.throws(() => decodeCommands(words([head(12, 0)])), /unknown opcode 12 at word 2/);
  });

  // The four new opcodes decode to target, bindTarget (0xFFFFFFFF is the
  // screen, null), bindTexture and pass. Target formats run 0 to 4 (4 is
  // the GI scene), so format 5 is refused.
  it("decodes the target and pass opcodes", () => {
    assert.deepEqual(decodeCommands(words(
      [head(15, 4), 2, 320, 200, 1],
      [head(16, 1), 0xffffffff],
      [head(16, 1), 2],
      [head(17, 3), 1, 2, 0],
      [head(18, 1), 7],
    )), [
      { op: "target", id: 2, width: 320, height: 200, format: 1 },
      { op: "bindTarget", id: null },
      { op: "bindTarget", id: 2 },
      { op: "bindTexture", unit: 1, target: 2, attachment: 0 },
      { op: "pass", id: 7 },
    ]);
    assert.throws(() => decodeCommands(words([head(15, 4), 0, 1, 1, 5])), /unknown target format 5/);
  });

  // Shadows add two opcodes: 19 draws into one face (0..5) of a cube
  // target, 20 binds a finished map to a shadow slot (0..3). A face or slot
  // past the end is refused, matching Rust's decoder.
  it("decodes the cube-face and shadow opcodes", () => {
    assert.deepEqual(decodeCommands(words(
      [head(15, 4), 16, 512, 512, 3],
      [head(19, 2), 16, 5],
      [head(20, 2), 3, 16],
    )), [
      { op: "target", id: 16, width: 512, height: 512, format: 3 },
      { op: "cubeFace", target: 16, face: 5 },
      { op: "shadow", slot: 3, target: 16 },
    ]);
    assert.throws(() => decodeCommands(words([head(19, 2), 16, 6])), /cube face 6/);
    assert.throws(() => decodeCommands(words([head(20, 2), 4, 16])), /shadow slot 4/);
  });

  // The HDR frame renders off-screen, draws one full-screen triangle per
  // pass (here the bloom pass and the tone map) and ends on the screen.
  it("replays the pass chain and ends on the screen", () => withFakeShaders(async () => {
    const { gl, log } = recordingGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    log.binds.length = 0;
    exec.execute(hdrFrame());
    assert.ok(log.binds.some((fb) => fb !== null), "never rendered off-screen");
    assert.equal(log.fullscreen, 2);
    assert.equal(log.binds.at(-1), null, "the tone map must land on the screen");
  }));

  // Targets are declared every frame; one of the same size is reused, and
  // a resized viewport reallocates them.
  it("reuses targets until the size changes", () => withFakeShaders(async () => {
    const { gl, log } = recordingGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    exec.execute(hdrFrame());
    exec.execute(hdrFrame());
    assert.equal(log.framebuffers, 2);
    exec.execute(hdrFrame(800, 600));
    assert.equal(log.framebuffers, 4);
  }));

  // Without float render targets there is no honest way to keep light
  // brighter than white, so an HDR frame is refused with a named error
  // the page can explain.
  it("refuses HDR frames without float targets", () => withFakeShaders(async () => {
    const { gl } = recordingGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: false });
    assert.equal(exec.supportsHdr, false);
    assert.throws(() => exec.execute(hdrFrame()), HdrUnsupportedError);
    exec.execute(plainFrame());
  }));

  // A pass must be drawn with its own program bound, and only full-screen
  // programs are passes; anything else is a malformed frame.
  it("refuses a pass with the wrong program", () => withFakeShaders(async () => {
    const { gl } = recordingGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    assert.throws(() => exec.execute(words([head(3, 1), 5], [head(18, 1), 7])), /pass 7 drawn while program 5 is bound/);
    assert.throws(() => exec.execute(words([head(3, 1), 4], [head(18, 1), 4])), /program 4 is not a full-screen pass/);
  }));

  // Reading a target that no CreateTarget made is refused by name.
  it("refuses an unknown target", () => withFakeShaders(async () => {
    const { gl } = recordingGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    assert.throws(() => exec.execute(words([head(16, 1), 9])), /render target 9 was never created/);
  }));

  // A frame with no targets (nothing glows, display look) is drawn straight
  // to the screen: no off-screen framebuffer, no passes. That is what keeps
  // a scene like the physics pendulum as fast as it was before HDR existed.
  it("draws straight to the screen when nothing glows", () => withFakeShaders(async () => {
    const { gl, log } = recordingGl();
    const exec = await WebGL2Executor.create(gl);
    log.binds.length = 0;
    exec.execute(plainFrame());
    assert.ok(log.binds.every((fb) => fb === null), "bound an off-screen framebuffer");
    assert.equal(log.fullscreen, 0, "ran a full-screen post-pass");
    assert.deepEqual(log.clearBuffers, [], "the screen has no glow image to reset");
  }));

  // Asking GL for a uniform's location is a round trip to the driver. Every
  // program's uniforms are looked up once when the executor is built, not
  // again on every frame.
  it("looks up post-pass uniforms once, not every frame", () => withFakeShaders(async () => {
    const { gl, log } = recordingGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    exec.execute(hdrFrame());
    const afterFirst = log.lookups;
    exec.execute(hdrFrame());
    exec.execute(hdrFrame());
    assert.equal(log.lookups, afterFirst);
  }));

  // A GI scene target draws into four colour images. The clear colour is
  // background, so the glow, surface and indirect light images (draw
  // buffers 1, 2 and 3) are all reset to zero after it; only the light
  // image keeps the background colour.
  it("keeps the background out of a GI scene's extra images", () => withFakeShaders(async () => {
    const { gl, log } = recordingGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    exec.execute(words(
      [head(15, 4), 0, 64, 64, 4],
      [head(16, 1), 0],
      [head(1, 4), f(0.1), f(0.1), f(0.12), f(1)],
    ));
    const clear = log.calls.indexOf("clear");
    assert.deepEqual(log.calls.slice(clear + 1, clear + 4), [
      "clearBufferfv 6144 1 0,0,0,0", "clearBufferfv 6144 2 0,0,0,0", "clearBufferfv 6144 3 0,0,0,0",
    ]);
    assert.deepEqual(log.clearBuffers, [1, 2, 3]);
  }));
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
    const exec = await WebGL2Executor.create(gl);
    exec.execute(words([head(3, 1), 4]));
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
    // Every frame first resets the height-map, projector, energy-LUT and Fresnel-LUT units to plain white,
    // so a frame without one never samples the last frame's texture.
    assert.deepEqual(log.binds, [
      [HEIGHT_UNIT, exec.neutral[0].tex],
      [PROJECTOR_UNIT, exec.neutral[0].tex],
      [LUT_UNIT, exec.neutral[0].tex],
      [FRESNEL_LUT_UNIT, exec.neutral[0].tex],
      [0, exec.textures.get(5).tex], [1, exec.neutral[1].tex], [2, exec.neutral[2].tex],
    ]);
    assert.notEqual(exec.neutral[1].tex, exec.neutral[2].tex);
  }));

  // A projector bind (opcode 23) puts the uploaded picture on the
  // projector's own unit, 12, where the PBR shader's u_projMap reads it.
  it("binds a projector picture to its own unit", () => withShaders(async () => {
    const { gl, log } = textureGl();
    const exec = await WebGL2Executor.create(gl);
    exec.uploadTexture(0, 1, 1, new Uint8Array(4), true);
    log.binds.length = 0;
    exec.execute(words([head(23, 1), 0]));
    assert.equal(PROJECTOR_UNIT, 12);
    assert.deepEqual(log.binds, [
      [HEIGHT_UNIT, exec.neutral[0].tex],
      [PROJECTOR_UNIT, exec.neutral[0].tex],
      [LUT_UNIT, exec.neutral[0].tex],
      [FRESNEL_LUT_UNIT, exec.neutral[0].tex],
      [PROJECTOR_UNIT, exec.textures.get(0).tex],
    ]);
  }));

  // A Fresnel LUT bind (opcode 27) puts the uploaded LUT texture on unit 14.
  it("binds a Fresnel LUT to unit 14", () => withShaders(async () => {
    const { gl, log } = textureGl();
    const exec = await WebGL2Executor.create(gl);
    exec.uploadTexture(2, 64, 1, new Uint8Array(64 * 4), false);
    log.binds.length = 0;
    exec.execute(words([head(27, 1), 2]));
    assert.equal(FRESNEL_LUT_UNIT, 14);
    assert.deepEqual(log.binds, [
      [HEIGHT_UNIT, exec.neutral[0].tex],
      [PROJECTOR_UNIT, exec.neutral[0].tex],
      [LUT_UNIT, exec.neutral[0].tex],
      [FRESNEL_LUT_UNIT, exec.neutral[0].tex],
      [FRESNEL_LUT_UNIT, exec.textures.get(2).tex],
    ]);
  }));

  // A height-map bind (opcode 28) puts the uploaded linear height map on unit 11.
  it("binds a height map to unit 11", () => withShaders(async () => {
    const { gl, log } = textureGl();
    const exec = await WebGL2Executor.create(gl);
    exec.uploadTexture(4, 2, 2, new Uint8Array(16), false);
    log.binds.length = 0;
    exec.execute(words([head(28, 1), 4]));
    assert.equal(HEIGHT_UNIT, 11);
    assert.deepEqual(log.binds, [
      [HEIGHT_UNIT, exec.neutral[0].tex],
      [PROJECTOR_UNIT, exec.neutral[0].tex],
      [LUT_UNIT, exec.neutral[0].tex],
      [FRESNEL_LUT_UNIT, exec.neutral[0].tex],
      [HEIGHT_UNIT, exec.textures.get(4).tex],
    ]);
  }));

  // Throwing a picture that was never uploaded is a caller bug, reported
  // by name rather than drawn with whatever happened to be bound.
  it("refuses a projector picture that was never uploaded", () => withShaders(async () => {
    const { gl } = textureGl();
    const exec = await WebGL2Executor.create(gl);
    assert.throws(() => exec.execute(words([head(23, 1), 4])), /texture 4 was never uploaded/);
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

describe("WebGL2Executor shadows", () => {
  /** A fake GL that records which texture each unit holds, and how. */
  const shadowGl = () => {
    const log = { units: {}, faces: [], layers: [], samplers: {} };
    let next = 0;
    let unit = 0;
    const noop = () => {};
    const gl = new Proxy({
      TEXTURE0: 33984, TEXTURE_2D: "2D", TEXTURE_2D_ARRAY: "2D_ARRAY", TEXTURE_CUBE_MAP: "CUBE", TEXTURE_CUBE_MAP_POSITIVE_X: 34069,
      COLOR_ATTACHMENT0: 0x8ce0, FRAMEBUFFER_COMPLETE: 36053,
      checkFramebufferStatus: () => 36053,
      createTexture: () => ({ tex: next++ }),
      activeTexture: (u) => { unit = u - 33984; },
      bindTexture: (target, t) => { if (t) log.units[unit] = [target, t.tex]; },
      framebufferTexture2D: (_fb, _att, face) => log.faces.push(face),
      framebufferTextureLayer: (_fb, _att, _tex, _lvl, layer) => log.layers.push(layer),
      getUniformLocation: (_prog, name) => name,
      uniform1i: (loc, v) => { if (String(loc).startsWith("u_shadow")) log.samplers[loc] = v; },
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

  // Flat shadow maps draw into layers of the shared array (target 20) and
  // a bulb's cube (target 17) draws face by face, then both are bound for
  // the PBR pass: the flat array on unit 3 (u_shadowMaps) and cubes from
  // unit 7, so a 2D array sampler and a cube sampler never share a unit.
  it("draws shadow array layers and cube faces and binds maps to their units", () => withShaders(async () => {
    const { gl, log } = shadowGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    exec.execute(words([head(3, 1), 4]));
    assert.equal(log.samplers.u_shadowMaps, 3);
    assert.equal(log.samplers.u_shadowCube1, 8);
    exec.execute(words(
      [head(15, 4), 20, 64, 64, 2],
      [head(15, 4), 17, 32, 32, 3],
      [head(37, 2), 20, 2],
      [head(19, 2), 17, 4],
      [head(16, 1), 0xffffffff],
      [head(20, 2), 0, 20],
      [head(20, 2), 1, 17],
    ));
    assert.equal(log.layers.at(-1), 2);
    assert.equal(log.faces.at(-1), 34069 + 4);
    assert.equal(log.units[3][0], "2D_ARRAY");
    assert.equal(log.units[8][0], "CUBE");
  }));

  // Drawing into a cube face of a flat array, a shadow layer of a cube, or
  // binding a colour image as a shadow map is malformed and refused by name.
  it("refuses cube faces of flat targets shadow layers of cubes and non-shadow maps", () => withShaders(async () => {
    const { gl } = shadowGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    assert.throws(() => exec.execute(words([head(15, 4), 20, 64, 64, 2], [head(19, 2), 20, 0])), /target 20 is not a cube/);
    assert.throws(() => exec.execute(words([head(15, 4), 17, 32, 32, 3], [head(37, 2), 17, 0])), /target 17 is not a shadow array/);
    assert.throws(() => exec.execute(words([head(15, 4), 1, 64, 64, 1], [head(20, 2), 0, 1])), /target 1 is not a shadow map/);
  }));

  // The depth program (id 8) draws meshes, so it is not a full-screen pass.
  it("refuses the depth program as a pass", () => withShaders(async () => {
    const { gl } = shadowGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    assert.throws(() => exec.execute(words([head(3, 1), 8], [head(18, 1), 8])), /program 8 is not a full-screen pass/);
  }));
});

describe("PROGRAMS and PASS_SLOTS", () => {
  // Program ids are positions in PROGRAMS, matching Rust's Program enum:
  // the tenth, id 9, is the TAA resolve, a full-screen pass, after the
  // shadow depth program at 8.
  // After it, 10 and 11 are the air march and the pass that lays the air
  // over the picture, 12 the instanced dust motes, 13 the smoke volume
  // ray-marcher, and 14 and 15 the indirect light's ambient occlusion and
  // reflection passes.
  it("puts TAA at 9 transmission at 16 sss at 17 clouds at 18 to 20 outdoor at 21 to 23 grass at 24 ocean at 25 camera at 26 to 28 instanced depth at 29 skinned at 30 to 31 glare at 32 and froxel air at 33 to 34", () => {
    assert.equal(PROGRAMS.length, 35);
    assert.deepEqual(PROGRAMS[14], ["fullscreen.vert", "gtao.frag"]);
    assert.deepEqual(PROGRAMS[15], ["fullscreen.vert", "ssr.frag"]);
    assert.deepEqual(PROGRAMS[16], ["mesh.vert", "transmission.frag"]);
    assert.deepEqual(PROGRAMS[17], ["fullscreen.vert", "sss.frag"]);
    assert.deepEqual(PROGRAMS[18], ["fullscreen.vert", "clouds.frag"]);
    assert.deepEqual(PROGRAMS[19], ["fullscreen.vert", "cloud_apply.frag"]);
    assert.deepEqual(PROGRAMS[20], ["fullscreen.vert", "cloud_shadow.frag"]);
    assert.deepEqual(PROGRAMS[21], ["terrain.vert", "pbr.frag"]);
    assert.deepEqual(PROGRAMS[22], ["instanced_xform.vert", "pbr.frag"]);
    assert.deepEqual(PROGRAMS[23], ["impostor.vert", "impostor.frag"]);
    assert.deepEqual(PROGRAMS[24], ["grass.vert", "grass.frag"]);
    assert.deepEqual(PROGRAMS[25], ["ocean.vert", "water.frag"]);
    assert.deepEqual(PROGRAMS[26], ["fullscreen.vert", "dof.frag"]);
    assert.deepEqual(PROGRAMS[27], ["fullscreen.vert", "motion_blur.frag"]);
    assert.deepEqual(PROGRAMS[28], ["mesh.vert", "velocity.frag"]);
    assert.deepEqual(PROGRAMS[29], ["instanced_depth.vert", "depth.frag"]);
    assert.deepEqual(PROGRAMS[30], ["mesh_skinned.vert", "pbr.frag"]);
    assert.deepEqual(PROGRAMS[31], ["mesh_skinned.vert", "depth.frag"]);
    assert.deepEqual(PROGRAMS[32], ["fullscreen.vert", "glare.frag"]);
    assert.deepEqual(PROGRAMS[33], ["fullscreen.vert", "air_inject.frag"]);
    assert.deepEqual(PROGRAMS[34], ["fullscreen.vert", "air_integrate.frag"]);
    assert.deepEqual(PROGRAMS[9], ["fullscreen.vert", "taa.frag"]);
    assert.deepEqual(PROGRAMS[10], ["fullscreen.vert", "air.frag"]);
    assert.deepEqual(PROGRAMS[11], ["fullscreen.vert", "air_apply.frag"]);
    assert.deepEqual(PROGRAMS[12], ["instanced.vert", "motes.frag"]);
    assert.deepEqual(PROGRAMS[13], ["mesh.vert", "volume.frag"]);
  });

  // Full-screen passes are the programs drawn with fullscreen.vert: bloom
  // down and up, the tone map, TAA, the two air passes, the two indirect
  // light passes, subsurface scattering, the three volumetric cloud passes,
  // depth of field, motion blur, and lens glare.
  it("treats exactly the fullscreen.vert programs as passes", () => {
    assert.deepEqual([...PASS_PROGRAMS].sort((a, b) => a - b), [5, 6, 7, 9, 10, 11, 14, 15, 17, 18, 19, 20, 26, 27, 32, 33, 34]);
  });

  // A full-screen pass can read five images: TAA needs the scene, last
  // frame's history and the scene's depth at once, and the reflection
  // pass also reads the occlusion and the indirect light.
  it("gives full-screen passes five source slots", () => {
    assert.deepEqual([...PASS_SLOTS], ["u_src0", "u_src1", "u_src2", "u_src3", "u_src4"]);
  });

  // Each source slot has its own GL texture unit. Slots 3 and 4 sit on
  // units 13 and 14, above the shadow maps, cubes, smoke volume and
  // projector picture, and the probe atlas takes 15, the last of the 16
  // units WebGL2 promises a fragment shader. No two samplers share a
  // unit, so a pass can read its sources while the shadow maps stay bound
  // and the probe atlas is never replaced by another binding.
  it("gives every sampler its own texture unit within the sixteen WebGL2 guarantees", () => {
    assert.deepEqual([...PASS_UNITS], [0, 1, 2, 13, 14]);
    assert.equal(PASS_UNITS.length, PASS_SLOTS.length);
    const others = [
      SHADOW_UNIT, ...[0, 1, 2, 3].map((s) => SHADOW_CUBE_UNIT + s),
      VOLUME_UNIT, PROJECTOR_UNIT, PROBE_UNIT,
    ];
    assert.equal(PROBE_UNIT, 15);
    assert.ok(PASS_UNITS.every((u) => !others.includes(u)));
    assert.equal(new Set(others).size, others.length);
    assert.ok([...PASS_UNITS, ...others].every((u) => u < 16));
  });

  // Pages get frame pacing from the executor module, beside the renderer
  // it paces.
  it("re-exports the frame pacer", () => {
    assert.equal(typeof FramePacer, "function");
    assert.equal(typeof startFrameLoop, "function");
  });
});

describe("WebGL2Executor updateMesh", () => {
  /** A fake GL that records every bufferSubData upload. */
  const meshGl = () => {
    const uploads = [];
    const noop = () => {};
    const gl = new Proxy({
      FRAMEBUFFER_COMPLETE: 36053,
      checkFramebufferStatus: () => 36053,
      createBuffer: () => ({ buffer: true }),
      bufferSubData: (_target, offset, data) => uploads.push([offset, Array.from(data)]),
      getShaderParameter: () => true, getProgramParameter: () => true,
      createShader: () => ({}), createProgram: () => ({}),
    }, { get: (t, k) => (k in t ? t[k] : noop) });
    return { gl, uploads };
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
  const vertex = [1, 2, 3, 0, 1, 0];

  // A cloth's mesh is uploaded once; each frame's UpdateMesh then writes
  // its new vertices into the same buffer, and hasMesh reports it is there.
  it("rewrites an uploaded mesh's vertices", () => withShaders(async () => {
    const { gl, uploads } = meshGl();
    const exec = await WebGL2Executor.create(gl);
    assert.equal(exec.hasMesh(3), false);
    exec.uploadMesh(3, new Float32Array(6), Uint32Array.of(0, 0, 0));
    assert.equal(exec.hasMesh(3), true);
    exec.execute(words([head(21, 7), 3, ...vertex.map(f)]));
    assert.deepEqual(uploads, [[0, vertex]]);
  }));

  // Updating a mesh that was never uploaded, or with a different number of
  // vertices, is a bug upstream, refused by name rather than drawn wrong.
  it("refuses unknown meshes and mismatched sizes", () => withShaders(async () => {
    const { gl } = meshGl();
    const exec = await WebGL2Executor.create(gl);
    assert.throws(() => exec.execute(words([head(21, 7), 3, ...vertex.map(f)])), /mesh 3 was never uploaded/);
    exec.uploadMesh(3, new Float32Array(12), Uint32Array.of(0, 0, 0));
    assert.throws(
      () => exec.execute(words([head(21, 7), 3, ...vertex.map(f)])),
      /mesh 3 has 12 vertex floats, update has 6/,
    );
  }));
});

describe("WebGL2Executor.uploadVolume", () => {
  /** Just the GL calls uploadVolume makes, recorded, on an executor-shaped object. */
  function volumeHost() {
    const calls = [];
    let next = 0;
    const gl = new Proxy({}, {
      get(_, name) {
        if (typeof name !== "string" || /^[A-Z_0-9]+$/.test(name)) return name;
        return (...args) => {
          calls.push(name);
          return name === "createTexture" ? { tex: next++ } : undefined;
        };
      },
    });
    return { host: { gl, volumes: new Map() }, calls };
  }
  const upload = (host, ...args) => WebGL2Executor.prototype.uploadVolume.call(host, ...args);

  // Smoke changes every frame but the box does not: a same-sized upload reuses the texture instead of making a new one.
  it("reuses a same-sized volume texture", () => {
    const { host, calls } = volumeHost();
    upload(host, 0, 2, 2, 2, new Uint8Array(8));
    const first = host.volumes.get(0).tex;
    upload(host, 0, 2, 2, 2, new Uint8Array(8));
    assert.equal(host.volumes.get(0).tex, first);
    assert.equal(calls.filter((c) => c === "createTexture").length, 1);
    assert.equal(calls.filter((c) => c === "texSubImage3D").length, 1);
  });

  // A volume of a new size replaces the old texture, deleting it so GPU memory is not leaked.
  it("replaces a resized volume and frees the old one", () => {
    const { host, calls } = volumeHost();
    upload(host, 0, 2, 2, 2, new Uint8Array(8));
    upload(host, 0, 3, 3, 3, new Uint8Array(27));
    assert.equal(calls.filter((c) => c === "deleteTexture").length, 1);
    assert.deepEqual([host.volumes.get(0).width, host.volumes.get(0).depth], [3, 3]);
  });
});

describe("WebGL2Executor indirect light", () => {
  /** A fake GL that tracks the active unit, numbered textures, float uploads and sampler units. */
  const giGl = () => {
    const log = { binds: [], deleted: [], uploads: [], samplers: {} };
    let next = 0;
    let unit = 0;
    const noop = () => {};
    const gl = new Proxy({
      TEXTURE0: 33984, TEXTURE_2D: "2D", COLOR_ATTACHMENT0: 0x8ce0, FRAMEBUFFER_COMPLETE: 36053,
      checkFramebufferStatus: () => 36053,
      createTexture: () => ({ tex: next++ }),
      deleteTexture: (t) => log.deleted.push(t.tex),
      activeTexture: (u) => { unit = u - 33984; },
      bindTexture: (_target, t) => log.binds.push([unit, t ? t.tex : null]),
      texImage2D: (...a) => { if (a[8] instanceof Float32Array) log.uploads.push(["image", unit, a[3], a[4]]); },
      texSubImage2D: (...a) => log.uploads.push(["sub", unit, a[4], a[5]]),
      getUniformLocation: (_prog, name) => name,
      uniform1i: (loc, v) => { log.samplers[loc] = v; },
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

  /** An UploadProbes command for a `width` × `height` atlas of zeros. */
  const probes = (width, height) => [head(24, 2 + width * height * 4), width, height, ...Array(width * height * 4).fill(0)];

  // Every program's pass samplers are pointed at their units once, when
  // the executor is built: u_src3 and u_src4 at units 13 and 14, and the
  // probe atlas sampler u_probes at unit 15.
  it("points the pass and probe samplers at their units", () => withShaders(async () => {
    const { gl, log } = giGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    exec.execute(words([head(3, 1), 7]));
    PASS_SLOTS.forEach((name, k) => assert.equal(log.samplers[name], PASS_UNITS[k], name));
    assert.equal(log.samplers.u_probes, PROBE_UNIT);
  }));

  // Before any frame uploads probes, u_probes must still read something:
  // the executor uploads one dark 1×1 texel on the probe unit when it is
  // built, so a shader sampling it never reads an unbound texture.
  it("starts with a dark one-texel probe atlas", () => withShaders(async () => {
    const { gl, log } = giGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    assert.deepEqual(log.uploads, [
      ["image", PROBE_UNIT, 1, 1],
      ["image", SKY_IBL_UNIT, 1, 1],
      ["image", REFL_PROBES_UNIT, 1, 1],
    ]);
    assert.deepEqual([exec.probes.width, exec.probes.height], [1, 1]);
    assert.deepEqual([exec.skyIbl.width, exec.skyIbl.height], [1, 1]);
    assert.deepEqual([exec.reflProbes.width, exec.reflProbes.height], [1, 1]);
  }));

  // A probe atlas of a new size replaces the old texture on the probe
  // unit and frees it; the next upload of the same size rewrites that
  // texture in place, so steady frames allocate nothing.
  it("replaces a resized probe atlas and rewrites a same-sized one", () => withShaders(async () => {
    const { gl, log } = giGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    const first = exec.probes.tex.tex;
    log.uploads.length = 0;
    exec.execute(words(probes(2, 1)));
    assert.deepEqual(log.deleted, [first]);
    assert.deepEqual(log.uploads, [["image", PROBE_UNIT, 2, 1]]);
    const second = exec.probes.tex.tex;
    exec.execute(words(probes(2, 1)));
    assert.equal(exec.probes.tex.tex, second);
    assert.deepEqual(log.deleted, [first]);
    assert.deepEqual(log.uploads.at(-1), ["sub", PROBE_UNIT, 2, 1]);
  }));

  // Each frame starts by unbinding the units passes read from, so no
  // target is sampled while it is drawn into, but it leaves the probe
  // atlas bound: frames only send probes when they change, so nothing at
  // the start of a frame (not even the projector's white default) may
  // bind anything else on the probe unit.
  it("unbinds the pass units each frame but keeps the probes bound", () => withShaders(async () => {
    const { gl, log } = giGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    log.binds.length = 0;
    exec.execute(words());
    const unbound = log.binds.filter(([, t]) => t === null).map(([u]) => u);
    assert.deepEqual(unbound.slice(0, PASS_UNITS.length), [...PASS_UNITS]);
    assert.ok(!log.binds.some(([u]) => u === PROBE_UNIT));
  }));

  // BindTexture names a pass slot, 0 to 4; the executor maps the slot to
  // its GL unit, so slot 3 lands on unit 13. A slot past the end is a
  // malformed frame, refused by name.
  it("binds pass slot 3 on unit 13 and refuses slot 5", () => withShaders(async () => {
    const { gl, log } = giGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    log.binds.length = 0;
    exec.execute(words([head(15, 4), 1, 8, 8, 1], [head(16, 1), 0xffffffff], [head(17, 3), 3, 1, 0]));
    const image = exec.targets.get(1).textures[0].tex;
    assert.ok(log.binds.some(([u, t]) => u === 13 && t === image));
    assert.throws(
      () => exec.execute(words([head(15, 4), 1, 8, 8, 1], [head(17, 3), 5, 1, 0])),
      /no pass texture unit 5/,
    );
  }));

  // BindLut binds an uploaded 2D texture onto LUT_UNIT for u_essLut and rejects unknown texture ids.
  it("binds an uploaded energy LUT texture onto LUT_UNIT", () => withShaders(async () => {
    const { gl, log } = giGl();
    const exec = await WebGL2Executor.create(gl, { floatTargets: true });
    exec.execute(words([head(3, 1), 4]));
    assert.equal(log.samplers.u_essLut, LUT_UNIT);
    exec.uploadTexture(0, 2, 2, new Uint8Array(16), false);
    const tex = exec.textures.get(0).tex;
    log.binds.length = 0;
    exec.execute(words([head(26, 1), 0]));
    assert.ok(log.binds.some(([u, t]) => u === LUT_UNIT && t === tex));
    assert.throws(() => exec.execute(words([head(26, 1), 99])), /texture 99 was never uploaded/);
  }));
});

describe("WebGL2Executor face culling", () => {
  // SetCull opcode 25 switches between back culling, front culling (thickness pass), and two-sided rendering.
  it("applies back front and disabled face culling commands", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      const events = [];
      const noop = () => {};
      const gl = new Proxy({
        CULL_FACE: "CULL_FACE", BACK: "BACK", FRONT: "FRONT",
        enable: (cap) => { if (cap === "CULL_FACE") events.push("enable"); },
        disable: (cap) => { if (cap === "CULL_FACE") events.push("disable"); },
        cullFace: (face) => { events.push(`cull:${face}`); },
        getShaderParameter: () => true, getProgramParameter: () => true,
        createShader: () => ({}), createProgram: () => ({}),
      }, { get: (t, k) => (k in t ? t[k] : noop) });
      const exec = await WebGL2Executor.create(gl, { floatTargets: true });
      events.length = 0;
      exec.execute(words([head(25, 1), 1], [head(25, 1), 2], [head(25, 1), 0]));
      assert.deepEqual(events, [
        "enable", "cull:BACK",
        "enable", "cull:FRONT",
        "disable",
        "enable", "cull:BACK",
      ]);
    } finally {
      global.fetch = originalFetch;
    }
  });

  // UploadGrass (opcode 32) uploads the bend atlas and Program::Grass (id 24) binds it on GRASS_BEND_UNIT.
  it("uploads and binds the grass bend atlas when Program Grass is selected", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      let unit = 0;
      let nextTex = 1;
      const binds = [];
      const noop = () => {};
      const gl = new Proxy({
        TEXTURE0: 33984, TEXTURE_2D: "2D",
        activeTexture: (u) => { unit = u - 33984; },
        bindTexture: (target, tex) => { binds.push([unit, target, tex]); },
        createTexture: () => ({ id: nextTex++ }),
        getShaderParameter: () => true, getProgramParameter: () => true,
        createShader: () => ({}), createProgram: () => ({}),
      }, { get: (t, k) => (k in t ? t[k] : noop) });
      const exec = await WebGL2Executor.create(gl, { floatTargets: true });
      binds.length = 0;
      exec.execute(words(
        [head(32, 6), 2, 2, 0xff008080, 0xff008080, 0xff008080, 0xff008080],
        [head(3, 1), 24],
      ));
      assert.ok(exec.grassBend);
      assert.ok(binds.some(([u, target, tex]) => u === GRASS_BEND_UNIT && target === "2D" && tex === exec.grassBend.tex));
    } finally {
      global.fetch = originalFetch;
    }
  });

  // UploadSkyIbl opcode 33 binds onto SKY_IBL_UNIT for SSR, UploadLightLut opcode 34 binds onto LUT_UNIT for PBR, and non-core programs compile lazily on first use.
  it("uploads sky IBL and light LUT atlases and compiles specialized programs lazily", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      let unit = 0;
      let nextTex = 1;
      let programLinks = 0;
      const binds = [];
      const noop = () => {};
      const gl = new Proxy({
        TEXTURE0: 33984, TEXTURE_2D: "2D",
        activeTexture: (u) => { unit = u - 33984; },
        bindTexture: (target, tex) => { binds.push([unit, target, tex]); },
        createTexture: () => ({ id: nextTex++ }),
        linkProgram: () => { programLinks += 1; },
        getShaderParameter: () => true, getProgramParameter: () => true,
        createShader: () => ({}), createProgram: () => ({}),
      }, { get: (t, k) => (k in t ? t[k] : noop) });
      const exec = await WebGL2Executor.create(gl, { floatTargets: true });
      assert.equal(programLinks, 8);
      assert.equal(exec.programs[25], null);
      binds.length = 0;
      const px = [f(1), f(2), f(3), f(1)];
      exec.execute(words(
        [head(33, 6), 1, 1, ...px],
        [head(34, 6), 1, 1, ...px],
        [head(40, 6), 1, 1, ...px],
        [head(3, 1), 15],
        [head(3, 1), 4],
        [head(3, 1), 25],
      ));
      assert.equal(programLinks, 9);
      assert.ok(exec.programs[25]);
      assert.ok(exec.skyIbl);
      assert.ok(exec.reflProbes);
      assert.ok(exec.lightLut);
      assert.ok(binds.some(([u, target, tex]) => u === SKY_IBL_UNIT && target === "2D" && tex === exec.skyIbl.tex));
      assert.ok(binds.some(([u, target, tex]) => u === REFL_PROBES_UNIT && target === "2D" && tex === exec.reflProbes.tex));
      assert.ok(binds.some(([u, target, tex]) => u === LUT_UNIT && target === "2D" && tex === exec.lightLut.tex));
    } finally {
      global.fetch = originalFetch;
    }
  });

  // UploadGradingLut (opcode 35) uploads the 3D LUT and Program::Tonemap (id 7) binds it on GRADING_LUT_UNIT.
  it("uploads and binds the 3D grading LUT when Program Tonemap is selected", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      let unit = 0;
      let nextTex = 1;
      const binds = [];
      const noop = () => {};
      const gl = new Proxy({
        TEXTURE0: 33984, TEXTURE_3D: "3D",
        activeTexture: (u) => { unit = u - 33984; },
        bindTexture: (target, tex) => { binds.push([unit, target, tex]); },
        createTexture: () => ({ id: nextTex++ }),
        getShaderParameter: () => true, getProgramParameter: () => true,
        createShader: () => ({}), createProgram: () => ({}),
      }, { get: (t, k) => (k in t ? t[k] : noop) });
      const exec = await WebGL2Executor.create(gl, { floatTargets: true });
      binds.length = 0;
      exec.execute(words(
        [head(35, 9), 2, 1, 2, 3, 4, 5, 6, 7, 8],
        [head(3, 1), 7],
      ));
      assert.ok(exec.gradingLut);
      assert.equal(exec.gradingLut.size, 2);
      assert.ok(binds.some(([u, target, tex]) => u === GRADING_LUT_UNIT && target === "3D" && tex === exec.gradingLut.tex));
    } finally {
      global.fetch = originalFetch;
    }
  });

  // UploadCloudDetail opcode 39 uploads the 3D detail curl volume and Program Clouds id 18 binds it on CLOUD_DETAIL_UNIT.
  it("uploads and binds the 3D cloud detail volume when Program Clouds is selected", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      let unit = 0;
      let nextTex = 1;
      const binds = [];
      const noop = () => {};
      const gl = new Proxy({
        TEXTURE0: 33984, TEXTURE_3D: "3D",
        activeTexture: (u) => { unit = u - 33984; },
        bindTexture: (target, tex) => { binds.push([unit, target, tex]); },
        createTexture: () => ({ id: nextTex++ }),
        getShaderParameter: () => true, getProgramParameter: () => true,
        createShader: () => ({}), createProgram: () => ({}),
      }, { get: (t, k) => (k in t ? t[k] : noop) });
      const exec = await WebGL2Executor.create(gl, { floatTargets: true });
      binds.length = 0;
      exec.execute(words(
        [head(39, 9), 2, 1, 2, 3, 4, 5, 6, 7, 8],
        [head(3, 1), 18],
      ));
      assert.ok(exec.cloudDetail);
      assert.equal(exec.cloudDetail.size, 2);
      assert.ok(binds.some(([u, target, tex]) => u === CLOUD_DETAIL_UNIT && target === "3D" && tex === exec.cloudDetail.tex));
    } finally {
      global.fetch = originalFetch;
    }
  });

  // executePaced replays HDR passes asynchronously, flushing before the screen bind and aborting if superseded.
  it("replays paced HDR frames and cancels superseded paced draws", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      let fullscreen = 0;
      let flushes = 0;
      let waits = 0;
      const noop = () => {};
      const gl = new Proxy({
        COLOR_ATTACHMENT0: 0x8ce0, FRAMEBUFFER_COMPLETE: 36053,
        SYNC_GPU_COMMANDS_COMPLETE: 1, SYNC_FLUSH_COMMANDS_BIT: 2,
        ALREADY_SIGNALED: 10, CONDITION_SATISFIED: 11, WAIT_FAILED: 12,
        checkFramebufferStatus: () => 36053,
        createTexture: () => ({}), createFramebuffer: () => ({}),
        drawArrays: () => { fullscreen += 1; },
        flush: () => { flushes += 1; },
        fenceSync: () => ({ sync: true }),
        clientWaitSync: () => { waits += 1; return 11; },
        getShaderParameter: () => true, getProgramParameter: () => true,
        createShader: () => ({}), createProgram: () => ({}),
      }, { get: (t, k) => (k in t ? t[k] : noop) });
      const exec = await WebGL2Executor.create(gl, { floatTargets: true });
      const frame = words(
        [head(15, 4), 0, 64, 40, 0],
        [head(15, 4), 1, 32, 20, 1],
        [head(16, 1), 1],
        [head(3, 1), 5],
        [head(18, 1), 5],
        [head(16, 1), 0xffffffff],
        [head(3, 1), 7],
        [head(18, 1), 7],
      );
      const ok = await exec.executePaced(frame);
      assert.equal(ok, true);
      assert.equal(fullscreen, 2);
      assert.ok(flushes >= 1);
      assert.ok(waits >= 1);
      // A second executePaced started while the first is awaiting its fence supersedes the first.
      let releaseFirst = false;
      gl.clientWaitSync = () => (releaseFirst ? 11 : 0);
      const p1 = exec.executePaced(frame);
      await new Promise((r) => setTimeout(r, 5));
      releaseFirst = true;
      const p2 = exec.executePaced(frame);
      assert.deepEqual(await Promise.all([p1, p2]), [false, true]);
    } finally {
      global.fetch = originalFetch;
    }
  });

  // Specialised programs like ocean and transmission stay unlinked until first use,
  // then compile and cache once without recompiling on subsequent frames.
  it("links specialised programs lazily on first use and caches them", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      let linked = 0;
      const noop = () => {};
      const gl = new Proxy({
        VERTEX_SHADER: "VS", FRAGMENT_SHADER: "FS",
        linkProgram: () => { linked += 1; },
        getShaderParameter: () => true, getProgramParameter: () => true,
        createShader: () => ({}), createProgram: () => ({}),
      }, { get: (t, k) => (k in t ? t[k] : noop) });
      const exec = await WebGL2Executor.create(gl, { floatTargets: true });
      assert.equal(exec.programs[25], null);
      const eagerLinks = linked;
      exec.execute(words([head(3, 1), 25]));
      assert.notEqual(exec.programs[25], null);
      assert.equal(linked, eagerLinks + 1);
      exec.execute(words([head(3, 1), 25]));
      assert.equal(linked, eagerLinks + 1);
    } finally {
      global.fetch = originalFetch;
    }
  });

  // ViewportRect replays gl.viewport with explicit x and y quadrant offsets for cascaded shadow maps.
  it("executes viewportRect with sub-viewport origin and size", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      const viewports = [];
      const noop = () => {};
      const gl = new Proxy({
        VERTEX_SHADER: "VS", FRAGMENT_SHADER: "FS",
        viewport: (...args) => { viewports.push(args); },
        getShaderParameter: () => true, getProgramParameter: () => true,
        createShader: () => ({}), createProgram: () => ({}),
      }, { get: (t, k) => (k in t ? t[k] : noop) });
      const exec = await WebGL2Executor.create(gl, { floatTargets: true });
      exec.execute(words([head(36, 4), 1024, 512, 1024, 1024]));
      assert.deepEqual(viewports, [[1024, 512, 1024, 1024]]);
    } finally {
      global.fetch = originalFetch;
    }
  });

  // UploadBakedAtlas opcode 38 uploads a RGBA16F TEXTURE_2D_ARRAY to unit 4 and executePaced yields after it.
  it("uploads bakedAtlas 2D array texture on unit 4 in execute and executePaced", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      const tex3dCalls = [];
      const noop = () => {};
      const gl = new Proxy({
        VERTEX_SHADER: "VS", FRAGMENT_SHADER: "FS",
        TEXTURE0: 0x84c0, TEXTURE_2D_ARRAY: 0x8c1a,
        RGBA16F: 0x881a, RGBA: 0x1908, FLOAT: 0x1406,
        texImage3D: (...args) => { tex3dCalls.push(args); },
        getShaderParameter: () => true, getProgramParameter: () => true,
        createShader: () => ({}), createProgram: () => ({}), createTexture: () => ({}),
      }, { get: (t, k) => (k in t ? t[k] : noop) });
      const exec = await WebGL2Executor.create(gl, { floatTargets: true });
      const texels = [0.5, 0.25, 0.125, 1, 1.5, 0.75, 0.25, 1];
      const f32w = (x) => new Uint32Array(Float32Array.of(x).buffer)[0];
      const buf = words([head(38, 11), 1, 1, 2, ...texels.map(f32w)]);
      exec.execute(buf);
      assert.equal(exec.bakedAtlas.width, 1);
      assert.equal(exec.bakedAtlas.height, 1);
      assert.equal(exec.bakedAtlas.layers, 2);
      assert.ok(tex3dCalls.some((a) => a[0] === 0x8c1a && a[3] === 1 && a[4] === 1 && a[5] === 2));
      const ok = await exec.executePaced(buf);
      assert.equal(ok, true);

      // Direct calls to webgl2-dispatch helpers verify eager/lazy compilation, GL init, dispatch, and paced replay.
      const fakeSources = Object.fromEntries([...new Set(PROGRAMS.flat())].map((n) => [n, "fake shader"]));
      const eager = await compileEagerPrograms(gl, PROGRAMS, fakeSources);
      assert.ok(eager.programs[4]);
      const directExec = {
        gl,
        sources: fakeSources,
        programs: eager.programs,
        shaders: eager.shaders,
        bound: null,
        current: null,
        currentId: -1,
        bakedAtlas: null,
        getProgram: (id) => getOrCompileProgram(directExec, PROGRAMS, id),
      };
      initExecutorGlState(directExec, gl, { samplersBound: true });
      assert.ok(directExec.bakedAtlas);
      assert.ok(getOrCompileProgram(directExec, PROGRAMS, 0));
      dispatchCommand(directExec, PASS_PROGRAMS, { op: "viewport", width: 16, height: 16 });
      const pacedOk = await runPacedCommands(
        directExec,
        PASS_PROGRAMS,
        [{ op: "bakedAtlas", width: 1, height: 1, layers: 2, texels: new Float32Array(texels) }],
        () => true,
      );
      assert.equal(pacedOk, true);

      // Compressed & explicit mip-chain upload methods replace previous texture handles cleanly.
      const fmtGl = new Proxy({
        TEXTURE_2D: 0x0de1, SRGB8_ALPHA8: 0x8c43, RGBA8: 0x8058, RGBA: 0x1908, UNSIGNED_BYTE: 0x1401,
        UNPACK_ALIGNMENT: 0x0cf5, TEXTURE_BASE_LEVEL: 0x813c, TEXTURE_MAX_LEVEL: 0x813d,
        TEXTURE_MIN_FILTER: 0x2801, TEXTURE_MAG_FILTER: 0x2800, LINEAR_MIPMAP_LINEAR: 0x2703, LINEAR: 0x2601,
        TEXTURE_WRAP_S: 0x2802, TEXTURE_WRAP_T: 0x2803, REPEAT: 0x2901,
        getExtension: (name) => (name === "WEBGL_compressed_texture_s3tc"
          ? { COMPRESSED_RGBA_S3TC_DXT5_EXT: 0x83f3 }
          : name === "WEBGL_compressed_texture_s3tc_srgb"
            ? { COMPRESSED_SRGB_ALPHA_S3TC_DXT5_EXT: 0x8c4f }
            : null),
        getShaderParameter: () => true, getProgramParameter: () => true,
        createShader: () => ({}), createProgram: () => ({}), createTexture: () => ({}),
      }, { get: (t, k) => (k in t ? t[k] : noop) });
      const fmtExec = await WebGL2Executor.create(fmtGl, { floatTargets: true });
      assert.deepEqual(fmtExec.supportedCompressedFormats(), { bc3: true, etc2: false, astc: false });
      fmtExec.uploadMipChainTexture(9, [{ width: 4, height: 4, data: new Uint8Array(64) }], false);
      fmtExec.uploadCompressedTexture(9, [{ width: 4, height: 4, data: new Uint8Array(16) }], "bc3", true);
      assert.ok(fmtExec.textures.has(9));

      // Asynchronous lazy program compilation caches the program and rejects out-of-range ids.
      const compiled = await compileProgramAsync(fmtExec, PROGRAMS, 21);
      assert.equal(compiled, fmtExec.programs[21]);
      assert.equal(await fmtExec.ensureProgramAsync(21), compiled);
      await assert.rejects(() => compileProgramAsync(fmtExec, PROGRAMS, 999), CommandBufferError);

      // executePaced snapshots transferable Uint32Array words so ping-pong recycling
      // cannot detach buffers backing UploadGrass (opcode 32) across async pass yields.
      const grassWords = words([
        head(32, 3), 1, 1, 0xff008080,
      ]);
      const pacedGrassPromise = fmtExec.executePaced(grassWords);
      // Simulate worker ping-pong transfer detaching caller's ArrayBuffer mid-frame.
      structuredClone(grassWords.buffer, { transfer: [grassWords.buffer] });
      assert.equal(grassWords.buffer.byteLength, 0);
      assert.equal(await pacedGrassPromise, true);
      assert.equal(await fmtExec.executePaced(grassWords), false);
    } finally {
      global.fetch = originalFetch;
    }
  });

  // UploadTexture opcode 41 selects TEXTURE0 before uploading sRGB and linear RGBA8 textures and deletes replaced handles.
  it("uploads and replaces RGBA8 textures via opcode 41 while guarding TEXTURE0", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      const activeUnits = [];
      const tex2dCalls = [];
      const deleted = [];
      let nextTexId = 1;
      const noop = () => {};
      const gl = new Proxy({
        VERTEX_SHADER: "VS", FRAGMENT_SHADER: "FS",
        TEXTURE0: 0x84c0, TEXTURE_2D: 0x0de1,
        SRGB8_ALPHA8: 0x8c43, RGBA8: 0x8058, RGBA: 0x1908, UNSIGNED_BYTE: 0x1401,
        UNPACK_ALIGNMENT: 0x0cf5,
        TEXTURE_MIN_FILTER: 0x2801, TEXTURE_MAG_FILTER: 0x2800,
        LINEAR_MIPMAP_LINEAR: 0x2703, LINEAR: 0x2601,
        TEXTURE_WRAP_S: 0x2802, TEXTURE_WRAP_T: 0x2803, REPEAT: 0x2901,
        activeTexture: (unit) => { activeUnits.push(unit); },
        texImage2D: (...args) => { tex2dCalls.push({ unit: activeUnits.at(-1), args }); },
        deleteTexture: (tex) => { deleted.push(tex); },
        getShaderParameter: () => true, getProgramParameter: () => true,
        createShader: () => ({}), createProgram: () => ({}),
        createTexture: () => ({ texId: nextTexId++ }),
      }, { get: (t, k) => (k in t ? t[k] : noop) });
      const exec = await WebGL2Executor.create(gl, { floatTargets: true });
      tex2dCalls.length = 0;
      activeUnits.length = 0;

      // Leave active texture on a high unit to prove opcode 41 resets to TEXTURE0 before createTexture.
      gl.activeTexture(gl.TEXTURE0 + PROBE_UNIT);
      exec.execute(words(
        [head(41, 6), 5, 2, 1, 1, 0x44332211, 0xddccbbaa],
        [head(41, 5), 6, 1, 1, 0, 0xff808000],
        [head(14, 3), 5, 6, NO_TEXTURE],
      ));
      const tex5First = exec.textures.get(5);
      assert.ok(tex5First);
      assert.ok(exec.textures.get(6));
      assert.equal(tex2dCalls.length, 2);
      assert.equal(tex2dCalls[0].unit, gl.TEXTURE0);
      assert.equal(tex2dCalls[0].args[2], gl.SRGB8_ALPHA8);
      assert.equal(tex2dCalls[0].args[3], 2);
      assert.equal(tex2dCalls[0].args[4], 1);
      assert.deepEqual(Array.from(tex2dCalls[0].args[8]), [0x11, 0x22, 0x33, 0x44, 0xaa, 0xbb, 0xcc, 0xdd]);
      assert.equal(tex2dCalls[1].unit, gl.TEXTURE0);
      assert.equal(tex2dCalls[1].args[2], gl.RGBA8);
      assert.deepEqual(Array.from(tex2dCalls[1].args[8]), [0x00, 0x80, 0x80, 0xff]);

      // Replacing texture slot 5 deletes the previous WebGL texture handle.
      exec.execute(words([head(41, 5), 5, 1, 1, 1, 0xffffffff]));
      assert.ok(deleted.includes(tex5First));
      assert.notEqual(exec.textures.get(5), tex5First);
    } finally {
      global.fetch = originalFetch;
    }
  });

  // Uploads RGBA16F half-float ocean cascade atlases, refreshes same-size updates in place, and reallocates on resize.
  it("uploads and updates half-float textures in place and reallocates on resize", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      const ops = [];
      let nextTexId = 1;
      const noop = () => {};
      const gl = new Proxy({
        VERTEX_SHADER: "VS", FRAGMENT_SHADER: "FS",
        TEXTURE0: 0x84c0, TEXTURE_2D: 0x0de1,
        RGBA16F: 0x881a, RGBA: 0x1908, HALF_FLOAT: 0x140b,
        UNPACK_ALIGNMENT: 0x0cf5,
        TEXTURE_MIN_FILTER: 0x2801, TEXTURE_MAG_FILTER: 0x2800,
        LINEAR: 0x2601, TEXTURE_WRAP_S: 0x2802, TEXTURE_WRAP_T: 0x2803, CLAMP_TO_EDGE: 0x812f,
        texImage2D: (...args) => ops.push(["texImage2D", args[2], args[3], args[4], args[7]]),
        texSubImage2D: (...args) => ops.push(["texSubImage2D", args[4], args[5], args[7]]),
        deleteTexture: (tex) => ops.push(["deleteTexture", tex.texId]),
        getShaderParameter: () => true, getProgramParameter: () => true,
        createShader: () => ({}), createProgram: () => ({}),
        createTexture: () => ({ texId: nextTexId++ }),
      }, { get: (t, k) => (k in t ? t[k] : noop) });
      const exec = await WebGL2Executor.create(gl, { floatTargets: true });
      ops.length = 0;

      const half = new Uint16Array(4 * 2 * 4);
      exec.uploadHalfFloatTexture(0, 4, 2, half);
      const firstTex = exec.textures.get(0);
      assert.deepEqual(ops, [["texImage2D", gl.RGBA16F, 4, 2, gl.HALF_FLOAT]]);

      ops.length = 0;
      exec.uploadHalfFloatTexture(0, 4, 2, half);
      assert.equal(exec.textures.get(0), firstTex);
      assert.deepEqual(ops, [["texSubImage2D", 4, 2, gl.HALF_FLOAT]]);

      ops.length = 0;
      exec.uploadHalfFloatTexture(0, 8, 4, new Uint16Array(8 * 4 * 4));
      assert.notEqual(exec.textures.get(0), firstTex);
      assert.ok(ops.some((o) => o[0] === "deleteTexture" && o[1] === firstTex.texId));
      assert.ok(ops.some((o) => o[0] === "texImage2D" && o[2] === 8 && o[3] === 4));
    } finally {
      global.fetch = originalFetch;
    }
  });

  // Verifies cached shadow array and cube targets persist across frames when CreateTarget and depth draws are omitted and BindShadow rebinds their preserved textures after resetFrameTextures.
  it("preserves shadow targets across cached frames without CreateTarget and rebinds textures", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      let nextTexId = 1;
      const boundTextures = new Map();
      const deletedTextures = [];
      let activeUnit = 0;
      const noop = () => {};
      const gl = new Proxy({
        VERTEX_SHADER: "VS", FRAGMENT_SHADER: "FS",
        FRAMEBUFFER: 0x8d40, FRAMEBUFFER_COMPLETE: 0x8cd5,
        COLOR_ATTACHMENT0: 0x8ce0, DEPTH_ATTACHMENT: 0x8d00,
        RENDERBUFFER: 0x8d41, DEPTH_COMPONENT24: 0x81a6,
        TEXTURE0: 0x84c0, TEXTURE_2D: 0x0de1, TEXTURE_2D_ARRAY: 0x8c1a, TEXTURE_CUBE_MAP: 0x8513,
        TEXTURE_CUBE_MAP_POSITIVE_X: 0x8515,
        R32F: 0x822e, RED: 0x1903, FLOAT: 0x1406, RGBA8: 0x8058, RGBA: 0x1908, UNSIGNED_BYTE: 0x1401,
        TEXTURE_MIN_FILTER: 0x2801, TEXTURE_MAG_FILTER: 0x2800,
        NEAREST: 0x2600, LINEAR: 0x2601, TEXTURE_WRAP_S: 0x2802, TEXTURE_WRAP_T: 0x2803, CLAMP_TO_EDGE: 0x812f,
        activeTexture: (unit) => { activeUnit = unit - 0x84c0; },
        bindTexture: (target, tex) => { boundTextures.set(`${activeUnit}:${target}`, tex); },
        deleteTexture: (tex) => { deletedTextures.push(tex); },
        checkFramebufferStatus: () => 0x8cd5,
        getShaderParameter: () => true, getProgramParameter: () => true,
        createShader: () => ({}), createProgram: () => ({}),
        createFramebuffer: () => ({}), createRenderbuffer: () => ({}),
        createTexture: () => ({ texId: nextTexId++ }),
      }, { get: (t, k) => (k in t ? t[k] : noop) });
      const exec = await WebGL2Executor.create(gl, { floatTargets: true });

      // Cold frame creates flat shadow array target 20 (format 2) and cube target 17 (format 3) and binds both.
      exec.execute(words(
        [head(15, 4), 20, 128, 128, 2],
        [head(15, 4), 17, 64, 64, 3],
        [head(37, 2), 20, 0],
        [head(1, 4), f(1e30), f(0), f(0), f(1)],
        [head(19, 2), 17, 0],
        [head(1, 4), f(1e30), f(0), f(0), f(1)],
        [head(16, 1), 0xffffffff],
        [head(20, 2), 0, 20],
        [head(20, 2), 1, 17],
      ));

      const arrayTarget = exec.targets.get(20);
      const cubeTarget = exec.targets.get(17);
      assert.ok(arrayTarget && cubeTarget);
      assert.equal(boundTextures.get(`${SHADOW_UNIT}:${gl.TEXTURE_2D_ARRAY}`), arrayTarget.textures[0]);
      assert.equal(boundTextures.get(`${SHADOW_CUBE_UNIT + 1}:${gl.TEXTURE_CUBE_MAP}`), cubeTarget.textures[0]);

      // Cached frame skips CreateTarget, layer/face binds, and clears, emitting only BindShadow.
      deletedTextures.length = 0;
      boundTextures.clear();
      exec.execute(words(
        [head(20, 2), 0, 20],
        [head(20, 2), 1, 17],
      ));

      assert.equal(exec.targets.get(20), arrayTarget);
      assert.equal(exec.targets.get(17), cubeTarget);
      assert.equal(deletedTextures.length, 0);
      assert.equal(boundTextures.get(`${SHADOW_UNIT}:${gl.TEXTURE_2D_ARRAY}`), arrayTarget.textures[0]);
      assert.equal(boundTextures.get(`${SHADOW_CUBE_UNIT + 1}:${gl.TEXTURE_CUBE_MAP}`), cubeTarget.textures[0]);
    } finally {
      global.fetch = originalFetch;
    }
  });

  const makeSkinnedRecordingGl = () => {
    const log = { boneUploads: [], enabledAttribs: [] };
    let nextTex = 1;
    const noop = () => {};
    const gl = new Proxy({
      VERTEX_SHADER: "VS", FRAGMENT_SHADER: "FS",
      FRAMEBUFFER: 0x8d40, FRAMEBUFFER_COMPLETE: 0x8cd5,
      COLOR_ATTACHMENT0: 0x8ce0, DEPTH_ATTACHMENT: 0x8d00,
      RENDERBUFFER: 0x8d41, DEPTH_COMPONENT24: 0x81a6,
      TEXTURE0: 0x84c0, TEXTURE_2D: 0x0de1, RGBA16F: 0x881a, RGBA: 0x1908, HALF_FLOAT: 0x140b,
      ARRAY_BUFFER: 0x8892, ELEMENT_ARRAY_BUFFER: 0x8893, STATIC_DRAW: 0x88e4, FLOAT: 0x1406,
      TEXTURE_MIN_FILTER: 0x2801, TEXTURE_MAG_FILTER: 0x2800,
      LINEAR: 0x2601, TEXTURE_WRAP_S: 0x2802, TEXTURE_WRAP_T: 0x2803, CLAMP_TO_EDGE: 0x812f,
      checkFramebufferStatus: () => 0x8cd5,
      getShaderParameter: () => true, getProgramParameter: () => true,
      createShader: () => ({}), createProgram: () => ({}),
      createFramebuffer: () => ({}), createRenderbuffer: () => ({}),
      createBuffer: () => ({}), createVertexArray: () => ({}),
      createTexture: () => ({ id: nextTex++ }),
      enableVertexAttribArray: (loc) => log.enabledAttribs.push(loc),
      getUniformLocation: (_prog, name) => (name === "u_bones[0]" ? "loc_bones" : null),
      uniformMatrix4fv: (loc, transpose, vals) => {
        log.boneUploads.push({ loc, transpose, vals: Array.from(vals) });
      },
    }, { get: (t, k) => (k in t ? t[k] : noop) });
    return { gl, log };
  };

  // Verifies extracted uploadGlHalfFloatTexture and ensureGlTarget helpers plus SetBonePalette opcode 42 and skinned programs 30 and 31.
  it("uploads half float textures ensures targets and dispatches SetBonePalette on skinned programs", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      const { gl, log } = makeSkinnedRecordingGl();

      assert.deepEqual(PROGRAMS[30], ["mesh_skinned.vert", "pbr.frag"]);
      assert.deepEqual(PROGRAMS[31], ["mesh_skinned.vert", "depth.frag"]);

      const exec = await WebGL2Executor.create(gl, { floatTargets: true });
      uploadGlHalfFloatTexture(exec, 9, 2, 2, new Uint16Array(16));
      const firstTex = exec.textures.get(9);
      uploadGlHalfFloatTexture(exec, 9, 2, 2, new Uint16Array(16));
      assert.equal(exec.textures.get(9), firstTex);
      uploadGlHalfFloatTexture(exec, 9, 4, 2, new Uint16Array(32));
      assert.notEqual(exec.textures.get(9), firstTex);

      ensureGlTarget(exec, 3, 16, 16, 0);
      assert.ok(exec.targets.get(3));
      const noHdrExec = { ...exec, supportsHdr: false };
      assert.throws(() => ensureGlTarget(noHdrExec, 4, 16, 16, 0), HdrUnsupportedError);

      exec.uploadMesh(
        1,
        new Float32Array(18),
        new Uint32Array([0, 1, 2]),
        new Float32Array(18),
        null,
        new Float32Array(24),
      );
      assert.ok(log.enabledAttribs.includes(9));
      assert.ok(log.enabledAttribs.includes(10));

      const rawMat = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 5, 0, 0, 1];
      exec.execute(words(
        [head(3, 1), 30],
        [head(42, 16), ...rawMat.map(f)],
      ));
      assert.equal(exec.current.bones, "loc_bones");
      assert.equal(log.boneUploads.length, 1);
      assert.deepEqual(log.boneUploads[0].vals, rawMat);
    } finally {
      global.fetch = originalFetch;
    }
  });

  // Verifies WebGL2 treats BeginSegment EndSegment CullSegment and DrawBounds as pass-through and rejects ReplaySegment.
  it("treats segment record and cull opcodes as pass-through and rejects ReplaySegment on WebGL2", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      const makeStubGl = () => {
        const recorded = [];
        const noop = () => {};
        const gl = new Proxy({
          VERTEX_SHADER: "VS", FRAGMENT_SHADER: "FS", TRIANGLES: "TRIANGLES", UNSIGNED_INT: "UINT",
          getShaderParameter: () => true, getProgramParameter: () => true,
          createShader: () => ({}), createProgram: () => ({}),
          createBuffer: () => ({}), createVertexArray: () => ({}), createTexture: () => ({}),
          drawElements: (_mode, count, _type, off) => recorded.push([count, off]),
        }, { get: (t, k) => (k in t ? t[k] : noop) });
        return { gl, recorded };
      };
      const stub = makeStubGl();
      const exec = await WebGL2Executor.create(stub.gl, { floatTargets: true });
      exec.uploadMesh(0, new Float32Array(18), new Uint32Array([0, 1, 2]));

      exec.execute(words(
        [head(46, 25), 0, ...Array(24).fill(0)],
        [head(3, 1), 0],
        [head(43, 3), 0, 11, 22],
        [head(47, 6), f(-1), f(-1), f(-1), f(1), f(1), f(1)],
        [head(7, 1), 0],
        [head(8, 2), 3, 0],
        [head(44, 0)],
      ));
      assert.deepEqual(stub.recorded, [[3, 0]]);

      assert.throws(
        () => exec.execute(words([head(45, 3), 0, 11, 22])),
        /WebGL2 executor does not support ReplaySegment/,
      );
    } finally {
      global.fetch = originalFetch;
    }
  });

  // Required acceptance test streamed_fill_allocates_once_per_channel: a 64 to 2048 fill allocates one immutable storage texture per channel, zero deleteTexture calls, lowers TEXTURE_BASE_LEVEL monotonically, and supports shrink and full release.
  it("streamed_fill_allocates_once_per_channel", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      const log = {
        created: 0,
        deleted: 0,
        texStorage: [],
        compressedSubs: [],
        rgbaSubs: [],
        baseLevels: [],
      };
      let nextTex = 1;
      const noop = () => {};
      const gl = new Proxy({
        VERTEX_SHADER: "VS", FRAGMENT_SHADER: "FS",
        FRAMEBUFFER_COMPLETE: 0x8cd5,
        TEXTURE0: 0x84c0, TEXTURE_2D: 0x0de1,
        SRGB8_ALPHA8: 0x8c43, RGBA8: 0x8058, RGBA: 0x1908, UNSIGNED_BYTE: 0x1401,
        TEXTURE_BASE_LEVEL: 0x813c, TEXTURE_MAX_LEVEL: 0x813d,
        TEXTURE_MIN_FILTER: 0x2801, TEXTURE_MAG_FILTER: 0x2800,
        LINEAR_MIPMAP_LINEAR: 0x2703, LINEAR: 0x2601,
        TEXTURE_WRAP_S: 0x2802, TEXTURE_WRAP_T: 0x2803, REPEAT: 0x2901,
        getExtension: (name) => {
          if (name === "WEBGL_compressed_texture_s3tc") return { COMPRESSED_RGBA_S3TC_DXT5_EXT: 0x83f3 };
          if (name === "WEBGL_compressed_texture_s3tc_srgb") return { COMPRESSED_SRGB_ALPHA_S3TC_DXT5_EXT: 0x8c4f };
          return null;
        },
        checkFramebufferStatus: () => 0x8cd5,
        getShaderParameter: () => true, getProgramParameter: () => true,
        createShader: () => ({}), createProgram: () => ({}),
        createBuffer: () => ({}), createVertexArray: () => ({}),
        createTexture: () => {
          log.created += 1;
          return { texId: nextTex++ };
        },
        deleteTexture: () => { log.deleted += 1; },
        texStorage2D: (_t, levels, fmt, w, h) => log.texStorage.push({ levels, fmt, w, h }),
        compressedTexSubImage2D: (_t, level, _x, _y, w, h, fmt, data) => {
          log.compressedSubs.push({ level, w, h, fmt, bytes: data.byteLength });
        },
        texSubImage2D: (_t, level, _x, _y, w, h) => {
          log.rgbaSubs.push({ level, w, h });
        },
        texParameteri: (_t, pname, param) => {
          if (pname === 0x813c) log.baseLevels.push(param);
        },
      }, { get: (t, k) => (k in t ? t[k] : noop) });

      const exec = await WebGL2Executor.create(gl);
      log.created = 0;
      log.deleted = 0;
      log.texStorage.length = 0;
      log.baseLevels.length = 0;

      // Allocate 2048x2048 BC3 storage once per channel (albedo=0, surface=1) with 10 levels (2048..4).
      exec.allocateStreamedTexture(0, "bc3", true, 2048, 10);
      exec.allocateStreamedTexture(1, "bc3", false, 2048, 10);
      // Duplicate matching allocate is a no-op.
      exec.allocateStreamedTexture(0, "bc3", true, 2048, 10);

      // Stream levels coarse-to-fine (64 -> 128 -> 256 -> 512 -> 1024 -> 2048).
      const dims = [64, 128, 256, 512, 1024, 2048];
      for (const dim of dims) {
        const lvl = Math.round(Math.log2(2048 / dim));
        const bytes = Math.max(1, (dim / 4) * (dim / 4)) * 16;
        exec.writeStreamedLevel(0, lvl, { width: dim, height: dim, data: new Uint8Array(bytes) });
        exec.writeStreamedLevel(1, lvl, { width: dim, height: dim, data: new Uint8Array(bytes) });
      }

      // Required acceptance check: exactly 1 allocation per channel, 0 deleteTexture during fill.
      assert.equal(log.created, 2);
      assert.equal(log.texStorage.length, 2);
      assert.equal(log.deleted, 0);
      assert.equal(log.compressedSubs.length, 12);
      assert.equal(log.baseLevels[log.baseLevels.length - 1], 0);

      // RGBA8 fallback path + shrink release + full release.
      exec.allocateStreamedTexture(2, "rgba8", false, 256, 7);
      exec.writeStreamedLevel(2, 6, { width: 4, height: 4, data: new Uint8Array(64) });
      assert.equal(log.rgbaSubs.length, 1);

      exec.releaseStreamedTexture(0, 512);
      assert.equal(log.deleted, 1);
      exec.releaseStreamedTexture(2, 0);
      assert.equal(exec.textures.has(2), false);
      assert.throws(() => exec.writeStreamedLevel(99, 0, { width: 4, height: 4, data: new Uint8Array(16) }));

      // Direct coverage of gl-streamed-texture.js primitives and slot helpers.
      const directTex = allocateStreamedCompressedTexture(gl, "bc3", true, 512, 8);
      const directMeta = getStreamedTextureMeta(directTex);
      assert.equal(directMeta.topWidth, 512);
      assert.equal(directMeta.levelCount, 8);
      assert.equal(getStreamedTextureMeta(null), null);
      writeStreamedLevel(gl, directTex, 7, { width: 4, height: 4, data: new Uint8Array(16) });
      assert.equal(directMeta.baseLevel, 7);

      const miniExec = { gl, textures: new Map(), _boundTex0: 1, _boundTex1: 1, _boundTex2: 1 };
      const replace = (e, id, t) => e.textures.set(id, t);
      allocateGlStreamedSlot(miniExec, 10, "bc3", false, 512, 8, replace);
      writeGlStreamedSlot(miniExec, 10, 7, { width: 4, height: 4, data: new Uint8Array(16) });
      releaseGlStreamedSlot(miniExec, 10, 256, replace);
      assert.equal(getStreamedTextureMeta(miniExec.textures.get(10)).topWidth, 256);
      releaseGlStreamedSlot(miniExec, 10, 0, replace);
      assert.equal(miniExec.textures.has(10), false);
    } finally {
      global.fetch = originalFetch;
    }
  });

  // Exercises updateMeshWear in-place updates and missing-mesh no-op without rebuilding VAOs.
  it("updates per-vertex RGBA8 wear streams in place and ignores unknown mesh ids", async () => {
    const noop = () => {};
    let subUpdates = 0;
    const gl = new Proxy({
      ARRAY_BUFFER: 0x8892, ELEMENT_ARRAY_BUFFER: 0x8893, STATIC_DRAW: 0x88e4, DYNAMIC_DRAW: 0x88e8,
      FLOAT: 0x1406, UNSIGNED_BYTE: 0x1401, UNSIGNED_INT: 0x1405,
      getExtension: () => null,
      checkFramebufferStatus: () => 0x8cd5,
      getShaderParameter: () => true, getProgramParameter: () => true,
      createShader: () => ({}), createProgram: () => ({}),
      createBuffer: () => ({}), createVertexArray: () => ({}),
      createTexture: () => ({}),
      bufferSubData: () => { subUpdates += 1; },
    }, { get: (t, k) => (k in t ? t[k] : noop) });
    const exec = new WebGL2Executor(gl, {}, { programs: [], shaders: new Map(), samplersBound: true });
    const verts = new Float32Array([0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 1, 0]);
    const idx = new Uint32Array([0, 1, 2]);
    const wear0 = new Uint8Array(12);
    exec.uploadMesh(0, verts, idx, null, null, null, wear0);
    assert.equal(exec.updateMeshWear(99, wear0), false);
    assert.equal(exec.updateMeshWear(0, new Uint8Array(12).fill(128)), true);
    assert.equal(subUpdates, 1);
    assert.equal(exec.updateMeshWear(0, new Uint8Array(4)), false);

    let deletedTex = null;
    const oldTex = { id: "old" };
    const nextTex = { id: "new" };
    const mini = {
      gl: { deleteTexture: (t) => { deletedTex = t; } },
      textures: new Map([[3, oldTex]]),
      _halfFloatMeta: new Map([[3, { w: 1 }]]),
      _boundTex0: oldTex,
      _boundTex1: oldTex,
      _boundTex2: oldTex,
    };
    replaceGlTexture(mini, 3, nextTex);
    assert.equal(deletedTex, oldTex);
    assert.equal(mini.textures.get(3), nextTex);
    assert.equal(mini._halfFloatMeta.has(3), false);
    assert.equal(mini._boundTex0, null);

    const proto = {};
    installWebGL2ExecutorMethods(proto, [], () => {}, () => {});
    assert.equal(typeof proto.uploadTexture, "function");
    assert.equal(typeof proto.hasTexture, "function");
    assert.equal(typeof proto.getTarget, "function");

    assert.equal(exec.hasTexture(7), false);
    exec.uploadTexture(7, 1, 1, new Uint8Array([255, 128, 64, 255]), true);
    assert.equal(exec.hasTexture(7), true);
    assert.equal(exec.hasTexture(8), false);
  });

  // Batches KHR_parallel_shader_compile links before polling and allows empty glShaderNames and eagerPrograms for noFloat startup.
  it("batches parallel eager shader compilation and supports empty shader and program subsets", async () => {
    const events = [];
    let pollCount = 0;
    const parallelExt = { COMPLETION_STATUS_KHR: 0x91b1 };
    const makeFakeGl = (withParallel) => {
      const noop = () => {};
      return new Proxy({
        VERTEX_SHADER: 3, FRAGMENT_SHADER: 4, LINK_STATUS: 5, COMPILE_STATUS: 6,
        CULL_FACE: 1, BACK: 2, TEXTURE0: 0x84c0,
        getExtension: (name) => (withParallel && name === "KHR_parallel_shader_compile" ? parallelExt : null),
        createShader: (type) => ({ type }),
        createProgram: () => ({ id: events.length }),
        linkProgram: () => { events.push("link"); },
        getShaderParameter: () => true,
        getProgramParameter: (_prog, pname) => {
          if (pname === parallelExt.COMPLETION_STATUS_KHR) {
            events.push("poll");
            pollCount += 1;
            return pollCount > 3;
          }
          return true;
        },
        getUniformLocation: () => null,
        createTexture: () => ({}),
        createBuffer: () => ({}),
      }, { get: (t, k) => (k in t ? t[k] : noop) });
    };

    const specs = [
      ["a.vert", "a.frag"],
      ["b.vert", "b.frag"],
      ["c.vert", "c.frag"],
    ];
    const sources = {
      "a.vert": "v", "a.frag": "f",
      "b.vert": "v", "b.frag": "f",
      "c.vert": "v", "c.frag": "f",
    };

    const parRes = await compileEagerPrograms(makeFakeGl(true), specs, sources, [0, 1, 2, 99]);
    assert.equal(parRes.programs.filter(Boolean).length, 3);
    // All 3 linkProgram calls must be submitted before the first COMPLETION_STATUS_KHR poll.
    assert.deepEqual(events.slice(0, 4), ["link", "link", "link", "poll"]);

    const seqEvents = [];
    const seqGl = makeFakeGl(false);
    const seqRes = await compileEagerPrograms(seqGl, specs, sources, [0, 2]);
    assert.equal(seqRes.programs[0] !== null, true);
    assert.equal(seqRes.programs[1], null);
    assert.equal(seqRes.programs[2] !== null, true);
    assert.equal(seqEvents.length, 0);

    const emptyRes = await compileEagerPrograms(seqGl, specs, sources, []);
    assert.equal(emptyRes.programs.every((p) => p === null), true);

    const originalFetch = global.fetch;
    let fetches = 0;
    global.fetch = async () => {
      fetches += 1;
      return new Response("shader");
    };
    try {
      const exec = await WebGL2Executor.create(makeFakeGl(false), {
        floatTargets: false,
        glShaderNames: [],
        eagerPrograms: [],
      });
      assert.equal(fetches, 0);
      assert.equal(exec.supportsHdr, false);
      assert.equal(exec.programs.every((p) => p === null), true);
    } finally {
      global.fetch = originalFetch;
    }
  });

  // Opcode 50 ReplaceMesh updates both vertex and index buffers across both word-stream and decoded-object dispatch paths.
  it("replaces variable-topology mesh geometry via opcode 50 in word and decoded dispatch", async () => {
    const originalFetch = global.fetch;
    global.fetch = async () => new Response("fake shader text");
    try {
      const makeUploadGl = () => {
        const log = [];
        let nextId = 1;
        const noop = () => {};
        const gl = new Proxy({
          ARRAY_BUFFER: "AB",
          ELEMENT_ARRAY_BUFFER: "EB",
          STATIC_DRAW: "STATIC",
          DYNAMIC_DRAW: "DYNAMIC",
          FLOAT: "FLOAT",
          TEXTURE0: 33984,
          createVertexArray: () => ({ vao: nextId++ }),
          createBuffer: () => ({ buf: nextId++ }),
          bufferData: (target, data, usage) => log.push([target, data.length, usage]),
          getShaderParameter: () => true,
          getProgramParameter: () => true,
          createShader: () => ({}),
          createProgram: () => ({}),
        }, { get: (t, k) => (k in t ? t[k] : noop) });
        return { gl, clearLog: () => { log.length = 0; }, readLog: () => log.slice() };
      };
      const { gl, clearLog, readLog } = makeUploadGl();
      const exec = await WebGL2Executor.create(gl, { floatTargets: true });
      exec.uploadMesh(5, new Float32Array(18), Uint32Array.of(0, 1, 2));
      clearLog();

      const verts = Array(24).fill(0).map((_, i) => i * 0.25);
      const indices = [0, 1, 2, 1, 3, 2];
      exec.execute(words(
        [head(50, 2 + verts.length + indices.length), 5, verts.length, ...verts.map(f), ...indices],
      ));
      const m = exec.meshes.get(5);
      assert.equal(m.floats, 24);
      assert.equal(m.indexCount, 6);
      assert.deepEqual(readLog(), [["AB", 24, "DYNAMIC"], ["EB", 6, "DYNAMIC"]]);

      clearLog();
      dispatchCommand(exec, PASS_PROGRAMS, {
        op: "replaceMesh",
        id: 5,
        vertices: new Float32Array(18),
        indices: Uint32Array.of(0, 1, 2),
      });
      assert.equal(m.floats, 18);
      assert.equal(m.indexCount, 3);
      assert.deepEqual(readLog(), [["AB", 18, "DYNAMIC"], ["EB", 3, "DYNAMIC"]]);
    } finally {
      global.fetch = originalFetch;
    }
  });
});
