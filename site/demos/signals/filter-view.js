// filter-view.js — View 1 renderer: 10 Hz rhythm + 50 Hz hum + noise trace & Welch PSD.

import {
  computeSymmetricRange,
  drawAxes,
  drawPolyline,
  drawSpectrum,
  linearTicks,
  prepCanvas,
} from "./charts.js";
import { filterInsightText, formatFilterStats } from "./readouts.js";

const byId = (id) => document.getElementById(id);

export function renderFilterView(res, state) {
  const { summary, clean, raw, filtered, psdFreqs, rawPsd, filteredPsd } = res;
  const stats = formatFilterStats(summary);
  byId("stat-filt-peak").textContent = stats.peak;
  byId("stat-filt-corr").textContent = stats.corr;
  byId("stat-hum-pwr").textContent = stats.humPower;
  byId("stat-alpha-pwr").textContent = stats.alphaPower;

  const canvas = byId("filter-trace-canvas");
  const { ctx, w, h } = prepCanvas(canvas);
  const pad = { left: 52, right: 24, top: 16, bottom: 38 };
  const maxAbs = computeSymmetricRange([raw, filtered], 1.4, 1.15);

  const xTicks = linearTicks(0, 1.0, 5, (v) => `${v.toFixed(2)} s`);
  const yTicks = linearTicks(-maxAbs, maxAbs, 5, (v) => v.toFixed(1));
  drawAxes(ctx, pad, w, h, "Time (s)", "Amplitude", xTicks, yTicks);
  drawPolyline(ctx, pad, w, h, raw, -maxAbs, maxAbs, "#ced4da", 1.3);
  drawPolyline(ctx, pad, w, h, clean, -maxAbs, maxAbs, "#2b8a3e", 1.5, [5, 4]);
  drawPolyline(ctx, pad, w, h, filtered, -maxAbs, maxAbs, "#1971c2", 2.2);

  drawSpectrum(
    byId("filter-psd-canvas"),
    psdFreqs,
    [
      { values: rawPsd, color: "#e8590c", width: 1.7 },
      { values: filteredPsd, color: "#1971c2", width: 2.3 },
    ],
    Math.min(80, summary.rateHz / 2),
    { freq: 50, label: "50 Hz mains", color: "#d9480f" },
  );

  byId("filter-insight").textContent = filterInsightText(summary, state);
}
