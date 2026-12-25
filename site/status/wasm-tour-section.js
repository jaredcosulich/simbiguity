// "WASM tour": per-demo cold WASM download sizes, cumulative ten-demo 3D tour
// total (counting cached shared modules once), and per-bridge renderer bytes
// that can move into the shared frame module.

import { el } from "./dom.js";
import { renderSectionIntro } from "./section-intro.js";

/** Resolves the wasm-tour JSON URL from `location.search` (default `wasm-tour.json`). */
export function wasmTourUrl(search = "") {
  const params = new URLSearchParams(typeof search === "string" ? search : "");
  const override = params.get("wasmTour");
  return override && /^[\w./-]+$/.test(override) ? override : "wasm-tour.json";
}

/** Returns `true` when the URL explicitly focuses the WASM tour section. */
export function shouldFocusWasmTour(search = "", hash = "") {
  const params = new URLSearchParams(typeof search === "string" ? search : "");
  const view = (params.get("view") ?? "").trim().toLowerCase();
  if (view === "wasm-tour") return true;
  return String(hash ?? "").trim().toLowerCase() === "#wasm-tour";
}

/** Validates the top-level shape of `wasm-tour.json`. */
export function isWasmTourData(data) {
  return (
    data !== null &&
    typeof data === "object" &&
    Array.isArray(data.demos) &&
    data.tour !== null &&
    typeof data.tour === "object" &&
    Array.isArray(data.tour.steps) &&
    Number.isFinite(data.tour.totalGzipBytes)
  );
}

/** Fetches and validates `wasm-tour.json`, returning `null` if unavailable. */
export async function loadWasmTour(url = "wasm-tour.json", fetchFn = fetch) {
  try {
    const res = await fetchFn(url, { cache: "no-store" });
    if (!res || !res.ok) return null;
    const data = await res.json();
    return isWasmTourData(data) ? data : null;
  } catch {
    return null;
  }
}

/** Formats a byte count as KiB (`42.3 KB`) or `—` when null/absent. */
export function formatKb(bytes) {
  if (typeof bytes !== "number" || !Number.isFinite(bytes)) return "—";
  return `${(bytes / 1000).toFixed(1)} KB`;
}

function renderSummaryStrip(data) {
  const { tour, demos } = data;
  const withWasm = demos.filter((d) => d.coldGzipBytes > 0).length;
  const items = [
    [formatKb(tour.totalGzipBytes), `10-demo 3D tour (${tour.uniqueFileCount} unique files)`],
    [formatKb(tour.savedBySharingGzipBytes), "Saved by URL cache sharing"],
    [String(withWasm), "Demos measured (SIMD gzip-9)"],
  ];
  return el(
    "div",
    { class: "stats", style: "margin: 0.75rem 0 1.25rem" },
    items.map(([value, label]) => el("div", { class: "stat" }, el("b", {}, value), el("span", {}, label))),
  );
}

function renderTourStepsTable(steps) {
  return el(
    "table",
    { class: "wasm-tour-steps" },
    el(
      "thead",
      {},
      el(
        "tr",
        {},
        el("th", {}, "#"),
        el("th", {}, "Demo"),
        el("th", { class: "num" }, "Cold visit (gz)"),
        el("th", { class: "num" }, "New bytes (gz)"),
        el("th", { class: "num" }, "Tour cumulative (gz)"),
        el("th", {}, "Cached modules"),
      ),
    ),
    el(
      "tbody",
      {},
      steps.map((step, idx) =>
        el(
          "tr",
          { "data-tour-demo": step.slug },
          el("td", { class: "num" }, String(idx + 1)),
          el("td", {}, el("a", { href: `../demos/${step.slug}/` }, step.title || step.slug)),
          el("td", { class: "num" }, formatKb(step.coldGzipBytes)),
          el("td", { class: "num" }, formatKb(step.incrementalGzipBytes)),
          el("td", { class: "num" }, formatKb(step.cumulativeGzipBytes)),
          el(
            "td",
            { class: "mono" },
            step.cachedFiles.length ? step.cachedFiles.join(", ") : "—",
          ),
        ),
      ),
    ),
  );
}

function renderPerDemoTable(demos) {
  const rows = [...demos]
    .filter((d) => Array.isArray(d.files) && d.files.length > 0)
    .sort((a, b) => b.coldGzipBytes - a.coldGzipBytes || a.slug.localeCompare(b.slug));
  return el(
    "table",
    { class: "wasm-tour-demos", style: "margin-top: 1rem" },
    el(
      "thead",
      {},
      el(
        "tr",
        {},
        el("th", {}, "Demo"),
        el("th", {}, "WASM files"),
        el("th", { class: "num" }, "Cold download (gz)"),
        el("th", { class: "num" }, "Cold raw"),
        el("th", { class: "num" }, "Renderer code (raw)"),
      ),
    ),
    el(
      "tbody",
      {},
      rows.map((d) =>
        el(
          "tr",
          { "data-wasm-demo": d.slug },
          el("td", {}, el("a", { href: `../demos/${d.slug}/` }, d.title || d.slug)),
          el(
            "td",
            { class: "mono" },
            d.files.map((f) => f.simdFile || f.file).join(", "),
          ),
          el("td", { class: "num" }, formatKb(d.coldGzipBytes)),
          el("td", { class: "num" }, formatKb(d.coldRawBytes)),
          el("td", { class: "num" }, formatKb(d.renderCodeBytes)),
        ),
      ),
    ),
  );
}

/** Renders the "WASM tour" section for the engine status page. */
export function renderWasmTour(data) {
  if (!isWasmTourData(data)) return [];

  const intro = renderSectionIntro(
    "wasm-tour",
    "WASM tour",
    "Measured SIMD gzip-9 WebAssembly bytes downloaded on a cold first visit to each demo and cumulatively across a ten-demo 3D tour, counting shared modules once by URL.",
  );

  return [
    intro,
    renderSummaryStrip(data),
    el("h3", {}, "Ten-demo 3D tour (cached by URL)"),
    renderTourStepsTable(data.tour.steps),
    el("h3", {}, "Per-demo cold WASM download & movable renderer bytes"),
    renderPerDemoTable(data.demos),
  ];
}
