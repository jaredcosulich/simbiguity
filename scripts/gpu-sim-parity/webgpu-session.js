// scripts/gpu-sim-parity/webgpu-session.js — Multi-evaluation headless Chromium
// WebGPU session runner (Playwright or direct CDP fallback) sharing one page
// and GPU device across sequential stages under a configurable Chromium lock.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";

import { withChromiumLock } from "../browser-bench/chromium-lock.js";
import {
  findChromeBinary,
  loadPlaywright,
  removeProfileDir,
  terminateChildProcess,
} from "../shader-parity/webgl2-harness.js";
import {
  WEBGPU_HEADLESS_ARGS,
  buildWebGpuCdpChromeArgs,
  pickPageTarget,
  startStaticRouteServer,
} from "../webgpu-prototype/webgpu-harness.js";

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

/** Runs a multi-evaluation WebGPU session on `originUrl` via Playwright Chromium. */
export async function runPlaywrightWebGpuSession(
  pw,
  originUrl,
  sessionFn,
  { timeoutMs = 120_000, lockMode = "shared" } = {},
) {
  return withChromiumLock(lockMode, async () => {
    const browser = await pw.chromium.launch({
      headless: true,
      args: [...WEBGPU_HEADLESS_ARGS],
    });
    try {
      const page = await browser.newPage();
      page.setDefaultTimeout(timeoutMs);
      await page.goto(`${originUrl}/`);
      const evaluate = async (pageFn, arg, evalTimeoutMs = timeoutMs) => {
        page.setDefaultTimeout(evalTimeoutMs);
        let timer = null;
        try {
          return await Promise.race([
            page.evaluate(pageFn, arg),
            new Promise((_, reject) => {
              timer = setTimeout(
                () => reject(new Error(`Playwright WebGPU page.evaluate timed out after ${evalTimeoutMs}ms`)),
                evalTimeoutMs,
              );
            }),
          ]);
        } finally {
          if (timer) clearTimeout(timer);
        }
      };
      return await sessionFn({ evaluate, backend: "playwright", origin: originUrl });
    } finally {
      await browser.close();
    }
  });
}

/** Runs a multi-evaluation WebGPU session on `originUrl` via direct Chrome DevTools Protocol (CDP). */
export async function runCdpWebGpuSession(
  chromePath,
  originUrl,
  sessionFn,
  { timeoutMs = 120_000, lockMode = "shared" } = {},
) {
  return withChromiumLock(lockMode, async () => {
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
      const evaluate = async (pageFn, arg, evalTimeoutMs = timeoutMs) => {
        const expr = `(${pageFn.toString()})(${JSON.stringify(arg)})`;
        const res = await sendCdp(
          wsUrl,
          "Runtime.evaluate",
          { expression: expr, returnByValue: true, awaitPromise: true },
          evalTimeoutMs,
        );
        return res?.result?.value;
      };
      return await sessionFn({ evaluate, backend: "cdp", origin: originUrl });
    } finally {
      await terminateChildProcess(child);
      removeProfileDir(userDataDir);
    }
  });
}

/**
 * Opens a single headless Chromium WebGPU page (Playwright or CDP fallback)
 * backed by an ephemeral localhost static server and passes an `evaluate`
 * helper to `sessionFn` so multiple sequential stages share one page and GPU
 * device.
 */
export async function runWebGpuBrowserSession(
  sessionFn,
  {
    repoRoot = process.cwd(),
    routes = {},
    staticDirs = null,
    cors = false,
    timeoutMs = 120_000,
    preferCdp = false,
    lockMode = "shared",
  } = {},
) {
  const allRoutes = {
    "/": {
      contentType: "text/html; charset=utf-8",
      body: "<!doctype html><html><body>webgpu-harness</body></html>",
    },
    ...routes,
  };
  const srv = await startStaticRouteServer(allRoutes, { staticDirs, cors });
  try {
    const pw = preferCdp ? null : loadPlaywright(repoRoot);
    if (pw) {
      const value = await runPlaywrightWebGpuSession(pw, srv.origin, sessionFn, {
        timeoutMs,
        lockMode,
      });
      return { available: true, backend: "playwright", value };
    }

    const chromePath = findChromeBinary();
    if (!chromePath) {
      return { available: false, reason: "Neither Playwright nor Chrome/Chromium found" };
    }
    const value = await runCdpWebGpuSession(chromePath, srv.origin, sessionFn, {
      timeoutMs,
      lockMode,
    });
    return { available: true, backend: "cdp", value };
  } finally {
    await srv.close();
  }
}
