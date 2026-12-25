import { loadBioelectric } from "../../js/engines/bioelectric.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import {
  dipoleFromHeadControls,
  parseHash,
  serializeHash,
} from "./state.js";
import { drawTopoplot } from "./head-renderer.js";
import { drawEcgStrip, drawEinthovenTriangle } from "./heart-renderer.js";
import { drawGlassGlobe, drawSensorComparison } from "./silent-renderer.js";
import {
  einthovenBanner,
  formatHeadStats,
  formatHeartStats,
  formatSilentStats,
  headInsightText,
} from "./readouts.js";
import { syncControlsFromState, wireControls } from "./controls.js";

let engine = null;
let state = parseHash(window.location.hash);

function byId(id) {
  return document.getElementById(id);
}

function renderHead() {
  const dipole = dipoleFromHeadControls(state);
  const res = engine.evalHead({
    ...dipole,
    model: state.model,
    reference: state.reference,
    gridRes: 41,
  });

  drawTopoplot(byId("eeg-canvas"), res.eegGrid, res.summary.gridRes, {
    palette: "eeg",
    unit: "µV",
    electrodes: res.electrodes,
    dipole,
  });

  const megZero = res.summary.megMaxAbsFt < 1e-4;
  drawTopoplot(byId("meg-canvas"), res.megGrid, res.summary.gridRes, {
    palette: "meg",
    unit: "fT",
    dipole,
    zeroBanner: megZero ? "MEG BLIND — 0.00 fT" : null,
  });

  const stats = formatHeadStats(res.summary, megZero);
  byId("stat-eeg-range").textContent = stats.eegRange;
  byId("stat-meg-peak").textContent = stats.megPeak;
  byId("stat-radial-pct").textContent = stats.radialPct;
  byId("stat-dipole-depth").textContent = stats.dipoleDepth;
  byId("head-insight").textContent = headInsightText(state, megZero);
}

function renderHeart() {
  const res = engine.evalHeart({
    axisDeg: state.axis,
    swap: state.swap,
    mislabelIiIii: state.mislabel,
    samples: 140,
  });

  drawEinthovenTriangle(byId("einthoven-canvas"), state.axis, state.swap, res.peak);
  drawEcgStrip(byId("ecg-canvas"), res.traces, res.peak);

  const stats = formatHeartStats(res.peak);
  byId("stat-lead-i").textContent = stats.leadI;
  byId("stat-lead-ii").textContent = stats.leadII;
  byId("stat-lead-iii").textContent = stats.leadIII;
  byId("stat-apparent-axis").textContent = stats.apparentAxis;

  const bannerInfo = einthovenBanner(state, res.peak);
  const banner = byId("einthoven-banner");
  banner.className = bannerInfo.className;
  banner.textContent = bannerInfo.text;
}

function renderSilent() {
  const res = engine.evalSilent({
    trueIdx: state.trueIdx,
    silentAmp: state.silentAmp,
    lambdaScale: 1e-6,
  });

  drawGlassGlobe(
    byId("globe-a-canvas"),
    res.sensors,
    res.sources,
    "true",
    "Arrangement A: Single Cortical Dipole",
  );
  drawGlassGlobe(
    byId("globe-b-canvas"),
    res.sensors,
    res.sources,
    "combined",
    `Arrangement B: A + ${state.silentAmp.toFixed(2)}× Silent Source`,
  );
  drawSensorComparison(byId("sensor-compare-canvas"), res.sensors);

  const stats = formatSilentStats(res.summary);
  byId("stat-max-diff").textContent = stats.maxDiff;
  byId("stat-norm-a").textContent = stats.normA;
  byId("stat-norm-b").textContent = stats.normB;
  byId("stat-mne-err").textContent = stats.mneErr;
}

function update() {
  if (!engine) return;
  syncControlsFromState(state);
  const nextHash = serializeHash(state);
  if (window.location.hash !== nextHash) {
    window.history.replaceState(null, "", nextHash);
  }
  try {
    byId("error-banner").hidden = true;
    if (state.view === "head") renderHead();
    else if (state.view === "heart") renderHeart();
    else renderSilent();
  } catch (err) {
    const eb = byId("error-banner");
    eb.hidden = false;
    eb.textContent = `Bioelectric error: ${err.message || err}`;
  }
}

async function main() {
  wireControls(
    () => state,
    (next) => {
      state = next;
    },
    update,
  );
  try {
    engine = await loadBioelectric();
    update();
    markReadyAfterFirstFrame();
  } catch (err) {
    const eb = byId("error-banner");
    eb.hidden = false;
    eb.textContent = `Failed to load bioelectric WebAssembly engine: ${err.message || err}`;
    console.error(err);
  }
}

main();
