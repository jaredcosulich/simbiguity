import { loadWeather } from "../../js/engines/weather.js";
import { bindOrbitZoom } from "../../js/orbit-input.js";
import { isSoftwareExecutor, pickExecutor } from "../../js/renderer-select.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { parseHash, serializeHash } from "./state.js";
import {
  formatJarReadouts,
  formatNightReadouts,
  formatParcelReadouts,
  renderReadoutsHtml,
  sampleNightAtHour,
} from "./readouts.js";
import { drawCumulusColumn, drawSkewT } from "./render-parcel.js";
import { drawNightChart, drawNightScene } from "./render-night.js";
import { drawJarChart, drawJarVessel } from "./render-jar.js";
import { bindEvents, syncControls } from "./controls.js";
import { createCloudSceneController } from "./scene-3d.js";
import {
  cloudsExecutorOptions,
  createBootTimer,
  isDefaultCloudSceneState,
  scheduleDeferredPrewarm,
} from "./startup.js";

let engine = null;
let scene3d = null;
let scene3dSoftware = false;
let state = parseHash(window.location.hash);
let rafId = 0;

const $ = (id) => document.getElementById(id);

function setStatus(msg, isError = false) {
  const el = $("status-msg");
  if (!el) return;
  if (!msg) {
    el.hidden = true;
    el.textContent = "";
    el.classList.remove("error");
    return;
  }
  el.hidden = false;
  el.textContent = msg;
  el.classList.toggle("error", isError);
}

function renderReadouts(containerId, pairs) {
  const el = $(containerId);
  if (!el) return;
  el.innerHTML = renderReadoutsHtml(pairs);
}

function evaluate2d() {
  if (!engine) return { nightSample: null };
  syncControls(state);
  let nightSample = null;
  if (state.panel === "parcel") {
    const data = engine.evalParcel({
      surfaceTempC: state.surfaceTempC,
      surfaceDewPointC: state.surfaceDewPointC,
      envLapseKPerKm: state.envLapseKPerKm,
      capAltitudeM: state.capStrengthC > 0.05 ? Math.max(1800, state.capAltitudeM || 2600) : 0,
      capStrengthC: state.capStrengthC,
      tropopauseM: state.tropopauseM,
    });
    drawSkewT($("parcel-skewt-canvas"), data, state);
    drawCumulusColumn($("parcel-cloud-canvas"), data);
    renderReadouts("parcel-readouts", formatParcelReadouts(data.summary));
  } else if (state.panel === "night") {
    const data = engine.evalNight({
      initialSurfaceC: state.initialSurfaceC,
      initialAirC: state.initialAirC,
      dewPointC: Math.min(state.nightDewPointC, state.initialAirC),
      netLongwave: state.netLongwave,
      cloudCover: state.cloudCover,
      windSpeed: state.windSpeed,
      hours: state.nightHours,
      seed: 42,
    });
    drawNightScene($("night-scene-canvas"), data, state);
    drawNightChart($("night-chart-canvas"), data, state);
    nightSample = sampleNightAtHour(data.series, state.inspectHour);
    renderReadouts("night-readouts", formatNightReadouts(data.summary, nightSample));
  } else {
    const data = engine.evalJar({
      waterTempC: state.jarWaterTempC,
      airTempC: state.jarAirTempC,
      lidTempC: state.jarLidTempC,
      initialRh: state.jarInitialRh,
      minutes: state.jarMinutes,
      seed: 42,
    });
    drawJarVessel($("jar-vessel-canvas"), data, state);
    drawJarChart($("jar-chart-canvas"), data);
    renderReadouts("jar-readouts", formatJarReadouts(data.summary));
  }
  return { nightSample };
}

function evaluateAndRender() {
  if (!engine) return;
  try {
    const { nightSample } = evaluate2d();
    if (scene3d && state.panel !== "jar") {
      scene3d.sync(state, nightSample);
    }
    setStatus("");
  } catch (err) {
    setStatus(`Simulation error: ${err.message}`, true);
  }
}

function updateUrl() {
  const next = serializeHash(state);
  if (window.location.hash !== next) {
    history.replaceState(null, "", next);
  }
}

function attach3dListeners(canvas) {
  bindOrbitZoom(
    canvas,
    () => ({
      orbit: (dYawDeg, dPitchDeg) => scene3d?.orbit(dYawDeg, dPitchDeg),
      zoom: (factor) => scene3d?.zoom(factor),
    }),
    () => scene3d?.draw(),
  );

  if (typeof ResizeObserver !== "undefined") {
    new ResizeObserver(() => {
      if (!scene3d || state.panel === "jar") return;
      const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
      if (canvas.width !== w || canvas.height !== h) scene3d.draw();
    }).observe(canvas);
  }
}

async function init3dViewport(execPromise, cloudScene, timer) {
  const canvas = $("clouds-3d-canvas");
  if (!canvas || !cloudScene) return null;
  try {
    const exec = await execPromise;
    if (!exec) return null;
    scene3dSoftware = isSoftwareExecutor(exec);
    scene3d = createCloudSceneController({ canvas, cloudScene, exec, timer });
    attach3dListeners(canvas);
    return exec;
  } catch (err) {
    setStatus(`3D sky viewport unavailable (${err.message}); showing 2D charts.`, false);
    return null;
  }
}

function startCloudDriftLoop() {
  if (!scene3d || rafId || scene3dSoftware) return;
  let last = performance.now();
  const schedule = (delayMs) => {
    rafId = window.setTimeout(() => {
      rafId = 0;
      const now = performance.now();
      const dt = Math.min(0.25, Math.max(0.016, (now - last) / 1000));
      last = now;
      if (scene3d && state.panel !== "jar" && !document.hidden) {
        scene3d.tick(dt);
      }
      schedule(350);
    }, delayMs);
  };
  schedule(1200);
}

function startParallelBoot(canvas, currentState, timer) {
  timer.mark("clouds:loadWeather-start");
  const weatherPromise = loadWeather().then((api) => {
    timer.mark("clouds:loadWeather-end");
    timer.measure("clouds:loadWeather", "clouds:loadWeather-start", "clouds:loadWeather-end");
    return api;
  });

  const execPromise = canvas
    ? (() => {
        timer.mark("clouds:pickExecutor-start");
        return pickExecutor(canvas, cloudsExecutorOptions(currentState)).then((ex) => {
          timer.mark("clouds:pickExecutor-end");
          timer.measure("clouds:pickExecutor", "clouds:pickExecutor-start", "clouds:pickExecutor-end");
          return ex;
        });
      })()
    : Promise.resolve(null);

  return { weatherPromise, execPromise };
}

async function finishInitial3dFrame(exec, currentState, nightSample, timer) {
  if (exec && typeof exec.waitForPrewarm === "function") {
    timer.mark("clouds:prewarm-wait-start");
    await exec.waitForPrewarm();
    timer.mark("clouds:prewarm-wait-end");
    timer.measure("clouds:prewarmWait", "clouds:prewarm-wait-start", "clouds:prewarm-wait-end");
  }

  if (scene3d && currentState.panel !== "jar") {
    timer.mark("clouds:firstDraw-start");
    if (isDefaultCloudSceneState(currentState)) {
      scene3d.draw();
    } else {
      scene3d.sync(currentState, nightSample);
    }
    timer.mark("clouds:firstDraw-end");
    timer.measure("clouds:firstDraw", "clouds:firstDraw-start", "clouds:firstDraw-end");
  }
  setStatus("");

  timer.mark("clouds:ready");
  timer.measure("clouds:boot-total", "clouds:boot-start", "clouds:ready");
  if (typeof globalThis.window === "object" && globalThis.window) {
    globalThis.window.__cloudsBootTimings = timer.timings;
  }
  document.body.dataset.ready = "true";

  // Quietly warm night-fog and clear-sky pipelines after the first frame lands
  // so switching panels never stalls on shader compilation.
  if (exec) void scheduleDeferredPrewarm(exec, currentState);
  startCloudDriftLoop();
}

async function init() {
  const timer = createBootTimer();
  timer.mark("clouds:boot-start");
  setStatus("Loading simbiguity-weather WebAssembly engine…");
  try {
    const canvas = $("clouds-3d-canvas");
    const { weatherPromise, execPromise } = startParallelBoot(canvas, state, timer);

    engine = await weatherPromise;
    bindEvents({
      getState: () => state,
      setState: (next) => {
        state = next;
      },
      updateUrl,
      evaluateAndRender,
    });

    let nightSample = null;
    try {
      ({ nightSample } = evaluate2d());
    } catch (err) {
      setStatus(`Simulation error: ${err.message}`, true);
    }

    let cloudScene = null;
    if (canvas && typeof engine.createCloudScene === "function") {
      timer.mark("clouds:createCloudScene-start");
      cloudScene = engine.createCloudScene();
      timer.mark("clouds:createCloudScene-end");
      timer.measure(
        "clouds:createCloudScene",
        "clouds:createCloudScene-start",
        "clouds:createCloudScene-end",
      );
    }

    const exec = await init3dViewport(execPromise, cloudScene, timer);
    await finishInitial3dFrame(exec, state, nightSample, timer);
  } catch (err) {
    setStatus(`Failed to load simbiguity-weather WASM: ${err.message}`, true);
  }
}

init();
