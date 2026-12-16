// 2D Canvas renderer for the four simbiguity-stigmergy scenes.

function clamp01(v) {
  return v <= 0 ? 0 : v >= 1 ? 1 : v;
}

function renderTrailBitmap(ctx, width, height, trailA, trailB, obstacles, scene) {
  const off = document.createElement("canvas");
  off.width = width;
  off.height = height;
  const octx = off.getContext("2d");
  const img = octx.createImageData(width, height);
  const px = img.data;

  const isSlime = scene === "slime-mould";
  const hasB = trailB && trailB.length === width * height;

  for (let i = 0; i < width * height; i++) {
    const p = i * 4;
    if (obstacles && obstacles[i]) {
      // Crisp slate rock wall
      px[p] = 35;
      px[p + 1] = 44;
      px[p + 2] = 58;
      px[p + 3] = 255;
      continue;
    }

    if (isSlime) {
      const v = clamp01(Math.pow(trailA[i] / 12.0, 0.72));
      px[p] = Math.round(11 + v * 244);
      px[p + 1] = Math.round(15 + v * 212);
      px[p + 2] = Math.round(20 + v * 48 * (1.0 - v * 0.45));
      px[p + 3] = 255;
    } else {
      const home = clamp01(Math.pow(trailA[i] / 9.0, 0.75));
      const food = hasB ? clamp01(Math.pow(trailB[i] / 8.0, 0.68)) : 0;
      const r = 13 + home * 32 + food * 238;
      const g = 19 + home * 145 + food * 150;
      const b = 26 + home * 195 + food * 18;
      px[p] = Math.min(255, Math.round(r));
      px[p + 1] = Math.min(255, Math.round(g));
      px[p + 2] = Math.min(255, Math.round(b));
      px[p + 3] = 255;
    }
  }

  octx.putImageData(img, 0, 0);
  ctx.imageSmoothingEnabled = true;
  ctx.drawImage(off, 0, 0, ctx.canvas.width, ctx.canvas.height);
}

function drawAnts(ctx, agents, agentCount, sx, sz) {
  const len = Math.max(3.2, sx * 0.65);
  for (let i = 0; i < agentCount; i++) {
    const off = i * 4;
    const x = agents[off] * sx;
    const z = agents[off + 1] * sz;
    const h = agents[off + 2];
    const carrying = agents[off + 3] > 0.5;
    const dx = Math.cos(h) * len;
    const dz = Math.sin(h) * len;

    ctx.strokeStyle = carrying ? "#fde047" : "#e2e8f0";
    ctx.lineWidth = carrying ? 2.1 : 1.5;
    ctx.beginPath();
    ctx.moveTo(x - dx * 0.6, z - dz * 0.6);
    ctx.lineTo(x + dx * 0.6, z + dz * 0.6);
    ctx.stroke();

    if (carrying) {
      ctx.fillStyle = "#4ade80";
      ctx.beginPath();
      ctx.arc(x + dx * 0.65, z + dz * 0.65, 2.0, 0, Math.PI * 2);
      ctx.fill();
    }
  }
}

function drawSlimeAgents(ctx, agents, agentCount, sx, sz) {
  ctx.fillStyle = "rgba(254, 240, 138, 0.32)";
  const r = Math.max(1.0, sx * 0.14);
  for (let i = 0; i < agentCount; i++) {
    const off = i * 4;
    ctx.fillRect(agents[off] * sx - r * 0.5, agents[off + 1] * sz - r * 0.5, r, r);
  }
}

function drawMarkers(ctx, markers, markerCount, sx, sz) {
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.font = `600 ${Math.max(11, Math.round(sx * 1.45))}px system-ui, sans-serif`;

  for (let i = 0; i < markerCount; i++) {
    const off = i * 5;
    const x = markers[off] * sx;
    const z = markers[off + 1] * sz;
    const rad = markers[off + 2] * sx;
    const kind = Math.round(markers[off + 3]);

    if (kind === 0) {
      // Nest
      ctx.fillStyle = "rgba(56, 189, 248, 0.22)";
      ctx.strokeStyle = "#38bdf8";
      ctx.lineWidth = 2.2;
      ctx.beginPath();
      ctx.arc(x, z, rad, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
      ctx.fillStyle = "#e0f2fe";
      ctx.fillText("NEST", x, z);
    } else if (kind === 1) {
      // Food source
      ctx.fillStyle = "rgba(34, 197, 94, 0.28)";
      ctx.strokeStyle = "#4ade80";
      ctx.lineWidth = 2.2;
      ctx.beginPath();
      ctx.arc(x, z, rad, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
      ctx.fillStyle = "#dcfce7";
      ctx.fillText("FOOD", x, z);
    } else if (kind === 2) {
      // Oat flake
      ctx.fillStyle = "#fef3c7";
      ctx.strokeStyle = "#d97706";
      ctx.lineWidth = 1.8;
      ctx.beginPath();
      ctx.arc(x, z, Math.max(6, rad * 0.75), 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    } else if (kind === 3 || kind === 4) {
      // Maze source / sink with opaque badge backing for crisp legibility
      const isSource = kind === 3;
      ctx.fillStyle = isSource ? "#0c4a6e" : "#14532d";
      ctx.strokeStyle = isSource ? "#38bdf8" : "#4ade80";
      ctx.lineWidth = 2.6;
      ctx.beginPath();
      ctx.arc(x, z, Math.max(12, rad * 0.9), 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
      ctx.fillStyle = "#ffffff";
      ctx.fillText(isSource ? "IN" : "OUT", x, z);
    }
  }
}

function drawDoubleBridgeLabels(ctx, sx, sz, ratio) {
  ctx.save();
  ctx.font = `600 ${Math.max(11, Math.round(sx * 1.45))}px system-ui, sans-serif`;
  ctx.textAlign = "center";
  ctx.fillStyle = "rgba(253, 224, 71, 0.9)";
  ctx.fillText("Short branch (1.0×)", 48 * sx, 4.3 * sz);
  ctx.fillStyle = "rgba(148, 163, 184, 0.92)";
  ctx.fillText(`Long branch (${ratio.toFixed(1)}×)`, 48 * sx, 60.5 * sz);
  ctx.restore();
}

function drawMazeScene(ctx, snapshot, sx, sz) {
  const { width, height, tubes, tubeCount, markers, markerCount, readouts } = snapshot;
  const cw = ctx.canvas.width;
  const ch = ctx.canvas.height;

  // Dark maze wall background
  ctx.fillStyle = "#0f172a";
  ctx.fillRect(0, 0, cw, ch);

  // Subtle carved corridor backdrop along every tube edge
  ctx.lineCap = "round";
  ctx.strokeStyle = "#1e293b";
  ctx.lineWidth = Math.max(14, sx * 4.4);
  for (let i = 0; i < tubeCount; i++) {
    const o = i * 7;
    ctx.beginPath();
    ctx.moveTo(tubes[o] * sx, tubes[o + 1] * sz);
    ctx.lineTo(tubes[o + 2] * sx, tubes[o + 3] * sz);
    ctx.stroke();
  }

  // Adaptive Physarum tubes: width and luminance scale with conductivity D_ij
  const maxD = Math.max(readouts.maxConductivity || 1e-6, 1e-6);
  for (let i = 0; i < tubeCount; i++) {
    const o = i * 7;
    const x0 = tubes[o] * sx;
    const z0 = tubes[o + 1] * sz;
    const x1 = tubes[o + 2] * sx;
    const z1 = tubes[o + 3] * sz;
    const d = tubes[o + 4];
    const norm = clamp01(d / maxD);

    if (norm < 0.02) {
      ctx.strokeStyle = "rgba(100, 116, 139, 0.32)";
      ctx.lineWidth = 1.6;
    } else {
      const alpha = 0.28 + 0.72 * Math.pow(norm, 0.55);
      const r = Math.round(180 + 72 * norm);
      const g = Math.round(135 + 80 * norm);
      const b = Math.round(40 * (1 - norm * 0.6));
      ctx.strokeStyle = `rgba(${r}, ${g}, ${b}, ${alpha.toFixed(3)})`;
      ctx.lineWidth = 2.0 + Math.pow(norm, 0.6) * Math.max(9, sx * 1.45);
    }
    ctx.beginPath();
    ctx.moveTo(x0, z0);
    ctx.lineTo(x1, z1);
    ctx.stroke();

    // Bright core filament for active tubes
    if (norm >= 0.05) {
      ctx.strokeStyle = `rgba(254, 249, 195, ${(0.45 + 0.5 * norm).toFixed(3)})`;
      ctx.lineWidth = Math.max(1.2, norm * 3.0);
      ctx.beginPath();
      ctx.moveTo(x0, z0);
      ctx.lineTo(x1, z1);
      ctx.stroke();
    }
  }

  // Node junction dots
  ctx.fillStyle = "#334155";
  const seen = new Set();
  for (let i = 0; i < tubeCount; i++) {
    const o = i * 7;
    for (const [nx, nz] of [
      [tubes[o], tubes[o + 1]],
      [tubes[o + 2], tubes[o + 3]],
    ]) {
      const key = `${nx},${nz}`;
      if (!seen.has(key)) {
        seen.add(key);
        ctx.beginPath();
        ctx.arc(nx * sx, nz * sz, Math.max(2.5, sx * 0.35), 0, Math.PI * 2);
        ctx.fill();
      }
    }
  }

  drawMarkers(ctx, markers, markerCount, sx, sz);

  // Clean scale bar note
  ctx.fillStyle = "rgba(148, 163, 184, 0.85)";
  ctx.font = `500 ${Math.max(11, Math.round(sx * 1.2))}px system-ui, sans-serif`;
  ctx.textAlign = "left";
  ctx.fillText(`Nakagaki corridor lattice (${width}×${height} m frame)`, 12, ch - 12);
}

export function renderStigmergyCanvas(canvas, snapshot, scene) {
  const ctx = canvas.getContext("2d");
  if (!ctx || !snapshot || snapshot.width === 0 || snapshot.height === 0) return;

  const sx = canvas.width / snapshot.width;
  const sz = canvas.height / snapshot.height;

  if (scene === "maze") {
    drawMazeScene(ctx, snapshot, sx, sz);
    return;
  }

  renderTrailBitmap(
    ctx,
    snapshot.width,
    snapshot.height,
    snapshot.trailA,
    snapshot.trailB,
    snapshot.obstacles,
    scene,
  );

  if (scene === "slime-mould") {
    drawSlimeAgents(ctx, snapshot.agents, snapshot.agentCount, sx, sz);
  } else {
    drawAnts(ctx, snapshot.agents, snapshot.agentCount, sx, sz);
  }

  drawMarkers(ctx, snapshot.markers, snapshot.markerCount, sx, sz);

  if (scene === "double-bridge") {
    drawDoubleBridgeLabels(ctx, sx, sz, snapshot.readouts.branchRatio || 2.0);
  }
}
