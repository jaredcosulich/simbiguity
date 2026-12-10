// alias-view.js — View 2 renderer: Sampling & Nyquist aliasing trace + Welch spectrum.

import { drawAxes, drawPolyline, drawSpectrum, linearTicks, prepCanvas } from "./charts.js";
import { aliasBannerInfo, formatAliasStats } from "./readouts.js";

const byId = (id) => document.getElementById(id);

export function renderAliasView(res) {
  const { summary, denseTrue, denseGhost, dots, psdFreqs, psdPower } = res;
  const bannerInfo = aliasBannerInfo(summary);
  const banner = byId("alias-banner");
  banner.className = bannerInfo.className;
  banner.textContent = bannerInfo.text;

  const stats = formatAliasStats(summary);
  byId("stat-a-tone").textContent = stats.tone;
  byId("stat-a-nyq").textContent = stats.nyquist;
  byId("stat-a-alias").textContent = stats.alias;
  byId("stat-a-peak").textContent = stats.peak;

  const canvas = byId("alias-trace-canvas");
  const { ctx, w, h } = prepCanvas(canvas);
  const pad = { left: 52, right: 24, top: 16, bottom: 38 };
  const pw = w - pad.left - pad.right;
  const ph = h - pad.top - pad.bottom;

  const xTicks = linearTicks(0, 100, 5, (v) => `${v.toFixed(0)} ms`);
  const yTicks = linearTicks(-1.2, 1.2, 5, (v) => v.toFixed(1));
  drawAxes(ctx, pad, w, h, "Time (ms)", "Amplitude", xTicks, yTicks);
  drawPolyline(ctx, pad, w, h, denseTrue, -1.2, 1.2, "#adb5bd", 1.5);
  drawPolyline(
    ctx,
    pad,
    w,
    h,
    denseGhost,
    -1.2,
    1.2,
    bannerInfo.isAliased ? "#e03131" : "#2b8a3e",
    2.2,
  );

  ctx.fillStyle = "#1971c2";
  ctx.strokeStyle = "#ffffff";
  ctx.lineWidth = 1.5;
  for (const d of dots) {
    const px = pad.left + pw * (d.t / 0.1);
    const py = pad.top + ph * (1 - (d.y + 1.2) / 2.4);
    ctx.beginPath();
    ctx.arc(px, py, 4.2, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
  }

  drawSpectrum(
    byId("alias-psd-canvas"),
    psdFreqs,
    [{ values: psdPower, color: bannerInfo.isAliased ? "#e03131" : "#1971c2", width: 2.3 }],
    summary.nyquistHz,
    {
      freq: summary.aliasHz,
      label: `Peak ${summary.aliasHz.toFixed(0)} Hz`,
      color: bannerInfo.isAliased ? "#c92a2a" : "#2b8a3e",
    },
  );
}
