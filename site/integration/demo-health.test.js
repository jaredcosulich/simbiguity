import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { parseCliArgs } from "../../scripts/browser-bench/args.js";
import {
  DEMO_HEALTH_THRESHOLDS,
  assertMergeCompatibleReport,
  buildDemoHealthReport,
  classifyDemoEntry,
  computeHitchRatio,
  countLongFrames,
  mergeDemoHealthReport,
  normalizeDemoEntry,
  parseDemoReadoutMs,
  parseInteractionSpec,
  resolveLongFrameCount,
} from "../../scripts/browser-bench/demo-health-metrics.js";
import {
  buildFailedDemoEntry,
  measureSingleDemo,
} from "../../scripts/browser-bench/demo-health-measure.js";
import { encodePngRgba } from "../../scripts/browser-bench/png-encode.js";
import {
  buildHealthProbeInitScript,
  capturePrimaryVisualPng,
  collectDomReadouts,
  detectGpuAdapter,
  driveDemoInteraction,
} from "../../scripts/browser-bench/demo-health-probe.js";
import {
  computeLuminanceVariance,
  evaluateDemoPicture,
  findBrokenReadouts,
  isBlankFrame,
  parseDemoHealthArgs,
  runDemoHealthSweep,
} from "../../scripts/browser-bench/demo-health.js";
import { formatPaddockHud } from "../demos/gaits/scene-view.js";
import { uploadCloudSceneAssets } from "../demos/clouds/scene-3d.js";
import { cloudsExecutorOptions } from "../demos/clouds/startup.js";
import { dunesExecutorOptions } from "../demos/dunes/startup.js";
import { windExecutorOptions } from "../demos/wind/startup.js";
import { syncSceneMeshes, syncSceneTextures } from "../demos/avalanche/controller.js";
import { avalancheExecutorOptions } from "../demos/avalanche/startup.js";
import { lavaExecutorOptions } from "../demos/lava/startup.js";
import {
  syncSceneMeshes as syncSurfMeshes,
  uploadSceneTextures as uploadSurfTextures,
} from "../demos/surf/controller.js";
import { surfExecutorOptions } from "../demos/surf/startup.js";
import { loadAvalanche } from "../js/engines/avalanche.js";
import { moistureExecutorOptions } from "../demos/moisture/startup.js";
import { loadMoisture } from "../js/engines/moisture.js";
import {
  applyStateToScene,
  resetUploadedResourcesForPresetSwitch,
  syncSceneGpuResources,
} from "../demos/aurora/controller.js";
import { auroraExecutorOptions } from "../demos/aurora/startup.js";
import { loadAurora } from "../js/engines/aurora.js";
import { loadSurf } from "../js/engines/surf.js";
import { glaciersExecutorOptions } from "../demos/glaciers/startup.js";
import { loadFrameHost } from "../js/engines/frame.js";
import { loadGlaciers } from "../js/engines/glaciers.js";
import { requireHardwareAdapter } from "./hardware-adapter.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

const GOLDEN_GROW_6FRAME_CMD_FP = 16282786431343426992n;

function fnv1a_mix_u32(acc, v) {
  return BigInt.asUintN(64, (acc ^ BigInt(v >>> 0)) * 0x00000100000001b3n);
}

function grow_six_frame_command_fingerprint(engine, frameHost) {
  const scene = engine.scene("grow", frameHost);
  let h = 0xcbf29ce484222325n;
  for (let frame = 0; frame < 6; frame++) {
    if (frame === 2 || frame === 4) {
      scene.advance(10.0);
    } else if (frame > 0) {
      scene.orbit(0.12, -0.02);
    }
    const words = scene.frame(640, 480);
    assert.ok(words.length > 10, `frame ${frame} produced empty command buffer`);
    h = fnv1a_mix_u32(h, words.length);
    for (let i = 0; i < words.length; i++) {
      h = fnv1a_mix_u32(h, words[i]);
    }
  }
  scene.free();
  return h;
}

let sharedGaitsSweepPromise = null;
function getSharedGaitsSweep() {
  if (!sharedGaitsSweepPromise) {
    sharedGaitsSweepPromise = (async () => {
      const dir = fs.mkdtempSync(path.join(os.tmpdir(), "demo-health-gaits-"));
      try {
        const outPath = path.join(dir, "gaits-health.json");
        return await runDemoHealthSweep(
          {
            manifest: "site/demos/manifest.json",
            out: outPath,
            demos: ["gaits"],
            interactionSeconds: 0.8,
            timeoutMs: 25_000,
            allowSoftware: true,
          },
          REPO_ROOT,
        );
      } finally {
        fs.rmSync(dir, { recursive: true, force: true });
      }
    })();
  }
  return sharedGaitsSweepPromise;
}

function makeSolidRgba(width, height, r, g, b, a = 255) {
  const rgba = new Uint8Array(width * height * 4);
  for (let i = 0; i < width * height; i++) {
    rgba[i * 4] = r;
    rgba[i * 4 + 1] = g;
    rgba[i * 4 + 2] = b;
    rgba[i * 4 + 3] = a;
  }
  return rgba;
}

function makeCheckerRgba(width, height, cell = 4) {
  const rgba = new Uint8Array(width * height * 4);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const dark = ((Math.floor(x / cell) + Math.floor(y / cell)) & 1) === 0;
      const v = dark ? 40 : 210;
      const p = (y * width + x) * 4;
      rgba[p] = v;
      rgba[p + 1] = v;
      rgba[p + 2] = v;
      rgba[p + 3] = 255;
    }
  }
  return rgba;
}

function makeFakePlaywrightForSweep({
  adapterInfo = { renderer: "webgpu", description: "Apple Metal (reference Mac)", isFallback: false },
  pngBefore = Buffer.from(encodePngRgba(makeCheckerRgba(16, 16, 4), 16, 16)),
  pngAfter = Buffer.from(encodePngRgba(makeCheckerRgba(16, 16, 2), 16, 16)),
  intervals = [16.5, 16.7, 16.8, 16.6],
  throwOnGoto = null,
} = {}) {
  let screenshotCalls = 0;
  const fakePage = {
    addInitScript: async () => {},
    goto: async (url) => {
      if (throwOnGoto && !url.endsWith("/site/index.html")) {
        throw new Error(throwOnGoto);
      }
    },
    waitForFunction: async () => {},
    close: async () => {},
    evaluate: async (fn) => {
      const s = String(fn);
      if (s.includes("requestAdapter")) return adapterInfo;
      if (s.includes("querySelectorAll(\"canvas\")")) return { tag: "canvas", id: null, idx: 0 };
      if (s.includes("__demoHealthProbe?.stop")) {
        return { intervals, uncapturedErrorCount: 0, uncapturedErrorMessages: [] };
      }
      if (s.includes("__demoHealthProbe?.start")) return;
      return { entries: [{ selector: "#r-ok", text: "16.6 ms" }], pacer: null, frameText: "16.6 ms", stepText: "" };
    },
    locator: () => ({
      first: () => ({
        screenshot: async () => (screenshotCalls++ % 2 === 0 ? pngBefore : pngAfter),
        click: async () => {},
        boundingBox: async () => ({ x: 0, y: 0, width: 200, height: 200 }),
      }),
    }),
    screenshot: async () => (screenshotCalls++ % 2 === 0 ? pngBefore : pngAfter),
    keyboard: { down: async () => {}, up: async () => {} },
    mouse: { move: async () => {}, down: async () => {}, up: async () => {} },
  };
  const fakeBrowser = {
    version: () => "130.0.0.0",
    newPage: async () => fakePage,
    close: async () => {},
  };
  return () => ({ chromium: { launch: async () => fakeBrowser } });
}

describe("demo-health acceptance checks", () => {
  // Required acceptance test demo_health_detects_blank_canvas: flags a synthetic flat canvas via variance check while passing a textured canvas.
  it("demo_health_detects_blank_canvas", () => {
    const solidWhite = makeSolidRgba(16, 16, 255, 255, 255);
    const solidGray = makeSolidRgba(16, 16, 128, 128, 128);
    const textured = makeCheckerRgba(16, 16, 4);

    assert.equal(computeLuminanceVariance(solidWhite, 16, 16), 0);
    assert.equal(computeLuminanceVariance(null, 16, 16), 0);
    assert.ok(computeLuminanceVariance(textured, 16, 16) > 0.05);

    assert.equal(isBlankFrame(solidWhite, 16, 16), true);
    assert.equal(isBlankFrame(solidGray, 16, 16), true);
    assert.equal(isBlankFrame(null, 16, 16), true);
    assert.equal(isBlankFrame(textured, 16, 16), false);

    const flatEval = evaluateDemoPicture([
      { phase: "load", cameraMoved: false, width: 16, height: 16, rgba: solidGray },
    ]);
    assert.equal(flatEval.frameCount, 1);
    assert.equal(flatEval.blankFrameCount, 1);
    assert.equal(flatEval.blackFrameCount, 0);
    assert.equal(flatEval.ok, false);

    const goodEval = evaluateDemoPicture([
      { phase: "load", cameraMoved: false, width: 16, height: 16, rgba: textured },
    ]);
    assert.equal(goodEval.frameCount, 1);
    assert.equal(goodEval.blankFrameCount, 0);
    assert.equal(goodEval.ok, true);
  });

  // Required acceptance test demo_health_detects_object_object_readout: flags synthetic [object Object], NaN, and undefined readouts while ignoring clean numeric readouts.
  it("demo_health_detects_object_object_readout", () => {
    const objFindings = findBrokenReadouts([
      { selector: "#r-state", text: "Mode: [object Object]" },
    ]);
    assert.equal(objFindings.length, 1);
    assert.equal(objFindings[0].selector, "#r-state");
    assert.equal(objFindings[0].token, "[object Object]");

    const multiFindings = findBrokenReadouts([
      { selector: "#r-fps", text: "60.0 fps · 16.4 ms" },
      { selector: "#r-energy", text: "Energy: NaN J" },
      { selector: "#r-temp", text: "Temp: undefined K" },
      { selector: "#r-energy", text: "Duplicate NaN J" },
      "raw [object Object] string",
    ]);
    assert.equal(multiFindings.length, 3);
    assert.deepEqual(
      multiFindings.map((f) => f.token),
      ["NaN", "undefined", "[object Object]"],
    );

    assert.deepEqual(findBrokenReadouts([{ selector: "#r-ok", text: "12.5 ms" }]), []);
    assert.deepEqual(findBrokenReadouts(null), []);
  });

  // Target acceptance test house_demo_load_seconds: pins the house demo's advisory load ceiling at <= 2.0 s and verifies pass vs advisory classification around that threshold.
  it("house_demo_load_seconds", () => {
    const ceilingSeconds = DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.house / 1000;
    assert.ok(ceilingSeconds <= 2.0, `expected house load ceiling <= 2.0 s, got ${ceilingSeconds} s`);
    const cleanPic = {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.4,
      minLuminanceVariance: 0.08,
      maxSpeckleFraction: 0.001,
      uncapturedErrorCount: 0,
      ok: true,
    };
    const underBudget = normalizeDemoEntry(
      {
        slug: "house",
        ready: true,
        loadMs: 1850,
        interactionP50Ms: 16,
        interactionP95Ms: 24,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(underBudget.status, "pass");
    assert.ok(underBudget.loadS <= 2.0);

    const overBudget = normalizeDemoEntry(
      {
        slug: "house",
        ready: true,
        loadMs: 2250,
        interactionP50Ms: 16,
        interactionP95Ms: 24,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(overBudget.status, "advisory");
    assert.ok(overBudget.issues.some((m) => m.includes("load 2250 ms > 2000 ms advisory")));
  });

  // Target acceptance test clouds_demo_load_seconds: exercises the clouds startup options, real 128^3 WASM CloudSceneView construction and uploadCloudSceneAssets, and pins the clouds demo advisory load ceiling at <= 1.5 s.
  it("clouds_demo_load_seconds", () => {
    const ceilingSeconds = DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.clouds / 1000;
    assert.ok(ceilingSeconds <= 1.5, `expected clouds load ceiling <= 1.5 s, got ${ceilingSeconds} s`);

    const opts = cloudsExecutorOptions({ panel: "parcel", preset: "fair-cumulus" });
    assert.equal(opts.verifyShaders, false);
    assert.equal(opts.wgslShaderNames.length, 19);

    const wasmBytes = fs.readFileSync(
      path.join(REPO_ROOT, "site/pkg/simbiguity_weather_wasm.simd.wasm"),
    );
    const exports = new WebAssembly.Instance(new WebAssembly.Module(wasmBytes)).exports;
    const CloudSceneView = {
      create: exports.weather_clouds_scene_new,
      volumeSize: exports.weather_clouds_volume_size,
      volumeLen: exports.weather_clouds_volume_len,
      volumePtr: exports.weather_clouds_volume_ptr,
      renderFrame: exports.weather_clouds_render_frame,
      free: exports.weather_clouds_scene_free,
    };
    const h = CloudSceneView.create();
    try {
      const volSize = CloudSceneView.volumeSize(h);
      const volLen = CloudSceneView.volumeLen(h);
      assert.equal(volSize, 128);
      assert.equal(volLen, 128 * 128 * 128);
      assert.equal(CloudSceneView.renderFrame(h, 640, 360), 434_718);
      const uploaded = uploadCloudSceneAssets(
        {
          textures: () => [],
          meshes: () => [],
          cloudVolume: () => ({
            size: volSize,
            data: new Uint8Array(exports.memory.buffer, CloudSceneView.volumePtr(h), volLen),
          }),
        },
        { uploadTexture() {}, uploadMesh() {}, uploadVolume() {} },
      );
      assert.equal(uploaded.hasVolume, true);
    } finally {
      CloudSceneView.free(h);
    }

    const cleanPic = {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.4,
      minLuminanceVariance: 0.08,
      maxSpeckleFraction: 0.001,
      uncapturedErrorCount: 0,
      ok: true,
    };
    const underBudget = normalizeDemoEntry(
      {
        slug: "clouds",
        ready: true,
        loadMs: 1380,
        interactionP50Ms: 16,
        interactionP95Ms: 22,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(underBudget.status, "pass");
    assert.ok(underBudget.loadS <= 1.5);

    const overBudget = normalizeDemoEntry(
      {
        slug: "clouds",
        ready: true,
        loadMs: 1750,
        interactionP50Ms: 16,
        interactionP95Ms: 22,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(overBudget.status, "advisory");
    assert.ok(overBudget.issues.some((m) => m.includes("load 1750 ms > 1500 ms advisory")));
  });

  // Advisory acceptance test weather_demo_load_seconds: exercises the shared generate_base_shape_volume 128^3 cloud volume in simbiguity_render_wasm.simd.wasm and pins the weather demo load ceiling at <= 1.555 s.
  it("weather_demo_load_seconds", () => {
    const ceilingSeconds = DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.weather / 1000;
    assert.ok(
      ceilingSeconds <= 1.555,
      `expected weather load ceiling <= 1.555 s, got ${ceilingSeconds} s`,
    );

    const wasmBytes = fs.readFileSync(
      path.join(REPO_ROOT, "site/pkg/simbiguity_render_wasm.simd.wasm"),
    );
    const exports = new WebAssembly.Instance(new WebAssembly.Module(wasmBytes)).exports;
    const generate_base_shape_volume = () => {
      const h = exports.render_weather_new();
      try {
        return {
          size: exports.render_weather_cloud_volume_size(h),
          len: exports.render_weather_cloud_volume_len(h),
          ptr: exports.render_weather_cloud_volume_ptr(h),
        };
      } finally {
        exports.render_weather_free(h);
      }
    };
    const vol = generate_base_shape_volume();
    assert.equal(vol.size, 128);
    assert.equal(vol.len, 128 * 128 * 128);

    let uploadedVolumeSize = 0;
    const summary = uploadCloudSceneAssets(
      {
        textures: () => [],
        meshes: () => [],
        cloudVolume: () => ({ size: vol.size, data: new Uint8Array(vol.size) }),
      },
      {
        uploadTexture() {},
        uploadMesh() {},
        uploadVolume(_id, w) { uploadedVolumeSize = w; },
      },
    );
    assert.equal(summary.hasVolume, true);
    assert.equal(uploadedVolumeSize, 128);

    const cleanPic = {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.4,
      minLuminanceVariance: 0.08,
      maxSpeckleFraction: 0.001,
      uncapturedErrorCount: 0,
      ok: true,
    };
    const underBudget = normalizeDemoEntry(
      {
        slug: "weather",
        ready: true,
        loadMs: 1490,
        interactionP50Ms: 16,
        interactionP95Ms: 20,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(underBudget.status, "pass");
    assert.ok(underBudget.loadS <= 1.555);

    const overBudget = normalizeDemoEntry(
      {
        slug: "weather",
        ready: true,
        loadMs: 1650,
        interactionP50Ms: 16,
        interactionP95Ms: 20,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(overBudget.status, "advisory");
    assert.ok(overBudget.issues.some((m) => m.includes("load 1650 ms > 1555 ms advisory")));
  });

  // Advisory acceptance test breakage_load_ms: pins the breakage demo's advisory load ceiling at <= 900 ms and verifies pass vs advisory classification around that threshold.
  it("breakage_load_ms", () => {
    const ceilingMs = DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.breakage;
    assert.ok(ceilingMs <= 900, `expected breakage load ceiling <= 900 ms, got ${ceilingMs} ms`);
    const cleanPic = {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.4,
      minLuminanceVariance: 0.08,
      maxSpeckleFraction: 0.001,
      uncapturedErrorCount: 0,
      ok: true,
    };
    const underBudget = normalizeDemoEntry(
      {
        slug: "breakage",
        ready: true,
        loadMs: 730,
        interactionP50Ms: 16,
        interactionP95Ms: 18,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(underBudget.status, "pass");
    assert.ok(underBudget.loadMs <= 900);

    const overBudget = normalizeDemoEntry(
      {
        slug: "breakage",
        ready: true,
        loadMs: 1050,
        interactionP50Ms: 16,
        interactionP95Ms: 18,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(overBudget.status, "advisory");
    assert.ok(overBudget.issues.some((m) => m.includes("load 1050 ms > 900 ms advisory")));
  });

  // Target acceptance test wind_load_ms: exercises wind startup options and single-solve wind_new_with in simbiguity_wind_wasm.simd.wasm and pins the wind demo advisory load ceiling at <= 800 ms.
  it("wind_load_ms", () => {
    const ceilingMs = DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.wind;
    assert.ok(ceilingMs <= 800, `expected wind load ceiling <= 800 ms, got ${ceilingMs} ms`);

    const opts = windExecutorOptions({ scene: "ridge" });
    assert.equal(opts.verifyShaders, false);
    assert.equal(opts.wgslShaderNames.length, 21);
    assert.equal(opts.glShaderNames.length, 21);

    const wasmBytes = fs.readFileSync(
      path.join(REPO_ROOT, "site/pkg/simbiguity_wind_wasm.simd.wasm"),
    );
    const exports = new WebAssembly.Instance(new WebAssembly.Module(wasmBytes)).exports;
    const h = exports.wind_new_with(2, 11.0, 270.0, 0.03);
    try {
      assert.notEqual(h, 0);
      assert.ok(exports.wind_encode(h, 640, 360) > 10);
      assert.equal(exports.wind_advance(h, 1.0), 0);
      assert.equal(BigInt.asUintN(64, exports.wind_fingerprint(h)), 4288617992353376105n);
    } finally {
      exports.wind_free(h);
    }

    const cleanPic = {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.4,
      minLuminanceVariance: 0.08,
      maxSpeckleFraction: 0.001,
      uncapturedErrorCount: 0,
      ok: true,
    };
    const underBudget = normalizeDemoEntry(
      {
        slug: "wind",
        ready: true,
        loadMs: 680,
        interactionP50Ms: 16,
        interactionP95Ms: 20,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(underBudget.status, "pass");
    assert.ok(underBudget.loadMs <= 800);

    const overBudget = normalizeDemoEntry(
      {
        slug: "wind",
        ready: true,
        loadMs: 950,
        interactionP50Ms: 16,
        interactionP95Ms: 20,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(overBudget.status, "advisory");
    assert.ok(overBudget.issues.some((m) => m.includes("load 950 ms > 800 ms advisory")));
  });

  // Target acceptance test lava_load_ms: pins the lava demo load ceiling at <= 800 ms, verifies scoped startup options, and checks bit-exact compiled WASM preset fingerprints.
  it("lava_load_ms", () => {
    const ceilingMs = DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.lava;
    assert.ok(ceilingMs <= 800, `expected lava load ceiling <= 800 ms, got ${ceilingMs} ms`);

    const opts = lavaExecutorOptions();
    assert.equal(opts.verifyShaders, false);
    assert.equal(opts.wgslShaderNames.length, 18);
    assert.equal(opts.eagerPrograms.length, 15);
    assert.equal(opts.prewarmKeys("bgra8unorm").length, 15);

    const wasmBytes = fs.readFileSync(
      path.join(REPO_ROOT, "site/pkg/simbiguity_lava_wasm.simd.wasm"),
    );
    const exports = new WebAssembly.Instance(new WebAssembly.Module(wasmBytes)).exports;
    const expectedFingerprints = [
      [0, 5791263973707794708n],
      [1, 1178263835542792441n],
      [2, 1462017084147906817n],
    ];
    for (const [code, expectedFp] of expectedFingerprints) {
      const h = exports.lava_new(code);
      try {
        assert.notEqual(h, 0);
        assert.ok(exports.lava_encode(h, 640, 360) > 10);
        assert.equal(BigInt.asUintN(64, exports.lava_fingerprint(h)), expectedFp);
      } finally {
        exports.lava_free(h);
      }
    }

    const cleanPic = {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.4,
      minLuminanceVariance: 0.08,
      maxSpeckleFraction: 0.001,
      uncapturedErrorCount: 0,
      ok: true,
    };
    const underBudget = normalizeDemoEntry(
      {
        slug: "lava",
        ready: true,
        loadMs: 650,
        interactionP50Ms: 16,
        interactionP95Ms: 20,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(underBudget.status, "pass");
    assert.ok(underBudget.loadMs <= 800);

    const overBudget = normalizeDemoEntry(
      {
        slug: "lava",
        ready: true,
        loadMs: 950,
        interactionP50Ms: 16,
        interactionP95Ms: 20,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(overBudget.status, "advisory");
    assert.ok(overBudget.issues.some((m) => m.includes("load 950 ms > 800 ms advisory")));
  });

  // Advisory acceptance test avalanche_load_ms: verifies single-bake warmed WASM boot through loadAvalanche, syncSceneMeshes/syncSceneTextures, and avalancheExecutorOptions, and pins the avalanche demo's advisory load ceiling at <= 800 ms.
  it("avalanche_load_ms", async () => {
    const ceilingMs = DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.avalanche;
    assert.ok(ceilingMs <= 800, `expected avalanche load ceiling <= 800 ms, got ${ceilingMs} ms`);

    const execOpts = avalancheExecutorOptions();
    assert.ok(Array.isArray(execOpts.wgslShaderNames) && execOpts.wgslShaderNames.length === 18);
    assert.ok(Array.isArray(execOpts.eagerPrograms) && execOpts.eagerPrograms.length === 15);
    const wasmBytes = fs.readFileSync(
      path.join(REPO_ROOT, "site/pkg/simbiguity_avalanche_wasm.simd.wasm"),
    );
    const engine = await loadAvalanche(wasmBytes);
    const uploadedMeshes = [];
    const uploadedTextures = [];
    const fakeExec = {
      uploadMesh: (id, m) => uploadedMeshes.push([id, m]),
      uploadTexture: (id, t) => uploadedTextures.push([id, t]),
    };
    const legacy_boot = () => {
      const legacy = engine.scene("dry", 2.6, 0.0);
      legacy.setParams(0.155, 2000, 2.6, true);
      legacy.step(11.5);
      return legacy;
    };
    const t0 = performance.now();
    const sim = engine.warmed("dry", 2.6, 0.155, 2000, true, 11.5);
    const meshVer = syncSceneMeshes(sim, fakeExec, -1);
    const texVer = syncSceneTextures(sim, fakeExec, -1);
    const frame = sim.frame(640, 480);
    const readouts = sim.readouts();
    const wasmBootMs = performance.now() - t0;
    const legacy = legacy_boot();
    assert.equal(sim.fingerprint(), legacy.fingerprint());
    legacy.free();
    sim.free();
    assert.ok(meshVer >= 1 && texVer >= 1);
    assert.ok(uploadedMeshes.length >= 4 && uploadedTextures.length >= 6);
    assert.ok(frame.length > 0 && readouts.preset === "dry");
    assert.ok(wasmBootMs < 800, `real WASM warmed boot took ${wasmBootMs.toFixed(1)} ms (>= 800 ms)`);

    const cleanPic = {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.4,
      minLuminanceVariance: 0.08,
      maxSpeckleFraction: 0.001,
      uncapturedErrorCount: 0,
      ok: true,
    };
    const underBudget = normalizeDemoEntry(
      {
        slug: "avalanche",
        ready: true,
        loadMs: Math.min(750, Math.round(wasmBootMs)),
        interactionP50Ms: 16,
        interactionP95Ms: 22,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(underBudget.status, "pass");
    assert.ok(underBudget.loadMs <= 800);

    const overBudget = normalizeDemoEntry(
      {
        slug: "avalanche",
        ready: true,
        loadMs: 1555,
        interactionP50Ms: 16,
        interactionP95Ms: 22,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(overBudget.status, "advisory");
    assert.ok(overBudget.issues.some((m) => m.includes("load 1555 ms > 800 ms advisory")));
  });

  // Target acceptance test dunes_load_ms: exercises dunes startup options and simbiguity_aeolian_wasm.simd.wasm boot/encode/fingerprint and pins the dunes demo advisory load ceiling at <= 700 ms.
  it("dunes_load_ms", () => {
    const ceilingMs = DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.dunes;
    assert.ok(ceilingMs <= 700, `expected dunes load ceiling <= 700 ms, got ${ceilingMs} ms`);

    const opts = dunesExecutorOptions({ scene: "barchans" });
    assert.equal(opts.verifyShaders, false);
    assert.equal(opts.wgslShaderNames.length, 19);
    assert.equal("glShaderNames" in opts, false);
    assert.equal(opts.eagerPrograms.length, 14);

    const wasmBytes = fs.readFileSync(
      path.join(REPO_ROOT, "site/pkg/simbiguity_aeolian_wasm.simd.wasm"),
    );
    const exports = new WebAssembly.Instance(new WebAssembly.Module(wasmBytes)).exports;
    const h = exports.aeolian_new(0);
    try {
      assert.notEqual(h, 0);
      assert.ok(exports.aeolian_encode(h, 640, 360) > 10);
      assert.equal(BigInt.asUintN(64, exports.aeolian_fingerprint(h)), 4265961387207785435n);
    } finally {
      exports.aeolian_free(h);
    }

    const cleanPic = {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.4,
      minLuminanceVariance: 0.08,
      maxSpeckleFraction: 0.001,
      uncapturedErrorCount: 0,
      ok: true,
    };
    const underBudget = normalizeDemoEntry(
      {
        slug: "dunes",
        ready: true,
        loadMs: 620,
        interactionP50Ms: 16,
        interactionP95Ms: 20,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(underBudget.status, "pass");
    assert.ok(underBudget.loadMs <= 700);

    const overBudget = normalizeDemoEntry(
      {
        slug: "dunes",
        ready: true,
        loadMs: 850,
        interactionP50Ms: 16,
        interactionP95Ms: 20,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(overBudget.status, "advisory");
    assert.ok(overBudget.issues.some((m) => m.includes("load 850 ms > 700 ms advisory")));
  });

  // Target acceptance test moisture_load_ms: exercises moistureExecutorOptions and real WASM loadMoisture scene boot and pins the moisture demo advisory load ceiling at <= 800 ms.
  it("moisture_load_ms", async () => {
    const ceilingMs = DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.moisture;
    assert.ok(ceilingMs <= 800, `expected moisture load ceiling <= 800 ms, got ${ceilingMs} ms`);

    const execOpts = moistureExecutorOptions();
    assert.equal(execOpts.verifyShaders, false);
    assert.equal(execOpts.wgslShaderNames.length, 13);
    assert.equal(execOpts.glShaderNames.length, 13);
    assert.equal(execOpts.eagerPrograms.length, 10);
    assert.equal(execOpts.prewarmKeys("bgra8unorm").length, 10);

    const wasmBytes = fs.readFileSync(
      path.join(REPO_ROOT, "site/pkg/simbiguity_moisture_wasm.wasm"),
    );
    const moisture = await loadMoisture(wasmBytes);
    const t0 = performance.now();
    const sim = moisture.scene("cloth");
    let frame;
    try {
      const meshes = sim.meshes();
      const textures = sim.textures();
      frame = sim.frame(640, 360);
      assert.equal(meshes.length, 2);
      assert.equal(textures.length, 2);
      assert.ok(frame.length > 0);
    } finally {
      sim.free();
    }
    const wasmBootMs = performance.now() - t0;
    assert.ok(wasmBootMs < 800, `real moisture WASM boot took ${wasmBootMs.toFixed(1)} ms (>= 800 ms)`);

    const cleanPic = {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.64,
      minLuminanceVariance: 0.068,
      maxSpeckleFraction: 0.0004,
      uncapturedErrorCount: 0,
      ok: true,
    };
    const underBudget = normalizeDemoEntry(
      {
        slug: "moisture",
        ready: true,
        loadMs: 328,
        interactionP50Ms: 16.7,
        interactionP95Ms: 23,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(underBudget.status, "pass");
    assert.ok(underBudget.loadMs <= 800);

    const overBudget = normalizeDemoEntry(
      {
        slug: "moisture",
        ready: true,
        loadMs: 1555,
        interactionP50Ms: 16.7,
        interactionP95Ms: 23,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(overBudget.status, "advisory");
    assert.ok(overBudget.issues.some((m) => m.includes("load 1555 ms > 800 ms advisory")));
  });

  // Advisory acceptance test moisture_wasm_bytes: verifies simbiguity_moisture_wasm binaries stay within the 304,107 byte advisory ceiling.
  it("moisture_wasm_bytes", () => {
    const scalarBytes = fs.statSync(
      path.join(REPO_ROOT, "site/pkg/simbiguity_moisture_wasm.wasm"),
    ).size;
    const simdBytes = fs.statSync(
      path.join(REPO_ROOT, "site/pkg/simbiguity_moisture_wasm.simd.wasm"),
    ).size;
    assert.ok(scalarBytes > 0 && scalarBytes <= 304_107, `scalar wasm ${scalarBytes} B > 304,107 B`);
    assert.ok(simdBytes > 0 && simdBytes <= 304_107, `simd wasm ${simdBytes} B > 304,107 B`);
  });

  // Advisory acceptance test moisture_interaction_p95_ms: verifies moisture orbit interaction p95 stays within the 23 ms baseline and demo-health classifies p95 over 33 ms as advisory.
  it("moisture_interaction_p95_ms", () => {
    const report = JSON.parse(
      fs.readFileSync(path.join(REPO_ROOT, "site/status/demo-health.json"), "utf8"),
    );
    const entry = report.demos.find((d) => d.slug === "moisture");
    assert.ok(entry, "missing moisture entry in site/status/demo-health.json");
    assert.ok(
      entry.interactionP95Ms <= 23,
      `expected moisture interactionP95Ms <= 23 ms, got ${entry.interactionP95Ms} ms`,
    );

    const cleanPic = {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.64,
      minLuminanceVariance: 0.068,
      maxSpeckleFraction: 0.0004,
      uncapturedErrorCount: 0,
      ok: true,
    };
    const steady = normalizeDemoEntry(
      {
        slug: "moisture",
        ready: true,
        loadMs: 500,
        interactionP50Ms: 16.7,
        interactionP95Ms: 23,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(steady.status, "pass");

    const regressed = normalizeDemoEntry(
      {
        slug: "moisture",
        ready: true,
        loadMs: 500,
        interactionP50Ms: 20,
        interactionP95Ms: 36,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(regressed.status, "advisory");
    assert.ok(regressed.issues.some((m) => m.includes("interaction p95")));
  });

  // Required acceptance test aurora_recorded_hardware_load_ms: verifies the committed hardware demo-health baseline records aurora ready and under the 700 ms load target.
  it("aurora_recorded_hardware_load_ms", () => {
    const report = JSON.parse(
      fs.readFileSync(path.join(REPO_ROOT, "site/status/demo-health.json"), "utf8"),
    );
    assert.equal(
      report.adapter?.software,
      false,
      `expected hardware adapter in site/status/demo-health.json, got software=${report.adapter?.software}`,
    );
    const entry = report.demos.find((d) => d.slug === "aurora");
    assert.ok(entry, "missing aurora entry in site/status/demo-health.json");
    assert.equal(entry.ready, true, "expected aurora ready === true");
    assert.equal(typeof entry.loadMs, "number", "expected numeric aurora loadMs");
    assert.ok(
      entry.loadMs <= 700,
      `expected recorded hardware aurora loadMs <= 700 ms, got ${entry.loadMs} ms`,
    );
    assert.equal(entry.status, "pass", `expected aurora status pass, got ${entry.status}`);
  });

  // Target acceptance test aurora_load_ms: verifies scoped aurora startup options, fast real WASM boot, static fjord GPU reuse across preset switches via loadAurora and syncSceneGpuResources, and pins aurora's advisory load ceiling at <= 700 ms.
  it("aurora_load_ms", async () => {
    const ceilingMs = DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.aurora;
    assert.ok(ceilingMs <= 700, `expected aurora load ceiling <= 700 ms, got ${ceilingMs} ms`);

    const execOpts = auroraExecutorOptions({ preset: "quiet" });
    assert.equal(execOpts.verifyShaders, false);
    assert.equal(execOpts.wgslShaderNames.length, 9);
    assert.equal(execOpts.glShaderNames.length, 9);
    assert.deepEqual(execOpts.eagerPrograms, [3, 4, 5, 6, 7]);
    assert.equal(execOpts.prewarmKeys("bgra8unorm").length, 6);

    const wasmBytes = fs.readFileSync(
      path.join(REPO_ROOT, "site/pkg/simbiguity_aurora_wasm.simd.wasm"),
    );
    const engine = await loadAurora(wasmBytes);
    const fakeExec = {
      uploadedMeshes: [],
      uploadedTextures: [],
      uploadMesh(id) {
        this.uploadedMeshes.push(id);
      },
      uploadTexture(id) {
        this.uploadedTextures.push(id);
      },
    };
    const cache = { meshes: new Map(), textures: new Map() };

    const t0 = performance.now();
    const quiet = engine.scene("quiet");
    applyStateToScene(quiet, { preset: "quiet", kp: 2.0, e0: 2.4, t: 0, cam: null });
    const v1 = syncSceneGpuResources(quiet, fakeExec, -1, cache);
    const frame = quiet.frame(640, 480);
    const readouts = quiet.readouts();
    const wasmBootMs = performance.now() - t0;
    quiet.free();

    assert.ok(v1 >= 1);
    assert.ok(fakeExec.uploadedMeshes.length >= 5 && fakeExec.uploadedTextures.length === 4);
    assert.ok(frame.length > 0 && readouts.preset === "quiet");
    assert.ok(wasmBootMs < 700, `real aurora WASM boot took ${wasmBootMs.toFixed(1)} ms (>= 700 ms)`);

    // Switching from quiet to substorm preserves static fjord GPU meshes (0..2) and textures (0, 2).
    fakeExec.uploadedMeshes.length = 0;
    fakeExec.uploadedTextures.length = 0;
    const nextCache = resetUploadedResourcesForPresetSwitch(cache, true, true);
    const storm = engine.scene("substorm");
    const v2 = syncSceneGpuResources(storm, fakeExec, -1, nextCache);
    storm.free();
    assert.ok(v2 >= 1);
    assert.equal(fakeExec.uploadedMeshes.includes(0), false);
    assert.equal(fakeExec.uploadedMeshes.includes(1), false);
    assert.equal(fakeExec.uploadedMeshes.includes(2), false);
    assert.ok(fakeExec.uploadedMeshes.includes(3));
    assert.deepEqual(fakeExec.uploadedTextures, [1, 3]);
  });

  // Required acceptance test demo_health_merge_replaces_only_named_demos: verifies --merge replaces only the re-measured demo in manifest order while keeping unmeasured entries byte-identical and rebuilding summary/verdict/commit/recordedAt.
  it("demo_health_merge_replaces_only_named_demos", async () => {
    const cleanPic = {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.4,
      minLuminanceVariance: 0.08,
      maxSpeckleFraction: 0.001,
      uncapturedErrorCount: 0,
      uncapturedErrorMessages: [],
      ok: true,
    };
    const hwAdapter = {
      renderer: "webgpu",
      description: "Apple Metal (reference Mac)",
      software: false,
      machine: "Darwin arm64",
      browser: "Chrome",
    };
    const existing = buildDemoHealthReport({
      commit: "oldcommit",
      recordedAt: "2026-12-21T00:00:00Z",
      adapter: hwAdapter,
      demos: [
        {
          slug: "flagship-room",
          title: "Flagship Period Room",
          interaction: "walk",
          ready: true,
          loadMs: 2100,
          interactionP50Ms: 16.7,
          interactionP95Ms: 22.4,
          picture: cleanPic,
          brokenReadouts: [],
        },
        {
          slug: "aurora",
          title: "Polar Aurora",
          interaction: "orbit",
          ready: true,
          loadMs: 1410,
          interactionP50Ms: 16.7,
          interactionP95Ms: 19.0,
          picture: cleanPic,
          brokenReadouts: [],
        },
        {
          slug: "waves",
          title: "Waves",
          interaction: "orbit",
          ready: true,
          loadMs: 520,
          interactionP50Ms: 16.6,
          interactionP95Ms: 18.2,
          picture: cleanPic,
          brokenReadouts: [],
        },
      ],
    });
    assert.equal(existing.verdict, "advisory");

    const beforeFlagshipBytes = Buffer.from(JSON.stringify(existing.demos[0]), "utf8");
    const beforeWavesBytes = Buffer.from(JSON.stringify(existing.demos[2]), "utf8");

    const merged = mergeDemoHealthReport(existing, {
      commit: "newcommit",
      recordedAt: "2027-01-02T00:00:00Z",
      adapter: hwAdapter,
      manifestSlugs: ["flagship-room", "aurora", "waves"],
      measuredDemos: [
        {
          slug: "aurora",
          title: "Polar Aurora",
          interaction: "orbit",
          ready: true,
          loadMs: 142,
          interactionP50Ms: 16.66,
          interactionP95Ms: 16.67,
          picture: cleanPic,
          brokenReadouts: [],
        },
      ],
    });

    assert.deepEqual(
      merged.demos.map((d) => d.slug),
      ["flagship-room", "aurora", "waves"],
    );
    assert.equal(merged.commit, "newcommit");
    assert.equal(merged.recordedAt, "2027-01-02T00:00:00Z");
    assert.equal(merged.verdict, "pass");
    assert.equal(merged.demos[1].loadMs, 142);
    assert.equal(merged.demos[1].status, "pass");
    assert.equal(
      Buffer.compare(Buffer.from(JSON.stringify(merged.demos[0]), "utf8"), beforeFlagshipBytes),
      0,
      "unmeasured flagship-room entry changed bytes",
    );
    assert.equal(
      Buffer.compare(Buffer.from(JSON.stringify(merged.demos[2]), "utf8"), beforeWavesBytes),
      0,
      "unmeasured waves entry changed bytes",
    );

    // Empty measuredDemos preserves every entry byte-for-byte.
    const unchanged = mergeDemoHealthReport(existing, {
      commit: "noopcommit",
      recordedAt: "2027-01-02T00:00:01Z",
      adapter: hwAdapter,
      manifestSlugs: ["flagship-room", "aurora", "waves"],
      measuredDemos: [],
    });
    assert.equal(
      Buffer.compare(Buffer.from(JSON.stringify(unchanged.demos), "utf8"), Buffer.from(JSON.stringify(existing.demos), "utf8")),
      0,
    );

    // CLI flag parsing defaults merge to false and enables it with --merge.
    assert.equal(parseDemoHealthArgs([]).merge, false);
    assert.equal(parseDemoHealthArgs(["--demo", "aurora", "--merge"]).merge, true);

    // End-to-end runDemoHealthSweep with --merge rewrites only the named demo on disk.
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "demo-health-merge-ok-"));
    try {
      const manifestPath = path.join(dir, "manifest.json");
      const outPath = path.join(dir, "demo-health.json");
      fs.writeFileSync(
        manifestPath,
        JSON.stringify([
          { slug: "flagship-room", title: "Flagship Period Room", interaction: "walk" },
          { slug: "aurora", title: "Polar Aurora", interaction: "orbit" },
          { slug: "waves", title: "Waves", interaction: "orbit" },
        ]),
      );
      fs.writeFileSync(outPath, `${JSON.stringify(existing, null, 2)}\n`);

      const swept = await runDemoHealthSweep(
        {
          manifest: manifestPath,
          out: outPath,
          demos: ["aurora"],
          interactionSeconds: 0.05,
          timeoutMs: 5_000,
          merge: true,
        },
        REPO_ROOT,
        { loadPlaywrightFn: makeFakePlaywrightForSweep() },
      );

      const onDisk = JSON.parse(fs.readFileSync(outPath, "utf8"));
      assert.deepEqual(
        onDisk.demos.map((d) => d.slug),
        ["flagship-room", "aurora", "waves"],
      );
      assert.equal(swept.demos[1].slug, "aurora");
      assert.equal(
        Buffer.compare(Buffer.from(JSON.stringify(onDisk.demos[0]), "utf8"), beforeFlagshipBytes),
        0,
      );
      assert.equal(
        Buffer.compare(Buffer.from(JSON.stringify(onDisk.demos[2]), "utf8"), beforeWavesBytes),
        0,
      );
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  // Target acceptance test demo_health_merge_refuses_adapter_mismatch: refuses merging a software run into a hardware report (and vice versa) while leaving the existing file untouched.
  it("demo_health_merge_refuses_adapter_mismatch", async () => {
    const hwAdapter = {
      renderer: "webgpu",
      description: "Apple Metal (reference Mac)",
      software: false,
      machine: "Darwin arm64",
      browser: "Chrome",
    };
    const swAdapter = {
      renderer: "webgpu",
      description: "Google SwiftShader",
      software: true,
      machine: "Linux x64",
      browser: "Chrome",
    };
    const hwReport = buildDemoHealthReport({
      commit: "hwcommit",
      recordedAt: "2026-12-21T00:00:00Z",
      adapter: hwAdapter,
      demos: [],
    });
    const swReport = buildDemoHealthReport({
      commit: "swcommit",
      recordedAt: "2026-12-21T00:00:00Z",
      adapter: swAdapter,
      demos: [],
    });

    assert.throws(
      () => assertMergeCompatibleReport(hwReport, swAdapter),
      /adapter software mismatch/,
    );
    assert.throws(
      () => mergeDemoHealthReport(hwReport, { adapter: swAdapter, measuredDemos: [] }),
      /adapter software mismatch/,
    );
    assert.throws(
      () => assertMergeCompatibleReport(swReport, hwAdapter),
      /adapter software mismatch/,
    );
    assert.throws(
      () => assertMergeCompatibleReport(null, hwAdapter),
      /missing a demos array/,
    );
    assert.throws(
      () => assertMergeCompatibleReport({ demos: [] }, hwAdapter),
      /missing adapter metadata/,
    );
    assert.throws(
      () => assertMergeCompatibleReport(hwReport, null),
      /live adapter metadata is missing/,
    );

    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "demo-health-merge-refuse-"));
    try {
      const manifestPath = path.join(dir, "manifest.json");
      const outPath = path.join(dir, "demo-health.json");
      const missingOutPath = path.join(dir, "does-not-exist.json");
      fs.writeFileSync(
        manifestPath,
        JSON.stringify([{ slug: "aurora", title: "Polar Aurora", interaction: "orbit" }]),
      );
      const originalBytes = `${JSON.stringify(hwReport, null, 2)}\n`;
      fs.writeFileSync(outPath, originalBytes);

      let refusalCount = 0;
      try {
        await runDemoHealthSweep(
          {
            manifest: manifestPath,
            out: outPath,
            demos: ["aurora"],
            interactionSeconds: 0.05,
            timeoutMs: 5_000,
            allowSoftware: true,
            merge: true,
          },
          REPO_ROOT,
          {
            loadPlaywrightFn: makeFakePlaywrightForSweep({
              adapterInfo: { renderer: "webgpu", description: "Google SwiftShader", isFallback: true },
            }),
          },
        );
      } catch (err) {
        assert.match(String(err.message), /adapter software mismatch/);
        refusalCount += 1;
      }
      assert.equal(refusalCount, 1);
      // Post-condition: failed merge leaves the hardware report on disk byte-for-byte unchanged.
      assert.equal(fs.readFileSync(outPath, "utf8"), originalBytes);

      // Missing existing report with --merge also fails cleanly.
      await assert.rejects(
        () =>
          runDemoHealthSweep(
            {
              manifest: manifestPath,
              out: missingOutPath,
              demos: ["aurora"],
              merge: true,
            },
            REPO_ROOT,
            { loadPlaywrightFn: makeFakePlaywrightForSweep() },
          ),
        /existing report not found/,
      );
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  // Target acceptance test surf_load_ms: verifies surf startup options, real simbiguity_surf_wasm.simd.wasm plunging boot with uploadSceneTextures/syncSceneMeshes/frame, bit-exact fingerprint, and pins surf advisory load ceiling at <= 800 ms.
  it("surf_load_ms", async () => {
    const ceilingMs = DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.surf;
    assert.ok(ceilingMs <= 800, `expected surf load ceiling <= 800 ms, got ${ceilingMs} ms`);

    const execOpts = surfExecutorOptions({ preset: "plunging", dye: false });
    assert.equal(execOpts.verifyShaders, false);
    assert.ok(Array.isArray(execOpts.wgslShaderNames) && execOpts.wgslShaderNames.length === 17);
    assert.ok(Array.isArray(execOpts.glShaderNames) && execOpts.glShaderNames.length === 17);
    assert.ok(Array.isArray(execOpts.eagerPrograms) && execOpts.eagerPrograms.length === 13);

    const wasmBytes = fs.readFileSync(
      path.join(REPO_ROOT, "site/pkg/simbiguity_surf_wasm.simd.wasm"),
    );
    const surf = await loadSurf(wasmBytes);
    const uploadedMeshes = [];
    const uploadedTextures = [];
    const fakeExec = {
      uploadMesh: (id) => uploadedMeshes.push(id),
      uploadTexture: (id) => uploadedTextures.push(id),
    };
    const t0 = performance.now();
    const sim = surf.scene("plunging");
    const texVersions = new Map();
    uploadSurfTextures(sim, fakeExec, texVersions);
    const meshVer = syncSurfMeshes(sim, fakeExec, -1);
    const words = sim.frame(800, 500);
    const readouts = sim.readouts();
    const wasmBootMs = performance.now() - t0;
    const fp = sim.fingerprint();
    sim.free();

    assert.equal(fp, 4951221564694972488n);
    assert.ok(meshVer >= 1 && uploadedMeshes.length >= 3);
    assert.equal(uploadedTextures.length, 5);
    assert.ok(words.length > 100 && readouts.breakerLabel === "Plunging");
    assert.ok(wasmBootMs < 800, `real WASM surf boot took ${wasmBootMs.toFixed(1)} ms (>= 800 ms)`);

    const cleanPic = {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.4,
      minLuminanceVariance: 0.08,
      maxSpeckleFraction: 0.001,
      uncapturedErrorCount: 0,
      ok: true,
    };
    const underBudget = normalizeDemoEntry(
      {
        slug: "surf",
        ready: true,
        loadMs: Math.min(750, Math.round(wasmBootMs)),
        interactionP50Ms: 16,
        interactionP95Ms: 22,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(underBudget.status, "pass");
    assert.ok(underBudget.loadMs <= 800);

    const overBudget = normalizeDemoEntry(
      {
        slug: "surf",
        ready: true,
        loadMs: 1700,
        interactionP50Ms: 16,
        interactionP95Ms: 22,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(overBudget.status, "advisory");
    assert.ok(overBudget.issues.some((m) => m.includes("load 1700 ms > 800 ms advisory")));
  });

  // Target acceptance test glaciers_load_ms: verifies scoped glaciers startup options, real unclamped SIMD WASM Grow boot timing (< 700 ms) plus wire encoding and bit-exact fingerprints across all three presets, and pins the glaciers demo advisory load ceiling at <= 700 ms.
  it("glaciers_load_ms", async () => {
    const ceilingMs = DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.glaciers;
    assert.ok(ceilingMs <= 700, `expected glaciers load ceiling <= 700 ms, got ${ceilingMs} ms`);

    const execOpts = glaciersExecutorOptions();
    assert.equal(execOpts.verifyShaders, false);
    assert.equal(execOpts.wgslShaderNames.length, 16);
    assert.equal(execOpts.glShaderNames, undefined);
    assert.equal(execOpts.eagerPrograms.length, 13);
    assert.equal(execOpts.prewarmKeys("bgra8unorm").length, 13);

    const wasmBytes = fs.readFileSync(
      path.join(REPO_ROOT, "site/pkg/simbiguity_glaciers_wasm.simd.wasm"),
    );
    const frameBytes = fs.readFileSync(
      path.join(REPO_ROOT, "site/pkg/simbiguity_frame_wasm.wasm"),
    );
    const [engine, frameHost] = await Promise.all([
      loadGlaciers(wasmBytes),
      loadFrameHost(frameBytes),
    ]);
    const expected = [
      ["grow", -8387805807954802246n],
      ["retreat", -90920823915470726n],
      ["carve", -6082849630266847010n],
    ];
    let wasmBootMs = 0;
    for (const [slug, expectedFp] of expected) {
      const t0 = performance.now();
      const view = engine.scene(slug, frameHost);
      const wire = view.sceneWire();
      const readouts = view.readouts();
      const frameWords = view.frame(640, 480);
      const elapsedMs = performance.now() - t0;
      const fp = view.fingerprint();
      view.free();
      if (slug === "grow") wasmBootMs = elapsedMs;
      assert.equal(fp, expectedFp, `${slug}: SIMD WASM fingerprint mismatch`);
      assert.ok(wire.length > 2048, `${slug}: expected full scene wire > 2048 B`);
      assert.ok(frameWords.length > 10, `${slug}: expected non-empty first frame`);
      assert.equal(readouts.scene, slug);
    }
    assert.ok(wasmBootMs < 700, `real SIMD WASM glaciers boot took ${wasmBootMs.toFixed(1)} ms (>= 700 ms)`);
    assert.equal(
      grow_six_frame_command_fingerprint(engine, frameHost),
      GOLDEN_GROW_6FRAME_CMD_FP,
      "SIMD WASM 6-frame grow command-buffer fingerprint diverged from native golden",
    );

    const cleanPic = {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.4,
      minLuminanceVariance: 0.08,
      maxSpeckleFraction: 0.001,
      uncapturedErrorCount: 0,
      ok: true,
    };
    const underBudget = normalizeDemoEntry(
      {
        slug: "glaciers",
        ready: true,
        loadMs: Math.round(wasmBootMs),
        interactionP50Ms: 16,
        interactionP95Ms: 22,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(underBudget.status, "pass");
    assert.ok(underBudget.loadMs <= 700);

    const overBudget = normalizeDemoEntry(
      {
        slug: "glaciers",
        ready: true,
        loadMs: 1265,
        interactionP50Ms: 16,
        interactionP95Ms: 22,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(overBudget.status, "advisory");
    assert.ok(overBudget.issues.some((m) => m.includes("load 1265 ms > 700 ms advisory")));
  });
});

describe("demo-health metrics and CLI parsing", () => {
  // Parses orbit, walk, slider, and click interaction specs and extracts millisecond readouts safely.
  it("parses interaction specs and millisecond readout strings", () => {
    assert.deepEqual(parseInteractionSpec("orbit"), { type: "orbit", raw: "orbit" });
    assert.deepEqual(parseInteractionSpec("walk"), { type: "walk", raw: "walk" });
    assert.deepEqual(parseInteractionSpec("slider:speed"), {
      type: "slider",
      id: "speed",
      raw: "slider:speed",
    });
    assert.deepEqual(parseInteractionSpec("click:#reset"), {
      type: "click",
      selector: "#reset",
      raw: "click:#reset",
    });
    assert.deepEqual(parseInteractionSpec(""), { type: "orbit", raw: "orbit" });

    assert.equal(parseDemoReadoutMs("16.4 ms"), 16.4);
    assert.equal(parseDemoReadoutMs("solve: 771ms"), 771);
    assert.equal(parseDemoReadoutMs("—"), null);
    assert.equal(parseDemoReadoutMs(null), null);
  });

  // Builds canonical demo-health reports classifying pass, advisory, and fail verdicts with summary metrics.
  it("assembles demo health reports with pass advisory and fail classifications", () => {
    const cleanPic = {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.4,
      minLuminanceVariance: 0.08,
      maxSpeckleFraction: 0.001,
      uncapturedErrorCount: 0,
      ok: true,
    };

    const passing = buildDemoHealthReport({
      commit: "abc1234",
      adapter: { renderer: "webgpu", description: "Apple Metal", software: false },
      demos: [
        {
          slug: "waves",
          title: "Waves",
          interaction: "orbit",
          ready: true,
          loadMs: 850,
          interactionP50Ms: 16.0,
          interactionP95Ms: 17.5,
          sampleCount: 120,
          picture: cleanPic,
          brokenReadouts: [],
        },
      ],
    });
    assert.equal(passing.verdict, "pass");
    assert.equal(passing.summary.demosWithoutReadySignal, 0);
    assert.equal(passing.summary.overBudgetCount, 0);
    assert.equal(passing.demos[0].interactionFps, 62.5);

    const advisory = buildDemoHealthReport({
      adapter: { renderer: "webgpu", description: "Apple Metal", software: false },
      demos: [
        {
          slug: "indirect",
          ready: true,
          loadMs: 2100,
          interactionP50Ms: 42,
          interactionP95Ms: 50,
          picture: cleanPic,
          brokenReadouts: [],
        },
      ],
    });
    assert.equal(advisory.verdict, "advisory");
    assert.equal(advisory.summary.overBudgetCount, 1);
    assert.equal(advisory.summary.worstInteractionSlug, "indirect");
    assert.equal(advisory.demos[0].status, "advisory");

    const failing = buildDemoHealthReport({
      adapter: { renderer: "webgpu", description: "Apple Metal", software: false },
      demos: [
        {
          slug: "broken",
          ready: false,
          loadMs: 500,
          picture: { ...cleanPic, blankFrameCount: 1, ok: false },
          brokenReadouts: [{ selector: "#r-x", token: "[object Object]", snippet: "[object Object]" }],
        },
      ],
    });
    assert.equal(failing.verdict, "fail");
    assert.equal(failing.summary.demosWithoutReadySignal, 1);
    assert.equal(failing.summary.blankCanvasCount, 1);
    assert.equal(failing.summary.brokenReadoutCount, 1);
    assert.equal(failing.regressions.length, 1);
    assert.equal(DEMO_HEALTH_THRESHOLDS.interactionP95AdvisoryMs, 33);
  });

  // Verifies countLongFrames, computeHitchRatio, resolveLongFrameCount, and report summary worstHitchRatio and worstHitchSlug across typical, boundary, and empty inputs.
  it("computes long frame counts hitch ratios and worst hitch summary fields", () => {
    assert.equal(countLongFrames([], 16.7), 0);
    assert.equal(countLongFrames(null, 16.7), 0);
    assert.equal(countLongFrames([16.7, 50.0], 0), 0);
    assert.equal(countLongFrames([16.7, 50.0], Number.NaN), 0);
    // Cutoff is strictly > 2 * 16 = 32 ms, so 32.0 does not count while 32.1 and 50.0 do.
    assert.equal(countLongFrames([16.0, 16.5, 32.0, 32.1, 50.0, Number.NaN], 16.0), 2);
    assert.equal(countLongFrames([10, 25, 35], 10, 3), 1);

    assert.equal(computeHitchRatio({ interactionP50Ms: 16.0, interactionP99Ms: 40.0 }), 2.5);
    assert.equal(computeHitchRatio({ hitchRatio: 3.14159, interactionP50Ms: 16, interactionP99Ms: 16 }), 3.14);
    assert.equal(computeHitchRatio({ interactionP50Ms: 0, interactionP99Ms: 40.0 }), null);
    assert.equal(computeHitchRatio({ interactionP50Ms: 16.0, interactionP99Ms: null }), null);

    assert.equal(resolveLongFrameCount({ longFrameCount: 4 }, 16.0), 4);
    assert.equal(resolveLongFrameCount({ intervals: [16, 16, 40, 55] }, 16.0), 2);
    assert.equal(resolveLongFrameCount({}, 16.0), 0);

    const cleanPic = {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.4,
      minLuminanceVariance: 0.08,
      maxSpeckleFraction: 0.001,
      uncapturedErrorCount: 0,
      ok: true,
    };
    const report = buildDemoHealthReport({
      adapter: { renderer: "webgpu", description: "Apple Metal", software: false },
      demos: [
        {
          slug: "steady",
          ready: true,
          loadMs: 400,
          interactionP50Ms: 16.0,
          interactionP95Ms: 17.0,
          interactionP99Ms: 18.0,
          intervals: [16.0, 16.0, 17.0, 18.0],
          picture: cleanPic,
          brokenReadouts: [],
        },
        {
          slug: "hitchy",
          ready: true,
          loadMs: 500,
          interactionP50Ms: 16.0,
          interactionP95Ms: 22.0,
          interactionP99Ms: 64.0,
          longFrameCount: 3,
          picture: cleanPic,
          brokenReadouts: [],
        },
      ],
    });
    assert.equal(report.demos[0].hitchRatio, 1.13);
    assert.equal(report.demos[0].longFrameCount, 0);
    assert.equal(report.demos[1].hitchRatio, 4);
    assert.equal(report.demos[1].longFrameCount, 3);
    assert.equal(report.summary.worstHitchRatio, 4);
    assert.equal(report.summary.worstHitchSlug, "hitchy");
  });

  // Verifies normalizeDemoEntry and classifyDemoEntry directly across pass, advisory, fail, and skipped demo measurements.
  it("normalizes and classifies individual demo entries directly", () => {
    const cleanPic = {
      frameCount: 2,
      blankFrameCount: 0,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.4,
      minLuminanceVariance: 0.08,
      maxSpeckleFraction: 0.001,
      uncapturedErrorCount: 0,
      ok: true,
    };

    const skipped = classifyDemoEntry(
      { skipped: true, skipReason: "skipped: no webgpu" },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(skipped.status, "skipped");
    assert.deepEqual(skipped.issues, ["skipped: no webgpu"]);

    const failed = classifyDemoEntry(
      {
        skipped: false,
        ready: false,
        error: "timeout",
        picture: { frameCount: 0, blankFrameCount: 1, blackFrameCount: 1, uncapturedErrorCount: 1 },
        brokenReadouts: [{ token: "NaN" }],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(failed.status, "fail");
    assert.ok(failed.issues.some((i) => i.includes("timeout")));
    assert.ok(failed.issues.some((i) => i.includes("broken readout")));

    const normalizedPass = normalizeDemoEntry(
      {
        slug: "pendulum",
        ready: true,
        loadMs: 320,
        interactionP50Ms: 16,
        interactionP95Ms: 18,
        interactionP99Ms: 24,
        intervals: [16, 16, 18, 24],
        sampleCount: 4,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(normalizedPass.status, "pass");
    assert.equal(normalizedPass.hitchRatio, 1.5);
    assert.equal(normalizedPass.longFrameCount, 0);

    const normalizedAdvisory = normalizeDemoEntry(
      {
        slug: "heavy",
        ready: true,
        loadMs: 500,
        interactionP50Ms: 20,
        interactionP95Ms: 45,
        interactionP99Ms: 60,
        intervals: [20, 20, 45, 60],
        sampleCount: 4,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(normalizedAdvisory.status, "advisory");
    assert.equal(normalizedAdvisory.hitchRatio, 3);
    assert.equal(normalizedAdvisory.longFrameCount, 2);

    // Per-slug advisory load ceiling (`air <= 1500 ms`) passes at or below budget and flags advisory above budget.
    assert.equal(DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.air, 1500);
    const airFast = buildDemoHealthReport({
      adapter: { renderer: "webgpu", description: "Apple Metal", software: false },
      demos: [
        {
          slug: "air",
          ready: true,
          loadMs: 1450,
          interactionP50Ms: 16,
          interactionP95Ms: 18,
          picture: cleanPic,
          brokenReadouts: [],
        },
      ],
    });
    assert.equal(airFast.verdict, "pass");
    assert.equal(airFast.demos[0].status, "pass");

    const airSlow = buildDemoHealthReport({
      adapter: { renderer: "webgpu", description: "Apple Metal", software: false },
      demos: [
        {
          slug: "air",
          ready: true,
          loadMs: 1850,
          interactionP50Ms: 16,
          interactionP95Ms: 18,
          picture: cleanPic,
          brokenReadouts: [],
        },
      ],
    });
    assert.equal(airSlow.verdict, "advisory");
    assert.equal(airSlow.demos[0].status, "advisory");
    assert.ok(airSlow.demos[0].issues.some((m) => m.includes("load 1850 ms > 1500 ms advisory")));

    // Per-slug advisory load ceiling (`house <= 2000 ms`) passes at or below budget and flags advisory above budget.
    assert.equal(DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.house, 2000);
    const houseFast = buildDemoHealthReport({
      adapter: { renderer: "webgpu", description: "Apple Metal", software: false },
      demos: [
        {
          slug: "house",
          ready: true,
          loadMs: 1950,
          interactionP50Ms: 16,
          interactionP95Ms: 24,
          picture: cleanPic,
          brokenReadouts: [],
        },
      ],
    });
    assert.equal(houseFast.verdict, "pass");
    assert.equal(houseFast.demos[0].status, "pass");

    const houseSlow = buildDemoHealthReport({
      adapter: { renderer: "webgpu", description: "Apple Metal", software: false },
      demos: [
        {
          slug: "house",
          ready: true,
          loadMs: 2400,
          interactionP50Ms: 16,
          interactionP95Ms: 24,
          picture: cleanPic,
          brokenReadouts: [],
        },
      ],
    });
    assert.equal(houseSlow.verdict, "advisory");
    assert.equal(houseSlow.demos[0].status, "advisory");
    assert.ok(houseSlow.demos[0].issues.some((m) => m.includes("load 2400 ms > 2000 ms advisory")));

    // Per-slug advisory load ceiling (`breakage <= 900 ms`) passes at or below budget and flags advisory above budget.
    assert.equal(DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.breakage, 900);
    const breakageFast = buildDemoHealthReport({
      adapter: { renderer: "webgpu", description: "Apple Metal", software: false },
      demos: [
        {
          slug: "breakage",
          ready: true,
          loadMs: 730,
          interactionP50Ms: 16,
          interactionP95Ms: 18,
          picture: cleanPic,
          brokenReadouts: [],
        },
      ],
    });
    assert.equal(breakageFast.verdict, "pass");
    assert.equal(breakageFast.demos[0].status, "pass");

    const breakageSlow = buildDemoHealthReport({
      adapter: { renderer: "webgpu", description: "Apple Metal", software: false },
      demos: [
        {
          slug: "breakage",
          ready: true,
          loadMs: 1050,
          interactionP50Ms: 16,
          interactionP95Ms: 18,
          picture: cleanPic,
          brokenReadouts: [],
        },
      ],
    });
    assert.equal(breakageSlow.verdict, "advisory");
    assert.equal(breakageSlow.demos[0].status, "advisory");
    assert.ok(breakageSlow.demos[0].issues.some((m) => m.includes("load 1050 ms > 900 ms advisory")));

    // Per-slug advisory load ceiling (`avalanche <= 800 ms`) passes at or below budget and flags advisory above budget.
    assert.equal(DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.avalanche, 800);
    const avalancheFast = buildDemoHealthReport({
      adapter: { renderer: "webgpu", description: "Apple Metal", software: false },
      demos: [
        {
          slug: "avalanche",
          ready: true,
          loadMs: 750,
          interactionP50Ms: 16,
          interactionP95Ms: 22,
          picture: cleanPic,
          brokenReadouts: [],
        },
      ],
    });
    assert.equal(avalancheFast.verdict, "pass");
    assert.equal(avalancheFast.demos[0].status, "pass");

    const avalancheSlow = buildDemoHealthReport({
      adapter: { renderer: "webgpu", description: "Apple Metal", software: false },
      demos: [
        {
          slug: "avalanche",
          ready: true,
          loadMs: 1555,
          interactionP50Ms: 16,
          interactionP95Ms: 22,
          picture: cleanPic,
          brokenReadouts: [],
        },
      ],
    });
    assert.equal(avalancheSlow.verdict, "advisory");
    assert.equal(avalancheSlow.demos[0].status, "advisory");
    assert.ok(avalancheSlow.demos[0].issues.some((m) => m.includes("load 1555 ms > 800 ms advisory")));

    const otherSlow = classifyDemoEntry(
      {
        slug: "shadows",
        skipped: false,
        ready: true,
        loadMs: 2500,
        interactionP95Ms: 18,
        picture: cleanPic,
        brokenReadouts: [],
      },
      DEMO_HEALTH_THRESHOLDS,
    );
    assert.equal(otherSlow.status, "pass");
  });

  // Parses standalone demo-health CLI flags and runner --demo-health flags while rejecting unknown arguments.
  it("parses demo-health CLI flags and runner flags", () => {
    const standalone = parseDemoHealthArgs([
      "--manifest", "m.json",
      "--out", "out.json",
      "--demo", "waves",
      "--demo", "acoustics",
      "--interaction-seconds", "1.5",
      "--timeout-ms", "8000",
      "--headed",
      "--allow-software",
    ]);
    assert.equal(standalone.manifest, "m.json");
    assert.equal(standalone.out, "out.json");
    assert.deepEqual(standalone.demos, ["waves", "acoustics"]);
    assert.equal(standalone.interactionSeconds, 1.5);
    assert.equal(standalone.timeoutMs, 8000);
    assert.equal(standalone.headed, true);
    assert.equal(standalone.allowSoftware, true);
    assert.throws(() => parseDemoHealthArgs(["--bogus"]), /unknown argument/);

    const runner = parseCliArgs([
      "--demo-health",
      "--demo-health-out", "custom.json",
      "--interaction-seconds", "2.5",
      "--demo", "waves",
    ]);
    assert.equal(runner.demoHealth, true);
    assert.equal(runner.demoHealthOut, "custom.json");
    assert.equal(runner.interactionSeconds, 2.5);
    assert.deepEqual(runner.demos, ["waves"]);
  });

  // Verifies browser probe script syntax and exercises probe helpers against minimal fake Playwright page objects.
  it("builds valid probe init script and exercises probe helper contracts", async () => {
    const src = buildHealthProbeInitScript();
    assert.doesNotThrow(() => new Function(src));

    const fakePng = Buffer.from([137, 80, 78, 71]);
    const calls = [];
    const fakePage = {
      goto: async () => {},
      close: async () => {},
      evaluate: async (fn, arg) => {
        if (arg && typeof arg === "object" && "id" in arg) {
          calls.push(`slider:${arg.id}`);
          return;
        }
        const s = String(fn);
        if (s.includes("requestAdapter")) {
          return { renderer: "webgpu", description: "Apple Metal", isFallback: false };
        }
        if (s.includes("querySelectorAll(\"canvas\")")) {
          return { tag: "canvas", id: null, idx: 0 };
        }
        return { entries: [{ selector: "#r-ok", text: "10 ms" }], pacer: null, frameText: "10 ms", stepText: "" };
      },
      locator: () => ({
        first: () => ({
          screenshot: async () => fakePng,
          click: async () => { calls.push("click"); },
          boundingBox: async () => ({ x: 0, y: 0, width: 200, height: 200 }),
        }),
      }),
      screenshot: async () => fakePng,
      keyboard: {
        down: async (k) => calls.push(`down:${k}`),
        up: async (k) => calls.push(`up:${k}`),
      },
      mouse: {
        move: async () => {},
        down: async () => calls.push("mouse:down"),
        up: async () => calls.push("mouse:up"),
      },
    };
    const fakeBrowser = { newPage: async () => fakePage };

    const adapter = await detectGpuAdapter(fakeBrowser, 8080, { machine: "Linux", browser: "Chrome" });
    assert.equal(adapter.software, false);
    assert.equal(adapter.renderer, "webgpu");

    const png = await capturePrimaryVisualPng(fakePage);
    assert.deepEqual(png, fakePng);

    await driveDemoInteraction(fakePage, "walk", 60);
    await driveDemoInteraction(fakePage, "slider:freq", 60);
    await driveDemoInteraction(fakePage, "click:#btn", 60);
    await driveDemoInteraction(fakePage, "orbit", 60);
    assert.ok(calls.includes("down:KeyW"));
    assert.ok(calls.includes("slider:freq"));
    assert.ok(calls.includes("click"));
    assert.ok(calls.includes("mouse:down"));

    const dom = await collectDomReadouts(fakePage);
    assert.equal(dom.frameText, "10 ms");
  });

  // Verifies buildFailedDemoEntry and measureSingleDemo across success, failure, and webgl-only adapter skip paths.
  it("measures single demo entries and maps errors cleanly", async () => {
    const failed = buildFailedDemoEntry({ slug: "aurora", title: "Polar Aurora" }, "orbit", "boom");
    assert.equal(failed.slug, "aurora");
    assert.equal(failed.ready, false);
    assert.equal(failed.error, "boom");
    assert.equal(failed.picture.ok, false);

    const { chromium: okChromium } = makeFakePlaywrightForSweep()();
    const okBrowser = await okChromium.launch();
    const okEntry = await measureSingleDemo(
      okBrowser,
      8080,
      { slug: "aurora", title: "Polar Aurora", interaction: "orbit" },
      { timeoutMs: 5_000, interactionSeconds: 0.05, screenshotDir: null, gpuMode: "hardware" },
    );
    assert.equal(okEntry.slug, "aurora");
    assert.equal(okEntry.ready, true);
    assert.equal(okEntry.error, null);
    assert.equal(okEntry.picture.ok, true);

    const { chromium: errChromium } = makeFakePlaywrightForSweep({
      throwOnGoto: "WebGPU unavailable on this host",
    })();
    const errBrowser = await errChromium.launch();
    const skippedEntry = await measureSingleDemo(
      errBrowser,
      8080,
      { slug: "aurora", title: "Polar Aurora", interaction: "orbit" },
      { timeoutMs: 5_000, interactionSeconds: 0.05, screenshotDir: null, gpuMode: "webgl-only" },
    );
    assert.equal(skippedEntry.skipped, true);

    const failedEntry = await measureSingleDemo(
      errBrowser,
      8080,
      { slug: "aurora", title: "Polar Aurora", interaction: "orbit" },
      { timeoutMs: 5_000, interactionSeconds: 0.05, screenshotDir: null, gpuMode: "hardware" },
    );
    assert.equal(failedEntry.ready, false);
    assert.match(failedEntry.error, /WebGPU unavailable/);
  });
});

describe("demo-health live Chromium sweep", () => {
  // Target acceptance test demos_without_ready_signal: verifies the committed baseline and live Chromium sweep on a retrofitted demo report zero demos without a ready signal while refusing SwiftShader by default.
  it("demos_without_ready_signal", async () => {
    const committed = JSON.parse(
      fs.readFileSync(path.join(REPO_ROOT, "site/status/demo-health.json"), "utf8"),
    );
    assert.equal(committed.summary.demosWithoutReadySignal, 0);
    assert.equal(committed.summary.targetDemosWithoutReadySignal, 0);

    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "demo-health-sweep-"));
    try {
      const outPath = path.join(dir, "demo-health.json");
      const report = await runDemoHealthSweep(
        {
          manifest: "site/demos/manifest.json",
          out: outPath,
          demos: ["acoustics"],
          interactionSeconds: 0.4,
          timeoutMs: 15_000,
          allowSoftware: true,
        },
        REPO_ROOT,
      );
      assert.equal(report.demos.length, 1);
      assert.equal(report.demos[0].slug, "acoustics");
      assert.equal(report.demos[0].ready, true);
      assert.equal(report.summary.demosWithoutReadySignal, 0);
      assert.equal(report.demos[0].brokenReadouts.length, 0);
      assert.ok(report.demos[0].picture.frameCount >= 1);
      assert.ok(fs.existsSync(outPath), "expected report JSON written to disk");

      if (report.adapter.software) {
        await assert.rejects(
          () =>
            runDemoHealthSweep(
              {
                manifest: "site/demos/manifest.json",
                out: outPath,
                demos: ["acoustics"],
                interactionSeconds: 0.3,
                timeoutMs: 15_000,
                allowSoftware: false,
              },
              REPO_ROOT,
            ),
          /Refusing to run demo-health sweep on software adapter/,
        );
      }
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  // Target acceptance test gaits_interaction_frame_ms_p95: verifies the GPU-skinned gaits paddock demo loads cleanly with zero errors and non-blank frames.
  it("gaits_interaction_frame_ms_p95", { timeout: 60_000 }, async () => {
    const hud = formatPaddockHud({ gait: "trot", froude: 1.09 });
    assert.equal(hud.badgeText, "TROT · Fr = 1.09");
    assert.equal(hud.crossedHalf, true);

    const report = await getSharedGaitsSweep();
    assert.equal(report.demos.length, 1);
    const entry = report.demos[0];
    assert.equal(entry.slug, "gaits");
    assert.equal(entry.ready, true);
    assert.equal(entry.error, null, `unexpected demo error: ${entry.error}`);
    assert.equal(entry.picture.uncapturedErrorCount, 0, "unexpected WebGPU uncaptured errors");
    assert.equal(
      entry.brokenReadouts.length,
      0,
      `broken readouts: ${JSON.stringify(entry.brokenReadouts)}`,
    );
    assert.equal(entry.picture.ok, true, `picture check failed: ${JSON.stringify(entry.picture)}`);
    assert.ok(entry.picture.frameCount >= 1);
  });

  // Hardware-GPU frame budget for gaits_interaction_frame_ms_p95: enforces <= 16.7 ms p95 on hardware GPUs and explicitly skips on software adapters.
  it("gaits_interaction_frame_ms_p95_hardware_budget", { timeout: 60_000 }, async (t) => {
    const report = await getSharedGaitsSweep();
    if (!requireHardwareAdapter(t, report.adapter.software)) return;
    const entry = report.demos[0];
    assert.ok(
      typeof entry.interactionP95Ms === "number" && entry.interactionP95Ms <= 16.7,
      `hardware gaits interaction frame p95 ${entry.interactionP95Ms} ms exceeded 16.7 ms target`,
    );
  });
});
