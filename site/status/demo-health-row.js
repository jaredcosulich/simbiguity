// One row of the Real-GPU Demo Health table on the engine status page.

import { el } from "./dom.js";
import { renderPill } from "./pill.js";
import { fmtFps, fmtMs, fmtSeconds } from "./scorecard-data.js";
import { formatPictureHealth, formatReadoutHealth } from "./demo-health-data.js";

/** Renders a single demo's health row (`<tr>`) for the Demo Health table. */
export function renderDemoHealthRow(demo) {
  const isFailed = demo.status === "fail";
  const readyPill = demo.ready
    ? renderPill("passing", "Ready")
    : renderPill("failing", "Missing");
  const pic = formatPictureHealth(demo.picture);
  const ro = formatReadoutHealth(demo.brokenReadouts);
  const p95Over =
    typeof demo.interactionP95Ms === "number" &&
    Number.isFinite(demo.interactionP95Ms) &&
    demo.interactionP95Ms > 33;

  const readoutChildren = [renderPill(ro.cls, ro.label)];
  if (ro.detail) {
    readoutChildren.push(el("div", { class: "health-detail" }, ro.detail));
  }

  const picChildren = [renderPill(pic.cls, pic.label)];
  if (pic.detail) {
    picChildren.push(el("div", { class: "health-detail" }, pic.detail));
  }

  const costParts = [fmtMs(demo.interactionP95Ms)];
  if (typeof demo.interactionFps === "number" && Number.isFinite(demo.interactionFps)) {
    costParts.push(`(${fmtFps(demo.interactionFps)})`);
  }
  const extraReadout = [];
  if (typeof demo.pageStepMs === "number" && Number.isFinite(demo.pageStepMs)) {
    extraReadout.push(`step ${fmtMs(demo.pageStepMs)}`);
  } else if (typeof demo.pageFrameMs === "number" && Number.isFinite(demo.pageFrameMs)) {
    extraReadout.push(`frame ${fmtMs(demo.pageFrameMs)}`);
  }

  return el(
    "tr",
    {
      class: isFailed ? "failed" : demo.status === "advisory" ? "advisory-row" : "",
      "data-demo": demo.slug,
      "data-health-status": demo.status,
    },
    el(
      "td",
      {},
      el("a", { href: `../demos/${demo.slug}/` }, demo.title || demo.slug),
      " ",
      el("span", { class: "tag" }, demo.interaction || "orbit"),
    ),
    el("td", {}, readyPill),
    el("td", { class: "num" }, fmtSeconds(demo.loadS)),
    el(
      "td",
      { class: p95Over ? "num health-advisory" : "num" },
      costParts.join(" "),
      extraReadout.length > 0 ? el("div", { class: "health-detail" }, extraReadout.join(" · ")) : "",
    ),
    el("td", {}, picChildren),
    el("td", {}, readoutChildren),
  );
}
