// "Input to screen": per-demo key and mouse input-to-estimated-present latency
// table rendered next to the Flagship Room Scorecard on the engine status page.

import { el } from "./dom.js";
import { renderPill } from "./pill.js";
import { fmtMs } from "./scorecard-data.js";
import { renderSectionIntro } from "./section-intro.js";

const DEMO_LABELS = Object.freeze({
  walk: "Walkable world",
  "flagship-room": "Flagship Period Room",
});

/** Resolves `?latency=<path>` (same-site relative path only) or `"input-latency.json"`. */
export function latencyUrl(search) {
  const params = new URLSearchParams(String(search || ""));
  const custom = params.get("latency");
  if (custom && !/^[a-z]+:|^\/\//i.test(custom)) return custom;
  return "input-latency.json";
}

/** Reports whether the URL query/hash explicitly focuses the Input-to-screen section. */
export function shouldFocusLatency(search = "", hash = "") {
  const params = new URLSearchParams(String(search || ""));
  return (
    params.has("latency") ||
    params.get("view") === "latency" ||
    hash === "#input-latency" ||
    hash === "#latency"
  );
}

function isLatencyDemoEntry(entry) {
  return (
    entry !== null &&
    typeof entry === "object" &&
    Number.isFinite(entry.p50Ms) &&
    Number.isFinite(entry.p95Ms) &&
    Number.isFinite(entry.maxMs)
  );
}

/** Validates the top-level shape of an `input-latency.json` payload. */
export function isInputLatencyData(data) {
  if (!data || typeof data !== "object") return false;
  if (!data.demos || typeof data.demos !== "object" || Array.isArray(data.demos)) return false;
  const entries = Object.values(data.demos);
  return entries.length > 0 && entries.some(isLatencyDemoEntry);
}

/** Fetches and validates `input-latency.json`, returning `null` on failure. */
export async function loadInputLatency(url = "input-latency.json", fetchFn = fetch) {
  try {
    const res = await fetchFn(url, { cache: "no-store" });
    if (!res || !res.ok) return null;
    const data = await res.json();
    return isInputLatencyData(data) ? data : null;
  } catch {
    return null;
  }
}

/** Formats a latency in milliseconds as frames at `refreshMs` (e.g. `"1.9 frames"`). */
export function formatLatencyFrames(ms, refreshMs) {
  if (!Number.isFinite(ms) || !Number.isFinite(refreshMs) || refreshMs <= 0) return "—";
  const frames = ms / refreshMs;
  return `${frames.toFixed(1)} frames`;
}

/** Formats a signed screencast truth offset in ms (e.g. `"+4.2 ms"` or `"—"`). */
export function formatTruthOffset(offsetMs) {
  if (!Number.isFinite(offsetMs)) return "—";
  const sign = offsetMs > 0 ? "+" : "";
  return `${sign}${offsetMs.toFixed(1)} ms`;
}

/** Evaluates a demo latency row against its `targetP95Ms` budget. */
export function latencyRowStatus(entry) {
  if (!entry || !Number.isFinite(entry.p95Ms)) {
    return { cls: "untested", label: "Advisory" };
  }
  if (Number.isFinite(entry.targetP95Ms)) {
    return entry.p95Ms <= entry.targetP95Ms
      ? { cls: "passing", label: "Target met" }
      : { cls: "failing", label: "Over target" };
  }
  return { cls: "untested", label: "Advisory" };
}

function buildLatencyMetaParts(data) {
  const parts = [];
  const commitShort = typeof data.commit === "string" && data.commit ? data.commit.slice(0, 7) : "local";
  parts.push(`Build ${commitShort}`);
  const adapterDesc = data.adapter?.description || data.adapter?.renderer || "unknown adapter";
  parts.push(adapterDesc);
  if (Number.isFinite(data.refreshMs) && data.refreshMs > 0) {
    const hz = Math.round(1000 / data.refreshMs);
    parts.push(`${hz} Hz (${data.refreshMs.toFixed(1)} ms refresh)`);
  }
  return parts;
}

function renderLatencyRow(slug, entry, { defaultRefreshMs, hasTruth, demoBase }) {
  const refreshMs =
    Number.isFinite(entry.refreshMs) && entry.refreshMs > 0 ? entry.refreshMs : defaultRefreshMs;
  const status = latencyRowStatus(entry);
  const label = DEMO_LABELS[slug] || slug;
  const cells = [
    el("td", {}, el("a", { href: `${demoBase}${slug}/` }, label)),
    el("td", { class: "num" }, fmtMs(entry.p50Ms)),
    el("td", { class: "num" }, fmtMs(entry.p95Ms)),
    el("td", { class: "num" }, fmtMs(entry.maxMs)),
    el("td", { class: "num" }, formatLatencyFrames(entry.p95Ms, refreshMs)),
    el("td", { class: "num" }, Number.isFinite(entry.targetP95Ms) ? `≤ ${fmtMs(entry.targetP95Ms)}` : "—"),
  ];
  if (hasTruth) {
    cells.push(el("td", { class: "num" }, formatTruthOffset(entry.truthMeanOffsetMs)));
  }
  cells.push(el("td", {}, renderPill(status.cls, status.label)));
  return el("tr", { class: status.cls === "failing" ? "failed" : "", "data-demo": slug }, cells);
}

/** Renders the "Input to screen" latency table section for the engine status page. */
export function renderInputLatency(data, { demoBase = "../demos/" } = {}) {
  if (!isInputLatencyData(data)) return [];
  const rows = Object.entries(data.demos).filter(([, entry]) => isLatencyDemoEntry(entry));
  if (rows.length === 0) return [];

  const hasTruth = rows.some(([, entry]) => Number.isFinite(entry.truthMeanOffsetMs));
  const defaultRefreshMs = Number.isFinite(data.refreshMs) && data.refreshMs > 0 ? data.refreshMs : 1000 / 60;

  const intro = renderSectionIntro(
    "input-latency",
    "Input to screen",
    "Key press and mouse drag latency from browser event timestamp to estimated presentation (GPU completion snapped to next rAF vsync plus one refresh interval) across 40 seeded-phase inputs.",
  );
  const metaBar = el(
    "p",
    { class: "scorecard-meta latency-meta" },
    el("span", {}, buildLatencyMetaParts(data).join(" · ")),
  );

  const headers = [
    el("th", {}, "Demo"),
    el("th", { class: "num" }, "p50"),
    el("th", { class: "num" }, "p95"),
    el("th", { class: "num" }, "Max"),
    el("th", { class: "num" }, "p95 @ refresh"),
    el("th", { class: "num" }, "Target"),
  ];
  if (hasTruth) {
    headers.push(el("th", { class: "num" }, "Truth offset"));
  }
  headers.push(el("th", {}, "Status"));

  const bodyRows = rows.map(([slug, entry]) =>
    renderLatencyRow(slug, entry, { defaultRefreshMs, hasTruth, demoBase }),
  );

  const table = el(
    "table",
    { class: "latency-table" },
    el("thead", {}, el("tr", {}, headers)),
    el("tbody", {}, bodyRows),
  );

  return [intro, metaBar, table];
}
