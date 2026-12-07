// Reflectance curves (0–1, 380–780 nm) as coloured lines in one SVG.

import { svgEl } from "./dom.js";
import { curveTop } from "../format.js";
import { polyline } from "../state.js";

/**
 * One SVG with a polyline per `{ values, colour, dash }`. `top` fixes the
 * scale (1 = full reflectance); by default it fits the lines. `className`
 * is the SVG's class ("" for none).
 */
export function curves(lines, top = curveTop(lines), className = "curves") {
  const svg = svgEl("svg", { viewBox: "0 0 400 100", preserveAspectRatio: "none" });
  if (className) svg.setAttribute("class", className);
  for (const { values, colour, dash } of lines) {
    const p = svgEl("polyline", {
      points: polyline(values, 400, 100, top),
      fill: "none",
      stroke: colour,
      "stroke-width": "2",
      "vector-effect": "non-scaling-stroke",
    });
    if (dash) p.setAttribute("stroke-dasharray", "6 4");
    svg.append(p);
  }
  return svg;
}
