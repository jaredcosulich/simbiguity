// The waves demo: loads the engine, builds the three panels, and runs the
// animation loop. Each panel lives in ./components/; this file only wires them.

import { loadWaves, play } from "../../js/engines/waves.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { stateFromHash, hashFromState } from "./state.js";
import { StringPanel } from "./components/string-panel.js";
import { PipePanel } from "./components/pipe-panel.js";
import { TankPanel } from "./components/tank-panel.js";
import { Tabs } from "./components/tabs.js";
import { showStartError } from "./components/start-error.js";

async function main() {
  const { waves } = await loadWaves(new URL("../../pkg/simbiguity_waves_wasm.wasm", import.meta.url));
  const state = stateFromHash(location.hash);
  let audio = null;
  const listen = (samples) => {
    audio ??= new AudioContext();
    play(audio, samples, waves.w.waves_sample_rate());
  };
  const saved = () => history.replaceState(null, "", hashFromState(state) || location.pathname);

  const panels = {
    string: new StringPanel(waves, state, { listen, saved }),
    pipe: new PipePanel(waves, state, { listen, saved }),
    tank: new TankPanel(waves, state, { saved }),
  };
  new Tabs(state.view, (view) => {
    state.view = view;
    saved();
  });

  panels.string.pluck(false);
  panels.pipe.blow(false);
  panels.tank.build();

  // Only the visible panel moves; the others wait where they are.
  const frame = () => {
    panels[state.view].tick();
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
  markReadyAfterFirstFrame();
}

main().catch(showStartError);
