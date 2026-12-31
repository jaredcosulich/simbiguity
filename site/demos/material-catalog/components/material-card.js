// material-card.js — one catalog swatch card showing all four physical domains and citations.

import { fresnelF0, linearLuminance, linearRgbToHex, meanAbsorption, uniqueSourceKeys } from "../state.js";
import { PROPERTY_LABELS, fmt, fmtDensity, fmtK, swatchBackground } from "../format.js";
import { el } from "./dom.js";
import { soundSparkline } from "./sound-sparkline.js";
import { sourceChip } from "./source-chip.js";

/** Renders one catalog material card with swatch, domain stats, and citations. */
export function materialCard(entry, citeRec, sourceMap) {
  const keys = uniqueSourceKeys(citeRec);
  const lum = entry.look ? linearLuminance(entry.look.albedo) : 0.85;
  const hex = entry.look ? linearRgbToHex(entry.look.albedo) : "transparent";
  const badgeClass = lum < 0.2 ? "badge dark" : "badge";
  const phaseLabel = entry.metal ? "metal" : entry.phase;

  const swatch = el("div", { class: "swatch-box", style: { background: swatchBackground(entry) } },
    el("div", { class: "swatch-badges" },
      el("span", { class: badgeClass }, phaseLabel),
      el("span", { class: badgeClass }, entry.look ? `${hex} · r=${fmt(entry.look.roughness, 2)}` : entry.phase),
    ),
  );

  const lookCell = entry.look
    ? el("div", { class: "domain-cell" },
      el("div", { class: "dt" }, "Look"),
      el("div", { class: "dd" }, `r ${fmt(entry.look.roughness, 2)} · F₀ ${entry.metal ? "metal" : `${(fresnelF0(entry.look.ior) * 100).toFixed(1)}%`}`),
      el("div", { class: "sub" }, `n = ${fmt(entry.look.ior, 2)}${entry.look.texture ? ` · tex:${entry.look.texture}` : ""}`),
    )
    : el("div", { class: "domain-cell" },
      el("div", { class: "dt" }, "Look"),
      el("div", { class: "dd" }, "No surface"),
      el("div", { class: "sub" }, `${entry.phase} medium`),
    );

  const fricStr = entry.mechanics.friction !== null
    ? `μs ${fmt(entry.mechanics.friction, 2)} / μk ${fmt(entry.mechanics.frictionKinetic, 2)}`
    : "fluid (no dry friction)";
  const mechCell = el("div", { class: "domain-cell" },
    el("div", { class: "dt" }, "Mechanics"),
    el("div", { class: "dd" }, fmtDensity(entry.mechanics.density)),
    el("div", { class: "sub" }, fricStr),
  );

  const heatCell = el("div", { class: "domain-cell" },
    el("div", { class: "dt" }, "Heat"),
    el("div", { class: "dd" }, fmtK(entry.heat.conductivity)),
    el("div", { class: "sub" }, `c ${Math.round(entry.heat.specificHeat)} J/(kg·K)${entry.heat.emissivity !== null ? ` · ε ${fmt(entry.heat.emissivity, 2)}` : ""}`),
  );

  const avgAlpha = meanAbsorption(entry.sound.absorption);
  const soundCell = el("div", { class: "domain-cell" },
    el("div", { class: "dt" }, "Sound"),
    entry.sound.absorption
      ? el("div", { class: "sound-spark" },
        soundSparkline(entry.sound.absorption),
        el("span", { class: "sub" }, `ᾱ ${fmt(avgAlpha, 2)}`),
      )
      : el("div", { class: "sub" }, "No surface absorption"),
  );

  const citeItems = [];
  for (const [field, label] of Object.entries(PROPERTY_LABELS)) {
    const k = citeRec[field];
    if (!k) continue;
    const src = sourceMap.get(k);
    citeItems.push(el("li", {}, el("strong", {}, `${label}: `), el("code", {}, k), src ? ` — ${src.title}` : ""));
  }

  return el("article", { class: "mat-card", "data-material": entry.id },
    swatch,
    el("div", { class: "mat-body" },
      el("div", { class: "mat-head" },
        el("h3", {}, entry.name),
        el("span", { class: "mat-id" }, entry.id),
      ),
      el("div", { class: "domain-grid" }, lookCell, mechCell, heatCell, soundCell),
      el("div", { class: "source-row" }, ...keys.map((k) => sourceChip(k, sourceMap))),
      el("details", { class: "cite-details" },
        el("summary", {}, `Property citations (${citeItems.length})`),
        el("ul", {}, ...citeItems),
      ),
    ),
  );
}
