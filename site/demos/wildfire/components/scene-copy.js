// Preset heading, explanation, caption, and fuel-override visibility for Wildfire.

import { copyForPreset } from "../copy.js";

export class SceneCopy {
  constructor() {
    this.title = document.getElementById("title");
    this.blurb = document.getElementById("blurb");
    this.caption = document.getElementById("caption");
    this.fuelWrap = document.getElementById("fuel-wrap");
  }

  /** Syncs page copy and toggles the fuel selector for the active preset. */
  show(preset) {
    const copy = copyForPreset(preset);
    if (this.title) this.title.textContent = copy.title;
    if (this.blurb) this.blurb.textContent = copy.blurb;
    if (this.caption) this.caption.textContent = copy.caption;
    if (this.fuelWrap) this.fuelWrap.hidden = !copy.allowFuelOverride;
  }
}
