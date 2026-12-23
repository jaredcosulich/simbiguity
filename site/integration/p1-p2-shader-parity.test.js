import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";

import {
  buildHelperPrelude,
  isCiOrRequired,
} from "../../scripts/shader-parity/webgl2-harness.js";
import { buildMultiShaderMutations } from "../../scripts/shader-parity/mutation-utils.js";
import { mergeError, vecError } from "../../scripts/shader-parity/parity-common.js";
import {
  WEBGL2_PAGE_HELPERS,
  createGlDrawHelpers,
  createGlDummySamplers,
  createGlParityContext,
  createGlProgramHelpers,
  createGlTextureHelpers,
} from "../../scripts/shader-parity/webgl2-page-utils.js";
import { P1_MUTATIONS, buildP1Mutations } from "../../scripts/shader-parity/p1-mutations.js";
import { P2_MUTATIONS, buildP2Mutations } from "../../scripts/shader-parity/p2-mutations.js";
import {
  P1_SCREEN_PASS_HELPERS,
  runGtaoPass,
  runSsrContactLagardeHit,
  runSsrPass,
  runSsrProbesPass,
  runSsrSkyIblPass,
  runSssPass,
  runTaaPass,
} from "../../scripts/shader-parity/p1-page-passes.js";
import {
  P1_VOL_PASS_HELPERS,
  runAirApplyPass,
  runAirInjectPass,
  runAirIntegratePass,
  runAirPass,
  runCloudShadowPass,
  runCloudsPass,
} from "../../scripts/shader-parity/p1-vol-passes.js";
import {
  P1_PAGE_HELPERS,
  P1_PARITY_TOLERANCE,
  P1_SHADER_FILES,
  loadRustP1Ref,
  renderP1ParityInPage,
  runP1ParityInBrowser,
  summarizeP1Target,
} from "../../scripts/shader-parity/p1-runner.js";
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
} from "../../scripts/shader-parity/p2-page-passes.js";
import {
  P2_VERT_PASS_HELPERS,
  runGrassPass,
  runImpostorPass,
  runOceanPass,
  runTerrainPass,
} from "../../scripts/shader-parity/p2-vert-passes.js";
import {
  P2_PAGE_HELPERS,
  P2_PARITY_TOLERANCE,
  P2_SHADER_FILES,
  loadRustP2Ref,
  renderP2ParityInPage,
  runP2ParityInBrowser,
  summarizeP2Target,
} from "../../scripts/shader-parity/p2-runner.js";

const REPO_ROOT = path.resolve(new URL("../..", import.meta.url).pathname);
const SHADER_DIR = path.join(REPO_ROOT, "site/js/shaders");
const BRDF_RS_PATH = path.join(REPO_ROOT, "crates/simbiguity-render/src/brdf.rs");

/** Complete inventory of all 21 mirrored GLSL shaders across P0, P1, and P2 suites. */
const ALL_MIRRORED_GLSL_SHADERS = Object.freeze([
  "pbr.frag",
  "composite.frag",
  ...P1_SHADER_FILES,
  ...P2_SHADER_FILES,
]);

let cachedP1Run = null;
let cachedP2Run = null;

/** Lazily runs all 8 unmodified P1 shaders and 14 mutations once per process. */
function getSharedP1Run() {
  if (!cachedP1Run) {
    cachedP1Run = runP1ParityInBrowser({
      repoRoot: REPO_ROOT,
      requireBrowser: isCiOrRequired(),
    });
  }
  return cachedP1Run;
}

/** Lazily runs all 11 unmodified P2 shaders and 12 mutations once per process. */
function getSharedP2Run() {
  if (!cachedP2Run) {
    cachedP2Run = runP2ParityInBrowser({
      repoRoot: REPO_ROOT,
      requireBrowser: isCiOrRequired(),
    });
  }
  return cachedP2Run;
}

/** Builds a lightweight mock WebGL2 context for Node-side unit testing of page helpers. */
function makeMockGl({
  compileOk = true,
  linkOk = true,
  hasColorFloat = true,
  hasFloatLinear = true,
} = {}) {
  let id = 1;
  const methods = {
    getExtension: (name) => {
      if (name === "EXT_color_buffer_float") return hasColorFloat ? {} : null;
      if (name === "OES_texture_float_linear") return hasFloatLinear ? {} : null;
      return null;
    },
    createShader: () => ({ id: id++ }),
    getShaderParameter: () => compileOk,
    getShaderInfoLog: () => (compileOk ? "" : "mock compile error"),
    createProgram: () => ({ id: id++ }),
    getProgramParameter: () => linkOk,
    getProgramInfoLog: () => (linkOk ? "" : "mock link error"),
    createTexture: () => ({ id: id++ }),
    createFramebuffer: () => ({ id: id++ }),
    createVertexArray: () => ({ id: id++ }),
    createBuffer: () => ({ id: id++ }),
    getUniformLocation: (_prog, name) => ({ name }),
    readPixels: (_x, _y, _w, _h, _f, _t, buf) => buf.fill(0.25),
    getBufferSubData: (_target, _off, buf) => buf.fill(0.5),
  };
  let enumCode = 100;
  const enums = {};
  return new Proxy(methods, {
    get(target, prop) {
      if (prop in target) return target[prop];
      if (typeof prop === "string" && /^[A-Z0-9_]+$/.test(prop)) {
        if (!(prop in enums)) enums[prop] = enumCode++;
        return enums[prop];
      }
      return () => {};
    },
  });
}

describe("P1 and P2 shader-parity shared helpers and fault injectors", () => {
  // Verifies vecError, mergeError, buildHelperPrelude, and buildMultiShaderMutations handle typical inputs and errors.
  it("computes vector errors, helper preludes, and multi-shader mutations cleanly", () => {
    const zero = vecError([1, 2, 3, 4], [1, 2, 3, 4]);
    assert.deepEqual(zero, { maxAbs: 0, maxRel: 0 });
    const diff = vecError([1.1, 0.0], [1.0, 0.0]);
    assert.ok(Math.abs(diff.maxAbs - 0.1) < 1e-12);
    assert.ok(Math.abs(diff.maxRel - 0.1) < 1e-12);
    assert.deepEqual(mergeError({ maxAbs: 0.2, maxRel: 0.1 }, { maxAbs: 0.05, maxRel: 0.4 }), {
      maxAbs: 0.2,
      maxRel: 0.4,
    });

    assert.equal(buildHelperPrelude([]), "");
    const sampleA = function sampleA() {
      return 1;
    };
    const prelude = buildHelperPrelude([sampleA]);
    assert.ok(prelude.includes("function sampleA"));
    assert.ok(P1_PAGE_HELPERS.length >= WEBGL2_PAGE_HELPERS.length + P1_SCREEN_PASS_HELPERS.length + P1_VOL_PASS_HELPERS.length);
    assert.ok(P2_PAGE_HELPERS.length >= WEBGL2_PAGE_HELPERS.length + P2_FRAG_PASS_HELPERS.length + P2_VERT_PASS_HELPERS.length);

    const fakeMap = {
      flip: { shader: "demo.frag", target: "demo", mutate: (s) => s.replace("1.0", "2.0") },
    };
    const built = buildMultiShaderMutations({ "demo.frag": "float x = 1.0;" }, fakeMap, ["flip"], "demo");
    assert.equal(built.flip.src, "float x = 2.0;");
    assert.throws(() => buildMultiShaderMutations({}, fakeMap, ["missing"], "demo"), RangeError);
    assert.throws(() => buildMultiShaderMutations({}, fakeMap, ["flip"], "demo"), /Missing base shader source/);
  });

  // Verifies every P1 and P2 fault-injection anchor exists in unmodified disk shaders and rejects invalid names.
  it("builds all 14 P1 and 12 P2 mutations from unmodified disk shaders", () => {
    const p1Shaders = Object.fromEntries(
      P1_SHADER_FILES.map((f) => [f, fs.readFileSync(path.join(SHADER_DIR, f), "utf8")]),
    );
    const p2Shaders = Object.fromEntries(
      P2_SHADER_FILES.map((f) => [f, fs.readFileSync(path.join(SHADER_DIR, f), "utf8")]),
    );
    const p1Muts = buildP1Mutations(p1Shaders);
    const p2Muts = buildP2Mutations(p2Shaders);
    assert.equal(Object.keys(p1Muts).length, Object.keys(P1_MUTATIONS).length);
    assert.equal(Object.keys(p2Muts).length, Object.keys(P2_MUTATIONS).length);
    for (const [name, spec] of Object.entries(p1Muts)) {
      assert.notEqual(spec.src, p1Shaders[spec.shader], `P1 mutation ${name} must alter source`);
    }
    for (const [name, spec] of Object.entries(p2Muts)) {
      assert.notEqual(spec.src, p2Shaders[spec.shader], `P2 mutation ${name} must alter source`);
    }
    assert.throws(() => buildP1Mutations(p1Shaders, ["unknown_mut"]), RangeError);
    assert.throws(() => buildP2Mutations(p2Shaders, ["unknown_mut"]), RangeError);
  });

  // Verifies WebGL2 page utility helpers handle context creation, textures, MRT/TF draw, and compile/link failures.
  it("exercises WebGL2 page context helpers and error diagnostics on mock GL2", () => {
    const gl = makeMockGl();
    const progH = createGlProgramHelpers(gl);
    assert.ok(progH.link("vs", "fs", ["v_world"]));
    const texH = createGlTextureHelpers(gl, false);
    const unpacked = texH.wordsToBytes([0x04030201]);
    assert.deepEqual([...unpacked], [1, 2, 3, 4]);
    assert.ok(texH.makeRgbaTex(1, 1, [[1, 2, 3]], gl.LINEAR));
    assert.ok(texH.makeRgba8Tex(1, 1, [1, 2, 3, 4]));
    assert.ok(texH.makeVol3D(2, new Array(8).fill(128)));
    const dummy = createGlDummySamplers(gl, texH);
    const drawH = createGlDrawHelpers(gl, gl.createFramebuffer(), gl.createVertexArray(), dummy.bindCommonSamplers);
    assert.equal(drawH.drawFs({}, 2, 2, () => {}).length, 4);
    assert.equal(drawH.runTfPoints({}, 1, () => drawH.makeQuadVao([0, 0, 0], 3, [[0, 3, 0]]), () => {}).length, 1);

    const ctx = createGlParityContext({ getContext: () => gl });
    assert.equal(ctx.ID.length, 16);
    assert.ok(makeBgGradTex(ctx));

    assert.throws(() => createGlParityContext({ getContext: () => null }), /WebGL2 context unavailable/);
    assert.throws(
      () => createGlParityContext({ getContext: () => makeMockGl({ hasColorFloat: false }) }),
      /EXT_color_buffer_float unavailable/,
    );
    assert.throws(
      () => createGlProgramHelpers(makeMockGl({ compileOk: false })).compile(0, "bad"),
      /shader compile failed/,
    );
    assert.throws(
      () => createGlProgramHelpers(makeMockGl({ linkOk: false })).link("vs", "fs"),
      /program link failed/,
    );
  });

  // Exercises all P1 and P2 page pass functions and orchestrators against mock WebGL2 to validate wiring and coverage.
  it("runs P1 and P2 pass functions and page orchestrators cleanly on mock GL2", () => {
    const p1Ref = loadRustP1Ref(REPO_ROOT);
    const p2Ref = loadRustP2Ref(REPO_ROOT);
    const p1Shaders = Object.fromEntries(P1_SHADER_FILES.map((f) => [f, "void main(){}"]));
    const p2Shaders = Object.fromEntries(P2_SHADER_FILES.map((f) => [f, "void main(){}"]));
    const prevDoc = globalThis.document;
    globalThis.document = { createElement: () => ({ getContext: () => makeMockGl() }) };
    try {
      const p1Out = renderP1ParityInPage({
        fullscreenVertSrc: "vs",
        shaders: p1Shaders,
        mutations: { m1: { shader: "taa.frag", target: "taa", src: "void main(){}" } },
        rustRef: p1Ref,
      });
      assert.ok(p1Out.baseline.taa && p1Out.mutated.m1);

      const p2Out = renderP2ParityInPage({
        fullscreenVertSrc: "vs",
        meshVertSrc: "vs",
        instancedVertSrc: "vs",
        shaders: p2Shaders,
        mutations: { m2: { shader: "depth.frag", target: "depth", src: "void main(){}" } },
        rustRef: p2Ref,
      });
      assert.ok(p2Out.baseline.grass && p2Out.mutated.m2);

      // Direct calls to individual pass executors verify standalone contracts.
      const ctx = createGlParityContext();
      assert.ok(runTaaPass(ctx, "vs", "fs", p1Ref));
      assert.ok(runGtaoPass(ctx, "vs", "fs", p1Ref));
      const ssrTexs = {
        probeAtlasTex: ctx.dummy2d,
        skyIblTex: ctx.dummy2d,
        whiteSurfTex: ctx.dummy2d,
        zeroTex: ctx.dummy2d,
        oneTex: ctx.dummy2d,
      };
      const fakeProg = ctx.link("vs", "fs");
      assert.ok(runSsrProbesPass(ctx, fakeProg, p1Ref, ctx.dummy2d, ssrTexs));
      assert.ok(runSsrSkyIblPass(ctx, fakeProg, p1Ref, ctx.dummy2d, ssrTexs));
      assert.ok(runSsrContactLagardeHit(ctx, fakeProg, p1Ref, ctx.dummy2d, ssrTexs, null));
      assert.ok(runSsrPass(ctx, "vs", "fs", p1Ref, ssrTexs, "ssrHit"));
      assert.ok(runSssPass(ctx, "vs", "fs", p1Ref));
      assert.ok(runAirInjectPass(ctx, "vs", "fs", p1Ref, null));
      assert.ok(runAirIntegratePass(ctx, "vs", "fs", p1Ref));
      assert.ok(runAirPass(ctx, "vs", "fs", p1Ref, null));
      assert.ok(runAirApplyPass(ctx, "vs", "fs", p1Ref));
      assert.ok(runCloudsPass(ctx, "vs", "fs", p1Ref, ctx.dummy2d));
      assert.ok(runCloudShadowPass(ctx, "vs", "fs", p1Ref, ctx.dummy2d, ctx.dummy2d));

      const bloomTexs = { s0: ctx.dummy2d, s1: ctx.dummy2d, low: ctx.dummy2d };
      assert.ok(runTransmissionPass(ctx, "vs", "fs", p2Ref, ctx.dummy2d));
      assert.ok(runBloomDownPass(ctx, "vs", "fs", p2Ref, bloomTexs));
      assert.ok(runBloomUpPass(ctx, "vs", "fs", p2Ref, bloomTexs));
      assert.ok(runMotesPass(ctx, "vs", "fs", p2Ref));
      assert.ok(runDofPass(ctx, "vs", "fs", p2Ref));
      assert.ok(runMotionBlurPass(ctx, "vs", "fs", p2Ref));
      assert.ok(runDepthPass(ctx, "vs", "fs", p2Ref));
      assert.ok(runTerrainPass(ctx, "vs", p2Ref, ctx.dummy2d));
      assert.ok(runOceanPass(ctx, "vs", p2Ref, ctx.dummy2d));
      assert.ok(runImpostorPass(ctx, "vs", p2Ref));
      assert.ok(runGrassPass(ctx, "vs", p2Ref, ctx.dummy2d));
    } finally {
      if (prevDoc === undefined) delete globalThis.document;
      else globalThis.document = prevDoc;
    }

    assert.throws(() => summarizeP1Target("bogus", {}, p1Ref), RangeError);
    assert.throws(() => summarizeP2Target("bogus", {}, p2Ref), RangeError);
  });
});

describe("P1 mirrored GLSL shaders match Rust reference models in SwiftShader WebGL2", () => {
  // Verifies all 8 unmodified P1 shaders match exact Rust reference payloads within 1e-3 in WebGL2.
  it("matches Rust references across all 8 unmodified P1 shaders within tolerance", async (t) => {
    const run = await getSharedP1Run();
    if (!run.available) {
      t.skip(run.reason);
      return;
    }
    for (const [target, metric] of Object.entries(run.baseline)) {
      assert.ok(
        Number.isFinite(metric.maxAbs) && metric.maxAbs <= P1_PARITY_TOLERANCE,
        `P1 baseline ${target} exceeded ${P1_PARITY_TOLERANCE}: maxAbs=${metric.maxAbs}, maxRel=${metric.maxRel}`,
      );
    }
  });

  // Verifies every one of the 14 in-memory P1 shader mutations exceeds tolerance so silent regressions cannot hide.
  it("detects all 14 in-memory P1 shader fault mutations above tolerance", async (t) => {
    const run = await getSharedP1Run();
    if (!run.available) {
      t.skip(run.reason);
      return;
    }
    for (const name of Object.keys(P1_MUTATIONS)) {
      const metric = run.mutated[name];
      assert.ok(
        metric && metric.maxAbs > P1_PARITY_TOLERANCE,
        `P1 mutation ${name} was not detected: maxAbs=${metric?.maxAbs}`,
      );
    }
  });
});

describe("P2 mirrored GLSL shaders match Rust reference models in SwiftShader WebGL2", () => {
  // Verifies all 11 unmodified P2 fragment and Transform Feedback vertex shaders match Rust within 1e-3.
  it("matches Rust references across all 11 unmodified P2 fragment and vertex shaders", async (t) => {
    const run = await getSharedP2Run();
    if (!run.available) {
      t.skip(run.reason);
      return;
    }
    for (const [target, metric] of Object.entries(run.baseline)) {
      assert.ok(
        Number.isFinite(metric.maxAbs) && metric.maxAbs <= P2_PARITY_TOLERANCE,
        `P2 baseline ${target} exceeded ${P2_PARITY_TOLERANCE}: maxAbs=${metric.maxAbs}, maxRel=${metric.maxRel}`,
      );
    }
  });

  // Verifies every one of the 12 in-memory P2 fragment and vertex shader mutations exceeds tolerance.
  it("detects all 12 in-memory P2 fragment and vertex shader fault mutations", async (t) => {
    const run = await getSharedP2Run();
    if (!run.available) {
      t.skip(run.reason);
      return;
    }
    for (const name of Object.keys(P2_MUTATIONS)) {
      const metric = run.mutated[name];
      assert.ok(
        metric && metric.maxAbs > P2_PARITY_TOLERANCE,
        `P2 mutation ${name} was not detected: maxAbs=${metric?.maxAbs}`,
      );
    }
  });
});

describe("All mirrored GLSL shaders runtime parity inventory", () => {
  // Confirms all 23 mirrored GLSL shaders exist on disk and are covered by P0, P1, and P2 suites without string-grep checks.
  it("covers all 23 mirrored GLSL shaders across P0 P1 and P2 suites", () => {
    assert.equal(ALL_MIRRORED_GLSL_SHADERS.length, 23);
    const unique = new Set(ALL_MIRRORED_GLSL_SHADERS);
    assert.equal(unique.size, 23);
    for (const file of ALL_MIRRORED_GLSL_SHADERS) {
      assert.ok(fs.existsSync(path.join(SHADER_DIR, file)), `missing shader file ${file}`);
    }
    const brdfSrc = fs.readFileSync(BRDF_RS_PATH, "utf8");
    assert.equal(
      brdfSrc.includes("fn shader_matches_rust_brdf"),
      false,
      "string-grep shader_matches_rust_brdf must remain removed",
    );
  });
});
