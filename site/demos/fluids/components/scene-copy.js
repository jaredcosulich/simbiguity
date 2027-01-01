// The words above and below the picture (title, explanation, caption), and
// the parts of the page that belong to one view only (`data-only="tank"`).

import { COPY } from "../copy.js";
import { isShownFor } from "../state.js";

export class SceneCopy {
  constructor() {
    this.title = document.getElementById("title");
    this.blurb = document.getElementById("blurb");
    this.caption = document.getElementById("caption");
  }

  /** Shows `view`'s words and only the extras that belong to it. */
  show(view, { slice2d = false, tankPreset = "stir" } = {}) {
    const copy = COPY[view];
    const isCylinder = view === "tank" && tankPreset === "cylinder";
    this.title.textContent = isCylinder && copy.cylinderTitle ? copy.cylinderTitle : copy.title;
    this.blurb.textContent = isCylinder && copy.cylinderBlurb ? copy.cylinderBlurb : copy.blurb;
    this.caption.textContent = isCylinder && copy.cylinderCaption
      ? copy.cylinderCaption
      : slice2d && copy.caption2d ? copy.caption2d : copy.caption;
    const level = document.getElementById("level-label");
    if (level && copy.level) level.textContent = copy.level;
    const litresWhy = document.getElementById("litres-why");
    if (litresWhy) {
      litresWhy.textContent = slice2d ? "In a slice of tank 1 cm deep." : "Total water in the 3D tank.";
    }
    for (const el of document.querySelectorAll("[data-only]")) el.hidden = !isShownFor(el.dataset.only, view);
    if (view === "tank") {
      for (const el of document.querySelectorAll("[data-tank-preset]")) {
        el.hidden = el.dataset.tankPreset !== tankPreset;
      }
    }
  }
}
