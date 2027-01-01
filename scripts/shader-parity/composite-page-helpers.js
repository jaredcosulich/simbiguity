// Browser-serializable WebGL2 helpers for P0 `composite.frag` parity rendering.
// Passed via `runInWebGL2Browser(..., { helpers })` so every function is plain,
// self-contained, and free of outer module bindings when serialized into a page.

/** Builds shader compile/link, float 2D/3D LUT texture, and RGBA32F FBO draw helpers. */
export function createCompositeGlHelpers(gl, hasFloatLinear) {
  function compileShader(type, src) {
    const s = gl.createShader(type);
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
      throw new Error(`shader compile failed: ${gl.getShaderInfoLog(s)}`);
    }
    return s;
  }

  function linkProgram(vsSrc, fsSrc) {
    const prog = gl.createProgram();
    gl.attachShader(prog, compileShader(gl.VERTEX_SHADER, vsSrc));
    gl.attachShader(prog, compileShader(gl.FRAGMENT_SHADER, fsSrc));
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
      throw new Error(`program link failed: ${gl.getProgramInfoLog(prog)}`);
    }
    return prog;
  }

  function rgbListToF32(list) {
    const arr = new Float32Array(list.length * 4);
    for (let i = 0; i < list.length; i++) {
      arr[i * 4 + 0] = list[i][0];
      arr[i * 4 + 1] = list[i][1];
      arr[i * 4 + 2] = list[i][2];
      arr[i * 4 + 3] = 1.0;
    }
    return arr;
  }

  function makeFloatTex(w, h, rgbList, filter = gl.NEAREST) {
    const tex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, tex);
    const fmt = filter === gl.LINEAR && !hasFloatLinear ? gl.RGBA16F : gl.RGBA32F;
    gl.texImage2D(gl.TEXTURE_2D, 0, fmt, w, h, 0, gl.RGBA, gl.FLOAT, rgbListToF32(rgbList));
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, filter);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return tex;
  }

  function makeLut3D(size, packedU32) {
    const bytes = new Uint8Array(packedU32.length * 4);
    for (let i = 0; i < packedU32.length; i++) {
      const w = packedU32[i] >>> 0;
      bytes[i * 4 + 0] = w & 0xff;
      bytes[i * 4 + 1] = (w >>> 8) & 0xff;
      bytes[i * 4 + 2] = (w >>> 16) & 0xff;
      bytes[i * 4 + 3] = (w >>> 24) & 0xff;
    }
    const tex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_3D, tex);
    gl.texImage3D(gl.TEXTURE_3D, 0, gl.RGBA8, size, size, size, 0, gl.RGBA, gl.UNSIGNED_BYTE, bytes);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_R, gl.CLAMP_TO_EDGE);
    return tex;
  }

  const fbo = gl.createFramebuffer();
  const vao = gl.createVertexArray();
  gl.bindVertexArray(vao);

  function drawPass(
    prog,
    w,
    h,
    { src0, src1, lut3d, pass, vision = [0, 0, 0, 0], lens = [0, 0, 0, 0], grade = [0, 0, 0, 0] },
  ) {
    const outTex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, outTex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, w, h, 0, gl.RGBA, gl.FLOAT, null);
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, outTex, 0);
    if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) {
      throw new Error(`RGBA32F FBO incomplete (${w}x${h})`);
    }
    gl.useProgram(prog);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, src0);
    gl.uniform1i(gl.getUniformLocation(prog, "u_src0"), 0);
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, src1);
    gl.uniform1i(gl.getUniformLocation(prog, "u_src1"), 1);
    gl.activeTexture(gl.TEXTURE0 + 11);
    gl.bindTexture(gl.TEXTURE_3D, lut3d);
    const lutLoc = gl.getUniformLocation(prog, "u_gradingLut");
    if (lutLoc) gl.uniform1i(lutLoc, 11);
    gl.uniform4f(gl.getUniformLocation(prog, "u_pass"), pass[0], pass[1], 1.0 / w, 1.0 / h);
    gl.uniform4f(gl.getUniformLocation(prog, "u_vision"), vision[0], vision[1], vision[2], vision[3]);
    gl.uniform4f(gl.getUniformLocation(prog, "u_cameraLens"), lens[0], lens[1], lens[2], lens[3]);
    gl.uniform4f(gl.getUniformLocation(prog, "u_cameraGrade"), grade[0], grade[1], grade[2], grade[3]);
    gl.viewport(0, 0, w, h);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    const buf = new Float32Array(w * h * 4);
    gl.readPixels(0, 0, w, h, gl.RGBA, gl.FLOAT, buf);
    gl.deleteTexture(outTex);
    const pixels = new Array(w * h);
    for (let i = 0; i < w * h; i++) {
      pixels[i] = [buf[i * 4], buf[i * 4 + 1], buf[i * 4 + 2]];
    }
    return pixels;
  }

  return { compileShader, linkProgram, makeFloatTex, makeLut3D, drawPass };
}

/** Uploads all input 2D textures and 3D grading LUTs needed by the P0 composite parity suite. */
export function buildCompositeParityTextures(gl, helpers, rustRef) {
  const { makeFloatTex, makeLut3D } = helpers;
  const blackTex = makeFloatTex(1, 1, [[0, 0, 0]], gl.LINEAR);
  const vigTexByName = {};
  for (const vc of rustRef.vignetteCases) {
    vigTexByName[vc.name] = makeFloatTex(1, 1, [vc.input], gl.NEAREST);
  }
  return {
    blackTex,
    tonemapTex: makeFloatTex(rustRef.tonemap.width, rustRef.tonemap.height, rustRef.tonemap.inputs, gl.NEAREST),
    visionTex: makeFloatTex(rustRef.visionPerceive.width, rustRef.visionPerceive.height, rustRef.visionPerceive.inputs, gl.NEAREST),
    blurTex: makeFloatTex(rustRef.visionBlur.width, rustRef.visionBlur.height, rustRef.visionBlur.inputs, gl.LINEAR),
    blurMixedSceneTex: rustRef.visionBlurMixed
      ? makeFloatTex(rustRef.visionBlurMixed.width, rustRef.visionBlurMixed.height, rustRef.visionBlurMixed.scene, gl.LINEAR)
      : blackTex,
    blurMixedU1Tex: rustRef.visionBlurMixed
      ? makeFloatTex(rustRef.visionBlurMixed.u1Width, rustRef.visionBlurMixed.u1Height, rustRef.visionBlurMixed.u1, gl.LINEAR)
      : blackTex,
    bloomSceneTex: makeFloatTex(rustRef.bloomComposite.width, rustRef.bloomComposite.height, rustRef.bloomComposite.scene, gl.NEAREST),
    bloomU1Tex: makeFloatTex(rustRef.bloomComposite.u1Width, rustRef.bloomComposite.u1Height, rustRef.bloomComposite.u1, gl.LINEAR),
    gradeTex: makeFloatTex(rustRef.grading.width, rustRef.grading.height, rustRef.grading.inputs, gl.NEAREST),
    lutDaylight: makeLut3D(rustRef.grading.lutSize, rustRef.grading.luts.daylight),
    lutOvercast: makeLut3D(rustRef.grading.lutSize, rustRef.grading.luts.overcast),
    grainTex: makeFloatTex(1, 1, [rustRef.grain.input], gl.NEAREST),
    rcasTex: makeFloatTex(rustRef.rcas.width, rustRef.rcas.height, rustRef.rcas.inputs, gl.NEAREST),
    vigTexByName,
  };
}

/** Executes the requested P0 composite stages for one compiled program and returns float readbacks. */
export function runCompositeParitySuite(drawPass, prog, textures, rustRef, onlyTargets = null) {
  const want = (t) => !onlyTargets || onlyTargets.includes(t);
  const draw = (w, h, opts) =>
    drawPass(prog, w, h, { src1: textures.blackTex, lut3d: textures.lutDaylight, ...opts });

  const tonemap = want("tonemap")
    ? draw(rustRef.tonemap.width, rustRef.tonemap.height, { src0: textures.tonemapTex, pass: [0, 1] })
    : null;
  const visionPerceive = want("visionPerceive")
    ? draw(rustRef.visionPerceive.width, rustRef.visionPerceive.height, {
        src0: textures.visionTex,
        pass: [0, 0],
        vision: [rustRef.visionPerceive.invExposure, rustRef.visionPerceive.ppd, 0, 0],
      })
    : null;
  const visionBlur = want("visionBlur")
    ? draw(rustRef.visionBlur.width, rustRef.visionBlur.height, {
        src0: textures.blurTex,
        pass: [0, 0],
        vision: [rustRef.visionBlur.invExposure, rustRef.visionBlur.ppd, 0, 0],
      })
    : null;
  const visionBlurMixed =
    want("visionBlurMixed") && rustRef.visionBlurMixed
      ? draw(rustRef.visionBlurMixed.width, rustRef.visionBlurMixed.height, {
          src0: textures.blurMixedSceneTex,
          src1: textures.blurMixedU1Tex,
          pass: [rustRef.visionBlurMixed.strength, 0],
          vision: [rustRef.visionBlurMixed.invExposure, rustRef.visionBlurMixed.ppd, 0, 0],
        })
      : null;
  const bloomComposite = want("bloomComposite")
    ? draw(rustRef.bloomComposite.width, rustRef.bloomComposite.height, {
        src0: textures.bloomSceneTex,
        src1: textures.bloomU1Tex,
        pass: [rustRef.bloomComposite.strength, 0],
      })
    : null;

  const vignette = {};
  if (want("vignette")) {
    for (const vc of rustRef.vignetteCases) {
      vignette[vc.name] = draw(vc.width, vc.height, {
        src0: textures.vigTexByName[vc.name],
        pass: [0, 1],
        lens: vc.cameraLens,
      });
    }
  }
  const grading = {};
  if (want("grading")) {
    for (const gc of rustRef.grading.cases) {
      grading[gc.name] = draw(rustRef.grading.width, rustRef.grading.height, {
        src0: textures.gradeTex,
        lut3d: gc.lut === "daylight" ? textures.lutDaylight : textures.lutOvercast,
        pass: [0, 1],
        grade: [gc.strength, 0, 0, 0],
      });
    }
  }
  const grain = {};
  if (want("grain")) {
    for (const gf of rustRef.grain.frames) {
      grain[String(gf.frame)] = draw(rustRef.grain.width, rustRef.grain.height, {
        src0: textures.grainTex,
        pass: [0, 1],
        grade: [0, rustRef.grain.grainAmp, gf.frame, 0],
      });
    }
  }
  const rcas = want("rcas")
    ? draw(rustRef.rcas.width, rustRef.rcas.height, {
        src0: textures.rcasTex,
        pass: [0, 0],
        grade: [0, 0, 0, rustRef.rcas.strength],
      })
    : null;

  return { tonemap, visionPerceive, visionBlur, visionBlurMixed, bloomComposite, vignette, grading, grain, rcas };
}
