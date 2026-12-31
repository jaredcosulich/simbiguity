// floor-view.js — dry vs. wet floor tab composing two floor panels and delta cards.

import { el } from "./dom.js";
import { floorPanel } from "./floor-canvas.js";
import { floorDeltas } from "./floor-deltas.js";

/** Renders the dry-vs-wet floor comparison view for `state.floor`, `state.finish`, and `state.wetness`. */
export function floorView(data, state) {
  const { api, entriesById } = data;
  const entry = entriesById.get(state.floor) || entriesById.get("oak");
  const wFrac = state.wetness / 100;
  const dry = api.surface(entry.id, { finish: state.finish, wetness: 0 });
  const wet = api.surface(entry.id, { finish: state.finish, wetness: wFrac });

  const pair = el("div", { class: "floor-pair" },
    floorPanel(dry, entry, `Dry ${entry.name.toLowerCase()} (${state.finish})`, `${entry.name} floor, dry (${state.finish})`, false),
    floorPanel(wet, entry, `Wet ${entry.name.toLowerCase()} (${state.wetness}% wet)`, `${entry.name} floor, ${state.wetness}% wet (${state.finish})`, wFrac > 0),
  );

  const note = el("p", { class: "floor-note" },
    `Same catalog entry (${entry.id}): wetness w = ${wFrac.toFixed(2)} multiplies non-metal albedo by (1 − 0.4w), roughness by (1 − 0.6w), and friction by (1 − 0.4w).`,
  );

  return [pair, floorDeltas(dry, wet, state.finish), note];
}
