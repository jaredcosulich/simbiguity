// Village silhouette, lightning rod, house, and IEC 62305 rolling-sphere overlay layers.

/** Draws the rolling-sphere protection envelope and tangent sphere arc. */
export function drawRollingSphereOverlay(ctx, snap, map, sphereRadius, scene) {
  const { width, cellSize, envelope, structures, structureCount } = snap;
  if (!envelope || envelope.length === 0) return;

  ctx.save();
  ctx.beginPath();
  const firstGround = map(0, 0);
  ctx.moveTo(firstGround.x, firstGround.y);
  for (let x = 0; x < width; x++) {
    const pt = map(x * cellSize, envelope[x]);
    ctx.lineTo(pt.x, pt.y);
  }
  const lastGround = map((width - 1) * cellSize, 0);
  ctx.lineTo(lastGround.x, lastGround.y);
  ctx.closePath();
  ctx.fillStyle = "rgba(56, 211, 159, 0.17)";
  ctx.fill();

  ctx.beginPath();
  for (let x = 0; x < width; x++) {
    const pt = map(x * cellSize, envelope[x]);
    if (x === 0) ctx.moveTo(pt.x, pt.y);
    else ctx.lineTo(pt.x, pt.y);
  }
  ctx.strokeStyle = "rgba(92, 240, 190, 0.85)";
  ctx.lineWidth = 2;
  ctx.setLineDash([6, 4]);
  ctx.stroke();
  ctx.setLineDash([]);

  if (structureCount > 0) {
    const rodX = 0.5 * (structures[1] + structures[2]);
    const rodH = structures[3];
    const hEff = Math.min(rodH, sphereRadius);
    const dMax = Math.sqrt(Math.max(0, 2 * sphereRadius * hEff - hEff * hEff));
    const cxWorld = rodX + dMax;
    const cyWorld = sphereRadius;
    const center = map(cxWorld, cyWorld);
    const rPx = sphereRadius * center.scale;

    ctx.beginPath();
    ctx.arc(center.x, center.y, rPx, 0, Math.PI * 2);
    ctx.strokeStyle = "rgba(255, 214, 102, 0.78)";
    ctx.lineWidth = 1.75;
    ctx.stroke();

    const tip = map(rodX, rodH);
    ctx.beginPath();
    ctx.moveTo(center.x, center.y);
    ctx.lineTo(tip.x, tip.y);
    ctx.strokeStyle = "rgba(255, 214, 102, 0.55)";
    ctx.lineWidth = 1.25;
    ctx.stroke();

    ctx.fillStyle = "rgba(255, 232, 160, 0.95)";
    ctx.font = "600 12px system-ui, sans-serif";
    const labelX = Math.min(center.x - 18, ctx.canvas.width - 96);
    const labelY = Math.max(center.y + 4, 24);
    ctx.fillText(`R = ${Math.round(sphereRadius)} m`, labelX, labelY);

    if (scene === "rod") {
      ctx.fillStyle = "rgba(130, 248, 204, 0.95)";
      const pLabel = map(rodX + 6, 3.5);
      ctx.fillText("Protected zone", pLabel.x, pLabel.y);
    }
  }
  ctx.restore();
}

/** Draws ground profile and grounded structures for the `storm` and `rod` scenes. */
export function drawVillageStructures(ctx, snap, map, scene) {
  const { structures, structureCount, readouts } = snap;
  const g0 = map(0, 0);
  const g1 = map((snap.width - 1) * snap.cellSize, 0);

  ctx.fillStyle = "#10191e";
  ctx.fillRect(0, g0.y, ctx.canvas.width, ctx.canvas.height - g0.y);
  ctx.strokeStyle = "rgba(120, 155, 130, 0.35)";
  ctx.lineWidth = 1.5;
  ctx.beginPath();
  ctx.moveTo(0, g0.y);
  ctx.lineTo(ctx.canvas.width, g1.y);
  ctx.stroke();

  if (scene === "storm") {
    for (let i = 0; i < structureCount; i++) {
      const id = Math.round(structures[i * 4]);
      const xMin = structures[i * 4 + 1];
      const xMax = structures[i * 4 + 2];
      const topY = structures[i * 4 + 3];
      const bl = map(xMin, 0);
      const tr = map(xMax, topY);
      const struck = readouts.struckStructureId === id;

      if (id === 1) {
        const midX = 0.5 * (bl.x + tr.x);
        const towerTop = map(xMin, topY * 0.52).y;
        ctx.fillStyle = struck ? "#465578" : "#242c3f";
        ctx.fillRect(bl.x, towerTop, tr.x - bl.x, bl.y - towerTop);
        ctx.beginPath();
        ctx.moveTo(bl.x - 1, towerTop);
        ctx.lineTo(midX, tr.y);
        ctx.lineTo(tr.x + 1, towerTop);
        ctx.closePath();
        ctx.fillStyle = struck ? "#6a80b0" : "#313c54";
        ctx.fill();
        ctx.strokeStyle = struck ? "#e8f4ff" : "#8998b8";
        ctx.lineWidth = 1.6;
        ctx.beginPath();
        ctx.moveTo(midX, tr.y);
        ctx.lineTo(midX, tr.y - 7);
        ctx.stroke();
      } else if (id === 5) {
        const midX = 0.5 * (bl.x + tr.x);
        const trunkTop = map(xMin, topY * 0.45).y;
        ctx.strokeStyle = "#3a2e25";
        ctx.lineWidth = 4;
        ctx.beginPath();
        ctx.moveTo(midX, bl.y);
        ctx.lineTo(midX, trunkTop);
        ctx.stroke();
        ctx.fillStyle = struck ? "#3b5944" : "#1c3326";
        ctx.beginPath();
        ctx.arc(
          midX,
          tr.y + (trunkTop - tr.y) * 0.45,
          Math.max(10, (trunkTop - tr.y) * 0.55),
          0,
          Math.PI * 2,
        );
        ctx.fill();
      } else {
        const eaveY = map(xMin, topY * 0.68).y;
        ctx.fillStyle = struck ? "#4e5b73" : "#273044";
        ctx.fillRect(bl.x, eaveY, tr.x - bl.x, bl.y - eaveY);
        ctx.beginPath();
        ctx.moveTo(bl.x - 2, eaveY);
        ctx.lineTo(0.5 * (bl.x + tr.x), tr.y);
        ctx.lineTo(tr.x + 2, eaveY);
        ctx.closePath();
        ctx.fillStyle = "#39303b";
        ctx.fill();
        ctx.fillStyle = "rgba(255, 205, 110, 0.8)";
        const winW = Math.max(3, (tr.x - bl.x) * 0.14);
        ctx.fillRect(bl.x + (tr.x - bl.x) * 0.25, eaveY + 6, winW, winW * 1.2);
        ctx.fillRect(bl.x + (tr.x - bl.x) * 0.62, eaveY + 6, winW, winW * 1.2);
      }
    }
  } else if (scene === "rod") {
    for (let i = 0; i < structureCount; i++) {
      const id = Math.round(structures[i * 4]);
      const xMin = structures[i * 4 + 1];
      const xMax = structures[i * 4 + 2];
      const topY = structures[i * 4 + 3];
      const bl = map(xMin, 0);
      const tr = map(xMax, topY);
      const midX = 0.5 * (bl.x + tr.x);

      if (id === 1) {
        ctx.strokeStyle = "#d99b52";
        ctx.lineWidth = 3.5;
        ctx.beginPath();
        ctx.moveTo(midX, bl.y);
        ctx.lineTo(midX, tr.y);
        ctx.stroke();
        ctx.fillStyle = "#ffd685";
        ctx.beginPath();
        ctx.arc(midX, tr.y, 4, 0, Math.PI * 2);
        ctx.fill();
      } else {
        const eaveY = map(xMin, 6.0).y;
        const ok = readouts.houseProtected;
        ctx.fillStyle = ok ? "#29394e" : "#4a2730";
        ctx.fillRect(bl.x, eaveY, tr.x - bl.x, bl.y - eaveY);
        ctx.beginPath();
        ctx.moveTo(bl.x - 4, eaveY);
        ctx.lineTo(midX, tr.y);
        ctx.lineTo(tr.x + 4, eaveY);
        ctx.closePath();
        ctx.fillStyle = ok ? "#3c546e" : "#7c303a";
        ctx.fill();
        ctx.strokeStyle = ok ? "#6be0b0" : "#ff7a7a";
        ctx.lineWidth = 1.5;
        ctx.stroke();
        ctx.fillStyle = "rgba(255, 212, 128, 0.85)";
        const winW = Math.max(4, (tr.x - bl.x) * 0.16);
        ctx.fillRect(bl.x + (tr.x - bl.x) * 0.2, eaveY + 6, winW, winW * 1.2);
        ctx.fillRect(bl.x + (tr.x - bl.x) * 0.62, eaveY + 6, winW, winW * 1.2);
      }
    }
  }
}
