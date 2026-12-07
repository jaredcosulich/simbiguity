// The words above and below the picture (title, explanation, caption), and
// the parts of the page that belong to one view only (`data-only="tank"`).

import { COPY } from "../copy.js";

export class SceneCopy {
  constructor() {
    this.title = document.getElementById("title");
    this.blurb = document.getElementById("blurb");
    this.caption = document.getElementById("caption");
  }

  /** Shows `view`'s words and only the extras that belong to it. */
  show(view) {
    const copy = COPY[view];
    this.title.textContent = copy.title;
    this.blurb.textContent = copy.blurb;
    this.caption.textContent = copy.caption;
    for (const el of document.querySelectorAll("[data-only]")) el.hidden = el.dataset.only !== view;
  }
}
