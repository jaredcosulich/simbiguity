import { fitCanvas, heatColor } from "./draw-utils.js";

export function drawSlabCrossSection(canvas, data, rhoMm) {
  const { ctx, w, h } = fitCanvas(canvas);
  const padL = 42;
  const padR = 16;
  const padT = 30;
  const padB = 26;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;
  const xMin = -4;
  const xMax = 48;
  const zMax = 26;
  const sx = (x) => padL + ((x - xMin) / (xMax - xMin)) * plotW;
  const sz = (z) => padT + (z / zMax) * plotH;

  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#f4f2ec";
  ctx.fillRect(0, 0, w, padT);
  ctx.fillStyle = "#161b26";
  ctx.fillRect(padL, padT, plotW, plotH);

  // Banana sensitivity heatmap
  const { bananaNx: nx, bananaNz: nz } = data.summary;
  const cellW = plotW / nx;
  const cellH = plotH / nz;
  for (let iz = 0; iz < nz; iz++) {
    for (let ix = 0; ix < nx; ix++) {
      const val = data.banana[iz * nx + ix];
      if (val > 0.015) {
        ctx.fillStyle = heatColor(Math.pow(val, 0.55));
        ctx.fillRect(padL + ix * cellW, padT + iz * cellH, cellW + 0.8, cellH + 0.8);
      }
    }
  }

  // Wandering photon paths (clipped to slab box)
  ctx.save();
  ctx.beginPath();
  ctx.rect(padL, padT, plotW, plotH);
  ctx.clip();
  ctx.lineWidth = 1.0;
  for (const tr of data.traces) {
    const pts = tr.points;
    if (pts.length < 4) continue;
    ctx.strokeStyle =
      tr.outcome === "reflected"
        ? "rgba(254, 215, 138, 0.34)"
        : "rgba(148, 163, 184, 0.16)";
    ctx.beginPath();
    ctx.moveTo(sx(pts[0]), sz(pts[1]));
    for (let i = 2; i < pts.length; i += 2) {
      ctx.lineTo(sx(pts[i]), sz(pts[i + 1]));
    }
    ctx.stroke();
  }
  ctx.restore();

  // Depth ticks
  ctx.strokeStyle = "rgba(255,255,255,0.12)";
  ctx.fillStyle = "#5b6170";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "right";
  for (const z of [0, 5, 10, 15, 20, 25]) {
    const y = sz(z);
    ctx.beginPath();
    ctx.moveTo(padL, y);
    ctx.lineTo(padL + plotW, y);
    ctx.stroke();
    ctx.fillText(`${z}`, padL - 6, y + 4);
  }
  ctx.save();
  ctx.translate(12, padT + plotH / 2);
  ctx.rotate(-Math.PI / 2);
  ctx.textAlign = "center";
  ctx.fillText("Depth z (mm)", 0, 0);
  ctx.restore();

  // Horizontal distance ticks
  ctx.textAlign = "center";
  for (const x of [0, 10, 20, 30, 40]) {
    const px = sx(x);
    ctx.fillText(`${x} mm`, px, h - 8);
  }

  // Source (0, 0) and Detector (rho, 0) markers
  const sX = sx(0);
  const dX = sx(rhoMm);
  ctx.fillStyle = "#ef4444";
  ctx.beginPath();
  ctx.moveTo(sX, padT);
  ctx.lineTo(sX - 6, padT - 12);
  ctx.lineTo(sX + 6, padT - 12);
  ctx.closePath();
  ctx.fill();
  ctx.font = "bold 11px system-ui, sans-serif";
  ctx.fillText("Source", sX, padT - 15);

  ctx.fillStyle = "#0ea5e9";
  ctx.fillRect(dX - 6, padT - 10, 12, 10);
  ctx.fillText(`Detector (${rhoMm.toFixed(0)} mm)`, dX, padT - 15);
}

export function drawReflectanceCurve(canvas, data, rhoMm) {
  const { ctx, w, h } = fitCanvas(canvas);
  const padL = 56;
  const padR = 16;
  const padT = 18;
  const padB = 34;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;

  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#faf9f6";
  ctx.fillRect(padL, padT, plotW, plotH);

  const minLog = -7;
  const maxLog = -1;
  const rMax = 40;
  const sx = (r) => padL + (r / rMax) * plotW;
  const sy = (val) => {
    const lg = Math.log10(Math.max(1e-8, val));
    const t = (lg - minLog) / (maxLog - minLog);
    return padT + (1 - Math.max(0, Math.min(1, t))) * plotH;
  };

  // Grid lines
  ctx.strokeStyle = "#e6e4dc";
  ctx.lineWidth = 1;
  ctx.fillStyle = "#5b6170";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "right";
  for (let exp = minLog; exp <= maxLog; exp += 1) {
    const y = sy(Math.pow(10, exp));
    ctx.beginPath();
    ctx.moveTo(padL, y);
    ctx.lineTo(padL + plotW, y);
    ctx.stroke();
    ctx.fillText(`1e${exp}`, padL - 6, y + 4);
  }
  ctx.textAlign = "center";
  for (const r of [0, 10, 20, 30, 40]) {
    const x = sx(r);
    ctx.beginPath();
    ctx.moveTo(x, padT);
    ctx.lineTo(x, padT + plotH);
    ctx.stroke();
    ctx.fillText(`${r} mm`, x, h - 12);
  }

  // Current rho vertical marker
  const rx = sx(Math.min(rMax, rhoMm));
  ctx.save();
  ctx.setLineDash([4, 4]);
  ctx.strokeStyle = "#0ea5e9";
  ctx.lineWidth = 1.4;
  ctx.beginPath();
  ctx.moveTo(rx, padT);
  ctx.lineTo(rx, padT + plotH);
  ctx.stroke();
  ctx.restore();

  // Diffusion analytic curve
  ctx.strokeStyle = "#b91c1c";
  ctx.lineWidth = 2.2;
  ctx.beginPath();
  let started = false;
  for (const pt of data.radial) {
    if (pt.rhoMm < 2.0 || pt.diffusion <= 0) continue;
    const x = sx(pt.rhoMm);
    const y = sy(pt.diffusion);
    if (!started) {
      ctx.moveTo(x, y);
      started = true;
    } else {
      ctx.lineTo(x, y);
    }
  }
  ctx.stroke();

  // Monte Carlo ground truth dots
  ctx.fillStyle = "#0f766e";
  for (const pt of data.radial) {
    if (pt.rhoMm < 2.0 || pt.monteCarlo <= 1e-8) continue;
    ctx.beginPath();
    ctx.arc(sx(pt.rhoMm), sy(pt.monteCarlo), 3.1, 0, Math.PI * 2);
    ctx.fill();
  }

  ctx.strokeStyle = "#c9c6bd";
  ctx.strokeRect(padL, padT, plotW, plotH);
}
