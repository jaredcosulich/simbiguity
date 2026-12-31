// bibliography.js — handbook citation list filtered to the visible catalog entries.

import { el } from "./dom.js";

/** Renders the cited sources bibliography section for `usedSources`. */
export function bibliography(sourcesList, usedSources) {
  const bibGrid = el("div", { class: "bib-grid" });
  const orderedSources = sourcesList.filter((s) => usedSources.has(s.key));
  for (const s of orderedSources) {
    const isLink = s.locator.startsWith("http://") || s.locator.startsWith("https://");
    const locNode = isLink
      ? el("a", { class: "bib-loc", href: s.locator, target: "_blank", rel: "noopener noreferrer" }, s.locator)
      : el("span", { class: "bib-loc" }, s.locator);
    bibGrid.append(
      el("div", { class: "bib-item", id: `src-${s.key}` },
        el("span", { class: s.key === "estimate" ? "src-chip estimate bib-key" : "src-chip bib-key" }, s.key),
        el("span", {}, s.title),
        locNode,
      ),
    );
  }

  return el("section", { class: "bibliography", "aria-label": "Cited handbook sources" },
    el("h2", {}, `Cited sources (${orderedSources.length})`),
    el("p", { class: "sub" }, "Every property in the catalog cites one of these entries from simbiguity-materials::SOURCES; numbers judged rather than measured cite estimate."),
    bibGrid,
  );
}
