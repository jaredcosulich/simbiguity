// Integration and acceptance tests for the WebGPU backend investigation prototype.
//
// Covers the shared binary layout helpers, headless Chromium WebGPU harness,
// report/plan completeness (`report_written`), hardware benchmark disclosure
// (`gpu_still_frame_time_to_flip_002`), and live Dawn WebGPU vs CPU PhotoRenderer
// FLIP parity (`prototype_matches_cpu_reference <= 0.02`).

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";

import {
  PARAMS_BYTE_LENGTH,
  SCENE_BIN_MAGIC,
  SCENE_BIN_VERSION,
  buildParamsUniformBuffer,
  combineLutSections,
  formatAdapterInfo,
  parseSceneBinHeader,
} from "../../scripts/webgpu-prototype/scene-layout.js";
import {
  STATIC_MIME_TYPES,
  contentTypeForStaticPath,
  normalizeStaticMounts,
  resolveStaticMountFile,
  siteJsStaticDirs,
  startStaticRouteServer,
} from "../../scripts/webgpu-prototype/static-route-server.js";
import {
  WEBGPU_HEADLESS_ARGS,
  buildWebGpuCdpChromeArgs,
  evaluateWebGpuWithCdp,
  evaluateWebGpuWithPlaywright,
  pickPageTarget,
  runInWebGPUBrowser,
} from "../../scripts/webgpu-prototype/webgpu-harness.js";
import {
  WGSL_PATH,
  compareGpuFrameWithCpu,
  executeWebGpuPathTracerInPage,
  exportSceneFixture,
  resolveXtaskCommand,
  runPrototypeComparison,
} from "../../scripts/webgpu-prototype/runner.js";

const REPO_ROOT = path.resolve(new URL("../..", import.meta.url).pathname);
const REPORT_PATH = path.join(REPO_ROOT, "docs/webgpu-report.md");
const FOLLOWUP_PLAN_CANDIDATES = [
  path.join(REPO_ROOT, ".codeyam/plans/add-webgpu-compute-photo-mode-for-gpu-path-traced-stills.md"),
  path.join(
    REPO_ROOT,
    ".codeyam/plans/completed/add-webgpu-compute-photo-mode-for-gpu-path-traced-stills.md",
  ),
];
const resolveFollowupPlanPath = () => FOLLOWUP_PLAN_CANDIDATES.find((p) => fs.existsSync(p)) ?? null;
const BENCH_HTML_PATH = path.join(REPO_ROOT, "scripts/webgpu-prototype/browser-bench.html");

let cachedParityRunPromise = null;

/** Runs the 64x40 256 spp WebGPU vs CPU FLIP parity comparison once per test process. */
function getSharedWebGpuParityRun() {
  if (!cachedParityRunPromise) {
    cachedParityRunPromise = runPrototypeComparison({
      repoRoot: REPO_ROOT,
      demo: "flagship-room",
      preset: "noon",
      width: 64,
      height: 40,
      samples: 256,
      cpuSamples: 256,
      seed: 0,
      cpuSeed: 0,
      timeoutMs: 300_000,
    });
  }
  return cachedParityRunPromise;
}

/** Builds a synthetic valid WGPT ArrayBuffer with known section bytes for unit tests. */
function makeSyntheticSceneBin() {
  const bvhOff = 80;
  const triOff = 112;
  const matOff = 224;
  const lightOff = 352;
  const areaOff = 432;
  const fresnelOff = 496;
  const essOff = 512;
  const iesOff = 528;
  const totalBytes = 544;

  const buf = new ArrayBuffer(totalBytes);
  const hdr = new Uint32Array(buf, 0, 20);
  hdr[0] = SCENE_BIN_MAGIC;
  hdr[1] = SCENE_BIN_VERSION;
  hdr[2] = 7;
  hdr[3] = 12;
  hdr[4] = 3;
  hdr[5] = 2;
  hdr[6] = 1;
  hdr[7] = 1;
  hdr[8] = 4;
  hdr[9] = 1;
  hdr[10] = bvhOff;
  hdr[11] = triOff;
  hdr[12] = matOff;
  hdr[13] = lightOff;
  hdr[14] = areaOff;
  hdr[15] = fresnelOff;
  hdr[16] = essOff;
  hdr[17] = iesOff;
  hdr[18] = totalBytes;
  hdr[19] = 0;

  const f32 = new Float32Array(buf);
  // Populate distinct markers in fresnel, ess, and ies sections.
  f32[fresnelOff / 4] = 0.25;
  f32[essOff / 4] = 0.5;
  f32[iesOff / 4] = 0.75;
  return buf;
}

describe("webgpu prototype scene layout and harness helpers", () => {
  // Verifies parseSceneBinHeader decodes valid WGPT headers and rejects short, bad magic, bad version, and truncated buffers.
  it("parses valid scene bin headers and rejects malformed buffers", () => {
    const valid = makeSyntheticSceneBin();
    const h = parseSceneBinHeader(valid);
    assert.equal(h.bvhNodeCount, 7);
    assert.equal(h.triCount, 12);
    assert.equal(h.matCount, 3);
    assert.equal(h.lightCount, 2);
    assert.equal(h.areaLightCount, 1);
    assert.equal(h.totalBytes, 544);

    assert.throws(() => parseSceneBinHeader(new ArrayBuffer(16)), /too short/);

    const badMagic = valid.slice(0);
    new Uint32Array(badMagic, 0, 1)[0] = 0x12345678;
    assert.throws(() => parseSceneBinHeader(badMagic), /Invalid scene\.bin magic/);

    const badVer = valid.slice(0);
    new Uint32Array(badVer, 0, 2)[1] = 99;
    assert.throws(() => parseSceneBinHeader(badVer), /Unsupported scene\.bin version/);

    const truncated = valid.slice(0, 200);
    assert.throws(() => parseSceneBinHeader(truncated), /Truncated scene\.bin/);
  });

  // Verifies combineLutSections concatenates ess, fresnel, and ies slices with exact f32 offsets.
  it("combines LUT sections into one storage buffer with accurate f32 offsets", () => {
    const buf = makeSyntheticSceneBin();
    const header = parseSceneBinHeader(buf);
    const luts = combineLutSections(buf, header);
    assert.equal(luts.essOffF32, 0);
    assert.equal(luts.fresnelOffF32, 4);
    assert.equal(luts.iesOffF32, 8);
    const vals = new Float32Array(luts.bytes.buffer, luts.bytes.byteOffset, luts.bytes.byteLength / 4);
    assert.equal(vals[luts.essOffF32], 0.5);
    assert.equal(vals[luts.fresnelOffF32], 0.25);
    assert.equal(vals[luts.iesOffF32], 0.75);
  });

  // Verifies buildParamsUniformBuffer writes exact dimensions, counts, exposure cap, and inverse view-projection matrix.
  it("packs the 160-byte Params uniform buffer layout accurately", () => {
    const buf = makeSyntheticSceneBin();
    const header = parseSceneBinHeader(buf);
    const luts = combineLutSections(buf, header);
    const invVp = Array.from({ length: 16 }, (_, i) => i + 1);
    const meta = {
      eye: [1.5, 2.5, 3.5],
      fallbackDir: [0, 0, -1],
      exposureScale: 0.25,
      ev100: 12.0,
      sky: [0.1, 0.2, 0.3],
      invVp,
    };
    const { raw, u32, f32 } = buildParamsUniformBuffer({
      width: 64,
      height: 40,
      passIndex: 5,
      seed: 42,
      header,
      meta,
      lutOffsets: luts,
    });
    assert.equal(raw.byteLength, PARAMS_BYTE_LENGTH);
    assert.equal(u32[0], 64);
    assert.equal(u32[1], 40);
    assert.equal(u32[2], 5);
    assert.equal(u32[3], 42);
    assert.equal(u32[4], header.triCount);
    assert.equal(u32[5], header.bvhNodeCount);
    assert.equal(u32[8], luts.essOffF32);
    assert.equal(u32[9], luts.fresnelOffF32);
    assert.equal(u32[10], luts.iesOffF32);
    assert.equal(f32[12], 1.5);
    assert.equal(f32[15], 0.25);
    assert.equal(f32[23], 24.0);
    assert.equal(f32[24], 1);
    assert.equal(f32[39], 16);
  });

  // Verifies formatAdapterInfo handles missing adapters and normalizes fallback adapter flags.
  it("formats WebGPU adapter metadata safely for null and populated adapters", () => {
    assert.equal(formatAdapterInfo(null), null);
    assert.equal(formatAdapterInfo({}), null);
    const summary = formatAdapterInfo({
      info: {
        vendor: "google",
        architecture: "swiftshader",
        device: "",
        description: "Vulkan SwiftShader",
        isFallbackAdapter: true,
      },
    });
    assert.deepEqual(summary, {
      vendor: "google",
      architecture: "swiftshader",
      device: "",
      description: "Vulkan SwiftShader",
      isFallbackAdapter: true,
    });
  });

  // Verifies buildWebGpuCdpChromeArgs emits secure origin URL and headless flags for chrome and headless_shell.
  it("builds WebGPU CDP Chrome flags for chrome and headless_shell binaries", () => {
    const fullArgs = buildWebGpuCdpChromeArgs("/usr/bin/chrome", "/tmp/wgpu1", "http://127.0.0.1:9999");
    assert.equal(fullArgs[0], "--headless=new");
    for (const flag of WEBGPU_HEADLESS_ARGS) {
      assert.ok(fullArgs.includes(flag), `missing WebGPU flag ${flag}`);
    }
    assert.equal(fullArgs[fullArgs.length - 1], "http://127.0.0.1:9999/");

    const shellArgs = buildWebGpuCdpChromeArgs(
      "/cache/chrome-linux/headless_shell",
      "/tmp/wgpu2",
      "http://127.0.0.1:8888",
    );
    assert.equal(shellArgs[0], "--headless");
  });

  // Verifies pickPageTarget waits for the tab to reach the served origin: a tab still on about:blank cannot resolve "/js/..." imports, so it is skipped.
  it("picks only the page target that has navigated to the served origin", () => {
    const origin = "http://127.0.0.1:41234";
    const blank = { type: "page", url: "about:blank", webSocketDebuggerUrl: "ws://blank" };
    const worker = { type: "service_worker", url: `${origin}/sw.js`, webSocketDebuggerUrl: "ws://sw" };
    const served = { type: "page", url: `${origin}/`, webSocketDebuggerUrl: "ws://served" };
    assert.equal(pickPageTarget([blank, worker], origin), null);
    assert.equal(pickPageTarget([blank, worker, served], origin), "ws://served");
    assert.equal(pickPageTarget([blank], undefined), "ws://blank");
    assert.equal(pickPageTarget([], origin), null);
  });

  // Verifies startStaticRouteServer serves static routes, dynamic body callbacks, and 404 responses on 127.0.0.1.
  it("serves static and dynamic routes over localhost and returns 404 for missing paths", async () => {
    const srv = await startStaticRouteServer({
      "/hello.txt": { contentType: "text/plain", body: "webgpu-ok" },
      "/dyn.json": { contentType: "application/json", body: () => JSON.stringify({ ok: true }) },
    });
    try {
      assert.ok(srv.origin.startsWith("http://127.0.0.1:"));
      const r1 = await fetch(`${srv.origin}/hello.txt?cache=1`);
      assert.equal(r1.status, 200);
      assert.equal(await r1.text(), "webgpu-ok");

      const r2 = await fetch(`${srv.origin}/dyn.json`);
      assert.equal(r2.status, 200);
      assert.deepEqual(await r2.json(), { ok: true });

      const r404 = await fetch(`${srv.origin}/missing`);
      assert.equal(r404.status, 404);
    } finally {
      await srv.close();
    }
  });

  // Verifies contentTypeForStaticPath maps web and shader extensions case-insensitively and siteJsStaticDirs mounts site/js.
  it("resolves static MIME types and builds site js static dir mount", () => {
    assert.equal(STATIC_MIME_TYPES[".wasm"], "application/wasm");
    assert.match(contentTypeForStaticPath("gpu-timer.js"), /application\/javascript/);
    assert.match(contentTypeForStaticPath("MODULE.MJS"), /application\/javascript/);
    assert.match(contentTypeForStaticPath("shaders/wgsl/pbr.wgsl"), /text\/plain/);
    assert.equal(contentTypeForStaticPath("scene.wasm"), "application/wasm");
    assert.equal(contentTypeForStaticPath("baked.sbbake"), "application/octet-stream");
    assert.equal(contentTypeForStaticPath("mesh.sbmesh"), "application/octet-stream");
    assert.equal(contentTypeForStaticPath("tex.sbtex"), "application/octet-stream");
    assert.equal(contentTypeForStaticPath("icon.png"), "image/png");
    assert.equal(contentTypeForStaticPath("unknown.xyz"), "application/octet-stream");
    assert.equal(contentTypeForStaticPath("README"), "application/octet-stream");
    assert.deepEqual(siteJsStaticDirs("/repo"), { "/js": path.join("/repo", "site/js") });
  });

  // Verifies normalizeStaticMounts trims slashes, preserves root mounts, passes through arrays, and orders longest prefix first.
  it("normalizes static mount prefixes longest first and preserves root mount", () => {
    assert.deepEqual(normalizeStaticMounts(null), []);
    assert.deepEqual(normalizeStaticMounts(undefined), []);
    const mounts = normalizeStaticMounts({
      "/": "/tmp/site",
      "js/": "/tmp/site/js",
      "//js/shaders//": "/tmp/site/js/shaders",
    });
    assert.deepEqual(
      mounts.map((m) => m.prefix),
      ["/js/shaders", "/js", "/"],
    );
    assert.equal(mounts[0].root, path.resolve("/tmp/site/js/shaders"));
    assert.equal(mounts[2].root, path.resolve("/tmp/site"));
    assert.equal(normalizeStaticMounts(mounts), mounts);
  });

  // Verifies resolveStaticMountFile handles nested files, index fallback, mount specificity, prefix boundaries, and rejects traversal and malformed encodings.
  it("resolves nested static mount files and rejects traversal boundary and malformed paths", () => {
    const base = fs.mkdtempSync(path.join(os.tmpdir(), "simbiguity-static-mount-"));
    try {
      const rootDir = path.join(base, "site");
      const jsDir = path.join(base, "custom-js");
      const evilDir = path.join(base, "site-evil");
      fs.mkdirSync(path.join(rootDir, "demos/sea"), { recursive: true });
      fs.mkdirSync(path.join(jsDir, "shaders/wgsl"), { recursive: true });
      fs.mkdirSync(evilDir, { recursive: true });

      const rootIndex = path.join(rootDir, "index.html");
      const demoIndex = path.join(rootDir, "demos/sea/index.html");
      const wgslFile = path.join(jsDir, "shaders/wgsl/pbr.wgsl");
      const rootJsFile = path.join(rootDir, "js/shadowed.js");
      const customJsFile = path.join(jsDir, "shadowed.js");
      const secretFile = path.join(base, "secret.txt");
      const evilFile = path.join(evilDir, "leak.js");

      fs.mkdirSync(path.join(rootDir, "js"), { recursive: true });
      fs.writeFileSync(rootIndex, "<h1>root</h1>");
      fs.writeFileSync(demoIndex, "<h1>sea</h1>");
      fs.writeFileSync(wgslFile, "@fragment fn fs_main() {}");
      fs.writeFileSync(rootJsFile, "export const from = 'root';");
      fs.writeFileSync(customJsFile, "export const from = 'custom';");
      fs.writeFileSync(secretFile, "top-secret");
      fs.writeFileSync(evilFile, "evil");

      const mounts = { "/": rootDir, "/js": jsDir };
      assert.equal(resolveStaticMountFile("/", mounts), rootIndex);
      assert.equal(resolveStaticMountFile("/demos/sea/", mounts), demoIndex);
      assert.equal(resolveStaticMountFile("/js/shaders/wgsl/pbr.wgsl", mounts), wgslFile);
      assert.equal(resolveStaticMountFile("/js/shadowed.js", mounts), customJsFile);
      assert.equal(resolveStaticMountFile("//demos/sea/", mounts), demoIndex);

      // Prefix boundary: /js-evil must not match /js mount.
      assert.equal(resolveStaticMountFile("/js-evil/leak.js", { "/js": jsDir }), null);
      // Traversal out of /js must return null rather than falling through to / or reading sibling dirs.
      assert.equal(resolveStaticMountFile("/js/../secret.txt", mounts), null);
      assert.equal(resolveStaticMountFile("/js/%2e%2e/secret.txt", mounts), null);
      assert.equal(resolveStaticMountFile("/../site-evil/leak.js", { "/": rootDir }), null);
      // Malformed encodings, NUL bytes, directories without trailing slash, and empty inputs return null.
      assert.equal(resolveStaticMountFile("/%E0%A4%A", mounts), null);
      assert.equal(resolveStaticMountFile("/js/shadowed.js%00.txt", mounts), null);
      assert.equal(resolveStaticMountFile("/demos/sea", mounts), null);
      assert.equal(resolveStaticMountFile("", mounts), null);
      assert.equal(resolveStaticMountFile(null, mounts), null);
      assert.equal(resolveStaticMountFile("/index.html", null), null);
    } finally {
      fs.rmSync(base, { recursive: true, force: true });
    }
  });

  // Verifies startStaticRouteServer serves staticDirs dynamically, honors route precedence, sets CORS headers, and blocks prototype keys and traversal.
  it("serves mounted static directories with route precedence cors and traversal rejection", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "simbiguity-static-srv-"));
    try {
      fs.mkdirSync(path.join(dir, "js"), { recursive: true });
      fs.writeFileSync(path.join(dir, "secret.txt"), "outside-mount");
      fs.writeFileSync(path.join(dir, "js/mod.js"), "export const v = 1;");
      fs.writeFileSync(path.join(dir, "js/override.js"), "export const v = 'disk';");

      const srv = await startStaticRouteServer(
        {
          "/js/override.js": { contentType: "application/javascript; charset=utf-8", body: "export const v = 'route';" },
        },
        { staticDirs: { "/js": path.join(dir, "js") }, cors: true },
      );
      try {
        const modRes = await fetch(`${srv.origin}/js/mod.js`);
        assert.equal(modRes.status, 200);
        assert.equal(modRes.headers.get("access-control-allow-origin"), "*");
        assert.match(modRes.headers.get("content-type") || "", /application\/javascript/);
        assert.equal(await modRes.text(), "export const v = 1;");

        // Exact routes take precedence over mounted staticDirs.
        const overrideRes = await fetch(`${srv.origin}/js/override.js`);
        assert.equal(overrideRes.status, 200);
        assert.equal(await overrideRes.text(), "export const v = 'route';");

        // Newly written disk files are served dynamically without restarting the server.
        fs.writeFileSync(path.join(dir, "js/added-later.wgsl"), "// dynamic wgsl");
        const addedRes = await fetch(`${srv.origin}/js/added-later.wgsl`);
        assert.equal(addedRes.status, 200);
        assert.match(addedRes.headers.get("content-type") || "", /text\/plain/);
        assert.equal(await addedRes.text(), "// dynamic wgsl");

        // Object.prototype keys, malformed encodings, and raw HTTP traversal paths return 404 with CORS header.
        const protoRes = await fetch(`${srv.origin}/toString`);
        assert.equal(protoRes.status, 404);
        assert.equal(protoRes.headers.get("access-control-allow-origin"), "*");

        const rawGetStatus = (rawPath) =>
          new Promise((resolve, reject) => {
            const req = http.get({ hostname: "127.0.0.1", port: srv.port, path: rawPath }, (res) => {
              res.resume();
              res.on("end", () => resolve(res.statusCode));
            });
            req.on("error", reject);
          });
        assert.equal(await rawGetStatus("/js/%2e%2e/secret.txt"), 404);
        assert.equal(await rawGetStatus("/js/%2e%2e/js/mod.js"), 404);
        assert.equal(await rawGetStatus("/js/../secret.txt"), 404);
        assert.equal(await rawGetStatus("/%E0%A4%A"), 404);
      } finally {
        await srv.close();
      }

      // Without cors: true, Access-Control-Allow-Origin is omitted.
      const noCorsSrv = await startStaticRouteServer({}, { staticDirs: { "/js": path.join(dir, "js") } });
      try {
        const res = await fetch(`${noCorsSrv.origin}/js/mod.js`);
        assert.equal(res.status, 200);
        assert.equal(res.headers.get("access-control-allow-origin"), null);
      } finally {
        await noCorsSrv.close();
      }
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  // Verifies resolveXtaskCommand prefers target/release/xtask when present and falls back to cargo otherwise.
  it("resolves release xtask binary when present and falls back to cargo when absent", () => {
    const withBin = resolveXtaskCommand("/repo", () => true);
    assert.equal(withBin.cmd, "/repo/target/release/xtask");
    assert.deepEqual(withBin.prefixArgs, []);

    const withoutBin = resolveXtaskCommand("/repo", () => false);
    assert.equal(withoutBin.cmd, "cargo");
    assert.ok(withoutBin.prefixArgs.includes("xtask"));
  });

  // Verifies executeWebGpuPathTracerInPage returns a clean error object when navigator.gpu is unavailable.
  it("returns structured error from executeWebGpuPathTracerInPage without navigator gpu", async () => {
    const prevNav = globalThis.navigator;
    const hadNav = Object.prototype.hasOwnProperty.call(globalThis, "navigator");
    Object.defineProperty(globalThis, "navigator", { value: {}, configurable: true, writable: true });
    try {
      const res = await executeWebGpuPathTracerInPage({});
      assert.equal(res.ok, false);
      assert.match(res.error, /navigator\.gpu/);
    } finally {
      if (hadNav) {
        Object.defineProperty(globalThis, "navigator", { value: prevNav, configurable: true, writable: true });
      } else {
        delete globalThis.navigator;
      }
    }
  });

  // Verifies evaluateWebGpuWithPlaywright passes WebGPU launch args, navigates to origin, and closes the browser.
  it("delegates launch navigate evaluate and cleanup cleanly in evaluateWebGpuWithPlaywright", async () => {
    let closed = false;
    let launchedArgs = null;
    let visitedUrl = null;
    const mockPw = {
      chromium: {
        async launch(opts) {
          launchedArgs = opts.args;
          return {
            async newPage() {
              return {
                setDefaultTimeout() {},
                async goto(url) {
                  visitedUrl = url;
                },
                async evaluate(fn, arg) {
                  return fn(arg);
                },
              };
            },
            async close() {
              closed = true;
            },
          };
        },
      },
    };
    const out = await evaluateWebGpuWithPlaywright(mockPw, "http://127.0.0.1:4321", (x) => x * 2, 21, 5000);
    assert.equal(out, 42);
    assert.equal(visitedUrl, "http://127.0.0.1:4321/");
    assert.equal(closed, true);
    assert.deepEqual(launchedArgs, [...WEBGPU_HEADLESS_ARGS]);
  });

  // Verifies evaluateWebGpuWithCdp rejects cleanly on a missing Chrome binary without leaking temp directories.
  it("rejects cleanly in evaluateWebGpuWithCdp when Chrome binary does not exist", async () => {
    await assert.rejects(
      () => evaluateWebGpuWithCdp("/nonexistent/chrome-binary", "http://127.0.0.1:1234", () => 1, null, 2000),
      /ENOENT|Chrome exited/,
    );
  });

  // Verifies runInWebGPUBrowser exposes a secure localhost context with navigator.gpu in headless Chromium.
  it("exposes a secure localhost origin with WebGPU in runInWebGPUBrowser", async () => {
    const res = await runInWebGPUBrowser(
      () => ({ secure: Boolean(window.isSecureContext), hasGpu: Boolean(navigator.gpu) }),
      null,
      { repoRoot: REPO_ROOT, timeoutMs: 30_000 },
    );
    assert.equal(res.available, true);
    assert.equal(res.value.secure, true);
    assert.equal(res.value.hasGpu, true);
  });

  // Verifies exportSceneFixture and compareGpuFrameWithCpu round-trip a tiny flagship-room scene via xtask.
  it("exports a scene fixture and scores a tiny RGBA8 frame via xtask helpers", () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "simbiguity-wgpu-unit-"));
    try {
      const { meta, sceneBuf } = exportSceneFixture({
        repoRoot: REPO_ROOT,
        demo: "flagship-room",
        preset: "noon",
        width: 8,
        height: 5,
        outDir: tmpDir,
      });
      assert.equal(meta.triCount, 62530);
      const header = parseSceneBinHeader(
        sceneBuf.buffer.slice(sceneBuf.byteOffset, sceneBuf.byteOffset + sceneBuf.byteLength),
      );
      assert.equal(header.triCount, 62530);

      const rgbaPath = path.join(tmpDir, "dummy.rgba");
      fs.writeFileSync(rgbaPath, Buffer.alloc(8 * 5 * 4, 128));
      const cmp = compareGpuFrameWithCpu({
        repoRoot: REPO_ROOT,
        demo: "flagship-room",
        preset: "noon",
        width: 8,
        height: 5,
        cpuSamples: 1,
        cpuSeed: 0,
        gpuRgbaPath: rgbaPath,
      });
      assert.ok(Number.isFinite(cmp.flipMean) && cmp.flipMean >= 0 && cmp.flipMean <= 1);
      assert.equal(cmp.gpuMeanSrgb.length, 3);
      assert.equal(cmp.refMeanSrgb.length, 3);
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });
});

describe("webgpu investigation acceptance checks", () => {
  // Verifies acceptance value report_written: report exists with measured numbers, hardware named, recommendation, and proposed plan.
  it("report_written", () => {
    const followupPlanPath = resolveFollowupPlanPath();
    const reportCount = fs.existsSync(REPORT_PATH) && Boolean(followupPlanPath) ? 1 : 0;
    assert.equal(reportCount, 1, "docs/webgpu-report.md and proposed production plan must exist");
    const report = fs.readFileSync(REPORT_PATH, "utf8");
    assert.match(report, /Intel\(R\) Xeon/);
    assert.match(report, /SwiftShader/);
    assert.match(report, /M2 Pro/);
    assert.match(report, /RTX 3060/);
    assert.match(report, /56,338/);
    assert.match(report, /34,255/);
    assert.match(report, /0\.01929/);
    assert.match(report, /Hybrid Architecture/i);
    assert.match(report, /4,731/);
    assert.match(report, /1,456/);

    const plan = fs.readFileSync(followupPlanPath, "utf8");
    assert.match(plan, /Acceptance Values/);
    assert.match(plan, /webgpu_photo_matches_cpu_noon/);
  });

  // Verifies advisory gpu_still_frame_time_to_flip_002 disclosure and real-hardware browser benchmark wiring.
  it("gpu_still_frame_time_to_flip_002", () => {
    const advisoryBudgetSec = 10;
    const report = fs.readFileSync(REPORT_PATH, "utf8");
    assert.match(report, /gpu_still_frame_time_to_flip_002/);
    assert.ok(report.includes(`${advisoryBudgetSec} s`), "report must assess the 10 s advisory budget");
    assert.match(report, /Analytical projection/i);
    assert.match(report, /browser-bench\.html/);

    assert.ok(fs.existsSync(BENCH_HTML_PATH), "browser-bench.html must exist");
    const html = fs.readFileSync(BENCH_HTML_PATH, "utf8");
    assert.match(html, /scene-layout\.js/);
    assert.match(html, /timestamp-query/);
    assert.match(html, /isFallbackAdapter/);
    assert.ok(fs.existsSync(WGSL_PATH), "pathtrace.wgsl must exist");
  });

  // Verifies target prototype_matches_cpu_reference: headless Dawn WebGPU path tracer matches CPU PhotoRenderer within FLIP 0.02.
  it("prototype_matches_cpu_reference", async () => {
    const res = await getSharedWebGpuParityRun();
    assert.equal(res.available, true, `Headless WebGPU unavailable: ${res.reason || ""}`);
    assert.ok(res.adapter, "adapter metadata must be populated");
    assert.equal(res.meta.triCount, 62530);
    assert.ok(
      res.comparison.flipMean <= 0.02,
      `Expected WebGPU vs CPU FLIP <= 0.02, got ${res.comparison.flipMean}`,
    );
    for (let c = 0; c < 3; c++) {
      const diff = Math.abs(res.comparison.gpuMeanSrgb[c] - res.comparison.refMeanSrgb[c]);
      assert.ok(diff < 0.01, `Mean sRGB channel ${c} diverged by ${diff}`);
    }
  });
});
