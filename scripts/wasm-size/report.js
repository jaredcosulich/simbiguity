// Pure Markdown formatters for the WASM size investigation report.

/** Format an integer byte count with thousands separators, or `"N/A"` if null. */
export function formatBytes(value) {
  if (value === null || value === undefined || Number.isNaN(value)) return "N/A";
  return Math.round(value).toLocaleString("en-US");
}

/** Format signed byte delta (e.g. `"+12,345"` or `"-4,200"`). */
export function formatSignedBytes(value) {
  if (value === null || value === undefined || Number.isNaN(value)) return "N/A";
  const sign = value > 0 ? "+" : value < 0 ? "-" : "";
  return `${sign}${Math.abs(Math.round(value)).toLocaleString("en-US")}`;
}

/** Format signed percentage (e.g. `"+46.3%"`). */
export function formatSignedPct(value) {
  if (value === null || value === undefined || Number.isNaN(value)) return "N/A";
  const sign = value > 0 ? "+" : "";
  return `${sign}${value.toFixed(1)}%`;
}

/** Render the Markdown size comparison table for all budgeted files. */
export function formatSizeTable(rows) {
  const lines = [
    "| File | v0.1.0 (B) | Current (B) | Budget (B) | Growth (B) | Growth (%) | Code (B) | Data (B) |",
    "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
  ];
  for (const row of rows) {
    lines.push(
      `| \`${row.file}\` | ${formatBytes(row.v010Bytes)} | ${formatBytes(row.currentBytes)} | ${formatBytes(row.budgetBytes)} | ${formatSignedBytes(row.growthBytes)} | ${formatSignedPct(row.growthPct)} | ${formatBytes(row.codeBytes)} | ${formatBytes(row.dataBytes)} |`,
    );
  }
  return lines.join("\n");
}

/**
 * Render the per-file top crate & top function contributor section for every
 * budgeted file, plus unused-code flags.
 */
export function formatContributorsSection(entries) {
  const blocks = [];
  for (const entry of entries) {
    const { file, analysis, flags } = entry;
    const topCrates = analysis.crates
      .slice(0, 5)
      .map((c) => `\`${c.crate}\` (${formatBytes(c.bytes)} B)`)
      .join(", ");
    const topFns = analysis.functions
      .slice(0, 5)
      .map((f) => `  - \`${f.name}\`: ${formatBytes(f.size)} B`)
      .join("\n");
    const fmtTotal =
      (analysis.categories.fmt || 0) +
      (analysis.categories.float_fmt || 0) +
      (analysis.categories.panic || 0);

    const lines = [
      `#### \`${file}\``,
      `- **Sections:** total ${formatBytes(entry.strippedBytes)} B stripped (${formatBytes(analysis.sections.code || 0)} B code, ${formatBytes(analysis.sections.data || 0)} B data; ${analysis.namedCount}/${analysis.bodyCount} functions named)`,
      `- **Top crates (code body):** ${topCrates || "none"}`,
      `- **Formatting & panic code:** ${formatBytes(fmtTotal)} B (\`core::fmt\` ${formatBytes(analysis.categories.fmt || 0)} B, float fmt ${formatBytes(analysis.categories.float_fmt || 0)} B, panic ${formatBytes(analysis.categories.panic || 0)} B); **duplicated generics:** ~${formatBytes(analysis.genericExtraBytes)} B extra across ${analysis.genericDuplicates.length} stems`,
      `- **Top functions:**`,
      topFns || "  - (none)",
    ];
    if (flags && flags.length > 0) {
      lines.push(`- **Unused / bloat flags:** ${flags.join("; ")}`);
    }
    blocks.push(lines.join("\n"));
  }
  return blocks.join("\n\n");
}

/** Compose the full Markdown report from structured measurement sections. */
export function formatReport({ metadata, sizeRows, contributorEntries, candidatesMarkdown, limitsMarkdown }) {
  return [
    "# WASM Size Investigation Report",
    "",
    `- **Commit:** \`${metadata.commit}\` (tag: \`${metadata.tag}\`, baseline tag: \`${metadata.baselineTag}\`)`,
    `- **Toolchain:** ${metadata.toolchain}`,
    `- **Build flags:** release profile (\`opt-level = "z"\`, \`lto = true\`, \`codegen-units = 1\`, \`panic = "abort"\`, \`strip = true\` for shipped sizes; \`CARGO_PROFILE_RELEASE_STRIP=none\` in an isolated target dir for name-section symbol attribution)`,
    `- **Budgeted files measured:** ${sizeRows.length} / ${sizeRows.length}`,
    "",
    "## 1. Where the bytes go",
    "",
    formatSizeTable(sizeRows),
    "",
    "### Contributors & unused-code flags (every budgeted file)",
    "",
    formatContributorsSection(contributorEntries),
    "",
    "## 2. What shrinks them, and at what cost",
    "",
    candidatesMarkdown.trim(),
    "",
    "## 3. What a reasonable limit is",
    "",
    limitsMarkdown.trim(),
    "",
  ].join("\n");
}

/** Split a single Markdown pipe-delimited table row into trimmed cell strings. */
function splitMarkdownTableRow(line) {
  return line
    .trim()
    .replace(/^\|/, "")
    .replace(/\|$/, "")
    .split("|")
    .map((cell) => cell.trim());
}

/** Parse one candidate table row against the bridge header names into structured savings data. */
function parseCandidateSavingsRow(cells, bridgeHeaders) {
  const candidate = cells[0].replace(/\*\*/g, "").trim();
  const bridgeCells = cells.slice(1, bridgeHeaders.length + 1);
  const savings = [];
  for (let col = 0; col < bridgeCells.length; col++) {
    const match = bridgeCells[col].match(/-\s*([0-9,]+)\s*B\b/);
    if (match) {
      savings.push({
        bridge: bridgeHeaders[col],
        bytes: -Number(match[1].replace(/,/g, "")),
      });
    }
  }
  const unavailable =
    bridgeCells.length > 0 && bridgeCells.every((cell) => /^unavailable$/i.test(cell));
  return {
    candidate,
    savings,
    hasMeasuredSaving: savings.length > 0,
    unavailable,
  };
}

/**
 * Parse Section 2's candidate savings summary table from a WASM size report.
 * Returns each candidate row with its measured negative byte savings across
 * real bridge columns and whether all bridge columns are marked `Unavailable`.
 */
export function parseCandidateSavings(markdown) {
  if (typeof markdown !== "string") return [];
  const sectionStart = markdown.indexOf("## 2.");
  if (sectionStart < 0) return [];
  const nextSection = markdown.indexOf("\n## ", sectionStart + 1);
  const section =
    nextSection >= 0 ? markdown.slice(sectionStart, nextSection) : markdown.slice(sectionStart);

  const lines = section.split(/\r?\n/);
  const headerIdx = lines.findIndex((line) => /^\|\s*Candidate\s*\|/i.test(line.trim()));
  if (headerIdx < 0) return [];

  const headers = splitMarkdownTableRow(lines[headerIdx]);
  if (headers.length < 3) return [];
  const bridgeHeaders = headers.slice(1, -1).map((header) => {
    const tick = header.match(/`([^`]+)`/);
    return tick ? tick[1] : header;
  });

  const rows = [];
  for (let i = headerIdx + 2; i < lines.length; i++) {
    const trimmed = lines[i].trim();
    if (!trimmed.startsWith("|")) break;
    const cells = splitMarkdownTableRow(trimmed);
    if (cells.length < bridgeHeaders.length + 1) continue;
    rows.push(parseCandidateSavingsRow(cells, bridgeHeaders));
  }
  return rows;
}
