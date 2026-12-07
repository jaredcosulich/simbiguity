// Where a learner can read more: numbered citations that open in a new tab.

import { renderCardSection } from "./card-section.js";
import { el } from "./dom.js";

export function renderReferenceList(references) {
  if (!references?.length) return null;
  return renderCardSection(
    "References",
    el(
      "ol",
      { class: "references" },
      references.map((r) =>
        el("li", {}, el("a", { href: r.url, target: "_blank", rel: "noopener" }, r.title)),
      ),
    ),
  );
}
