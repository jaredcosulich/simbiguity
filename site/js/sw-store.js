// sw-store.js — Cache Storage handle cache, metadata persistence, response
// sanitation, schema migration, and bounded-concurrency runner for `site/sw.js`.

import {
  META_CACHE_NAME,
  SW_SCHEMA,
  cacheNameForVersion,
  versionFromCacheName,
} from "./sw-core.js";

/** Returns the metadata record URL scoped under the worker registration. */
export function metaStateUrl(scope) {
  return new URL("__sw_meta__/state.json", scope).href;
}

/** Constructs an empty persisted service-worker state object. */
export function emptySwState() {
  return {
    schema: SW_SCHEMA,
    currentVersion: null,
    manifests: {},
    clients: {},
  };
}

/** Strips the `redirected` flag from a Response so Safari/Chromium navigation matches cleanly. */
export async function stripRedirected(response) {
  if (!response?.redirected) return response;
  const body = await response.arrayBuffer();
  return new Response(body, {
    status: response.status,
    statusText: response.statusText,
    headers: new Headers(response.headers),
  });
}

/** Returns `true` when `response` is a same-origin HTTP 200 response safe to cache. */
export function isCacheableResponse(response) {
  if (!response || response.status !== 200) return false;
  return response.type === "basic" || response.type === "default";
}

/** Runs `workerFn` across `items` with at most `limit` concurrent invocations. */
export async function runWithConcurrency(items, limit, workerFn) {
  if (!items || items.length === 0) return;
  let cursor = 0;
  const count = Math.max(1, Math.min(limit, items.length));
  await Promise.all(
    Array.from({ length: count }, async () => {
      while (cursor < items.length) {
        const idx = cursor++;
        await workerFn(items[idx]);
      }
    }),
  );
}

/**
 * Creates a cache + metadata store bound to a CacheStorage instance and scope URL.
 * Caches opened `Cache` handles per version to avoid repeated `caches.open` overhead
 * on the warm-visit fetch hot path.
 */
export function createSwStore({ caches, scope }) {
  let state = null;
  let stateLoadPromise = null;
  const openCaches = new Map();
  const stateUrl = metaStateUrl(scope);

  async function getVersionCache(version) {
    let promise = openCaches.get(version);
    if (!promise) {
      promise = caches.open(cacheNameForVersion(version));
      openCaches.set(version, promise);
    }
    return promise;
  }

  async function deleteVersionCache(version) {
    openCaches.delete(version);
    return caches.delete(cacheNameForVersion(version));
  }

  async function loadState() {
    if (state) return state;
    if (!stateLoadPromise) {
      stateLoadPromise = (async () => {
        try {
          const metaCache = await caches.open(META_CACHE_NAME);
          const res = await metaCache.match(stateUrl);
          if (res) {
            const parsed = await res.json();
            if (parsed && parsed.schema === SW_SCHEMA) {
              state = {
                schema: SW_SCHEMA,
                currentVersion: parsed.currentVersion ?? null,
                manifests:
                  parsed.manifests && typeof parsed.manifests === "object"
                    ? parsed.manifests
                    : {},
                clients:
                  parsed.clients && typeof parsed.clients === "object"
                    ? parsed.clients
                    : {},
              };
              return state;
            }
          }
        } catch {
          // Corrupt or unreadable metadata starts fresh.
        }
        state = emptySwState();
        return state;
      })();
    }
    return stateLoadPromise;
  }

  async function saveState(st) {
    state = st;
    try {
      const metaCache = await caches.open(META_CACHE_NAME);
      const body = JSON.stringify(st);
      await metaCache.put(
        stateUrl,
        new Response(body, {
          headers: { "Content-Type": "application/json; charset=utf-8" },
        }),
      );
    } catch {
      // Storage quota or transient error; in-memory state remains valid.
    }
  }

  async function dropOldSchemaCaches() {
    const metaCache = await caches.open(META_CACHE_NAME);
    let storedSchema = null;
    try {
      const res = await metaCache.match(stateUrl);
      if (res) {
        const parsed = await res.json();
        storedSchema = parsed?.schema ?? null;
      }
    } catch {
      storedSchema = null;
    }

    if (storedSchema !== null && storedSchema !== SW_SCHEMA) {
      const names = await caches.keys();
      openCaches.clear();
      await Promise.all(
        names
          .filter((name) => versionFromCacheName(name) !== null || name === META_CACHE_NAME)
          .map((name) => caches.delete(name)),
      );
      state = emptySwState();
      stateLoadPromise = null;
      await saveState(state);
      return true;
    }

    const st = await loadState();
    await saveState(st);
    return false;
  }

  return {
    getVersionCache,
    deleteVersionCache,
    loadState,
    saveState,
    dropOldSchemaCaches,
  };
}
