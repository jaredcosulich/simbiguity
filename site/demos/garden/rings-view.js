// rings-view.js — renders the "Cut the trunk" end-grain disc, sawn plank
// texture (both baked in Rust via simbiguity-texture), increment-core strips,
// ring-width / cross-dating chart, and dendrochronology readouts.

const DISC_TEX_SIZE = 384;
const PLANK_TEX_SIZE = 384;

/**
 * Draws the Rust-baked `end_grain_from_rings` RGBA8 buffer onto `canvas` and
 * overlays crisp dendrochronology decade ticks, drought-band arc highlight,
 * pith marker, and a physical cm scale bar.
 */
export function drawEndGrainCanvas(canvas, rgba, size, data) {
  if (!canvas || !rgba) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);

  const off = document.createElement("canvas");
  off.width = size;
  off.height = size;
  off.getContext("2d").putImageData(new ImageData(rgba, size, size), 0, 0);
  ctx.drawImage(off, 0, 0, w, h);

  const cx = w * 0.5;
  const cy = h * 0.5;
  const woodR = w * 0.425;

  // Drought decade annulus highlight (subtle dashed boundary rings + callout).
  if (data.droughtSeverity > 0.05 && data.droughtEnd > data.droughtStart) {
    const r0 = data.droughtR0 * woodR;
    const r1 = data.droughtR1 * woodR;
    const rMid = (r0 + r1) * 0.5;
    ctx.save();
    ctx.strokeStyle = "rgba(181, 69, 27, 0.85)";
    ctx.lineWidth = 1.6;
    ctx.setLineDash([4, 3]);
    ctx.beginPath();
    ctx.arc(cx, cy, r0, -0.35, 0.65);
    ctx.stroke();
    ctx.beginPath();
    ctx.arc(cx, cy, r1, -0.35, 0.65);
    ctx.stroke();
    ctx.setLineDash([]);

    // Callout leader pointing to the narrow drought band.
    const ang = -0.18;
    const ax = cx + Math.cos(ang) * rMid;
    const ay = cy + Math.sin(ang) * rMid;
    const lx = w - 12;
    const ly = Math.max(26, ay - 22);
    ctx.strokeStyle = "#b5451b";
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.moveTo(ax, ay);
    ctx.lineTo(lx - 96, ly);
    ctx.lineTo(lx - 8, ly);
    ctx.stroke();
    ctx.fillStyle = "#b5451b";
    ctx.beginPath();
    ctx.arc(ax, ay, 3.2, 0, Math.PI * 2);
    ctx.fill();

    ctx.fillStyle = "rgba(255, 252, 247, 0.92)";
    ctx.strokeStyle = "#d8b4a4";
    ctx.lineWidth = 1;
    const label = `Drought yrs ${data.droughtStart + 1}–${data.droughtEnd}`;
    ctx.font = "600 11px system-ui, sans-serif";
    const tw = ctx.measureText(label).width;
    const bx = lx - tw - 14;
    const by = ly - 22;
    ctx.fillRect(bx, by, tw + 10, 18);
    ctx.strokeRect(bx, by, tw + 10, 18);
    ctx.fillStyle = "#8c2d0c";
    ctx.fillText(label, bx + 5, by + 13);
    ctx.restore();
  }

  // Plank saw-cut guide line (shows where the radial plank is sawn from).
  ctx.save();
  ctx.strokeStyle = "rgba(26, 29, 36, 0.45)";
  ctx.lineWidth = 1.25;
  ctx.setLineDash([5, 4]);
  ctx.beginPath();
  ctx.moveTo(cx, cy);
  ctx.lineTo(cx + woodR, cy);
  ctx.stroke();
  ctx.setLineDash([]);

  // Pith label and physical cm scale bar at bottom-left.
  ctx.fillStyle = "rgba(26, 29, 36, 0.78)";
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.fillText("Pith (yr 1)", cx - 26, cy - 8);

  const radiusCm = data.totalRadiusMm / 10;
  const barCm = radiusCm >= 25 ? 10 : 5;
  const barPx = (barCm / Math.max(radiusCm, 1)) * woodR;
  const sx = 14;
  const sy = h - 16;
  ctx.strokeStyle = "#1a1d24";
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.moveTo(sx, sy);
  ctx.lineTo(sx + barPx, sy);
  ctx.moveTo(sx, sy - 4);
  ctx.lineTo(sx, sy + 4);
  ctx.moveTo(sx + barPx, sy - 4);
  ctx.lineTo(sx + barPx, sy + 4);
  ctx.stroke();
  ctx.fillStyle = "#1a1d24";
  ctx.fillText(`${barCm} cm`, sx + 4, sy - 6);
  ctx.restore();
}

/**
 * Draws the Rust-baked `wood_from_rings` RGBA8 buffer onto `canvas` so the
 * grain flows horizontally along the plank and annual rings progress from
 * pith (top) to bark (bottom), marking the drought band along the right edge.
 */
export function drawPlankCanvas(canvas, rgba, size, data) {
  if (!canvas || !rgba) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);

  const off = document.createElement("canvas");
  off.width = size;
  off.height = size;
  off.getContext("2d").putImageData(new ImageData(rgba, size, size), 0, 0);
  ctx.drawImage(off, 0, 0, w, h);

  // Subtle plank edge bevel.
  ctx.save();
  ctx.strokeStyle = "rgba(38, 22, 10, 0.45)";
  ctx.lineWidth = 2;
  ctx.strokeRect(1, 1, w - 2, h - 2);

  // Drought-decade bracket along the plank width (v axis).
  if (data.droughtSeverity > 0.05 && data.droughtEnd > data.droughtStart) {
    const y0 = data.droughtR0 * h;
    const y1 = Math.max(y0 + 5, data.droughtR1 * h);
    ctx.fillStyle = "rgba(181, 69, 27, 0.22)";
    ctx.fillRect(0, y0, w, y1 - y0);
    ctx.strokeStyle = "#b5451b";
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.moveTo(w - 14, y0);
    ctx.lineTo(w - 6, y0);
    ctx.lineTo(w - 6, y1);
    ctx.lineTo(w - 14, y1);
    ctx.stroke();

    const label = `Drought yrs ${data.droughtStart + 1}–${data.droughtEnd} (tight rings)`;
    ctx.font = "600 11px system-ui, sans-serif";
    const tw = ctx.measureText(label).width;
    const lx = w - tw - 24;
    const ly = Math.min(h - 22, Math.max(6, (y0 + y1) * 0.5 - 9));
    ctx.fillStyle = "rgba(255, 252, 247, 0.92)";
    ctx.fillRect(lx, ly, tw + 10, 18);
    ctx.strokeStyle = "#d8b4a4";
    ctx.lineWidth = 1;
    ctx.strokeRect(lx, ly, tw + 10, 18);
    ctx.fillStyle = "#8c2d0c";
    ctx.fillText(label, lx + 5, ly + 13);
  }

  // Pith / bark axis labels.
  ctx.fillStyle = "rgba(255, 252, 247, 0.88)";
  ctx.fillRect(8, 6, 82, 17);
  ctx.fillRect(8, h - 23, 92, 17);
  ctx.fillStyle = "#1a1d24";
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.fillText("Pith (yr 1)", 13, 18);
  ctx.fillText(`Bark (yr ${data.years})`, 13, h - 11);
  ctx.restore();
}

/**
 * Draws two dendrochronology increment-core strips aligned at the recovered
 * cross-dating offset so the user sees narrow drought rings line up visually.
 */
export function drawCrossDateCores(canvas, data) {
  if (!canvas || !data) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#faf9f5";
  ctx.fillRect(0, 0, w, h);

  const padL = 10;
  const padR = 10;
  const innerW = w - padL - padR;
  const n = data.years;
  const colW = innerW / Math.max(n, 1);

  const drawCoreStrip = (yTop, stripH, widths, latewood, startYear, earlyHex, lateHex, label) => {
    ctx.fillStyle = "#1a1d24";
    ctx.font = "600 11px system-ui, sans-serif";
    ctx.fillText(label, padL, yTop - 5);

    const xStart = padL + startYear * colW;
    const stripW = widths.length * colW;
    ctx.fillStyle = earlyHex;
    ctx.fillRect(xStart, yTop, stripW, stripH);

    // Draw each annual ring scaled by standardised width contrast so narrow
    // drought years stand out as dense dark bands.
    for (let i = 0; i < widths.length; i++) {
      const x0 = padL + (startYear + i) * colW;
      const lw = latewood[i] ?? 0.35;
      const lwW = Math.max(1.2, colW * (0.28 + 0.55 * lw));
      ctx.fillStyle = lateHex;
      ctx.fillRect(x0 + colW - lwW, yTop, lwW, stripH);
    }

    ctx.strokeStyle = "rgba(44, 30, 18, 0.55)";
    ctx.lineWidth = 1;
    ctx.strokeRect(xStart, yTop, stripW, stripH);
  };

  // Highlight shared drought decade cleanly over each increment core bar.
  if (data.droughtSeverity > 0.05 && data.droughtEnd > data.droughtStart) {
    const dx0 = padL + data.droughtStart * colW;
    const dx1 = padL + data.droughtEnd * colW;
    ctx.fillStyle = "rgba(181, 69, 27, 0.14)";
    ctx.fillRect(dx0, 22, dx1 - dx0, 34);
    ctx.fillRect(dx0, 72, dx1 - dx0, 34);
    ctx.strokeStyle = "rgba(181, 69, 27, 0.75)";
    ctx.lineWidth = 1.25;
    ctx.strokeRect(dx0, 22, dx1 - dx0, 34);
    ctx.strokeRect(dx0, 72, dx1 - dx0, 34);
  }

  drawCoreStrip(
    24,
    30,
    data.widthsMm,
    data.latewood,
    0,
    "#d8a86e",
    "#6b3d1a",
    `Tree A — Master ${data.speciesName} (yrs 1–${data.years})`,
  );

  const alignedStart = Math.max(0, Math.min(n - 1, data.recoveredOffset));
  drawCoreStrip(
    74,
    30,
    data.widthsBMm,
    data.latewoodB,
    alignedStart,
    "#e3c38a",
    "#875022",
    `Tree B — Valley ${data.companionName} core (${data.sampleLen} yrs, matched at +${data.recoveredOffset} yr, r = ${data.correlation.toFixed(2)})`,
  );
}

/**
 * Draws either the annual ring-width series (End grain / Plank views) or the
 * overlaid standardised ring-width indices of both valley trees (Cross-dating).
 */
export function drawChronologyChart(canvas, data, mode) {
  if (!canvas || !data) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, w, h);

  const padL = 42;
  const padR = 14;
  const padT = 16;
  const padB = 26;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;
  const n = data.years;
  const xOf = (yr) => padL + (yr / Math.max(n - 1, 1)) * plotW;

  // Drought decade background band.
  if (data.droughtSeverity > 0.05 && data.droughtEnd > data.droughtStart) {
    const x0 = xOf(data.droughtStart);
    const x1 = xOf(Math.min(n - 1, data.droughtEnd - 1));
    ctx.fillStyle = "rgba(181, 69, 27, 0.12)";
    ctx.fillRect(x0, padT, Math.max(4, x1 - x0), plotH);
  }

  // Axes & grid lines.
  const isCross = mode === "cross-date";
  const maxY = isCross
    ? 1.9
    : Math.max(5.5, Math.ceil(Math.max(...data.widthsMm, 4.0) * 1.1));
  const yOf = (val) => padT + plotH * (1 - Math.max(0, Math.min(maxY, val)) / maxY);

  ctx.strokeStyle = "#ece8df";
  ctx.lineWidth = 1;
  const ticks = isCross ? [0.0, 0.5, 1.0, 1.5] : [0, 2, 4, 6];
  ctx.font = "11px system-ui, sans-serif";
  ctx.fillStyle = "#586070";
  for (const t of ticks) {
    if (t > maxY) continue;
    const py = yOf(t);
    ctx.beginPath();
    ctx.moveTo(padL, py);
    ctx.lineTo(w - padR, py);
    ctx.stroke();
    ctx.fillText(isCross ? t.toFixed(1) : `${t} mm`, 4, py + 4);
  }

  // Decade ticks along X axis.
  for (let yr = 0; yr <= n; yr += 20) {
    const px = xOf(Math.min(n - 1, yr));
    ctx.fillText(String(yr === 0 ? 1 : yr), px - 6, h - 7);
  }

  if (!isCross) {
    // Raw ring widths (mm) showing both age trend and drought drop.
    const barW = Math.max(2, plotW / n - 1);
    for (let i = 0; i < n; i++) {
      const inDrought =
        data.droughtSeverity > 0.05 && i >= data.droughtStart && i < data.droughtEnd;
      const px = xOf(i) - barW * 0.5;
      const py = yOf(data.widthsMm[i]);
      ctx.fillStyle = inDrought ? "#b5451b" : "#2c6e49";
      ctx.fillRect(px, py, barW, padT + plotH - py);
    }
  } else {
    // Reference index = 1.0 line.
    ctx.strokeStyle = "#c8c2b6";
    ctx.setLineDash([4, 3]);
    ctx.beginPath();
    ctx.moveTo(padL, yOf(1.0));
    ctx.lineTo(w - padR, yOf(1.0));
    ctx.stroke();
    ctx.setLineDash([]);

    // Tree A standardised master chronology.
    ctx.strokeStyle = "#2c6e49";
    ctx.lineWidth = 2;
    ctx.beginPath();
    for (let i = 0; i < data.stdA.length; i++) {
      const px = xOf(i);
      const py = yOf(data.stdA[i]);
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.stroke();

    // Tree B standardised sample aligned at recovered offset.
    ctx.strokeStyle = "#b5451b";
    ctx.lineWidth = 2;
    ctx.beginPath();
    for (let j = 0; j < data.stdB.length; j++) {
      const yr = data.recoveredOffset + j;
      if (yr < 0 || yr >= n) continue;
      const px = xOf(yr);
      const py = yOf(data.stdB[j]);
      if (j === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.stroke();
  }
}

/** Populates the dendrochronology readout sidebar from Rust JSON. */
export function writeRingsReadouts(doc, data) {
  const set = (id, text) => {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  };
  set("tr-species", `${data.speciesName} (${data.years} rings)`);
  set("tr-radius", `${(data.totalRadiusMm / 10).toFixed(1)} cm (Ø ${(data.totalRadiusMm / 5).toFixed(1)} cm)`);
  set("tr-mean", `${data.meanWidthMm.toFixed(2)} mm/yr`);
  set(
    "tr-drought",
    data.droughtSeverity > 0.05
      ? `${data.droughtMeanMm.toFixed(2)} mm vs ${data.normalMeanMm.toFixed(2)} mm (${data.droughtRatio.toFixed(2)}×)`
      : "No drought applied",
  );
  set(
    "tr-latewood",
    data.droughtSeverity > 0.05
      ? `${data.droughtLatewoodPct.toFixed(0)}% drought · ${data.normalLatewoodPct.toFixed(0)}% normal`
      : `${data.normalLatewoodPct.toFixed(0)}%`,
  );
  set(
    "tr-age-trend",
    `${data.year80Mm.toFixed(2)} / ${data.year10Mm.toFixed(2)} mm (${data.ageTrendRatio.toFixed(2)}×)`,
  );
  set("tr-companion", `${data.companionName} (${data.sampleLen}-yr core)`);
  set(
    "tr-offset",
    `+${data.recoveredOffset} yr (true +${data.trueOffset} yr · err ${data.offsetError} yr)`,
  );
  set("tr-corr", `r = ${data.correlation.toFixed(3)}`);
}

/**
 * Runs the Rust ring model + texture bakes and updates every Cut the Trunk
 * canvas and readout in the DOM.
 */
export function renderTrunkView(doc, sim, state) {
  const data = sim.computeRings({
    species: state.species,
    years: 100,
    droughtStart: state.droughtStart,
    droughtLen: 10,
    droughtSeverity: state.droughtSeverity,
    sampleOffset: state.sampleShift,
    seed: 42,
  });

  const endGrainPixels = sim.bakeEndGrain(DISC_TEX_SIZE);
  const plankPixels = sim.bakePlank(PLANK_TEX_SIZE);

  drawEndGrainCanvas(doc.getElementById("trunk-disc"), endGrainPixels, DISC_TEX_SIZE, data);
  drawPlankCanvas(doc.getElementById("trunk-plank"), plankPixels, PLANK_TEX_SIZE, data);
  drawCrossDateCores(doc.getElementById("cross-date-cores"), data);
  drawChronologyChart(doc.getElementById("rings-chart"), data, state.trunkView);
  writeRingsReadouts(doc, data);
  return data;
}
