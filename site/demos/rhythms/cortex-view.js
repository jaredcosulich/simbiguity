// Cortex (Jansen–Rit) canvas renderers: EEG voltage trace + FFT power spectrum.

import { setupCanvas } from "./canvas-utils.js";

/** Draws the Jansen–Rit pyramidal EEG waveform v(t) = y₁ − y₂ in millivolts. */
export function drawEegTrace(canvas, snap) {
  const { ctx, w, h } = setupCanvas(canvas);
  ctx.fillStyle = "#fbfaf7";
  ctx.fillRect(0, 0, w, h);

  const pad = { l: 50, r: 14, t: 18, b: 30 };
  const pw = w - pad.l - pad.r;
  const ph = h - pad.t - pad.b;

  const trace = snap.trace || [];
  // Keep vertical span at least 7 mV so alpha-blocked flat traces look genuinely calm
  const mid = snap.vMeanMv || 0;
  const halfSpan = Math.max(3.5, (snap.peakToPeakMv || 0) * 0.62);
  const yMin = mid - halfSpan;
  const yMax = mid + halfSpan;

  ctx.strokeStyle = "#e7e5dd";
  ctx.lineWidth = 1;
  ctx.fillStyle = "#5b6170";
  ctx.font = "11px ui-monospace, SFMono-Regular, monospace";
  ctx.textAlign = "right";
  for (let k = 0; k <= 4; k++) {
    const val = yMin + (k / 4) * (yMax - yMin);
    const y = pad.t + (1 - k / 4) * ph;
    ctx.beginPath();
    ctx.moveTo(pad.l, y);
    ctx.lineTo(pad.l + pw, y);
    ctx.stroke();
    ctx.fillText(val.toFixed(1), pad.l - 6, y + 3.5);
  }

  // Show a 2.0-second EEG strip so individual ~10 Hz alpha cycles are clearly countable
  const windowTrace = trace.filter((pt) => pt.t <= 2.0);
  if (windowTrace.length > 1) {
    const tMax = windowTrace[windowTrace.length - 1].t || 2.0;
    ctx.strokeStyle = "#0f766e";
    ctx.lineWidth = 1.9;
    ctx.beginPath();
    for (let i = 0; i < windowTrace.length; i++) {
      const x = pad.l + (windowTrace[i].t / tMax) * pw;
      const y = pad.t + (1 - (windowTrace[i].v - yMin) / (yMax - yMin)) * ph;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
  }

  ctx.fillStyle = "#5b6170";
  ctx.textAlign = "left";
  ctx.fillText("0.0 s", pad.l, h - 10);
  ctx.textAlign = "right";
  ctx.fillText("2.0 s", pad.l + pw, h - 10);
  ctx.fillStyle = "#1b1f27";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText("Cortical column EEG v = y₁ − y₂ (mV)", pad.l + pw * 0.5, h - 10);
}

/** Draws the 0–40 Hz FFT power spectrum with shaded 8–12 Hz alpha band. */
export function drawSpectrumChart(canvas, snap) {
  const { ctx, w, h } = setupCanvas(canvas);
  ctx.fillStyle = "#fbfaf7";
  ctx.fillRect(0, 0, w, h);

  const pad = { l: 46, r: 16, t: 26, b: 30 };
  const pw = w - pad.l - pad.r;
  const ph = h - pad.t - pad.b;

  // Shaded 8–12 Hz alpha band
  const x8 = pad.l + (8 / 40) * pw;
  const x12 = pad.l + (12 / 40) * pw;
  ctx.fillStyle = "rgba(15, 118, 110, 0.12)";
  ctx.fillRect(x8, pad.t, x12 - x8, ph);
  ctx.fillStyle = "#0f766e";
  ctx.font = "600 10.5px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText("alpha (8–12 Hz)", (x8 + x12) * 0.5, pad.t - 8);

  // Frequency gridlines
  ctx.strokeStyle = "#e7e5dd";
  ctx.lineWidth = 1;
  ctx.fillStyle = "#5b6170";
  ctx.font = "11px ui-monospace, SFMono-Regular, monospace";
  ctx.textAlign = "center";
  for (const hz of [0, 10, 20, 30, 40]) {
    const x = pad.l + (hz / 40) * pw;
    ctx.beginPath();
    ctx.moveTo(x, pad.t);
    ctx.lineTo(x, pad.t + ph);
    ctx.stroke();
    ctx.fillText(`${hz} Hz`, x, h - 10);
  }

  const spec = (snap.spectrum || []).filter((b) => b.freqHz >= 0.5 && b.freqHz <= 40.0);
  const maxP = Math.max(0.25, ...spec.map((b) => b.power));

  if (spec.length > 1) {
    ctx.fillStyle = "rgba(29, 78, 216, 0.14)";
    ctx.strokeStyle = "#1d4ed8";
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(pad.l + (spec[0].freqHz / 40) * pw, pad.t + ph);
    for (const pt of spec) {
      const x = pad.l + (pt.freqHz / 40) * pw;
      const y = pad.t + (1 - pt.power / maxP) * ph;
      ctx.lineTo(x, y);
    }
    ctx.lineTo(pad.l + (spec[spec.length - 1].freqHz / 40) * pw, pad.t + ph);
    ctx.closePath();
    ctx.fill();

    ctx.beginPath();
    spec.forEach((pt, i) => {
      const x = pad.l + (pt.freqHz / 40) * pw;
      const y = pad.t + (1 - pt.power / maxP) * ph;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.stroke();
  }

  // Peak marker
  if (snap.peakToPeakMv >= 0.5 && snap.peakFreqHz <= 40) {
    const px = pad.l + (snap.peakFreqHz / 40) * pw;
    ctx.strokeStyle = "#b91c1c";
    ctx.lineWidth = 1.5;
    ctx.setLineDash([4, 3]);
    ctx.beginPath();
    ctx.moveTo(px, pad.t);
    ctx.lineTo(px, pad.t + ph);
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.fillStyle = "#b91c1c";
    ctx.font = "600 11px ui-monospace, SFMono-Regular, monospace";
    ctx.textAlign = snap.peakFreqHz > 28 ? "right" : "left";
    ctx.fillText(
      `peak ${snap.peakFreqHz.toFixed(1)} Hz`,
      px + (snap.peakFreqHz > 28 ? -6 : 6),
      pad.t + 28,
    );
  }
}
