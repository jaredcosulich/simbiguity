// Scripted GPU walk-mode measurement driver for the Flagship Period Room.
// Launches installed Chrome (real WebGPU adapter, 1440×900 @ DPR 2), measures
// load marks, walks with breeze on + mouse-look burst, records rAF intervals
// and page readouts, verifies still-camera governor recovery, and refuses
// SwiftShader software usability numbers unless explicitly opted in.

import { isSoftwareAdapterDescription } from "./scorecard.js";
import { summarizeSamples } from "./stats.js";

export const WALK_VIEWPORT = Object.freeze({ width: 1440, height: 900, dpr: 2 });

/**
 * In-page probe script for walk-mode benchmarking: tracks rAF intervals inside
 * explicit `startWalk()` / `stopWalk()` windows, records quality rung history,
 * reads `flagship:first-picture` and `flagship:ready` marks, and injects an
 * optional `slowMs` per-frame stall when verifying `--slow-demo`.
 */
export function buildWalkProbeInitScript({ slowMs = 0 } = {}) {
  const safeSlowMs = Number.isFinite(slowMs) && slowMs > 0 ? slowMs : 0;
  return `(() => {
    const SLOW_MS = ${JSON.stringify(safeSlowMs)};
    function spinWait(ms) {
      if (ms <= 0) return;
      const until = performance.now() + ms;
      while (performance.now() < until) { /* deliberate slowdown */ }
    }
    const state = {
      recording: false,
      lastRaf: null,
      intervals: [],
      rungs: [],
    };
    const origRaf = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = function (cb) {
      return origRaf((ts) => {
        const start = performance.now();
        if (state.recording) {
          if (state.lastRaf !== null) {
            state.intervals.push(start - state.lastRaf);
          }
          state.lastRaf = start;
          const rung = document.body?.dataset?.qualityRung;
          if (rung) state.rungs.push(rung);
        }
        try {
          cb(ts);
        } finally {
          if (state.recording && SLOW_MS > 0) spinWait(SLOW_MS);
        }
      });
    };
    window.__flagshipWalkProbe = {
      startWalk() {
        state.intervals = [];
        state.rungs = [];
        state.lastRaf = null;
        state.recording = true;
      },
      stopWalk() {
        state.recording = false;
        return {
          intervals: [...state.intervals],
          rungs: [...state.rungs],
        };
      },
      readLoadMarks() {
        const first = performance.getEntriesByName("flagship:first-picture");
        const ready = performance.getEntriesByName("flagship:ready");
        return {
          firstPictureMs: first.length > 0 ? first[first.length - 1].startTime : null,
          readyMs: ready.length > 0 ? ready[ready.length - 1].startTime : null,
        };
      },
    };
  })();`;
}

const RUNG_RANK = Object.freeze({
  full: 0,
  "render-scale": 1,
  "gi-scale": 2,
  "gi-samples": 3,
  shadows: 4,
  "probe-gi": 5,
});

/** Picks the lowest-quality (highest-rank) governor rung observed during a walk. */
export function selectPeakQualityRung(rungs) {
  if (!Array.isArray(rungs) || rungs.length === 0) return "full";
  let best = "full";
  let bestRank = 0;
  for (const r of rungs) {
    const rank = RUNG_RANK[r] ?? -1;
    if (rank > bestRank) {
      bestRank = rank;
      best = r;
    }
  }
  return best;
}

/** Parses `"12.4 ms"` from `#r-frame` into a finite millisecond number, or `null`. */
export function parseFrameReadoutMs(text) {
  if (typeof text !== "string") return null;
  const m = text.match(/(\d+(?:\.\d+)?)\s*ms/i);
  if (!m) return null;
  const val = Number(m[1]);
  return Number.isFinite(val) ? val : null;
}

/**
 * Launches Playwright on installed Chrome with WebGPU enabled (no SwiftShader
 * override) so walk mode measures the real hardware GPU. Falls back to the
 * bundled Chromium binary only when the `chrome` channel is not installed.
 */
export async function launchRealGpuBrowser(chromium, { headed = false } = {}) {
  const args = ["--enable-unsafe-webgpu", "--ignore-gpu-blocklist"];
  try {
    return await chromium.launch({
      channel: "chrome",
      headless: !headed,
      args,
    });
  } catch {
    return chromium.launch({
      headless: !headed,
      args,
    });
  }
}

async function performScriptedWalk(page, walkMs) {
  const canvas = page.locator("#view");
  const box = await canvas.boundingBox();
  const segments = [
    { key: "KeyW", frac: 0.35 },
    { key: "KeyD", frac: 0.15 },
    { key: "KeyS", frac: 0.35 },
    { key: "KeyA", frac: 0.15 },
  ];
  let didLookBurst = false;
  for (const seg of segments) {
    const dur = Math.max(150, Math.round(walkMs * seg.frac));
    await page.keyboard.down(seg.key);
    if (!didLookBurst && box) {
      didLookBurst = true;
      const cx = box.x + box.width * 0.5;
      const cy = box.y + box.height * 0.5;
      await page.mouse.move(cx, cy);
      await page.mouse.down();
      for (let i = 1; i <= 8; i++) {
        await page.mouse.move(cx + i * 18, cy - i * 3);
        await new Promise((r) => setTimeout(r, 25));
      }
      await page.mouse.up();
      const rem = dur - 220;
      if (rem > 0) await new Promise((r) => setTimeout(r, rem));
    } else {
      await new Promise((r) => setTimeout(r, dur));
    }
    await page.keyboard.up(seg.key);
  }
}

/** Runs one full Flagship Period Room scripted walk + still-recovery measurement. */
export async function measureFlagshipWalk(browser, port, opts, env) {
  const page = await browser.newPage({
    viewport: { width: WALK_VIEWPORT.width, height: WALK_VIEWPORT.height },
    deviceScaleFactor: WALK_VIEWPORT.dpr,
  });
  const slowMs = opts.slowDemo === "flagship-room" ? opts.slowMs : 0;
  await page.addInitScript(buildWalkProbeInitScript({ slowMs }));

  const query = opts.walkQuery
    ? (opts.walkQuery.startsWith("?") || opts.walkQuery.startsWith("#") ? opts.walkQuery : `?${opts.walkQuery}`)
    : "";
  const url = `http://127.0.0.1:${port}/site/demos/flagship-room/index.html${query}`;
  const loadTimeout = Math.max(opts.timeoutMs, 60_000);

  try {
    const navT0 = Date.now();
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: loadTimeout });
    await page.waitForFunction(() => document.body?.dataset?.ready === "true", {
      timeout: loadTimeout,
    });
    const wallReadyMs = Date.now() - navT0;

    const initialInfo = await page.evaluate(async () => {
      const ds = document.body?.dataset ?? {};
      let gpuAdapterDesc = "";
      let isFallback = false;
      try {
        const ad = await navigator.gpu?.requestAdapter?.({ powerPreference: "high-performance" });
        const info = ad?.info;
        if (info) {
          isFallback = Boolean(info.isFallbackAdapter);
          gpuAdapterDesc = [info.vendor, info.architecture, info.device, info.description]
            .filter(Boolean)
            .join(" / ");
        }
      } catch {
        // Ignore if navigator.gpu is unavailable.
      }
      const marks = window.__flagshipWalkProbe?.readLoadMarks?.() ?? {};
      return {
        renderer: ds.renderer || "unknown",
        rendererLabel: ds.rendererLabel || "",
        rendererDetail: ds.rendererDetail || gpuAdapterDesc || "unknown",
        isFallback,
        marks,
      };
    });

    const software = isSoftwareAdapterDescription(
      initialInfo.rendererDetail,
      initialInfo.rendererLabel,
      initialInfo.isFallback,
    );
    const adapter = {
      renderer: initialInfo.renderer,
      description: initialInfo.rendererDetail,
      software,
      machine: env.machine,
      browser: env.browser,
    };

    if (software && !opts.allowSoftwareWalk) {
      throw new Error(
        `Refusing to report flagship walk usability numbers from software adapter (${adapter.description}); run on hardware GPU (Chrome + WebGPU) or pass --allow-software-walk for diagnostic verification.`,
      );
    }

    // Turn the curtain breeze on per the scorecard specification.
    const breezePressed = await page.locator("#breeze-toggle").getAttribute("aria-pressed");
    if (breezePressed !== "true") {
      await page.click("#breeze-toggle");
    }

    await page.evaluate(() => window.__flagshipWalkProbe?.startWalk?.());
    await performScriptedWalk(page, Math.round(opts.walkSeconds * 1000));
    const walkResult = await page.evaluate(() => {
      const rec = window.__flagshipWalkProbe?.stopWalk?.() ?? { intervals: [], rungs: [] };
      const frameText = document.getElementById("r-frame")?.textContent ?? "";
      const scaleText = document.getElementById("r-scale")?.textContent ?? "";
      const qualityRung = document.body?.dataset?.qualityRung ?? "full";
      return {
        intervals: rec.intervals,
        rungs: rec.rungs,
        frameText,
        scaleText,
        qualityRung,
      };
    });

    // Release walk keys and observe still-camera governor recovery (~2 s).
    const stillWaitMs = Math.min(2000, Math.max(500, Math.round(opts.walkSeconds * 400)));
    await new Promise((r) => setTimeout(r, stillWaitMs));
    const stillInfo = await page.evaluate(() => ({
      qualityRung: document.body?.dataset?.qualityRung ?? "full",
      useProbeGi: document.body?.dataset?.useProbeGi === "true",
      indirectText: document.getElementById("r-indirect")?.textContent ?? "",
    }));

    const intervalStats = summarizeSamples(walkResult.intervals);
    const walkFps = intervalStats.p50 > 0 ? 1000 / intervalStats.p50 : 0;
    const pageFrameMs = parseFrameReadoutMs(walkResult.frameText);
    const firstPictureMs = initialInfo.marks?.firstPictureMs ?? wallReadyMs;
    const readyMs = initialInfo.marks?.readyMs ?? wallReadyMs;

    return {
      adapter,
      config: {
        viewport: { ...WALK_VIEWPORT },
        walkSeconds: opts.walkSeconds,
        breezeOn: true,
        query: opts.walkQuery || "",
      },
      load: {
        timeToFirstPictureMs: firstPictureMs,
        timeToFirstPictureS: firstPictureMs / 1000,
        timeToReadyMs: readyMs,
        timeToReadyS: readyMs / 1000,
      },
      usability: {
        walkFrameP50Ms: intervalStats.p50,
        walkFrameP95Ms: intervalStats.p95,
        walkFrameP99Ms: intervalStats.p99,
        maxHitchMs: intervalStats.max,
        walkFps,
        pageFrameMs: pageFrameMs ?? intervalStats.p50,
        sampleCount: intervalStats.count,
        governorPeakRung: selectPeakQualityRung([...walkResult.rungs, walkResult.qualityRung]),
        governorStillRung: stillInfo.qualityRung,
        rtGiRestoredWhenStill: !stillInfo.useProbeGi,
      },
    };
  } finally {
    await page.close();
  }
}
