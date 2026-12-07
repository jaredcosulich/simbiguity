// The colour demo: asks the colour bridge for the chosen scene under the
// chosen light and paints the swatches, strips and curves it returns.
// Every colour is a "#rrggbb" string worked out in Rust; the pieces of the
// page are in ./components/.

import { boot } from "../../js/boot.js";
import { Colour, loadColour } from "../../js/colour-bridge.js";
import { hashFromState, kelvinOf, stateFromHash } from "./state.js";
import { onSceneTab, showScene } from "./components/scene-tabs.js";
import { onSliders, showControls, showLight } from "./components/light-controls.js";
import { sceneView } from "./components/stage.js";

async function main() {
  const c = new Colour(await loadColour(new URL("../../pkg/simbiguity_colour_wasm.wasm", import.meta.url)));
  const stage = document.getElementById("stage");
  let state = stateFromHash(location.hash);
  const save = () => history.replaceState(null, "", hashFromState(state) || location.pathname + location.search);

  function draw() {
    showScene(state.scene);
    showControls(state);
    const { light, children } = sceneView(c, state.scene, kelvinOf(state.light), state.fade);
    showLight(light);
    stage.replaceChildren(...children);
  }

  const update = (change) => { state = { ...state, ...change }; save(); draw(); };
  onSceneTab((scene) => update({ scene }));
  onSliders(update);
  window.addEventListener("hashchange", () => { state = stateFromHash(location.hash); draw(); });
  draw();
  document.body.dataset.ready = "true";
}

boot(main);
