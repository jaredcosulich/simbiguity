// Canvas 2D renderer for Scene 3: P/S wave propagation and Joyner-Boore attenuation.

const WAVE_LABELS = ["10 km", "40 km", "100 km", "200 km"];
const WAVE_COLORS = ["#ef4444", "#f97316", "#eab308", "#38bdf8"];

function drawWavesCrossSection(ctx, topX, topY, topW, topH, snap, nearPgv) {
  const r = snap.readouts;
  const st = snap.stations;
  const groundY = topY + topH - 44;

  ctx.fillStyle = "#101827";
  ctx.fillRect(topX, topY, topW, topH);
  ctx.strokeStyle = "#243247";
  ctx.strokeRect(topX, topY, topW, topH);

  ctx.fillStyle = "#1e293b";
  ctx.fillRect(topX + 1, groundY, topW - 2, topY + topH - groundY - 1);
  ctx.strokeStyle = "#475569";
  ctx.beginPath();
  ctx.moveTo(topX, groundY);
  ctx.lineTo(topX + topW, groundY);
  ctx.stroke();

  const maxKm = 225;
  const xOfKm = (km) => topX + 34 + (km / maxKm) * (topW - 58);

  const epiX = xOfKm(0);
  ctx.fillStyle = "#ef4444";
  ctx.beginPath();
  ctx.arc(epiX, groundY + 14, 7, 0, Math.PI * 2);
  ctx.fill();
  ctx.fillStyle = "#fecaca";
  ctx.font = "600 10px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText(`Mw ${r.magnitude.toFixed(1)}`, epiX, groundY - 8);

  const pKm = r.timeS * r.vpKmS;
  const sKm = r.timeS * r.vsKmS;
  if (pKm > 0 && pKm <= maxKm + 20) {
    const px = xOfKm(Math.min(maxKm, pKm));
    ctx.strokeStyle = "#38bdf8";
    ctx.lineWidth = 2.5;
    ctx.beginPath();
    ctx.moveTo(px, topY + 26);
    ctx.lineTo(px, topY + topH - 4);
    ctx.stroke();
    ctx.fillStyle = "#38bdf8";
    ctx.font = "700 11px system-ui, sans-serif";
    ctx.fillText(`P (${pKm.toFixed(0)} km)`, px, topY + 20);
  }
  if (sKm > 0 && sKm <= maxKm + 20) {
    const sx = xOfKm(Math.min(maxKm, sKm));
    ctx.strokeStyle = "#f97316";
    ctx.lineWidth = 3;
    ctx.beginPath();
    ctx.moveTo(sx, topY + 42);
    ctx.lineTo(sx, topY + topH - 4);
    ctx.stroke();
    ctx.fillStyle = "#fb923c";
    ctx.font = "700 11px system-ui, sans-serif";
    ctx.fillText(`S (${sKm.toFixed(0)} km)`, sx, topY + 36);
  }

  for (let i = 0; i < snap.stationsCount; i++) {
    const dist = st[i * 10 + 2];
    const pgv = st[i * 10 + 6];
    const amp = st[i * 10 + 7];
    const tx = xOfKm(dist);
    const col = WAVE_COLORS[i % WAVE_COLORS.length];
    const sway = Math.min(14, (amp / nearPgv) * 14) * Math.sin(r.timeS * 28 + i);
    const bW = 24;
    const bH = 54;

    ctx.save();
    ctx.fillStyle = "#334155";
    ctx.strokeStyle = col;
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(tx - bW / 2, groundY);
    ctx.lineTo(tx - bW / 2 + sway, groundY - bH);
    ctx.lineTo(tx + bW / 2 + sway, groundY - bH);
    ctx.lineTo(tx + bW / 2, groundY);
    ctx.closePath();
    ctx.fill();
    ctx.stroke();
    ctx.restore();

    ctx.fillStyle = "#f8fafc";
    ctx.font = "600 11px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(WAVE_LABELS[i] ?? `${dist} km`, tx, groundY + 16);
    ctx.fillStyle = col;
    ctx.font = "10px system-ui, sans-serif";
    ctx.fillText(`${(pgv * 100).toFixed(2)} cm/s`, tx, groundY + 30);
  }
}

function drawWavesSeismograms(ctx, topX, botY, leftW, botH, snap, nearPgv) {
  const r = snap.readouts;
  const stCount = snap.stationsCount;
  const st = snap.stations;
  const samples = snap.seismogramSamples;
  const seis = snap.seismograms;

  const gap = 6;
  const rowH = Math.floor((botH - gap * (stCount - 1)) / Math.max(1, stCount));
  const winS = r.windowS || 90;

  for (let i = 0; i < stCount; i++) {
    const rx = topX;
    const ry = botY + i * (rowH + gap);
    const pArr = st[i * 10 + 3];
    const sArr = st[i * 10 + 4];
    const col = WAVE_COLORS[i % WAVE_COLORS.length];

    ctx.fillStyle = "#111927";
    ctx.fillRect(rx, ry, leftW, rowH);
    ctx.strokeStyle = "#243247";
    ctx.strokeRect(rx, ry, leftW, rowH);

    const midY = ry + rowH * 0.54;
    const xOfT = (t) => rx + 54 + (t / winS) * (leftW - 62);

    ctx.strokeStyle = "#1e293b";
    ctx.beginPath();
    ctx.moveTo(rx + 54, midY);
    ctx.lineTo(rx + leftW - 6, midY);
    ctx.stroke();

    ctx.strokeStyle = "#38bdf8";
    ctx.beginPath();
    ctx.moveTo(xOfT(pArr), ry + 3);
    ctx.lineTo(xOfT(pArr), ry + rowH - 3);
    ctx.stroke();
    ctx.strokeStyle = "#f97316";
    ctx.beginPath();
    ctx.moveTo(xOfT(sArr), ry + 3);
    ctx.lineTo(xOfT(sArr), ry + rowH - 3);
    ctx.stroke();

    ctx.strokeStyle = col;
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    const scaleY = (rowH * 0.42) / nearPgv;
    const base = i * samples;
    for (let k = 0; k < samples; k++) {
      const t = (k / samples) * winS;
      if (t > r.timeS) break;
      const px = xOfT(t);
      const py = Math.max(ry + 3, Math.min(ry + rowH - 3, midY - seis[base + k] * scaleY));
      if (k === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.stroke();

    ctx.fillStyle = col;
    ctx.font = "600 11px system-ui, sans-serif";
    ctx.textAlign = "left";
    ctx.fillText(WAVE_LABELS[i], rx + 6, midY + 4);
  }
}

function drawJoynerBooreCurve(ctx, curveX, curveY, curveW, curveH, snap) {
  const r = snap.readouts;
  const st = snap.stations;

  ctx.fillStyle = "#111927";
  ctx.fillRect(curveX, curveY, curveW, curveH);
  ctx.strokeStyle = "#243247";
  ctx.strokeRect(curveX, curveY, curveW, curveH);

  ctx.fillStyle = "#e2e8f0";
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText("Joyner–Boore (1981) PGV attenuation", curveX, curveY - 4);

  const minLogPgv = -2;
  const maxLogPgv = 2.5;
  const xOfD = (d) => curveX + (d / 220) * curveW;
  const yOfPgvCm = (cm) => {
    const l = Math.log10(Math.max(cm, 1e-3));
    return curveY + curveH * (1 - (l - minLogPgv) / (maxLogPgv - minLogPgv));
  };

  ctx.strokeStyle = "#1e293b";
  ctx.fillStyle = "#94a3b8";
  ctx.font = "10px system-ui, sans-serif";
  for (const lv of [-1, 0, 1, 2]) {
    const py = yOfPgvCm(Math.pow(10, lv));
    ctx.beginPath();
    ctx.moveTo(curveX, py);
    ctx.lineTo(curveX + curveW, py);
    ctx.stroke();
    ctx.textAlign = "right";
    ctx.fillText(`${Math.pow(10, lv)}`, curveX - 5, py + 3);
  }
  for (const d of [0, 50, 100, 150, 200]) {
    ctx.textAlign = "center";
    ctx.fillText(`${d}`, xOfD(d), curveY + curveH + 14);
  }
  ctx.fillStyle = "#cbd5e1";
  ctx.fillText("Distance (km)  |  PGV (cm/s)", curveX + curveW / 2, curveY + curveH + 26);

  ctx.strokeStyle = "#fbbf24";
  ctx.lineWidth = 2;
  ctx.beginPath();
  for (let d = 2; d <= 220; d += 4) {
    const rad = Math.hypot(d, 4.0);
    const cm = Math.pow(10, -0.67 + 0.489 * r.magnitude - Math.log10(rad) - 0.00256 * rad);
    const py = Math.max(curveY + 2, Math.min(curveY + curveH - 2, yOfPgvCm(cm)));
    if (d === 2) ctx.moveTo(xOfD(d), py);
    else ctx.lineTo(xOfD(d), py);
  }
  ctx.stroke();

  for (let i = 0; i < snap.stationsCount; i++) {
    const px = xOfD(st[i * 10 + 2]);
    const py = Math.max(curveY + 3, Math.min(curveY + curveH - 3, yOfPgvCm(st[i * 10 + 6] * 100)));
    ctx.fillStyle = WAVE_COLORS[i % WAVE_COLORS.length];
    ctx.beginPath();
    ctx.arc(px, py, 4.5, 0, Math.PI * 2);
    ctx.fill();
  }
}

/** Renders the ground-shaking cross-section, shared-scale seismograms, and PGV curve. */
export function renderWavesScene(ctx, w, h, snap) {
  const topX = 16;
  const topY = 14;
  const topW = w - 32;
  const topH = Math.floor(h * 0.44);
  const nearPgv = Math.max(snap.stations[6] ?? 0.05, 1e-4);

  drawWavesCrossSection(ctx, topX, topY, topW, topH, snap, nearPgv);

  const botY = topY + topH + 16;
  const botH = h - botY - 14;
  const leftW = Math.floor(topW * 0.52);
  drawWavesSeismograms(ctx, topX, botY, leftW, botH, snap, nearPgv);

  const curveX = topX + leftW + 46;
  const curveY = botY + 14;
  const curveW = topX + topW - curveX - 6;
  const curveH = botH - 36;
  drawJoynerBooreCurve(ctx, curveX, curveY, curveW, curveH, snap);
}
