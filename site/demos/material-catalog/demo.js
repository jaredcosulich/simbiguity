// Shared Material Catalog demo: loads every material and citation live from
// simbiguity-materials-wasm and composes the three views in ./components/:
//   1. catalog — every material as a shaded swatch with properties & sources
//   2. compare — oak, marble and wool carpet side by side across all 4 domains
//   3. floor   — one floor shown dry and wet side by side

import { boot } from "../../js/boot.js";
import { loadMaterials } from "../../js/engines/materials.js";
import { hashFromState, stateFromHash } from "./state.js";
import { bindControls, populateSelects, syncControls } from "./components/controls.js";
import { stageView } from "./components/stage.js";

async function main() {
  const api = await loadMaterials(new URL("../../pkg/simbiguity_materials_wasm.wasm", import.meta.url));
  const list = api.list();
  const sourcesList = api.sources();
  const sourceMap = new Map(sourcesList.map((s) => [s.key, s]));
  const entries = list.map((item) => api.get(item.index));
  const entriesById = new Map(entries.map((e) => [e.id, e]));
  const sourcesById = new Map(list.map((item) => [item.id, api.entrySources(item.index)]));

  const data = { api, entries, entriesById, sourcesById, sourceMap, sourcesList };
  populateSelects(entries);

  const stage = document.getElementById("stage");
  let state = stateFromHash(location.hash);

  const save = () => {
    const h = hashFromState(state);
    history.replaceState(null, "", h || location.pathname + location.search);
  };

  function draw() {
    syncControls(state);
    stage.replaceChildren(...stageView(data, state));
  }

  const update = (patch) => {
    state = { ...state, ...patch };
    save();
    draw();
  };

  bindControls(() => state, update);
  window.addEventListener("hashchange", () => {
    state = stateFromHash(location.hash);
    draw();
  });

  draw();
  document.body.dataset.ready = "true";
}

boot(main);
