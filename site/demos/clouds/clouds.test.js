import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  DEFAULT_STATE,
  PRESETS,
  applyPreset,
  defaultPresetForPanel,
  parseHash,
  serializeHash,
} from "./state.js";
import {
  formatClockHour,
  formatControlLabels,
  formatJarReadouts,
  formatNightReadouts,
  formatParcelReadouts,
  renderReadoutsHtml,
  sampleNightAtHour,
} from "./readouts.js";
import { drawGridBox, setupCanvas } from "./draw-utils.js";
import {
  clientXToSurfaceTemp,
  drawCumulusColumn,
  drawSkewT,
  hitTestSurfaceHandle,
} from "./render-parcel.js";
import { drawNightChart, drawNightScene } from "./render-night.js";
import { drawJarChart, drawJarVessel } from "./render-jar.js";
import {
  createCloudSceneController,
  resolveParcelCapAltitude,
  syncCloudSceneState,
  uploadCloudSceneAssets,
} from "./scene-3d.js";
import { bindEvents, bindSkewTDrag, syncControls } from "./controls.js";
import {
  CLOUDS_GL_SHADERS,
  CLOUDS_WGSL_SHADERS,
  cloudsDeferredGlPrograms,
  cloudsDeferredPrewarmKeys,
  cloudsExecutorOptions,
  cloudsInitialGlPrograms,
  cloudsPrewarmKeys,
  createBootTimer,
  isDefaultCloudSceneState,
  scheduleDeferredPrewarm,
} from "./startup.js";

function makeStubCanvas(width = 520, height = 310) {
  const ops = [];
  const grad = { addColorStop() {} };
  const ctx = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "left",
    setTransform() {},
    clearRect() { ops.push("clearRect"); },
    save() {},
    restore() {},
    beginPath() {},
    closePath() {},
    rect() {},
    clip() {},
    moveTo() {},
    lineTo() {},
    arc() {},
    ellipse() {},
    setLineDash() {},
    fillRect() { ops.push("fillRect"); },
    strokeRect() { ops.push("strokeRect"); },
    fill() { ops.push("fill"); },
    stroke() { ops.push("stroke"); },
    fillText(text) { ops.push(`text:${text}`); },
    createLinearGradient() { return grad; },
    createRadialGradient() { return grad; },
  };
  return {
    ops,
    width: 0,
    height: 0,
    getBoundingClientRect: () => ({ left: 0, top: 0, width, height }),
    getContext: () => ctx,
  };
}

describe("defaultPresetForPanel", () => {
  // Maps each panel tab to its default scenario preset key.
  test("returns default preset for parcel night and jar panels", () => {
    assert.equal(defaultPresetForPanel("parcel"), "fair-cumulus");
    assert.equal(defaultPresetForPanel("night"), "clear-night");
    assert.equal(defaultPresetForPanel("jar"), "warm-cool-lid");
    assert.equal(defaultPresetForPanel("unknown"), "fair-cumulus");
  });
});

describe("applyPreset", () => {
  // Applies preset panel and values while preserving unrelated state keys.
  test("switches panel and loads preset values", () => {
    const next = applyPreset(DEFAULT_STATE, "thunderhead");
    assert.equal(next.panel, "parcel");
    assert.equal(next.preset, "thunderhead");
    assert.equal(next.surfaceTempC, 32.0);
    assert.equal(next.capStrengthC, 0.0);
  });

  // Returns a shallow clone unchanged when given an unknown preset key.
  test("ignores unknown preset names safely", () => {
    const next = applyPreset(DEFAULT_STATE, "nonexistent");
    assert.deepEqual(next, DEFAULT_STATE);
    assert.notEqual(next, DEFAULT_STATE);
  });
});

describe("parseHash and serializeHash", () => {
  // Empty hash returns defaults and round-tripping preserves panel parameters.
  test("round-trips parcel night and jar states through hash strings", () => {
    assert.deepEqual(parseHash(""), DEFAULT_STATE);

    const nightState = applyPreset(DEFAULT_STATE, "frosty-night");
    const nightHash = serializeHash(nightState);
    const parsedNight = parseHash(nightHash);
    assert.equal(parsedNight.panel, "night");
    assert.equal(parsedNight.preset, "frosty-night");
    assert.equal(parsedNight.nightDewPointC, -0.5);

    const jarState = applyPreset(DEFAULT_STATE, "warm-cool-lid");
    const parsedJar = parseHash(serializeHash(jarState));
    assert.equal(parsedJar.panel, "jar");
    assert.equal(parsedJar.jarWaterTempC, 32);
    assert.equal(parsedJar.jarLidTempC, 14);
  });

  // Clamps out-of-range hash parameters and enforces dew point <= surface temperature.
  test("clamps extreme values and keeps dew point at or below temperature", () => {
    const s = parseHash("#panel=parcel&t=15&td=25&cap=3&lapse=99");
    assert.equal(s.surfaceTempC, 15);
    assert.equal(s.surfaceDewPointC, 15);
    assert.equal(s.envLapseKPerKm, 9.2);
    assert.equal(s.capStrengthC, 3);
    assert.ok(s.capAltitudeM >= 2600);
  });
});

describe("formatClockHour", () => {
  // Formats sunset, midnight, intermediate hours, and dawn labels cleanly.
  test("formats hours since 20:00 sunset with landmark labels", () => {
    assert.equal(formatClockHour(0), "20:00 (sunset)");
    assert.equal(formatClockHour(4), "00:00 (midnight)");
    assert.equal(formatClockHour(6.5), "02:30");
    assert.equal(formatClockHour(10), "06:00 (dawn)");
  });
});

describe("formatControlLabels", () => {
  // Produces formatted readout strings for all 13 slider controls.
  test("formats slider labels including cap none state", () => {
    const labels = formatControlLabels({ ...DEFAULT_STATE, capStrengthC: 0 });
    assert.equal(labels["parcel-temp-val"], "25.0 °C");
    assert.equal(labels["parcel-cap-val"], "None");
    assert.equal(labels["night-hour-val"], "06:00 (dawn)");
    assert.equal(labels["jar-rh-val"], "35%");
    assert.equal(Object.keys(labels).length, 13);
  });
});

describe("formatParcelReadouts", () => {
  // Classifies clear sky, fair-weather cumulus, congestus, and cumulonimbus regimes.
  test("classifies cloud types and formats parcel metrics", () => {
    const base = {
      lclM: 1250,
      espyLclM: 1250,
      equilibriumLevelM: null,
      capeJPerKg: 0,
      maxUpdraftMS: 0,
      dryLapseKPerKm: 9.77,
      moistLapseAtLclKPerKm: 5.1,
    };
    const clear = Object.fromEntries(formatParcelReadouts(base));
    assert.equal(clear["Cloud"], "Clear sky");
    assert.equal(clear["Cloud top (EL)"], "None (stable)");

    const storm = Object.fromEntries(
      formatParcelReadouts({ ...base, equilibriumLevelM: 11800, capeJPerKg: 2600, maxUpdraftMS: 72.1 }),
    );
    assert.equal(storm["Cloud"], "Cumulonimbus");
    assert.equal(storm["CAPE"], "2600 J/kg");
  });
});

describe("sampleNightAtHour and formatNightReadouts", () => {
  // Picks nearest sample in series and formats clear, mist, and fog visibility classes.
  test("samples nearest night hour and formats visibility bands", () => {
    const series = [
      { hour: 0, surfaceTempC: 14, airTempC: 15, dewPointC: 11.5, dewMm: 0, frostMm: 0, fogLwcGPerM3: 0, visibilityM: 20000 },
      { hour: 5, surfaceTempC: 9.5, airTempC: 11.8, dewPointC: 11.2, dewMm: 0.05, frostMm: 0, fogLwcGPerM3: 0.02, visibilityM: 1800 },
      { hour: 10, surfaceTempC: 7.2, airTempC: 10.1, dewPointC: 10.1, dewMm: 0.14, frostMm: 0, fogLwcGPerM3: 0.25, visibilityM: 140 },
    ];
    assert.equal(sampleNightAtHour([], 4), null);
    assert.equal(sampleNightAtHour(series, 4.4).hour, 5);

    const summary = { ...series[2], dewOnsetHour: 2.0, fogOnsetHour: 8.0 };
    const fogOut = Object.fromEntries(formatNightReadouts(summary, series[2]));
    assert.equal(fogOut["Visibility"], "140 m (fog)");
    assert.equal(fogOut["Onset (dew / fog)"], "22:00 / 04:00");

    const mistOut = Object.fromEntries(formatNightReadouts(summary, series[1]));
    assert.equal(mistOut["Visibility"], "1.8 km (mist)");
  });
});

describe("formatJarReadouts and renderReadoutsHtml", () => {
  // Formats closed-jar summary pairs and renders HTML spans cleanly.
  test("formats jar readouts and builds readout strip HTML", () => {
    const pairs = formatJarReadouts({
      relativeHumidity: 0.985,
      vapourPressureHpa: 30.2,
      esWaterHpa: 47.6,
      esLidHpa: 16.0,
      dewPointC: 24.1,
      lidCondensateG: 0.085,
      evaporationRateGPerH: 0.21,
      condensationRateGPerH: 0.19,
      lidMisting: true,
    });
    const map = Object.fromEntries(pairs);
    assert.equal(map["Relative humidity"], "98.5%");
    assert.equal(map["Lid state"], "Misting / dripping");
    const html = renderReadoutsHtml(pairs.slice(0, 2));
    assert.match(html, /<span>Relative humidity:<strong>98\.5%<\/strong><\/span>/);
    assert.ok(Object.keys(PRESETS).length >= 10);
  });
});

describe("clouds canvas renderers and hit testing", () => {
  // Sets up HiDPI canvas box and strokes the padded chart grid via setupCanvas and drawGridBox.
  test("setupCanvas and drawGridBox configure canvas dimensions and inner plot area", () => {
    const prevWin = globalThis.window;
    globalThis.window = { devicePixelRatio: 2 };
    try {
      const canvas = makeStubCanvas(500, 310);
      const { ctx, w, h } = setupCanvas(canvas);
      assert.equal(w, 500);
      assert.equal(h, 310);
      assert.equal(canvas.width, 1000);
      const { pw, ph } = drawGridBox(ctx, { l: 40, r: 20, t: 10, b: 30 }, w, h);
      assert.equal(pw, 440);
      assert.equal(ph, 270);
      assert.ok(canvas.ops.includes("fillRect"));
      assert.ok(canvas.ops.includes("strokeRect"));
    } finally {
      globalThis.window = prevWin;
    }
  });

  // Exercises skew-T rendering, cumulus column rendering, and surface T/Td handle hit testing.
  test("drawSkewT drawCumulusColumn hitTestSurfaceHandle and clientXToSurfaceTemp work together", () => {
    const prevWin = globalThis.window;
    globalThis.window = { devicePixelRatio: 1 };
    try {
      const canvas = makeStubCanvas(520, 310);
      const data = {
        summary: {
          lclM: 1250,
          lfcM: 1300,
          equilibriumLevelM: 9200,
          capeJPerKg: 1850,
        },
        profile: [
          { altitudeM: 0, pressureHpa: 1013, parcelTempC: 25, envTempC: 25, envDewPointC: 15, buoyancyMS2: 0, saturated: false },
          { altitudeM: 1250, pressureHpa: 875, parcelTempC: 12.8, envTempC: 13.0, envDewPointC: 12.5, buoyancyMS2: -0.005, saturated: true },
          { altitudeM: 5000, pressureHpa: 540, parcelTempC: -6, envTempC: -12, envDewPointC: -20, buoyancyMS2: 0.22, saturated: true },
          { altitudeM: 9200, pressureHpa: 300, parcelTempC: -36, envTempC: -36, envDewPointC: -50, buoyancyMS2: 0, saturated: true },
        ],
      };
      drawSkewT(canvas, data, DEFAULT_STATE);
      assert.ok(canvas.ops.some((op) => op.startsWith("text:LCL")));
      assert.ok(canvas.ops.some((op) => op.startsWith("text:EL")));

      // Verify hitTestSurfaceHandle finds temp and dew handles at base y and rejects far clicks.
      const baseY = 310 - 36;
      const pw = 520 - 48 - 50;
      const tempX = 48 + ((DEFAULT_STATE.surfaceTempC - -30) / 72) * pw;
      const dewX = 48 + ((DEFAULT_STATE.surfaceDewPointC - -30) / 72) * pw;
      assert.equal(hitTestSurfaceHandle(canvas, tempX, baseY, DEFAULT_STATE), "temp");
      assert.equal(hitTestSurfaceHandle(canvas, dewX, baseY, DEFAULT_STATE), "dew");
      assert.equal(hitTestSurfaceHandle(canvas, tempX, 20, DEFAULT_STATE), null);
      assert.ok(Math.abs(clientXToSurfaceTemp(canvas, tempX) - DEFAULT_STATE.surfaceTempC) < 1e-6);

      const cloudCanvas = makeStubCanvas(420, 310);
      drawCumulusColumn(cloudCanvas, data);
      assert.ok(cloudCanvas.ops.some((op) => op.includes("CAPE: 1850")));
    } finally {
      globalThis.window = prevWin;
    }
  });

  // Exercises nocturnal meadow scene and cooling chart rendering without errors.
  test("drawNightScene and drawNightChart render dew frost and fog states", () => {
    const prevWin = globalThis.window;
    globalThis.window = { devicePixelRatio: 1 };
    try {
      const state = applyPreset(DEFAULT_STATE, "clear-night");
      const series = [
        { hour: 0, surfaceTempC: 14, airTempC: 15, dewPointC: 11.5, dewMm: 0, frostMm: 0, fogLwcGPerM3: 0, visibilityM: 20000 },
        { hour: 5, surfaceTempC: 9.2, airTempC: 11.5, dewPointC: 11.1, dewMm: 0.05, frostMm: 0, fogLwcGPerM3: 0.04, visibilityM: 900 },
        { hour: 10, surfaceTempC: 7.4, airTempC: 10.2, dewPointC: 10.2, dewMm: 0.14, frostMm: 0, fogLwcGPerM3: 0.22, visibilityM: 180 },
      ];
      const data = { summary: series[2], series };
      const sceneCanvas = makeStubCanvas(520, 310);
      const chartCanvas = makeStubCanvas(520, 310);
      drawNightScene(sceneCanvas, data, state);
      drawNightChart(chartCanvas, data, state);
      assert.ok(sceneCanvas.ops.some((op) => op.includes("Radiation fog")));
      assert.ok(chartCanvas.ops.some((op) => op === "text:Midnight"));
    } finally {
      globalThis.window = prevWin;
    }
  });

  // Exercises sealed-jar cross-section vessel and saturation chart rendering.
  test("drawJarVessel and drawJarChart render evaporation misting and pressure bars", () => {
    const prevWin = globalThis.window;
    globalThis.window = { devicePixelRatio: 1 };
    try {
      const state = applyPreset(DEFAULT_STATE, "warm-cool-lid");
      const data = {
        summary: {
          relativeHumidity: 0.88,
          vapourPressureHpa: 29.5,
          saturationPressureHpa: 33.6,
          esWaterHpa: 47.6,
          esLidHpa: 16.0,
          lidCondensateG: 0.09,
          evaporationRateGPerH: 0.21,
          condensationRateGPerH: 0.18,
          lidMisting: true,
        },
        series: [
          { minutes: 0, relativeHumidity: 0.35, vapourPressureHpa: 11.8, lidCondensateG: 0 },
          { minutes: 45, relativeHumidity: 0.88, vapourPressureHpa: 29.5, lidCondensateG: 0.09 },
        ],
      };
      const vesselCanvas = makeStubCanvas(520, 310);
      const chartCanvas = makeStubCanvas(520, 310);
      drawJarVessel(vesselCanvas, data, state);
      drawJarChart(chartCanvas, data);
      assert.ok(vesselCanvas.ops.some((op) => op.includes("RH 88.0%")));
      assert.ok(chartCanvas.ops.some((op) => op.includes("e_s(lid)")));
    } finally {
      globalThis.window = prevWin;
    }
  });
});

describe("3D volumetric cloud scene controller", () => {
  // Resolves inversion cap altitude to zero when cap strength is negligible.
  test("resolveParcelCapAltitude clears cap below threshold and enforces floor", () => {
    assert.equal(resolveParcelCapAltitude({ capStrengthC: 0, capAltitudeM: 2600 }), 0);
    assert.equal(resolveParcelCapAltitude({ capStrengthC: 3.5, capAltitudeM: 1200 }), 1800);
    assert.equal(resolveParcelCapAltitude({ capStrengthC: 3.5, capAltitudeM: 3100 }), 3100);
  });

  // Uploads textures, meshes, and 3D cloud noise volume into the WebGL2 executor.
  test("uploadCloudSceneAssets transfers textures meshes and cloud volume", () => {
    const uploaded = { textures: [], meshes: [], volumes: [] };
    const exec = {
      uploadTexture: (id, width, height, pixels, srgb) =>
        uploaded.textures.push({ id, width, height, len: pixels.length, srgb }),
      uploadMesh: (id, vertices, indices, surface) =>
        uploaded.meshes.push({ id, vLen: vertices.length, iLen: indices.length, surface }),
      uploadVolume: (id, w, h, d, data, repeat) =>
        uploaded.volumes.push({ id, w, h, d, len: data.length, repeat }),
    };
    const scene = {
      textures: () => [{ id: 0, width: 64, height: 64, pixels: new Uint8Array(16), srgb: true }],
      meshes: () => [{ id: 0, vertices: new Float32Array(12), indices: new Uint32Array(3), surface: null }],
      cloudVolume: () => ({ size: 32, data: new Uint8Array(32) }),
    };
    const summary = uploadCloudSceneAssets(scene, exec);
    assert.equal(summary.textureCount, 1);
    assert.equal(summary.meshCount, 1);
    assert.equal(summary.hasVolume, true);
    assert.equal(uploaded.textures[0].width, 64);
    assert.equal(uploaded.meshes[0].vLen, 12);
    assert.equal(uploaded.volumes[0].repeat, true);
  });

  // Syncs parcel and night thermodynamics states and executes encoded GPU frames.
  test("syncCloudSceneState and createCloudSceneController drive 3D rendering", () => {
    const recorded = [];
    const cloudScene = {
      textures: () => [],
      meshes: () => [],
      cloudVolume: () => null,
      setParcel: (p) => recorded.push(["parcel", p.surfaceTempC, p.capAltitudeM]),
      setNight: (n) => recorded.push(["night", n.airTempC, n.fogLwcGPerM3]),
      tick: (dt) => recorded.push(["tick", dt]),
      orbit: (dy, dp) => recorded.push(["orbit", Math.round(dy * 100), Math.round(dp * 100)]),
      zoom: (f) => recorded.push(["zoom", f]),
      renderFrame: (w, h) => {
        recorded.push(["frame", w, h]);
        return new Uint32Array([1, 2, 3]);
      },
      free: () => recorded.push(["free"]),
    };
    const exec = {
      uploadTexture() {},
      uploadMesh() {},
      uploadVolume() {},
      execute: (cmds) => recorded.push(["exec", cmds.length]),
    };
    const canvas = { clientWidth: 640, clientHeight: 360, width: 0, height: 0 };
    const ctrl = createCloudSceneController({ canvas, cloudScene, exec });

    syncCloudSceneState(null, DEFAULT_STATE);
    ctrl.sync(applyPreset(DEFAULT_STATE, "thunderhead"));
    ctrl.sync(applyPreset(DEFAULT_STATE, "clear-night"), {
      airTempC: 10.1,
      surfaceTempC: 7.2,
      dewPointC: 10.1,
      fogLwcGPerM3: 0.24,
    });
    ctrl.tick(0.05);
    ctrl.orbit(10, -5);
    ctrl.zoom(0.9);
    ctrl.free();

    assert.ok(recorded.some((r) => r[0] === "parcel" && r[1] === 32 && r[2] === 0));
    assert.ok(recorded.some((r) => r[0] === "night" && r[1] === 10.1 && r[2] === 0.24));
    assert.ok(recorded.some((r) => r[0] === "tick" && r[1] === 0.05));
    assert.ok(recorded.some((r) => r[0] === "exec" && r[1] === 3));
    assert.ok(recorded.some((r) => r[0] === "free"));
  });

  // Records uploadCloudSceneAssets timing on createBootTimer when an optional timer is provided.
  test("createCloudSceneController emits upload timing marks when timer is provided", () => {
    const fakePerf = {
      seenMarks: [],
      mark(name) { this.seenMarks.push(name); },
      measure(name, start, end) {
        return { name, duration: start === "clouds:upload-start" && end === "clouds:upload-end" ? 14.256 : 0 };
      },
    };
    const timer = createBootTimer(fakePerf);
    const cloudScene = { textures: () => [], meshes: () => [], cloudVolume: () => null };
    const exec = { uploadTexture() {}, uploadMesh() {}, uploadVolume() {}, execute() {} };
    const ctrl = createCloudSceneController({
      canvas: { clientWidth: 0, clientHeight: 0 },
      cloudScene,
      exec,
      timer,
    });
    assert.equal(typeof ctrl.draw, "function");
    assert.equal(timer.timings["clouds:uploadCloudSceneAssets"], 14.26);
    assert.equal(fakePerf.seenMarks.length, 2);
  });
});

describe("clouds startup configuration and prewarm helpers", () => {
  // Partitions frame-0 vs deferred WebGPU pipelines and WebGL2 programs cleanly by panel and preset.
  test("cloudsPrewarmKeys cloudsDeferredPrewarmKeys and GL program lists partition initial vs deferred passes", () => {
    assert.equal(CLOUDS_WGSL_SHADERS.length, 19);
    assert.equal(CLOUDS_GL_SHADERS.length, 19);

    const parcelInitial = cloudsPrewarmKeys("rgba8unorm", DEFAULT_STATE);
    const parcelDeferred = cloudsDeferredPrewarmKeys(DEFAULT_STATE);
    assert.ok(parcelInitial.includes("20:rgba16float:1:0:0:0:0:0"));
    assert.ok(parcelInitial.includes("7:rgba8unorm:1:1:0:0:0:0"));
    assert.ok(!parcelInitial.includes("33:rgba16float:1:0:0:0:0:0"));
    assert.ok(parcelDeferred.includes("33:rgba16float:1:0:0:0:0:0"));
    assert.ok(!parcelDeferred.includes("20:rgba16float:1:0:0:0:0:0"));

    const nightState = applyPreset(DEFAULT_STATE, "clear-night");
    const nightInitial = cloudsPrewarmKeys(undefined, nightState);
    const nightDeferred = cloudsDeferredPrewarmKeys(nightState);
    assert.ok(nightInitial.includes("7:bgra8unorm:1:1:0:0:0:0"));
    assert.ok(nightInitial.includes("33:rgba16float:1:0:0:0:0:0"));
    assert.ok(!nightInitial.includes("20:rgba16float:1:0:0:0:0:0"));
    assert.ok(nightDeferred.includes("20:rgba16float:1:0:0:0:0:0"));

    const overcastNight = { ...nightState, cloudCover: 0.7 };
    assert.equal(cloudsDeferredPrewarmKeys(overcastNight).length, 0);
    assert.equal(cloudsDeferredGlPrograms(overcastNight).length, 0);

    const parcelGlInit = cloudsInitialGlPrograms(DEFAULT_STATE);
    const parcelGlDef = cloudsDeferredGlPrograms(DEFAULT_STATE);
    assert.ok(parcelGlInit.includes(20) && !parcelGlInit.includes(33));
    assert.ok(parcelGlDef.includes(33) && !parcelGlDef.includes(20));

    const dryParcel = applyPreset(DEFAULT_STATE, "dry-afternoon");
    assert.ok(cloudsInitialGlPrograms(dryParcel).includes(33));
    assert.ok(cloudsDeferredGlPrograms(dryParcel).includes(20));
    assert.ok(cloudsPrewarmKeys("bgra8unorm", null).includes("20:rgba16float:1:0:0:0:0:0"));
  });

  // Builds scoped pickExecutor options disabling eager verifyShaders and wiring prewarm callbacks.
  test("cloudsExecutorOptions scopes shader lists and prewarm hooks", () => {
    const opts = cloudsExecutorOptions(DEFAULT_STATE);
    assert.equal(opts.verifyShaders, false);
    assert.equal(opts.wgslShaderNames, CLOUDS_WGSL_SHADERS);
    assert.equal(opts.glShaderNames, CLOUDS_GL_SHADERS);
    assert.deepEqual(opts.eagerPrograms, cloudsInitialGlPrograms(DEFAULT_STATE));
    assert.deepEqual(opts.prewarmKeys("bgra8unorm"), cloudsPrewarmKeys("bgra8unorm", DEFAULT_STATE));
  });

  // Detects when initial state matches CloudSceneView::new defaults so duplicate setParcel can be skipped.
  test("isDefaultCloudSceneState matches only fair-weather cumulus parcel defaults", () => {
    assert.equal(isDefaultCloudSceneState(DEFAULT_STATE), true);
    assert.equal(isDefaultCloudSceneState(null), false);
    assert.equal(isDefaultCloudSceneState(applyPreset(DEFAULT_STATE, "clear-night")), false);
    assert.equal(isDefaultCloudSceneState(applyPreset(DEFAULT_STATE, "thunderhead")), false);
    assert.equal(isDefaultCloudSceneState({ ...DEFAULT_STATE, surfaceTempC: 26 }), false);
    assert.equal(isDefaultCloudSceneState({ ...DEFAULT_STATE, capStrengthC: 0 }), false);
  });

  // Records rounded performance durations and tolerates missing or throwing Performance APIs.
  test("createBootTimer records measures and tolerates missing or failing performance objects", () => {
    const fakePerf = {
      count: 0,
      mark() { this.count += 1; },
      measure: (name) => ({ name, duration: 12.3456 }),
    };
    const timer = createBootTimer(fakePerf);
    timer.mark("a");
    timer.mark("b");
    timer.measure("boot", "a", "b");
    assert.equal(fakePerf.count, 2);
    assert.equal(timer.timings.boot, 12.35);

    const broken = createBootTimer({
      mark() { throw new Error("nope"); },
      measure() { throw new Error("nope"); },
    });
    assert.doesNotThrow(() => {
      broken.mark("x");
      broken.measure("y", "x", "z");
    });
    assert.equal(Object.keys(broken.timings).length, 0);

    const absent = createBootTimer(null);
    absent.mark("x");
    absent.measure("y", "x", "z");
    assert.equal(Object.keys(absent.timings).length, 0);
  });

  // Schedules deferred WebGPU pipeline prewarm and WebGL2 async program compilation cleanly.
  test("scheduleDeferredPrewarm warms deferred pipelines for webgpu and webgl2 executors", async () => {
    assert.equal(await scheduleDeferredPrewarm(null, DEFAULT_STATE), false);

    let warmedKeys = null;
    const wgpuExec = {
      backend: "webgpu",
      prewarmPipelines: async (keys) => { warmedKeys = keys; },
    };
    assert.equal(await scheduleDeferredPrewarm(wgpuExec, DEFAULT_STATE), true);
    assert.deepEqual(warmedKeys, cloudsDeferredPrewarmKeys(DEFAULT_STATE));
    assert.equal(
      await scheduleDeferredPrewarm(wgpuExec, { ...applyPreset(DEFAULT_STATE, "clear-night"), cloudCover: 0.8 }),
      false,
    );

    const compiled = [];
    const glExec = {
      backend: "webgl2",
      programs: { 10: {} },
      ensureProgramAsync: async (id) => { compiled.push(id); },
    };
    assert.equal(await scheduleDeferredPrewarm(glExec, DEFAULT_STATE), true);
    assert.ok(!compiled.includes(10));
    assert.ok(compiled.includes(33));

    const failingGl = {
      backend: "webgl2",
      programs: {},
      ensureProgramAsync: async () => { throw new Error("link failed"); },
    };
    assert.equal(await scheduleDeferredPrewarm(failingGl, DEFAULT_STATE), false);
    assert.equal(await scheduleDeferredPrewarm({ backend: "other" }, DEFAULT_STATE), false);
  });
});

describe("clouds DOM control syncing and event binding", () => {
  // Synchronizes tab selection, section visibility, slider values, and labels across panels.
  test("syncControls updates aria-selected tabs 3D header slider values and labels", () => {
    const makeEl = (extra = {}) => {
      const attrs = {};
      return {
        ...extra,
        value: "",
        textContent: "",
        hidden: false,
        attrs,
        setAttribute(k, v) { attrs[k] = v; },
      };
    };
    const elements = new Map([
      ["preset-summary", makeEl()],
      ["clouds-3d-panel", makeEl()],
      ["clouds-3d-title", makeEl()],
      ["parcel-temp", makeEl()],
      ["parcel-temp-val", makeEl()],
      ["parcel-dew", makeEl()],
      ["parcel-lapse", makeEl()],
      ["parcel-cap", makeEl()],
      ["night-lw", makeEl()],
      ["night-cloud", makeEl()],
      ["night-wind", makeEl()],
      ["night-td", makeEl()],
      ["night-hour", makeEl()],
      ["jar-water", makeEl()],
      ["jar-air", makeEl()],
      ["jar-lid", makeEl()],
      ["jar-rh", makeEl()],
    ]);
    const panelBtns = [makeEl({ dataset: { panel: "parcel" } }), makeEl({ dataset: { panel: "night" } })];
    const sections = [makeEl({ dataset: { panelSection: "parcel" } }), makeEl({ dataset: { panelSection: "night" } })];
    const presetBtns = [makeEl({ dataset: { preset: "clear-night" } })];
    const doc = {
      getElementById: (id) => elements.get(id) ?? null,
      querySelectorAll: (sel) => {
        if (sel === "[data-panel]") return panelBtns;
        if (sel === "[data-panel-section]") return sections;
        if (sel === "[data-preset]") return presetBtns;
        return [];
      },
    };

    const night = applyPreset(DEFAULT_STATE, "clear-night");
    syncControls(night, doc);
    assert.equal(panelBtns[1].attrs["aria-selected"], "true");
    assert.equal(sections[0].hidden, true);
    assert.equal(sections[1].hidden, false);
    assert.equal(elements.get("clouds-3d-panel").hidden, false);
    assert.match(elements.get("clouds-3d-title").textContent, /Nocturnal/);
    assert.equal(elements.get("parcel-temp-val").textContent, "25.0 °C");

    const jar = applyPreset(DEFAULT_STATE, "warm-cool-lid");
    syncControls(jar, doc);
    assert.equal(elements.get("clouds-3d-panel").hidden, true);
  });

  // Wires tab clicks, preset clicks, range inputs, Skew-T pointer dragging, and window listeners cleanly.
  test("bindEvents updates state enforces dew point bounds and handles Skew-T drag", () => {
    const makeEmitter = (extra = {}) => {
      const listeners = {};
      return {
        ...extra,
        listeners,
        addEventListener(type, fn) { (listeners[type] ??= []).push(fn); },
        emit(type, ev = {}) { for (const fn of listeners[type] ?? []) fn(ev); },
      };
    };
    const tempInput = makeEmitter();
    const dewInput = makeEmitter();
    const capInput = makeEmitter();
    const skewCanvas = makeEmitter({
      captured: [],
      setPointerCapture(id) { this.captured.push(id); },
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 520, height: 310 }),
    });
    const panelBtn = makeEmitter({ dataset: { panel: "night" } });
    const presetBtn = makeEmitter({ dataset: { preset: "fair-cumulus" } });
    const win = makeEmitter({ location: { hash: "#panel=jar&preset=warm-cool-lid" } });
    const doc = {
      getElementById: (id) => ({
        "parcel-temp": tempInput,
        "parcel-dew": dewInput,
        "parcel-cap": capInput,
        "parcel-skewt-canvas": skewCanvas,
      }[id] ?? null),
      querySelectorAll: (sel) => {
        if (sel === "[data-panel]") return [panelBtn];
        if (sel === "[data-preset]") return [presetBtn];
        return [];
      },
    };

    let state = { ...DEFAULT_STATE, capAltitudeM: 0 };
    let urlUpdates = 0;
    let renders = 0;
    bindEvents({
      doc,
      win,
      getState: () => state,
      setState: (next) => { state = next; },
      updateUrl: () => { urlUpdates += 1; },
      evaluateAndRender: () => { renders += 1; },
    });

    tempInput.emit("input", { target: { value: "10" } });
    assert.equal(state.surfaceTempC, 10);
    assert.equal(state.surfaceDewPointC, 10);

    dewInput.emit("input", { target: { value: "18" } });
    assert.equal(state.surfaceTempC, 18);
    assert.equal(state.surfaceDewPointC, 18);

    capInput.emit("input", { target: { value: "2.5" } });
    assert.equal(state.capStrengthC, 2.5);
    assert.equal(state.capAltitudeM, 2600);

    const baseY = 310 - 36;
    const pw = 520 - 48 - 50;
    const tempX = 48 + ((state.surfaceTempC - -30) / 72) * pw;
    skewCanvas.emit("pointerdown", { clientX: tempX, clientY: baseY, pointerId: 7 });
    assert.deepEqual(skewCanvas.captured, [7]);
    skewCanvas.emit("pointermove", { clientX: 48 + ((22 - -30) / 72) * pw });
    assert.equal(state.surfaceTempC, 22);
    skewCanvas.emit("pointerup");

    panelBtn.emit("click");
    assert.equal(state.panel, "night");
    presetBtn.emit("click");
    assert.equal(state.preset, "fair-cumulus");

    win.emit("hashchange");
    assert.equal(state.panel, "jar");
    win.emit("resize");
    assert.ok(urlUpdates >= 5 && renders >= 7);
  });

  // Directly exercises bindSkewTDrag for both surface temperature and dew-point handles plus null canvas safety.
  test("bindSkewTDrag updates dew point handle clamps bounds and tolerates null canvas", () => {
    assert.doesNotThrow(() => bindSkewTDrag(null, () => DEFAULT_STATE, () => {}));
    const listeners = {};
    const canvas = {
      addEventListener(type, fn) { (listeners[type] ??= []).push(fn); },
      emit(type, ev = {}) { for (const fn of listeners[type] ?? []) fn(ev); },
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 520, height: 310 }),
    };
    const state = { ...DEFAULT_STATE };
    let changes = 0;
    bindSkewTDrag(canvas, () => state, () => { changes += 1; });

    const baseY = 310 - 36;
    const pw = 520 - 48 - 50;
    const dewX = 48 + ((state.surfaceDewPointC - -30) / 72) * pw;
    canvas.emit("pointerdown", { clientX: dewX, clientY: baseY, pointerId: 3 });
    canvas.emit("pointermove", { clientX: 48 + ((30 - -30) / 72) * pw });
    assert.equal(state.surfaceDewPointC, state.surfaceTempC);
    assert.equal(changes, 1);
    canvas.emit("pointercancel");
    canvas.emit("pointermove", { clientX: 48 + ((5 - -30) / 72) * pw });
    assert.equal(changes, 1);
  });
});
