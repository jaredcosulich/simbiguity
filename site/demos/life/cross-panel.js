// cross-panel.js — Punnett square, expected-vs-observed ratio table, and
// seeded offspring bloom preview for the Mendelian genetics tabs.

/** Formats the exact Punnett-square HTML table body from readout payload `r`. Pure. */
export function formatPunnettHtml(r) {
  const rowGametes = r.punnett_rows || [];
  const colGametes = r.punnett_cols || [];
  const grid = r.punnett_cells || [];
  let html = "<thead><tr><th>Gametes</th>";
  for (const cg of colGametes) html += `<th>${cg}</th>`;
  html += "</tr></thead><tbody>";
  for (let i = 0; i < rowGametes.length; i++) {
    html += `<tr><th>${rowGametes[i]}</th>`;
    for (const cell of grid[i] || []) {
      html += `<td class="cell-${cell.tone}"><strong>${cell.genotype}</strong><span>${cell.phenotype}</span></td>`;
    }
    html += "</tr>";
  }
  html += "</tbody>";
  return html;
}

/** Formats expected-vs-observed phenotype ratio rows HTML from readout payload `r`. Pure. */
export function formatCategoryRowsHtml(r) {
  const cats = r.categories || [];
  return cats
    .map(
      (c) => `<tr>
        <td><span class="pill cell-${c.tone}">${c.phenotype}</span></td>
        <td><b>${c.num}/${c.den}</b> (${(c.expected_frac * 100).toFixed(1)}%)</td>
        <td>${Number(c.expected_count).toFixed(1)}</td>
        <td><b>${Number(c.observed).toLocaleString("en-US")}</b> (${(c.observed_frac * 100).toFixed(1)}%)</td>
      </tr>`,
    )
    .join("");
}

/** Formats the seeded offspring swatch grid (or historical 1866 dataset note). Pure. */
export function formatOffspringHtml(r, scene) {
  const preview = r.sample_preview || [];
  if (preview.length === 0) {
    return `<p class="hint">Historical aggregate dataset from Gregor Mendel (1866): 5 474 round and 1 850 wrinkled F2 pea seeds across 7 324 plants (ratio 2.96 : 1, χ² = 0.263).</p>`;
  }
  const extra = r.total > preview.length ? ` (showing first ${preview.length} of ${r.total})` : "";
  const heading = scene === "vines" ? `Grown vine blooms${extra}:` : `Seeded F2 offspring${extra}:`;
  const items = preview
    .map(
      (item, idx) =>
        `<span class="bloom cell-${item.tone}" title="#${idx + 1}: ${item.genotype} (${item.phenotype})"><b>${item.genotype}</b><small>${item.phenotype}</small></span>`,
    )
    .join("");
  return `<div class="bloom-header">${heading}</div><div class="bloom-list">${items}</div>`;
}

/** Renders or hides the Mendelian cross artifacts panel inside `doc`. */
export function writeCrossArtifacts(doc, r, scene) {
  const crossPanel = doc.getElementById("cross-artifacts");
  if (scene !== "vines" && scene !== "mendel") {
    crossPanel.hidden = true;
    return;
  }
  crossPanel.hidden = false;
  doc.getElementById("punnett-table").innerHTML = formatPunnettHtml(r);
  doc.getElementById("ratio-table").innerHTML = formatCategoryRowsHtml(r);
  doc.getElementById("offspring-grid").innerHTML = formatOffspringHtml(r, scene);
}
