// sw-register.js — lightweight, off-critical-path service worker registration.
//
// Waits until after `dataset.ready` (or `load` on pages that never set it),
// then probes `sw-manifest.json` in `requestIdleCallback`. When present,
// registers `sw.js`, warms already-loaded resources from the HTTP cache, and
// posts the manifest for quiet background updates. `?sw=0` unregisters and stops.

import { shouldAttemptRegistration } from "./sw-core.js";

const SITE_ROOT = new URL("../", import.meta.url);
const MANIFEST_URL = new URL("sw-manifest.json", SITE_ROOT);
const SW_URL = new URL("sw.js", SITE_ROOT);

function postWithReply(worker, message, timeoutMs = 15000) {
  return new Promise((resolve) => {
    const channel = new MessageChannel();
    const timer = setTimeout(() => resolve(null), timeoutMs);
    channel.port1.onmessage = (ev) => {
      clearTimeout(timer);
      resolve(ev.data ?? null);
    };
    try {
      worker.postMessage(message, [channel.port2]);
    } catch {
      clearTimeout(timer);
      resolve(null);
    }
  });
}

/** Collects same-origin resource URLs loaded by the current page for cache warming. */
export function collectPageResourceUrls(loc = window.location, perf = performance) {
  const urls = [loc.href];
  if (typeof perf?.getEntriesByType === "function") {
    for (const entry of perf.getEntriesByType("resource")) {
      if (entry && typeof entry.name === "string") {
        try {
          const u = new URL(entry.name);
          if (u.origin === loc.origin) {
            urls.push(u.href);
          }
        } catch {
          // Ignore malformed resource entries.
        }
      }
    }
  }
  return [...new Set(urls)];
}

function scheduleIdle(fn) {
  if (typeof globalThis.requestIdleCallback === "function") {
    globalThis.requestIdleCallback(() => fn(), { timeout: 2000 });
  } else {
    setTimeout(fn, 0);
  }
}

function waitForPageReady() {
  if (document.body?.dataset?.ready === "true") {
    return Promise.resolve();
  }
  const isDemoPage = window.location.pathname.includes("/demos/");
  return new Promise((resolve) => {
    let settled = false;
    let observer = null;
    let fallbackTimer = null;

    const finish = () => {
      if (settled) return;
      settled = true;
      observer?.disconnect();
      if (fallbackTimer !== null) clearTimeout(fallbackTimer);
      window.removeEventListener("load", onLoad);
      resolve();
    };

    const onLoad = () => {
      if (document.body?.dataset?.ready === "true") {
        finish();
        return;
      }
      // Demo pages set `dataset.ready` after WASM init; give them room so SW
      // work never competes with first-visit startup. Non-demo pages settle on load.
      const delayMs = isDemoPage ? 4000 : 0;
      fallbackTimer = setTimeout(finish, delayMs);
    };

    if (document.body) {
      observer = new MutationObserver(() => {
        if (document.body?.dataset?.ready === "true") finish();
      });
      observer.observe(document.body, {
        attributes: true,
        attributeFilter: ["data-ready"],
      });
    }

    if (document.readyState === "complete") {
      onLoad();
    } else {
      window.addEventListener("load", onLoad, { once: true });
    }
  });
}

async function unregisterMatchingWorkers() {
  if (!("serviceWorker" in navigator)) return;
  try {
    const regs = await navigator.serviceWorker.getRegistrations();
    await Promise.all(
      regs
        .filter((reg) => reg.scope === SITE_ROOT.href || window.location.href.startsWith(reg.scope))
        .map((reg) => reg.unregister()),
    );
  } catch {
    // Ignore errors in restricted contexts.
  }
}

async function activateServiceWorker() {
  if (!("serviceWorker" in navigator)) return { status: "unsupported" };

  let manifest = null;
  try {
    const res = await fetch(MANIFEST_URL, { cache: "no-store" });
    if (res.ok) {
      const parsed = await res.json();
      if (parsed && typeof parsed.version === "string" && parsed.files && typeof parsed.files === "object") {
        manifest = parsed;
      }
    }
  } catch {
    // Offline or no manifest on local dev: stay quiet.
  }

  if (!manifest) {
    return { status: "no-manifest" };
  }

  const reg = await navigator.serviceWorker.register(SW_URL, {
    type: "module",
    scope: SITE_ROOT.href,
  });

  const readyReg = await navigator.serviceWorker.ready;
  const worker = readyReg.active || reg.active || reg.waiting || reg.installing;
  if (!worker) {
    return { status: "registered", version: manifest.version };
  }

  const urls = collectPageResourceUrls();
  const manifestResult = await postWithReply(worker, { type: "manifest", manifest });
  const warmResult = await postWithReply(worker, { type: "warm", urls, manifest });

  return {
    status: "ready",
    version: manifest.version,
    manifestResult,
    warmResult,
  };
}

/** Starts service-worker registration, unregistration, or skip based on origin and query flags. */
export function bootServiceWorker() {
  if (typeof window === "undefined" || !("serviceWorker" in navigator)) {
    return Promise.resolve({ status: "unsupported" });
  }

  const decision = shouldAttemptRegistration({
    protocol: window.location.protocol,
    search: window.location.search,
    hasController: Boolean(navigator.serviceWorker.controller),
    optIn: Boolean(globalThis.__SIMBIGUITY_SW__),
  });

  if (decision === "unregister") {
    return unregisterMatchingWorkers().then(() => ({ status: "unregistered" }));
  }

  if (decision === "skip") {
    return Promise.resolve({ status: "skipped" });
  }

  return waitForPageReady().then(
    () =>
      new Promise((resolve) => {
        scheduleIdle(() => {
          activateServiceWorker()
            .then(resolve)
            .catch((err) => resolve({ status: "error", error: String(err?.message ?? err) }));
        });
      }),
  );
}

globalThis.__simbiguitySwReady = bootServiceWorker();
