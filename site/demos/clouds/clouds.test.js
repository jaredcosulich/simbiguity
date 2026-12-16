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
});
