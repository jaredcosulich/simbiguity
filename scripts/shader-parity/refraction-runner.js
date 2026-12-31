// Headless Chromium (ANGLE + SwiftShader) WebGL2 runner for live screen-space
// refraction vs path-traced reference comparison (`live_refraction_matches_reference`).
//
// Consumes the JSON payload emitted by `xtask shader-parity-ref glass-refraction`,
// executes the unmodified `site/js/webgl2-executor.js` + `site/js/shaders/transmission.frag`
// pipeline in headless Chromium, reads back the tone-mapped canvas RGBA and back-face
// thickness mask, and measures exact mean pixel difference against `PhotoRenderer`.

import fs from "node:fs";
import path from "node:path";
import { loadRustParityRef } from "./parity-common.js";
import {
  SWIFTSHADER_ARGS,
  isCiOrRequired,
  loadPlaywright,
} from "./webgl2-harness.js";
import { withChromiumLock } from "../browser-bench/chromium-lock.js";
import { startStaticRouteServer } from "../webgpu-prototype/static-route-server.js";

/** Target advisory mean pixel difference threshold (`0 ± 5%`). */
export const LIVE_REFRACTION_MAX_MEAN_DIFF = 0.05;

/** Loads the Rust-generated glass-of-water scene, command buffer, and reference RGB. */
export function loadGlassRefractionPayload(
  repoRoot,
  { width = 96, height = 72, samples = 32 } = {},
) {
  return loadRustParityRef(repoRoot, "glass-refraction", [
    "--width",
    String(width),
    "--height",
    String(height),
    "--samples",
    String(samples),
  ]);
}

/**
 * Computes normalized `[0, 1]` mean absolute RGB channel difference between a
 * live RGBA8 buffer and an RGB8 (or RGBA8) reference buffer, overall and
 * partitioned by a boolean `glassMask` (`length === width * height`).
 */
export function computeMeanPixelDiff(liveRgba, refBuf, glassMask, { refStride = 3 } = {}) {
  const totalPixels = Math.floor(liveRgba.length / 4);
  if (totalPixels <= 0) {
    throw new Error("liveRgba must contain at least one pixel");
  }
  if (refBuf.length < totalPixels * refStride) {
    throw new Error(`refBuf length ${refBuf.length} < expected ${totalPixels * refStride}`);
  }
  let sumAll = 0;
  let sumGlass = 0;
  let sumNonGlass = 0;
  let glassPixels = 0;
  let nonGlassPixels = 0;
  for (let p = 0; p < totalPixels; p++) {
    const li = p * 4;
    const ri = p * refStride;
    const d =
      (Math.abs(liveRgba[li] - refBuf[ri]) +
        Math.abs(liveRgba[li + 1] - refBuf[ri + 1]) +
        Math.abs(liveRgba[li + 2] - refBuf[ri + 2])) /
      (3 * 255);
    sumAll += d;
    if (glassMask && glassMask[p]) {
      sumGlass += d;
      glassPixels++;
    } else {
      sumNonGlass += d;
      nonGlassPixels++;
    }
  }
  return {
    totalPixels,
    glassPixels,
    meanAll: sumAll / totalPixels,
    meanGlass: glassPixels > 0 ? sumGlass / glassPixels : 0,
    meanNonGlass: nonGlassPixels > 0 ? sumNonGlass / nonGlassPixels : 0,
  };
}

/**
 * Fault-injection mutation for `site/js/shaders/transmission.frag`: zeros out
 * refracted background transmission so any parity suite that passes against
 * this broken shader is not actually exercising `transmission.frag`.
 */
export function buildBrokenTransmissionShader(src) {
  const needle = "vec3 transmitted = bgLinear * transmittance * u_color.rgb * (1.0 - F);";
  if (!src.includes(needle)) {
    throw new Error("transmission.frag missing expected transmitted expression");
  }
  return src.replace(needle, "vec3 transmitted = vec3(0.0);");
}

/**
 * Browser-side WebGL2 evaluation pass: executes the Rust-encoded command buffer
 * through unmodified `WebGL2Executor` + `transmission.frag` and reads back both
 * the canvas RGBA8 buffer and the back-face `THICKNESS_TARGET` glass mask.
 */
export async function renderRefractionPassInPage({ origin, w, h, meshes, words }) {
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const gl = canvas.getContext("webgl2", {
    antialias: false,
    preserveDrawingBuffer: true,
  });
  if (!gl) throw new Error("WebGL2 context unavailable");
  const { WebGL2Executor } = await import(`${origin}/js/webgl2-executor.js`);
  const exec = await WebGL2Executor.create(gl);
  for (const m of meshes) {
    exec.uploadMesh(
      m.id,
      new Float32Array(m.vertices),
      new Uint32Array(m.indices),
      m.surface && m.surface.length ? new Float32Array(m.surface) : undefined,
    );
  }
  exec.execute(new Uint32Array(words));
  const live = exec.readCanvasRgba();

  // Read THICKNESS_TARGET (target 29) back-face eye distance to locate glass pixels.
  const thickT = exec.targets.get(29);
  const mask = new Array(w * h).fill(0);
  if (thickT?.fbo) {
    gl.bindFramebuffer(gl.FRAMEBUFFER, thickT.fbo);
    const buf = new Float32Array(w * h * 4);
    gl.readPixels(0, 0, w, h, gl.RGBA, gl.FLOAT, buf);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    for (let y = 0; y < h; y++) {
      const glY = h - 1 - y;
      for (let x = 0; x < w; x++) {
        if (buf[(glY * w + x) * 4] > 0.01) {
          mask[y * w + x] = 1;
        }
      }
    }
  }
  return { rgba: Array.from(live.rgba), mask };
}

/**
 * Browser-side evaluation of the live `Materials` `PRESET_GLASS` demo scene:
 * renders both live WebGL2 and a 16 spp `PhotoRenderer` pass and returns centre
 * and lower-glass RGB samples verifying transparent transmission and clearance.
 */
export async function renderPresetGlassDemoInPage({ origin, w, h }) {
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const gl = canvas.getContext("webgl2", {
    antialias: false,
    preserveDrawingBuffer: true,
  });
  if (!gl) throw new Error("WebGL2 context unavailable");
  const [{ loadRender }, { WebGL2Executor }] = await Promise.all([
    import(`${origin}/js/engines/render.js`),
    import(`${origin}/js/webgl2-executor.js`),
  ]);
  const { Materials } = await loadRender(`${origin}/pkg/simbiguity_render_wasm.wasm`);
  const exec = await WebGL2Executor.create(gl);
  const view = new Materials(1, 1);
  try {
    view.setPhotoScene(3);
    for (const m of view.meshes()) {
      exec.uploadMesh(m.id, m.vertices, m.indices, m.surface);
    }
    for (const t of view.textures()) {
      exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
    }
    exec.execute(view.frame(w, h));
    const live = exec.readCanvasRgba();

    view.photoBegin(w, h);
    let steps = 0;
    while (view.photoProgress() < 16 && steps < 1000) {
      view.photoStep(50);
      steps++;
    }
    const ref = view.photoPixels();

    const sample = (buf, x, y) => {
      const i = (y * w + x) * 4;
      return [buf[i], buf[i + 1], buf[i + 2]];
    };
    const cx = Math.floor(w * 0.5);
    const cy = Math.floor(h * 0.5);
    const lowerY = Math.floor(h * 0.65);
    return {
      centerLive: sample(live.rgba, cx, cy),
      centerRef: sample(ref, cx, cy),
      lowerRef: sample(ref, cx, lowerY),
    };
  } finally {
    view.free();
  }
}

async function runRefractionPass(browser, origin, payload, setActiveTx, txSrc) {
  setActiveTx(txSrc);
  const page = await browser.newPage();
  try {
    await page.goto(`${origin}/`, { waitUntil: "domcontentloaded" });
    return await page.evaluate(renderRefractionPassInPage, {
      origin,
      w: payload.width,
      h: payload.height,
      meshes: payload.meshes,
      words: payload.words,
    });
  } finally {
    await page.close();
  }
}

async function runPresetGlassDemoCheck(browser, origin, { width = 96, height = 72 } = {}) {
  const page = await browser.newPage();
  try {
    await page.goto(`${origin}/`, { waitUntil: "domcontentloaded" });
    return await page.evaluate(renderPresetGlassDemoInPage, {
      origin,
      w: width,
      h: height,
    });
  } finally {
    await page.close();
  }
}

/**
 * Runs the glass-of-water test view, a fault-injected `transmission.frag`
 * control, and the live `Materials` `PRESET_GLASS` demo view through real
 * headless Chromium WebGL2 (`WebGL2Executor` + `transmission.frag`).
 */
export async function runGlassRefractionParityInBrowser({
  repoRoot,
  width = 96,
  height = 72,
  samples = 32,
  requireBrowser = isCiOrRequired(),
} = {}) {
  const pw = loadPlaywright(repoRoot);
  if (!pw) {
    if (requireBrowser) {
      throw new Error("Playwright unavailable for live_refraction_matches_reference");
    }
    return { available: false, reason: "Playwright unavailable" };
  }

  const payload = loadGlassRefractionPayload(repoRoot, { width, height, samples });
  const txPath = path.join(repoRoot, "site/js/shaders/transmission.frag");
  const originalTx = fs.readFileSync(txPath, "utf8");
  const brokenTx = buildBrokenTransmissionShader(originalTx);

  let activeTx = originalTx;
  const setActiveTx = (src) => {
    activeTx = src;
  };
  const srv = await startStaticRouteServer(
    {
      "/js/shaders/transmission.frag": {
        contentType: "text/plain; charset=utf-8",
        body: () => activeTx,
      },
    },
    { staticDirs: { "/": path.join(repoRoot, "site") } },
  );

  try {
    const value = await withChromiumLock("shared", async () => {
      const browser = await pw.chromium.launch({
        headless: true,
        args: [...SWIFTSHADER_ARGS],
      });
      try {
        const baseline = await runRefractionPass(browser, srv.origin, payload, setActiveTx, originalTx);
        const broken = await runRefractionPass(browser, srv.origin, payload, setActiveTx, brokenTx);
        setActiveTx(originalTx);
        const demoCheck = await runPresetGlassDemoCheck(browser, srv.origin, { width: 96, height: 72 });
        return {
          width: payload.width,
          height: payload.height,
          samples: payload.samples,
          baseline: computeMeanPixelDiff(baseline.rgba, payload.refRgba, baseline.mask, { refStride: 4 }),
          broken: computeMeanPixelDiff(broken.rgba, payload.refRgba, broken.mask, { refStride: 4 }),
          demoCheck,
        };
      } finally {
        await browser.close();
      }
    });
    return { available: true, value };
  } finally {
    await srv.close();
  }
}
