// octave-chart.js — multi-series SVG chart comparing 6-band octave sound absorption.

import { OCTAVE_BANDS_HZ } from "../state.js";
import { SERIES_COLOURS } from "../format.js";
import { svgEl } from "./dom.js";

/** Renders an SVG line chart of octave-band absorption across compared materials. */
export function octaveChart(items) {
  const w = 680;
  const h = 210;
  const padL = 44;
  const padR = 24;
  const padT = 16;
  const padB = 30;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;

  let maxVal = 0.7;
  for (const m of items) {
    if (Array.isArray(m.sound.absorption)) {
      for (const v of m.sound.absorption) maxVal = Math.max(maxVal, v);
    }
  }
  const yMax = Math.min(1, Math.ceil(maxVal * 10) / 10 + 0.05);

  const svg = svgEl("svg", {
    class: "octave-chart",
    viewBox: `0 0 ${w} ${h}`,
    role: "img",
    "aria-label": "Sound absorption by octave band from 125 Hz to 4 kHz",
  });

  for (const frac of [0, 0.25, 0.5, 0.75, 1]) {
    const val = frac * yMax;
    const y = padT + plotH * (1 - frac);
    svg.append(svgEl("line", { x1: padL, y1: y.toFixed(1), x2: w - padR, y2: y.toFixed(1), stroke: "#e3e5eb", "stroke-width": 1 }));
    const label = svgEl("text", { x: padL - 7, y: (y + 4).toFixed(1), "text-anchor": "end", "font-size": 11, fill: "#5b6170" });
    label.textContent = val.toFixed(2);
    svg.append(label);
  }

  OCTAVE_BANDS_HZ.forEach((hz, i) => {
    const x = padL + (i / (OCTAVE_BANDS_HZ.length - 1)) * plotW;
    svg.append(svgEl("line", { x1: x.toFixed(1), y1: padT, x2: x.toFixed(1), y2: padT + plotH, stroke: "#f0f1f4", "stroke-width": 1 }));
    const txt = svgEl("text", { x: x.toFixed(1), y: h - 9, "text-anchor": "middle", "font-size": 11, fill: "#5b6170" });
    txt.textContent = hz >= 1000 ? `${hz / 1000} kHz` : `${hz} Hz`;
    svg.append(txt);
  });

  items.forEach((m, idx) => {
    const bands = m.sound.absorption;
    if (!Array.isArray(bands)) return;
    const colour = SERIES_COLOURS[idx % SERIES_COLOURS.length];
    const pts = bands.map((v, i) => {
      const x = padL + (i / (bands.length - 1)) * plotW;
      const y = padT + plotH * (1 - v / yMax);
      return [x, y, v];
    });
    const pathD = pts.map(([x, y], i) => `${i === 0 ? "M" : "L"}${x.toFixed(1)},${y.toFixed(1)}`).join(" ");
    svg.append(svgEl("path", { d: pathD, fill: "none", stroke: colour, "stroke-width": 2.75, "stroke-linejoin": "round" }));
    for (const [x, y, v] of pts) {
      svg.append(svgEl("circle", { cx: x.toFixed(1), cy: y.toFixed(1), r: 4, fill: colour, stroke: "#ffffff", "stroke-width": 1.5 }));
      const tag = svgEl("text", { x: x.toFixed(1), y: (y - 7).toFixed(1), "text-anchor": "middle", "font-size": 10, fill: colour, "font-weight": 600 });
      tag.textContent = v.toFixed(2);
      svg.append(tag);
    }
  });

  return svg;
}
