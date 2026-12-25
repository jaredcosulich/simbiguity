import { loadSignals } from "../../js/engines/signals.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { parseHash, serializeHash } from "./state.js";
import { syncControlsFromState, wireControls } from "./controls.js";
import { renderFilterView } from "./filter-view.js";
import { renderAliasView } from "./alias-view.js";
import { renderEpochsView } from "./epochs-view.js";
import { renderSyncView } from "./sync-view.js";

const byId = (id) => document.getElementById(id);

function showError(message) {
  const banner = byId("error-banner");
  if (!banner) return;
  if (!message) {
    banner.hidden = true;
    banner.textContent = "";
  } else {
    banner.hidden = false;
    banner.textContent = message;
  }
}

function renderActiveView(engine, state) {
  if (state.view === "filter") {
    const res = engine.evalFilter({
      rateHz: state.rateHz,
      humAmp: state.humAmp,
      noiseAmp: state.noiseAmp,
      notchOn: state.notchOn,
      notchQ: state.notchQ,
      bandpassOn: state.bandpassOn,
      bpLowHz: state.bpLowHz,
      bpHighHz: state.bpHighHz,
      zeroPhase: state.zeroPhase,
      robustScaleOn: state.robustScaleOn,
    });
    renderFilterView(res, state);
  } else if (state.view === "aliasing") {
    const res = engine.evalAlias({
      toneHz: state.toneHz,
      rateHz: state.aliasRateHz,
    });
    renderAliasView(res);
  } else if (state.view === "epochs") {
    const res = engine.evalEpochs({
      numTrials: state.numTrials,
      noiseAmp: state.epochNoise,
      seed: state.seed,
    });
    renderEpochsView(res);
  } else if (state.view === "sync") {
    const res = engine.evalSync({
      detuneHz: state.detuneHz,
      phaseOffsetDeg: state.phaseOffsetDeg,
      noiseAmp: state.syncNoise,
      driftStrength: state.driftStrength,
    });
    renderSyncView(res);
  }
}

async function main() {
  let engine;
  try {
    engine = await loadSignals();
  } catch (err) {
    showError(`Could not load simbiguity_signals_wasm.wasm: ${err.message}`);
    return;
  }

  let state = parseHash(window.location.hash);

  function render(pushHash = false) {
    syncControlsFromState(state);
    if (pushHash) {
      const next = serializeHash(state);
      if (window.location.hash !== next) {
        window.history.replaceState(null, "", next);
      }
    }
    showError("");
    try {
      renderActiveView(engine, state);
    } catch (err) {
      showError(`Signals evaluation failed: ${err.message}`);
    }
  }

  wireControls(
    () => state,
    (next) => {
      state = next;
    },
    render,
  );

  render(false);
  markReadyAfterFirstFrame();
}

main();
