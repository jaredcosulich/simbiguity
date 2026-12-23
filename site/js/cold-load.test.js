// Unit tests for the pure cold-load critical-path summariser, comparison
// aggregator, ASCII table formatter, CLI mode parsing, and pixel comparator.

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import { parseCliArgs } from "../../scripts/browser-bench/args.js";
import {
  buildReadyObserverInitScript,
  captureStillFramePixels,
  isSoftwareGlRenderer,
  probeBrowserGlRenderer,
  startInstrumentedServer,
} from "../../scripts/browser-bench/load-server.js";
import {
  DEFAULT_DOWNLOAD_BYTES_PER_SEC,
  DEFAULT_LATENCY_MS,
  diffRgbaPixels,
  formatLoadTable,
  round2,
  summarizeLoadComparison,
  summarizeLoadEntries,
} from "../../scripts/browser-bench/load-summary.js";

describe("summarizeLoadEntries", () => {
  // Reports wasm/shader overlap spans, wasm start delay after HTML, transferred bytes, and estimated network wave count on a recorded entry list.
  it("load_summary_reports_overlap_and_round_trips", () => {
    const serial = summarizeLoadEntries({
      nav: { responseEnd: 51, transferSize: 4000 },
      resources: [
        { name: "http://127.0.0.1/demo.js", startTime: 52, responseEnd: 110, transferSize: 5000 },
        { name: "http://127.0.0.1/bridge.js", startTime: 112, responseEnd: 220, transferSize: 6000 },
        { name: "http://127.0.0.1/glaciers.wasm", startTime: 379, responseEnd: 477, transferSize: 120000 },
        { name: "http://127.0.0.1/shaders/sky.vert", startTime: 478, responseEnd: 620, transferSize: 3000 },
        { name: "http://127.0.0.1/shaders/sky.frag", startTime: 479, responseEnd: 798, transferSize: 7000 },
      ],
      marks: { "simbiguity:main": 369 },
      readyMs: 1109,
      latencyMs: 40,
    });

    assert.equal(serial.htmlEnd, 51);
    assert.equal(serial.graphEnd, 220);
    assert.equal(serial.wasmStartAfterHtmlMs, 328);
    assert.equal(serial.wasmOverlapMs, 0);
    assert.equal(serial.shaderOverlapMs, 0);
    assert.equal(serial.firstPicture, 1109);
    assert.equal(serial.bytes, 145000);
    assert.equal(serial.estimatedRoundTrips, 5);
    assert.deepEqual(serial.flags, []);

    const parallel = summarizeLoadEntries({
      nav: { responseEnd: 51, transferSize: 4500 },
      resources: [
        { name: "http://127.0.0.1/early-start.js", startTime: 53, responseEnd: 100, transferSize: 3000 },
        { name: "http://127.0.0.1/demo.js", startTime: 54, responseEnd: 190, transferSize: 5000 },
        { name: "http://127.0.0.1/glaciers.simd.wasm", startTime: 101, responseEnd: 210, transferSize: 120000 },
        { name: "http://127.0.0.1/shaders/sky.vert", startTime: 102, responseEnd: 230, transferSize: 3000 },
        { name: "http://127.0.0.1/shaders/sky.frag", startTime: 103, responseEnd: 260, transferSize: 7000 },
      ],
      marks: { "simbiguity:early-start": 100, "simbiguity:main": 195 },
      readyMs: 720,
      latencyMs: 40,
    });

    assert.equal(parallel.wasmStartAfterHtmlMs, 50);
    assert.equal(parallel.wasmOverlapMs, 89);
    assert.equal(parallel.shaderOverlapMs, 108);
    assert.ok(parallel.estimatedRoundTrips < serial.estimatedRoundTrips);
    assert.equal(parallel.wasmCount, 1);
    assert.equal(parallel.shaderCount, 2);
  });

  // Flags unused link-preload console warnings and missing ready signals cleanly, and prefers flagship:first-picture mark when present.
  it("load_summary_flags_unused_preloads", () => {
    const flagged = summarizeLoadEntries({
      nav: { responseEnd: 40, encodedBodySize: 2000 },
      resources: [],
      marks: {},
      readyMs: null,
      unusedPreloadWarnings: 2,
    });
    assert.equal(flagged.unusedPreloadWarnings, 2);
    assert.deepEqual(flagged.flags, ["unused-preload", "no-ready-signal"]);

    const flagship = summarizeLoadEntries({
      nav: { responseEnd: 50, transferSize: 1000 },
      resources: [],
      marks: { "flagship:first-picture": 1234.567 },
      readyMs: 1800,
      cdpBytes: 98765.4,
    });
    assert.equal(flagship.firstPicture, 1234.57);
    assert.equal(flagship.bytes, 98765);
    assert.deepEqual(flagship.flags, []);
  });
});

describe("summarizeLoadComparison and formatLoadTable", () => {
  // Aggregates before/after medians, named demo rows, byte growth, ASCII table output, CLI load mode flags, and RGBA pixel differences accurately.
  it("aggregates medians named demos ASCII table CLI mode and RGBA pixel diffs", () => {
    assert.equal(round2(1.236), 1.24);
    assert.equal(round2(Number.NaN), null);

    const cli = parseCliArgs(["--mode", "load", "--latency", "40", "--demos", "glaciers,dunes"]);
    assert.equal(cli.mode, "load");
    assert.equal(cli.latencyMs, 40);
    assert.equal(cli.out, "target/browser-bench/load.json");
    assert.deepEqual(cli.demos, ["glaciers", "dunes"]);
    assert.throws(() => parseCliArgs(["--mode", "invalid"]));

    const demos = [
      {
        slug: "glaciers",
        before: { firstPicture: 1100, bytes: 500000, unusedPreloadWarnings: 0 },
        after: { firstPicture: 740, bytes: 501000, wasmStartAfterHtmlMs: 48, unusedPreloadWarnings: 0 },
        deltaMs: 360,
        bytesGrowthPct: 0.2,
      },
      {
        slug: "dunes",
        before: { firstPicture: 1000, bytes: 400000, unusedPreloadWarnings: 0 },
        after: { firstPicture: 680, bytes: 400000, wasmStartAfterHtmlMs: 46, unusedPreloadWarnings: 0 },
        deltaMs: 320,
        bytesGrowthPct: 0,
      },
      {
        slug: "no-ready",
        before: { firstPicture: null, bytes: 100000, unusedPreloadWarnings: 0 },
        after: { firstPicture: null, bytes: 100000, wasmStartAfterHtmlMs: null, unusedPreloadWarnings: 0 },
        deltaMs: null,
        bytesGrowthPct: 0,
      },
    ];

    const summary = summarizeLoadComparison(demos, { latencyMs: DEFAULT_LATENCY_MS });
    assert.equal(summary.demosMeasured, 3);
    assert.equal(summary.demosWithReadySignal, 2);
    assert.equal(summary.medianBeforeMs, 1050);
    assert.equal(summary.medianAfterMs, 710);
    assert.equal(summary.totalUnusedPreloadWarnings, 0);
    assert.equal(summary.maxBytesGrowthPct, 0.2);
    assert.equal(summary.named.glaciers.afterMs, 740);
    assert.equal(summary.named.dunes.afterMs, 680);

    const table = formatLoadTable({
      config: { latencyMs: DEFAULT_LATENCY_MS, downloadBytesPerSec: DEFAULT_DOWNLOAD_BYTES_PER_SEC },
      demos,
      summary,
    });
    assert.match(table, /glaciers/);
    assert.match(table, /Median \(2\/3 ready\)/);

    const a = { hash: "aaa", buf: Buffer.from([10, 20, 30, 255, 40, 50, 60, 255]) };
    const same = { hash: "aaa", buf: Buffer.from([10, 20, 30, 255, 40, 50, 60, 255]) };
    const oneDiff = { hash: "bbb", buf: Buffer.from([10, 20, 30, 255, 41, 50, 60, 255]) };
    assert.equal(diffRgbaPixels(a, same), 0);
    assert.equal(diffRgbaPixels(a, oneDiff), 1);
    assert.equal(diffRgbaPixels({ hash: "x" }, { hash: "x" }), 0);
    assert.equal(diffRgbaPixels({ hash: "x" }, { hash: "y" }), 1);
  });

  // Acceptance invariant cold_load_bytes_growth: verifies every demo in site/demos/ keeps preload-block HTML overhead within <= 0 +/- 1% of total demo transfer bytes, and confirms startInstrumentedServer strips the preload block on ?early=0.
  it("cold_load_bytes_growth", async () => {
    const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
    const demosDir = path.join(repoRoot, "site", "demos");
    const shadersDir = path.join(repoRoot, "site", "js", "shaders");
    const earlyStartPath = path.join(repoRoot, "site", "js", "early-start.js");
    const earlyStartBytes = fs.statSync(earlyStartPath).size;
    const blockRe = /<!-- simbiguity:preload:begin -->[\s\S]*?<!-- simbiguity:preload:end -->\r?\n?/;
    const slugs = fs.readdirSync(demosDir).filter((name) =>
      fs.existsSync(path.join(demosDir, name, "index.html")),
    ).sort();
    assert.ok(slugs.length >= 78, `expected at least 78 demos, found ${slugs.length}`);

    const worst = [];
    for (const slug of slugs) {
      const demoDir = path.join(demosDir, slug);
      const html = fs.readFileSync(path.join(demoDir, "index.html"), "utf8");
      const match = html.match(blockRe);
      assert.ok(match, `demo ${slug} missing generated preload block`);
      const blockBytes = Buffer.byteLength(match[0], "utf8");
      let baseBytes = Buffer.byteLength(html, "utf8") - blockBytes;

      const seenFiles = new Set();
      const addFile = (p) => {
        const resolved = path.resolve(p);
        if (seenFiles.has(resolved) || !fs.existsSync(resolved) || !fs.statSync(resolved).isFile()) return;
        seenFiles.add(resolved);
        baseBytes += fs.statSync(resolved).size;
      };

      // Linked stylesheets in the demo HTML.
      for (const m of html.matchAll(/<link[^>]+rel=["']?stylesheet["']?[^>]+href=["']?([^"'>\s]+)/gi)) {
        addFile(path.join(demoDir, m[1]));
      }
      // Static JS modules from preload links plus early-start.js (imported by bridge.js).
      for (const m of match[0].matchAll(/href=["']?([^"'>\s]+)/g)) {
        addFile(path.join(demoDir, m[1]));
      }
      if (match[0].includes("early-start.js")) {
        baseBytes += seenFiles.has(path.resolve(earlyStartPath)) ? 0 : earlyStartBytes;
      }
      // Engine WASM and WebGL2 shaders declared in the manifest.
      const manifestMatch = match[0].match(/id=["']?simbiguity-early["']?[^>]*>([^<]+)</);
      if (manifestMatch) {
        const manifest = JSON.parse(manifestMatch[1]);
        for (const w of manifest.wasm ?? []) {
          const simd = path.join(demoDir, w.replace(/\.wasm$/, ".simd.wasm"));
          const scalar = path.join(demoDir, w);
          addFile(fs.existsSync(simd) ? simd : scalar);
        }
        for (const sh of manifest.shaders ?? []) {
          addFile(path.join(shadersDir, sh));
        }
      }

      const growthPct = baseBytes > 0 ? (blockBytes / baseBytes) * 100 : 0;
      worst.push({ slug, growthPct });
      assert.ok(
        growthPct <= 1.0,
        `demo ${slug} preload byte growth ${growthPct.toFixed(2)}% exceeds <= 1.0% tolerance (${blockBytes} B / ${baseBytes} B)`,
      );
    }
    assert.equal(worst.length, slugs.length);

    // Spot-check live HTTP byte overhead via startInstrumentedServer on glaciers.
    const srv = await startInstrumentedServer(repoRoot);
    try {
      srv.resetStats();
      await fetch(`http://127.0.0.1:${srv.port}/site/demos/glaciers/index.html?early=0`);
      const beforeHtmlBytes = srv.readStats().bytes;
      srv.resetStats();
      await fetch(`http://127.0.0.1:${srv.port}/site/demos/glaciers/index.html`);
      const afterHtmlBytes = srv.readStats().bytes;
      assert.ok(afterHtmlBytes > beforeHtmlBytes, "expected preload block to be served when early is enabled");
    } finally {
      await srv.close();
    }
  });
});

describe("load-server helpers", () => {
  // Detects software WebGL rasterizer strings, builds valid ready-observer init script, and strips preload blocks on ?early=0 while counting bytes and .wasm requests.
  it("detects software GL renderers strips preload blocks on early=0 and counts bytes", async () => {
    assert.equal(isSoftwareGlRenderer("ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device))"), true);
    assert.equal(isSoftwareGlRenderer("llvmpipe (LLVM 15.0.7, 256 bits)"), true);
    assert.equal(isSoftwareGlRenderer("ANGLE (Apple, Apple M3 Pro, OpenGL 4.1)"), false);
    assert.equal(isSoftwareGlRenderer(null), false);

    const script = buildReadyObserverInitScript();
    assert.ok(script.includes("__loadBenchReadyMs"));
    assert.ok(script.includes("data-ready"));
    assert.doesNotThrow(() => new Function(script));

    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "cold-load-srv-"));
    try {
      fs.writeFileSync(
        path.join(dir, "index.html"),
        "<html><head><!-- simbiguity:preload:begin --><link rel=modulepreload href=a.js><!-- simbiguity:preload:end --></head><body>ok</body></html>",
      );
      fs.writeFileSync(path.join(dir, "mod.wasm"), Uint8Array.of(0, 97, 115, 109));
      const srv = await startInstrumentedServer(dir);
      try {
        const withEarly = await (await fetch(`http://127.0.0.1:${srv.port}/index.html`)).text();
        assert.ok(withEarly.includes("modulepreload"));
        assert.equal(srv.readStats().wasmRequests, 0);

        srv.resetStats();
        const withoutEarly = await (await fetch(`http://127.0.0.1:${srv.port}/index.html?early=0`)).text();
        assert.equal(withoutEarly.includes("modulepreload"), false);
        assert.ok(withoutEarly.includes("<body>ok</body>"));

        const wasmRes = await fetch(`http://127.0.0.1:${srv.port}/mod.wasm`);
        assert.equal(wasmRes.status, 200);
        assert.equal(srv.readStats().wasmRequests, 1);
        assert.ok(srv.readStats().bytes > 4);

        const missRes = await fetch(`http://127.0.0.1:${srv.port}/nope.js`);
        assert.equal(missRes.status, 404);
      } finally {
        await srv.close();
      }
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  // Captures RGBA and dataUrl still frames and probes hardware vs software WebGL renderer strings through fake browser contexts.
  it("captures still frame pixels and probes WebGL renderer strings cleanly", async () => {
    const visitedUrls = [];
    let evalCalls = 0;
    let closedContexts = 0;
    const makeBrowser = (evalResults) => ({
      async newContext() {
        return {
          async newPage() {
            return {
              async goto(url) { visitedUrls.push(url); },
              async waitForFunction() {},
              async evaluate() { return evalResults[evalCalls++]; },
            };
          },
          async close() { closedContexts += 1; },
        };
      },
    });

    const rgbaBrowser = makeBrowser([
      undefined,
      { width: 2, height: 1, rgba: [10, 20, 30, 255, 40, 50, 60, 255] },
      undefined,
      { dataUrl: "data:image/png;base64,AAA" },
      undefined,
      null,
    ]);
    const rgbaFrame = await captureStillFramePixels(rgbaBrowser, 4321, "glaciers", true, 5000);
    assert.equal(rgbaFrame.width, 2);
    assert.equal(rgbaFrame.height, 1);
    assert.equal(rgbaFrame.buf.length, 8);
    assert.equal(rgbaFrame.hash.length, 64);
    assert.match(visitedUrls[0], /\/site\/demos\/glaciers\/index\.html\?still=1#still=1$/);

    const pngFrame = await captureStillFramePixels(rgbaBrowser, 4321, "dunes", false, 5000);
    assert.equal(pngFrame.buf, null);
    assert.equal(pngFrame.hash.length, 64);
    assert.match(visitedUrls[1], /\/site\/demos\/dunes\/index\.html\?early=0&still=1#still=1$/);

    const emptyFrame = await captureStillFramePixels(rgbaBrowser, 4321, "none", true, 5000);
    assert.equal(emptyFrame.hash, null);
    assert.equal(closedContexts, 3);

    evalCalls = 0;
    const probeBrowser = makeBrowser([
      "ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device))",
      "ANGLE (Apple, Apple M3 Pro, OpenGL 4.1)",
      "",
    ]);
    const sw = await probeBrowserGlRenderer(probeBrowser);
    assert.equal(sw.softwareRenderer, true);
    assert.match(sw.glRenderer, /SwiftShader/);

    const hw = await probeBrowserGlRenderer(probeBrowser);
    assert.equal(hw.softwareRenderer, false);
    assert.match(hw.glRenderer, /Apple M3 Pro/);

    const unknown = await probeBrowserGlRenderer(probeBrowser);
    assert.equal(unknown.glRenderer, "unknown");
    assert.equal(unknown.softwareRenderer, false);
  });
});
