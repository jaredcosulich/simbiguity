// sw.js — thin module service worker for simbiguity.
//
// Pure planning/routing/pruning lives in `./js/sw-core.js`, cache/metadata
// persistence lives in `./js/sw-store.js`, and atomic update/warming/pruning
// workflows live in `./js/sw-ops.js`. This file wires them to lifecycle events.

import {
  normalizeSitePath,
  resolveManifestPath,
  routeRequest,
  versionForClient,
  versionFromCacheName,
  withIsolationHeaders,
} from "./js/sw-core.js";
import { createSwStore, isCacheableResponse, stripRedirected } from "./js/sw-store.js";
import { applyManifestUpdate, pruneUnused, warmUrls } from "./js/sw-ops.js";

let storeInstance = null;
let updateQueue = Promise.resolve();
const mtDisabledClients = new Set();

function getStore() {
  if (!storeInstance) {
    storeInstance = createSwStore({
      caches: self.caches,
      scope: self.registration.scope,
    });
  }
  return storeInstance;
}

function getOpsEnv() {
  return {
    store: getStore(),
    clients: self.clients,
    caches: self.caches,
    scope: self.registration.scope,
    fetchFn: (...args) => fetch(...args),
  };
}

async function handleFetch(event) {
  const req = event.request;
  const store = getStore();
  const st = await store.loadState();
  const scope = self.registration.scope;
  const reqUrl = new URL(req.url);
  const reqMtOff = reqUrl.searchParams.get("mt") === "0";
  let mtDisabled = reqMtOff;

  let version;
  let dirty = false;

  if (req.mode === "navigate") {
    version = st.currentVersion;
    if (event.resultingClientId) {
      if (reqMtOff) mtDisabledClients.add(event.resultingClientId);
      else mtDisabledClients.delete(event.resultingClientId);
      if (version) {
        st.clients[event.resultingClientId] = version;
        dirty = true;
      }
    }
  } else {
    const parentId = event.clientId || null;
    const childId = event.resultingClientId || null;
    if (parentId && mtDisabledClients.has(parentId)) {
      mtDisabled = true;
      if (childId) mtDisabledClients.add(childId);
    }
    if (childId) {
      // Module worker or sub-client spawn: inherit parent page's pinned version.
      version = versionForClient(st.clients, childId, parentId, st.currentVersion);
      if (version) {
        st.clients[childId] = version;
        dirty = true;
      }
    } else {
      version = versionForClient(st.clients, parentId, null, st.currentVersion);
      if (version && parentId && !st.clients[parentId]) {
        st.clients[parentId] = version;
        dirty = true;
      }
    }
  }

  if (dirty) {
    event.waitUntil(store.saveState(st));
  }

  const manifest = version ? st.manifests[version] : null;
  const decision = routeRequest({
    url: req.url,
    method: req.method,
    mode: req.mode,
    scope,
    manifest,
  });

  if (decision === "network" || !version || !manifest) {
    const netRes = await fetch(req);
    return withIsolationHeaders(netRes, req.url, scope, mtDisabled);
  }

  const rel = normalizeSitePath(req.url, scope);
  const manifestKey = resolveManifestPath(rel, manifest);
  if (!manifestKey) {
    const netRes = await fetch(req);
    return withIsolationHeaders(netRes, req.url, scope, mtDisabled);
  }

  const canonicalUrl = new URL(manifestKey, scope).href;
  const cache = await store.getVersionCache(version);

  const hit = await cache.match(canonicalUrl, { ignoreSearch: decision === "navigate" });
  if (hit) {
    return withIsolationHeaders(hit, req.url, scope, mtDisabled);
  }

  const netRes = await fetch(req);
  if (isCacheableResponse(netRes)) {
    const clone = netRes.clone();
    event.waitUntil(
      (async () => {
        const clean = await stripRedirected(clone);
        await cache.put(canonicalUrl, clean);
      })(),
    );
  }
  return withIsolationHeaders(netRes, req.url, scope, mtDisabled);
}

self.addEventListener("install", (event) => {
  event.waitUntil(self.skipWaiting());
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    (async () => {
      await self.clients.claim();
      await getStore().dropOldSchemaCaches();
      await pruneUnused(getOpsEnv());
    })(),
  );
});

self.addEventListener("fetch", (event) => {
  const req = event.request;
  if (req.method !== "GET") return;
  let parsed;
  try {
    parsed = new URL(req.url);
  } catch {
    return;
  }
  if (parsed.origin !== self.location.origin) return;
  if (parsed.searchParams.get("sw") === "0") return;
  event.respondWith(handleFetch(event));
});

self.addEventListener("message", (event) => {
  const msg = event.data;
  if (!msg || typeof msg !== "object") return;
  const replyPort = event.ports?.[0] ?? null;
  const sourceId = event.source?.id ?? null;

  const reply = (payload) => {
    if (replyPort) {
      try {
        replyPort.postMessage(payload);
      } catch {
        // Port already closed.
      }
    }
  };

  if (msg.type === "manifest") {
    const task = updateQueue.then(() => applyManifestUpdate(getOpsEnv(), msg.manifest, sourceId));
    updateQueue = task.catch(() => {});
    event.waitUntil(task.then((res) => reply(res)));
    return;
  }

  if (msg.type === "warm") {
    const task = updateQueue.then(() => warmUrls(getOpsEnv(), msg.urls, msg.manifest, sourceId));
    updateQueue = task.catch(() => {});
    event.waitUntil(task.then((res) => reply(res)));
    return;
  }

  if (msg.type === "prune") {
    event.waitUntil(pruneUnused(getOpsEnv()).then((pruned) => reply({ pruned })));
    return;
  }

  if (msg.type === "status") {
    event.waitUntil(
      (async () => {
        const st = await getStore().loadState();
        const names = await self.caches.keys();
        const cachedVersions = names.map(versionFromCacheName).filter(Boolean).sort();
        reply({
          schema: st.schema,
          currentVersion: st.currentVersion,
          clientVersion: sourceId ? st.clients[sourceId] ?? null : null,
          clients: { ...st.clients },
          cachedVersions,
        });
      })(),
    );
  }
});
