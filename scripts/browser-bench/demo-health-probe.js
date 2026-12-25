// Browser probe, GPU adapter detection, canvas screenshot, interaction driver,
// and DOM readout collector for the real-GPU per-demo health sweep.

import { parseInteractionSpec } from "./demo-health-metrics.js";
import { isSoftwareAdapterDescription } from "./scorecard.js";
import { WALK_VIEWPORT } from "./walk.js";

/** Returns an init script that samples rAF intervals and WebGPU uncaptured errors. */
export function buildHealthProbeInitScript() {
  return `(() => {
    const state = {
      recording: false,
      lastTs: null,
      intervals: [],
      uncapturedErrors: [],
    };
    const origRaf = window.requestAnimationFrame.bind(window);
    function sampleRaf(ts) {
      if (state.recording) {
        if (state.lastTs !== null) {
          const dt = ts - state.lastTs;
          if (Number.isFinite(dt) && dt >= 0) state.intervals.push(dt);
        }
        state.lastTs = ts;
      }
      origRaf(sampleRaf);
    }
    origRaf(sampleRaf);

    if (typeof GPUDevice !== "undefined" && GPUDevice.prototype?.addEventListener) {
      const origRequestDevice = GPUAdapter.prototype?.requestDevice;
      if (typeof origRequestDevice === "function") {
        GPUAdapter.prototype.requestDevice = async function (...args) {
          const dev = await origRequestDevice.apply(this, args);
          try {
            dev.addEventListener("uncapturederror", (ev) => {
              state.uncapturedErrors.push(String(ev?.error?.message || "WebGPU uncapturederror"));
            });
          } catch {}
          return dev;
        };
      }
    }

    window.__demoHealthProbe = {
      start() {
        state.intervals = [];
        state.lastTs = null;
        state.recording = true;
      },
      stop() {
        state.recording = false;
        return {
          intervals: state.intervals.slice(),
          uncapturedErrorCount: state.uncapturedErrors.length,
          uncapturedErrorMessages: state.uncapturedErrors.slice(0, 8),
        };
      },
    };
  })();`;
}

/** Detects the active WebGPU or WebGL2 adapter on a Playwright browser instance. */
export async function detectGpuAdapter(browser, port, env) {
  const page = await browser.newPage({
    viewport: { width: WALK_VIEWPORT.width, height: WALK_VIEWPORT.height },
    deviceScaleFactor: WALK_VIEWPORT.dpr,
  });
  try {
    await page.goto(`http://127.0.0.1:${port}/site/index.html`, {
      waitUntil: "domcontentloaded",
      timeout: 15_000,
    });
    const info = await page.evaluate(async () => {
      let renderer = "webgl2";
      let description = "";
      let isFallback = false;
      try {
        const ad = await navigator.gpu?.requestAdapter?.({ powerPreference: "high-performance" });
        if (ad) {
          renderer = "webgpu";
          const ai = ad.info || {};
          isFallback = Boolean(ai.isFallbackAdapter);
          description = [ai.vendor, ai.architecture, ai.device, ai.description]
            .filter(Boolean)
            .join(" / ");
        }
      } catch {}
      if (!description) {
        try {
          const c = document.createElement("canvas");
          const gl = c.getContext("webgl2") || c.getContext("webgl");
          const dbg = gl?.getExtension("WEBGL_debug_renderer_info");
          if (dbg) {
            description = String(gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL) || "");
          }
        } catch {}
      }
      return { renderer, description: description || "unknown", isFallback };
    });
    const software = isSoftwareAdapterDescription(info.description, "", info.isFallback);
    return {
      renderer: info.renderer,
      description: info.description,
      software,
      machine: env.machine,
      browser: env.browser,
    };
  } finally {
    await page.close();
  }
}

/** Captures a PNG screenshot of the largest visible canvas or SVG on the page. */
export async function capturePrimaryVisualPng(page) {
  const target = await page.evaluate(() => {
    const candidates = [
      ...document.querySelectorAll("canvas"),
      ...document.querySelectorAll("svg"),
    ];
    let best = null;
    let bestArea = 0;
    for (let i = 0; i < candidates.length; i++) {
      const el = candidates[i];
      const r = el.getBoundingClientRect();
      const area = Math.max(0, r.width) * Math.max(0, r.height);
      if (area > bestArea) {
        bestArea = area;
        best = { tag: el.tagName.toLowerCase(), id: el.id || null, idx: i };
      }
    }
    return best;
  });
  try {
    if (target?.id) {
      const png = await page.locator(`#${CSS.escape(target.id)}`).first().screenshot({ type: "png" });
      if (png?.length) return png;
    }
    if (target) {
      const png = await page.locator(target.tag).first().screenshot({ type: "png" });
      if (png?.length) return png;
    }
    return await page.screenshot({ type: "png" });
  } catch {
    try {
      return await page.screenshot({ type: "png" });
    } catch {
      return null;
    }
  }
}

/** Drives a demo's declared main interaction (`orbit`, `walk`, `slider:<id>`, or `click:<selector>`). */
export async function driveDemoInteraction(page, interactionSpec, durationMs) {
  const spec = parseInteractionSpec(interactionSpec);
  const endAt = Date.now() + Math.max(250, durationMs);

  if (spec.type === "walk") {
    const keys = ["KeyW", "KeyD", "KeyS", "KeyA"];
    const segMs = Math.max(150, Math.floor(durationMs / keys.length));
    for (const key of keys) {
      await page.keyboard.down(key);
      await new Promise((r) => setTimeout(r, segMs));
      await page.keyboard.up(key);
    }
    return;
  }

  if (spec.type === "slider") {
    const steps = 12;
    const stepMs = Math.max(40, Math.floor(durationMs / steps));
    for (let i = 0; i < steps && Date.now() < endAt; i++) {
      const t = i / Math.max(1, steps - 1);
      await page.evaluate(
        ({ id, frac }) => {
          const el = document.getElementById(id);
          if (!el) return;
          const min = Number(el.min || 0);
          const max = Number(el.max || 100);
          const val = min + (max - min) * frac;
          el.value = String(val);
          el.dispatchEvent(new Event("input", { bubbles: true }));
          el.dispatchEvent(new Event("change", { bubbles: true }));
        },
        { id: spec.id, frac: t },
      );
      await new Promise((r) => setTimeout(r, stepMs));
    }
    return;
  }

  if (spec.type === "click") {
    const clicks = 6;
    const interval = Math.max(100, Math.floor(durationMs / clicks));
    for (let i = 0; i < clicks && Date.now() < endAt; i++) {
      try {
        await page.locator(spec.selector).first().click({ timeout: 400 });
      } catch {}
      await new Promise((r) => setTimeout(r, interval));
    }
    return;
  }

  const canvas = page.locator("canvas").first();
  const box = await canvas.boundingBox().catch(() => null);
  if (!box) {
    await new Promise((r) => setTimeout(r, durationMs));
    return;
  }
  const cx = box.x + box.width * 0.5;
  const cy = box.y + box.height * 0.5;
  const steps = 24;
  const stepMs = Math.max(25, Math.floor(durationMs / steps));
  await page.mouse.move(cx, cy);
  await page.mouse.down();
  for (let i = 1; i <= steps && Date.now() < endAt; i++) {
    const angle = (i / steps) * Math.PI * 2;
    const x = cx + Math.cos(angle) * Math.min(120, box.width * 0.25);
    const y = cy + Math.sin(angle) * Math.min(40, box.height * 0.15);
    await page.mouse.move(x, y);
    await new Promise((r) => setTimeout(r, stepMs));
  }
  await page.mouse.up();
}

/** Collects readout DOM entries plus pacer and frame/step readout text from a demo page. */
export async function collectDomReadouts(page) {
  return page.evaluate(() => {
    const entries = [];
    const selectors = [
      "[id^='r-']",
      "[id^='stat-']",
      "[id^='val-']",
      "[id*='readout']",
      "output",
      ".readout",
      ".readouts",
      ".stat",
      ".stats",
      "dd",
      "td",
      "pre",
    ];
    const seenEls = new Set();
    for (const sel of selectors) {
      for (const el of document.querySelectorAll(sel)) {
        if (seenEls.has(el)) continue;
        seenEls.add(el);
        const label = el.id ? `#${el.id}` : sel;
        const txt = (el.textContent || "").trim();
        if (txt) entries.push({ selector: label, text: txt });
      }
    }
    const bodyText = (document.body?.innerText || "").trim();
    if (bodyText.includes("[object Object]") || /\bNaN\b/.test(bodyText)) {
      entries.push({ selector: "body", text: bodyText.slice(0, 4000) });
    }
    const pacer = window.__pacer?.stats?.() ?? null;
    const frameText = document.getElementById("r-frame")?.textContent ?? "";
    const stepText =
      document.getElementById("r-step")?.textContent ??
      document.getElementById("r-solve")?.textContent ??
      "";
    return { entries, pacer, frameText, stepText };
  });
}
