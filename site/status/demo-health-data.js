// Pure data loading, validation, and view-model helpers for the Real-GPU
// Demo Health section on the engine status page.

import { fmtMs, fmtSeconds } from "./scorecard-data.js";

/** Resolves `?demoHealth=<path>` (same-site relative path only) or `"demo-health.json"`. */
export function demoHealthUrl(search) {
  const params = new URLSearchParams(String(search || ""));
  const custom = params.get("demoHealth");
  if (custom && !/^[a-z]+:|^\/\//i.test(custom)) return custom;
  return "demo-health.json";
}

/** Reports whether the URL query/hash explicitly focuses the Demo Health section. */
export function shouldFocusDemoHealth(search = "", hash = "") {
  const params = new URLSearchParams(String(search || ""));
  return (
    params.has("demoHealth") ||
    params.get("view") === "demo-health" ||
    hash === "#demo-health"
  );
}

/** Validates the top-level shape of a `demo-health.json` payload. */
export function isDemoHealthData(data) {
  return (
    data !== null &&
    typeof data === "object" &&
    Array.isArray(data.demos) &&
    data.summary !== null &&
    typeof data.summary === "object"
  );
}

/** Fetches and validates `demo-health.json`, returning `null` on failure. */
export async function loadDemoHealth(url = "demo-health.json", fetchFn = fetch) {
  try {
    const res = await fetchFn(url, { cache: "no-store" });
    if (!res || !res.ok) return null;
    const data = await res.json();
    return isDemoHealthData(data) ? data : null;
  } catch {
    return null;
  }
}

/** Maps a demo-health verdict or row status to pill CSS class and human label. */
export function demoHealthStatusMeta(status) {
  if (status === "pass") return { cls: "passing", label: "Healthy" };
  if (status === "fail" || status === "regression") return { cls: "failing", label: "Failing" };
  return { cls: "untested", label: "Advisory" };
}

/** Summarizes a demo's picture health into `{ cls, label, detail }`. */
export function formatPictureHealth(picture) {
  if (!picture || typeof picture !== "object") {
    return { cls: "untested", label: "Pending", detail: "" };
  }
  const issues = [];
  if ((picture.blankFrameCount ?? 0) > 0) issues.push(`${picture.blankFrameCount} blank`);
  if ((picture.blackFrameCount ?? 0) > 0) issues.push(`${picture.blackFrameCount} black`);
  if ((picture.frozenFrameCount ?? 0) > 0) issues.push(`${picture.frozenFrameCount} frozen`);
  if ((picture.uncapturedErrorCount ?? 0) > 0) {
    issues.push(`${picture.uncapturedErrorCount} GPU err`);
  }
  if (issues.length > 0) {
    return { cls: "failing", label: issues.join(" · "), detail: "" };
  }
  const lum =
    typeof picture.minMeanLuminance === "number" && Number.isFinite(picture.minMeanLuminance)
      ? `lum ${(picture.minMeanLuminance * 100).toFixed(0)}%`
      : "";
  return { cls: "passing", label: "OK", detail: lum };
}

/** Summarizes a demo's readout check into `{ cls, label, detail }`. */
export function formatReadoutHealth(brokenReadouts) {
  if (!Array.isArray(brokenReadouts) || brokenReadouts.length === 0) {
    return { cls: "passing", label: "Clean", detail: "" };
  }
  const tokens = [...new Set(brokenReadouts.map((b) => b.token || "broken"))];
  const first = brokenReadouts[0];
  const detail = first?.selector
    ? `${first.selector}: ${first.snippet || first.token}`
    : first?.snippet || "";
  return { cls: "failing", label: tokens.join(", "), detail };
}

/** Builds metadata tokens for the Demo Health header bar. */
export function buildDemoHealthMetaParts(data) {
  const vp = data.config?.viewport;
  const vpText = vp ? `${vp.width}×${vp.height} @ ${vp.dpr ?? 1}× DPR` : "1440×900";
  const adapterDesc = data.adapter?.description || data.adapter?.renderer || "unknown adapter";
  const commitShort = data.commit ? data.commit.slice(0, 7) : "local";
  return [
    `Build ${commitShort}`,
    adapterDesc,
    vpText,
    `${data.summary?.totalDemos ?? data.demos.length} demos`,
    `${data.config?.interactionSeconds ?? 3} s interaction`,
  ];
}

/** Builds the four summary cards displayed above the per-demo health table. */
export function buildDemoHealthCards(data) {
  const s = data.summary || {};
  const total = s.totalDemos ?? data.demos.length;
  const missingReady = s.demosWithoutReadySignal ?? 0;
  const blankOrBlack = (s.blankCanvasCount ?? 0) + (s.blackCanvasCount ?? 0);
  const brokenReadouts = s.brokenReadoutCount ?? 0;
  const p95Advisory = s.advisoryInteractionP95Ms ?? data.config?.interactionP95AdvisoryMs ?? 33;
  const worstP95 = s.worstInteractionP95Ms;

  return [
    {
      title: "Ready Signal",
      status: missingReady === 0 ? "pass" : "regression",
      headline: `${s.readyCount ?? total - missingReady} / ${total} ready`,
      rows: [
        ["Missing ready", `${missingReady} (target 0)`],
        ["Slowest load", s.slowestLoadSlug ? `${s.slowestLoadSlug} (${fmtSeconds(s.slowestLoadS)})` : "—"],
      ],
      note: "Every demo sets document.body.dataset.ready after its first painted frame.",
    },
    {
      title: "Picture Health",
      status: blankOrBlack === 0 ? "pass" : "regression",
      headline: blankOrBlack === 0 ? "0 blank / black" : `${blankOrBlack} broken`,
      rows: [
        ["Blank (flat var)", `${s.blankCanvasCount ?? 0} (target 0)`],
        ["Black (<5% lum)", `${s.blackCanvasCount ?? 0} (target 0)`],
      ],
      note: "Pixel luminance and variance checks across every demo canvas.",
    },
    {
      title: "Readouts",
      status: brokenReadouts === 0 ? "pass" : "regression",
      headline: brokenReadouts === 0 ? "0 broken readouts" : `${brokenReadouts} broken`,
      rows: [
        ["Bad tokens", "[object Object], NaN, undefined"],
        ["Flagged demos", `${brokenReadouts} (target 0)`],
      ],
      note: "Scans live HUD and numeric readouts during interaction.",
    },
    {
      title: "Interaction Cost",
      status:
        typeof worstP95 === "number" && worstP95 <= p95Advisory ? "pass" : "advisory",
      headline: `Max p95 ${fmtMs(worstP95)}`,
      rows: [
        ["Advisory budget", `≤ ${fmtMs(p95Advisory)}`],
        ["Worst demo", s.worstInteractionSlug || "—"],
        ["Over 33 ms", `${s.overBudgetCount ?? 0} demos`],
      ],
      note: "3 s main interaction (orbit, walk, slider, or click) on a real GPU.",
    },
  ];
}
