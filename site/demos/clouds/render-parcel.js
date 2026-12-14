import { drawGridBox, setupCanvas } from "./draw-utils.js";

const PAD = { l: 48, r: 50, t: 18, b: 36 };
const Z_MAX = 14000;
const T_MIN = -30;
const T_MAX = 42;
const SKEW_C = 44; // °C shift from bottom to top (classic skew-T tilt)

function skewLayout(w, h) {
  const pw = w - PAD.l - PAD.r;
  const ph = h - PAD.t - PAD.b;
  const zToY = (z) => PAD.t + ph * (1 - Math.min(Z_MAX, Math.max(0, z)) / Z_MAX);
  const tToX = (tempC, z) => {
    const zFrac = Math.min(1, Math.max(0, z / Z_MAX));
    const shifted = tempC + SKEW_C * zFrac;
    return PAD.l + ((shifted - T_MIN) / (T_MAX - T_MIN)) * pw;
  };
  const xToSurfaceT = (x) => T_MIN + ((x - PAD.l) / pw) * (T_MAX - T_MIN);
  return { pw, ph, zToY, tToX, xToSurfaceT };
}

export function hitTestSurfaceHandle(canvas, clientX, clientY, state) {
  const rect = canvas.getBoundingClientRect();
  const x = clientX - rect.left;
  const y = clientY - rect.top;
  const { tToX, zToY } = skewLayout(rect.width, rect.height);
  const baseY = zToY(0);
  if (Math.abs(y - baseY) > 28) return null;
  const tx = tToX(state.surfaceTempC, 0);
  const tdx = tToX(state.surfaceDewPointC, 0);
  const dt = Math.abs(x - tx);
  const dtd = Math.abs(x - tdx);
  if (Math.min(dt, dtd) > 24) return null;
  return dt <= dtd ? "temp" : "dew";
}

export function clientXToSurfaceTemp(canvas, clientX) {
  const rect = canvas.getBoundingClientRect();
  const x = clientX - rect.left;
  const { xToSurfaceT } = skewLayout(rect.width, rect.height);
  return xToSurfaceT(x);
}

function drawSkewGrid(ctx, layout) {
  const { pw, zToY, tToX } = layout;

  // Slanted isotherms every 10 °C
  ctx.font = "10px system-ui, sans-serif";
  for (let tc = -70; tc <= 40; tc += 10) {
    ctx.beginPath();
    ctx.moveTo(tToX(tc, 0), zToY(0));
    ctx.lineTo(tToX(tc, Z_MAX), zToY(Z_MAX));
    ctx.strokeStyle = tc === 0 ? "rgba(2,132,199,0.45)" : "#e5e3db";
    ctx.lineWidth = tc === 0 ? 1.4 : 0.9;
    ctx.stroke();
  }

  // Dry adiabat guide lines (9.77 K/km)
  ctx.strokeStyle = "rgba(180,83,9,0.16)";
  ctx.lineWidth = 0.9;
  ctx.setLineDash([4, 4]);
  for (let t0 = -10; t0 <= 45; t0 += 10) {
    ctx.beginPath();
    for (let z = 0; z <= Z_MAX; z += 1000) {
      const x = tToX(t0 - 0.00977 * z, z);
      const y = zToY(z);
      if (z === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
  }
  ctx.setLineDash([]);

  // Horizontal altitude grid every 2 km
  for (let z = 2000; z < Z_MAX; z += 2000) {
    const y = zToY(z);
    ctx.beginPath();
    ctx.moveTo(PAD.l, y);
    ctx.lineTo(PAD.l + pw, y);
    ctx.strokeStyle = "#eceae2";
    ctx.lineWidth = 0.8;
    ctx.stroke();
  }
}

function drawBuoyancyShading(ctx, prof, summary, layout) {
  const { zToY, tToX } = layout;
  if (prof.length < 2) return;
  for (let i = 0; i < prof.length - 1; i++) {
    const a = prof[i];
    const b = prof[i + 1];
    if (a.altitudeM > Z_MAX && b.altitudeM > Z_MAX) continue;
    const inCape =
      summary.lfcM != null &&
      summary.equilibriumLevelM != null &&
      a.altitudeM >= summary.lfcM - 120 &&
      b.altitudeM <= summary.equilibriumLevelM + 120 &&
      (a.buoyancyMS2 > 0 || b.buoyancyMS2 > 0);
    const inCin =
      summary.lfcM != null &&
      b.altitudeM <= summary.lfcM + 50 &&
      (a.buoyancyMS2 < -0.001 || b.buoyancyMS2 < -0.001);
    if (!inCape && !inCin) continue;
    ctx.beginPath();
    ctx.moveTo(tToX(a.envTempC, a.altitudeM), zToY(a.altitudeM));
    ctx.lineTo(tToX(b.envTempC, b.altitudeM), zToY(b.altitudeM));
    ctx.lineTo(tToX(b.parcelTempC, b.altitudeM), zToY(b.altitudeM));
    ctx.lineTo(tToX(a.parcelTempC, a.altitudeM), zToY(a.altitudeM));
    ctx.closePath();
    ctx.fillStyle = inCape ? "rgba(234, 88, 12, 0.22)" : "rgba(59, 130, 246, 0.16)";
    ctx.fill();
  }
}

function drawSoundingCurves(ctx, prof, summary, layout) {
  const { pw, zToY, tToX } = layout;

  // Environmental dew point curve (dashed teal)
  ctx.beginPath();
  prof.forEach((pt, idx) => {
    const x = tToX(pt.envDewPointC, pt.altitudeM);
    const y = zToY(pt.altitudeM);
    if (idx === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  });
  ctx.strokeStyle = "#0f766e";
  ctx.lineWidth = 1.8;
  ctx.setLineDash([5, 4]);
  ctx.stroke();
  ctx.setLineDash([]);

  // Environmental temperature curve (solid navy)
  ctx.beginPath();
  prof.forEach((pt, idx) => {
    const x = tToX(pt.envTempC, pt.altitudeM);
    const y = zToY(pt.altitudeM);
    if (idx === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  });
  ctx.strokeStyle = "#1e3a8a";
  ctx.lineWidth = 2.4;
  ctx.stroke();

  // Rising parcel curve: amber dry segment below LCL, crimson moist segment above LCL
  ctx.beginPath();
  let startedMoist = false;
  for (let i = 0; i < prof.length; i++) {
    const pt = prof[i];
    const x = tToX(pt.parcelTempC, pt.altitudeM);
    const y = zToY(pt.altitudeM);
    if (!pt.saturated) {
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    } else if (!startedMoist) {
      ctx.lineTo(x, y);
      ctx.strokeStyle = "#d97706";
      ctx.lineWidth = 2.6;
      ctx.stroke();
      ctx.beginPath();
      ctx.moveTo(x, y);
      startedMoist = true;
    } else {
      ctx.lineTo(x, y);
    }
  }
  ctx.strokeStyle = startedMoist ? "#ea580c" : "#d97706";
  ctx.lineWidth = 2.7;
  ctx.stroke();

  // LCL & EL horizontal level markers
  const drawLevel = (altM, label, color, alignRight = true) => {
    if (altM == null || altM < 0 || altM > Z_MAX) return;
    const y = zToY(altM);
    ctx.beginPath();
    ctx.moveTo(PAD.l, y);
    ctx.lineTo(PAD.l + pw, y);
    ctx.strokeStyle = color;
    ctx.lineWidth = 1.2;
    ctx.setLineDash([4, 3]);
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.fillStyle = color;
    ctx.font = "600 10.5px system-ui, sans-serif";
    ctx.textAlign = alignRight ? "right" : "left";
    const tx = alignRight ? PAD.l + pw - 6 : PAD.l + 6;
    ctx.fillText(label, tx, Math.max(PAD.t + 12, y - 4));
  };

  drawLevel(summary.lclM, `LCL ${Math.round(summary.lclM)} m`, "#0284c7", false);
  if (summary.equilibriumLevelM != null) {
    drawLevel(summary.equilibriumLevelM, `EL ${Math.round(summary.equilibriumLevelM)} m`, "#dc2626", true);
  }
}

function drawSkewAxesAndHandles(ctx, h, prof, state, layout) {
  const { pw, zToY, tToX } = layout;

  // Left axis: altitude (km), Right axis: approximate pressure (hPa)
  ctx.fillStyle = "#5b6170";
  ctx.font = "10.5px system-ui, sans-serif";
  for (let z = 0; z <= Z_MAX; z += 2000) {
    const y = zToY(z);
    ctx.textAlign = "right";
    ctx.fillText(`${z / 1000} km`, PAD.l - 6, y + 3.5);
    const nearest = prof.reduce(
      (best, pt) => (Math.abs(pt.altitudeM - z) < Math.abs(best.altitudeM - z) ? pt : best),
      prof[0] || { altitudeM: 0, pressureHpa: 1013 },
    );
    ctx.textAlign = "left";
    ctx.fillText(`${Math.round(nearest.pressureHpa)}`, PAD.l + pw + 6, y + 3.5);
  }
  ctx.textAlign = "left";
  ctx.fillText("hPa", PAD.l + pw + 6, PAD.t - 5);

  // Bottom axis: surface temperature ticks
  ctx.textAlign = "center";
  for (let tc = -20; tc <= 40; tc += 10) {
    const x = tToX(tc, 0);
    if (x < PAD.l + 8 || x > PAD.l + pw - 8) continue;
    ctx.fillStyle = "#5b6170";
    ctx.fillText(`${tc}°C`, x, h - 14);
  }

  // Draggable surface T and T_d handles
  const drawHandle = (tempC, fill, label) => {
    const x = tToX(tempC, 0);
    const y = zToY(0);
    ctx.beginPath();
    ctx.arc(x, y, 6.5, 0, Math.PI * 2);
    ctx.fillStyle = fill;
    ctx.fill();
    ctx.strokeStyle = "#ffffff";
    ctx.lineWidth = 2;
    ctx.stroke();
    ctx.fillStyle = fill;
    ctx.font = "700 10px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(label, x, y + 20);
  };
  drawHandle(state.surfaceDewPointC, "#0f766e", "Td");
  drawHandle(state.surfaceTempC, "#ea580c", "T");
}

export function drawSkewT(canvas, data, state) {
  const { ctx, w, h } = setupCanvas(canvas);
  const layout = skewLayout(w, h);
  drawGridBox(ctx, PAD, w, h, "#fcfcfa");

  ctx.save();
  ctx.beginPath();
  ctx.rect(PAD.l, PAD.t, layout.pw, layout.ph);
  ctx.clip();

  drawSkewGrid(ctx, layout);
  drawBuoyancyShading(ctx, data.profile, data.summary, layout);
  drawSoundingCurves(ctx, data.profile, data.summary, layout);
  ctx.restore();

  drawSkewAxesAndHandles(ctx, h, data.profile, state, layout);
}

function drawPuffCloud(ctx, cx, baseY, topY, halfW, isStorm, clipBox) {
  const height = Math.max(12, baseY - topY);
  ctx.save();

  // Clip strictly inside the sky column and flush with the flat LCL cloud base.
  const clipTop = Math.max(clipBox.top, topY - 4);
  ctx.beginPath();
  ctx.rect(clipBox.left, clipTop, clipBox.width, Math.max(4, baseY - clipTop));
  ctx.clip();

  // Main cloud silhouette gradient
  const grad = ctx.createLinearGradient(cx, topY, cx, baseY);
  if (isStorm) {
    grad.addColorStop(0, "#f8fafc");
    grad.addColorStop(0.35, "#e2e8f0");
    grad.addColorStop(0.78, "#94a3b8");
    grad.addColorStop(1, "#475569");
  } else {
    grad.addColorStop(0, "#ffffff");
    grad.addColorStop(0.65, "#f1f5f9");
    grad.addColorStop(1, "#cbd5e1");
  }
  ctx.fillStyle = grad;

  // Base body
  ctx.beginPath();
  const lobes = isStorm ? 7 : 5;
  for (let i = 0; i < lobes; i++) {
    const frac = lobes === 1 ? 0.5 : i / (lobes - 1);
    const lx = cx + (frac - 0.5) * halfW * 1.5;
    const arch = Math.sin(frac * Math.PI);
    const ly = baseY - height * (0.28 + 0.52 * arch);
    const r = Math.max(14, Math.min(halfW * 0.62, height * (0.36 + 0.25 * arch)));
    ctx.moveTo(lx + r, ly);
    ctx.arc(lx, ly, r, 0, Math.PI * 2);
  }
  // Fill core tower down to crisp flat base
  ctx.rect(cx - halfW * 0.9, topY + height * 0.22, halfW * 1.8, height);
  ctx.fill();

  // Upper cumulonimbus anvil spread near the tropopause
  if (isStorm) {
    ctx.beginPath();
    ctx.ellipse(cx + halfW * 0.12, topY + 12, halfW * 1.45, Math.max(14, height * 0.11), 0, 0, Math.PI * 2);
    ctx.fillStyle = "#f1f5f9";
    ctx.fill();
    // Subtle shaded base
    ctx.fillStyle = "rgba(30, 41, 59, 0.35)";
    ctx.fillRect(cx - halfW * 0.95, baseY - 12, halfW * 1.9, 12);
  }
  ctx.restore();

  // Crisp flat cloud base edge at LCL
  ctx.beginPath();
  ctx.moveTo(cx - halfW * 0.92, baseY);
  ctx.lineTo(cx + halfW * 0.92, baseY);
  ctx.strokeStyle = isStorm ? "#334155" : "#64748b";
  ctx.lineWidth = 1.6;
  ctx.stroke();
}

export function drawCumulusColumn(canvas, data) {
  const { ctx, w, h } = setupCanvas(canvas);
  const pad = { l: 44, r: 16, t: 18, b: 36 };
  const pw = w - pad.l - pad.r;
  const ph = h - pad.t - pad.b;
  const zToY = (z) => pad.t + ph * (1 - Math.min(Z_MAX, Math.max(0, z)) / Z_MAX);

  // Sky gradient from bright horizon to deep upper troposphere
  const sky = ctx.createLinearGradient(0, pad.t, 0, pad.t + ph);
  sky.addColorStop(0, "#1e3a8a");
  sky.addColorStop(0.45, "#3b82f6");
  sky.addColorStop(0.85, "#93c5fd");
  sky.addColorStop(1, "#e0f2fe");
  ctx.fillStyle = sky;
  ctx.fillRect(pad.l, pad.t, pw, ph);

  // Ground strip
  ctx.fillStyle = "#4d7c0f";
  ctx.fillRect(pad.l, pad.t + ph - 4, pw, 8);

  const s = data.summary;
  const cx = pad.l + pw * 0.52;
  const lclY = zToY(s.lclM);

  // Rising warm thermal arrows below LCL
  ctx.strokeStyle = "rgba(251, 146, 60, 0.85)";
  ctx.fillStyle = "rgba(251, 146, 60, 0.85)";
  ctx.lineWidth = 1.6;
  for (const dx of [-24, 0, 24]) {
    const x = cx + dx;
    const y0 = pad.t + ph - 10;
    const y1 = Math.min(y0 - 8, lclY + 6);
    if (y0 - y1 > 10) {
      ctx.beginPath();
      ctx.moveTo(x, y0);
      ctx.lineTo(x, y1);
      ctx.stroke();
      ctx.beginPath();
      ctx.moveTo(x, y1 - 4);
      ctx.lineTo(x - 3.5, y1 + 3);
      ctx.lineTo(x + 3.5, y1 + 3);
      ctx.closePath();
      ctx.fill();
    }
  }

  // Draw cumulus / cumulonimbus if positively buoyant above LCL
  const hasCloud = s.equilibriumLevelM != null && s.equilibriumLevelM > s.lclM + 100 && s.capeJPerKg > 1;
  if (hasCloud) {
    const elY = zToY(s.equilibriumLevelM);
    const depth = s.equilibriumLevelM - s.lclM;
    const isStorm = s.equilibriumLevelM >= 8000 && s.capeJPerKg >= 1000;
    const halfW = Math.min(pw * 0.34, 46 + (depth / 12000) * 54);
    drawPuffCloud(ctx, cx, lclY, elY, halfW, isStorm, { left: pad.l, top: pad.t, width: pw });

    // EL line
    ctx.beginPath();
    ctx.moveTo(pad.l, elY);
    ctx.lineTo(pad.l + pw, elY);
    ctx.strokeStyle = "rgba(248, 113, 113, 0.9)";
    ctx.lineWidth = 1.2;
    ctx.setLineDash([4, 3]);
    ctx.stroke();
    ctx.setLineDash([]);
  } else {
    ctx.fillStyle = "rgba(255,255,255,0.9)";
    ctx.font = "600 12px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText("No buoyant cloud (CAPE = 0)", cx, pad.t + ph * 0.42);
  }

  // LCL reference line
  ctx.beginPath();
  ctx.moveTo(pad.l, lclY);
  ctx.lineTo(pad.l + pw, lclY);
  ctx.strokeStyle = "rgba(255, 255, 255, 0.85)";
  ctx.lineWidth = 1.3;
  ctx.setLineDash([4, 3]);
  ctx.stroke();
  ctx.setLineDash([]);

  // Info badge inside top-left of sky
  const badgeLines = [
    `Base (LCL): ${Math.round(s.lclM)} m`,
    `Top (EL): ${hasCloud ? `${Math.round(s.equilibriumLevelM)} m` : "—"}`,
    `CAPE: ${Math.round(s.capeJPerKg)} J/kg`,
  ];
  ctx.fillStyle = "rgba(15, 23, 42, 0.62)";
  ctx.fillRect(pad.l + 8, pad.t + 8, 136, 52);
  ctx.fillStyle = "#f8fafc";
  ctx.font = "600 10.5px system-ui, sans-serif";
  ctx.textAlign = "left";
  badgeLines.forEach((line, i) => ctx.fillText(line, pad.l + 15, pad.t + 23 + i * 15));

  // Frame & altitude ticks
  ctx.strokeStyle = "#cbd5e1";
  ctx.lineWidth = 1;
  ctx.strokeRect(pad.l, pad.t, pw, ph);
  ctx.fillStyle = "#5b6170";
  ctx.font = "10.5px system-ui, sans-serif";
  ctx.textAlign = "right";
  for (let z = 0; z <= Z_MAX; z += 2000) {
    ctx.fillText(`${z / 1000} km`, pad.l - 6, zToY(z) + 3.5);
  }
}
