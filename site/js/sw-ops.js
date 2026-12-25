// sw-ops.js — atomic manifest updates, HTTP-cache warming, and unused-version
// pruning operations invoked by `site/sw.js`.

import {
  normalizeSitePath,
  planUpdate,
  prunableVersions,
  resolveManifestPath,
  routeRequest,
  versionForClient,
  versionFromCacheName,
} from "./sw-core.js";
import { isCacheableResponse, runWithConcurrency, stripRedirected } from "./sw-store.js";

/** Maximum parallel refetches during background manifest updates and warming. */
export const REFETCH_CONCURRENCY = 6;

/**
 * Deletes every version cache that is neither `currentVersion` nor pinned to
 * any live client, and cleans dead client/manifest entries from metadata.
 */
export async function pruneUnused({ store, clients, caches }) {
  const st = await store.loadState();
  const liveClients = await clients.matchAll({ includeUncontrolled: true });
  const liveIds = liveClients.map((c) => c.id);
  const liveSet = new Set(liveIds);

  const cacheNames = await caches.keys();
  const cachedVersions = cacheNames.map(versionFromCacheName).filter(Boolean);
  const toPrune = prunableVersions(st.clients, liveIds, st.currentVersion, cachedVersions);

  await Promise.all(toPrune.map((ver) => store.deleteVersionCache(ver)));

  let changed = false;
  for (const cid of Object.keys(st.clients)) {
    if (!liveSet.has(cid)) {
      delete st.clients[cid];
      changed = true;
    }
  }
  for (const ver of toPrune) {
    if (Object.prototype.hasOwnProperty.call(st.manifests, ver)) {
      delete st.manifests[ver];
      changed = true;
    }
  }
  if (changed) {
    await store.saveState(st);
  }
  return toPrune;
}

/**
 * Atomically stages a new manifest version by copying unchanged cached entries
 * and refetching only changed cached entries with `cache: "reload"`.
 * Rolls back completely if any refetch fails, and pins already-open clients to
 * the previous version so JS and WASM never mix across releases.
 */
export async function applyManifestUpdate(
  { store, clients, caches, scope, fetchFn, log = console.info },
  manifest,
  sourceClientId,
) {
  if (!manifest || typeof manifest.version !== "string" || !manifest.files) {
    return { status: "ignored" };
  }
  const st = await store.loadState();

  if (!st.currentVersion) {
    st.currentVersion = manifest.version;
    st.manifests[manifest.version] = manifest;
    if (sourceClientId && !st.clients[sourceClientId]) {
      st.clients[sourceClientId] = manifest.version;
    }
    await store.saveState(st);
    return { status: "initialized", version: manifest.version };
  }

  if (st.currentVersion === manifest.version) {
    st.manifests[manifest.version] = manifest;
    if (sourceClientId && !st.clients[sourceClientId]) {
      st.clients[sourceClientId] = manifest.version;
    }
    await store.saveState(st);
    return { status: "unchanged", version: manifest.version };
  }

  const oldVersion = st.currentVersion;
  const oldManifest = st.manifests[oldVersion] ?? null;
  const oldCache = await store.getVersionCache(oldVersion);
  const oldKeys = await oldCache.keys();
  const cachedPaths = [];
  for (const req of oldKeys) {
    const rel = normalizeSitePath(req.url, scope);
    if (rel) cachedPaths.push(rel);
  }

  const plan = planUpdate(oldManifest, manifest, cachedPaths);
  const newCache = await store.getVersionCache(manifest.version);

  try {
    // 1. Copy unchanged files from the previous version cache.
    for (const relPath of plan.copy) {
      const canonical = new URL(relPath, scope).href;
      const cached = await oldCache.match(canonical);
      if (cached) {
        await newCache.put(canonical, cached.clone());
      } else {
        plan.refetch.push(relPath);
      }
    }

    // 2. Refetch only changed cached files with cache: "reload".
    await runWithConcurrency(plan.refetch, REFETCH_CONCURRENCY, async (relPath) => {
      const canonical = new URL(relPath, scope).href;
      const res = await fetchFn(canonical, { cache: "reload" });
      if (!isCacheableResponse(res)) {
        throw new Error(`refetch failed for ${relPath}: HTTP ${res?.status}`);
      }
      const clean = await stripRedirected(res);
      await newCache.put(canonical, clean);
    });
  } catch (err) {
    // Atomic rollback: remove incomplete cache and keep oldVersion active.
    await store.deleteVersionCache(manifest.version);
    return { status: "aborted", error: String(err?.message ?? err) };
  }

  // Pin any currently live client without an explicit mapping to oldVersion so
  // open pages keep the version they booted with.
  const liveClients = await clients.matchAll({ includeUncontrolled: true });
  for (const c of liveClients) {
    if (!st.clients[c.id]) {
      st.clients[c.id] = oldVersion;
    }
  }

  // Atomic version switch.
  st.currentVersion = manifest.version;
  st.manifests[manifest.version] = manifest;
  await store.saveState(st);

  const pruned = await pruneUnused({ store, clients, caches });
  log(
    `[simbiguity-sw] updated ${oldVersion} -> ${manifest.version}: copied ${plan.copy.length}, refetched ${plan.refetch.length}, dropped ${plan.drop.length}, pruned [${pruned.join(", ")}]`,
  );

  return {
    status: "updated",
    from: oldVersion,
    to: manifest.version,
    copied: plan.copy.length,
    refetched: plan.refetch.length,
    dropped: plan.drop.length,
    pruned,
  };
}

/**
 * Copies a page's already-loaded same-origin resources from the browser HTTP
 * cache (`cache: "force-cache"`) into the client's pinned version cache so the
 * second visit is already instant and offline-capable.
 */
export async function warmUrls(
  { store, scope, fetchFn },
  urls,
  manifest,
  sourceClientId,
) {
  const st = await store.loadState();
  if (!st.currentVersion && manifest && typeof manifest.version === "string" && manifest.files) {
    st.currentVersion = manifest.version;
    st.manifests[manifest.version] = manifest;
    await store.saveState(st);
  }
  const ver = versionForClient(st.clients, sourceClientId, null, st.currentVersion);
  if (!ver) return { warmed: 0, version: null };

  const activeManifest = st.manifests[ver] ?? manifest;
  if (!activeManifest || !activeManifest.files) return { warmed: 0, version: ver };
  if (sourceClientId && !st.clients[sourceClientId]) {
    st.clients[sourceClientId] = ver;
    await store.saveState(st);
  }

  const cache = await store.getVersionCache(ver);

  const seen = new Set();
  const toWarm = [];
  for (const rawUrl of urls ?? []) {
    if (typeof rawUrl !== "string") continue;
    const rel = normalizeSitePath(rawUrl, scope);
    if (!rel) continue;
    const canonicalRel = resolveManifestPath(rel, activeManifest);
    if (!canonicalRel || seen.has(canonicalRel)) continue;
    const decision = routeRequest({
      url: new URL(canonicalRel, scope).href,
      method: "GET",
      mode: "cors",
      scope,
      manifest: activeManifest,
    });
    if (decision === "network") continue;
    seen.add(canonicalRel);
    toWarm.push(canonicalRel);
  }

  let warmed = 0;
  await runWithConcurrency(toWarm, REFETCH_CONCURRENCY, async (relPath) => {
    const canonical = new URL(relPath, scope).href;
    const existing = await cache.match(canonical);
    if (existing) return;
    try {
      const res = await fetchFn(canonical, { cache: "force-cache" });
      if (!isCacheableResponse(res)) return;
      const clean = await stripRedirected(res);
      await cache.put(canonical, clean);
      warmed += 1;
    } catch {
      // Best-effort warming; ignore transient misses.
    }
  });

  return { warmed, version: ver };
}
