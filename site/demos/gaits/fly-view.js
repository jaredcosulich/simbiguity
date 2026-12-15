// fly-view.js — Side-view flapping bird scene view.

import { resizeCanvas } from "./canvas-utils.js";

const REGIME_COLOURS = Object.freeze({
  takeoff: "#d97706",
  cruise: "#1d4ed8",
  hover: "#0f766e",
  stall: "#be123c",
});

const BIRD_STYLE = Object.freeze({
  pigeon: { body: "#475569", wing: "#334155", wingFar: "#94a3b8", accent: "#0f766e", beak: "#f59e0b" },
  gull: { body: "#f8fafc", wing: "#64748b", wingFar: "#cbd5e1", accent: "#0f172a", beak: "#eab308" },
  hummingbird: { body: "#047857", wing: "#0f766e", wingFar: "#5eead4", accent: "#e11d48", beak: "#1e293b" },
});

function drawBird(ctx, cx, cy, snapshot, species) {
  const style = BIRD_STYLE[species] ?? BIRD_STYLE.pigeon;
  const wa = snapshot.wingAngles || { flapRad: 0, pitchRad: 0, sweepRad: 0, fold: 1 };
  const bodyLen = species === "hummingbird" ? 28 : species === "gull" ? 48 : 40;
  const wingLen = (species === "gull" ? 62 : species === "hummingbird" ? 36 : 46) * (wa.fold || 1);

  ctx.save();
  ctx.translate(cx, cy);
  ctx.rotate(-snapshot.bodyPitchRad);

  // Far wing (behind body)
  const farTipX = wingLen * Math.sin(wa.sweepRad) * 0.65 - 6;
  const farTipY = -wingLen * Math.sin(wa.flapRad) * 0.85 - 4;
  ctx.strokeStyle = style.wingFar;
  ctx.lineWidth = species === "hummingbird" ? 4.5 : 7;
  ctx.lineCap = "round";
  ctx.beginPath();
  ctx.moveTo(-2, -2);
  ctx.quadraticCurveTo(farTipX * 0.45, farTipY * 0.65 - 6, farTipX, farTipY);
  ctx.stroke();

  // Hovering figure-8 motion blur arc for hummingbird
  if (species === "hummingbird" && snapshot.regime === "hover") {
    ctx.save();
    ctx.strokeStyle = "rgba(15, 118, 110, 0.25)";
    ctx.lineWidth = 8;
    ctx.beginPath();
    ctx.ellipse(2, -6, 28, 10, -0.15, 0, Math.PI * 2);
    ctx.stroke();
    ctx.restore();
  }

  // Tail feathers
  ctx.fillStyle = style.wing;
  ctx.beginPath();
  ctx.moveTo(-bodyLen * 0.45, 0);
  ctx.lineTo(-bodyLen * 0.92, -6);
  ctx.lineTo(-bodyLen * 0.88, 6);
  ctx.closePath();
  ctx.fill();

  // Torso oval
  ctx.fillStyle = style.body;
  ctx.strokeStyle = "#1e293b";
  ctx.lineWidth = 1.4;
  ctx.beginPath();
  ctx.ellipse(0, 0, bodyLen * 0.5, bodyLen * 0.23, 0, 0, Math.PI * 2);
  ctx.fill();
  ctx.stroke();

  // Head + throat accent
  const headX = bodyLen * 0.48;
  const headY = -bodyLen * 0.14;
  ctx.fillStyle = style.body;
  ctx.beginPath();
  ctx.arc(headX, headY, bodyLen * 0.17, 0, Math.PI * 2);
  ctx.fill();
  ctx.stroke();

  if (species === "hummingbird") {
    ctx.fillStyle = style.accent;
    ctx.beginPath();
    ctx.arc(headX + 2, headY + 3, 4.2, 0, Math.PI * 2);
    ctx.fill();
  }

  // Beak
  ctx.strokeStyle = style.beak;
  ctx.lineWidth = species === "hummingbird" ? 2.2 : 3.4;
  ctx.beginPath();
  ctx.moveTo(headX + bodyLen * 0.14, headY);
  ctx.lineTo(headX + bodyLen * (species === "hummingbird" ? 0.65 : 0.34), headY + 1.5);
  ctx.stroke();

  // Eye
  ctx.fillStyle = "#0f172a";
  ctx.beginPath();
  ctx.arc(headX + 2.5, headY - 1.5, 1.8, 0, Math.PI * 2);
  ctx.fill();

  // Near wing (articulated by flapRad, sweepRad, fold)
  const tipX = wingLen * Math.sin(wa.sweepRad) * 0.85;
  const tipY = -wingLen * Math.sin(wa.flapRad);
  const midX = tipX * 0.45 + 5 * Math.cos(wa.pitchRad);
  const midY = tipY * 0.52 - 5;

  ctx.strokeStyle = style.wing;
  ctx.lineWidth = species === "hummingbird" ? 5.5 : 8.5;
  ctx.beginPath();
  ctx.moveTo(2, 0);
  ctx.quadraticCurveTo(midX, midY, tipX, tipY);
  ctx.stroke();

  // Wingtip highlight
  ctx.fillStyle = style.accent;
  ctx.beginPath();
  ctx.arc(tipX, tipY, 3.2, 0, Math.PI * 2);
  ctx.fill();

  ctx.restore();
}

function drawForceArrow(ctx, x, y, dy, colour, label) {
  if (Math.abs(dy) < 4) return;
  ctx.save();
  ctx.strokeStyle = colour;
  ctx.fillStyle = colour;
  ctx.lineWidth = 2.2;
  ctx.beginPath();
  ctx.moveTo(x, y);
  ctx.lineTo(x, y + dy);
  ctx.stroke();
  const dir = dy > 0 ? 1 : -1;
  ctx.beginPath();
  ctx.moveTo(x, y + dy);
  ctx.lineTo(x - 4.5, y + dy - dir * 7);
  ctx.lineTo(x + 4.5, y + dy - dir * 7);
  ctx.closePath();
  ctx.fill();
  ctx.font = "600 10.5px ui-monospace, SFMono-Regular, monospace";
  ctx.fillText(label, x + 7, y + dy * 0.55 + 3);
  ctx.restore();
}

/** Draws the side-view flapping bird, flight trajectory trail, force arrows, and regime badge. */
export function drawFlyScene(canvas, snapshot, { species = "pigeon" } = {}) {
  const { ctx, w, h } = resizeCanvas(canvas, 330);
  ctx.clearRect(0, 0, w, h);

  const sky = ctx.createLinearGradient(0, 0, 0, h);
  sky.addColorStop(0, "#dbeafe");
  sky.addColorStop(0.8, "#f8fafc");
  sky.addColorStop(1, "#e7e5e4");
  ctx.fillStyle = sky;
  ctx.fillRect(0, 0, w, h);

  const groundY = h - 34;
  ctx.fillStyle = "#d6d3cd";
  ctx.fillRect(0, groundY, w, h - groundY);
  ctx.strokeStyle = "#78716c";
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.moveTo(0, groundY);
  ctx.lineTo(w, groundY);
  ctx.stroke();

  // Compute view bounds from history so the full takeoff -> cruise -> stall path is visible.
  const hist = snapshot.history || [];
  let maxY = Math.max(snapshot.position.y + 2.0, species === "hummingbird" ? 3.0 : 9.0);
  let minX = snapshot.position.x - 10;
  let maxX = snapshot.position.x + 2;
  if (hist.length > 1) {
    minX = hist[0].x;
    maxX = Math.max(hist[hist.length - 1].x, minX + 1.0);
    for (const pt of hist) {
      if (pt.y + 1.8 > maxY) maxY = pt.y + 1.8;
    }
  }
  const padL = 36;
  const padR = 64;
  const padT = 44;
  const usableW = Math.max(100, w - padL - padR);
  const usableH = Math.max(80, groundY - padT);

  const isHover = species === "hummingbird" && maxX - minX < 1.5;
  const toX = (wx) => (isHover ? w * 0.5 : padL + ((wx - minX) / Math.max(maxX - minX, 1)) * usableW);
  const toY = (wy) => groundY - (Math.max(0, wy) / maxY) * usableH;

  // Altitude guide lines
  ctx.strokeStyle = "rgba(100, 116, 139, 0.16)";
  ctx.lineWidth = 1;
  ctx.font = "10.5px ui-monospace, SFMono-Regular, monospace";
  ctx.fillStyle = "#64748b";
  const altStep = maxY > 8 ? 3 : 1;
  for (let a = altStep; a < maxY; a += altStep) {
    const sy = toY(a);
    ctx.beginPath();
    ctx.moveTo(0, sy);
    ctx.lineTo(w, sy);
    ctx.stroke();
    ctx.fillText(`${a.toFixed(0)} m`, 6, sy - 3);
  }

  // Airflow streamlines or hover downwash
  ctx.save();
  ctx.strokeStyle = "rgba(37, 99, 235, 0.16)";
  ctx.lineWidth = 1.4;
  if (isHover) {
    const bx = toX(snapshot.position.x);
    const by = toY(snapshot.position.y);
    for (let k = -2; k <= 2; k++) {
      const sx = bx + k * 16;
      const offset = ((snapshot.time * 90) % 28);
      ctx.beginPath();
      ctx.moveTo(sx, by + 16 + offset * 0.4);
      ctx.lineTo(sx + k * 4, by + 56 + offset * 0.4);
      ctx.stroke();
    }
  } else {
    const flowShift = ((snapshot.time * Math.max(2, snapshot.airspeed) * 18) % 80);
    for (let row = 0; row < 4; row++) {
      const sy = padT + 20 + row * (usableH * 0.24);
      for (let x = w - flowShift; x > -60; x -= 80) {
        ctx.beginPath();
        ctx.moveTo(x, sy);
        ctx.lineTo(x + 34, sy);
        ctx.stroke();
      }
    }
  }
  ctx.restore();

  // Trajectory trail coloured by flight regime
  if (hist.length > 2 && !isHover) {
    ctx.save();
    ctx.lineWidth = 3;
    for (let i = 1; i < hist.length; i++) {
      ctx.strokeStyle = REGIME_COLOURS[hist[i].regime] ?? "#1d4ed8";
      ctx.beginPath();
      ctx.moveTo(toX(hist[i - 1].x), toY(hist[i - 1].y));
      ctx.lineTo(toX(hist[i].x), toY(hist[i].y));
      ctx.stroke();
    }
    ctx.restore();
  }

  // Draw the bird and Lift / Weight vectors
  const bx = toX(snapshot.position.x);
  const by = toY(snapshot.position.y);
  const weightN = snapshot.massKg * 9.80665;
  const liftRatio = weightN > 1e-6 ? Math.min(1.6, snapshot.liftN / weightN) : 1.0;
  drawForceArrow(ctx, bx - 4, by - 14, -36 * liftRatio, snapshot.stalled ? "#be123c" : "#15803d", "L");
  drawForceArrow(ctx, bx + 4, by + 14, 36, "#475569", "mg");
  drawBird(ctx, bx, by, snapshot, species);

  // Regime pill badge
  const regColour = REGIME_COLOURS[snapshot.regime] ?? "#1d4ed8";
  const badge = snapshot.stalled
    ? `STALL · V=${snapshot.airspeed.toFixed(2)} < V_min=${snapshot.minSpeed.toFixed(2)} m/s`
    : `${snapshot.regime.toUpperCase()} · V=${snapshot.airspeed.toFixed(2)} m/s`;
  ctx.font = "600 12px system-ui, -apple-system, sans-serif";
  const badgeW = ctx.measureText(badge).width + 20;
  ctx.fillStyle = regColour;
  ctx.beginPath();
  ctx.roundRect(12, 10, badgeW, 24, 999);
  ctx.fill();
  ctx.fillStyle = "#ffffff";
  ctx.fillText(badge, 22, 26);

  // Right corner wingbeat rate
  const hzText = `f = ${snapshot.activeHz.toFixed(1)} Hz`;
  ctx.font = "600 11.5px ui-monospace, SFMono-Regular, monospace";
  ctx.fillStyle = "#334155";
  ctx.fillText(hzText, w - ctx.measureText(hzText).width - 14, 26);
}
