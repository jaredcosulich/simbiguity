// Pure HTML page and GitHub-flavored Markdown renderers for PR real-GPU galleries.

import { classifyGpuProbe, formatGpuProbeLabel } from "./gpu-probe.js";
import { summarizeGalleryCounts } from "./pr-gallery-compare.js";
import {
  GALLERY_STYLES,
  buildGalleryFilterScript,
  escapeHtml,
  escapeMarkdownCell,
  fmtBeforeAfterMs,
  fmtBeforeAfterRatio,
  fmtDiffPct,
  renderDemoCardHtml,
  renderScorecardPanelHtml,
  statusPillLabel,
} from "./pr-gallery-template.js";

/** Resolves the runner GPU header string from gallery metadata and probe output. */
export function resolveGpuHeader(meta) {
  if (meta?.gpuLabel) return String(meta.gpuLabel);
  if (meta?.probe) {
    const mode = meta.gpuMode || meta.probe.mode || classifyGpuProbe(meta.probe);
    return formatGpuProbeLabel(meta.probe, mode);
  }
  const mode = meta?.gpuMode || "hardware";
  if (mode === "software") return "Software rasterizer, software / not comparable";
  if (mode === "webgl-only") return "Hardware WebGL2, webgl-only (no WebGPU adapter)";
  return "Hardware GPU, hardware";
}

/**
 * Renders a self-contained before/after PR GPU gallery HTML page with escaped
 * text and relative image paths.
 */
export function renderGalleryHtml(rows, meta = {}) {
  const safeRows = Array.isArray(rows) ? rows : [];
  const counts = summarizeGalleryCounts(safeRows);
  const hasBaseline = Boolean(meta.hasBaseline);
  const gpuMode = meta.gpuMode || "hardware";
  const gpuHeader = resolveGpuHeader(meta);
  const isSoftware = gpuMode === "software";
  const prCommentNote =
    meta.isFork === true
      ? "Fork PR — summary & artifact uploaded (no PR comment posted for read-only token safety)"
      : meta.prNumber
        ? `PR #${meta.prNumber} — sticky comment updated in place on each push`
        : "Run summary & gpu-gallery artifact";

  const baselineBanner = hasBaseline
    ? `<div class="banner banner-info">Comparing PR <code>${escapeHtml(meta.headSha || "PR")}</code> against latest <code>main</code> baseline <code>${escapeHtml(meta.baseSha || "main")}</code>.</div>`
    : `<div class="banner banner-warn"><strong>after only — no baseline</strong>: no prior <code>main</code> <code>gpu-gallery</code> artifact was found yet, so only PR captures are shown.</div>`;

  const softwareBanner = isSoftware
    ? `<div class="banner banner-warn"><strong>software / not comparable</strong>: runner fell back to software rendering; frame times are diagnostic only and timing deltas are not flagged.</div>`
    : "";

  const artifactLinkHtml = meta.artifactUrl
    ? `<a class="artifact-link" href="${escapeHtml(meta.artifactUrl)}">Download gpu-gallery artifact</a>`
    : "";

  const screenshotMeta =
    typeof meta.screenshotMb === "number" && Number.isFinite(meta.screenshotMb)
      ? ` · Gallery size: ${meta.screenshotMb.toFixed(2)} MB`
      : "";

  const summaryHtml = `<section class="run-summary-box" aria-label="PR run summary">
  <p class="gpu-line"><strong>Runner GPU:</strong> ${escapeHtml(gpuHeader)}</p>
  <p class="comment-line">${escapeHtml(prCommentNote)}${escapeHtml(screenshotMeta)}${artifactLinkHtml ? ` · ${artifactLinkHtml}` : ""}</p>
</section>`;

  const cardsHtml = safeRows.map((row) => renderDemoCardHtml(row, hasBaseline)).join("\n");

  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${escapeHtml(meta.title || "PR Real-GPU Gallery — simbiguity")}</title>
  <style>${GALLERY_STYLES}</style>
</head>
<body>
<main>
  <h1>PR Real-GPU Gallery</h1>
  ${summaryHtml}
  ${baselineBanner}
  ${softwareBanner}
  <section class="stats" aria-label="Gallery summary counts">
    <div class="stat good"><b>${counts.healthy}</b><span>Healthy</span></div>
    <div class="stat ${counts.newFailures > 0 ? "bad" : ""}"><b>${counts.newFailures}</b><span>New failures</span></div>
    <div class="stat ${counts.slower > 0 ? "warn" : ""}"><b>${counts.slower}</b><span>Slower (≥1.5× &amp; +4 ms)</span></div>
    <div class="stat ${counts.stutter > 0 ? "warn" : ""}"><b>${counts.stutter}</b><span>Stutter (≥2× hitch)</span></div>
    <div class="stat"><b>${counts.fixed}</b><span>Fixed</span></div>
    <div class="stat"><b>${counts.skipped}</b><span>Skipped</span></div>
    <div class="stat"><b>${counts.total}</b><span>Total demos</span></div>
  </section>
  ${renderScorecardPanelHtml(meta)}
  <div class="filters" role="group" aria-label="Filter demos by status">
    <button type="button" class="filter-btn" data-filter="all" aria-pressed="true">All (${counts.total})</button>
    <button type="button" class="filter-btn" data-filter="flagged" aria-pressed="false">Flagged (${counts.newFailures + counts.slower + counts.stutter})</button>
    <button type="button" class="filter-btn" data-filter="new-failure" aria-pressed="false">New failures (${counts.newFailures})</button>
    <button type="button" class="filter-btn" data-filter="slower" aria-pressed="false">Slower (${counts.slower})</button>
    <button type="button" class="filter-btn" data-filter="stutter" aria-pressed="false">Stutter (${counts.stutter})</button>
    <button type="button" class="filter-btn" data-filter="skipped" aria-pressed="false">Skipped (${counts.skipped})</button>
  </div>
  <section class="gallery-list" id="gallery-list">
    ${cardsHtml}
  </section>
</main>
<script>
${buildGalleryFilterScript()}
</script>
</body>
</html>
`;
}

function renderMarkdownRow(row) {
  const issueText = row.issues.length > 0 ? row.issues.join("; ") : "—";
  return `| \`${escapeMarkdownCell(row.slug)}\` | ${escapeMarkdownCell(statusPillLabel(row.status, { diagnosticStutter: row.diagnosticStutter }))} | ${escapeMarkdownCell(fmtBeforeAfterMs(row.beforeLoadMs, row.afterLoadMs, { diagnostic: row.diagnosticTiming }))} | ${escapeMarkdownCell(fmtBeforeAfterMs(row.beforeP95Ms, row.afterP95Ms, { ratio: row.p95Ratio, diagnostic: row.diagnosticTiming }))} | ${escapeMarkdownCell(fmtBeforeAfterRatio(row.beforeHitchRatio, row.afterHitchRatio, { factor: row.hitchRatioFactor, diagnostic: row.diagnosticStutter }))} | ${escapeMarkdownCell(fmtDiffPct(row.pixelDiffFraction))} | ${escapeMarkdownCell(issueText)} |`;
}

/**
 * Renders GitHub-flavored Markdown for `$GITHUB_STEP_SUMMARY` and sticky PR
 * comments: GPU outcome, counts, artifact link, flagged rows first, and a
 * collapsed full table.
 */
export function renderSummaryMarkdown(rows, meta = {}) {
  const safeRows = Array.isArray(rows) ? rows : [];
  const counts = summarizeGalleryCounts(safeRows);
  const gpuHeader = resolveGpuHeader(meta);
  const hasBaseline = Boolean(meta.hasBaseline);
  const isSoftware = (meta.gpuMode || "hardware") === "software";

  const lines = [
    "<!-- simbiguity-gpu-gallery -->",
    "## Real-GPU PR Check & Screenshot Gallery",
    "",
    `Runner GPU: ${gpuHeader}`,
    "",
  ];

  if (!hasBaseline) {
    lines.push("> **after only — no baseline** (no prior `main` `gpu-gallery` artifact found yet).");
    lines.push("");
  }
  if (isSoftware) {
    lines.push("> **software / not comparable**: frame times are diagnostic only and timing ratios are not flagged.");
    lines.push("");
  }

  const countParts = [
    `**Healthy:** ${counts.healthy}`,
    `**New failures:** ${counts.newFailures}`,
    `**Slower:** ${counts.slower}`,
    `**Stutter:** ${counts.stutter}`,
    `**Fixed:** ${counts.fixed}`,
    `**Skipped:** ${counts.skipped}`,
    `**Total:** ${counts.total}`,
  ];
  lines.push(countParts.join(" · "));
  if (meta.artifactUrl) {
    lines.push("");
    lines.push(`Artifact: [\`gpu-gallery\`](${meta.artifactUrl})`);
  }
  if (typeof meta.screenshotMb === "number" && Number.isFinite(meta.screenshotMb)) {
    lines.push(`Gallery screenshots: ${meta.screenshotMb.toFixed(2)} MB`);
  }
  lines.push("");

  const flagged = safeRows.filter(
    (r) => r.status === "new-failure" || r.status === "slower" || r.status === "stutter",
  );
  if (flagged.length > 0) {
    lines.push("### Flagged demos");
    lines.push("");
    lines.push("| Demo | Status | Load | Interaction p95 | Hitch ratio | Diff | Issues |");
    lines.push("|---|---|---:|---:|---:|---:|---|");
    for (const row of flagged) {
      lines.push(renderMarkdownRow(row));
    }
    lines.push("");
  } else {
    lines.push("No new failures, slowdowns, or stutters detected.");
    lines.push("");
  }

  lines.push(`<details><summary>All ${safeRows.length} demos</summary>`);
  lines.push("");
  lines.push("| Demo | Status | Load | Interaction p95 | Hitch ratio | Diff | Issues |");
  lines.push("|---|---|---:|---:|---:|---:|---|");
  for (const row of safeRows) {
    lines.push(renderMarkdownRow(row));
  }
  lines.push("");
  lines.push("</details>");
  lines.push("");
  return lines.join("\n");
}
