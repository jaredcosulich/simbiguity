// Headless Chromium (ANGLE + SwiftShader) WebGL2 runner for all P0 `composite.frag`
// shader-vs-Rust parity checks (AgX filmic tonemap, sRGB encode, CIE 191 mesopic +
// Purkinje shift, night acuity blur, bloom tent composite, cos^4 + optical vignette,
// 32^3 3D colour-grading LUT, and deterministic PCG ISO grain).

import fs from "node:fs";
import path from "node:path";
import { runInWebGL2Browser } from "./webgl2-harness.js";
import { buildCompositeParityVariants } from "./composite-mutations.js";
import {
  gridRgbError,
  loadRustParityRef,
  summarizeNamedGrids,
} from "./parity-common.js";

export { gridRgbError };

/** Measured P0 `composite.frag` parity tolerance (honest residuals are <= 2.5e-5). */
export const COMPOSITE_PARITY_TOLERANCE = 1e-3;

/** Maps each `composite.frag` mutation name to the stage(s) it targets. */
export const COMPOSITE_MUTATION_TARGETS = Object.freeze({
  filmicCurve: ["tonemap"],
  agxMatrices: ["tonemap"],
  srgbEncode: ["tonemap"],
  mesopicPerceive: ["visionPerceive"],
  blurRadius: ["visionBlur"],
  bloomTent: ["bloomComposite"],
  vignette: ["vignette"],
  gradingLut: ["grading"],
  grain: ["grain"],
});

/** Loads exact `f64` Rust P0 composite reference payloads via `xtask shader-parity-ref composite`. */
export function loadRustCompositeRef(repoRoot) {
  return loadRustParityRef(repoRoot, "composite");
}

/**
 * Serialized browser-side WebGL2 renderer for `fullscreen.vert` + `composite.frag`.
 * Renders every P0 post-processing stage into an `RGBA32F` FBO and reads exact floats.
 */
export function renderCompositeParityInPage({
  fullscreenVertSrc,
  variants,
  rustRef,
  mutationTargets = {},
}) {
  const canvas = document.createElement("canvas");
  canvas.width = 16;
  canvas.height = 16;
  const gl = canvas.getContext("webgl2", { antialias: false, preserveDrawingBuffer: true });
  if (!gl) throw new Error("WebGL2 context unavailable");
  if (!gl.getExtension("EXT_color_buffer_float")) {
    throw new Error("EXT_color_buffer_float unavailable");
  }
  const hasFloatLinear = Boolean(gl.getExtension("OES_texture_float_linear"));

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
    gl.texImage3D(
      gl.TEXTURE_3D,
      0,
      gl.RGBA8,
      size,
      size,
      size,
      0,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      bytes,
    );
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_WRAP_R, gl.CLAMP_TO_EDGE);
    return tex;
  }

  const blackTex = makeFloatTex(1, 1, [[0, 0, 0]], gl.LINEAR);
  const tonemapTex = makeFloatTex(
    rustRef.tonemap.width,
    rustRef.tonemap.height,
    rustRef.tonemap.inputs,
    gl.NEAREST,
  );
  const visionTex = makeFloatTex(
    rustRef.visionPerceive.width,
    rustRef.visionPerceive.height,
    rustRef.visionPerceive.inputs,
    gl.NEAREST,
  );
  const blurTex = makeFloatTex(
    rustRef.visionBlur.width,
    rustRef.visionBlur.height,
    rustRef.visionBlur.inputs,
    gl.LINEAR,
  );
  const bloomSceneTex = makeFloatTex(
    rustRef.bloomComposite.width,
    rustRef.bloomComposite.height,
    rustRef.bloomComposite.scene,
    gl.NEAREST,
  );
  const bloomU1Tex = makeFloatTex(
    rustRef.bloomComposite.u1Width,
    rustRef.bloomComposite.u1Height,
    rustRef.bloomComposite.u1,
    gl.LINEAR,
  );
  const gradeTex = makeFloatTex(
    rustRef.grading.width,
    rustRef.grading.height,
    rustRef.grading.inputs,
    gl.NEAREST,
  );
  const lutDaylight = makeLut3D(rustRef.grading.lutSize, rustRef.grading.luts.daylight);
  const lutOvercast = makeLut3D(rustRef.grading.lutSize, rustRef.grading.luts.overcast);
  const grainTex = makeFloatTex(1, 1, [rustRef.grain.input], gl.NEAREST);
  const rcasTex = makeFloatTex(rustRef.rcas.width, rustRef.rcas.height, rustRef.rcas.inputs, gl.NEAREST);

  const vigTexByName = {};
  for (const vc of rustRef.vignetteCases) {
    vigTexByName[vc.name] = makeFloatTex(1, 1, [vc.input], gl.NEAREST);
  }

  const fbo = gl.createFramebuffer();
  const vao = gl.createVertexArray();
  gl.bindVertexArray(vao);

  function drawPass(
    prog,
    w,
    h,
    {
      src0,
      src1 = blackTex,
      lut3d = lutDaylight,
      pass,
      vision = [0, 0, 0, 0],
      lens = [0, 0, 0, 0],
      grade = [0, 0, 0, 0],
    },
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
    gl.uniform4f(
      gl.getUniformLocation(prog, "u_vision"),
      vision[0],
      vision[1],
      vision[2],
      vision[3],
    );
    gl.uniform4f(
      gl.getUniformLocation(prog, "u_cameraLens"),
      lens[0],
      lens[1],
      lens[2],
      lens[3],
    );
    gl.uniform4f(
      gl.getUniformLocation(prog, "u_cameraGrade"),
      grade[0],
      grade[1],
      grade[2],
      grade[3],
    );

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

  function runSuite(prog, onlyTargets = null) {
    const want = (t) => !onlyTargets || onlyTargets.includes(t);
    const tonemap = want("tonemap")
      ? drawPass(prog, rustRef.tonemap.width, rustRef.tonemap.height, {
          src0: tonemapTex,
          pass: [0, 1],
        })
      : null;
    const visionPerceive = want("visionPerceive")
      ? drawPass(prog, rustRef.visionPerceive.width, rustRef.visionPerceive.height, {
          src0: visionTex,
          pass: [0, 0],
          vision: [rustRef.visionPerceive.invExposure, rustRef.visionPerceive.ppd, 0, 0],
        })
      : null;
    const visionBlur = want("visionBlur")
      ? drawPass(prog, rustRef.visionBlur.width, rustRef.visionBlur.height, {
          src0: blurTex,
          pass: [0, 0],
          vision: [rustRef.visionBlur.invExposure, rustRef.visionBlur.ppd, 0, 0],
        })
      : null;
    const bloomComposite = want("bloomComposite")
      ? drawPass(prog, rustRef.bloomComposite.width, rustRef.bloomComposite.height, {
          src0: bloomSceneTex,
          src1: bloomU1Tex,
          pass: [rustRef.bloomComposite.strength, 0],
        })
      : null;

    const vignette = {};
    if (want("vignette")) {
      for (const vc of rustRef.vignetteCases) {
        vignette[vc.name] = drawPass(prog, vc.width, vc.height, {
          src0: vigTexByName[vc.name],
          pass: [0, 1],
          lens: vc.cameraLens,
        });
      }
    }

    const grading = {};
    if (want("grading")) {
      for (const gc of rustRef.grading.cases) {
        grading[gc.name] = drawPass(prog, rustRef.grading.width, rustRef.grading.height, {
          src0: gradeTex,
          lut3d: gc.lut === "daylight" ? lutDaylight : lutOvercast,
          pass: [0, 1],
          grade: [gc.strength, 0, 0, 0],
        });
      }
    }

    const grain = {};
    if (want("grain")) {
      for (const gf of rustRef.grain.frames) {
        grain[String(gf.frame)] = drawPass(prog, rustRef.grain.width, rustRef.grain.height, {
          src0: grainTex,
          pass: [0, 1],
          grade: [0, rustRef.grain.grainAmp, gf.frame, 0],
        });
      }
    }

    const rcas = want("rcas")
      ? drawPass(prog, rustRef.rcas.width, rustRef.rcas.height, {
          src0: rcasTex,
          pass: [0, 0],
          grade: [0, 0, 0, rustRef.rcas.strength],
        })
      : null;

    return { tonemap, visionPerceive, visionBlur, bloomComposite, vignette, grading, grain, rcas };
  }

  const out = {};
  for (const [name, fsSrc] of Object.entries(variants)) {
    const prog = linkProgram(fullscreenVertSrc, fsSrc);
    const targets = name === "baseline" ? null : mutationTargets[name] || null;
    out[name] = runSuite(prog, targets);
    gl.deleteProgram(prog);
  }
  return out;
}

/** Summarizes all P0 composite parity metrics for one rendered shader variant. */
export function summarizeCompositeVariant(rendered, rustRef) {
  const zero = { maxAbs: 0, maxRel: 0, count: 0 };
  const vigSummary = summarizeNamedGrids(rustRef.vignetteCases, rendered.vignette);
  const gradeSummary = summarizeNamedGrids(rustRef.grading.cases, rendered.grading);
  const grainSummary = summarizeNamedGrids(
    rustRef.grain.frames,
    rendered.grain,
    (gf) => String(gf.frame),
  );

  return {
    tonemap: rendered.tonemap ? gridRgbError(rendered.tonemap, rustRef.tonemap.expected) : zero,
    visionPerceive: rendered.visionPerceive
      ? gridRgbError(rendered.visionPerceive, rustRef.visionPerceive.expected)
      : zero,
    visionBlur: rendered.visionBlur
      ? gridRgbError(rendered.visionBlur, rustRef.visionBlur.expected)
      : zero,
    bloomComposite: rendered.bloomComposite
      ? gridRgbError(rendered.bloomComposite, rustRef.bloomComposite.expected)
      : zero,
    vignette: { maxAbs: vigSummary.maxAbs, maxRel: vigSummary.maxRel, cases: vigSummary.entries },
    grading: { maxAbs: gradeSummary.maxAbs, maxRel: gradeSummary.maxRel, cases: gradeSummary.entries },
    grain: { maxAbs: grainSummary.maxAbs, maxRel: grainSummary.maxRel, frames: grainSummary.entries },
    rcas: rendered.rcas ? gridRgbError(rendered.rcas, rustRef.rcas.expected) : zero,
  };
}

/**
 * Launches headless Chromium (SwiftShader WebGL2) and evaluates unmodified `composite.frag`
 * plus all in-memory P0 broken-shader mutations against Rust ground truth.
 */
export async function runCompositeParityInBrowser({
  repoRoot,
  variants,
  rustRef,
  backend = "auto",
  chromePath,
  requireBrowser = false,
}) {
  const ref = rustRef ?? loadRustCompositeRef(repoRoot);
  const fullscreenVertSrc = fs.readFileSync(
    path.join(repoRoot, "site/js/shaders/fullscreen.vert"),
    "utf8",
  );
  const baseFrag = fs.readFileSync(path.join(repoRoot, "site/js/shaders/composite.frag"), "utf8");
  const shaderVariants = variants ?? buildCompositeParityVariants(baseFrag);

  const run = await runInWebGL2Browser(
    renderCompositeParityInPage,
    {
      fullscreenVertSrc,
      variants: shaderVariants,
      rustRef: ref,
      mutationTargets: COMPOSITE_MUTATION_TARGETS,
    },
    { repoRoot, backend, chromePath, requireBrowser, timeoutMs: 180_000 },
  );
  if (!run.available) return run;
  const results = {};
  for (const [name, data] of Object.entries(run.value)) {
    results[name] = summarizeCompositeVariant(data, ref);
  }
  return { available: true, backend: run.backend, rustRef: ref, results };
}
