// sound-sparkline.js — 6-bar mini SVG showing octave sound absorption (125 Hz–4 kHz).

import { svgEl } from "./dom.js";

/** Builds a compact 6-bar octave-band absorption sparkline SVG. */
export function soundSparkline(bands) {
  const svg = svgEl("svg", {
    viewBox: "0 0 78 24",
    role: "img",
    "aria-label": "Octave absorption 125 Hz to 4 kHz",
  });
  svg.append(svgEl("line", { x1: 0, y1: 23, x2: 78, y2: 23, stroke: "#d4d7de", "stroke-width": 1 }));
  if (!Array.isArray(bands)) return svg;
  const barW = 9;
  const gap = 4;
  bands.forEach((v, i) => {
    const h = Math.max(1.5, Math.min(1, v) * 21);
    svg.append(svgEl("rect", {
      x: i * (barW + gap) + 1,
      y: (23 - h).toFixed(1),
      width: barW,
      height: h.toFixed(1),
      rx: 1.5,
      fill: "#34668a",
    }));
  });
  return svg;
}
