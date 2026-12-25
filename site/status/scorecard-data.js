// Pure data loading, validation, realism-board joining, and view-model
// formatting for the Flagship Room Scorecard section on the status page.

export const RUNG_LABELS = Object.freeze({
  full: "Full (RT GI)",
  "render-scale": "Render scale",
  "gi-scale": "GI scale 50%",
  "gi-samples": "GI samples 50%",
  shadows: "Shadows 1024px",
  "probe-gi": "Probe GI",
});

/** Resolves `?scorecard=<path>` (same-site relative path only) or `"flagship-scorecard.json"`. */
export function scorecardUrl(search) {
  const params = new URLSearchParams(String(search || ""));
  const custom = params.get("scorecard");
  if (custom && !/^[a-z]+:|^\/\//i.test(custom)) return custom;
  return "flagship-scorecard.json";
}

/** Reports whether the URL query/hash explicitly focuses the Flagship Scorecard section. */
export function shouldFocusScorecard(search = "", hash = "") {
  const params = new URLSearchParams(String(search || ""));
  return (
    params.has("scorecard") ||
    params.get("view") === "scorecard" ||
    hash === "#scorecard" ||
    hash === "#flagship-scorecard"
  );
}

/** Validates the top-level shape of a `flagship-scorecard.json` payload. */
export function isScorecardData(data) {
  return (
    data !== null &&
    typeof data === "object" &&
    data.axes !== null &&
    typeof data.axes === "object" &&
    data.axes.load !== null &&
    typeof data.axes.load === "object" &&
    data.axes.usability !== null &&
    typeof data.axes.usability === "object" &&
    data.axes.realism !== null &&
    typeof data.axes.realism === "object" &&
    (data.axes.picture === undefined ||
      (data.axes.picture !== null && typeof data.axes.picture === "object"))
  );
}

/** Fetches and validates `flagship-scorecard.json`, returning `null` on failure. */
export async function loadScorecard(url = "flagship-scorecard.json", fetchFn = fetch) {
  try {
    const res = await fetchFn(url, { cache: "no-store" });
    if (!res || !res.ok) return null;
    const data = await res.json();
    return isScorecardData(data) ? data : null;
  } catch {
    return null;
  }
}

/** Overlays the matching `flagship-room` FLIP entry from `report.realism` onto the scorecard. */
export function joinScorecardRealism(scorecard, realismList, reportCommit = null) {
  if (!isScorecardData(scorecard)) return null;
  const entry = Array.isArray(realismList)
    ? realismList.find((r) => r && r.slug === "flagship-room" && Number.isFinite(r.flip))
    : null;
  if (!entry) return scorecard;
  const targetFlip = scorecard.axes.realism.targetFlip ?? 0.05;
  const floorFlip = Number.isFinite(entry.floorFlip) ? entry.floorFlip : scorecard.axes.realism.floorFlip;
  let status = "advisory";
  if (Number.isFinite(floorFlip) && entry.flip > floorFlip) status = "regression";
  else if (entry.flip <= targetFlip) status = "pass";
  return {
    ...scorecard,
    axes: {
      ...scorecard.axes,
      realism: {
        ...scorecard.axes.realism,
        flip: entry.flip,
        floorFlip,
        commit: reportCommit || scorecard.axes.realism.commit || scorecard.commit,
        source: "realism-board",
        status,
      },
    },
  };
}

/** Maps a scorecard axis or overall status string to pill CSS class and human label. */
export function statusMeta(status) {
  if (status === "pass") return { cls: "passing", label: "Target met" };
  if (status === "regression") return { cls: "failing", label: "Regression" };
  return { cls: "untested", label: "Advisory" };
}

/** Formats seconds to 2 decimal places or an em-dash. */
export function fmtSeconds(v) {
  return typeof v === "number" && Number.isFinite(v) ? `${v.toFixed(2)} s` : "—";
}

/** Formats milliseconds to 1 decimal place or an em-dash. */
export function fmtMs(v) {
  return typeof v === "number" && Number.isFinite(v) ? `${v.toFixed(1)} ms` : "—";
}

/** Formats frames per second rounded to an integer or an em-dash. */
export function fmtFps(v) {
  return typeof v === "number" && Number.isFinite(v) ? `${v.toFixed(0)} fps` : "—";
}

/** Formats FLIP perceptual error to 3 decimal places or an em-dash. */
export function fmtFlip(v) {
  return typeof v === "number" && Number.isFinite(v) ? v.toFixed(3) : "—";
}

/** Formats a quality-ladder rung slug into its human-readable HUD/scorecard label. */
export function fmtRung(slug) {
  return RUNG_LABELS[slug] || slug || "—";
}

/** Formats a dimensionless ratio (e.g. sharpness walking ÷ still) to 2 decimal places or an em-dash. */
export function fmtRatio(v) {
  return typeof v === "number" && Number.isFinite(v) ? v.toFixed(2) : "—";
}

/** Formats a `[0, 1]` fraction as a percentage to 2 decimal places or an em-dash. */
export function fmtPercent(v) {
  return typeof v === "number" && Number.isFinite(v) ? `${(v * 100).toFixed(2)}%` : "—";
}

/** Formats an integer count or an em-dash. */
export function fmtCount(v) {
  return typeof v === "number" && Number.isFinite(v) ? String(Math.round(v)) : "—";
}

/** Builds the metadata summary tokens shown in the scorecard header bar. */
export function buildScorecardMetaParts(joined) {
  const vp = joined.config?.viewport;
  const vpText = vp ? `${vp.width}×${vp.height} @ ${vp.dpr ?? 1}× DPR` : "1440×900";
  const adapterDesc = joined.adapter?.description || joined.adapter?.renderer || "unknown adapter";
  const commitShort = joined.commit ? joined.commit.slice(0, 7) : "local";
  const parts = [
    `Build ${commitShort}`,
    adapterDesc,
    vpText,
    `${joined.config?.walkSeconds ?? 10} s walk${joined.config?.breezeOn ? " (breeze on)" : ""}`,
  ];
  if (joined.config?.slowMs > 0) parts.push(`slow-demo +${joined.config.slowMs} ms/frame`);
  return parts;
}

/** Builds the Load axis card view model. */
export function buildLoadCardModel(load, usability) {
  return {
    title: "Load",
    status: load.status,
    headline: `${fmtSeconds(load.timeToFirstPictureS)} first picture`,
    rows: [
      ["Time to first picture", `${fmtSeconds(load.timeToFirstPictureS)} (target ≤ ${fmtSeconds(load.targetFirstPictureS)})`],
      ["Time to ready", fmtSeconds(load.timeToReadyS)],
      ["?gi=probes ready", usability.probesReference ? fmtSeconds(usability.probesReference.timeToReadyS) : "—"],
    ],
    note: load.note,
  };
}

/** Builds the Usability axis card view model. */
export function buildUsabilityCardModel(usability) {
  const rows = [
    ["Walk p50 / p95", `${fmtMs(usability.walkFrameP50Ms)} / ${fmtMs(usability.walkFrameP95Ms)}`],
    ["Walk p95 target", `≤ ${fmtMs(usability.targetP95Ms)}`],
    ["Page readout / hitch", `${fmtMs(usability.pageFrameMs)} · max ${fmtMs(usability.maxHitchMs)}`],
    ["Governor walk → still", `${fmtRung(usability.governorPeakRung)} → ${fmtRung(usability.governorStillRung)}`],
    ["RT GI on stop", usability.rtGiRestoredWhenStill ? "Restored" : "Off"],
  ];
  if (usability.probesReference) {
    rows.push([
      "?gi=probes walk",
      `${fmtFps(usability.probesReference.walkFps)} · p95 ${fmtMs(usability.probesReference.walkFrameP95Ms)}`,
    ]);
  }
  return {
    title: "Usability",
    status: usability.status,
    headline: `${fmtFps(usability.walkFps)} · p95 ${fmtMs(usability.walkFrameP95Ms)}`,
    rows,
    note: usability.note,
  };
}

/** Builds the Realism axis card view model. */
export function buildRealismCardModel(real) {
  const headline = Number.isFinite(real.flip)
    ? `FLIP ${fmtFlip(real.flip)}`
    : Number.isFinite(real.floorFlip)
      ? `Floor ≤ ${real.floorFlip.toFixed(2)}`
      : "Pending board run";
  return {
    title: "Realism",
    status: real.status,
    headline,
    rows: [
      ["FLIP vs reference", `${fmtFlip(real.flip)} (target ≤ ${fmtFlip(real.targetFlip)})`],
      ["Realism board floor", Number.isFinite(real.floorFlip) ? `≤ ${real.floorFlip.toFixed(2)}` : "—"],
      ["Still convergence", real.stillConverged ? "Full quality (2 s still)" : "Pending"],
      ["Source", real.source === "realism-board" ? "Realism board (same commit)" : "Realism floor"],
    ],
    note: real.note,
  };
}

/** Builds the Picture axis card view model. */
export function buildPictureCardModel(picture) {
  const black = picture?.blackFrameCount;
  const frozen = picture?.frozenFrameCount;
  const errors = picture?.uncapturedErrorCount;
  const ratio = picture?.sharpnessRatio;
  const speckle = picture?.maxSpeckleFraction;
  const issues = [];
  if (Number.isFinite(black) && black > 0) issues.push(`${Math.round(black)} black`);
  if (Number.isFinite(frozen) && frozen > 0) issues.push(`${Math.round(frozen)} frozen`);
  if (Number.isFinite(errors) && errors > 0) issues.push(`${Math.round(errors)} GPU err`);
  const headline =
    issues.length > 0
      ? issues.join(" · ")
      : Number.isFinite(ratio)
        ? `Sharpness ${fmtRatio(ratio)} · 0 black`
        : "Pending GPU walk";
  return {
    title: "Picture",
    status: picture?.status ?? "advisory",
    headline,
    rows: [
      ["Black (<5% lum)", `${fmtCount(black)} (target ${fmtCount(picture?.targetBlackFrames ?? 0)})`],
      ["Frozen (moving)", `${fmtCount(frozen)} (target ${fmtCount(picture?.targetFrozenFrames ?? 0)})`],
      [
        "Sharpness ratio",
        `${fmtRatio(ratio)} (target ≥ ${fmtRatio(picture?.targetMinSharpnessRatio ?? 0.5)})`,
      ],
      [
        "Speckle (>4× med)",
        `${fmtPercent(speckle)} (target ≤ ${fmtPercent(picture?.targetMaxSpeckleFraction ?? 0.01)})`,
      ],
      [
        "WebGPU errors",
        `${fmtCount(errors)} (target ${fmtCount(picture?.targetUncapturedErrors ?? 0)})`,
      ],
    ],
    note: picture?.note ?? null,
  };
}
