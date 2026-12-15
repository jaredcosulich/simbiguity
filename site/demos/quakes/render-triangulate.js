// Canvas 2D renderer for Scene 2: three-station S-P epicentre triangulation.

const STATION_LABELS = ["STA-A", "STA-B", "STA-C"];
const STATION_COLORS = ["#38bdf8", "#a78bfa", "#34d399"];

/** Computes map and seismogram layout rectangles for the triangulation scene. */
export function triangulateLayout(w, h) {
  const pad = 16;
  const mapSize = Math.min(h - pad * 2, Math.floor(w * 0.54) - pad);
  return {
    mapX: pad,
    mapY: Math.floor((h - mapSize) / 2),
    mapSize,
    extentKm: 100,
    seismoX: pad + mapSize + 18,
    seismoY: pad,
    seismoW: w - (pad + mapSize + 18) - pad,
    seismoH: h - pad * 2,
  };
}

/** Converts `(xKm, yKm)` in `[-100, 100]` to pixel coords inside the triangulate map. */
export function kmToMapPx(xKm, yKm, layout) {
  const nx = (xKm + layout.extentKm) / (2 * layout.extentKm);
  const ny = 1 - (yKm + layout.extentKm) / (2 * layout.extentKm);
  return {
    px: layout.mapX + nx * layout.mapSize,
    py: layout.mapY + ny * layout.mapSize,
  };
}

/** Converts pixel coords `(px, py)` inside the triangulate map to `(xKm, yKm)` or `null`. */
export function mapPxToKm(px, py, layout) {
  if (
    px < layout.mapX ||
    px > layout.mapX + layout.mapSize ||
    py < layout.mapY ||
    py > layout.mapY + layout.mapSize
  ) {
    return null;
  }
  const nx = (px - layout.mapX) / layout.mapSize;
  const ny = (py - layout.mapY) / layout.mapSize;
  return {
    xKm: (nx * 2 - 1) * layout.extentKm,
    yKm: ((1 - ny) * 2 - 1) * layout.extentKm,
  };
}

function drawTriangulateMap(ctx, layout, snap) {
  const r = snap.readouts;
  const stCount = snap.stationsCount;
  const st = snap.stations;

  ctx.fillStyle = "#0e1726";
  ctx.fillRect(layout.mapX, layout.mapY, layout.mapSize, layout.mapSize);

  ctx.save();
  ctx.beginPath();
  ctx.rect(layout.mapX, layout.mapY, layout.mapSize, layout.mapSize);
  ctx.clip();

  ctx.strokeStyle = "#1e293b";
  ctx.lineWidth = 1;
  for (let km = -100; km <= 100; km += 25) {
    const p1 = kmToMapPx(km, -100, layout);
    const p2 = kmToMapPx(km, 100, layout);
    ctx.beginPath();
    ctx.moveTo(p1.px, p1.py);
    ctx.lineTo(p2.px, p2.py);
    ctx.stroke();
    const h1 = kmToMapPx(-100, km, layout);
    const h2 = kmToMapPx(100, km, layout);
    ctx.beginPath();
    ctx.moveTo(h1.px, h1.py);
    ctx.lineTo(h2.px, h2.py);
    ctx.stroke();
  }

  const pxPerKm = layout.mapSize / (2 * layout.extentKm);
  const epiPx = kmToMapPx(r.trueX, r.trueY, layout);

  const rP = r.timeS * r.vpKmS * pxPerKm;
  const rS = r.timeS * r.vsKmS * pxPerKm;
  if (rP > 0) {
    ctx.strokeStyle = "rgba(56, 189, 248, 0.72)";
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.arc(epiPx.px, epiPx.py, rP, 0, Math.PI * 2);
    ctx.stroke();
  }
  if (rS > 0) {
    ctx.strokeStyle = "rgba(249, 115, 22, 0.85)";
    ctx.lineWidth = 2.6;
    ctx.beginPath();
    ctx.arc(epiPx.px, epiPx.py, rS, 0, Math.PI * 2);
    ctx.stroke();
  }

  for (let i = 0; i < stCount; i++) {
    const spPx = kmToMapPx(st[i * 10], st[i * 10 + 1], layout);
    const arrivedS = r.timeS >= st[i * 10 + 4];
    ctx.save();
    ctx.strokeStyle = STATION_COLORS[i % STATION_COLORS.length];
    ctx.globalAlpha = arrivedS ? 0.78 : 0.24;
    ctx.lineWidth = arrivedS ? 1.8 : 1.1;
    ctx.setLineDash([5, 4]);
    ctx.beginPath();
    ctx.arc(spPx.px, spPx.py, st[i * 10 + 2] * pxPerKm, 0, Math.PI * 2);
    ctx.stroke();
    ctx.restore();
  }

  ctx.fillStyle = "#ef4444";
  ctx.beginPath();
  ctx.arc(epiPx.px, epiPx.py, 5.5, 0, Math.PI * 2);
  ctx.fill();

  if (Number.isFinite(r.estX) && Number.isFinite(r.estY)) {
    const estPx = kmToMapPx(r.estX, r.estY, layout);
    ctx.strokeStyle = "#22c55e";
    ctx.lineWidth = 2.2;
    ctx.beginPath();
    ctx.moveTo(estPx.px - 10, estPx.py);
    ctx.lineTo(estPx.px + 10, estPx.py);
    ctx.moveTo(estPx.px, estPx.py - 10);
    ctx.lineTo(estPx.px, estPx.py + 10);
    ctx.stroke();
    ctx.beginPath();
    ctx.arc(estPx.px, estPx.py, 7.5, 0, Math.PI * 2);
    ctx.stroke();
  }

  for (let i = 0; i < stCount; i++) {
    const sx = st[i * 10];
    const spPx = kmToMapPx(sx, st[i * 10 + 1], layout);
    const col = STATION_COLORS[i % STATION_COLORS.length];
    const jx = Math.min(4, st[i * 10 + 7] * 30) * Math.sin(r.timeS * 40 + i);

    ctx.fillStyle = col;
    ctx.strokeStyle = "#0f172a";
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.moveTo(spPx.px + jx, spPx.py - 8);
    ctx.lineTo(spPx.px + jx - 7, spPx.py + 6);
    ctx.lineTo(spPx.px + jx + 7, spPx.py + 6);
    ctx.closePath();
    ctx.fill();
    ctx.stroke();

    ctx.fillStyle = "#f8fafc";
    ctx.font = "600 11px system-ui, sans-serif";
    const placeLeft = sx > 48;
    ctx.textAlign = placeLeft ? "right" : "left";
    ctx.fillText(STATION_LABELS[i] ?? `S${i + 1}`, spPx.px + (placeLeft ? -11 : 10), spPx.py + 4);
  }
  ctx.restore();

  ctx.strokeStyle = "#334155";
  ctx.lineWidth = 1.5;
  ctx.strokeRect(layout.mapX, layout.mapY, layout.mapSize, layout.mapSize);
  ctx.fillStyle = "#94a3b8";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText(
    `200 × 200 km  |  t = ${r.timeS.toFixed(1)} s`,
    layout.mapX + 8,
    layout.mapY + layout.mapSize - 8,
  );
}

export function drawTriangulateSeismograms(ctx, layout, snap) {
  const r = snap.readouts;
  const stCount = snap.stationsCount;
  const st = snap.stations;
  const samples = snap.seismogramSamples;
  const seis = snap.seismograms;

  const gap = 10;
  const rowH = Math.floor((layout.seismoH - gap * (stCount - 1)) / Math.max(1, stCount));
  const winS = r.windowS || 60;

  for (let i = 0; i < stCount; i++) {
    const rx = layout.seismoX;
    const ry = layout.seismoY + i * (rowH + gap);
    const dist = st[i * 10 + 2];
    const pArr = st[i * 10 + 3];
    const sArr = st[i * 10 + 4];
    const sp = st[i * 10 + 5];
    const pgv = Math.max(st[i * 10 + 6], 1e-4);
    const col = STATION_COLORS[i % STATION_COLORS.length];

    ctx.fillStyle = "#111927";
    ctx.fillRect(rx, ry, layout.seismoW, rowH);
    ctx.strokeStyle = "#243247";
    ctx.lineWidth = 1;
    ctx.strokeRect(rx, ry, layout.seismoW, rowH);

    const midY = ry + rowH * 0.56;
    const xOfT = (t) => rx + 6 + (t / winS) * (layout.seismoW - 12);
    const pxP = xOfT(Math.min(winS, pArr));
    const pxS = xOfT(Math.min(winS, sArr));
    if (r.timeS >= pArr) {
      ctx.fillStyle = "rgba(249, 115, 22, 0.14)";
      ctx.fillRect(pxP, ry + 18, Math.max(0, Math.min(xOfT(r.timeS), pxS) - pxP), rowH - 22);
    }

    ctx.strokeStyle = "#1e293b";
    ctx.beginPath();
    ctx.moveTo(rx + 6, midY);
    ctx.lineTo(rx + layout.seismoW - 6, midY);
    ctx.stroke();

    if (pArr <= winS) {
      ctx.strokeStyle = "#38bdf8";
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(pxP, ry + 18);
      ctx.lineTo(pxP, ry + rowH - 4);
      ctx.stroke();
    }
    if (sArr <= winS) {
      ctx.strokeStyle = "#f97316";
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(pxS, ry + 18);
      ctx.lineTo(pxS, ry + rowH - 4);
      ctx.stroke();
    }

    ctx.strokeStyle = col;
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    const scaleY = (rowH * 0.34) / pgv;
    const base = i * samples;
    for (let k = 0; k < samples; k++) {
      const t = (k / samples) * winS;
      if (t > r.timeS) break;
      const px = xOfT(t);
      const py = Math.max(ry + 20, Math.min(ry + rowH - 4, midY - seis[base + k] * scaleY));
      if (k === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.stroke();

    ctx.font = "600 11px system-ui, sans-serif";
    ctx.fillStyle = col;
    ctx.textAlign = "left";
    ctx.fillText(`${STATION_LABELS[i]}  d=${dist.toFixed(1)} km`, rx + 8, ry + 14);
    ctx.fillStyle = "#cbd5e1";
    ctx.textAlign = "right";
    ctx.fillText(`S−P = ${sp.toFixed(2)} s`, rx + layout.seismoW - 8, ry + 14);
  }
}

/** Renders the three-station epicentre triangulation map and stacked live seismograms. */
export function renderTriangulateScene(ctx, w, h, snap) {
  const layout = triangulateLayout(w, h);
  drawTriangulateMap(ctx, layout, snap);
  drawTriangulateSeismograms(ctx, layout, snap);
}
