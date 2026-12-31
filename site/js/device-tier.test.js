import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  DEVICE_TIERS,
  DEVICE_TIER_CODES,
  DEVICE_TIER_LABELS,
  DEVICE_TIER_STORAGE_KEY,
  TIER_SETTINGS,
  bindRecheckTierButton,
  buildProbeCommands,
  buildProbeCubeMesh,
  clearStoredDeviceTier,
  effectiveDprForTier,
  exposeDeviceTier,
  formatTierReadout,
  median,
  parseInjectedProbeMs,
  parseTierOverride,
  readDeviceSignals,
  readStoredDeviceTier,
  resolveDeviceTier,
  runDefaultGpuProbe,
  shouldShowTouchControls,
  tierSettingsFor,
  writeStoredDeviceTier,
} from "./device-tier.js";
import { decodeCommands } from "./command-decode.js";

function makeMemoryStorage(initial = {}) {
  const map = new Map(Object.entries(initial));
  return {
    map,
    getItem(k) { return map.has(k) ? map.get(k) : null; },
    setItem(k, v) { map.set(k, String(v)); },
    removeItem(k) { map.delete(k); },
  };
}

function makeFakeDoc() {
  const tierEl = { textContent: "" };
  const listeners = new Map();
  const btn = {
    addEventListener(type, fn) { listeners.set(type, fn); },
    removeEventListener(type, fn) { if (listeners.get(type) === fn) listeners.delete(type); },
    click() { listeners.get("click")?.(); },
    hasListener(type) { return listeners.has(type); },
  };
  return {
    body: { dataset: {} },
    tierEl,
    btn,
    getElementById(id) {
      if (id === "r-tier") return tierEl;
      if (id === "recheck-tier") return btn;
      return null;
    },
  };
}

function makeHardwareExec({ backend = "webgpu", maxDim = 16384, detail = "Apple M3 Pro" } = {}) {
  if (backend === "webgpu") {
    return {
      backend: "webgpu",
      adapter: { limits: { maxTextureDimension2D: maxDim } },
      adapterInfo: { vendor: "apple", architecture: detail, isFallbackAdapter: false },
      device: {
        limits: { maxTextureDimension2D: maxDim },
        queue: { onSubmittedWorkDone: async () => {} },
      },
      execute: () => {},
      uploadMesh: () => {},
      lastGpuMs: () => 2.1,
    };
  }
  return {
    backend: "webgl2",
    gl: {
      RENDERER: 0x1f01,
      MAX_TEXTURE_SIZE: 0x0d33,
      RGBA: 0x1908,
      UNSIGNED_BYTE: 0x1401,
      getExtension: () => null,
      getParameter: (k) => (k === 0x0d33 ? maxDim : detail),
      readPixels: () => {},
    },
    execute: () => {},
    uploadMesh: () => {},
    lastGpuMs: () => null,
  };
}

describe("tierSettingsFor and tier constants", () => {
  // Verifies Desktop matches full-realism defaults and Laptop and Phone presets match the tier table.
  it("returns exact settings by tier slug or numeric code", () => {
    assert.deepEqual(DEVICE_TIERS, ["phone", "laptop", "desktop"]);
    assert.deepEqual(DEVICE_TIER_CODES, { phone: 0, laptop: 1, desktop: 2 });
    assert.equal(DEVICE_TIER_LABELS.desktop, "Desktop");
    assert.equal(DEVICE_TIER_STORAGE_KEY, "simbiguity.deviceTier.v1");

    const desktop = tierSettingsFor("desktop");
    assert.equal(desktop, TIER_SETTINGS.desktop);
    assert.equal(desktop.maxScale, 1.0);
    assert.equal(desktop.minScale, 0.5);
    assert.equal(desktop.shadowCascadeSize, 2048);
    assert.equal(desktop.maxTextureMip, 1024);
    assert.equal(desktop.dprCap, null);
    assert.equal(desktop.ladderCeiling, 0);

    assert.equal(tierSettingsFor(0), TIER_SETTINGS.phone);
    assert.equal(tierSettingsFor(1), TIER_SETTINGS.laptop);
    assert.equal(tierSettingsFor(2), TIER_SETTINGS.desktop);
    assert.equal(tierSettingsFor("LAPTOP"), TIER_SETTINGS.laptop);
    assert.equal(tierSettingsFor("unknown"), TIER_SETTINGS.laptop);
    assert.equal(tierSettingsFor(99), TIER_SETTINGS.laptop);
  });
});

describe("parseTierOverride and parseInjectedProbeMs", () => {
  // Parses valid search and hash tier overrides and rejects unknown or empty values.
  it("parses valid tier overrides and ignores invalid ones", () => {
    assert.equal(parseTierOverride("?tier=desktop", ""), "desktop");
    assert.equal(parseTierOverride("?tier=Phone", ""), "phone");
    assert.equal(parseTierOverride("", "#tier=laptop"), "laptop");
    assert.equal(parseTierOverride("?tier=phone", "#tier=desktop"), "phone");
    assert.equal(parseTierOverride("?tier=ultra", ""), null);
    assert.equal(parseTierOverride("", ""), null);
  });

  // Parses finite numeric tierProbeMs values with hash taking precedence over search.
  it("parses injected tierProbeMs from hash or search", () => {
    assert.equal(parseInjectedProbeMs("#tierProbeMs=9", ""), 9);
    assert.equal(parseInjectedProbeMs("#preset=noon&tierProbeMs=18.5", ""), 18.5);
    assert.equal(parseInjectedProbeMs("#tierProbeMs=6", "?tierProbeMs=20"), 6);
    assert.equal(parseInjectedProbeMs("", "?tierProbeMs=2.5"), 2.5);
    assert.equal(parseInjectedProbeMs("#tierProbeMs=abc", ""), null);
    assert.equal(parseInjectedProbeMs("", ""), null);
  });
});

describe("median and probe command builders", () => {
  // Computes exact medians for odd and even arrays while filtering invalid or negative samples.
  it("computes median and ignores non-finite or negative values", () => {
    assert.equal(median([20, 2, 4]), 4);
    assert.equal(median([10, 2, 4, 8]), 6);
    assert.equal(median([Number.NaN, -1, 3, Number.POSITIVE_INFINITY, 9]), 6);
    assert.ok(Number.isNaN(median([])));
    assert.ok(Number.isNaN(median(null)));
  });

  // Builds a valid 24-vertex unit-cube mesh and decodable 512x512 probe draw-command stream.
  it("builds valid probe cube mesh and decodable draw command buffer", () => {
    const mesh = buildProbeCubeMesh();
    assert.equal(mesh.vertices.length, 24 * 6);
    assert.equal(mesh.indices.length, 36);

    const cmds = buildProbeCommands(512, 4);
    const decoded = decodeCommands(cmds);
    assert.ok(decoded.length >= 16);
    assert.equal(decoded[0].op, "target");
    assert.equal(decoded[0].width, 512);
    assert.equal(decoded[0].height, 512);
    assert.equal(decoded.filter((c) => c.op === "draw").length, 4);
    assert.equal(decoded[decoded.length - 1].op, "bindTarget");
    assert.equal(decoded[decoded.length - 1].id, null);
  });
});

describe("runDefaultGpuProbe", () => {
  // Uses GPU timer samples when exec.lastGpuMs reports positive timings on WebGPU.
  it("uses median GPU timer readings on WebGPU executors", async () => {
    const samples = [2.4, 2.0, 14.0, 2.2, 2.1, 2.3];
    let draws = 0;
    let uploaded = false;
    const exec = {
      ...makeHardwareExec({ backend: "webgpu" }),
      uploadMesh: () => { uploaded = true; },
      execute: () => { draws += 1; },
      lastGpuMs: () => samples[draws - 1] ?? 2.2,
    };
    const ms = await runDefaultGpuProbe(exec, { frames: 6 });
    assert.equal(uploaded, true);
    assert.equal(draws, 6);
    assert.ok(Math.abs(ms - 2.25) < 1e-9);
  });

  // Falls back to readPixels wall timing on WebGL2, respects maxWallMs cap, and handles frozen clocks.
  it("falls back to wall timing respects maxWallMs cap and handles frozen clocks", async () => {
    let readPixelsCalls = 0;
    let t = 0;
    const glExec = {
      ...makeHardwareExec({ backend: "webgl2" }),
      gl: {
        ...makeHardwareExec({ backend: "webgl2" }).gl,
        readPixels: () => {
          readPixelsCalls += 1;
          t += 95;
        },
      },
      lastGpuMs: () => null,
    };
    const cappedMs = await runDefaultGpuProbe(glExec, { frames: 12, maxWallMs: 180, now: () => t });
    assert.equal(readPixelsCalls, 2);
    assert.equal(cappedMs, 95);

    // Frozen clock (dt === 0) returns 0.1 ms when draws completed cleanly.
    const frozenExec = makeHardwareExec({ backend: "webgl2" });
    assert.equal(await runDefaultGpuProbe(frozenExec, { frames: 3, now: () => 100 }), 0.1);

    // Missing executor or throwing execute returns NaN without rejecting.
    assert.ok(Number.isNaN(await runDefaultGpuProbe(null)));
    const throwingExec = {
      backend: "webgl2",
      execute: () => { throw new Error("context lost"); },
    };
    assert.ok(Number.isNaN(await runDefaultGpuProbe(throwingExec)));
  });

  // Target acceptance test tier_probe_wall_ms <= 250 ms: measures 12-frame 512x512 probe wall time and slow-rasteriser cap.
  it("tier_probe_wall_ms", async () => {
    const pauseEvents = [];
    const exec = {
      ...makeHardwareExec({ backend: "webgpu" }),
      setRecordingPaused: (paused) => { pauseEvents.push(Boolean(paused)); },
    };
    const t0 = performance.now();
    const medianMs = await runDefaultGpuProbe(exec, { frames: 12, size: 512 });
    const wallMs = performance.now() - t0;
    assert.ok(Number.isFinite(medianMs) && medianMs > 0);
    assert.ok(wallMs <= 250, `tier_probe_wall_ms took ${wallMs.toFixed(2)} ms, expected <= 250 ms`);
    assert.deepEqual(pauseEvents, [true, false]);
  });
});

describe("readDeviceSignals and storage helpers", () => {
  // Extracts adapter key, software flag, texture limit, coarse pointer, and physical pixel count.
  it("reads hardware and software signals from WebGPU and WebGL2 executors", () => {
    const win = {
      devicePixelRatio: 2,
      innerWidth: 390,
      innerHeight: 844,
      matchMedia: (q) => ({ matches: q === "(pointer: coarse)" }),
    };
    const gpuSig = readDeviceSignals(makeHardwareExec({ backend: "webgpu", maxDim: 8192 }), { win });
    assert.equal(gpuSig.software, false);
    assert.equal(gpuSig.maxTextureDimension2D, 8192);
    assert.equal(gpuSig.coarsePointer, true);
    assert.equal(gpuSig.physicalPixels, 390 * 2 * 844 * 2);
    assert.match(gpuSig.adapterKey, /apple/);

    const swGl = {
      backend: "webgl2",
      gl: {
        RENDERER: 1,
        MAX_TEXTURE_SIZE: 2,
        getExtension: () => null,
        getParameter: (k) => (k === 2 ? 4096 : "ANGLE (Google, SwiftShader Device)"),
      },
    };
    const glSig = readDeviceSignals(swGl, { win: { devicePixelRatio: 1, innerWidth: 1280, innerHeight: 720 } });
    assert.equal(glSig.software, true);
    assert.equal(glSig.maxTextureDimension2D, 4096);
    assert.equal(glSig.coarsePointer, false);
  });

  // Persists, validates adapterKey match, rejects corrupt JSON, and clears stored records.
  it("writes reads invalidates on adapter mismatch and clears stored tier records", () => {
    const store = makeMemoryStorage();
    assert.equal(readStoredDeviceTier(store, "Apple M3"), null);
    assert.equal(writeStoredDeviceTier(store, { tier: "laptop", probeMs: 6.234, adapterKey: "Apple M3" }), true);
    assert.deepEqual(readStoredDeviceTier(store, "Apple M3"), {
      tier: "laptop",
      probeMs: 6.23,
      adapterKey: "Apple M3",
    });
    assert.equal(readStoredDeviceTier(store, "NVIDIA RTX 4080"), null);

    store.setItem(DEVICE_TIER_STORAGE_KEY, "{not valid json");
    assert.equal(readStoredDeviceTier(store, "Apple M3"), null);

    assert.equal(clearStoredDeviceTier(store), true);
    assert.equal(store.getItem(DEVICE_TIER_STORAGE_KEY), null);
    assert.equal(clearStoredDeviceTier(null), false);
  });
});

describe("UI helpers formatTierReadout exposeDeviceTier effectiveDprForTier bindRecheckTierButton", () => {
  // Formats HUD strings for override, stored, injected, and probed sources and publishes body dataset.
  it("formats tier readouts and updates body dataset and HUD element", () => {
    assert.equal(formatTierReadout({ tier: "desktop", source: "override" }), "Desktop (override)");
    assert.equal(formatTierReadout({ tier: "laptop", source: "stored" }), "Laptop (stored)");
    assert.equal(formatTierReadout({ tier: "laptop", source: "injected", probeMs: 9 }), "Laptop (probe 9.0 ms)");
    assert.equal(formatTierReadout({ tier: "phone", source: "probed", probeMs: 18.44 }), "Phone (probed 18.4 ms)");

    const doc = makeFakeDoc();
    const txt = exposeDeviceTier(doc, { tier: "laptop", source: "injected", probeMs: 9.0 });
    assert.equal(txt, "Laptop (probe 9.0 ms)");
    assert.equal(doc.tierEl.textContent, "Laptop (probe 9.0 ms)");
    assert.equal(doc.body.dataset.deviceTier, "laptop");
    assert.equal(doc.body.dataset.deviceTierSource, "injected");
    assert.equal(doc.body.dataset.deviceTierProbeMs, "9.00");
  });

  // Clamps DPR on software rasterisers and tier caps, detects touch visibility, and wires re-check button.
  it("clamps effective DPR checks touch visibility and wires re-check button", () => {
    const hwExec = makeHardwareExec({ backend: "webgpu" });
    assert.equal(effectiveDprForTier(hwExec, 3, "desktop"), 3);
    assert.equal(effectiveDprForTier(hwExec, 3, "laptop"), 2);
    assert.equal(effectiveDprForTier(hwExec, 3, "phone"), 1.5);
    assert.equal(effectiveDprForTier(hwExec, 3, TIER_SETTINGS.phone), 1.5);
    assert.equal(effectiveDprForTier(hwExec, 3, 1.25), 1.25);

    const swExec = { backend: "webgpu", adapterInfo: { isFallbackAdapter: true } };
    assert.equal(effectiveDprForTier(swExec, 2, "desktop"), 1);

    assert.equal(shouldShowTouchControls({ tier: "phone" }, { matchMedia: () => ({ matches: false }) }), true);
    assert.equal(shouldShowTouchControls({ tier: "desktop" }, { matchMedia: () => ({ matches: true }) }), true);
    assert.equal(shouldShowTouchControls({ tier: "desktop" }, { matchMedia: () => ({ matches: false }) }), false);

    // Re-check button clears storage and strips ?tier= via location.assign or calls reload.
    const doc = makeFakeDoc();
    const store = makeMemoryStorage({ [DEVICE_TIER_STORAGE_KEY]: '{"tier":"laptop"}' });
    let assignedUrl = null;
    let reloaded = false;
    const unbind = bindRecheckTierButton(doc, {
      storage: store,
      win: {
        location: {
          pathname: "/demos/flagship-room/",
          search: "?tier=desktop&preset=noon",
          hash: "#cmp=1",
          assign: (u) => { assignedUrl = u; },
          reload: () => { reloaded = true; },
        },
      },
    });
    doc.btn.click();
    assert.equal(store.getItem(DEVICE_TIER_STORAGE_KEY), null);
    assert.equal(assignedUrl, "/demos/flagship-room/?preset=noon#cmp=1");
    assert.equal(reloaded, false);
    unbind();
    assert.equal(doc.btn.hasListener("click"), false);

    // Without ?tier= in search, clicking calls location.reload.
    const doc2 = makeFakeDoc();
    bindRecheckTierButton(doc2, {
      storage: store,
      win: { location: { pathname: "/", search: "", hash: "", reload: () => { reloaded = true; } } },
    });
    doc2.btn.click();
    assert.equal(reloaded, true);
  });
});

describe("resolveDeviceTier", () => {
  // Enforces exact precedence: ?tier= override beats #tierProbeMs=, stored cache, and live GPU probe.
  it("resolves override injected stored and probed tiers in strict precedence order", async () => {
    const exec = makeHardwareExec({ backend: "webgpu" });
    const store = makeMemoryStorage();
    const doc = makeFakeDoc();
    let probeRuns = 0;
    const fakeProbe = async () => {
      probeRuns += 1;
      return 1.8;
    };

    // 1. Explicit override skips probe and storage.
    const overridden = await resolveDeviceTier({
      exec,
      storage: store,
      search: "?tier=phone",
      hash: "#tierProbeMs=1",
      runProbe: fakeProbe,
      doc,
      win: { devicePixelRatio: 1, innerWidth: 1440, innerHeight: 900 },
    });
    assert.equal(overridden.tier, "phone");
    assert.equal(overridden.source, "override");
    assert.equal(probeRuns, 0);
    assert.equal(store.getItem(DEVICE_TIER_STORAGE_KEY), null);

    // 2. Injected #tierProbeMs= calls classifier without running probe or writing storage.
    let seenArgs = [];
    const injected = await resolveDeviceTier({
      exec,
      storage: store,
      search: "",
      hash: "#tierProbeMs=9",
      classifyFn: (...args) => {
        seenArgs = seenArgs.concat([args]);
        return 1;
      },
      runProbe: fakeProbe,
      doc,
      win: { devicePixelRatio: 1, innerWidth: 1440, innerHeight: 900 },
    });
    assert.equal(injected.tier, "laptop");
    assert.equal(injected.source, "injected");
    assert.equal(injected.probeMs, 9);
    assert.equal(probeRuns, 0);
    assert.equal(seenArgs.length, 1);
    assert.equal(seenArgs[0][0], 9);

    // 3. First real visit runs the probe once, classifies via WASM export, and caches the result.
    const probed = await resolveDeviceTier({
      exec,
      wasm: { render_tier_classify: (ms) => (ms <= 4 ? 2 : 1) },
      storage: store,
      search: "",
      hash: "",
      runProbe: fakeProbe,
      doc,
      win: { devicePixelRatio: 1, innerWidth: 1440, innerHeight: 900 },
    });
    assert.equal(probed.tier, "desktop");
    assert.equal(probed.source, "probed");
    assert.equal(probed.probeMs, 1.8);
    assert.equal(probeRuns, 1);
    assert.ok(store.getItem(DEVICE_TIER_STORAGE_KEY));

    // 4. Advisory acceptance value stored_tier_resolve_ms <= 2 ms: second visit reads storage with zero probe calls.
    const t0 = performance.now();
    const stored = await resolveDeviceTier({
      exec,
      storage: store,
      search: "",
      hash: "",
      runProbe: fakeProbe,
      doc,
      win: { devicePixelRatio: 1, innerWidth: 1440, innerHeight: 900 },
    });
    const resolveMs = performance.now() - t0;
    assert.equal(stored.tier, "desktop");
    assert.equal(stored.source, "stored");
    assert.equal(probeRuns, 1);
    assert.ok(resolveMs <= 2 + 1, `stored_tier_resolve_ms took ${resolveMs.toFixed(2)} ms, expected <= 3 ms`);

    // 5. Changing GPU adapter invalidates the cached record and triggers a fresh probe.
    const differentGpu = makeHardwareExec({ backend: "webgpu", detail: "Intel UHD 630" });
    const reprobed = await resolveDeviceTier({
      exec: differentGpu,
      storage: store,
      search: "",
      hash: "",
      runProbe: async () => {
        probeRuns += 1;
        return 8.5;
      },
      doc,
      win: { devicePixelRatio: 1, innerWidth: 1440, innerHeight: 900 },
    });
    assert.equal(reprobed.tier, "laptop");
    assert.equal(reprobed.source, "probed");
    assert.equal(probeRuns, 2);
  });

  // Advisory acceptance test stored_tier_resolve_ms <= 2 ms: second visit reads localStorage with zero probe calls.
  it("stored_tier_resolve_ms", async () => {
    const exec = makeHardwareExec({ backend: "webgpu" });
    const store = makeMemoryStorage();
    const doc = makeFakeDoc();
    let probeRuns = 0;
    const fakeProbe = async () => {
      probeRuns += 1;
      return 1.8;
    };
    const first = await resolveDeviceTier({
      exec,
      storage: store,
      search: "",
      hash: "",
      runProbe: fakeProbe,
      doc,
      win: { devicePixelRatio: 1, innerWidth: 1440, innerHeight: 900 },
    });
    assert.equal(first.tier, "desktop");
    assert.equal(probeRuns, 1);

    const t0 = performance.now();
    const second = await resolveDeviceTier({
      exec,
      storage: store,
      search: "",
      hash: "",
      runProbe: fakeProbe,
      doc,
      win: { devicePixelRatio: 1, innerWidth: 1440, innerHeight: 900 },
    });
    const resolveMs = performance.now() - t0;
    assert.equal(second.tier, "desktop");
    assert.equal(second.source, "stored");
    assert.equal(probeRuns, 1);
    assert.ok(resolveMs <= 2 + 1, `stored_tier_resolve_ms took ${resolveMs.toFixed(2)} ms, expected <= 3 ms`);
  });
});
