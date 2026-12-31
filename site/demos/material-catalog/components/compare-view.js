// compare-view.js — three-material side-by-side comparison across Look, Mechanics, Heat, and Sound.

import {
  fresnelF0,
  linearLuminance,
  linearRgbToHex,
  meanAbsorption,
  thermalDiffusivityMm2PerS,
  transmissionLossDb,
  uniqueSourceKeys,
} from "../state.js";
import { SERIES_COLOURS, fmt, fmtDensity, fmtK, sensoryTagline, swatchBackground } from "../format.js";
import { el } from "./dom.js";
import { octaveChart } from "./octave-chart.js";
import { sourceChip } from "./source-chip.js";

/** Renders the side-by-side comparison view for the three chosen catalog materials. */
export function compareView(data, state) {
  const { api, entriesById, sourcesById, sourceMap } = data;
  const items = state.compare.map((id) => entriesById.get(id) || entriesById.get("oak"));

  const hero = el("div", { class: "compare-hero" }, ...items.map((m, idx) => {
    const colour = SERIES_COLOURS[idx];
    const hex = m.look ? linearRgbToHex(m.look.albedo) : "#dce4ec";
    const lum = m.look ? linearLuminance(m.look.albedo) : 0.85;
    return el("article", { class: "compare-card" },
      el("div", { class: "compare-swatch", style: { background: swatchBackground(m) } },
        el("div", { class: "swatch-badges" },
          el("span", { class: lum < 0.2 ? "badge dark" : "badge" }, m.id),
          el("span", { class: lum < 0.2 ? "badge dark" : "badge" }, m.look ? `${hex} · r=${fmt(m.look.roughness, 2)}` : m.phase),
        ),
      ),
      el("div", { class: "compare-card-body" },
        el("h3", {}, el("span", { class: "series-dot", style: { background: colour } }), m.name),
        el("p", { class: "compare-tagline" }, sensoryTagline(m)),
      ),
    );
  }));

  const lookSec = el("section", { class: "compare-section" },
    el("h2", {}, "1. Look — albedo, roughness & reflectance"),
    el("p", { class: "sec-note" }, "Linear diffuse reflectance, specular roughness (0 = mirror, 1 = chalk), and normal-incidence Fresnel F₀."),
    el("div", { class: "compare-cols" }, ...items.map((m, idx) => {
      const colour = SERIES_COLOURS[idx];
      const r = m.look ? m.look.roughness : 0;
      const f0Pct = m.look ? (fresnelF0(m.look.ior) * 100).toFixed(1) : "–";
      const rgbText = m.look ? m.look.albedo.map((c) => c.toFixed(2)).join(", ") : "–";
      return el("div", { class: "metric-card" },
        el("div", { class: "m-title" }, m.name),
        el("div", { class: "metric-row" }, el("span", { class: "label" }, "Linear albedo"), el("span", { class: "val" }, `[${rgbText}]`)),
        el("div", { class: "metric-row" }, el("span", { class: "label" }, "Roughness"), el("span", { class: "val" }, m.look ? fmt(r, 2) : "–")),
        el("div", { class: "bar-track" }, el("div", { class: "bar-fill", style: { width: `${Math.round(r * 100)}%`, background: colour } })),
        el("div", { class: "metric-row" }, el("span", { class: "label" }, "IOR / F₀"), el("span", { class: "val" }, m.look ? `n=${fmt(m.look.ior, 2)} · ${f0Pct}%` : "–")),
      );
    })),
  );

  const maxDensity = Math.max(1, ...items.map((m) => m.mechanics.density));
  const pairRows = [];
  for (let i = 0; i < items.length; i++) {
    for (let j = i; j < items.length; j++) {
      const f = api.friction(items[i].id, items[j].id);
      pairRows.push(el("tr", {},
        el("td", {}, `${items[i].name} on ${items[j].name}`),
        el("td", {}, f.static !== null ? fmt(f.static, 2) : "–"),
        el("td", {}, f.kinetic !== null ? fmt(f.kinetic, 2) : "–"),
        el("td", {}, el("span", { class: f.measured ? "src-chip" : "src-chip estimate" }, f.measured ? `measured (${f.source})` : (f.source || "n/a"))),
      ));
    }
  }
  const mechSec = el("section", { class: "compare-section" },
    el("h2", {}, "2. Friction & Mechanics — mass and grip"),
    el("p", { class: "sec-note" }, "Density sets mass per cubic metre; contact friction uses handbook-measured pairs where available and the Box2D geometric mean √(μa·μb) otherwise."),
    el("div", { class: "compare-cols" }, ...items.map((m, idx) => {
      const colour = SERIES_COLOURS[idx];
      const dPct = Math.max(4, Math.round((m.mechanics.density / maxDensity) * 100));
      return el("div", { class: "metric-card" },
        el("div", { class: "m-title" }, m.name),
        el("div", { class: "metric-row" }, el("span", { class: "label" }, "Density ρ"), el("span", { class: "val" }, fmtDensity(m.mechanics.density))),
        el("div", { class: "bar-track" }, el("div", { class: "bar-fill", style: { width: `${dPct}%`, background: colour } })),
        el("div", { class: "metric-row" }, el("span", { class: "label" }, "Static μs / Kinetic μk"), el("span", { class: "val" }, m.mechanics.friction !== null ? `${fmt(m.mechanics.friction, 2)} / ${fmt(m.mechanics.frictionKinetic, 2)}` : "fluid")),
      );
    })),
    el("table", { class: "pair-table" },
      el("thead", {}, el("tr", {}, el("th", {}, "Contact pair"), el("th", {}, "Static μs"), el("th", {}, "Kinetic μk"), el("th", {}, "Rule / Source"))),
      el("tbody", {}, ...pairRows),
    ),
  );

  const logK = (k) => Math.log10(Math.max(0.01, k)) + 2;
  const maxLogK = Math.max(1, ...items.map((m) => logK(m.heat.conductivity)));
  const heatSec = el("section", { class: "compare-section" },
    el("h2", {}, "3. Heat — conductivity, capacity & diffusivity"),
    el("p", { class: "sec-note" }, "Conductivity k (log-scaled bar) governs how fast heat leaves your bare foot: marble conducts ~16× faster than oak and ~70× faster than wool."),
    el("div", { class: "compare-cols" }, ...items.map((m, idx) => {
      const colour = SERIES_COLOURS[idx];
      const diff = thermalDiffusivityMm2PerS(m.heat.conductivity, m.mechanics.density, m.heat.specificHeat);
      const kPct = Math.max(5, Math.round((logK(m.heat.conductivity) / maxLogK) * 100));
      return el("div", { class: "metric-card" },
        el("div", { class: "m-title" }, m.name),
        el("div", { class: "metric-row" }, el("span", { class: "label" }, "Conductivity k"), el("span", { class: "val" }, fmtK(m.heat.conductivity))),
        el("div", { class: "bar-track" }, el("div", { class: "bar-fill", style: { width: `${kPct}%`, background: colour } })),
        el("div", { class: "metric-row" }, el("span", { class: "label" }, "Specific heat c"), el("span", { class: "val" }, `${Math.round(m.heat.specificHeat)} J/(kg·K)`)),
        el("div", { class: "metric-row" }, el("span", { class: "label" }, "Diffusivity α = k/(ρc)"), el("span", { class: "val" }, `${diff.toFixed(3)} mm²/s`)),
        el("div", { class: "metric-row" }, el("span", { class: "label" }, "Emissivity ε"), el("span", { class: "val" }, m.heat.emissivity !== null ? fmt(m.heat.emissivity, 2) : "–")),
      );
    })),
  );

  const legend = el("div", { class: "sound-legend" }, ...items.map((m, idx) =>
    el("span", {}, el("span", { class: "series-dot", style: { background: SERIES_COLOURS[idx] } }), m.name),
  ));
  const soundSec = el("section", { class: "compare-section" },
    el("h2", {}, "4. Sound — octave absorption & transmission loss"),
    el("p", { class: "sec-note" }, "Fraction of incident sound energy absorbed in each octave band from 125 Hz to 4 kHz, plus Sabine absorption area for a 10 m² surface."),
    el("div", { class: "sound-chart-wrap" }, legend, octaveChart(items)),
    el("div", { class: "compare-cols", style: { marginTop: "0.75rem" } }, ...items.map((m) => {
      const avg = meanAbsorption(m.sound.absorption);
      const sabine10 = avg !== null ? (avg * 10).toFixed(2) : "–";
      const tl = transmissionLossDb(m.mechanics.density, m.sound.barrierThickness, 500);
      const keys = uniqueSourceKeys(sourcesById.get(m.id) || {});
      return el("div", { class: "metric-card" },
        el("div", { class: "m-title" }, m.name),
        el("div", { class: "metric-row" }, el("span", { class: "label" }, "Mean absorption ᾱ"), el("span", { class: "val" }, avg !== null ? fmt(avg, 3) : "–")),
        el("div", { class: "metric-row" }, el("span", { class: "label" }, "10 m² Sabine area"), el("span", { class: "val" }, `${sabine10} m² sabins`)),
        el("div", { class: "metric-row" }, el("span", { class: "label" }, "500 Hz mass-law TL"), el("span", { class: "val" }, tl !== null ? `${tl.toFixed(1)} dB` : "–")),
        el("div", { class: "source-row", style: { marginTop: "0.45rem" } }, ...keys.map((k) => sourceChip(k, sourceMap))),
      );
    })),
  );

  return [hero, el("div", { class: "compare-sections" }, lookSec, mechSec, heatSec, soundSec)];
}
