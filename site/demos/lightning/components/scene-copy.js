// Scene title, explanation, caption, and scene-scoped control visibility for Lightning.

import { copyForScene } from "../copy.js";

export class SceneCopy {
  constructor() {
    this.title = document.getElementById("title");
    this.blurb = document.getElementById("blurb");
    this.caption = document.getElementById("caption");
  }

  /** Updates page copy and shows only controls/readouts scoped to `scene`. */
  show(scene) {
    const copy = copyForScene(scene);
    if (this.title) this.title.textContent = copy.title;
    if (this.blurb) this.blurb.textContent = copy.blurb;
    if (this.caption) this.caption.textContent = copy.caption;
    for (const el of document.querySelectorAll("[data-only]")) {
      const raw = el.getAttribute ? el.getAttribute("data-only") : el.dataset?.only;
      const allowed = String(raw || "").split(/\s+/).filter(Boolean);
      el.hidden = !allowed.includes(scene);
    }
  }
}
