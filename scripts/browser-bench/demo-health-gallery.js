// Gallery screenshot capture and WebGPU-only skip helpers for the per-demo
// real-GPU health sweep (`scripts/browser-bench/demo-health.js`).

import fs from "node:fs";
import path from "node:path";

import { decodePngRgba } from "./picture-metrics.js";
import { downsampleRgba, encodePngRgba } from "./png-encode.js";

const THUMB_WIDTH = 160;
const THUMB_HEIGHT = 100;

/** Reports whether a demo requires WebGPU and must be skipped in `webgl-only` mode. */
export function isWebGpuOnlyDemo(demo, rootDir = null) {
  if (!demo || typeof demo !== "object") return false;
  if (demo.webgpuOnly === true || demo.requiresWebGpu === true || demo.renderer === "webgpu") {
    return true;
  }
  if (rootDir && demo.slug) {
    const htmlPath = path.resolve(rootDir, "site/demos", demo.slug, "index.html");
    if (fs.existsSync(htmlPath)) {
      try {
        const html = fs.readFileSync(htmlPath, "utf8");
        const m = html.match(/<script[^>]*id=["']?simbiguity-early["']?[^>]*>([\s\S]*?)<\/script>/);
        if (m) {
          const early = JSON.parse(m[1]);
          if (early?.executor === "webgpu") return true;
        }
      } catch {
        // Ignore malformed early-start metadata.
      }
    }
  }
  return false;
}

/** Builds a normalized skipped-demo measurement record with the given reason. */
export function buildSkippedDemoEntry(demo, skipReason, emptyPicture) {
  return {
    slug: demo.slug,
    title: demo.title || demo.slug,
    interaction: demo.interaction || "orbit",
    skipped: true,
    skipReason,
    ready: false,
    loadMs: null,
    interactionP50Ms: null,
    interactionP95Ms: null,
    interactionP99Ms: null,
    interactionMaxMs: null,
    sampleCount: 0,
    pageFrameMs: null,
    pageStepMs: null,
    picture: emptyPicture,
    brokenReadouts: [],
    error: null,
  };
}

/**
 * Captures a CSS-scale quality-70 JPEG (`<dir>/<slug>.jpg`) and a downsampled
 * `160x100` PNG (`<dir>/thumbs/<slug>.png`) for zero-dependency pixel diffs.
 */
export async function saveGalleryCapture(page, demoSlug, screenshotDir, pngAfter) {
  if (!screenshotDir) return;
  fs.mkdirSync(screenshotDir, { recursive: true });
  const jpegPath = path.join(screenshotDir, `${demoSlug}.jpg`);
  try {
    await page.screenshot({
      path: jpegPath,
      type: "jpeg",
      quality: 70,
      scale: "css",
    });
  } catch {
    // Ignore screenshot failure for a broken page; health record still captures errors.
  }
  if (pngAfter && pngAfter.length > 0) {
    try {
      const { width, height, rgba } = decodePngRgba(pngAfter);
      const thumbRgba = downsampleRgba(rgba, width, height, THUMB_WIDTH, THUMB_HEIGHT);
      const thumbPng = encodePngRgba(thumbRgba, THUMB_WIDTH, THUMB_HEIGHT);
      const thumbsDir = path.join(screenshotDir, "thumbs");
      fs.mkdirSync(thumbsDir, { recursive: true });
      fs.writeFileSync(path.join(thumbsDir, `${demoSlug}.png`), thumbPng);
    } catch {
      // Ignore thumbnail encoding error on malformed PNG.
    }
  }
}
