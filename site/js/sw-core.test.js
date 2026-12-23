import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  CACHE_PREFIX,
  ISOLATION_HEADERS,
  META_CACHE_NAME,
  SW_SCHEMA,
  cacheNameForVersion,
  isNeverCachedPath,
  isolationHeaders,
  normalizeSitePath,
  planUpdate,
  prunableVersions,
  resolveManifestPath,
  routeRequest,
  shouldAttemptRegistration,
  versionForClient,
  versionFromCacheName,
  withIsolationHeaders,
} from "./sw-core.js";
import {
  createSwStore,
  emptySwState,
  isCacheableResponse,
  metaStateUrl,
  runWithConcurrency,
  stripRedirected,
} from "./sw-store.js";
import {
  REFETCH_CONCURRENCY,
  applyManifestUpdate,
  pruneUnused,
  warmUrls,
} from "./sw-ops.js";
import {
  bootServiceWorker,
  collectPageResourceUrls,
} from "./sw-register.js";

const SCOPE = "https://example.github.io/simbiguity/";

function makeFakeCaches() {
  const stores = new Map();
  return {
    stores,
    async open(name) {
      if (!stores.has(name)) {
        stores.set(name, new Map());
      }
      const map = stores.get(name);
      return {
        async put(req, res) {
          const url = typeof req === "string" ? req : req.url;
          map.set(url, res.clone());
        },
        async match(req) {
          const url = typeof req === "string" ? req : req.url;
          const hit = map.get(url);
          return hit ? hit.clone() : undefined;
        },
        async keys() {
          return [...map.keys()].map((url) => ({ url }));
        },
      };
    },
    async keys() {
      return [...stores.keys()];
    },
    async delete(name) {
      return stores.delete(name);
    },
  };
}

describe("planUpdate", () => {
  // Required acceptance test: 3-file manifest with 1 changed cached file, 1 unchanged cached file, and 1 uncached file refetches 1 and copies 1.
  it("plan_update_refetches_only_changed_cached_files", () => {
    const oldManifest = {
      schema: 1,
      version: "v1",
      files: {
        "index.html": ["aaaa", 100],
        "js/shader.js": ["bbbb", 200],
        "demos/never-opened/index.html": ["cccc", 300],
      },
    };
    const newManifest = {
      schema: 1,
      version: "v2",
      files: {
        "index.html": ["aaaa", 100],
        "js/shader.js": ["dddd", 210],
        "demos/never-opened/index.html": ["eeee", 310],
      },
    };
    const cachedPaths = ["index.html", "js/shader.js"];
    const plan = planUpdate(oldManifest, newManifest, cachedPaths);

    assert.deepEqual(plan.copy, ["index.html"]);
    assert.deepEqual(plan.refetch, ["js/shader.js"]);
    assert.deepEqual(plan.drop, []);
  });

  // Drops cached paths removed from the new manifest and deduplicates unsorted inputs.
  it("drops removed files and handles null or duplicate cached paths", () => {
    const oldManifest = {
      version: "v1",
      files: {
        "a.js": ["h1", 10],
        "removed.js": ["h2", 20],
      },
    };
    const newManifest = {
      version: "v2",
      files: {
        "a.js": ["h1", 10],
        "added.js": ["h3", 30],
      },
    };
    const plan = planUpdate(oldManifest, newManifest, ["removed.js", "a.js", "a.js", ""]);
    assert.deepEqual(plan.copy, ["a.js"]);
    assert.deepEqual(plan.refetch, []);
    assert.deepEqual(plan.drop, ["removed.js"]);

    const fromNull = planUpdate(null, newManifest, ["a.js"]);
    assert.deepEqual(fromNull.refetch, ["a.js"]);
    assert.deepEqual(fromNull.copy, []);
  });
});

describe("versionForClient", () => {
  // Required acceptance test: an open page and its module worker keep the old version after the global current version switches.
  it("client_keeps_its_version_across_update", () => {
    const meta = {
      "page-1": "v1",
    };
    // Global current switched to v2, but page-1 stays on v1 and its spawned worker inherits v1.
    const pageVersion = versionForClient(meta, "page-1", null, "v2");
    const workerVersion = versionForClient(meta, "worker-1", "page-1", "v2");
    const newPageVersion = versionForClient(meta, "page-2", null, "v2");
    assert.equal(pageVersion, "v1");
    assert.equal(workerVersion, "v1");
    assert.equal(newPageVersion, "v2");
    const keptOldVersion = Number(pageVersion === "v1" && workerVersion === "v1");
    assert.equal(keptOldVersion, 1);
  });

  // Supports Map metadata and returns null when neither client nor current version is available.
  it("supports Map metadata and handles missing versions", () => {
    const map = new Map([["c1", "v3"]]);
    assert.equal(versionForClient(map, "c1", null, "v4"), "v3");
    assert.equal(versionForClient(map, "w1", "c1", "v4"), "v3");
    assert.equal(versionForClient(null, "c2", null, ""), null);
  });
});

describe("prunableVersions", () => {
  // Required acceptance test: old version caches are pruned once no live client maps to them.
  it("unused_version_cache_is_pruned", () => {
    const meta = {
      "old-tab": "v1",
      "live-tab": "v2",
    };
    // While old-tab is closed (not in liveClientIds), v1 is prunable and 0 old caches remain once pruned.
    const toPrune = prunableVersions(meta, ["live-tab"], "v2", ["v1", "v2"]);
    assert.deepEqual(toPrune, ["v1"]);
    const remaining = ["v1", "v2"].filter((v) => !toPrune.includes(v));
    const oldCachesRemaining = remaining.filter((v) => v !== "v2").length;
    assert.equal(oldCachesRemaining, 0);
    assert.deepEqual(remaining, ["v2"]);
  });

  // Keeps pinned versions for live clients and finds orphaned caches not listed in meta.
  it("retains live client versions and detects orphaned cache names", () => {
    const meta = new Map([
      ["tab-a", "v1"],
      ["tab-b", "v2"],
    ]);
    assert.deepEqual(prunableVersions(meta, ["tab-a", "tab-b"], "v3", ["v0", "v1", "v2", "v3"]), [
      "v0",
    ]);
    assert.deepEqual(prunableVersions(meta, ["tab-b"], "v3", ["v1", "v2", "v3"]), ["v1"]);
  });
});

describe("routeRequest", () => {
  const manifest = {
    version: "v1",
    files: {
      "index.html": ["h0", 10],
      "demos/dunes/index.html": ["h1", 20],
      "js/boot.js": ["h2", 30],
      "pkg/dunes.wasm": ["h3", 40],
    },
  };

  // Required acceptance test: status JSON and sw-manifest.json always route to network.
  it("status_json_and_manifest_always_network", () => {
    const urls = [
      `${SCOPE}status/bench.json`,
      `${SCOPE}status/report.json`,
      `${SCOPE}sw-manifest.json`,
      `${SCOPE}sw.js`,
    ];
    const decisions = urls.map((url) =>
      routeRequest({
        url,
        method: "GET",
        mode: "cors",
        scope: SCOPE,
        manifest,
      }),
    );
    for (const decision of decisions) {
      assert.equal(decision, "network");
    }
    const alwaysNetwork = Number(decisions.every((d) => d === "network"));
    assert.equal(alwaysNetwork, 1);
  });

  // Routes listed navigations and assets to cache while bypassing non-GET, cross-origin, opt-out, and unlisted URLs.
  it("routes listed assets and navigations and bypasses opt-out or cross-origin requests", () => {
    assert.equal(
      routeRequest({
        url: `${SCOPE}demos/dunes/`,
        method: "GET",
        mode: "navigate",
        scope: SCOPE,
        manifest,
      }),
      "navigate",
    );
    assert.equal(
      routeRequest({
        url: `${SCOPE}demos/dunes`,
        method: "GET",
        mode: "navigate",
        scope: SCOPE,
        manifest,
      }),
      "navigate",
    );
    assert.equal(
      routeRequest({
        url: `${SCOPE}pkg/dunes.wasm`,
        method: "GET",
        mode: "cors",
        scope: SCOPE,
        manifest,
      }),
      "cache",
    );
    assert.equal(
      routeRequest({
        url: `${SCOPE}demos/dunes/?sw=0`,
        method: "GET",
        mode: "navigate",
        scope: SCOPE,
        manifest,
      }),
      "network",
    );
    assert.equal(
      routeRequest({
        url: `${SCOPE}js/boot.js`,
        method: "POST",
        mode: "cors",
        scope: SCOPE,
        manifest,
      }),
      "network",
    );
    assert.equal(
      routeRequest({
        url: "https://other.example/js/boot.js",
        method: "GET",
        mode: "cors",
        scope: SCOPE,
        manifest,
      }),
      "network",
    );
    assert.equal(
      routeRequest({
        url: `${SCOPE}unlisted.js`,
        method: "GET",
        mode: "cors",
        scope: SCOPE,
        manifest,
      }),
      "network",
    );
  });
});

describe("sw-core path and registration helpers", () => {
  // Formats and parses versioned cache names cleanly while ignoring unrelated caches.
  it("round-trips cacheNameForVersion and versionFromCacheName", () => {
    const name = cacheNameForVersion("abc123");
    assert.equal(name, `${CACHE_PREFIX}abc123`);
    assert.equal(versionFromCacheName(name), "abc123");
    assert.equal(versionFromCacheName(CACHE_PREFIX), null);
    assert.equal(versionFromCacheName(META_CACHE_NAME), null);
    assert.equal(versionFromCacheName(null), null);
  });

  // Normalizes scope-relative URLs, directory indices, and rejects out-of-scope or malformed URLs.
  it("normalizes site paths and resolves extensionless demo directories", () => {
    assert.equal(normalizeSitePath(SCOPE, SCOPE), "index.html");
    assert.equal(normalizeSitePath("https://example.github.io/simbiguity", SCOPE), "index.html");
    assert.equal(normalizeSitePath(`${SCOPE}demos/dunes/?preset=1#still`, SCOPE), "demos/dunes/index.html");
    assert.equal(normalizeSitePath("https://example.github.io/other/", SCOPE), null);
    assert.equal(normalizeSitePath(`${SCOPE}%E0%A4%A`, SCOPE), null);

    const manifest = { files: { "demos/dunes/index.html": ["h", 1] } };
    assert.equal(resolveManifestPath("demos/dunes", manifest), "demos/dunes/index.html");
    assert.equal(resolveManifestPath("demos/dunes/index.html", manifest), "demos/dunes/index.html");
    assert.equal(resolveManifestPath("demos/missing", manifest), null);
    assert.equal(resolveManifestPath("demos/dunes", null), null);
  });

  // Flags status, tests, budgets, and empty paths as never cached.
  it("identifies never-cached paths accurately", () => {
    assert.equal(isNeverCachedPath(""), true);
    assert.equal(isNeverCachedPath("status/bench.json"), true);
    assert.equal(isNeverCachedPath("integration/test.js"), true);
    assert.equal(isNeverCachedPath("isolated-components/a.html"), true);
    assert.equal(isNeverCachedPath("pkg-budget/core.txt"), true);
    assert.equal(isNeverCachedPath("js/sw-core.test.js"), true);
    assert.equal(isNeverCachedPath("bench-budget.txt"), true);
    assert.equal(isNeverCachedPath("js/sw-core.js"), false);
  });

  // Gates registration so plain HTTP local previews skip probing unless opted in, HTTPS registers, and sw=0 unregisters.
  it("decides register, unregister, or skip in shouldAttemptRegistration", () => {
    assert.equal(shouldAttemptRegistration({ protocol: "https:", search: "" }), "register");
    assert.equal(shouldAttemptRegistration({ protocol: "https:", search: "?sw=0" }), "unregister");
    assert.equal(shouldAttemptRegistration({ protocol: "http:", search: "" }), "skip");
    assert.equal(shouldAttemptRegistration({ protocol: "http:", search: "?sw=1" }), "register");
    assert.equal(
      shouldAttemptRegistration({ protocol: "http:", search: "", hasController: true }),
      "register",
    );
    assert.equal(
      shouldAttemptRegistration({ protocol: "http:", search: "", optIn: true }),
      "register",
    );
    assert.equal(
      shouldAttemptRegistration({ protocol: "http:", search: "?sw=0", optIn: true }),
      "unregister",
    );
  });
});

describe("sw-store", () => {
  // Verifies metaStateUrl, emptySwState, isCacheableResponse, stripRedirected, and bounded concurrency execution.
  it("handles store utilities and bounded concurrency cleanly", async () => {
    assert.equal(metaStateUrl(SCOPE), `${SCOPE}__sw_meta__/state.json`);
    assert.deepEqual(emptySwState(), {
      schema: SW_SCHEMA,
      currentVersion: null,
      manifests: {},
      clients: {},
    });

    assert.equal(isCacheableResponse({ status: 200, type: "basic" }), true);
    assert.equal(isCacheableResponse({ status: 200, type: "default" }), true);
    assert.equal(isCacheableResponse({ status: 404, type: "basic" }), false);
    assert.equal(isCacheableResponse({ status: 200, type: "opaque" }), false);
    assert.equal(isCacheableResponse(null), false);

    const direct = new Response("ok", { status: 200 });
    assert.equal(await stripRedirected(direct), direct);

    const fakeRedirected = {
      redirected: true,
      status: 200,
      statusText: "OK",
      headers: new Headers({ "Content-Type": "text/plain" }),
      async arrayBuffer() {
        return new TextEncoder().encode("redirected-body").buffer;
      },
    };
    const stripped = await stripRedirected(fakeRedirected);
    assert.equal(stripped.redirected, false);
    assert.equal(await stripped.text(), "redirected-body");

    let active = 0;
    let peak = 0;
    const seen = [];
    await runWithConcurrency([1, 2, 3, 4, 5], 2, async (item) => {
      active += 1;
      peak = Math.max(peak, active);
      await new Promise((r) => setTimeout(r, 2));
      seen.push(item);
      active -= 1;
    });
    assert.ok(peak <= 2);
    assert.deepEqual(seen.sort((a, b) => a - b), [1, 2, 3, 4, 5]);
  });

  // Persists state across store restarts and drops all version caches when SW_SCHEMA changes.
  it("persists state and drops old caches on schema mismatch", async () => {
    const caches = makeFakeCaches();
    const store1 = createSwStore({ caches, scope: SCOPE });
    const st = await store1.loadState();
    st.currentVersion = "v1";
    st.clients["c1"] = "v1";
    await store1.saveState(st);

    const store2 = createSwStore({ caches, scope: SCOPE });
    const loaded = await store2.loadState();
    assert.equal(loaded.currentVersion, "v1");
    assert.equal(loaded.clients["c1"], "v1");

    // Seed an outdated schema record and a legacy version cache.
    const metaCache = await caches.open(META_CACHE_NAME);
    await metaCache.put(
      metaStateUrl(SCOPE),
      new Response(JSON.stringify({ schema: SW_SCHEMA + 99, currentVersion: "old" })),
    );
    await caches.open(cacheNameForVersion("old"));

    const store3 = createSwStore({ caches, scope: SCOPE });
    const dropped = await store3.dropOldSchemaCaches();
    assert.equal(dropped, true);
    assert.equal(caches.stores.has(cacheNameForVersion("old")), false);
    const fresh = await store3.loadState();
    assert.equal(fresh.currentVersion, null);
  });
});

describe("sw-ops", () => {
  // Copies unchanged cached files, refetches only changed files, pins live clients to old version, and prunes dead caches.
  it("applies incremental manifest updates atomically and rolls back on refetch error", async () => {
    assert.equal(REFETCH_CONCURRENCY, 6);
    const caches = makeFakeCaches();
    const store = createSwStore({ caches, scope: SCOPE });
    let liveClients = [{ id: "tab-1" }];
    const clients = {
      async matchAll() {
        return liveClients;
      },
    };
    const m1 = {
      schema: 1,
      version: "v1",
      files: {
        "index.html": ["h1", 5],
        "js/app.js": ["h2", 5],
      },
    };
    const m2 = {
      schema: 1,
      version: "v2",
      files: {
        "index.html": ["h1", 5],
        "js/app.js": ["h2-new", 6],
      },
    };

    const fetched = [];
    const env = {
      store,
      clients,
      caches,
      scope: SCOPE,
      log: () => {},
      fetchFn: async (url, init) => {
        fetched.push({ url, cache: init?.cache });
        return new Response("fresh-js", { status: 200 });
      },
    };

    const initRes = await applyManifestUpdate(env, m1, "tab-1");
    assert.equal(initRes.status, "initialized");
    assert.equal((await applyManifestUpdate(env, m1, "tab-1")).status, "unchanged");
    assert.equal((await applyManifestUpdate(env, null, "tab-1")).status, "ignored");

    const v1Cache = await store.getVersionCache("v1");
    await v1Cache.put(`${SCOPE}index.html`, new Response("index-v1", { status: 200 }));
    await v1Cache.put(`${SCOPE}js/app.js`, new Response("app-v1", { status: 200 }));

    // Failed refetch must abort and remove incomplete v2 cache while keeping v1 current.
    const failEnv = {
      ...env,
      fetchFn: async () => new Response("err", { status: 500 }),
    };
    const aborted = await applyManifestUpdate(failEnv, m2, "tab-1");
    assert.equal(aborted.status, "aborted");
    assert.equal(caches.stores.has(cacheNameForVersion("v2")), false);
    assert.equal((await store.loadState()).currentVersion, "v1");

    // Successful update copies index.html, refetches only js/app.js with cache: reload, keeps tab-1 on v1.
    const updated = await applyManifestUpdate(env, m2, "tab-1");
    assert.equal(updated.status, "updated");
    assert.equal(updated.copied, 1);
    assert.equal(updated.refetched, 1);
    assert.deepEqual(fetched, [{ url: `${SCOPE}js/app.js`, cache: "reload" }]);
    assert.equal((await store.loadState()).clients["tab-1"], "v1");
    assert.equal(caches.stores.has(cacheNameForVersion("v1")), true);

    // Closing tab-1 makes v1 prunable.
    liveClients = [];
    const pruned = await pruneUnused({ store, clients, caches });
    assert.deepEqual(pruned, ["v1"]);
    assert.equal(caches.stores.has(cacheNameForVersion("v1")), false);
  });

  // Warms only same-origin manifest-listed URLs not already cached using force-cache.
  it("warms listed same-origin resources and skips excluded or already-cached URLs", async () => {
    const caches = makeFakeCaches();
    const store = createSwStore({ caches, scope: SCOPE });
    const manifest = {
      schema: 1,
      version: "v1",
      files: {
        "index.html": ["h1", 5],
        "js/boot.js": ["h2", 5],
      },
    };
    const calls = [];
    const env = {
      store,
      scope: SCOPE,
      fetchFn: async (url, init) => {
        calls.push({ url, cache: init?.cache });
        return new Response("body", { status: 200 });
      },
    };

    const res = await warmUrls(
      env,
      [
        `${SCOPE}`,
        `${SCOPE}index.html`,
        `${SCOPE}js/boot.js`,
        `${SCOPE}status/bench.json`,
        "https://other.example/js/boot.js",
      ],
      manifest,
      "tab-1",
    );
    assert.equal(res.warmed, 2);
    assert.equal(res.version, "v1");
    assert.equal(calls.length, 2);
    assert.ok(calls.every((c) => c.cache === "force-cache"));

    // Second warm call is a no-op since both URLs are already cached.
    const res2 = await warmUrls(env, [`${SCOPE}index.html`, `${SCOPE}js/boot.js`], manifest, "tab-1");
    assert.equal(res2.warmed, 0);
  });
});

describe("sw-register helpers", () => {
  // Collects deduplicated same-origin resource URLs and returns unsupported in Node without window.
  it("collects same-origin page resources and handles non-browser environments", async () => {
    const fakeLoc = {
      href: `${SCOPE}demos/dunes/index.html`,
      origin: "https://example.github.io",
    };
    const fakePerf = {
      getEntriesByType(kind) {
        assert.equal(kind, "resource");
        return [
          { name: `${SCOPE}js/boot.js` },
          { name: `${SCOPE}js/boot.js` },
          { name: "https://cdn.other.example/font.woff2" },
          { name: "not-a-valid-url" },
        ];
      },
    };
    assert.deepEqual(collectPageResourceUrls(fakeLoc, fakePerf), [
      `${SCOPE}demos/dunes/index.html`,
      `${SCOPE}js/boot.js`,
    ]);

    const bootRes = await bootServiceWorker();
    assert.equal(bootRes.status, "unsupported");
  });
});

describe("isolationHeaders", () => {
  // Required acceptance test: returns all 3 COOP, COEP require-corp, and CORP headers for same-origin responses inside scope.
  it("isolation_headers_for_same_origin_responses", () => {
    const urls = [
      `${SCOPE}demos/fluids/`,
      `${SCOPE}demos/fluids/index.html`,
      `${SCOPE}pkg/simbiguity_fluids_wasm.mt.wasm`,
      `${SCOPE}js/engines/wasm-threads.js`,
    ];
    for (const url of urls) {
      const headers = isolationHeaders(url, SCOPE, false);
      assert.equal(Object.keys(headers).length, 3);
      assert.equal(headers["Cross-Origin-Opener-Policy"], "same-origin");
      assert.equal(headers["Cross-Origin-Embedder-Policy"], "require-corp");
      assert.equal(headers["Cross-Origin-Resource-Policy"], "same-origin");
    }
    assert.deepEqual(ISOLATION_HEADERS, {
      "Cross-Origin-Opener-Policy": "same-origin",
      "Cross-Origin-Embedder-Policy": "require-corp",
      "Cross-Origin-Resource-Policy": "same-origin",
    });
  });

  // Required acceptance test: returns 0 headers for cross-origin URLs, out-of-scope URLs, mt=0 query param, or mtDisabled flag.
  it("isolation_headers_skip_cross_origin_and_mt_off", () => {
    assert.deepEqual(isolationHeaders("https://other.example/app.js", SCOPE, false), {});
    assert.deepEqual(isolationHeaders("https://example.github.io/other/index.html", SCOPE, false), {});
    assert.deepEqual(isolationHeaders(`${SCOPE}demos/fluids/?mt=0`, SCOPE, false), {});
    assert.deepEqual(isolationHeaders(`${SCOPE}demos/fluids/`, SCOPE, true), {});
    assert.equal(Object.keys(isolationHeaders("not a url", ":::bad", false)).length, 0);
  });

  // Copies a response with isolation headers while preserving Content-Type and skipping opaque or null-body responses.
  it("withIsolationHeaders preserves Content-Type and skips opaque or 204 responses", async () => {
    const wasmResp = new Response(new Uint8Array([0, 97, 115, 109]), {
      status: 200,
      headers: { "Content-Type": "application/wasm" },
    });
    const isolated = withIsolationHeaders(wasmResp, `${SCOPE}pkg/fluids.mt.wasm`, SCOPE, false);
    assert.equal(isolated.headers.get("Content-Type"), "application/wasm");
    assert.equal(isolated.headers.get("Cross-Origin-Opener-Policy"), "same-origin");
    assert.equal(isolated.headers.get("Cross-Origin-Embedder-Policy"), "require-corp");
    assert.equal(isolated.headers.get("Cross-Origin-Resource-Policy"), "same-origin");
    assert.deepEqual(new Uint8Array(await isolated.arrayBuffer()), new Uint8Array([0, 97, 115, 109]));

    const skipped = withIsolationHeaders(wasmResp, `${SCOPE}demos/fluids/?mt=0`, SCOPE, false);
    assert.equal(skipped, wasmResp);

    const noContent = new Response(null, { status: 204 });
    const isolated204 = withIsolationHeaders(noContent, `${SCOPE}demos/fluids/`, SCOPE, false);
    assert.equal(isolated204.status, 204);
    assert.equal(isolated204.headers.get("Cross-Origin-Opener-Policy"), "same-origin");

    const opaque = { status: 0, type: "opaque", headers: new Headers() };
    assert.equal(withIsolationHeaders(opaque, `${SCOPE}demos/fluids/`, SCOPE, false), opaque);
    assert.equal(withIsolationHeaders(null, `${SCOPE}demos/fluids/`, SCOPE, false), null);
  });
});
