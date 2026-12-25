// latency.js — real-GPU input-to-screen latency benchmark for walkable demos
// (`walk` and `flagship-room`). Dispatches 40 seeded-jitter discrete inputs
// (20 KeyW taps + 20 short pointer drags) at 1440×900 @ DPR 2, reads
// `window.__inputLatency.stats()`, and optionally verifies against a CDP
// screencast pixel-change ground truth (`--latency-truth`).

import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { withChromiumLock } from "./chromium-lock.js";
import {
  DEFAULT_LATENCY_SEED,
  LATENCY_TARGETS,
  NOMINAL_VSYNC_MS,
  alignScreencastTimestampMs,
  buildInputLatencyReport,
  centerCropDiff,
  createLatencySchedule,
  detectFirstChangedFrame,
  nextXorshift32,
  roundLatency,
} from "./latency-math.js";
import { decodePngRgba } from "./png-decode.js";
import { isSoftwareAdapterDescription } from "./scorecard.js";
import { startStaticServer } from "./server.js";
import { summarizeSamples } from "./stats.js";
import { WALK_VIEWPORT, launchRealGpuBrowser } from "./walk.js";
import { readHeadCommit } from "./walk-runner.js";

export {
  DEFAULT_LATENCY_SEED,
  LATENCY_TARGETS,
  NOMINAL_VSYNC_MS,
  alignScreencastTimestampMs,
  buildInputLatencyReport,
  centerCropDiff,
  createLatencySchedule,
  detectFirstChangedFrame,
  nextXorshift32,
  roundLatency,
};

async function readPageAdapterInfo(page) {
  return page.evaluate(async () => {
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
    return {
      renderer: ds.renderer || "unknown",
      rendererLabel: ds.rendererLabel || "",
      rendererDetail: ds.rendererDetail || gpuAdapterDesc || "unknown",
      isFallback,
    };
  });
}

async function dispatchScheduledInput(cdp, page, box, step) {
  const inputPageMs = await page.evaluate(() => performance.now());
  if (step.kind === "key") {
    await cdp.send("Input.dispatchKeyEvent", {
      type: "keyDown",
      code: step.code,
      key: step.key,
      windowsVirtualKeyCode: 87,
      nativeVirtualKeyCode: 87,
    });
    await new Promise((r) => setTimeout(r, step.holdMs));
    await cdp.send("Input.dispatchKeyEvent", {
      type: "keyUp",
      code: step.code,
      key: step.key,
      windowsVirtualKeyCode: 87,
      nativeVirtualKeyCode: 87,
    });
  } else if (box) {
    const cx = box.x + box.width * 0.5;
    const cy = box.y + box.height * 0.5;
    await cdp.send("Input.dispatchMouseEvent", {
      type: "mousePressed",
      x: cx,
      y: cy,
      button: "left",
      buttons: 1,
      clickCount: 1,
    });
    for (let s = 1; s <= step.steps; s += 1) {
      const frac = s / step.steps;
      await cdp.send("Input.dispatchMouseEvent", {
        type: "mouseMoved",
        x: cx + step.dx * frac,
        y: cy + step.dy * frac,
        button: "left",
        buttons: 1,
      });
    }
    await cdp.send("Input.dispatchMouseEvent", {
      type: "mouseReleased",
      x: cx + step.dx,
      y: cy + step.dy,
      button: "left",
      buttons: 0,
      clickCount: 1,
    });
  }
  return inputPageMs;
}

/**
 * Measures input-to-screen latency for one walkable demo (`walk` or
 * `flagship-room`) on a real GPU browser at 1440×900 @ DPR 2.
 */
export async function measureInputLatency(browser, port, demo, opts = {}) {
  const page = await browser.newPage({
    viewport: { width: WALK_VIEWPORT.width, height: WALK_VIEWPORT.height },
    deviceScaleFactor: WALK_VIEWPORT.dpr,
  });
  const query = opts.query
    ? (opts.query.startsWith("?") || opts.query.startsWith("#") ? opts.query : `?${opts.query}`)
    : "";
  const url = `http://127.0.0.1:${port}/site/demos/${demo}/index.html${query}`;
  const loadTimeout = Math.max(opts.timeoutMs ?? 60_000, 60_000);

  const cdp = await page.context().newCDPSession(page);
  const rawScreencastFrames = [];
  let screencastActive = false;

  try {
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: loadTimeout });
    await page.waitForFunction(() => document.body?.dataset?.ready === "true", {
      timeout: loadTimeout,
    });

    const adapterInfo = await readPageAdapterInfo(page);
    const software = isSoftwareAdapterDescription(
      adapterInfo.rendererDetail,
      adapterInfo.rendererLabel,
      adapterInfo.isFallback,
    );
    const adapter = {
      renderer: adapterInfo.renderer,
      description: adapterInfo.rendererDetail,
      software,
      machine: opts.machine ?? `${os.type()} ${os.arch()}`,
      browser: opts.browser ?? `Chrome ${browser.version()}`,
    };
    if (software && !opts.allowSoftware) {
      throw new Error(
        `Refusing to report input-to-screen latency from software adapter (${adapter.description}); run on a hardware GPU (Chrome + WebGPU) or pass --allow-software-walk for diagnostic checks.`,
      );
    }

    const canvas = page.locator("#view");
    const box = await canvas.boundingBox();
    await page.evaluate(() => {
      document.getElementById("view")?.focus?.();
      window.__inputLatency?.reset?.();
    });
    await new Promise((r) => setTimeout(r, 100));

    const timeOriginMs = await page.evaluate(() => performance.timeOrigin);
    if (opts.latencyTruth) {
      cdp.on("Page.screencastFrame", async (ev) => {
        const ts = ev.metadata?.timestamp;
        if (typeof ts === "number" && ev.data) {
          rawScreencastFrames.push({ timestampSec: ts, data: ev.data });
        }
        try {
          await cdp.send("Page.screencastFrameAck", { sessionId: ev.sessionId });
        } catch {
          // Ignore ack errors after screencast stop.
        }
      });
      await cdp.send("Page.startScreencast", { format: "png", everyNthFrame: 1 });
      screencastActive = true;
      await new Promise((r) => setTimeout(r, 120));
    }

    const schedule = createLatencySchedule({
      count: opts.count ?? 40,
      baseIntervalMs: opts.baseIntervalMs ?? 250,
      seed: opts.seed ?? DEFAULT_LATENCY_SEED,
    });
    const dispatched = [];
    for (const step of schedule) {
      await new Promise((r) => setTimeout(r, Math.max(0, Math.round(step.delayMs))));
      const inputPageMs = await dispatchScheduledInput(cdp, page, box, step);
      dispatched.push({ index: step.index, kind: step.kind, inputPageMs });
    }

    await new Promise((r) => setTimeout(r, 150));

    if (screencastActive) {
      await cdp.send("Page.stopScreencast").catch(() => {});
      screencastActive = false;
    }

    const probeStats = await page.evaluate(() => window.__inputLatency?.stats?.() ?? null);
    if (!probeStats) {
      throw new Error(`Demo "${demo}" did not expose window.__inputLatency.stats()`);
    }

    const targetP95Ms = LATENCY_TARGETS[demo]?.p95Ms ?? null;
    const refreshMs = probeStats.refreshMs || 1000 / 60;
    const entry = {
      demo,
      count: probeStats.count,
      p50Ms: roundLatency(probeStats.p50, 2),
      p95Ms: roundLatency(probeStats.p95, 2),
      p99Ms: roundLatency(probeStats.p99, 2),
      maxMs: roundLatency(probeStats.max, 2),
      refreshMs: roundLatency(refreshMs, 2),
      targetP95Ms,
      byKind: probeStats.byKind ?? {},
      adapter,
    };

    if (opts.latencyTruth) {
      const decodedFrames = rawScreencastFrames
        .map((f) => {
          try {
            const img = decodePngRgba(Buffer.from(f.data, "base64"));
            return { timestampSec: f.timestampSec, ...img };
          } catch {
            return null;
          }
        })
        .filter(Boolean);
      const truthLatencies = [];
      for (const item of dispatched) {
        const hit = detectFirstChangedFrame(decodedFrames, item.inputPageMs, timeOriginMs);
        if (hit) truthLatencies.push(hit.latencyMs);
      }
      const truthStats = summarizeSamples(truthLatencies);
      entry.truthCount = truthStats.count;
      entry.truthP50Ms = truthStats.count > 0 ? roundLatency(truthStats.p50, 2) : null;
      entry.truthP95Ms = truthStats.count > 0 ? roundLatency(truthStats.p95, 2) : null;
      entry.truthMaxMs = truthStats.count > 0 ? roundLatency(truthStats.max, 2) : null;
      entry.truthMeanOffsetMs =
        entry.truthP50Ms !== null && entry.p50Ms !== null
          ? roundLatency(entry.truthP50Ms - entry.p50Ms, 2)
          : null;
    }

    return entry;
  } finally {
    if (screencastActive) {
      await cdp.send("Page.stopScreencast").catch(() => {});
    }
    await cdp.detach().catch(() => {});
    await page.close();
  }
}

/**
 * Runs the `--latency <demo,...>` benchmark under the exclusive Chromium lock
 * and writes `site/status/input-latency.json`.
 */
export async function runInputLatencyBench(
  opts,
  rootDir = process.cwd(),
  { loadPlaywright, measureLatency = null } = {},
) {
  const outPath = path.resolve(rootDir, opts.latencyOut || "site/status/input-latency.json");
  const demoSlugs = opts.latencyDemos?.length ? opts.latencyDemos : ["walk", "flagship-room"];

  const measuredEntries = measureLatency
    ? await measureLatency(opts, rootDir, demoSlugs)
    : await withChromiumLock("exclusive", async () => {
        const { chromium } = loadPlaywright();
        const { port, close } = await startStaticServer(rootDir);
        const browser = await launchRealGpuBrowser(chromium, { headed: opts.headed });
        const env = {
          browser: `Chrome ${browser.version()}`,
          machine: `${os.type()} ${os.arch()}`,
        };
        const out = {};
        try {
          for (const slug of demoSlugs) {
            out[slug] = await measureInputLatency(browser, port, slug, {
              timeoutMs: opts.timeoutMs,
              latencyTruth: Boolean(opts.latencyTruth),
              allowSoftware: Boolean(opts.allowSoftwareWalk),
              ...env,
            });
          }
          return out;
        } finally {
          await browser.close();
          await close();
        }
      });

  const firstEntry = Object.values(measuredEntries)[0] ?? null;
  const demos = {};
  for (const [slug, entry] of Object.entries(measuredEntries)) {
    const { adapter: _adapter, demo: _demo, ...rest } = entry;
    demos[slug] = rest;
  }
  const report = buildInputLatencyReport({
    commit: readHeadCommit(rootDir),
    adapter: firstEntry?.adapter ?? null,
    refreshMs: firstEntry?.refreshMs ?? 1000 / 60,
    demos,
  });

  fs.mkdirSync(path.dirname(outPath), { recursive: true });
  fs.writeFileSync(outPath, `${JSON.stringify(report, null, 2)}\n`);
  return report;
}
