// Target acceptance test verifying that migrating the fireflies meadow to the
// shared `simbiguity-render::sky_dome` leaves the rendered meadow visually
// unchanged against the pre-change fireflies meadow capture.

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { withChromiumLock } from "../../scripts/browser-bench/chromium-lock.js";
import { decodePngRgba } from "../../scripts/browser-bench/png-decode.js";
import { startSiteServer } from "../../scripts/realism/capture-demo.js";
import { computeFlipRgba } from "../../scripts/shader-parity/flip-metric.js";
import { SWIFTSHADER_ARGS, loadPlaywright } from "../../scripts/shader-parity/webgl2-harness.js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, "../..");
const SITE_DIR = path.join(REPO_ROOT, "site");
const BASELINE_PNG = path.join(
  REPO_ROOT,
  ".codeyam/scenarios/screenshots/fireflies-dusk-random-flickering-becoming-unison--desktop.png",
);
const FIREFLIES_URL_PATH = "/demos/fireflies/#scene=dusk&t=40.2&play=0";

/**
 * Locates the exact dark interior rectangle of `#meadow-canvas` inside a full
 * desktop screenshot by scanning outward from the canvas centre until the light
 * `#dfddd6` canvas border (`r,g,b >= 200`). Detecting both screenshots' own
 * interior boxes removes sub-pixel cross-OS CSS grid rounding differences.
 */
function findCanvasInterior(img, hintX, hintY) {
  const isBorderOrBg = (x, y) => {
    const i = (y * img.width + x) * 4;
    return img.rgba[i] >= 200 && img.rgba[i + 1] >= 200 && img.rgba[i + 2] >= 200;
  };
  let left = hintX;
  while (left > 0 && !isBorderOrBg(left - 1, hintY)) left -= 1;
  let right = hintX;
  while (right + 1 < img.width && !isBorderOrBg(right + 1, hintY)) right += 1;
  let top = hintY;
  while (top > 0 && !isBorderOrBg(hintX, top - 1)) top -= 1;
  let bottom = hintY;
  while (bottom + 1 < img.height && !isBorderOrBg(hintX, bottom + 1)) bottom += 1;
  return { x: left, y: top, w: right - left + 1, h: bottom - top + 1 };
}

/** Bilinearly resamples rectangle `(x0, y0, w, h)` of `img` to `(ow, oh)`. */
function resampleRectRgba(img, x0, y0, w, h, ow, oh) {
  const out = new Uint8Array(ow * oh * 4);
  for (let oy = 0; oy < oh; oy += 1) {
    const sy = y0 + ((oy + 0.5) * h) / oh - 0.5;
    const yA = Math.max(0, Math.min(img.height - 1, Math.floor(sy)));
    const yB = Math.min(img.height - 1, yA + 1);
    const wy = sy - yA;
    for (let ox = 0; ox < ow; ox += 1) {
      const sx = x0 + ((ox + 0.5) * w) / ow - 0.5;
      const xA = Math.max(0, Math.min(img.width - 1, Math.floor(sx)));
      const xB = Math.min(img.width - 1, xA + 1);
      const wx = sx - xA;
      const dst = (oy * ow + ox) * 4;
      for (let c = 0; c < 4; c += 1) {
        const v00 = img.rgba[(yA * img.width + xA) * 4 + c];
        const v10 = img.rgba[(yA * img.width + xB) * 4 + c];
        const v01 = img.rgba[(yB * img.width + xA) * 4 + c];
        const v11 = img.rgba[(yB * img.width + xB) * 4 + c];
        const v = (v00 * (1 - wx) + v10 * wx) * (1 - wy) + (v01 * (1 - wx) + v11 * wx) * wy;
        out[dst + c] = Math.round(v);
      }
    }
  }
  return out;
}

describe("Fireflies shared sky dome parity", () => {
  // Target acceptance test fireflies_meadow_unchanged_by_shared_dome verifying sky dome FLIP <= 0.01 and meadow parity against the pre-change fireflies meadow capture.
  it("fireflies_meadow_unchanged_by_shared_dome", async (t) => {
    assert.ok(fs.existsSync(BASELINE_PNG), `missing baseline capture at ${BASELINE_PNG}`);
    const playwright = loadPlaywright(REPO_ROOT);
    assert.ok(playwright, "Playwright is required to render the fireflies meadow");

    const baseline = decodePngRgba(fs.readFileSync(BASELINE_PNG));
    const scale = baseline.width >= 2560 ? 2 : 1;
    const viewportWidth = Math.round(baseline.width / scale);
    const viewportHeight = Math.round(baseline.height / scale);

    const server = await startSiteServer(SITE_DIR);
    try {
      const { livePng, box, backing } = await withChromiumLock("shared", async () => {
        const browser = await playwright.chromium.launch({
          headless: true,
          args: [...SWIFTSHADER_ARGS],
        });
        try {
          const context = await browser.newContext({
            viewport: { width: viewportWidth, height: viewportHeight },
            deviceScaleFactor: scale,
          });
          const page = await context.newPage();
          await page.goto(`${server.origin}${FIREFLIES_URL_PATH}`, { waitUntil: "domcontentloaded" });
          await page.waitForFunction(() => document.body.dataset.ready === "true", null, {
            timeout: 30000,
          });
          await page.waitForTimeout(150);
          const canvasBox = await page.locator("#meadow-canvas").boundingBox();
          assert.ok(canvasBox && canvasBox.width > 100 && canvasBox.height > 100, "missing #meadow-canvas");
          const canvasBacking = await page.evaluate(() => {
            const c = document.getElementById("meadow-canvas");
            return { w: c.width, h: c.height };
          });
          const png = await page.screenshot({ type: "png" });
          return { livePng: png, box: canvasBox, backing: canvasBacking };
        } finally {
          await browser.close();
        }
      });

      const live = decodePngRgba(livePng);
      assert.equal(live.width, baseline.width, "live viewport width must match baseline");
      assert.equal(live.height, baseline.height, "live viewport height must match baseline");

      const hintX = Math.round((box.x + box.width * 0.5) * scale);
      const hintY = Math.round((box.y + box.height * 0.25) * scale);
      const baseRect = findCanvasInterior(baseline, hintX, hintY);
      const liveRect = findCanvasInterior(live, hintX, hintY);

      // Inset by 8 CSS px to exclude rounded border anti-aliasing, then compare at the
      // canvas's native backing resolution so cross-OS 1-px grid rounding does not shift blades.
      const pad = 8 * scale;
      const ow = Math.min(backing.w, Math.floor((baseRect.w - 2 * pad) / scale));
      const oh = Math.min(backing.h, Math.floor((baseRect.h - 2 * pad) / scale));
      const refBuf = resampleRectRgba(
        baseline,
        baseRect.x + pad,
        baseRect.y + pad,
        baseRect.w - 2 * pad,
        baseRect.h - 2 * pad,
        ow,
        oh,
      );
      const liveBuf = resampleRectRgba(
        live,
        liveRect.x + pad,
        liveRect.y + pad,
        liveRect.w - 2 * pad,
        liveRect.h - 2 * pad,
        ow,
        oh,
      );

      // Sky-dome band (top 38% above the treeline) where stars render: FLIP <= 0.01.
      const skyH = Math.floor(oh * 0.38);
      const skyFlip = computeFlipRgba(
        refBuf.subarray(0, skyH * ow * 4),
        liveBuf.subarray(0, skyH * ow * 4),
        ow,
        skyH,
      );
      const fullFlip = computeFlipRgba(refBuf, liveBuf, ow, oh);
      t.diagnostic(
        `fireflies_meadow_unchanged_by_shared_dome: skyFlip=${skyFlip.flipMean.toFixed(5)} fullFlip=${fullFlip.flipMean.toFixed(5)} meanAbsDiff=${fullFlip.meanAbsDiff.toFixed(5)} (${ow}x${oh})`,
      );
      assert.ok(
        skyFlip.flipMean <= 0.01,
        `fireflies sky dome FLIP ${skyFlip.flipMean.toFixed(5)} exceeded 0.01 (max=${skyFlip.flipMax.toFixed(5)})`,
      );
      assert.ok(
        fullFlip.meanAbsDiff <= 0.005,
        `fireflies meadow meanAbsDiff ${fullFlip.meanAbsDiff.toFixed(5)} exceeded 0.005`,
      );
      assert.ok(
        fullFlip.flipMean <= 0.015,
        `fireflies meadow FLIP ${fullFlip.flipMean.toFixed(5)} exceeded cross-OS ceiling 0.015 (max=${fullFlip.flipMax.toFixed(5)})`,
      );
    } finally {
      await server.close();
    }
  });
});
