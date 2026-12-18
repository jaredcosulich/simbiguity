// Reusable headless Chromium (ANGLE + SwiftShader) WebGL2 harness.
// Supports both Playwright (when installed) and direct Chrome DevTools Protocol
// (CDP) over Node's built-in `WebSocket` against a system `chrome`/`chromium`
// binary with zero npm dependencies.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import { withChromiumLock } from "../browser-bench/chromium-lock.js";

/** Chromium flags enabling headless ANGLE + SwiftShader WebGL2 software rendering. */
export const SWIFTSHADER_ARGS = Object.freeze([
  "--use-gl=angle",
  "--use-angle=swiftshader",
  "--enable-unsafe-swiftshader",
  "--ignore-gpu-blocklist",
]);

/** Returns true when CI or explicit env requires WebGL2 parity tests not to skip. */
export function isCiOrRequired(env = process.env) {
  return (
    env.CI === "true" ||
    env.CI === "1" ||
    env.SHADOW_PARITY_REQUIRED === "1" ||
    env.SHADOW_PARITY_REQUIRED === "true"
  );
}

/** Resolves Playwright from standard local/global paths, or returns null when absent. */
export function loadPlaywright(repoRoot) {
  const require = createRequire(import.meta.url);
  const candidates = [
    "playwright",
    ...(repoRoot ? [path.join(repoRoot, ".codeyam/node_modules/playwright")] : []),
    "/usr/lib/node_modules/playwright",
  ];
  for (const id of candidates) {
    try {
      return require(id);
    } catch {
      // Try next installation path.
    }
  }
  return null;
}

/** Scans a Playwright browser cache directory for a runnable Chromium binary. */
function findPlaywrightCachedChrome(cacheDir) {
  if (!cacheDir || !fs.existsSync(cacheDir)) return null;
  let entries;
  try {
    entries = fs.readdirSync(cacheDir).sort().reverse();
  } catch {
    return null;
  }
  for (const entry of entries) {
    if (!entry.startsWith("chromium")) continue;
    const candidates = [
      path.join(cacheDir, entry, "chrome-linux64/chrome"),
      path.join(cacheDir, entry, "chrome-linux/chrome"),
      path.join(cacheDir, entry, "chrome-linux/headless_shell"),
      path.join(cacheDir, entry, "chrome-mac/Chromium.app/Contents/MacOS/Chromium"),
    ];
    for (const candidate of candidates) {
      if (fs.existsSync(candidate)) return candidate;
    }
  }
  return null;
}

/** Locates a runnable Chrome/Chromium binary via env vars, standard system paths, or Playwright cache. */
export function findChromeBinary(env = process.env) {
  const envPaths = [env.CHROME_PATH, env.CHROMIUM_PATH, env.CHROME_BIN].filter(Boolean);
  for (const candidate of envPaths) {
    if (fs.existsSync(candidate)) return candidate;
  }
  const systemPaths = [
    "/usr/bin/google-chrome",
    "/usr/bin/google-chrome-stable",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
    "/snap/bin/chromium",
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
  ];
  for (const candidate of systemPaths) {
    if (fs.existsSync(candidate)) return candidate;
  }
  const home = env.HOME || os.homedir();
  const cacheDirs = [
    env.PLAYWRIGHT_BROWSERS_PATH,
    "/ms-playwright",
    home ? path.join(home, ".cache/ms-playwright") : null,
  ].filter(Boolean);
  for (const dir of cacheDirs) {
    const found = findPlaywrightCachedChrome(dir);
    if (found) return found;
  }
  return null;
}

/** Serializes an ordered list of named helper functions into a browser script prelude. */
export function buildHelperPrelude(helpers = []) {
  if (!Array.isArray(helpers) || helpers.length === 0) return "";
  return helpers.map((fn) => fn.toString()).join("\n");
}

/** Evaluates a self-contained function inside a Playwright Chromium page with SwiftShader WebGL2. */
export async function evaluateWithPlaywright(pw, pageFn, arg, { helpers = [] } = {}) {
  return withChromiumLock("shared", async () => {
    const browser = await pw.chromium.launch({
      headless: true,
      args: [...SWIFTSHADER_ARGS],
    });
    try {
      const page = await browser.newPage();
      const prelude = buildHelperPrelude(helpers);
      if (prelude) await page.addScriptTag({ content: prelude });
      return await page.evaluate(pageFn, arg);
    } finally {
      await browser.close();
    }
  });
}

/** Waits for Chrome to emit its DevTools listening URL on stderr and returns the TCP port. */
function waitForDevToolsPort(child, timeoutMs) {
  return new Promise((resolve, reject) => {
    let stderrBuf = "";
    const timer = setTimeout(() => {
      cleanup();
      reject(new Error(`Timed out waiting for Chrome DevTools port after ${timeoutMs}ms:\n${stderrBuf}`));
    }, timeoutMs);

    function cleanup() {
      clearTimeout(timer);
      child.stderr?.off("data", onData);
      child.off("exit", onExit);
      child.off("error", onError);
    }

    function onData(chunk) {
      stderrBuf += chunk.toString("utf8");
      const match = stderrBuf.match(/DevTools listening on (ws:\/\/[^\s]+)/);
      if (match) {
        cleanup();
        resolve(new URL(match[1]).port);
      }
    }

    function onExit(code, signal) {
      cleanup();
      reject(
        new Error(`Chrome exited before DevTools was ready (code=${code}, signal=${signal}):\n${stderrBuf}`),
      );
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

/** Discovers or creates a page target WebSocket URL on Chrome's local DevTools HTTP endpoint. */
async function resolvePageWebSocketUrl(port, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/json/list`);
      if (res.ok) {
        const targets = await res.json();
        const page = targets.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
        if (page) return page.webSocketDebuggerUrl;
      }
      const created = await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: "PUT" });
      if (created.ok) {
        const target = await created.json();
        if (target.webSocketDebuggerUrl) return target.webSocketDebuggerUrl;
      }
    } catch {
      // DevTools HTTP endpoint is still starting up.
    }
    await new Promise((r) => setTimeout(r, 25));
  }
  throw new Error(`Timed out resolving Chrome CDP page target on port ${port}`);
}

/** Sends a single `Runtime.evaluate` command over a CDP WebSocket and returns its value. */
function sendCdpEvaluate(wsUrl, expression, timeoutMs) {
  if (typeof globalThis.WebSocket !== "function") {
    throw new Error("Node built-in WebSocket is required for direct CDP evaluation (Node >= 22)");
  }
  return new Promise((resolve, reject) => {
    const ws = new globalThis.WebSocket(wsUrl);
    const timer = setTimeout(() => {
      try {
        ws.close();
      } catch {
        // Ignore close errors during timeout cleanup.
      }
      reject(new Error(`CDP Runtime.evaluate timed out after ${timeoutMs}ms`));
    }, timeoutMs);

    function finish(fn, value) {
      clearTimeout(timer);
      try {
        ws.close();
      } catch {
        // Ignore close errors during cleanup.
      }
      fn(value);
    }

    ws.addEventListener("open", () => {
      ws.send(
        JSON.stringify({
          id: 1,
          method: "Runtime.evaluate",
          params: {
            expression,
            returnByValue: true,
            awaitPromise: true,
          },
        }),
      );
    });

    ws.addEventListener("message", (event) => {
      let msg;
      try {
        msg = JSON.parse(typeof event.data === "string" ? event.data : String(event.data));
      } catch (err) {
        finish(reject, err);
        return;
      }
      if (msg.id !== 1) return;
      if (msg.error) {
        finish(reject, new Error(`CDP error ${msg.error.code}: ${msg.error.message}`));
        return;
      }
      if (msg.result?.exceptionDetails) {
        const ex = msg.result.exceptionDetails;
        const detail = ex.exception?.description || ex.text || "Unknown page exception";
        finish(reject, new Error(`Page evaluation failed: ${detail}`));
        return;
      }
      finish(resolve, msg.result?.result?.value);
    });

    ws.addEventListener("error", (event) => {
      finish(reject, new Error(`CDP WebSocket error: ${event?.message || "connection failed"}`));
    });
  });
}

/** Builds headless Chrome CLI flags for direct CDP with SwiftShader WebGL2. */
export function buildCdpChromeArgs(chromePath, userDataDir) {
  const headlessFlag = path.basename(chromePath).includes("headless_shell")
    ? "--headless"
    : "--headless=new";
  return [
    headlessFlag,
    "--no-sandbox",
    "--disable-gpu-sandbox",
    ...SWIFTSHADER_ARGS,
    "--remote-debugging-port=0",
    "--disable-background-networking",
    "--disable-extensions",
    "--no-first-run",
    "--mute-audio",
    `--user-data-dir=${userDataDir}`,
    "about:blank",
  ];
}

/**
 * Sends `signal` to a browser spawned with `detached: true` and to every
 * helper process in its process group (GPU, renderer, crashpad). Signalling
 * only the main process leaves helpers alive and still writing the profile.
 */
function signalBrowserGroup(child, signal) {
  if (!child.pid) return;
  try {
    process.kill(-child.pid, signal);
  } catch {
    try {
      child.kill(signal);
    } catch {
      // Process already gone.
    }
  }
}

/** Terminates a spawned browser and its helpers with SIGTERM and a SIGKILL fallback. */
export async function terminateChildProcess(child, graceMs = 1500) {
  if (child.exitCode === null && child.signalCode === null) {
    signalBrowserGroup(child, "SIGTERM");
    await new Promise((resolve) => {
      const killTimer = setTimeout(resolve, graceMs);
      child.once("exit", () => {
        clearTimeout(killTimer);
        resolve();
      });
    });
  }
  // Helpers may outlive the main process; make sure none are left.
  signalBrowserGroup(child, "SIGKILL");
}

/**
 * Removes a temporary browser profile. Cleanup is best effort: a helper that
 * is still exiting can recreate a file mid-removal (ENOTEMPTY), and a leftover
 * temp directory must not turn a passing parity check into a failure.
 */
export function removeProfileDir(dir) {
  try {
    fs.rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    return true;
  } catch (err) {
    console.warn(`warning: could not remove browser profile ${dir}: ${err.message}`);
    return false;
  }
}

/**
 * Evaluates a self-contained function inside headless Chrome/Chromium using
 * direct Chrome DevTools Protocol (CDP) with SwiftShader WebGL2 and zero npm deps.
 */
export async function evaluateWithCdp(
  chromePath,
  pageFn,
  arg,
  { timeoutMs = 30_000, helpers = [] } = {},
) {
  if (!chromePath || !fs.existsSync(chromePath)) {
    throw new Error(`Chrome/Chromium binary not found at ${chromePath}`);
  }
  return withChromiumLock("shared", async () => {
    const userDataDir = fs.mkdtempSync(path.join(os.tmpdir(), "simbiguity-cdp-"));
    const child = spawn(chromePath, buildCdpChromeArgs(chromePath, userDataDir), {
      stdio: ["ignore", "ignore", "pipe"],
      detached: true,
    });

    try {
      const port = await waitForDevToolsPort(child, timeoutMs);
      const pageWsUrl = await resolvePageWebSocketUrl(port, timeoutMs);
      const prelude = buildHelperPrelude(helpers);
      const call = `(${pageFn.toString()})(${JSON.stringify(arg)})`;
      const expression = prelude ? `(() => {\n${prelude}\nreturn ${call};\n})()` : call;
      return await sendCdpEvaluate(pageWsUrl, expression, timeoutMs);
    } finally {
      await terminateChildProcess(child);
      removeProfileDir(userDataDir);
    }
  });
}

/**
 * Resolves which WebGL2 headless backend (`cdp` or `playwright`) to use without
 * launching a browser. Prefers direct CDP when an explicit Chrome path is configured.
 */
export function resolveWebGL2Backend({
  repoRoot,
  backend = "auto",
  chromePath,
  env = process.env,
  findChrome = findChromeBinary,
  playwrightLoader = loadPlaywright,
  fileExists = fs.existsSync,
} = {}) {
  if (backend === "cdp") {
    const bin = chromePath || findChrome(env);
    if (!bin) {
      return {
        available: false,
        reason: "Chrome/Chromium binary not found for direct CDP backend",
      };
    }
    return { available: true, backend: "cdp", chromePath: bin };
  }

  if (backend === "playwright") {
    const pw = playwrightLoader(repoRoot);
    if (!pw) {
      return { available: false, reason: "Playwright not installed" };
    }
    return { available: true, backend: "playwright", pw };
  }

  if (backend !== "auto") {
    throw new RangeError(`Unknown WebGL2 harness backend: ${backend}`);
  }

  const explicitChrome = chromePath || env.CHROME_PATH || env.CHROMIUM_PATH;
  if (explicitChrome && fileExists(explicitChrome)) {
    return { available: true, backend: "cdp", chromePath: explicitChrome };
  }

  const pw = playwrightLoader(repoRoot);
  if (pw) {
    return { available: true, backend: "playwright", pw };
  }

  const discoveredChrome = findChrome(env);
  if (discoveredChrome) {
    return { available: true, backend: "cdp", chromePath: discoveredChrome };
  }

  return {
    available: false,
    reason: "Neither Playwright nor a Chrome/Chromium binary is available for WebGL2 parity",
  };
}

/**
 * Runs `pageFn(arg)` inside a headless SwiftShader WebGL2 browser, choosing
 * between Playwright and direct CDP automatically (or honoring an explicit `backend`).
 * When `requireBrowser` is true (or `CI=true` / `SHADOW_PARITY_REQUIRED=1`),
 * throws if no headless Chromium runtime is available instead of returning unavailable.
 */
export async function runInWebGL2Browser(
  pageFn,
  arg,
  { repoRoot, backend = "auto", chromePath, requireBrowser = false, timeoutMs = 30_000, helpers = [] } = {},
) {
  const mustRun = requireBrowser || isCiOrRequired();
  const resolved = resolveWebGL2Backend({ repoRoot, backend, chromePath });
  if (!resolved.available) {
    if (mustRun) throw new Error(resolved.reason);
    return resolved;
  }
  const value =
    resolved.backend === "cdp"
      ? await evaluateWithCdp(resolved.chromePath, pageFn, arg, { timeoutMs, helpers })
      : await evaluateWithPlaywright(resolved.pw, pageFn, arg, { helpers });
  return { available: true, backend: resolved.backend, value };
}
