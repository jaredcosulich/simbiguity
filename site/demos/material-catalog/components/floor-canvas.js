// floor-canvas.js — sunlit perspective floor panel driven by live `surface()` outputs.

import { linearChannelToSrgbByte } from "../state.js";
import { fmt } from "../format.js";
import { el } from "./dom.js";

/** Paints a perspective sunlit floor panel driven by `surface` albedo, roughness, and clearcoat. */
export function drawFloorCanvas(canvas, surface, entry, isWet) {
  const dpr = Math.min(2, (typeof window !== "undefined" && window.devicePixelRatio) || 1);
  const w = 520;
  const h = 250;
  canvas.width = Math.round(w * dpr);
  canvas.height = Math.round(h * dpr);
  const ctx = canvas.getContext ? canvas.getContext("2d") : null;
  if (!ctx) return;
  ctx.scale(dpr, dpr);

  const [ar, ag, ab] = surface.albedo;
  const rByte = linearChannelToSrgbByte(ar);
  const gByte = linearChannelToSrgbByte(ag);
  const bByte = linearChannelToSrgbByte(ab);
  const rough = Math.max(0.04, Math.min(1, surface.roughness));
  const coat = Math.max(0, Math.min(1, surface.clearcoat || 0));

  const horizonY = Math.round(h * 0.27);
  const wallGrad = ctx.createLinearGradient(0, 0, 0, horizonY);
  wallGrad.addColorStop(0, "#d7d5ce");
  wallGrad.addColorStop(1, "#b8b4aa");
  ctx.fillStyle = wallGrad;
  ctx.fillRect(0, 0, w, horizonY);

  const winW = 148;
  const winX = (w - winW) / 2;
  const winGrad = ctx.createLinearGradient(0, 6, 0, horizonY - 4);
  winGrad.addColorStop(0, "#fffef7");
  winGrad.addColorStop(1, "#e8f2fb");
  ctx.fillStyle = winGrad;
  ctx.fillRect(winX, 6, winW, horizonY - 12);
  ctx.strokeStyle = "#8a857b";
  ctx.lineWidth = 3;
  ctx.strokeRect(winX, 6, winW, horizonY - 12);
  ctx.beginPath();
  ctx.moveTo(w / 2, 6);
  ctx.lineTo(w / 2, horizonY - 6);
  ctx.stroke();

  ctx.fillStyle = "#48443d";
  ctx.fillRect(0, horizonY - 3, w, 4);

  const floorGrad = ctx.createLinearGradient(0, horizonY, 0, h);
  floorGrad.addColorStop(0, `rgb(${Math.round(rByte * 0.72)}, ${Math.round(gByte * 0.72)}, ${Math.round(bByte * 0.72)})`);
  floorGrad.addColorStop(0.55, `rgb(${rByte}, ${gByte}, ${bByte})`);
  floorGrad.addColorStop(1, `rgb(${Math.round(rByte * 0.85)}, ${Math.round(gByte * 0.85)}, ${Math.round(bByte * 0.85)})`);
  ctx.fillStyle = floorGrad;
  ctx.fillRect(0, horizonY, w, h - horizonY);

  const isWood = entry.id.includes("oak") || entry.id.includes("pine") || entry.id.includes("walnut");
  ctx.save();
  ctx.beginPath();
  ctx.rect(0, horizonY, w, h - horizonY);
  ctx.clip();

  const strips = isWood ? 10 : 7;
  for (let i = 0; i < strips; i++) {
    const t0 = (i / strips) - 0.5;
    const t1 = ((i + 1) / strips) - 0.5;
    const topX0 = w * 0.5 + t0 * w * 0.65;
    const topX1 = w * 0.5 + t1 * w * 0.65;
    const botX0 = w * 0.5 + t0 * w * 1.65;
    const botX1 = w * 0.5 + t1 * w * 1.65;
    const tint = ((i * 37) % 5 - 2) * 0.035;
    ctx.fillStyle = tint >= 0 ? `rgba(255,255,255,${tint.toFixed(3)})` : `rgba(0,0,0,${(-tint).toFixed(3)})`;
    ctx.beginPath();
    ctx.moveTo(topX0, horizonY);
    ctx.lineTo(topX1, horizonY);
    ctx.lineTo(botX1, h);
    ctx.lineTo(botX0, h);
    ctx.closePath();
    ctx.fill();

    ctx.strokeStyle = "rgba(0,0,0,0.22)";
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(topX0, horizonY);
    ctx.lineTo(botX0, h);
    ctx.stroke();
  }

  const rows = isWood ? 4 : 6;
  for (let j = 1; j <= rows; j++) {
    const f = Math.pow(j / rows, 1.55);
    const y = horizonY + f * (h - horizonY);
    ctx.strokeStyle = isWood ? "rgba(0,0,0,0.14)" : "rgba(0,0,0,0.22)";
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(0, y);
    ctx.lineTo(w, y);
    ctx.stroke();
  }

  const spread = 85 + rough * 195;
  const specPeak = Math.min(0.82, 0.10 + Math.pow(1 - rough, 1.8) * 0.65 + coat * 0.18);
  const specGrad = ctx.createRadialGradient(w * 0.5, horizonY + 52, 8, w * 0.5, horizonY + 88, spread);
  specGrad.addColorStop(0, `rgba(255, 253, 245, ${specPeak.toFixed(3)})`);
  specGrad.addColorStop(0.45, `rgba(232, 242, 251, ${(specPeak * 0.45).toFixed(3)})`);
  specGrad.addColorStop(1, "rgba(232, 242, 251, 0)");
  ctx.fillStyle = specGrad;
  ctx.fillRect(0, horizonY, w, h - horizonY);

  const glossStrength = Math.max(0, 1 - rough * 1.45) + coat * 0.35;
  if (glossStrength > 0.08) {
    const streakGrad = ctx.createLinearGradient(0, horizonY, 0, h);
    const a0 = Math.min(0.68, glossStrength * 0.55);
    streakGrad.addColorStop(0, `rgba(255, 255, 250, ${a0.toFixed(3)})`);
    streakGrad.addColorStop(0.65, `rgba(236, 245, 255, ${(a0 * 0.42).toFixed(3)})`);
    streakGrad.addColorStop(1, "rgba(236, 245, 255, 0)");
    ctx.fillStyle = streakGrad;
    ctx.beginPath();
    ctx.moveTo(winX + 4, horizonY + 2);
    ctx.lineTo(winX + winW - 4, horizonY + 2);
    ctx.lineTo(winX + winW + 42, h);
    ctx.lineTo(winX - 42, h);
    ctx.closePath();
    ctx.fill();
  }

  if (isWet) {
    const filmGrad = ctx.createRadialGradient(w * 0.5, horizonY + 86, 12, w * 0.5, horizonY + 96, 165);
    filmGrad.addColorStop(0, `rgba(255, 255, 252, ${(0.20 + coat * 0.18).toFixed(3)})`);
    filmGrad.addColorStop(0.55, `rgba(220, 236, 250, ${(0.08 + coat * 0.08).toFixed(3)})`);
    filmGrad.addColorStop(1, "rgba(220, 236, 250, 0)");
    ctx.fillStyle = filmGrad;
    ctx.fillRect(0, horizonY, w, h - horizonY);
  }

  ctx.restore();
}

/** Builds a `<figure>` containing a painted floor canvas and its caption. */
export function floorPanel(surface, entry, captionTitle, ariaLabel, isWet) {
  const canvas = el("canvas", { "aria-label": ariaLabel });
  drawFloorCanvas(canvas, surface, entry, isWet);
  return el("figure", { class: "floor-panel", style: { margin: 0 } },
    canvas,
    el("figcaption", { class: "floor-caption" },
      el("strong", {}, captionTitle),
      el("span", {}, `r = ${fmt(surface.roughness, 2)} · μs = ${fmt(surface.friction, 2)}`),
    ),
  );
}
