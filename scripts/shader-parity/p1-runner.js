// Headless Chromium (ANGLE + SwiftShader) WebGL2 runner for all 8 P1 mirrored GLSL shaders:
// `taa.frag`, `gtao.frag`, `ssr.frag`, `sss.frag`, `air.frag`, `air_apply.frag`,
// `clouds.frag`, and `cloud_shadow.frag`.

import fs from "node:fs";
import path from "node:path";
import { runInWebGL2Browser } from "./webgl2-harness.js";
import { WEBGL2_PAGE_HELPERS, createGlParityContext } from "./webgl2-page-utils.js";
import {
  P1_SCREEN_PASS_HELPERS,
  runGtaoPass,
  runSsrPass,
  runSssPass,
  runTaaPass,
} from "./p1-page-passes.js";
import {
  P1_VOL_PASS_HELPERS,
  runAirApplyPass,
  runAirInjectPass,
  runAirIntegratePass,
  runAirPass,
  runCloudShadowPass,
  runCloudsPass,
} from "./p1-vol-passes.js";
import { buildP1Mutations } from "./p1-mutations.js";
import {
  gridRgbError,
  loadRustParityRef,
  mergeError,
  rgbError,
  vecError,
} from "./parity-common.js";

/** P1 shader parity tolerance for RGBA32F GPU readback against Rust f64 ground truth. */
export const P1_PARITY_TOLERANCE = 1e-3;

/** The 10 P1 GLSL shader files verified by this runner. */
export const P1_SHADER_FILES = Object.freeze([
  "taa.frag",
  "gtao.frag",
  "ssr.frag",
  "sss.frag",
  "air_inject.frag",
  "air_integrate.frag",
  "air.frag",
  "air_apply.frag",
  "clouds.frag",
  "cloud_shadow.frag",
]);

/** Ordered helper prelude passed to `runInWebGL2Browser` for P1 execution. */
export const P1_PAGE_HELPERS = Object.freeze([
  ...WEBGL2_PAGE_HELPERS,
  ...P1_SCREEN_PASS_HELPERS,
  ...P1_VOL_PASS_HELPERS,
]);

/** Loads exact `f64` Rust P1 reference payloads via `xtask shader-parity-ref p1`. */
export function loadRustP1Ref(repoRoot) {
  return loadRustParityRef(repoRoot, "p1");
}

/**
 * Serialized browser-side WebGL2 runner executing all 8 unmodified P1 shaders
 * plus their in-memory fault-injected variants into RGBA32F render targets.
 */
export function renderP1ParityInPage({ fullscreenVertSrc, shaders, mutations, rustRef }) {
  const ctx = createGlParityContext();
  const { gl } = ctx;
  const ssrTexs = {
    probeAtlasTex: ctx.makeRawFloatTex(
      rustRef.ssr.probes.atlasWidth,
      rustRef.ssr.probes.atlasHeight,
      new Float32Array(rustRef.ssr.probes.texels),
      gl.LINEAR,
    ),
    skyIblTex: ctx.makeRawFloatTex(
      rustRef.ssr.skyIbl.atlasWidth,
      rustRef.ssr.skyIbl.atlasHeight,
      new Float32Array(rustRef.ssr.skyIbl.texels),
      gl.LINEAR,
    ),
    whiteSurfTex: ctx.makeRgbaTex(1, 1, [[1, 1, 1, 0.5]]),
    zeroTex: ctx.makeRgbaTex(1, 1, [[0, 0, 0, 1]]),
    oneTex: ctx.makeRgbaTex(1, 1, [[1, 1, 1, 1]]),
  };
  const cloudVolTex = ctx.makeVol3D(rustRef.clouds.volSize, rustRef.clouds.volData);
  const cloudDetailTex = ctx.makeRgbaVol3D(rustRef.clouds.detailSize, rustRef.clouds.detailTexels);
  const uniformCloudVolTex = ctx.makeVol3D(4, new Array(64).fill(255));

  const dispatch = {
    "taa.frag": (s) => runTaaPass(ctx, fullscreenVertSrc, s, rustRef),
    "gtao.frag": (s) => runGtaoPass(ctx, fullscreenVertSrc, s, rustRef),
    "ssr.frag": (s, t) => runSsrPass(ctx, fullscreenVertSrc, s, rustRef, ssrTexs, t),
    "sss.frag": (s) => runSssPass(ctx, fullscreenVertSrc, s, rustRef),
    "air_inject.frag": (s, t) => runAirInjectPass(ctx, fullscreenVertSrc, s, rustRef, t),
    "air_integrate.frag": (s) => runAirIntegratePass(ctx, fullscreenVertSrc, s, rustRef),
    "air.frag": (s, t) => runAirPass(ctx, fullscreenVertSrc, s, rustRef, t),
    "air_apply.frag": (s) => runAirApplyPass(ctx, fullscreenVertSrc, s, rustRef),
    "clouds.frag": (s) => runCloudsPass(ctx, fullscreenVertSrc, s, rustRef, cloudVolTex, cloudDetailTex),
    "cloud_shadow.frag": (s) =>
      runCloudShadowPass(ctx, fullscreenVertSrc, s, rustRef, cloudVolTex, uniformCloudVolTex),
  };

  const baseline = {
    taa: dispatch["taa.frag"](shaders["taa.frag"]),
    gtao: dispatch["gtao.frag"](shaders["gtao.frag"]),
    ssr: dispatch["ssr.frag"](shaders["ssr.frag"], null),
    sss: dispatch["sss.frag"](shaders["sss.frag"]),
    airInject: dispatch["air_inject.frag"](shaders["air_inject.frag"], null),
    airIntegrate: dispatch["air_integrate.frag"](shaders["air_integrate.frag"]),
    air: dispatch["air.frag"](shaders["air.frag"], null),
    airApply: dispatch["air_apply.frag"](shaders["air_apply.frag"]),
    clouds: dispatch["clouds.frag"](shaders["clouds.frag"]),
    cloudShadow: dispatch["cloud_shadow.frag"](shaders["cloud_shadow.frag"]),
  };

  const mutated = {};
  for (const [name, spec] of Object.entries(mutations || {})) {
    if (spec.shader === "air_inject.frag" && (spec.target === "airLocal" || spec.target === "airAerial")) {
      const inj = runAirInjectPass(ctx, fullscreenVertSrc, spec.src, rustRef, null);
      const integ = runAirIntegratePass(ctx, fullscreenVertSrc, shaders["air_integrate.frag"], rustRef, inj);
      mutated[name] = runAirPass(ctx, fullscreenVertSrc, shaders["air.frag"], rustRef, spec.target, integ);
    } else {
      mutated[name] = dispatch[spec.shader](spec.src, spec.target);
    }
  }
  return { baseline, mutated };
}

/** Summarizes max abs/rel errors for every P1 shader stage against Rust ground truth. */
export function summarizeP1Target(target, data, rustRef) {
  const zero = { maxAbs: 0, maxRel: 0 };
  if (target === "taa") {
    let e = gridRgbError(data.iso, rustRef.taa.isoExpected);
    e = mergeError(e, gridRgbError(data.vel, rustRef.taa.velExpected));
    e = mergeError(e, gridRgbError(data.disocc, rustRef.taa.disoccExpected));
    e = mergeError(e, gridRgbError(data.upscale, rustRef.taa.upscaleExpected));
    return mergeError(e, gridRgbError(data.offscreen, rustRef.taa.offscreenExpected));
  }
  if (target === "gtao") {
    let e = zero;
    for (const c of rustRef.gtao.cases) {
      e = mergeError(e, vecError([data[c.name]], [c.expected]));
    }
    return e;
  }
  if (target === "ssrProbes") {
    let e = zero;
    for (const c of rustRef.ssr.probes.cases) {
      e = mergeError(e, rgbError(data.probes[c.name], c.expected));
    }
    return e;
  }
  if (target === "ssrSkyIbl") {
    let e = zero;
    for (const c of rustRef.ssr.skyIbl.cases) {
      e = mergeError(e, rgbError(data.skyIbl[c.name], c.expected));
    }
    return e;
  }
  if (target === "ssrContact") {
    const cs = rustRef.ssr.contactAndSsr;
    return mergeError(
      vecError([data.contact.occ], [cs.expectedOcc]),
      vecError([data.contact.clear], [cs.expectedClear]),
    );
  }
  if (target === "ssrLagarde") {
    return vecError([data.lagardeSo], [rustRef.ssr.contactAndSsr.expectedLagardeSo]);
  }
  if (target === "ssrHit") {
    return rgbError(data.ssrHit, rustRef.ssr.contactAndSsr.expectedSsrHit);
  }
  if (target === "sss") {
    let e = zero;
    for (let i = 0; i < rustRef.sss.expectedPass1.length; i++) {
      e = mergeError(e, vecError(data.pass1[i], rustRef.sss.expectedPass1[i]));
    }
    e = mergeError(e, gridRgbError(data.pass2Linear, rustRef.sss.expectedPass2Linear));
    return mergeError(e, gridRgbError(data.pass2Srgb, rustRef.sss.expectedPass2Srgb));
  }
  if (target === "airInject") {
    let e = zero;
    for (let i = 0; i < rustRef.air.local.expectedInject.length; i++) {
      e = mergeError(e, vecError(data.local[i], rustRef.air.local.expectedInject[i]));
    }
    for (let i = 0; i < rustRef.air.aerial.expectedInject.length; i++) {
      e = mergeError(e, vecError(data.aerial[i], rustRef.air.aerial.expectedInject[i]));
    }
    return e;
  }
  if (target === "airIntegrate") {
    let e = zero;
    for (let i = 0; i < rustRef.air.local.expectedIntegrate.length; i++) {
      e = mergeError(e, vecError(data.local[i], rustRef.air.local.expectedIntegrate[i]));
    }
    for (let i = 0; i < rustRef.air.aerial.expectedIntegrate.length; i++) {
      e = mergeError(e, vecError(data.aerial[i], rustRef.air.aerial.expectedIntegrate[i]));
    }
    return e;
  }
  if (target === "airLocal") return vecError(data.local, rustRef.air.local.expected);
  if (target === "airAerial") return vecError(data.aerial, rustRef.air.aerial.expected);
  if (target === "airSkyDome") {
    let e = zero;
    for (const c of rustRef.air.skyDome.cases) {
      e = mergeError(e, rgbError(data.skyDome[c.name], c.expected));
    }
    return e;
  }
  if (target === "airApply") {
    let e = gridRgbError(data.local, rustRef.airApply.expectedLocal);
    e = mergeError(e, rgbError(data.sloped, rustRef.airApply.expectedSloped));
    e = mergeError(e, rgbError(data.flat, rustRef.airApply.expectedFlat));
    return mergeError(e, rgbError(data.sky, rustRef.airApply.expectedSky));
  }
  if (target === "clouds") {
    let e = zero;
    for (const c of rustRef.clouds.cases) {
      e = mergeError(e, vecError(data[c.name], c.expected));
    }
    return e;
  }
  if (target === "cloudShadow") {
    let e = vecError(data.cumulus, rustRef.cloudShadow.cumulusExpected);
    return mergeError(e, vecError([data.overcast], [rustRef.cloudShadow.overcastExpected]));
  }
  throw new RangeError(`Unknown P1 parity target: ${target}`);
}

/**
 * Launches headless Chromium (SwiftShader WebGL2) and evaluates all 8 unmodified P1
 * shaders plus all P1 fault-injection mutations against exact Rust references.
 */
export async function runP1ParityInBrowser({
  repoRoot,
  rustRef,
  backend = "auto",
  chromePath,
  requireBrowser = false,
}) {
  const ref = rustRef ?? loadRustP1Ref(repoRoot);
  const shaderDir = path.join(repoRoot, "site/js/shaders");
  const fullscreenVertSrc = fs.readFileSync(path.join(shaderDir, "fullscreen.vert"), "utf8");
  const shaders = {};
  for (const file of P1_SHADER_FILES) {
    shaders[file] = fs.readFileSync(path.join(shaderDir, file), "utf8");
  }
  const mutations = buildP1Mutations(shaders);

  const run = await runInWebGL2Browser(
    renderP1ParityInPage,
    { fullscreenVertSrc, shaders, mutations, rustRef: ref },
    { repoRoot, backend, chromePath, requireBrowser, timeoutMs: 180_000, helpers: P1_PAGE_HELPERS },
  );
  if (!run.available) return run;

  const b = run.value.baseline;
  const baseline = {
    taa: summarizeP1Target("taa", b.taa, ref),
    gtao: summarizeP1Target("gtao", b.gtao, ref),
    ssrProbes: summarizeP1Target("ssrProbes", b.ssr, ref),
    ssrSkyIbl: summarizeP1Target("ssrSkyIbl", b.ssr, ref),
    ssrContact: summarizeP1Target("ssrContact", b.ssr, ref),
    ssrLagarde: summarizeP1Target("ssrLagarde", b.ssr, ref),
    ssrHit: summarizeP1Target("ssrHit", b.ssr, ref),
    sss: summarizeP1Target("sss", b.sss, ref),
    airInject: summarizeP1Target("airInject", b.airInject, ref),
    airIntegrate: summarizeP1Target("airIntegrate", b.airIntegrate, ref),
    airLocal: summarizeP1Target("airLocal", b.air, ref),
    airAerial: summarizeP1Target("airAerial", b.air, ref),
    airSkyDome: summarizeP1Target("airSkyDome", b.air, ref),
    airApply: summarizeP1Target("airApply", b.airApply, ref),
    clouds: summarizeP1Target("clouds", b.clouds, ref),
    cloudShadow: summarizeP1Target("cloudShadow", b.cloudShadow, ref),
  };
  const mutated = {};
  for (const [name, spec] of Object.entries(mutations)) {
    mutated[name] = summarizeP1Target(spec.target, run.value.mutated[name], ref);
  }
  return { available: true, backend: run.backend, rustRef: ref, baseline, mutated };
}
