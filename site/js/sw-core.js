// sw-core.js — pure, zero-dependency service-worker version planning,
// request routing, client-version pinning, and cache pruning logic.

/** Cache layout schema version; bumping it drops older caches on activate. */
export const SW_SCHEMA = 1;

/** Prefix for every versioned content cache (`simbiguity-v<version>`). */
export const CACHE_PREFIX = "simbiguity-v";

/** Dedicated metadata cache holding `clientId -> version` and manifest state. */
export const META_CACHE_NAME = "simbiguity-meta";

/** Response headers enabling cross-origin isolation (`SharedArrayBuffer`) on GitHub Pages. */
export const ISOLATION_HEADERS = Object.freeze({
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Embedder-Policy": "require-corp",
  "Cross-Origin-Resource-Policy": "same-origin",
});

const EXCLUDED_PREFIXES = Object.freeze([
  "status/",
  "integration/",
  "isolated-components/",
  "pkg-budget/",
]);

const EXCLUDED_EXACT = new Set([
  "sw-manifest.json",
  "sw.js",
  "bench-budget.txt",
  "realism-floor.txt",
  "pkg-baseline.txt",
]);

/** Formats the Cache Storage name for a manifest version id. */
export function cacheNameForVersion(version) {
  return `${CACHE_PREFIX}${version}`;
}

/** Extracts the version id from a Cache Storage name, or `null` if unrelated. */
export function versionFromCacheName(name) {
  if (typeof name !== "string" || !name.startsWith(CACHE_PREFIX)) return null;
  const ver = name.slice(CACHE_PREFIX.length);
  return ver.length > 0 ? ver : null;
}

/**
 * Normalizes a request URL to a site-relative POSIX path beneath `scope`,
 * appending `index.html` for directory paths and stripping query/hash.
 * Returns `null` for cross-origin or out-of-scope URLs.
 */
export function normalizeSitePath(url, scope) {
  let parsed;
  let scopeUrl;
  try {
    scopeUrl = new URL(scope);
    parsed = new URL(url, scopeUrl);
  } catch {
    return null;
  }
  if (parsed.origin !== scopeUrl.origin) return null;

  const scopePath = scopeUrl.pathname.endsWith("/")
    ? scopeUrl.pathname
    : `${scopeUrl.pathname}/`;
  const bareScope = scopePath.slice(0, -1);

  let rel;
  if (parsed.pathname === bareScope) {
    rel = "";
  } else if (parsed.pathname.startsWith(scopePath)) {
    rel = parsed.pathname.slice(scopePath.length);
  } else {
    return null;
  }

  let decoded;
  try {
    decoded = decodeURIComponent(rel);
  } catch {
    return null;
  }
  if (decoded === "" || decoded.endsWith("/")) {
    return `${decoded}index.html`;
  }
  return decoded;
}

/** Returns `true` when `relPath` must always bypass Cache Storage. */
export function isNeverCachedPath(relPath) {
  if (typeof relPath !== "string" || relPath.length === 0) return true;
  if (EXCLUDED_EXACT.has(relPath)) return true;
  if (relPath.endsWith(".test.js")) return true;
  for (const prefix of EXCLUDED_PREFIXES) {
    if (relPath.startsWith(prefix)) return true;
  }
  return false;
}

/**
 * Resolves a normalized site path to its canonical manifest key (handling
 * extensionless directory navigations like `demos/dunes` -> `demos/dunes/index.html`).
 */
export function resolveManifestPath(relPath, manifest) {
  const files = manifest?.files;
  if (!files || typeof files !== "object" || typeof relPath !== "string") {
    return null;
  }
  if (Object.prototype.hasOwnProperty.call(files, relPath)) {
    return relPath;
  }
  if (!relPath.endsWith("/")) {
    const asDir = `${relPath}/index.html`;
    if (Object.prototype.hasOwnProperty.call(files, asDir)) {
      return asDir;
    }
  }
  return null;
}

function hashOfEntry(entry) {
  if (Array.isArray(entry)) return typeof entry[0] === "string" ? entry[0] : null;
  if (typeof entry === "string") return entry;
  return null;
}

/**
 * Plans an incremental, atomic update from `oldManifest` to `newManifest` over
 * the subset of paths actually cached by the user (`cachedPaths`).
 *
 * Returns sorted arrays `{ copy, refetch, drop }`:
 * - `copy`: cached files whose content hash did not change (copy from old cache)
 * - `refetch`: cached files whose content hash changed (refetch with `cache: "reload"`)
 * - `drop`: cached files removed from `newManifest`
 *
 * Files present in `newManifest` that were never cached stay uncached (lazy).
 */
export function planUpdate(oldManifest, newManifest, cachedPaths) {
  const oldFiles = oldManifest?.files ?? {};
  const newFiles = newManifest?.files ?? {};
  const uniquePaths = [...new Set(cachedPaths ?? [])]
    .filter((p) => typeof p === "string" && p.length > 0)
    .sort();

  const copy = [];
  const refetch = [];
  const drop = [];

  for (const relPath of uniquePaths) {
    if (!Object.prototype.hasOwnProperty.call(newFiles, relPath)) {
      drop.push(relPath);
      continue;
    }
    const oldHash = hashOfEntry(oldFiles[relPath]);
    const newHash = hashOfEntry(newFiles[relPath]);
    if (oldHash && newHash && oldHash === newHash) {
      copy.push(relPath);
    } else {
      refetch.push(relPath);
    }
  }

  return { copy, refetch, drop };
}

/**
 * Decides how the service worker should handle an incoming request:
 * - `"navigate"`: same-origin GET navigation listed in the manifest
 * - `"cache"`: same-origin GET asset listed in the manifest
 * - `"network"`: everything else (non-GET, cross-origin, `?sw=0`, `status/*`,
 *   `sw-manifest.json`, `sw.js`, tests, budgets, or unlisted paths)
 */
export function routeRequest({ url, method = "GET", mode = "cors", scope, manifest }) {
  if (String(method).toUpperCase() !== "GET") return "network";

  let parsed;
  try {
    parsed = new URL(url, scope);
  } catch {
    return "network";
  }
  if (parsed.searchParams.get("sw") === "0") return "network";

  const relPath = normalizeSitePath(url, scope);
  if (relPath === null || isNeverCachedPath(relPath)) return "network";

  const manifestKey = resolveManifestPath(relPath, manifest);
  if (!manifestKey) return "network";

  return mode === "navigate" ? "navigate" : "cache";
}

function readClientVersion(meta, id) {
  if (!meta || !id) return null;
  if (meta instanceof Map) {
    const v = meta.get(id);
    return typeof v === "string" && v.length > 0 ? v : null;
  }
  if (Object.prototype.hasOwnProperty.call(meta, id)) {
    const v = meta[id];
    return typeof v === "string" && v.length > 0 ? v : null;
  }
  return null;
}

/**
 * Resolves the cache version pinned to a client (page or module worker).
 * A worker inherits its parent page's version so JS and `.wasm` never mix
 * across releases.
 */
export function versionForClient(meta, clientId, parentClientId, current) {
  const own = readClientVersion(meta, clientId);
  if (own) return own;
  const parent = readClientVersion(meta, parentClientId);
  if (parent) return parent;
  return typeof current === "string" && current.length > 0 ? current : null;
}

/**
 * Lists version ids that are neither `current` nor pinned to any live client
 * in `liveClientIds`. Accepts optional `cachedVersions` to catch orphaned caches
 * whose clients were already removed from `meta`.
 */
export function prunableVersions(meta, liveClientIds, current, cachedVersions = null) {
  const liveSet = new Set(liveClientIds ?? []);
  const inUse = new Set();
  if (typeof current === "string" && current.length > 0) {
    inUse.add(current);
  }

  const candidates = new Set();
  if (cachedVersions) {
    for (const v of cachedVersions) {
      if (typeof v === "string" && v.length > 0) candidates.add(v);
    }
  }

  const entries =
    meta instanceof Map
      ? [...meta.entries()]
      : meta && typeof meta === "object"
        ? Object.entries(meta)
        : [];

  for (const [cid, ver] of entries) {
    if (typeof ver !== "string" || ver.length === 0) continue;
    candidates.add(ver);
    if (liveSet.has(cid)) {
      inUse.add(ver);
    }
  }

  return [...candidates].filter((v) => !inUse.has(v)).sort();
}

/**
 * Determines whether a page should unregister, register, or skip the service worker.
 * - `?sw=0` always unregisters and disables the worker.
 * - HTTPS origins (GitHub Pages), `?sw=1`, an already-controlling worker, or an
 *   explicit local opt-in (`optIn`) probe `sw-manifest.json` and register.
 * - Plain HTTP local dev / capture origins without opt-in skip probing so local
 *   previews stay worker-free with zero 404 noise.
 */
export function shouldAttemptRegistration({
  protocol = "",
  search = "",
  hasController = false,
  optIn = false,
}) {
  const params = new URLSearchParams(search);
  if (params.get("sw") === "0") return "unregister";
  if (protocol === "https:" || params.get("sw") === "1" || hasController || optIn) {
    return "register";
  }
  return "skip";
}

/**
 * Returns the COOP/COEP/CORP isolation header map for a same-origin GET
 * response inside `scope`, or an empty object `{}` for cross-origin/out-of-scope
 * requests or when multithreading is disabled (`mtDisabled` or `?mt=0`).
 * @param {string | URL} url
 * @param {string | URL} scope
 * @param {boolean} [mtDisabled]
 * @returns {Record<string, string>}
 */
export function isolationHeaders(url, scope, mtDisabled = false) {
  if (mtDisabled) return {};
  if (normalizeSitePath(url, scope) === null) return {};
  let parsed;
  try {
    parsed = new URL(url, scope);
  } catch {
    return {};
  }
  if (parsed.searchParams.get("mt") === "0") return {};
  return { ...ISOLATION_HEADERS };
}

const NULL_BODY_STATUSES = new Set([204, 205, 304]);

/**
 * Copies `response` into a new `Response` carrying `isolationHeaders(url, scope, mtDisabled)`
 * while preserving `Content-Type` and streaming body semantics for `instantiateStreaming`.
 */
export function withIsolationHeaders(response, url, scope, mtDisabled = false) {
  if (!response || response.status === 0 || response.type === "opaque") {
    return response;
  }
  const extra = isolationHeaders(url, scope, mtDisabled);
  const entries = Object.entries(extra);
  if (entries.length === 0) return response;
  const headers = new Headers(response.headers);
  for (const [key, value] of entries) {
    headers.set(key, value);
  }
  const body = NULL_BODY_STATUSES.has(response.status) ? null : response.body;
  return new Response(body, {
    status: response.status,
    statusText: response.statusText,
    headers,
  });
}
