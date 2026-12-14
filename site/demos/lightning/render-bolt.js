// Plasma lightning bolt & charred Lichtenberg wood-burn segment rendering layer.

/** Draws current-weighted discharge segments and impact flare onto the canvas. */
export function drawLightningSegments(ctx, snap, map, scene) {
  const { segments, segmentCount } = snap;
  if (!segments || segmentCount === 0) return;

  ctx.save();
  ctx.lineCap = "round";
  ctx.lineJoin = "round";

  if (scene === "lichtenberg") {
    for (let i = 0; i < segmentCount; i++) {
      const base = i * 6;
      const p0 = map(segments[base], segments[base + 1]);
      const p1 = map(segments[base + 2], segments[base + 3]);
      const cur = segments[base + 4];
      ctx.strokeStyle = `rgba(38, 20, 8, ${0.35 + 0.55 * cur})`;
      ctx.lineWidth = 1.2 + cur * 5.2;
      ctx.beginPath();
      ctx.moveTo(p0.x, p0.y);
      ctx.lineTo(p1.x, p1.y);
      ctx.stroke();
    }
    for (let i = 0; i < segmentCount; i++) {
      const base = i * 6;
      const p0 = map(segments[base], segments[base + 1]);
      const p1 = map(segments[base + 2], segments[base + 3]);
      const cur = segments[base + 4];
      const isMain = segments[base + 5] > 0.5;
      ctx.strokeStyle = isMain
        ? "rgba(255, 196, 112, 0.92)"
        : `rgba(22, 11, 5, ${0.7 + 0.3 * cur})`;
      ctx.lineWidth = isMain ? 2.2 : 0.7 + cur * 2.2;
      ctx.beginPath();
      ctx.moveTo(p0.x, p0.y);
      ctx.lineTo(p1.x, p1.y);
      ctx.stroke();
    }
    ctx.restore();
    return;
  }

  // Pass 1: wide violet-blue plasma halo
  for (let i = 0; i < segmentCount; i++) {
    const base = i * 6;
    const p0 = map(segments[base], segments[base + 1]);
    const p1 = map(segments[base + 2], segments[base + 3]);
    const cur = segments[base + 4];
    const isMain = segments[base + 5] > 0.5;
    ctx.strokeStyle = isMain
      ? "rgba(130, 175, 255, 0.32)"
      : `rgba(115, 160, 255, ${0.1 + 0.18 * cur})`;
    ctx.lineWidth = isMain ? 12 : 2.5 + cur * 5.5;
    ctx.beginPath();
    ctx.moveTo(p0.x, p0.y);
    ctx.lineTo(p1.x, p1.y);
    ctx.stroke();
  }

  // Pass 2: crisp cyan-white core weighted by segment current
  for (let i = 0; i < segmentCount; i++) {
    const base = i * 6;
    const p0 = map(segments[base], segments[base + 1]);
    const p1 = map(segments[base + 2], segments[base + 3]);
    const cur = segments[base + 4];
    const isMain = segments[base + 5] > 0.5;
    ctx.strokeStyle = isMain
      ? "#ffffff"
      : `rgba(215, 232, 255, ${0.42 + 0.55 * cur})`;
    ctx.lineWidth = isMain ? 3.2 : 0.9 + cur * 1.9;
    ctx.beginPath();
    ctx.moveTo(p0.x, p0.y);
    ctx.lineTo(p1.x, p1.y);
    ctx.stroke();
  }

  // Bright impact flare at strike point
  if (snap.readouts.contacted) {
    const sp = map(snap.readouts.strikeX, snap.readouts.strikeY);
    const flare = ctx.createRadialGradient(sp.x, sp.y, 1, sp.x, sp.y, 26);
    flare.addColorStop(0, "rgba(255, 255, 255, 0.95)");
    flare.addColorStop(0.35, "rgba(165, 210, 255, 0.55)");
    flare.addColorStop(1, "rgba(120, 165, 255, 0)");
    ctx.fillStyle = flare;
    ctx.beginPath();
    ctx.arc(sp.x, sp.y, 26, 0, Math.PI * 2);
    ctx.fill();
  }
  ctx.restore();
}
