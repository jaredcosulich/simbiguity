// stage.js — dispatches the active catalog tab to its view component.

import { catalogView } from "./catalog-view.js";
import { compareView } from "./compare-view.js";
import { floorView } from "./floor-view.js";

/** Returns the child element array for `state.scene`. */
export function stageView(data, state) {
  if (state.scene === "compare") return compareView(data, state);
  if (state.scene === "floor") return floorView(data, state);
  return catalogView(data, state);
}
