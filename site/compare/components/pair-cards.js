// pair-cards.js — Scored comparison card and honest "Photo wanted" card
// components for the Photo-versus-render gallery.

import { el } from "../dom.js";
import { evaluateFloorStatus, formatCameraLine, liveDemoHref } from "../format.js";
import { renderCreditLine } from "./credit-line.js";
import { renderScoreTable } from "./score-table.js";
import { renderWipeViewer } from "./wipe-viewer.js";

/** Renders a scored photograph-vs-render comparison card. */
export function renderScoredCard(
  pair,
  { demoBase = "../demos/", assetBase = "", initialSplit = 50 } = {},
) {
  const evalResult = evaluateFloorStatus(pair.score, pair.floors);
  const badge = evalResult.anyOver
    ? el("span", { class: "pill amber" }, "Over advisory floor")
    : el("span", { class: "pill passing" }, "Within floors");

  return el(
    "article",
    {
      class: `pair-card${evalResult.anyOver ? " over-floor" : ""}`,
      "data-pair": pair.id,
      "data-status": "scored",
    },
    el(
      "header",
      { class: "pair-head" },
      el(
        "div",
        {},
        el("h3", {}, pair.title || pair.id),
        pair.summary ? el("p", { class: "pair-sub" }, pair.summary) : null,
      ),
      badge,
    ),
    renderWipeViewer(pair, { initialSplit, assetBase }),
    el("div", { class: "camera-line" }, formatCameraLine(pair.camera)),
    renderScoreTable(pair.score, evalResult),
    renderCreditLine(pair.photo),
    el(
      "div",
      { class: "pair-actions" },
      el("span", { class: "pair-sub mono" }, `demo: ${pair.demo}`),
      el("a", { class: "live-link", href: liveDemoHref(pair, demoBase) }, "Open this view live →"),
    ),
  );
}

/** Renders an honest "Photo wanted" card when no real photograph exists yet. */
export function renderPhotoWantedCard(pair, { demoBase = "../demos/" } = {}) {
  const checklist =
    Array.isArray(pair.captureChecklist) && pair.captureChecklist.length > 0
      ? pair.captureChecklist
      : [
          "Manual exposure mode (HDR, Night mode, and scene merging off)",
          "Fixed white balance, tripod + measured camera-to-subject distance",
          "Bracket −2 / 0 / +2 EV plus 18 % grey-card calibration frame",
          "Fill in sidecar crop, camera dials, and CC0-1.0 dedication",
        ];
  const sidecarPath = pair.sidecar || `site/compare/pairs/${pair.id}.toml`;
  const sidecarSnippet = [
    `id = "${pair.id}"`,
    `demo = "${pair.demo}"`,
    `source = "self" # or Wikimedia Commons file URL`,
    `license = "CC0-1.0"`,
    `author = "<your name>"`,
    `dedication = "I dedicate this photograph to the public domain under CC0-1.0."`,
    `crop = [0, 0, 640, 400]`,
  ].join("\n");

  return el(
    "article",
    {
      class: "pair-card photo-wanted",
      "data-pair": pair.id,
      "data-status": "photo-wanted",
    },
    el(
      "header",
      { class: "pair-head" },
      el(
        "div",
        {},
        el("h3", {}, pair.title || pair.id),
        pair.summary ? el("p", { class: "pair-sub" }, pair.summary) : null,
      ),
      el("span", { class: "pill wanted" }, "Photo wanted"),
    ),
    el("div", { class: "camera-line" }, `Target dials: ${formatCameraLine(pair.camera)}`),
    el(
      "div",
      { class: "wanted-box" },
      el(
        "p",
        {},
        "No photograph has been taken or licensed for this pair yet. We never show a stand-in image.",
      ),
      el(
        "ul",
        { class: "wanted-list" },
        checklist.map((item) => el("li", {}, item)),
      ),
      el("p", { class: "pair-sub" }, "Sidecar fields in ", el("code", {}, sidecarPath), ":"),
      el("pre", { class: "sidecar-preview" }, el("code", {}, sidecarSnippet)),
    ),
    el(
      "div",
      { class: "pair-actions" },
      el("span", { class: "pair-sub mono" }, `demo: ${pair.demo}`),
      el("a", { class: "live-link", href: liveDemoHref(pair, demoBase) }, "Open this view live →"),
    ),
  );
}
