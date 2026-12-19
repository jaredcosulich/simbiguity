// Headless Chromium (ANGLE + SwiftShader) WebGL2 runner for all 11 P2 mirrored GLSL shaders:
// Fragment shaders (`transmission.frag`, `bloom_down.frag`, `bloom_up.frag`, `motes.frag`,
// `dof.frag`, `motion_blur.frag`, `depth.frag`) via RGBA32F FBO readbacks, and vertex
// shaders (`terrain.vert`, `ocean.vert`, `impostor.vert`, `grass.vert`) via WebGL2
// Transform Feedback.

import fs from "node:fs";
import path from "node:path";
import { runInWebGL2Browser } from "./webgl2-harness.js";
import { WEBGL2_PAGE_HELPERS, createGlParityContext } from "./webgl2-page-utils.js";
import {
  P2_FRAG_PASS_HELPERS,
  makeBgGradTex,
  runBloomDownPass,
  runBloomUpPass,
  runDepthPass,
  runDofPass,
  runMotesPass,
  runMotionBlurPass,
  runTransmissionPass,
} from "./p2-page-passes.js";
import {
  P2_VERT_PASS_HELPERS,
  runGrassPass,
  runImpostorPass,
  runOceanPass,
  runTerrainPass,
} from "./p2-vert-passes.js";
import { buildP2Mutations } from "./p2-mutations.js";
import {
  gridRgbError,
  loadRustParityRef,
  mergeError,
  rgbError,
  vecError,
} from "./parity-common.js";

/** P2 shader parity tolerance for RGBA32F / TransformFeedback readbacks vs Rust f64. */
export const P2_PARITY_TOLERANCE = 1e-3;

/** The 11 P2 GLSL shader files verified by this runner. */
export const P2_SHADER_FILES = Object.freeze([
  "transmission.frag",
  "bloom_down.frag",
  "bloom_up.frag",
  "motes.frag",
  "dof.frag",
  "motion_blur.frag",
  "depth.frag",
  "terrain.vert",
  "ocean.vert",
  "impostor.vert",
  "grass.vert",
]);

/** Ordered helper prelude passed to `runInWebGL2Browser` for P2 execution. */
export const P2_PAGE_HELPERS = Object.freeze([
  ...WEBGL2_PAGE_HELPERS,
  ...P2_FRAG_PASS_HELPERS,
  ...P2_VERT_PASS_HELPERS,
]);

/** Loads exact `f64` Rust P2 reference payloads via `xtask shader-parity-ref p2`. */
export function loadRustP2Ref(repoRoot) {
  return loadRustParityRef(repoRoot, "p2");
}

/**
 * Serialized browser-side WebGL2 runner executing all 11 unmodified P2 shaders
 * (7 fragment + 4 vertex via Transform Feedback) plus in-memory fault mutations.
 */
export function renderP2ParityInPage({
  fullscreenVertSrc,
  meshVertSrc,
  instancedVertSrc,
  shaders,
  mutations,
  rustRef,
}) {
  const ctx = createGlParityContext();
  const { gl } = ctx;
  const gradTex = makeBgGradTex(ctx);
  const bRef = rustRef.bloom;
  const bloomTexs = {
    s0: ctx.makeRgbaTex(bRef.width, bRef.height, bRef.src0, gl.LINEAR),
    s1: ctx.makeRgbaTex(bRef.width, bRef.height, bRef.src1, gl.LINEAR),
    low: ctx.makeRgbaTex(4, 4, bRef.expectedDownSingle, gl.LINEAR),
  };
  const terrainAtlasTex = ctx.makeRgba8Tex(
    rustRef.terrain.atlasWidth,
    rustRef.terrain.atlasHeight,
    ctx.wordsToBytes(rustRef.terrain.atlasWords),
    gl.NEAREST,
  );
  const oceanAtlasTex = ctx.makeRgba8Tex(
    rustRef.ocean.atlasWidth,
    rustRef.ocean.atlasHeight,
    rustRef.ocean.atlasBytes,
    gl.NEAREST,
  );
  const grassBendTex = ctx.makeRgba8Tex(
    rustRef.grass.cols,
    rustRef.grass.rows,
    ctx.wordsToBytes(rustRef.grass.bendWords),
    gl.LINEAR,
  );

  const runners = {
    "transmission.frag": (s) => runTransmissionPass(ctx, meshVertSrc, s, rustRef, gradTex),
    "bloom_down.frag": (s) => runBloomDownPass(ctx, fullscreenVertSrc, s, rustRef, bloomTexs),
    "bloom_up.frag": (s) => runBloomUpPass(ctx, fullscreenVertSrc, s, rustRef, bloomTexs),
    "motes.frag": (s) => runMotesPass(ctx, instancedVertSrc, s, rustRef),
    "dof.frag": (s) => runDofPass(ctx, fullscreenVertSrc, s, rustRef),
    "motion_blur.frag": (s) => runMotionBlurPass(ctx, fullscreenVertSrc, s, rustRef),
    "depth.frag": (s) => runDepthPass(ctx, meshVertSrc, s, rustRef),
    "terrain.vert": (s) => runTerrainPass(ctx, s, rustRef, terrainAtlasTex),
    "ocean.vert": (s) => runOceanPass(ctx, s, rustRef, oceanAtlasTex),
    "impostor.vert": (s) => runImpostorPass(ctx, s, rustRef),
    "grass.vert": (s) => runGrassPass(ctx, s, rustRef, grassBendTex),
  };

  const baseline = {
    transmission: runners["transmission.frag"](shaders["transmission.frag"]),
    bloomDown: runners["bloom_down.frag"](shaders["bloom_down.frag"]),
    bloomUp: runners["bloom_up.frag"](shaders["bloom_up.frag"]),
    motes: runners["motes.frag"](shaders["motes.frag"]),
    dof: runners["dof.frag"](shaders["dof.frag"]),
    motionBlur: runners["motion_blur.frag"](shaders["motion_blur.frag"]),
    depth: runners["depth.frag"](shaders["depth.frag"]),
    terrain: runners["terrain.vert"](shaders["terrain.vert"]),
    ocean: runners["ocean.vert"](shaders["ocean.vert"]),
    impostor: runners["impostor.vert"](shaders["impostor.vert"]),
    grass: runners["grass.vert"](shaders["grass.vert"]),
  };
  const mutated = {};
  for (const [name, spec] of Object.entries(mutations || {})) {
    mutated[name] = runners[spec.shader](spec.src);
  }
  return { baseline, mutated };
}

/** Summarizes max abs/rel errors for one P2 shader target against Rust ground truth. */
export function summarizeP2Target(target, data, rustRef) {
  const zero = { maxAbs: 0, maxRel: 0 };
  if (target === "transmission") {
    let e = zero;
    for (const c of rustRef.transmission.cases) {
      e = mergeError(e, rgbError(data[c.name], c.expected));
    }
    return e;
  }
  if (target === "bloomDown") {
    return mergeError(
      gridRgbError(data.single, rustRef.bloom.expectedDownSingle),
      gridRgbError(data.dual, rustRef.bloom.expectedDownDual),
    );
  }
  if (target === "bloomUp") return gridRgbError(data, rustRef.bloom.expectedUp);
  if (target === "motes") {
    let e = zero;
    for (const c of rustRef.motes.cases) {
      e = mergeError(e, rgbError(data[c.name], c.expected));
    }
    return e;
  }
  if (target === "dof") {
    let e = vecError(data.mode0Cocs, rustRef.dof.expectedMode0Cocs);
    e = mergeError(e, rgbError(data.compFocus, rustRef.dof.expectedCompFocus));
    return mergeError(e, rgbError(data.compFar, rustRef.dof.expectedCompFar));
  }
  if (target === "motionBlur") {
    let e = vecError(data.vel, rustRef.motionBlur.expectedVel);
    e = mergeError(e, vecError([data.linearZ], [rustRef.motionBlur.expectedZ]));
    return mergeError(e, rgbError(data.gatherCenter, rustRef.motionBlur.expectedGather));
  }
  if (target === "depth") {
    let e = zero;
    for (const c of rustRef.depth.cases) {
      e = mergeError(e, vecError([data[c.name]], [c.expected]));
    }
    return e;
  }
  if (target === "terrain") {
    let e = zero;
    for (const c of rustRef.terrain.cases) {
      e = mergeError(e, vecError(data[c.name].world, c.expectedWorld));
      e = mergeError(e, vecError(data[c.name].normal, c.expectedNormal));
    }
    return e;
  }
  if (target === "ocean") {
    let e = zero;
    for (const c of rustRef.ocean.cases) {
      e = mergeError(e, vecError(data[c.name].world, c.expectedWorld));
      e = mergeError(e, vecError(data[c.name].normal, c.expectedNormal));
      e = mergeError(e, rgbError(data[c.name].tint, c.expectedTint));
    }
    return e;
  }
  if (target === "impostor") {
    let e = zero;
    for (const c of rustRef.impostor.cases) {
      e = mergeError(e, vecError(data[c.name].world, c.expectedWorld));
      e = mergeError(e, vecError(data[c.name].normal, c.expectedNormal));
      e = mergeError(e, vecError(data[c.name].uv, c.expectedUv));
    }
    return e;
  }
  if (target === "grass") {
    let e = zero;
    for (const c of rustRef.grass.cases) {
      e = mergeError(e, vecError(data[c.name].world, c.expectedWorld));
      e = mergeError(e, vecError(data[c.name].normal, c.expectedNormal));
      e = mergeError(e, rgbError(data[c.name].tint, c.expectedTint));
    }
    return e;
  }
  throw new RangeError(`Unknown P2 parity target: ${target}`);
}

/**
 * Launches headless Chromium (SwiftShader WebGL2) and evaluates all 11 unmodified P2
 * shaders plus all P2 fault-injection mutations against exact Rust references.
 */
export async function runP2ParityInBrowser({
  repoRoot,
  rustRef,
  backend = "auto",
  chromePath,
  requireBrowser = false,
}) {
  const ref = rustRef ?? loadRustP2Ref(repoRoot);
  const shaderDir = path.join(repoRoot, "site/js/shaders");
  const fullscreenVertSrc = fs.readFileSync(path.join(shaderDir, "fullscreen.vert"), "utf8");
  const meshVertSrc = fs.readFileSync(path.join(shaderDir, "mesh.vert"), "utf8");
  const instancedVertSrc = fs.readFileSync(path.join(shaderDir, "instanced.vert"), "utf8");
  const shaders = {};
  for (const file of P2_SHADER_FILES) {
    shaders[file] = fs.readFileSync(path.join(shaderDir, file), "utf8");
  }
  const mutations = buildP2Mutations(shaders);

  const run = await runInWebGL2Browser(
    renderP2ParityInPage,
    { fullscreenVertSrc, meshVertSrc, instancedVertSrc, shaders, mutations, rustRef: ref },
    { repoRoot, backend, chromePath, requireBrowser, timeoutMs: 180_000, helpers: P2_PAGE_HELPERS },
  );
  if (!run.available) return run;

  const baseline = {};
  for (const [k, v] of Object.entries(run.value.baseline)) {
    baseline[k] = summarizeP2Target(k, v, ref);
  }
  const mutated = {};
  for (const [name, spec] of Object.entries(mutations)) {
    mutated[name] = summarizeP2Target(spec.target, run.value.mutated[name], ref);
  }
  return { available: true, backend: run.backend, rustRef: ref, baseline, mutated };
}
