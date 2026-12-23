// gallery.js — Top-level composition for the "Photo versus render" public
// gallery. Delegates formatting, floor checks, wipe viewer, score table,
// credit line, and pair cards to focused modules with zero client-side scoring.

import { el } from "./dom.js";
import {
  evaluateFloorStatus,
  formatCameraLine,
  formatShutter,
  formatStops,
  liveDemoHref,
  loadManifest,
  manifestUrlFromSearch,
} from "./format.js";
import { renderCreditLine } from "./components/credit-line.js";
import { renderPhotoWantedCard, renderScoredCard } from "./components/pair-cards.js";
import { renderScoreTable } from "./components/score-table.js";
import { renderWipeViewer } from "./components/wipe-viewer.js";

export {
  evaluateFloorStatus,
  formatCameraLine,
  formatShutter,
  formatStops,
  liveDemoHref,
  loadManifest,
  manifestUrlFromSearch,
  renderCreditLine,
  renderPhotoWantedCard,
  renderScoreTable,
  renderScoredCard,
  renderWipeViewer,
};

/** Renders the summary bar and all pair cards for a manifest. */
export function renderGallery(manifest, options = {}) {
  const pairs = Array.isArray(manifest?.pairs) ? manifest.pairs : [];
  const scored = pairs.filter((p) => p.status !== "photo-wanted" && p.photo && p.render);
  const wanted = pairs.length - scored.length;
  const overCount = scored.filter((p) => evaluateFloorStatus(p.score, p.floors).anyOver).length;

  const summaryPill =
    scored.length === 0
      ? el("span", { class: "pill wanted" }, `${wanted} photo${wanted === 1 ? "" : "s"} wanted`)
      : overCount > 0
        ? el("span", { class: "pill amber" }, `${overCount} of ${scored.length} over advisory floor`)
        : el("span", { class: "pill passing" }, `${scored.length} / ${scored.length} within advisory floors`);

  const summary = el(
    "p",
    { class: "summary-bar" },
    summaryPill,
    ` · ${pairs.length} milestone pairs (${scored.length} scored, ${wanted} photo wanted)`,
    manifest?.generatedAt ? ` · updated ${manifest.generatedAt}` : null,
  );

  const grid = el(
    "div",
    { class: "pairs" },
    pairs.map((pair) =>
      pair.status === "photo-wanted" || !pair.photo || !pair.render
        ? renderPhotoWantedCard(pair, options)
        : renderScoredCard(pair, options),
    ),
  );

  return [summary, grid];
}

/** Fetches the manifest selected by `search` and mounts the gallery into `root`. */
export async function mountGallery({ root, search = "", fetchFn = fetch } = {}) {
  if (!root) return;
  const url = manifestUrlFromSearch(search);
  try {
    const manifest = await loadManifest(url, fetchFn);
    const nodes = renderGallery(manifest);
    root.textContent = "";
    for (const node of nodes) root.append(node);
  } catch (err) {
    root.textContent = "";
    root.append(
      el(
        "div",
        { class: "error-box" },
        el("strong", {}, "Could not load comparison manifest: "),
        String(err?.message || err),
      ),
    );
  }
}
