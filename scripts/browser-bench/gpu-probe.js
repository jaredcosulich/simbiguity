#!/usr/bin/env node
// Real-GPU adapter probe for CI runners (milestone 0).
//
// Launches Chrome the same way `launchRealGpuBrowser` does, opens `about:blank`,
// queries `navigator.gpu.requestAdapter()` and WebGL2 `UNMASKED_RENDERER_WEBGL`,
// classifies the runner as `hardware`, `webgl-only`, or `software`, and writes
// `gpu-probe.json` when `--out <path>` is passed.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createRequire } from "node:module";

import { withChromiumLock } from "./chromium-lock.js";
import { isSoftwareAdapterDescription } from "./scorecard.js";
import { WALK_VIEWPORT, launchRealGpuBrowser } from "./walk.js";

function loadPlaywright() {
  const require = createRequire(import.meta.url);
  for (const id of ["playwright", "/usr/lib/node_modules/playwright"]) {
    try {
      return require(id);
    } catch {
      // Try next candidate path.
    }
  }
  throw new Error(
    "playwright package not found (tried 'playwright' and '/usr/lib/node_modules/playwright')",
  );
}

function joinAdapterFields(info) {
  if (!info || typeof info !== "object") return "";
  return [info.vendor, info.architecture, info.device, info.description]
    .filter((v) => typeof v === "string" && v.trim().length > 0)
    .join(" / ");
}

function hasWebGpuAdapter(webgpu) {
  if (!webgpu || typeof webgpu !== "object") return false;
  if (webgpu.available === false) return false;
  if (webgpu.available === true) return true;
  return Boolean(
    webgpu.vendor ||
      webgpu.architecture ||
      webgpu.device ||
      webgpu.description ||
      webgpu.isFallbackAdapter === true ||
      webgpu.isFallbackAdapter === false,
  );
}

function webglRendererText(webgl2) {
  if (!webgl2 || typeof webgl2 !== "object") return "";
  if (webgl2.available === false) return "";
  return String(webgl2.unmaskedRenderer || webgl2.renderer || "").trim();
}

/**
 * Classifies a `probeGpu` result as `"hardware"`, `"webgl-only"`, or `"software"`.
 * Reuses `isSoftwareAdapterDescription` from `scorecard.js`.
 */
export function classifyGpuProbe(probe) {
  const webgpu = probe?.webgpu ?? null;
  const webgl2 = probe?.webgl2 ?? null;

  if (hasWebGpuAdapter(webgpu)) {
    const desc = joinAdapterFields(webgpu);
    const isFallback = Boolean(webgpu.isFallbackAdapter);
    if (!isFallback && !isSoftwareAdapterDescription(desc, "", false)) {
      return "hardware";
    }
  }

  const glRenderer = webglRendererText(webgl2);
  if (glRenderer && !isSoftwareAdapterDescription(glRenderer, "", false)) {
    return "webgl-only";
  }

  return "software";
}

/** Formats a concise human-readable label for a GPU probe and its classification. */
export function formatGpuProbeLabel(probe, mode = classifyGpuProbe(probe)) {
  const webgpu = probe?.webgpu ?? null;
  const webgl2 = probe?.webgl2 ?? null;
  const wgDesc =
    (webgpu?.description && String(webgpu.description).trim()) ||
    joinAdapterFields(webgpu);
  const glDesc = webglRendererText(webgl2);

  if (mode === "hardware") {
    const name = wgDesc || "Hardware WebGPU";
    return `${name}, hardware`;
  }
  if (mode === "webgl-only") {
    const name = glDesc || "Hardware WebGL2";
    return `${name}, webgl-only (no WebGPU adapter)`;
  }
  const name = wgDesc || glDesc || "No hardware GPU";
  return `${name}, software / not comparable`;
}

/**
 * Opens `about:blank` in `browser`, reads `navigator.gpu.requestAdapter()` info
 * and WebGL2 `UNMASKED_RENDERER_WEBGL`, and returns `{ webgpu, webgl2 }`.
 */
export async function probeGpu(browser) {
  const page = await browser.newPage({
    viewport: { width: WALK_VIEWPORT.width, height: WALK_VIEWPORT.height },
    deviceScaleFactor: WALK_VIEWPORT.dpr,
  });
  try {
    await page.goto("about:blank");
    return await page.evaluate(async () => {
      let webgpu = null;
      try {
        if (navigator.gpu && typeof navigator.gpu.requestAdapter === "function") {
          const adapter = await navigator.gpu.requestAdapter({
            powerPreference: "high-performance",
          });
          if (adapter) {
            let info = adapter.info || null;
            if (!info && typeof adapter.requestAdapterInfo === "function") {
              try {
                info = await adapter.requestAdapterInfo();
              } catch {
                info = null;
              }
            }
            webgpu = {
              available: true,
              vendor: String(info?.vendor || ""),
              architecture: String(info?.architecture || ""),
              device: String(info?.device || ""),
              description: String(info?.description || ""),
              isFallbackAdapter: Boolean(
                info?.isFallbackAdapter ?? adapter.isFallbackAdapter ?? false,
              ),
            };
          }
        }
      } catch (err) {
        webgpu = {
          available: false,
          error: String(err?.message || err),
        };
      }

      let webgl2 = null;
      try {
        const canvas = document.createElement("canvas");
        const gl = canvas.getContext("webgl2");
        if (gl) {
          const dbg = gl.getExtension("WEBGL_debug_renderer_info");
          const unmaskedRenderer = dbg
            ? String(gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL) || "")
            : "";
          const unmaskedVendor = dbg
            ? String(gl.getParameter(dbg.UNMASKED_VENDOR_WEBGL) || "")
            : "";
          webgl2 = {
            available: true,
            renderer: String(gl.getParameter(gl.RENDERER) || ""),
            vendor: String(gl.getParameter(gl.VENDOR) || ""),
            unmaskedRenderer,
            unmaskedVendor,
          };
        }
      } catch (err) {
        webgl2 = {
          available: false,
          error: String(err?.message || err),
        };
      }

      return { webgpu, webgl2 };
    });
  } finally {
    await page.close();
  }
}

/** Parses CLI flags for `scripts/browser-bench/gpu-probe.js`. */
export function parseGpuProbeArgs(argv) {
  const opts = {
    out: null,
    headed: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    switch (arg) {
      case "--out":
        opts.out = argv[++i];
        if (!opts.out) throw new Error("--out requires a file path");
        break;
      case "--headed":
        opts.headed = true;
        break;
      default:
        throw new Error(`unknown argument "${arg}"`);
    }
  }
  return opts;
}

/** Launches Chrome, runs `probeGpu`, classifies the runner, and optionally writes JSON. */
export async function runGpuProbeCli(
  argv,
  rootDir = process.cwd(),
  { loadPlaywrightFn = loadPlaywright } = {},
) {
  const opts = parseGpuProbeArgs(argv);
  const { probe, browserVersion } = await withChromiumLock("exclusive", async () => {
    const { chromium } = loadPlaywrightFn();
    const browser = await launchRealGpuBrowser(chromium, { headed: opts.headed });
    try {
      const result = await probeGpu(browser);
      return { probe: result, browserVersion: `Chrome ${browser.version()}` };
    } finally {
      await browser.close();
    }
  });

  const mode = classifyGpuProbe(probe);
  const label = formatGpuProbeLabel(probe, mode);
  const payload = {
    schemaVersion: 1,
    recordedAt: new Date().toISOString(),
    mode,
    label,
    machine: `${os.type()} ${os.arch()}`,
    browser: browserVersion,
    webgpu: probe.webgpu,
    webgl2: probe.webgl2,
  };

  if (opts.out) {
    const outPath = path.resolve(rootDir, opts.out);
    fs.mkdirSync(path.dirname(outPath), { recursive: true });
    fs.writeFileSync(outPath, `${JSON.stringify(payload, null, 2)}\n`);
  }

  return payload;
}

const isEntrypoint =
  process.argv[1] &&
  path.resolve(process.argv[1]) === path.resolve(new URL(import.meta.url).pathname);
if (isEntrypoint) {
  runGpuProbeCli(process.argv.slice(2))
    .then((payload) => {
      process.stdout.write(`${payload.mode}\n`);
    })
    .catch((err) => {
      console.error(err?.message ?? err);
      process.exit(1);
    });
}
