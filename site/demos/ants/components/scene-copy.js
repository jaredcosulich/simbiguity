// Scene title, explanation, caption, legend swatches, and data-only visibility.

import { copyForScene } from "../copy.js";

export class SceneCopy {
  constructor() {
    this.title = document.getElementById("title");
    this.blurb = document.getElementById("blurb");
    this.caption = document.getElementById("caption");
    this.legend = document.getElementById("legend");
  }

  /** Updates page copy, legend swatches, and scene-scoped `[data-only]` elements. */
  show(scene) {
    const copy = copyForScene(scene);
    if (this.title) this.title.textContent = copy.title;
    if (this.blurb) this.blurb.textContent = copy.blurb;
    if (this.caption) this.caption.textContent = copy.caption;
    if (this.legend) {
      this.legend.innerHTML = copy.legend
        .map(
          (item) =>
            `<span><i class="swatch" style="background:${item.color}"></i>${item.label}</span>`,
        )
        .join("");
    }
    for (const el of document.querySelectorAll("[data-only]")) {
      const raw = el.getAttribute ? el.getAttribute("data-only") : el.dataset?.only;
      const allowed = String(raw || "").split(/\s+/).filter(Boolean);
      el.hidden = !allowed.includes(scene);
    }
  }
}
