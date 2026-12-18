// Headless Chromium WebGPU harness for correctness verification (zero npm deps).
//
// Starts an ephemeral localhost HTTP server (required because WebGPU's
// `navigator.gpu` is gated on a secure context: `https://` or `http://127.0.0.1`),
// launches headless Chromium via Playwright or direct CDP with Dawn + Vulkan
// SwiftShader fallback enabled, serves static files/buffers to the page, and
// returns structured results + adapter metadata.
//
// IMPORTANT: On machines without a hardware GPU, Dawn falls back to SwiftShader
// (`adapter.info.isFallbackAdapter === true`). Use this harness ONLY for shader
// correctness / FLIP verification, never for hardware speed claims.

import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import {
  findChromeBinary,
  loadPlaywright,
  removeProfileDir,
  terminateChildProcess,
} from "../shader-parity/webgl2-harness.js";
import { withChromiumLock } from "../browser-bench/chromium-lock.js";

/** Chromium flags enabling headless WebGPU (Dawn + Vulkan SwiftShader + ANGLE compositor). */
export const WEBGPU_HEADLESS_ARGS = Object.freeze([
  "--enable-unsafe-webgpu",
  "--use-gl=angle",
  "--use-angle=swiftshader",
  "--enable-unsafe-swiftshader",
  "--use-vulkan=swiftshader",
  "--enable-features=Vulkan",
  "--ignore-gpu-blocklist",
  "--no-sandbox",
  "--disable-gpu-sandbox",
]);

/**
 * Starts a local `127.0.0.1` HTTP server exposing a static route map
 * (`route -> { contentType, body }`) so the headless browser loads binary
 * scenes and WGSL shaders directly over `fetch()` on a secure origin.
 */
export async function startStaticRouteServer(routes) {
  const server = http.createServer((req, res) => {
    const urlPath = (req.url || "/").split("?")[0];
    const entry = routes[urlPath];
    if (!entry) {
      res.writeHead(404, { "Content-Type": "text/plain" });
      res.end(`Not found: ${urlPath}`);
      return;
    }
    const body = typeof entry.body === "function" ? entry.body() : entry.body;
    res.writeHead(200, {
      "Content-Type": entry.contentType || "application/octet-stream",
      "Cache-Control": "no-store",
    });
    res.end(body);
  });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  const addr = server.address();
  return {
    port: addr.port,
    origin: `http://127.0.0.1:${addr.port}`,
    close: () => new Promise((resolve) => server.close(resolve)),
  };
}

function waitForDevToolsPort(child, timeoutMs) {
  return new Promise((resolve, reject) => {
    let stderrBuf = "";
    const timer = setTimeout(() => {
      cleanup();
      reject(new Error(`Timed out waiting for Chrome DevTools after ${timeoutMs}ms:\n${stderrBuf}`));
    }, timeoutMs);
    function cleanup() {
      clearTimeout(timer);
      child.stderr?.off("data", onData);
      child.off("exit", onExit);
      child.off("error", onError);
    }
    function onData(chunk) {
      stderrBuf += chunk.toString("utf8");
      const m = stderrBuf.match(/DevTools listening on (ws:\/\/[^\s]+)/);
      if (m) {
        cleanup();
        resolve(new URL(m[1]).port);
      }
    }
    function onExit(code, signal) {
      cleanup();
      reject(new Error(`Chrome exited early (code=${code}, signal=${signal}):\n${stderrBuf}`));
    }
    function onError(err) {
      cleanup();
      reject(err);
    }
    child.stderr.on("data", onData);
    child.on("exit", onExit);
    child.on("error", onError);
  });
}

/**
 * Picks the DevTools page target that has finished navigating to `urlPrefix`.
 * Chrome lists the tab while it is still on about:blank; evaluating there
 * leaves root-relative imports such as `/js/webgpu-photo.js` with no origin
 * to resolve against, so a target only counts once its URL is on the served
 * origin. Returns its WebSocket URL, or null when none is ready yet.
 */
export function pickPageTarget(list, urlPrefix) {
  const page = list.find(
    (t) =>
      t.type === "page" &&
      t.webSocketDebuggerUrl &&
      (!urlPrefix || String(t.url || "").startsWith(urlPrefix)),
  );
  return page ? page.webSocketDebuggerUrl : null;
}

async function resolvePageWs(port, timeoutMs, urlPrefix) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/json/list`);
      if (res.ok) {
        const wsUrl = pickPageTarget(await res.json(), urlPrefix);
        if (wsUrl) return wsUrl;
      }
    } catch {
      // DevTools starting up.
    }
    await new Promise((r) => setTimeout(r, 25));
  }
  throw new Error(`Timed out resolving Chrome page WebSocket on port ${port}`);
}

function sendCdp(wsUrl, method, params, timeoutMs) {
  return new Promise((resolve, reject) => {
    const ws = new globalThis.WebSocket(wsUrl);
    const timer = setTimeout(() => {
      try { ws.close(); } catch { /* ignore */ }
      reject(new Error(`CDP ${method} timed out after ${timeoutMs}ms`));
    }, timeoutMs);
    function finish(fn, val) {
      clearTimeout(timer);
      try { ws.close(); } catch { /* ignore */ }
      fn(val);
    }
    ws.addEventListener("open", () => {
      ws.send(JSON.stringify({ id: 1, method, params }));
    });
    ws.addEventListener("message", (ev) => {
      const msg = JSON.parse(typeof ev.data === "string" ? ev.data : String(ev.data));
      if (msg.id !== 1) return;
      if (msg.error) {
        finish(reject, new Error(`CDP error ${msg.error.code}: ${msg.error.message}`));
        return;
      }
      if (msg.result?.exceptionDetails) {
        const ex = msg.result.exceptionDetails;
        finish(reject, new Error(`Page exception: ${ex.exception?.description || ex.text}`));
        return;
      }
      finish(resolve, msg.result);
    });
    ws.addEventListener("error", (ev) => {
      finish(reject, new Error(`CDP WebSocket error: ${ev?.message || "connection failed"}`));
    });
  });
}

/** Builds headless Chrome CLI flags for direct CDP with WebGPU (Dawn + SwiftShader). */
export function buildWebGpuCdpChromeArgs(chromePath, userDataDir, originUrl) {
  const headlessFlag = path.basename(chromePath).includes("headless_shell")
    ? "--headless"
    : "--headless=new";
  return [
    headlessFlag,
    ...WEBGPU_HEADLESS_ARGS,
    "--remote-debugging-port=0",
    "--disable-background-networking",
    "--disable-extensions",
    "--no-first-run",
    `--user-data-dir=${userDataDir}`,
    `${originUrl}/`,
  ];
}

/** Evaluates `pageFn(arg)` on `originUrl` using a Playwright Chromium browser with WebGPU enabled. */
export async function evaluateWebGpuWithPlaywright(pw, originUrl, pageFn, arg, timeoutMs) {
  return withChromiumLock("shared", async () => {
    const browser = await pw.chromium.launch({
      headless: true,
      args: [...WEBGPU_HEADLESS_ARGS],
    });
    try {
      const page = await browser.newPage();
      page.setDefaultTimeout(timeoutMs);
      await page.goto(`${originUrl}/`);
      return await page.evaluate(pageFn, arg);
    } finally {
      await browser.close();
    }
  });
}

/**
 * Waits until the page's own document is on `originUrl` and parsed. DevTools
 * can report the new URL while the about:blank document is still the one that
 * evaluates, so the page is asked directly rather than trusting /json/list.
 */
async function waitForPageOrigin(wsUrl, originUrl, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  const probe = `location.origin === ${JSON.stringify(originUrl)} && document.readyState !== "loading"`;
  while (Date.now() < deadline) {
    try {
      const res = await sendCdp(
        wsUrl,
        "Runtime.evaluate",
        { expression: probe, returnByValue: true },
        Math.max(1, deadline - Date.now()),
      );
      if (res?.result?.value === true) return;
    } catch {
      // Context torn down mid-navigation; ask again.
    }
    await new Promise((r) => setTimeout(r, 25));
  }
  throw new Error(`Timed out waiting for the page to load ${originUrl}`);
}

/** Evaluates `pageFn(arg)` on `originUrl` via direct Chrome DevTools Protocol (CDP). */
export async function evaluateWebGpuWithCdp(chromePath, originUrl, pageFn, arg, timeoutMs) {
  const userDataDir = fs.mkdtempSync(path.join(os.tmpdir(), "simbiguity-wgpu-"));
  const child = spawn(
    chromePath,
    buildWebGpuCdpChromeArgs(chromePath, userDataDir, originUrl),
    { stdio: ["ignore", "ignore", "pipe"], detached: true },
  );
  try {
    const port = await waitForDevToolsPort(child, timeoutMs);
    const wsUrl = await resolvePageWs(port, timeoutMs, originUrl);
    await waitForPageOrigin(wsUrl, originUrl, timeoutMs);
    const expr = `(${pageFn.toString()})(${JSON.stringify(arg)})`;
    const res = await sendCdp(
      wsUrl,
      "Runtime.evaluate",
      { expression: expr, returnByValue: true, awaitPromise: true },
      timeoutMs,
    );
    return res?.result?.value;
  } finally {
    await terminateChildProcess(child);
    removeProfileDir(userDataDir);
  }
}

const HEAVY_EXCL_LOCK = path.join(os.tmpdir(), "simbiguity-heavy-chromium.excl.lock");
const HEAVY_SHARED_DIR = path.join(os.tmpdir(), "simbiguity-heavy-chromium.shared");

export async function acquireHeavyBrowserLock({ exclusive = false, maxWaitMs = 90_000, staleMs = 180_000 } = {}) {
  const deadline = Date.now() + maxWaitMs;
  if (exclusive) {
    let ownsExcl = false;
    while (!ownsExcl && Date.now() < deadline) {
      try {
        fs.mkdirSync(HEAVY_EXCL_LOCK);
        ownsExcl = true;
      } catch {
        try {
          if (Date.now() - fs.statSync(HEAVY_EXCL_LOCK).mtimeMs > staleMs) fs.rmdirSync(HEAVY_EXCL_LOCK);
        } catch { /* cleared */ }
        await new Promise((r) => setTimeout(r, 150));
      }
    }
    while (Date.now() < deadline) {
      let live = 0;
      try {
        const now = Date.now();
        for (const name of fs.readdirSync(HEAVY_SHARED_DIR)) {
          const p = path.join(HEAVY_SHARED_DIR, name);
          try {
            if (now - fs.statSync(p).mtimeMs > staleMs) fs.unlinkSync(p);
            else live += 1;
          } catch { /* removed */ }
        }
      } catch { /* dir absent */ }
      if (live === 0) break;
      await new Promise((r) => setTimeout(r, 150));
    }
    return () => {
      if (ownsExcl) {
        try { fs.rmdirSync(HEAVY_EXCL_LOCK); } catch { /* ignore */ }
      }
    };
  }
  while (Date.now() < deadline) {
    try {
      const stat = fs.statSync(HEAVY_EXCL_LOCK);
      if (Date.now() - stat.mtimeMs > staleMs) {
        try { fs.rmdirSync(HEAVY_EXCL_LOCK); } catch { /* ignore */ }
        break;
      }
      await new Promise((r) => setTimeout(r, 150));
    } catch {
      break;
    }
  }
  fs.mkdirSync(HEAVY_SHARED_DIR, { recursive: true });
  const token = path.join(HEAVY_SHARED_DIR, `${process.pid}-${Date.now()}-${Math.random().toString(36).slice(2)}`);
  try { fs.writeFileSync(token, ""); } catch { /* ignore */ }
  return () => {
    try { fs.unlinkSync(token); } catch { /* ignore */ }
  };
}

/**
 * Evaluates `pageFn(arg)` on a secure localhost origin inside headless Chromium
 * with WebGPU enabled. Serves `routes` from the same origin so `pageFn` can
 * `fetch("/scene.bin")` and `fetch("/pathtrace.wgsl")` without JSON bloat.
 */
export async function runInWebGPUBrowser(
  pageFn,
  arg,
  {
    repoRoot = process.cwd(),
    routes = {},
    timeoutMs = 120_000,
    preferCdp = false,
  } = {},
) {
  const releaseLock = await acquireHeavyBrowserLock();
  const allRoutes = {
    "/": {
      contentType: "text/html; charset=utf-8",
      body: "<!doctype html><html><body>webgpu-harness</body></html>",
    },
    ...routes,
  };
  const srv = await startStaticRouteServer(allRoutes);
  try {
    const pw = preferCdp ? null : loadPlaywright(repoRoot);
    if (pw) {
      const value = await evaluateWebGpuWithPlaywright(pw, srv.origin, pageFn, arg, timeoutMs);
      return { available: true, backend: "playwright", value };
    }

    const chromePath = findChromeBinary();
    if (!chromePath) {
      return { available: false, reason: "Neither Playwright nor Chrome/Chromium found" };
    }
    const value = await evaluateWebGpuWithCdp(chromePath, srv.origin, pageFn, arg, timeoutMs);
    return { available: true, backend: "cdp", value };
  } finally {
    await srv.close();
    releaseLock();
  }
}
