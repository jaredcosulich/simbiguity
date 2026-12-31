// floor-deltas.js — four comparison cards quantifying dry-to-wet surface shifts.

import { linearLuminance, linearRgbToHex, slipStoppingDistanceM } from "../state.js";
import { fmt, formatClearcoatNote } from "../format.js";
import { el } from "./dom.js";

/** Builds the four dry-vs-wet delta cards for albedo, roughness, slip grip, and clearcoat. */
export function floorDeltas(dry, wet, finish) {
  const dryLum = linearLuminance(dry.albedo);
  const wetLum = linearLuminance(wet.albedo);
  const lumDrop = dryLum > 0 ? Math.round(((wetLum - dryLum) / dryLum) * 100) : 0;
  const roughDrop = dry.roughness > 0 ? Math.round(((wet.roughness - dry.roughness) / dry.roughness) * 100) : 0;
  const fricDrop = dry.friction > 0 ? Math.round(((wet.friction - dry.friction) / dry.friction) * 100) : 0;

  const dryStop = slipStoppingDistanceM(dry.friction);
  const wetStop = slipStoppingDistanceM(wet.friction);
  const maxStop = Math.max(0.01, dryStop || 0, wetStop || 0);

  const coatSummary = wet.clearcoat > 0 || dry.clearcoat > 0
    ? `${finish} · coat r ${fmt(dry.clearcoatRoughness, 2)} → ${fmt(wet.clearcoatRoughness, 2)}`
    : `${finish} · no coat`;

  return el("div", { class: "delta-grid" },
    el("div", { class: "delta-card" },
      el("div", { class: "d-label" }, "Albedo (darker when wet)"),
      el("div", { class: "d-vals" },
        el("span", { class: "chip-pair" },
          el("span", { class: "mini-chip", style: { background: linearRgbToHex(dry.albedo) } }),
          el("span", {}, linearRgbToHex(dry.albedo)),
        ),
        el("span", { class: "d-arrow" }, "→"),
        el("span", { class: "chip-pair" },
          el("span", { class: "mini-chip", style: { background: linearRgbToHex(wet.albedo) } }),
          el("span", {}, linearRgbToHex(wet.albedo)),
        ),
      ),
      el("div", { class: "d-change" }, `${lumDrop}% linear luminance`),
      el("p", { class: "d-note" }, "Water fills microscopic pores, trapping light inside before it exits (Lekner & Dorf 1988)."),
    ),
    el("div", { class: "delta-card" },
      el("div", { class: "d-label" }, "Roughness (glossier reflection)"),
      el("div", { class: "d-vals" },
        el("span", {}, fmt(dry.roughness, 3)),
        el("span", { class: "d-arrow" }, "→"),
        el("span", {}, fmt(wet.roughness, 3)),
      ),
      el("div", { class: "d-change" }, `${roughDrop}% roughness`),
      el("p", { class: "d-note" }, "The water film bridges surface valleys so overhead window light sharpens into a mirror streak."),
    ),
    el("div", { class: "delta-card" },
      el("div", { class: "d-label" }, "Grip & slip stopping distance (1.4 m/s)"),
      el("div", { class: "d-vals" },
        el("span", {}, `μs ${fmt(dry.friction, 2)}`),
        el("span", { class: "d-arrow" }, "→"),
        el("span", {}, `μs ${fmt(wet.friction, 2)}`),
      ),
      el("div", { class: "d-change" }, `${fricDrop}% friction · ${dryStop && wetStop ? `${(wetStop / dryStop).toFixed(2)}× longer slide` : ""}`),
      el("div", { class: "slip-bars" },
        el("div", { class: "slip-row" },
          el("span", {}, "Dry"),
          el("div", { class: "slip-track" }, el("div", { class: "slip-fill", style: { width: `${Math.round(((dryStop || 0) / maxStop) * 100)}%`, background: "#2d648c" } })),
          el("strong", {}, dryStop ? `${(dryStop * 100).toFixed(0)} cm` : "–"),
        ),
        el("div", { class: "slip-row" },
          el("span", {}, "Wet"),
          el("div", { class: "slip-track" }, el("div", { class: "slip-fill", style: { width: `${Math.round(((wetStop || 0) / maxStop) * 100)}%`, background: "#9a5b25" } })),
          el("strong", {}, wetStop ? `${(wetStop * 100).toFixed(0)} cm` : "–"),
        ),
      ),
    ),
    el("div", { class: "delta-card" },
      el("div", { class: "d-label" }, "Finish & water-film clearcoat"),
      el("div", { class: "d-vals" },
        el("span", {}, `coat ${fmt(dry.clearcoat, 2)}`),
        el("span", { class: "d-arrow" }, "→"),
        el("span", {}, `coat ${fmt(wet.clearcoat, 2)}`),
      ),
      el("div", { class: "d-change" }, coatSummary),
      el("p", { class: "d-note" }, formatClearcoatNote(dry, wet, finish)),
    ),
  );
}
