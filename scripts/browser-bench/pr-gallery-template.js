// Escaping, metric formatting, styles, filter script, and card/panel HTML
// templates for the PR real-GPU screenshot gallery.

/** Escapes HTML special characters so untrusted text (readouts, errors) is safe. */
export function escapeHtml(value) {
  return String(value ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

/** Escapes pipe, HTML brackets, and newlines for a GitHub Markdown table cell. */
export function escapeMarkdownCell(value) {
  return String(value ?? "")
    .replace(/\|/g, "\\|")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/\r?\n/g, " ")
    .trim();
}

/** Formats a finite millisecond number or returns an em-dash placeholder. */
export function fmtMs(val) {
  if (typeof val !== "number" || !Number.isFinite(val)) return "—";
  return `${val.toFixed(1)} ms`;
}

/** Formats a before/after millisecond comparison with optional ratio or diagnostic tag. */
export function fmtBeforeAfterMs(beforeVal, afterVal, { ratio = null, diagnostic = false } = {}) {
  const tag = diagnostic ? " (diagnostic)" : "";
  if (beforeVal === null && afterVal === null) return "—";
  if (beforeVal === null) return `${fmtMs(afterVal)}${tag}`;
  if (afterVal === null) return `${fmtMs(beforeVal)} → —`;
  const ratioStr =
    !diagnostic && typeof ratio === "number" && Number.isFinite(ratio)
      ? ` (${ratio.toFixed(2)}×)`
      : "";
  return `${fmtMs(beforeVal)} → ${fmtMs(afterVal)}${ratioStr}${tag}`;
}

/** Formats a before/after hitch ratio (`p99 / p50`) comparison with optional factor or diagnostic tag. */
export function fmtBeforeAfterRatio(
  beforeVal,
  afterVal,
  { factor = null, diagnostic = false } = {},
) {
  const fmtRatio = (v) =>
    typeof v === "number" && Number.isFinite(v) ? `${v.toFixed(2)}×` : "—";
  const tag = diagnostic ? " (diagnostic)" : "";
  if (beforeVal == null && afterVal == null) return "—";
  if (beforeVal == null) return `${fmtRatio(afterVal)}${tag}`;
  if (afterVal == null) return `${fmtRatio(beforeVal)} → —`;
  const factorStr =
    typeof factor === "number" && Number.isFinite(factor) ? ` (${factor.toFixed(2)}×)` : "";
  return `${fmtRatio(beforeVal)} → ${fmtRatio(afterVal)}${factorStr}${tag}`;
}

/** Formats a `[0, 1]` pixel diff fraction as a percentage string. */
export function fmtDiffPct(fraction) {
  if (typeof fraction !== "number" || !Number.isFinite(fraction)) return "—";
  return `${(fraction * 100).toFixed(1)}%`;
}

/** Returns the human-readable badge label for a gallery row status. */
export function statusPillLabel(status, { diagnosticStutter = false } = {}) {
  switch (status) {
    case "new-failure":
      return "New failure";
    case "slower":
      return "Slower";
    case "stutter":
      return diagnosticStutter ? "Stutter (diagnostic)" : "Stutter";
    case "fixed":
      return "Fixed";
    case "faster":
      return "Faster";
    case "skipped":
      return "Skipped";
    case "new-demo":
      return "New demo";
    default:
      return "Unchanged";
  }
}

/** Renders the flagship Period Room walk scorecard summary panel when available. */
export function renderScorecardPanelHtml(meta) {
  const afterSc = meta?.afterScorecard;
  const beforeSc = meta?.beforeScorecard;
  if (!afterSc?.axes) return "";
  const isSoftware = (meta?.gpuMode || "hardware") === "software";
  const aLoad = afterSc.axes.load;
  const bLoad = beforeSc?.axes?.load;
  const aUse = afterSc.axes.usability;
  const bUse = beforeSc?.axes?.usability;
  const aPic = afterSc.axes.picture;
  const bPic = beforeSc?.axes?.picture;

  return `<section class="scorecard-panel" aria-label="Flagship walk scorecard">
  <h2>Flagship Period Room walk scorecard${isSoftware ? ' <span class="badge badge-warn">diagnostic / not comparable</span>' : ""}</h2>
  <div class="scorecard-cards">
    <div class="sc-card">
      <div class="sc-label">Time to first picture</div>
      <div class="sc-val">${escapeHtml(fmtBeforeAfterMs(bLoad?.timeToFirstPictureMs ?? null, aLoad?.timeToFirstPictureMs ?? null, { diagnostic: isSoftware }))}</div>
      <div class="sc-sub">Ready: ${escapeHtml(fmtBeforeAfterMs(bLoad?.timeToReadyMs ?? null, aLoad?.timeToReadyMs ?? null, { diagnostic: isSoftware }))}</div>
    </div>
    <div class="sc-card">
      <div class="sc-label">Walk frame p95</div>
      <div class="sc-val">${escapeHtml(fmtBeforeAfterMs(bUse?.walkFrameP95Ms ?? null, aUse?.walkFrameP95Ms ?? null, { diagnostic: isSoftware }))}</div>
      <div class="sc-sub">p50: ${escapeHtml(fmtBeforeAfterMs(bUse?.walkFrameP50Ms ?? null, aUse?.walkFrameP50Ms ?? null, { diagnostic: isSoftware }))}</div>
    </div>
    <div class="sc-card">
      <div class="sc-label">Picture quality</div>
      <div class="sc-val">${escapeHtml(`${aPic?.blackFrameCount ?? 0} black · ${aPic?.frozenFrameCount ?? 0} frozen`)}</div>
      <div class="sc-sub">Sharpness ratio: ${escapeHtml(aPic?.sharpnessRatio != null ? String(aPic.sharpnessRatio) : "—")}${bPic?.sharpnessRatio != null ? escapeHtml(` (main: ${bPic.sharpnessRatio})`) : ""}</div>
    </div>
  </div>
</section>`;
}

/** Renders a single before/after (or after-only) demo comparison card. */
export function renderDemoCardHtml(row, hasBaseline) {
  const statusClass = `status-${row.status}`;
  const issuesHtml =
    row.issues.length > 0
      ? `<ul class="issues">${row.issues.map((i) => `<li>${escapeHtml(i)}</li>`).join("")}</ul>`
      : "";
  const mediaCols = hasBaseline
    ? `<div class="media-grid media-3">
        <figure>
          <figcaption>Before (main)</figcaption>
          ${row.beforeImage ? `<img src="${escapeHtml(row.beforeImage)}" alt="${escapeHtml(`Before screenshot of ${row.title}`)}" loading="lazy">` : `<div class="img-placeholder">No baseline</div>`}
        </figure>
        <figure>
          <figcaption>After (PR)</figcaption>
          ${row.afterImage ? `<img src="${escapeHtml(row.afterImage)}" alt="${escapeHtml(`After screenshot of ${row.title}`)}" loading="lazy">` : `<div class="img-placeholder">${escapeHtml(row.skipReason || "Skipped")}</div>`}
        </figure>
        <figure>
          <figcaption>Diff (${escapeHtml(fmtDiffPct(row.pixelDiffFraction))})</figcaption>
          ${row.diffImage ? `<img src="${escapeHtml(row.diffImage)}" alt="${escapeHtml(`Pixel diff for ${row.title}`)}" loading="lazy">` : `<div class="img-placeholder">${row.pixelDiffFraction != null ? escapeHtml(`${fmtDiffPct(row.pixelDiffFraction)} pixels changed`) : "—"}</div>`}
        </figure>
      </div>`
    : `<div class="media-grid media-1">
        <figure>
          <figcaption>After (PR) — after only, no baseline</figcaption>
          ${row.afterImage ? `<img src="${escapeHtml(row.afterImage)}" alt="${escapeHtml(`After screenshot of ${row.title}`)}" loading="lazy">` : `<div class="img-placeholder">${escapeHtml(row.skipReason || "Skipped")}</div>`}
        </figure>
      </div>`;

  return `<article class="demo-row ${escapeHtml(statusClass)}" data-status="${escapeHtml(row.status)}" data-slug="${escapeHtml(row.slug)}">
  <header class="row-head">
    <div class="row-title">
      <h3>${escapeHtml(row.title)}</h3>
      <code>${escapeHtml(row.slug)}</code>
    </div>
    <span class="pill ${escapeHtml(statusClass)}">${escapeHtml(statusPillLabel(row.status, { diagnosticStutter: row.diagnosticStutter }))}</span>
  </header>
  <dl class="row-metrics">
    <div><dt>Load</dt><dd>${escapeHtml(fmtBeforeAfterMs(row.beforeLoadMs, row.afterLoadMs, { diagnostic: row.diagnosticTiming }))}</dd></div>
    <div><dt>Interaction p95</dt><dd>${escapeHtml(fmtBeforeAfterMs(row.beforeP95Ms, row.afterP95Ms, { ratio: row.p95Ratio, diagnostic: row.diagnosticTiming }))}</dd></div>
    <div><dt>Hitch ratio</dt><dd>${escapeHtml(fmtBeforeAfterRatio(row.beforeHitchRatio, row.afterHitchRatio, { factor: row.hitchRatioFactor, diagnostic: row.diagnosticStutter }))}</dd></div>
    <div><dt>Pixel diff</dt><dd>${escapeHtml(fmtDiffPct(row.pixelDiffFraction))}</dd></div>
  </dl>
  ${issuesHtml}
  ${mediaCols}
</article>`;
}

export const GALLERY_STYLES = `
    :root {
      color-scheme: light;
      font-family: system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
      --bg: #f7f7f5; --card: #ffffff; --ink: #181c23; --muted: #57606f; --line: #dde1e7;
      --pass: #227a38; --pass-bg: #eaf7ee; --fail: #c92a2a; --fail-bg: #fff1f1;
      --warn: #b45309; --warn-bg: #fff8e6; --skip: #64748b; --skip-bg: #f1f5f9; --accent: #0f62fe;
    }
    * { box-sizing: border-box; }
    body { margin: 0; background: var(--bg); color: var(--ink); line-height: 1.5; }
    main { max-width: 78rem; margin: 0 auto; padding: 1.5rem 1.25rem 3rem; }
    h1 { margin: 0 0 0.35rem; font-size: 1.65rem; letter-spacing: -0.02em; }
    h2 { margin: 1.5rem 0 0.75rem; font-size: 1.15rem; }
    h3 { margin: 0; font-size: 1.02rem; }
    code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 0.86em; }
    .run-summary-box { background: var(--card); border: 1px solid var(--line); border-radius: 0.75rem; padding: 0.9rem 1.1rem; margin: 0.75rem 0 1rem; }
    .gpu-line { margin: 0 0 0.3rem; font-size: 0.98rem; }
    .comment-line { margin: 0; font-size: 0.88rem; color: var(--muted); }
    .artifact-link { color: var(--accent); font-weight: 600; text-decoration: none; }
    .artifact-link:hover { text-decoration: underline; }
    .banner { border-radius: 0.65rem; padding: 0.7rem 1rem; margin: 0.65rem 0; font-size: 0.9rem; border: 1px solid var(--line); background: var(--card); }
    .banner-warn { border-left: 4px solid var(--warn); background: var(--warn-bg); }
    .banner-info { border-left: 4px solid var(--accent); background: #eff6ff; }
    .stats { display: grid; grid-template-columns: repeat(auto-fit, minmax(8.5rem, 1fr)); gap: 0.7rem; margin: 1rem 0 1.25rem; }
    .stat { background: var(--card); border: 1px solid var(--line); border-radius: 0.7rem; padding: 0.7rem 0.9rem; }
    .stat b { display: block; font-size: 1.55rem; line-height: 1.15; font-variant-numeric: tabular-nums; }
    .stat span { font-size: 0.82rem; color: var(--muted); }
    .stat.bad { border-color: var(--fail); background: var(--fail-bg); }
    .stat.bad b { color: var(--fail); }
    .stat.warn b { color: var(--warn); }
    .stat.good b { color: var(--pass); }
    .scorecard-panel { background: var(--card); border: 1px solid var(--line); border-radius: 0.75rem; padding: 0.9rem 1.1rem 1.1rem; margin: 1rem 0 1.25rem; }
    .scorecard-panel h2 { margin-top: 0; }
    .scorecard-cards { display: grid; grid-template-columns: repeat(auto-fit, minmax(14rem, 1fr)); gap: 0.75rem; }
    .sc-card { background: var(--bg); border: 1px solid var(--line); border-radius: 0.55rem; padding: 0.65rem 0.8rem; }
    .sc-label { font-size: 0.78rem; color: var(--muted); text-transform: uppercase; letter-spacing: 0.04em; }
    .sc-val { font-size: 1.05rem; font-weight: 700; margin-top: 0.2rem; font-variant-numeric: tabular-nums; }
    .sc-sub { font-size: 0.82rem; color: var(--muted); margin-top: 0.15rem; font-variant-numeric: tabular-nums; }
    .filters { display: flex; flex-wrap: wrap; gap: 0.45rem; margin: 1rem 0; }
    .filter-btn { font: inherit; font-size: 0.84rem; padding: 0.35rem 0.75rem; border-radius: 999px; border: 1px solid var(--line); background: var(--card); color: var(--ink); cursor: pointer; }
    .filter-btn[aria-pressed="true"] { background: var(--ink); color: #fff; border-color: var(--ink); }
    .gallery-list { display: grid; gap: 1rem; }
    .demo-row { background: var(--card); border: 1px solid var(--line); border-radius: 0.8rem; padding: 0.95rem 1.1rem; }
    .demo-row.status-new-failure { border-color: var(--fail); border-width: 2px; background: var(--fail-bg); }
    .demo-row.status-slower, .demo-row.status-stutter { border-left: 4px solid var(--warn); }
    .demo-row.status-fixed, .demo-row.status-faster { border-left: 4px solid var(--pass); }
    .demo-row.status-skipped { opacity: 0.82; background: var(--skip-bg); }
    .row-head { display: flex; justify-content: space-between; align-items: center; gap: 0.75rem; flex-wrap: wrap; }
    .row-title { display: flex; align-items: baseline; gap: 0.55rem; flex-wrap: wrap; }
    .row-title code { color: var(--muted); }
    .pill { display: inline-block; font-size: 0.76rem; font-weight: 700; padding: 0.12rem 0.6rem; border-radius: 999px; }
    .pill.status-new-failure { background: var(--fail); color: #fff; }
    .pill.status-slower, .pill.status-stutter { background: var(--warn); color: #fff; }
    .pill.status-fixed, .pill.status-faster { background: var(--pass); color: #fff; }
    .pill.status-skipped { background: var(--skip); color: #fff; }
    .pill.status-new-demo, .pill.status-unchanged { background: #e2e8f0; color: #334155; }
    .badge { display: inline-block; font-size: 0.72rem; font-weight: 700; padding: 0.1rem 0.5rem; border-radius: 999px; vertical-align: middle; }
    .badge-warn { background: var(--warn); color: #fff; }
    .row-metrics { display: flex; flex-wrap: wrap; gap: 1.25rem; margin: 0.65rem 0 0.7rem; font-size: 0.88rem; font-variant-numeric: tabular-nums; }
    .row-metrics div { display: flex; gap: 0.35rem; align-items: baseline; }
    .row-metrics dt { color: var(--muted); font-weight: 600; }
    .row-metrics dd { margin: 0; }
    .issues { margin: 0 0 0.75rem; padding: 0.5rem 0.75rem 0.5rem 1.65rem; border-radius: 0.5rem; background: rgba(201, 42, 42, 0.08); color: var(--fail); font-size: 0.88rem; font-weight: 600; }
    .media-grid { display: grid; gap: 0.75rem; }
    .media-3 { grid-template-columns: repeat(3, minmax(0, 1fr)); }
    .media-1 { grid-template-columns: minmax(0, 28rem); }
    @media (max-width: 52rem) { .media-3 { grid-template-columns: 1fr; } }
    .media-grid figure { margin: 0; display: grid; gap: 0.3rem; }
    .media-grid figcaption { font-size: 0.78rem; color: var(--muted); font-weight: 600; }
    .media-grid img { width: 100%; aspect-ratio: 16 / 10; object-fit: cover; border-radius: 0.45rem; border: 1px solid var(--line); background: #101318; display: block; }
    .img-placeholder { width: 100%; aspect-ratio: 16 / 10; border-radius: 0.45rem; border: 1px dashed var(--line); display: grid; place-items: center; color: var(--muted); font-size: 0.84rem; background: var(--bg); }
    .hidden { display: none !important; }
`;

/** Returns the inline filter button script for the standalone gallery HTML page. */
export function buildGalleryFilterScript() {
  return `(() => {
  const buttons = document.querySelectorAll(".filter-btn");
  const rows = document.querySelectorAll(".demo-row");
  for (const btn of buttons) {
    btn.addEventListener("click", () => {
      const f = btn.dataset.filter;
      for (const b of buttons) b.setAttribute("aria-pressed", String(b === btn));
      for (const r of rows) {
        const st = r.dataset.status;
        const show = f === "all" || (f === "flagged" ? (st === "new-failure" || st === "slower" || st === "stutter") : st === f);
        r.classList.toggle("hidden", !show);
      }
    });
  }
})();`;
}
