// Perspective moonlit meadow canvas view for the Fireflies demo.

/** Projects 3D meadow coordinates `(x, y, z)` onto the 2D canvas plane. */
export function projectFirefly(x, y, z, fieldSize, w, h, horizonY) {
  const half = fieldSize * 0.5;
  const zn = (z + half) / fieldSize; // 0 (far) .. 1 (near)
  const persp = 0.52 + 0.48 * zn;
  const sx = w * 0.5 + (x / half) * (w * 0.45) * persp;
  const groundY = horizonY + 14 + Math.pow(Math.max(0, zn), 1.15) * (h - horizonY - 28);
  const sy = groundY - y * (10 + 18 * zn);
  return { sx, sy, scale: persp, zn };
}

/** Draws the Krisciunas–Schaefer moonlit sky, starfield, moon, treeline, and meadow ground. */
export function drawNightSky(ctx, w, h, horizonY, nightSky) {
  const moonScale = nightSky ? Math.min(1, nightSky.horizontalLux / 0.14) : 0.6;

  const skyGrad = ctx.createLinearGradient(0, 0, 0, horizonY);
  const topB = Math.round(28 + moonScale * 24);
  const horB = Math.round(44 + moonScale * 38);
  skyGrad.addColorStop(0, `rgb(6, ${Math.round(12 + moonScale * 8)}, ${topB})`);
  skyGrad.addColorStop(1, `rgb(15, ${Math.round(26 + moonScale * 14)}, ${horB})`);
  ctx.fillStyle = skyGrad;
  ctx.fillRect(0, 0, w, horizonY + 12);

  // Faint deterministic stars
  ctx.fillStyle = "rgba(220, 234, 255, 0.55)";
  for (let i = 0; i < 42; i++) {
    const sx = (((i * 197 + 53) % 997) / 997) * w;
    const sy = (((i * 313 + 17) % 499) / 499) * (horizonY - 14) + 6;
    const sr = i % 5 === 0 ? 1.3 : 0.8;
    ctx.fillRect(sx, sy, sr, sr);
  }

  // Moon positioned by simbiguity-sky altitude & illuminated fraction
  const moonX = w * 0.82;
  const altNorm = nightSky ? Math.max(0.15, Math.min(0.85, nightSky.moonAltDeg / 55)) : 0.55;
  const moonY = horizonY * (1 - altNorm * 0.72);
  const moonGlow = ctx.createRadialGradient(moonX, moonY, 6, moonX, moonY, 72);
  moonGlow.addColorStop(0, `rgba(220, 232, 255, ${0.35 + 0.3 * moonScale})`);
  moonGlow.addColorStop(0.45, `rgba(165, 195, 240, ${0.12 + 0.1 * moonScale})`);
  moonGlow.addColorStop(1, "rgba(15, 26, 54, 0)");
  ctx.fillStyle = moonGlow;
  ctx.beginPath();
  ctx.arc(moonX, moonY, 72, 0, Math.PI * 2);
  ctx.fill();

  ctx.fillStyle = "#eef3ff";
  ctx.beginPath();
  ctx.arc(moonX, moonY, 14, 0, Math.PI * 2);
  ctx.fill();

  // Distant treeline ridge silhouette
  ctx.fillStyle = "#08121f";
  ctx.beginPath();
  ctx.moveTo(0, horizonY + 10);
  for (let x = 0; x <= w; x += 18) {
    const ridge = Math.sin(x * 0.014) * 9 + Math.sin(x * 0.043) * 4 + Math.cos(x * 0.09) * 3;
    ctx.lineTo(x, horizonY - 4 - Math.abs(ridge));
  }
  ctx.lineTo(w, horizonY + 12);
  ctx.closePath();
  ctx.fill();

  // Moonlit grass meadow ground plane
  const groundGrad = ctx.createLinearGradient(0, horizonY, 0, h);
  groundGrad.addColorStop(
    0,
    `rgb(9, ${Math.round(22 + moonScale * 10)}, ${Math.round(28 + moonScale * 14)})`,
  );
  groundGrad.addColorStop(
    1,
    `rgb(7, ${Math.round(18 + moonScale * 8)}, ${Math.round(16 + moonScale * 8)})`,
  );
  ctx.fillStyle = groundGrad;
  ctx.fillRect(0, horizonY, w, h - horizonY);
}

/** Draws the visibility sight-range ellipse, optional stone wall occluder, and torch beam. */
export function drawFieldOverlays(ctx, w, h, horizonY, snap, state, manualFlashGlow, project) {
  const half = snap.fieldSize * 0.5;

  if (state.radius < 88) {
    const center = project(0, 0, 0);
    const edgeX = project(state.radius, 0, 0);
    const rx = Math.abs(edgeX.sx - center.sx);
    const ry = rx * 0.42;
    ctx.save();
    ctx.strokeStyle = "rgba(130, 196, 255, 0.28)";
    ctx.setLineDash([5, 5]);
    ctx.lineWidth = 1.25;
    ctx.beginPath();
    ctx.ellipse(center.sx, center.sy + 14, rx, ry, 0, 0, Math.PI * 2);
    ctx.stroke();
    ctx.fillStyle = "rgba(165, 214, 255, 0.72)";
    ctx.font = "11px ui-monospace, monospace";
    ctx.fillText(`sight R = ${Math.round(state.radius)} m`, center.sx - 44, center.sy + 14 - ry - 6);
    ctx.restore();
  }

  if (state.occluder) {
    const farPt = project(0, 0, -half);
    const nearPt = project(0, 0, half);
    ctx.save();
    ctx.strokeStyle = "#475569";
    ctx.lineWidth = 10;
    ctx.beginPath();
    ctx.moveTo(farPt.sx, farPt.sy - 6);
    ctx.lineTo(nearPt.sx, nearPt.sy + 4);
    ctx.stroke();
    ctx.strokeStyle = "#94a3b8";
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(farPt.sx, farPt.sy - 9);
    ctx.lineTo(nearPt.sx, nearPt.sy - 1);
    ctx.stroke();
    ctx.fillStyle = "#cbd5e1";
    ctx.font = "11px system-ui, sans-serif";
    ctx.fillText("Stone wall occluder", nearPt.sx + 10, nearPt.sy - 12);
    ctx.restore();
  }

  const torchGlow = Math.max(snap.torchFlash, manualFlashGlow);
  if (state.torch || torchGlow > 0.02) {
    const tx = w * 0.5;
    const ty = h - 10;
    if (torchGlow > 0.02) {
      const beam = ctx.createRadialGradient(tx, ty, 6, tx, ty - 95, 250);
      beam.addColorStop(0, `rgba(255, 214, 102, ${0.65 * torchGlow})`);
      beam.addColorStop(0.45, `rgba(251, 176, 52, ${0.26 * torchGlow})`);
      beam.addColorStop(1, "rgba(251, 176, 52, 0)");
      ctx.fillStyle = beam;
      ctx.beginPath();
      ctx.moveTo(tx - 16, ty);
      ctx.lineTo(tx - 210, horizonY);
      ctx.lineTo(tx + 210, horizonY);
      ctx.lineTo(tx + 16, ty);
      ctx.closePath();
      ctx.fill();
    }
    ctx.fillStyle = torchGlow > 0.15 ? "#fde047" : "#92400e";
    ctx.beginPath();
    ctx.arc(tx, ty - 6, 7 + 4 * torchGlow, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = "rgba(253, 230, 138, 0.85)";
    ctx.font = "11px ui-monospace, monospace";
    ctx.textAlign = "center";
    ctx.fillText(
      state.torch ? `TORCH ${(1 / state.torchPeriod).toFixed(2)} Hz` : "TORCH",
      tx,
      ty - 19,
    );
    ctx.textAlign = "left";
  }
}

/** Draws depth-sorted firefly silhouettes and radial bioluminescent flash halos. */
export function drawFireflies(ctx, snap, project) {
  const sorted = snap.fireflies
    .map((f) => ({ ...f, ...project(f.x, f.y, f.z) }))
    .sort((a, b) => a.zn - b.zn);

  for (const ff of sorted) {
    const glow = ff.flash;
    const baseR = 1.6 + 1.4 * ff.scale;
    ctx.fillStyle = `rgba(110, 145, 115, ${0.22 + 0.18 * ff.phase})`;
    ctx.beginPath();
    ctx.arc(ff.sx, ff.sy, baseR, 0, Math.PI * 2);
    ctx.fill();

    if (glow > 0.03) {
      const haloR = (10 + 18 * ff.scale) * (0.45 + 0.65 * glow);
      const grad = ctx.createRadialGradient(ff.sx, ff.sy, 0.5, ff.sx, ff.sy, haloR);
      grad.addColorStop(0, `rgba(255, 255, 215, ${Math.min(1, glow * 1.1)})`);
      grad.addColorStop(0.28, `rgba(212, 255, 76, ${0.72 * glow})`);
      grad.addColorStop(0.65, `rgba(148, 224, 38, ${0.24 * glow})`);
      grad.addColorStop(1, "rgba(148, 224, 38, 0)");
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(ff.sx, ff.sy, haloR, 0, Math.PI * 2);
      ctx.fill();
    }
  }
}

/** Renders the complete moonlit firefly meadow scene onto `canvas`. */
export function drawMeadow(canvas, snap, state, nightSky, manualFlashGlow = 0) {
  const ctx = canvas.getContext("2d");
  const w = canvas.width;
  const h = canvas.height;
  const horizonY = h * 0.34;
  const project = (x, y, z) => projectFirefly(x, y, z, snap.fieldSize, w, h, horizonY);

  drawNightSky(ctx, w, h, horizonY, nightSky);
  drawFieldOverlays(ctx, w, h, horizonY, snap, state, manualFlashGlow, project);
  drawFireflies(ctx, snap, project);
}
