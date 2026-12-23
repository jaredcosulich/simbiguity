// Integration unit tests for scripts/realism/capture-demo.js: MIME lookup,
// URL builder, CLI flag parsing, base64 encoding, and localhost static server.

import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import {
  buildDemoCaptureUrl,
  bytesToBase64,
  captureDemoGpuFrame,
  computeCaptureHash,
  contentTypeForPath,
  executeWebGpuReferenceInPage,
  loadAll3dDemoSpecs,
  loadDemoCaptureSpec,
  parseCaptureCliArgs,
  parseDemoRealismToml,
  readDemoFramesInPage,
  renderWebGpuReference,
  startSiteServer,
} from "../../scripts/realism/capture-demo.js";

describe("realism GPU capture harness helpers", () => {
  // contentTypeForPath maps web asset extensions and falls back to octet-stream.
  it("resolves MIME types for HTML JS WASM WGSL and unknown extensions", () => {
    assert.match(contentTypeForPath("index.html"), /text\/html/);
    assert.match(contentTypeForPath("webgpu-photo.js"), /application\/javascript/);
    assert.equal(contentTypeForPath("sim.wasm"), "application/wasm");
    assert.match(contentTypeForPath("pathtrace.wgsl"), /text\/plain/);
    assert.equal(contentTypeForPath("scene.bin"), "application/octet-stream");
    assert.equal(contentTypeForPath("unknown.xyz"), "application/octet-stream");
  });

  // buildDemoCaptureUrl formats embed demo URLs with optional leading hash normalization.
  it("builds demo capture URLs with embed query and normalized hash", () => {
    assert.equal(
      buildDemoCaptureUrl("http://127.0.0.1:8080", "sea", "#preset=buoy&t=4.5"),
      "http://127.0.0.1:8080/demos/sea/?embed#preset=buoy&t=4.5",
    );
    assert.equal(
      buildDemoCaptureUrl("http://127.0.0.1:8080", "landscape", "hour=17.75"),
      "http://127.0.0.1:8080/demos/landscape/?embed#hour=17.75",
    );
    assert.equal(
      buildDemoCaptureUrl("http://127.0.0.1:8080", "house", ""),
      "http://127.0.0.1:8080/demos/house/?embed",
    );
    assert.equal(
      buildDemoCaptureUrl("http://127.0.0.1:8080", "house", "", "webgpu"),
      "http://127.0.0.1:8080/demos/house/?embed&webgpu=1",
    );
  });

  // parseCaptureCliArgs parses defaults, explicit capture/reference flags, and rejects unknown flags.
  it("parses capture and reference CLI arguments with full-res defaults", () => {
    const def = parseCaptureCliArgs(["capture-demo", "--slug", "forest"]);
    assert.equal(def.mode, "capture-demo");
    assert.equal(def.slug, "forest");
    assert.equal(def.width, 1280);
    assert.equal(def.height, 720);
    assert.equal(def.samples, 1024);
    assert.equal(def.settleFrames, 8);
    assert.equal(def.stabilityFrames, 3);
    assert.equal(def.renderer, "webgl2");

    const wgpu = parseCaptureCliArgs(["capture-demo", "--slug", "house", "--renderer", "webgpu"]);
    assert.equal(wgpu.renderer, "webgpu");

    const ref = parseCaptureCliArgs([
      "render-reference",
      "--scene-bin", "/tmp/s.bin",
      "--meta-json", "/tmp/m.json",
      "--width", "1280",
      "--height", "720",
      "--samples", "1024",
      "--seed", "7",
      "--out-float", "/tmp/ref.sbf3",
      "--out-rgba", "/tmp/ref.rgba",
    ]);
    assert.equal(ref.sceneBinPath, "/tmp/s.bin");
    assert.equal(ref.samples, 1024);
    assert.equal(ref.seed, 7);
    assert.equal(ref.outFloatPath, "/tmp/ref.sbf3");
    assert.equal(ref.outRgbaPath, "/tmp/ref.rgba");

    assert.throws(() => parseCaptureCliArgs(["capture-demo", "--bogus"]), /Unknown argument/);
    assert.equal(bytesToBase64(new Uint8Array([83, 66, 70, 51])), "U0JGMw==");
  });

  // startSiteServer serves files inside siteDir and returns 404 for missing routes.
  it("serves static files over localhost and returns 404 for missing routes", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "simbiguity-site-srv-"));
    fs.writeFileSync(path.join(dir, "index.html"), "<h1>ok</h1>");
    const srv = await startSiteServer(dir);
    try {
      const ok = await fetch(`${srv.origin}/`);
      assert.equal(ok.status, 200);
      assert.equal(await ok.text(), "<h1>ok</h1>");
      const missing = await fetch(`${srv.origin}/does-not-exist.js`);
      assert.equal(missing.status, 404);
    } finally {
      await srv.close();
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  // readDemoFramesInPage waits for readiness and reads HDR floats plus consecutive still RGBA frames.
  it("reads HDR and consecutive still frames via readDemoFramesInPage", async () => {
    const prevDoc = globalThis.document;
    const prevRaf = globalThis.requestAnimationFrame;
    const prevExec = globalThis.__simbiguityLastExecutor;
    let frameNum = 0;
    globalThis.document = { body: { dataset: { ready: "true" } } };
    globalThis.requestAnimationFrame = (cb) => {
      setTimeout(() => cb(performance.now()), 0);
      return 1;
    };
    globalThis.__simbiguityLastExecutor = {
      readPreTonemapHdr() {
        return { width: 2, height: 1, rgb: new Float32Array([1.5, 2.5, 3.5, 0.5, 0.25, 0.75]) };
      },
      readCanvasRgba() {
        frameNum += 1;
        return { width: 2, height: 1, rgba: new Uint8Array([10, 20, 30, 255, 40 + frameNum, 50, 60, 255]) };
      },
    };
    try {
      const captured = await readDemoFramesInPage({ settleFrames: 1, stabilityFrames: 2 });
      assert.equal(captured.ok, true);
      assert.equal(captured.width, 2);
      assert.equal(captured.height, 1);
      assert.equal(captured.hasHdr, true);
      assert.equal(captured.hdrWidth, 2);
      assert.equal(captured.stillFramesBase64.length, 2);
      assert.ok(captured.hdrFloatBase64.length > 0);
    } finally {
      if (prevDoc === undefined) delete globalThis.document;
      else globalThis.document = prevDoc;
      if (prevRaf === undefined) delete globalThis.requestAnimationFrame;
      else globalThis.requestAnimationFrame = prevRaf;
      if (prevExec === undefined) delete globalThis.__simbiguityLastExecutor;
      else globalThis.__simbiguityLastExecutor = prevExec;
    }
  });

  // captureDemoGpuFrame, renderWebGpuReference, and executeWebGpuReferenceInPage validate inputs cleanly.
  it("validates captureDemoGpuFrame renderWebGpuReference and executeWebGpuReferenceInPage", async () => {
    await assert.rejects(() => captureDemoGpuFrame({ slug: "" }), /requires a demo slug/);
    await assert.rejects(
      () => renderWebGpuReference({}),
      /requires sceneBinPath and metaJsonPath/,
    );
    await assert.rejects(
      () => executeWebGpuReferenceInPage({ width: 4, height: 2, samples: 1, seed: 0 }),
    );
  });
});

describe("demo-manifest derived 3D capture specs", () => {
  // parseDemoRealismToml extracts pose, hash, seed, time, and frame counts while ignoring non-3D manifests.
  it("parses realism table fields defaults and non-3d manifests", () => {
    const parsed = parseDemoRealismToml(
      "sea",
      `
title = "Open Sea"
[realism]
view_3d = true # 3d demo
pose = "buoy"
hash = "preset=buoy&t=4.5"
seed = 42
time = 4.5
settle_frames = 14
stability_frames = 6
`,
    );
    assert.deepEqual(parsed, {
      slug: "sea",
      route: "demos/sea/",
      view3d: true,
      pose: "buoy",
      hash: "preset=buoy&t=4.5",
      seed: 42,
      time: 4.5,
      settleFrames: 14,
      stabilityFrames: 6,
    });

    const defaults = parseDemoRealismToml("room", "[realism]\nview_3d = true\n");
    assert.equal(defaults.pose, "default");
    assert.equal(defaults.hash, "");
    assert.equal(defaults.seed, 0);
    assert.equal(defaults.time, 0);
    assert.equal(defaults.settleFrames, 12);
    assert.equal(defaults.stabilityFrames, 8);

    assert.equal(parseDemoRealismToml("tides", 'title = "Tides"\n'), null);
    assert.equal(parseDemoRealismToml("plot", "[realism]\nview_3d = false\n"), null);
    assert.throws(
      () => parseDemoRealismToml("bad", "[realism]\nview_3d = true\npose = unquoted\n"),
      /Expected quoted string/,
    );
  });

  // loadDemoCaptureSpec and loadAll3dDemoSpecs derive all 3D demos from site/demos/*/demo.toml deterministically.
  it("loads single specs gallery alias and sorted workspace 3D demo list", () => {
    const repoRoot = path.resolve(process.cwd());
    const specs = loadAll3dDemoSpecs(repoRoot);
    assert.ok(specs.length >= 40, `expected >= 40 3D demos, got ${specs.length}`);
    const slugs = specs.map((s) => s.slug);
    assert.deepEqual(slugs, [...slugs].sort((a, b) => a.localeCompare(b)));

    const gallery = loadDemoCaptureSpec(repoRoot, "gallery");
    assert.equal(gallery?.slug, "material-library");
    assert.equal(loadDemoCaptureSpec(repoRoot, ""), null);
    assert.equal(loadDemoCaptureSpec(repoRoot, "nonexistent-demo"), null);
    assert.deepEqual(loadAll3dDemoSpecs("/nonexistent-simbiguity-root"), []);
  });

  // computeCaptureHash returns deterministic 64-char SHA-256 hex digests sensitive to single-byte changes.
  it("computes deterministic SHA-256 hashes over capture buffers", () => {
    const a = computeCaptureHash(new Uint8Array([1, 2, 3, 4]));
    const b = computeCaptureHash(new Uint8Array([1, 2, 3, 4]));
    const c = computeCaptureHash(new Uint8Array([1, 2, 3, 5]));
    assert.equal(a.length, 64);
    assert.equal(a, b);
    assert.notEqual(a, c);
  });

  // buildDemoCaptureUrl, parseCaptureCliArgs, and readDemoFramesInPage support --tour-stop frame-clock capture.
  it("supports --tour-stop URL building CLI parsing and browser stop wait", async () => {
    assert.equal(
      buildDemoCaptureUrl("http://127.0.0.1:8080", "flagship-room", "#preset=noon", "webgpu", {
        tourStop: "window-light",
      }),
      "http://127.0.0.1:8080/demos/flagship-room/?embed&webgpu=1&tour=main&tourClock=frame#preset=noon",
    );
    const parsed = parseCaptureCliArgs([
      "capture-demo",
      "--slug",
      "flagship-room",
      "--tour-stop",
      "window-light",
    ]);
    assert.equal(parsed.tourStop, "window-light");

    const prevDoc = globalThis.document;
    const prevRaf = globalThis.requestAnimationFrame;
    const prevExec = globalThis.__simbiguityLastExecutor;
    try {
      globalThis.document = { body: { dataset: { ready: "true", tourStop: "window-light" } } };
      globalThis.requestAnimationFrame = (cb) => {
        setTimeout(() => cb(performance.now()), 0);
        return 1;
      };
      globalThis.__simbiguityLastExecutor = {
        backend: "webgl2",
        enableReadback: () => {},
        readPreTonemapHdr: async () => null,
        readCanvasRgba: async () => ({ width: 1, height: 1, rgba: new Uint8Array([10, 20, 30, 255]) }),
      };
      const okRes = await readDemoFramesInPage({
        settleFrames: 1,
        stabilityFrames: 1,
        tourStop: "window-light",
      });
      assert.equal(okRes.ok, true);

      globalThis.document = { body: { dataset: { ready: "true", tourDone: "true" } } };
      const missRes = await readDemoFramesInPage({
        settleFrames: 1,
        stabilityFrames: 1,
        tourStop: "missing-stop",
      });
      assert.equal(missRes.ok, false);
      assert.match(missRes.error, /finished before reaching stop/);
    } finally {
      globalThis.document = prevDoc;
      globalThis.requestAnimationFrame = prevRaf;
      globalThis.__simbiguityLastExecutor = prevExec;
    }
  });
});
