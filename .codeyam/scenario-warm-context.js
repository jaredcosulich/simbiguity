// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.30  protocol: 1  build: 2cd6f9e5bb833b6462622f5f8d273d83f2611ae2  source-sha256: 504927ee2175550242454f95d48dcb9b1694c2d0adf446a6598aab951a620d26
// The warm persistent capture context a capture worker keeps alive across
// captures (`createWarmContext`), and the page-scoped setup target it requires
// (`pageScopedCaptureTarget`). Split out of scenario-launch.js, which owns the
// browser's launch flags and the self-heal this launches through.

const fs = require("fs");
const os = require("os");
const path = require("path");
const { chromium } = require("playwright");
const {
  CAPTURE_LAUNCH_DBUS_ENV,
  captureLaunchOptions,
  launchChromiumWithSelfHeal,
  launchGpuOf,
} = require("./scenario-launch");

// Launch a persistent Chromium context on `userDataDir` with the capture's
// launch flags plus `contextOptions`, through the same self-heal path. A
// persistent context keeps its HTTP and compiled-code caches on disk in that
// profile, which is what a warm capture context reuses (see `createWarmContext`).
// `gpu` is the capture's `captureGpu` launch mode (see `captureLaunchOptions`).
function launchPersistentChromiumWithSelfHeal(userDataDir, contextOptions, gpu) {
  return launchChromiumWithSelfHeal({
    launch: () =>
      chromium.launchPersistentContext(userDataDir, {
        ...captureLaunchOptions({ deviceScaleFactor: contextOptions.deviceScaleFactor, gpu }),
        env: { ...process.env, ...CAPTURE_LAUNCH_DBUS_ENV },
        ...contextOptions,
      }),
  });
}

// A warm capture context: one persistent Chromium context a capture worker
// keeps alive across captures (`capture.contextReuse: "persistent"`).
//
// A fresh context per capture starts with an empty HTTP cache and an empty
// compiled-code cache, so a single-bundle wasm app re-fetches and recompiles
// its whole module for every screenshot. A persistent context keeps those
// caches in its on-disk profile. What it must NOT keep is app state, so before
// every capture `acquire` clears cookies and every storage type an app can
// write — local storage, IndexedDB, service workers, Cache Storage, file
// systems — for every origin the context has seen. Session storage dies with
// the page, which the capture closes. The HTTP cache, the code cache and the
// GPU shader cache survive; they are caches of the app's code, not its state.
//
// Per-capture setup (init scripts, routes, extra headers) goes on the PAGE in
// this mode, never on the context, because a context-level init script or
// route can never be removed and would leak into every later capture. See
// `pageScopedCaptureTarget`.

// The CDP `Storage.clearDataForOrigin` types that hold app state. Deliberately
// not `all`: that also drops the shader cache, which is a cache of the app's
// code, and a cold one is part of what a warm context exists to skip.
const CLEARED_STORAGE_TYPES = [
  "cookies",
  "file_systems",
  "indexeddb",
  "local_storage",
  "websql",
  "service_workers",
  "cache_storage",
].join(",");

// The origin of `url`, or null for one without a real origin (`about:`,
// `data:`, a malformed URL).
function originOf(url) {
  try {
    const origin = new URL(url).origin;
    return origin && origin !== "null" ? origin : null;
  } catch (_) {
    return null;
  }
}

// The target `prepareCaptureContext` writes per-capture setup to in warm mode:
// cookies on the context (cleared before every capture), everything else on the
// page, where it ends with the page.
function pageScopedCaptureTarget(context, page) {
  return {
    addCookies: (cookies) => context.addCookies(cookies),
    addInitScript: (script, arg) => page.addInitScript(script, arg),
    route: (matcher, handler) => page.route(matcher, handler),
    setExtraHTTPHeaders: (headers) => page.setExtraHTTPHeaders(headers),
  };
}

// Add the origin of every request `context` makes to `origins`, so a later
// reset knows whose app state to clear. URLs without a real origin are skipped.
function trackRequestOrigins(context, origins) {
  context.on("request", (request) => {
    const origin = originOf(request.url());
    if (origin) origins.add(origin);
  });
}

// Clear the app state (`CLEARED_STORAGE_TYPES`) of every origin in `origins`
// through a CDP session on a throwaway page of `context`. No origins means
// nothing to clear, so no page is opened. A failed clear is thrown — the
// caller must not hand an uncleared context to the next scenario — but the
// throwaway page is closed either way.
async function clearOriginsAppState(context, origins) {
  if (origins.size === 0) return;
  const page = await context.newPage();
  try {
    const cdp = await context.newCDPSession(page);
    for (const origin of origins) {
      await cdp.send("Storage.clearDataForOrigin", {
        origin,
        storageTypes: CLEARED_STORAGE_TYPES,
      });
    }
    await cdp.detach().catch(() => {});
  } finally {
    await page.close().catch(() => {});
  }
}

// One worker's warm context. `launchPersistent(userDataDir, contextOptions)`
// opens the context; it is injectable so tests need no browser.
//
// The context's options (viewport, device scale, locale, …) are fixed at
// launch, so a capture whose options differ relaunches it on the same profile:
// the caches are on disk and survive the relaunch. A context that closed or
// failed to reset is discarded and relaunched the same way.
function createWarmContext({
  launchPersistent = launchPersistentChromiumWithSelfHeal,
  profileDir = () => fs.mkdtempSync(path.join(os.tmpdir(), "codeyam-capture-profile-")),
  removeProfile = (dir) => fs.rmSync(dir, { recursive: true, force: true }),
} = {}) {
  let dir = null;
  let current = null; // { context, key, closed: boolean }
  // Every origin any context on this profile has requested. Kept across
  // relaunches: the profile persists app state on disk, so a relaunched context
  // can still hold an earlier capture's storage for an origin it never touched.
  const origins = new Set();

  async function discard() {
    const held = current;
    current = null;
    if (held && !held.closed) {
      await held.context.close().catch(() => {});
    }
  }

  async function launch(contextOptions, gpu, key) {
    if (!dir) dir = profileDir();
    const context = await launchPersistent(dir, contextOptions, gpu);
    const held = { context, key, closed: false };
    context.on("close", () => {
      held.closed = true;
    });
    trackRequestOrigins(context, origins);
    current = held;
  }

  // Close any page a previous capture (or the launch itself) left open, then
  // clear every origin's app state.
  async function reset(held) {
    for (const page of held.context.pages()) {
      await page.close().catch(() => {});
    }
    await held.context.clearCookies();
    await clearOriginsAppState(held.context, origins);
  }

  return {
    // The warm context for a capture with `contextOptions` launched in GPU
    // mode `gpu` (a `captureGpu` value), its app state cleared, and the
    // milliseconds spent launching it (0 when it was reused). The GPU mode is a
    // launch flag, so a context launched in another mode is relaunched.
    async acquire(contextOptions, { gpu } = {}) {
      const launchGpu = launchGpuOf(gpu);
      const key = JSON.stringify({ contextOptions, gpu: launchGpu });
      if (current && (current.closed || current.key !== key)) await discard();
      let launchMs = 0;
      if (!current) {
        const startedAt = Date.now();
        await launch(contextOptions, launchGpu, key);
        launchMs = Date.now() - startedAt;
      }
      try {
        await reset(current);
      } catch (_) {
        // A context that cannot be cleared cannot be trusted with the next
        // scenario: drop it and clear a relaunched one. A second failure is
        // thrown — the capture fails rather than running on uncleared state.
        await discard();
        const startedAt = Date.now();
        await launch(contextOptions, launchGpu, key);
        launchMs += Date.now() - startedAt;
        await reset(current);
      }
      return { context: current.context, launchMs };
    },
    // Drop the context (its next `acquire` relaunches). Called when a capture
    // could not close its page, so nothing it left can reach the next one.
    discard,
    // Close the context and delete its profile.
    async close() {
      await discard();
      if (dir) {
        removeProfile(dir);
        dir = null;
      }
    },
  };
}

module.exports = {
  launchPersistentChromiumWithSelfHeal,
  CLEARED_STORAGE_TYPES,
  createWarmContext,
  clearOriginsAppState,
  trackRequestOrigins,
  originOf,
  pageScopedCaptureTarget,
};

// Pixel-path script: its code and this number both feed the capture pipeline
// id. Bump the number for a change that alters pixels without changing code.
// The warm context decides what app state a capture starts from, so it moves
// pixels.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
