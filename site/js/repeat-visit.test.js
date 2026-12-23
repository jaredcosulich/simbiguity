import { describe, it, before } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

import { parseCliArgs } from "../../scripts/browser-bench/args.js";
import { startStaticServer } from "../../scripts/browser-bench/server.js";
import {
  REPEAT_VISIT_NETWORK,
  computeMeanAbsPixelDiff,
  computeRepeatVisitRatios,
  generateTempSiteManifest,
  mergeRepeatVisitIntoBench,
  relPathFromSiteUrl,
  sha256Hex16,
} from "../../scripts/browser-bench/repeat-visit-metrics.js";
import {
  applyNetworkConditions,
  installManifestRoute,
  measureStillFrameParity,
  verifyCacheHashesInContext,
  waitForDemoReady,
} from "../../scripts/browser-bench/repeat-visit-verify.js";
import { runRepeatVisitBench } from "../../scripts/browser-bench/repeat-visit.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");

function crc32(buf) {
  let crc = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    crc ^= buf[i];
    for (let j = 0; j < 8; j++) {
      crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
    }
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const typeBuf = Buffer.from(type, "ascii");
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0);
  return Buffer.concat([len, typeBuf, data, crcBuf]);
}

function encodeSolidRgbPng(width, height, r, g, b) {
  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 2; // RGB
  const raw = Buffer.alloc((1 + width * 3) * height);
  for (let y = 0; y < height; y++) {
    const row = y * (1 + width * 3);
    raw[row] = 0;
    for (let x = 0; x < width; x++) {
      raw[row + 1 + x * 3] = r;
      raw[row + 2 + x * 3] = g;
      raw[row + 3 + x * 3] = b;
    }
  }
  return Buffer.concat([
    sig,
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", zlib.deflateSync(raw)),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
}

describe("repeat-visit CLI args", () => {
  // Parses comma-separated demo slugs for --repeat-visit and rejects empty values.
  it("parses repeat-visit demo lists and rejects missing or blank slugs", () => {
    const def = parseCliArgs([]);
    assert.deepEqual(def.repeatVisitDemos, []);

    const parsed = parseCliArgs(["--repeat-visit", "flagship-room, dunes"]);
    assert.deepEqual(parsed.repeatVisitDemos, ["flagship-room", "dunes"]);

    const multi = parseCliArgs([
      "--repeat-visit",
      "flagship-room",
      "--repeat-visit",
      "dunes,glaciers",
    ]);
    assert.deepEqual(multi.repeatVisitDemos, ["flagship-room", "dunes", "glaciers"]);

    assert.throws(() => parseCliArgs(["--repeat-visit"]));
    assert.throws(() => parseCliArgs(["--repeat-visit", "   "]));
    assert.throws(() => parseCliArgs(["--repeat-visit", " , "]));
  });
});

describe("static server GitHub Pages headers", () => {
  // Serves Cache-Control, strong SHA-256 ETag, 304 Not Modified on matching If-None-Match, and tracks stats.
  it("serves Pages Cache-Control and ETag with 304 revalidation and stats tracking", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pages-server-test-"));
    fs.writeFileSync(path.join(dir, "hello.txt"), "abc");
    const srv = await startStaticServer(dir, { pagesHeaders: true });
    try {
      const url = `http://127.0.0.1:${srv.port}/hello.txt`;
      const res1 = await fetch(url);
      assert.equal(res1.status, 200);
      assert.equal(res1.headers.get("cache-control"), "max-age=600");
      const etag = res1.headers.get("etag");
      assert.equal(etag, "\"ba7816bf8f01cfea\"");

      // Revalidation with matching ETag returns 304 Not Modified.
      srv.setCacheControl("no-cache");
      const res2 = await fetch(url, { headers: { "If-None-Match": etag } });
      assert.equal(res2.status, 304);
      assert.equal(res2.headers.get("cache-control"), "no-cache");

      const stats = srv.getStats();
      assert.equal(stats.status200, 1);
      assert.equal(stats.status304, 1);

      srv.resetStats();
      assert.equal(srv.getStats().total, 0);
    } finally {
      await srv.close();
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("repeat-visit-metrics", () => {
  // Hashes buffers to 16 hex chars, extracts site-relative paths, and computes speedup ratios.
  it("computes sha256Hex16, relPathFromSiteUrl, and repeat-visit timing ratios", () => {
    assert.equal(REPEAT_VISIT_NETWORK.downMbps, 20);
    assert.equal(REPEAT_VISIT_NETWORK.rttMs, 60);
    assert.equal(sha256Hex16(Buffer.from("abc")), "ba7816bf8f01cfea");

    const scope = "http://127.0.0.1:8080/site/";
    assert.equal(relPathFromSiteUrl(`${scope}demos/dunes/`, scope), "demos/dunes/index.html");
    assert.equal(relPathFromSiteUrl(`${scope}js/boot.js?v=1`, scope), "js/boot.js");
    assert.equal(relPathFromSiteUrl("http://other.local/site/js/boot.js", scope), null);
    assert.equal(relPathFromSiteUrl("not-a-url", scope), null);

    const ratios = computeRepeatVisitRatios({
      coldReadyMs: 510,
      firstVisitNoSwReadyMs: 500,
      revalidateReadyMs: 1200,
      revalidateDomContentLoadedMs: 600,
      warmReadyMs: 300,
      warmDomContentLoadedMs: 100,
    });
    assert.equal(ratios.speedupVsRevalidate, 4);
    assert.equal(ratios.domContentLoadedSpeedup, 6);
    assert.equal(ratios.firstVisitOverheadRatio, 1.02);

    const zero = computeRepeatVisitRatios({
      coldReadyMs: 100,
      firstVisitNoSwReadyMs: 0,
      revalidateReadyMs: 100,
      revalidateDomContentLoadedMs: 50,
      warmReadyMs: 0,
      warmDomContentLoadedMs: 0,
    });
    assert.equal(zero.speedupVsRevalidate, null);
    assert.equal(zero.domContentLoadedSpeedup, null);
    assert.equal(zero.firstVisitOverheadRatio, null);
  });

  // Computes exact mean absolute RGB pixel difference and rejects mismatched image dimensions.
  it("computes mean absolute RGB pixel difference for identical and shifted PNGs", () => {
    const black = encodeSolidRgbPng(2, 2, 0, 0, 0);
    const shifted = encodeSolidRgbPng(2, 2, 3, 6, 9);
    const bigger = encodeSolidRgbPng(3, 2, 0, 0, 0);

    assert.equal(computeMeanAbsPixelDiff(black, black), 0);
    assert.equal(computeMeanAbsPixelDiff(black, shifted), 6);
    assert.throws(() => computeMeanAbsPixelDiff(black, bigger));
  });

  // Replaces any previous repeatVisit row while preserving existing benchmark entries and computing median/p95.
  it("merges repeatVisit summary into bench.json without dropping other entries", () => {
    const existing = [
      { name: "physics.step", medianUs: 100, p95Us: 120 },
      { name: "repeatVisit", kind: "repeat-visit", medianUs: 1, p95Us: 1 },
    ];
    const summary = {
      manifestVersion: "abc",
      demos: {
        dunes: { warmReadyMs: 250 },
        "flagship-room": { warmReadyMs: 600 },
      },
    };
    const merged = mergeRepeatVisitIntoBench(existing, summary);
    assert.equal(merged.length, 2);
    assert.equal(merged[0].name, "physics.step");
    assert.equal(merged[1].name, "repeatVisit");
    assert.equal(merged[1].medianUs, 600000);
    assert.equal(merged[1].p95Us, 600000);
    assert.equal(merged[1].repeatVisit.manifestVersion, "abc");

    const emptyMerged = mergeRepeatVisitIntoBench(null, { demos: {} });
    assert.equal(emptyMerged.length, 1);
    assert.equal(emptyMerged[0].medianUs, 0);
  });

  // Invokes xtask site-manifest to generate a real temporary manifest from site/.
  it("generates a deterministic temporary manifest via xtask site-manifest", () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "repeat-manifest-test-"));
    try {
      const outPath = path.join(dir, "sw-manifest.json");
      const manifest = generateTempSiteManifest(REPO_ROOT, outPath);
      assert.equal(manifest.schema, 1);
      assert.equal(typeof manifest.version, "string");
      assert.equal(manifest.version.length, 16);
      assert.ok(manifest.files["index.html"]);
      assert.equal(manifest.files["status/bench.json"], undefined);
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("repeat-visit-verify helpers", () => {
  // Configures CDP network emulation, manifest fulfillment route, ready polling, and cache hash comparison.
  it("wires CDP throttling, manifest route, demo ready wait, and cache hash checks", async () => {
    const cdpCalls = [];
    const fakeCdp = {
      async send(method, params) {
        cdpCalls.push({ method, params });
      },
    };
    await applyNetworkConditions(fakeCdp, { offline: false, throttled: true });
    assert.equal(cdpCalls[0].method, "Network.enable");
    assert.equal(cdpCalls[1].params.latency, REPEAT_VISIT_NETWORK.rttMs);

    await applyNetworkConditions(fakeCdp, { offline: true, throttled: false });
    assert.equal(cdpCalls[3].params.offline, true);
    assert.equal(cdpCalls[3].params.downloadThroughput, -1);

    let routedUrl = null;
    let fulfilled = null;
    const fakePage = {
      async route(url, handler) {
        routedUrl = url;
        await handler({
          async fulfill(payload) {
            fulfilled = payload;
          },
        });
      },
      async waitForFunction(_fn, opts) {
        assert.equal(opts.timeout, 1234);
      },
      async evaluate() {
        return [
          { url: "http://127.0.0.1:9999/site/index.html", hash16: "aaaa", bytes: 10 },
          { url: "http://127.0.0.1:9999/site/bad.js", hash16: "wrong", bytes: 5 },
          { url: "http://127.0.0.1:9999/site/unlisted.js", hash16: "0000", bytes: 1 },
        ];
      },
    };

    await installManifestRoute(fakePage, 9999, "{\"version\":\"v1\"}");
    assert.equal(routedUrl, "http://127.0.0.1:9999/site/sw-manifest.json");
    assert.equal(fulfilled.status, 200);
    await waitForDemoReady(fakePage, 1234);

    const verify = await verifyCacheHashesInContext(
      fakePage,
      {
        version: "v1",
        files: {
          "index.html": ["aaaa", 10],
          "bad.js": ["expected", 5],
        },
      },
      "http://127.0.0.1:9999/site/",
    );
    assert.equal(verify.checked, 2);
    assert.equal(verify.mismatches.length, 2);
  });

  // Exercises measureStillFrameParity and runRepeatVisitBench end-to-end against a deterministic fake Playwright browser.
  it("measures still-frame parity and executes runRepeatVisitBench with a mocked browser", async () => {
    const pngNet = encodeSolidRgbPng(2, 2, 10, 20, 30);
    const pngSw = encodeSolidRgbPng(2, 2, 10, 20, 30);
    const makeFakeBrowser = (secondPng) => {
      let screenshotIdx = 0;
      const makePage = () => ({
        async route(_url, _handler) {},
        async goto(_url) {},
        async waitForFunction() {},
        async waitForTimeout() {},
        async evaluate() {
          return [];
        },
        locator() {
          return {
            first() {
              return {
                async screenshot() {
                  return screenshotIdx++ === 0 ? pngNet : secondPng;
                },
              };
            },
          };
        },
        async close() {},
      });
      return {
        version: () => "mock-1.0",
        async newContext() {
          return {
            async addInitScript() {},
            async newPage() {
              return makePage();
            },
            async newCDPSession() {
              return {
                async send() {
                  return {};
                },
                on() {},
              };
            },
            async setOffline() {},
            async close() {},
          };
        },
        async close() {},
      };
    };

    const parity = await measureStillFrameParity(
      makeFakeBrowser(pngSw),
      9999,
      "glaciers",
      "{\"version\":\"v1\",\"files\":{}}",
      5000,
    );
    assert.equal(parity.slug, "glaciers");
    assert.equal(parity.meanAbsDiff, 0);

    const outDir = fs.mkdtempSync(path.join(os.tmpdir(), "repeat-bench-mock-"));
    try {
      const outPath = path.join(outDir, "bench.json");
      fs.writeFileSync(outPath, JSON.stringify([{ name: "existing", medianUs: 10, p95Us: 20 }]));
      const summary = await runRepeatVisitBench(
        { repeatVisitDemos: ["dunes"], out: outPath, timeoutMs: 5000, headed: false },
        REPO_ROOT,
        {
          loadPlaywright: () => ({
            chromium: {
              async launch() {
                return makeFakeBrowser(pngSw);
              },
            },
          }),
        },
      );
      assert.equal(summary.browser, "Chromium mock-1.0");
      assert.equal(summary.stillFrameDiff.meanAbsDiff, 0);
      assert.ok(summary.demos.dunes);
      assert.equal(summary.demos.dunes.offlineReady, true);

      const written = JSON.parse(fs.readFileSync(outPath, "utf8"));
      assert.equal(written.length, 2);
      assert.equal(written[0].name, "existing");
      assert.equal(written[1].name, "repeatVisit");
    } finally {
      fs.rmSync(outDir, { recursive: true, force: true });
    }
  });
});

function loadPlaywrightForAcceptance() {
  const require = createRequire(import.meta.url);
  for (const id of ["playwright", "/usr/lib/node_modules/playwright"]) {
    try {
      return require(id);
    } catch {
      // Try next candidate path.
    }
  }
  throw new Error("playwright package not found");
}

describe("repeat-visit Chromium acceptance invariants", () => {
  let summary = null;

  before(async () => {
    const outDir = fs.mkdtempSync(path.join(os.tmpdir(), "repeat-accept-"));
    try {
      const outPath = path.join(outDir, "bench.json");
      summary = await runRepeatVisitBench(
        {
          repeatVisitDemos: ["flagship-room", "dunes"],
          out: outPath,
          timeoutMs: 60000,
          headed: false,
        },
        REPO_ROOT,
        { loadPlaywright: loadPlaywrightForAcceptance },
      );
    } finally {
      fs.rmSync(outDir, { recursive: true, force: true });
    }
  });

  // Acceptance invariant: warm repeat visits on flagship-room and dunes transfer <= 0.01 MB over the network before dataset.ready.
  it("repeat_visit_network_bytes_before_ready", () => {
    assert.ok(summary.demos["flagship-room"].networkMbBeforeReady <= 0.01);
    assert.ok(summary.demos.dunes.networkMbBeforeReady <= 0.01);
  });

  // Acceptance invariant: flagship-room and dunes both reach dataset.ready offline from the service-worker cache with HTTP cache cleared.
  it("offline_repeat_visit_reaches_ready", () => {
    const bothOfflineReady = Number(
      summary.demos["flagship-room"].offlineReady && summary.demos.dunes.offlineReady,
    );
    assert.equal(bothOfflineReady, 1);
  });

  // Acceptance invariant: every service-worker response and versioned cache entry matches the SHA-256 hash in sw-manifest.json.
  it("sw_served_bytes_match_manifest_hash", () => {
    const allMatch = Number(
      summary.demos["flagship-room"].servedBytesMatchManifest &&
        summary.demos.dunes.servedBytesMatchManifest,
    );
    assert.equal(allMatch, 1);
  });

  // Acceptance invariant: warm service-worker still frame of glaciers matches the network frame within <= 0.5 mean abs RGB pixel diff.
  it("sw_warm_still_frame_matches_network_frame", () => {
    assert.equal(summary.stillFrameDiff.slug, "glaciers");
    assert.ok(summary.stillFrameDiff.meanAbsDiff <= 0.5);
  });
});
