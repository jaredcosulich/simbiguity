// A capability's model card: the idealised physics it computes, what that
// model leaves out, where it can be trusted, and where to read more.

import { renderAssumptionList } from "./assumption-list.js";
import { el } from "./dom.js";
import { renderModelLine } from "./model-line.js";
import { renderReferenceList } from "./reference-list.js";
import { modelCardSummary } from "./report-view.js";
import { renderValidRange } from "./valid-range.js";

export function renderModelCard(capability) {
  if (!capability.model) return null;
  const summary = modelCardSummary(capability);
  return el(
    "section",
    { class: "model-card" },
    renderModelLine(capability.model),
    summary &&
      el(
        "details",
        {},
        el("summary", {}, summary),
        renderAssumptionList(capability.assumptions),
        renderValidRange(capability.validRange),
        renderReferenceList(capability.references),
      ),
  );
}
