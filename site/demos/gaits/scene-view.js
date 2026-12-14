// scene-view.js — Side-view articulated animal silhouette, terrain, COM trace & badges.

import {
  GAIT_COLOURS,
  LEG_COLOURS_BIPED,
  LEG_COLOURS_QUAD,
  drawSpringSegment,
  resizeCanvas,
} from "./canvas-utils.js";
import { formatGaitLabel, gaitMechanismLabel } from "./readouts.js";

function drawHumanBody(ctx, snapshot, localPt, scale) {
  const hip = localPt(0, 0);
  const shoulder = localPt(0.03, 0.52);
  const head = localPt(0.05, 0.72);
  const p0 = snapshot.legs[0]?.phase ?? 0;
  const armSwing = 0.48 * Math.sin(2 * Math.PI * (p0 + 0.5));
  const elbow = localPt(0.03 + 0.28 * Math.sin(armSwing), 0.52 - 0.28 * Math.cos(armSwing));
  const hand = localPt(
    0.03 + 0.28 * Math.sin(armSwing) + 0.24 * Math.sin(armSwing + 0.6),
    0.52 - 0.28 * Math.cos(armSwing) - 0.24 * Math.cos(armSwing + 0.6),
  );

  ctx.lineCap = "round";
  ctx.strokeStyle = "#334155";
  ctx.lineWidth = Math.max(7, 0.13 * scale);
  ctx.beginPath();
  ctx.moveTo(hip.x, hip.y);
  ctx.lineTo(shoulder.x, shoulder.y);
  ctx.stroke();

  ctx.fillStyle = "#1e293b";
  ctx.beginPath();
  ctx.arc(head.x, head.y, Math.max(8, 0.11 * scale), 0, Math.PI * 2);
  ctx.fill();

  ctx.strokeStyle = "#475569";
  ctx.lineWidth = Math.max(3.5, 0.055 * scale);
  ctx.beginPath();
  ctx.moveTo(shoulder.x, shoulder.y);
  ctx.lineTo(elbow.x, elbow.y);
  ctx.lineTo(hand.x, hand.y);
  ctx.stroke();
}

function drawQuadrupedBody(ctx, species, snapshot, localPt, scale) {
  const l0 = snapshot.legLength;
  const halfT = 0.5 * snapshot.torsoLength;
  const front = localPt(halfT, 0.04 * l0);
  const hind = localPt(-halfT, 0.04 * l0);
  const bodyThick = (species === "horse" ? 0.34 : 0.36) * l0;

  // Tail
  const tailBase = localPt(-halfT - 0.06 * l0, 0.08 * l0);
  const tailWave = 0.06 * Math.sin(snapshot.time * 6.0);
  const tailTip =
    species === "horse"
      ? localPt(-halfT - 0.42 * l0, -0.34 * l0 + tailWave)
      : localPt(-halfT - 0.42 * l0, 0.24 * l0 + tailWave);
  ctx.strokeStyle = species === "horse" ? "#3b2314" : "#5c4033";
  ctx.lineWidth = Math.max(3, 0.06 * scale);
  ctx.lineCap = "round";
  ctx.beginPath();
  ctx.moveTo(tailBase.x, tailBase.y);
  ctx.quadraticCurveTo(
    0.5 * (tailBase.x + tailTip.x) - 6,
    0.5 * (tailBase.y + tailTip.y) - 6,
    tailTip.x,
    tailTip.y,
  );
  ctx.stroke();

  // Sculpted torso capsule
  ctx.strokeStyle = species === "horse" ? "#6b3e26" : "#8b5a2b";
  ctx.lineWidth = Math.max(10, bodyThick * scale);
  ctx.beginPath();
  ctx.moveTo(hind.x, hind.y);
  ctx.lineTo(front.x, front.y);
  ctx.stroke();

  // Neck, head, snout & ear
  const neckBase = localPt(halfT + 0.04 * l0, 0.09 * l0);
  const headCenter =
    species === "horse"
      ? localPt(halfT + 0.46 * l0, 0.52 * l0)
      : localPt(halfT + 0.34 * l0, 0.34 * l0);
  const muzzle =
    species === "horse"
      ? localPt(halfT + 0.72 * l0, 0.36 * l0)
      : localPt(halfT + 0.62 * l0, 0.26 * l0);
  const ear =
    species === "horse"
      ? localPt(halfT + 0.42 * l0, 0.67 * l0)
      : localPt(halfT + 0.26 * l0, 0.52 * l0);

  ctx.strokeStyle = species === "horse" ? "#5c341f" : "#7c4e24";
  ctx.lineWidth = Math.max(7, (species === "horse" ? 0.21 : 0.23) * l0 * scale);
  ctx.beginPath();
  ctx.moveTo(neckBase.x, neckBase.y);
  ctx.lineTo(headCenter.x, headCenter.y);
  ctx.stroke();

  ctx.strokeStyle = species === "horse" ? "#4e2b19" : "#6f441f";
  ctx.lineWidth = Math.max(6, (species === "horse" ? 0.14 : 0.17) * l0 * scale);
  ctx.beginPath();
  ctx.moveTo(headCenter.x, headCenter.y);
  ctx.lineTo(muzzle.x, muzzle.y);
  ctx.stroke();

  ctx.strokeStyle = "#3b2314";
  ctx.lineWidth = Math.max(2.5, 0.045 * l0 * scale);
  ctx.beginPath();
  ctx.moveTo(headCenter.x, headCenter.y);
  ctx.lineTo(ear.x, ear.y);
  ctx.stroke();
}

function drawTorsoAndHead(ctx, species, snapshot, toX, toY, scale) {
  const cx = snapshot.position.x;
  const cy = snapshot.position.y;
  const cosP = Math.cos(snapshot.pitchRad);
  const sinP = Math.sin(snapshot.pitchRad);
  const localPt = (lx, ly) => ({
    x: toX(cx + lx * cosP - ly * sinP),
    y: toY(cy + lx * sinP + ly * cosP),
  });
  if (species === "human") {
    drawHumanBody(ctx, snapshot, localPt, scale);
  } else {
    drawQuadrupedBody(ctx, species, snapshot, localPt, scale);
  }
}

function drawGridAndGround(ctx, w, h, species, camX, viewWidthM, groundAt, toX, toY) {
  const leftWorldX = camX - viewWidthM * 0.6;
  const rightWorldX = camX + viewWidthM * 0.6;
  const tickStep = species === "dog" ? 0.5 : 1.0;
  const firstTick = Math.ceil(leftWorldX / tickStep) * tickStep;

  ctx.strokeStyle = "rgba(100, 116, 139, 0.14)";
  ctx.lineWidth = 1;
  ctx.font = "11px ui-monospace, SFMono-Regular, monospace";
  ctx.fillStyle = "#64748b";
  for (let gx = firstTick; gx <= rightWorldX; gx += tickStep) {
    const sx = toX(gx);
    ctx.beginPath();
    ctx.moveTo(sx, 26);
    ctx.lineTo(sx, h);
    ctx.stroke();
    ctx.fillText(`${gx.toFixed(1)} m`, sx + 3, h - 8);
  }

  const samples = 96;
  ctx.beginPath();
  for (let i = 0; i <= samples; i++) {
    const wx = leftWorldX + ((rightWorldX - leftWorldX) * i) / samples;
    const sx = toX(wx);
    const sy = toY(groundAt(wx));
    if (i === 0) ctx.moveTo(sx, sy);
    else ctx.lineTo(sx, sy);
  }
  ctx.lineTo(w, h);
  ctx.lineTo(0, h);
  ctx.closePath();
  ctx.fillStyle = "#e6e1d3";
  ctx.fill();

  ctx.beginPath();
  for (let i = 0; i <= samples; i++) {
    const wx = leftWorldX + ((rightWorldX - leftWorldX) * i) / samples;
    const sx = toX(wx);
    const sy = toY(groundAt(wx));
    if (i === 0) ctx.moveTo(sx, sy);
    else ctx.lineTo(sx, sy);
  }
  ctx.strokeStyle = "#78716c";
  ctx.lineWidth = 2.2;
  ctx.stroke();
}

function drawComTrajectory(ctx, w, snapshot, toX, toY) {
  if (!snapshot.history || snapshot.history.length <= 2) return;
  ctx.save();
  ctx.strokeStyle = GAIT_COLOURS[snapshot.gait] || "#1d4ed8";
  ctx.lineWidth = 2;
  ctx.setLineDash([5, 4]);
  ctx.beginPath();
  let started = false;
  for (const pt of snapshot.history) {
    const sx = toX(pt.x);
    const sy = toY(pt.y);
    if (sx < -40 || sx > w + 40) continue;
    if (!started) {
      ctx.moveTo(sx, sy);
      started = true;
    } else {
      ctx.lineTo(sx, sy);
    }
  }
  ctx.stroke();
  ctx.restore();
}

function drawLeg(ctx, leg, colour, isFar, isRunning, l0, scale, toX, toY) {
  if (!leg) return;
  const hx = toX(leg.hipX);
  const hy = toY(leg.hipY);
  const kx = toX(leg.kneeX);
  const ky = toY(leg.kneeY);
  const fx = toX(leg.footX);
  const fy = toY(leg.footY);

  ctx.save();
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.strokeStyle = isFar ? "#94a3b8" : colour;
  ctx.lineWidth = Math.max(4, (isFar ? 0.055 : 0.068) * l0 * scale);
  ctx.beginPath();
  ctx.moveTo(hx, hy);
  ctx.lineTo(kx, ky);
  ctx.lineTo(fx, fy);
  ctx.stroke();

  if (isRunning && leg.inContact && !isFar) {
    drawSpringSegment(ctx, hx, hy, fx, fy, "rgba(190, 18, 60, 0.55)");
  }

  ctx.fillStyle = "#ffffff";
  ctx.strokeStyle = isFar ? "#64748b" : "#1e293b";
  ctx.lineWidth = 1.6;
  for (const [jx, jy, r] of [
    [hx, hy, 3.6],
    [kx, ky, 3.2],
  ]) {
    ctx.beginPath();
    ctx.arc(jx, jy, r, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
  }

  if (leg.inContact) {
    ctx.fillStyle = isFar ? "rgba(180, 83, 9, 0.35)" : "rgba(217, 119, 6, 0.28)";
    ctx.beginPath();
    ctx.ellipse(fx, fy + 1, 10, 4, 0, 0, Math.PI * 2);
    ctx.fill();
  }
  ctx.fillStyle = leg.inContact ? "#b45309" : isFar ? "#64748b" : "#0f172a";
  ctx.beginPath();
  ctx.arc(fx, fy, leg.inContact ? 4.4 : 3.4, 0, Math.PI * 2);
  ctx.fill();
  ctx.restore();
}

function drawSceneBadges(ctx, w, snapshot) {
  const gaitColour = GAIT_COLOURS[snapshot.gait] || "#1d4ed8";
  const badgeText = `${formatGaitLabel(snapshot.gait).toUpperCase()}  ·  Fr = ${snapshot.froude.toFixed(2)}`;
  ctx.font = "600 12px system-ui, -apple-system, sans-serif";
  const badgeW = ctx.measureText(badgeText).width + 20;
  ctx.fillStyle = gaitColour;
  ctx.beginPath();
  ctx.roundRect(12, 10, badgeW, 24, 999);
  ctx.fill();
  ctx.fillStyle = "#ffffff";
  ctx.fillText(badgeText, 22, 26);

  const mech = gaitMechanismLabel(snapshot.gait);
  ctx.font = "12px system-ui, -apple-system, sans-serif";
  const mechW = ctx.measureText(mech).width;
  ctx.fillStyle = "#475569";
  ctx.fillText(mech, w - mechW - 14, 26);
}

/** Draws the side-view articulated animal, ground profile, COM trace, and gait badge. */
export function drawAnimalScene(canvas, snapshot, { species = "horse", groundAt = () => 0 } = {}) {
  const { ctx, w, h } = resizeCanvas(canvas, 330);
  ctx.clearRect(0, 0, w, h);

  const bg = ctx.createLinearGradient(0, 0, 0, h);
  bg.addColorStop(0, "#f8fafc");
  bg.addColorStop(1, "#f1efe9");
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, w, h);

  const l0 = snapshot.legLength || 1.0;
  const viewWidthM = species === "horse" ? 6.2 : species === "dog" ? 2.7 : 4.6;
  const scale = w / viewWidthM;
  const camX = snapshot.position.x;
  const baseGroundY = groundAt(camX);
  const groundScreenY = species === "human" ? h * 0.85 : species === "horse" ? h * 0.83 : h * 0.78;
  const toX = (wx) => w * 0.52 + (wx - camX) * scale;
  const toY = (wy) => groundScreenY - (wy - baseGroundY) * scale;

  drawGridAndGround(ctx, w, h, species, camX, viewWidthM, groundAt, toX, toY);
  drawComTrajectory(ctx, w, snapshot, toX, toY);

  const isRunning = snapshot.gait !== "walk";
  const legCount = snapshot.legCount;
  const legColours = legCount === 2 ? LEG_COLOURS_BIPED : LEG_COLOURS_QUAD;

  for (let i = 1; i < legCount; i += 2) {
    drawLeg(ctx, snapshot.legs[i], legColours[i], true, isRunning, l0, scale, toX, toY);
  }
  drawTorsoAndHead(ctx, species, snapshot, toX, toY, scale);
  for (let i = 0; i < legCount; i += 2) {
    drawLeg(ctx, snapshot.legs[i], legColours[i], false, isRunning, l0, scale, toX, toY);
  }

  // Centre of mass marker
  ctx.fillStyle = "#ffffff";
  ctx.strokeStyle = "#0f172a";
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.arc(toX(snapshot.position.x), toY(snapshot.position.y), 5, 0, Math.PI * 2);
  ctx.fill();
  ctx.stroke();

  drawSceneBadges(ctx, w, snapshot);
}
