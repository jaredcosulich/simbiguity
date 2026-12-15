// network-view.js — renders the village of contact-linked villagers (single or side-by-side).

const COLOR_SUSCEPTIBLE = "#64748b";
const COLOR_EXPOSED = "#ea580c";
const COLOR_INFECTED = "#dc2626";
const COLOR_RECOVERED = "#0d9488";
const COLOR_VACCINATED = "#d97706";

function statusColor(code) {
  switch (code & 0x7f) {
    case 1:
      return COLOR_EXPOSED;
    case 2:
      return COLOR_INFECTED;
    case 3:
      return COLOR_RECOVERED;
    case 4:
      return COLOR_VACCINATED;
    default:
      return COLOR_SUSCEPTIBLE;
  }
}

function drawSingleVillage(ctx, box, geom, statuses, label, subtitle, compactHeader = false) {
  const { x, y, w, h } = box;
  const padTop = compactHeader ? 46 : 36;
  const padSide = 18;
  const padBottom = 16;
  const cx = x + w * 0.5;
  const cy = y + padTop + (h - padTop - padBottom) * 0.5;
  const radius = Math.min(w - padSide * 2, h - padTop - padBottom) * 0.48;

  // Panel background
  ctx.fillStyle = "#fbfaf7";
  ctx.fillRect(x, y, w, h);

  // Header bar inside panel
  ctx.fillStyle = "#1a1e26";
  ctx.font = compactHeader
    ? "600 12.5px system-ui, -apple-system, sans-serif"
    : "600 13px system-ui, -apple-system, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText(label, x + 12, y + 18);

  if (subtitle) {
    ctx.fillStyle = "#58606f";
    ctx.font = "500 11.5px system-ui, -apple-system, sans-serif";
    if (compactHeader) {
      ctx.textAlign = "left";
      ctx.fillText(subtitle, x + 12, y + 34);
    } else {
      ctx.textAlign = "right";
      ctx.fillText(subtitle, x + w - 12, y + 18);
    }
  }

  const { nodeCount, edgeCount, positions, edges } = geom;

  // 1. Calm contact edges first
  ctx.lineWidth = 0.85;
  ctx.strokeStyle = "rgba(100, 116, 139, 0.17)";
  ctx.beginPath();
  for (let e = 0; e < edgeCount; e++) {
    const u = edges[e * 2];
    const v = edges[e * 2 + 1];
    const su = statuses[u] & 0x7f;
    const sv = statuses[v] & 0x7f;
    if ((su === 2 && sv === 0) || (sv === 2 && su === 0)) continue;
    ctx.moveTo(cx + positions[u * 3] * radius, cy + positions[u * 3 + 1] * radius);
    ctx.lineTo(cx + positions[v * 3] * radius, cy + positions[v * 3 + 1] * radius);
  }
  ctx.stroke();

  // 2. Active transmission frontier edges (infected -> susceptible)
  ctx.lineWidth = 1.45;
  ctx.strokeStyle = "rgba(220, 38, 38, 0.45)";
  ctx.beginPath();
  for (let e = 0; e < edgeCount; e++) {
    const u = edges[e * 2];
    const v = edges[e * 2 + 1];
    const su = statuses[u] & 0x7f;
    const sv = statuses[v] & 0x7f;
    if ((su === 2 && sv === 0) || (sv === 2 && su === 0)) {
      ctx.moveTo(cx + positions[u * 3] * radius, cy + positions[u * 3 + 1] * radius);
      ctx.lineTo(cx + positions[v * 3] * radius, cy + positions[v * 3 + 1] * radius);
    }
  }
  ctx.stroke();

  // 3. Draw villagers sized by degree so hubs are prominent
  for (let i = 0; i < nodeCount; i++) {
    const px = cx + positions[i * 3] * radius;
    const py = cy + positions[i * 3 + 1] * radius;
    const deg = positions[i * 3 + 2];
    const raw = statuses[i];
    const st = raw & 0x7f;
    const isolated = (raw & 0x80) !== 0;

    const r = Math.min(10.5, 3.2 + Math.sqrt(deg) * 1.15);

    if (st === 2) {
      // Subtle glow halo for infectious individuals
      ctx.beginPath();
      ctx.arc(px, py, r + 3.2, 0, Math.PI * 2);
      ctx.fillStyle = "rgba(220, 38, 38, 0.18)";
      ctx.fill();
    }

    ctx.beginPath();
    ctx.arc(px, py, r, 0, Math.PI * 2);
    ctx.fillStyle = statusColor(st);
    ctx.fill();

    if (st === 4) {
      // Gold-white shield ring for vaccinated villagers
      ctx.lineWidth = 1.6;
      ctx.strokeStyle = "#ffffff";
      ctx.stroke();
      ctx.beginPath();
      ctx.arc(px, py, r + 1.4, 0, Math.PI * 2);
      ctx.lineWidth = 1.2;
      ctx.strokeStyle = "#b45309";
      ctx.stroke();
    } else if (isolated) {
      ctx.lineWidth = 2.0;
      ctx.strokeStyle = "#111827";
      ctx.stroke();
    } else {
      ctx.lineWidth = 0.9;
      ctx.strokeStyle = "rgba(255,255,255,0.85)";
      ctx.stroke();
    }
  }

  return { cx, cy, radius };
}

/**
 * Draws the village contact network canvas (single view or split comparison view).
 * Returns hit-test geometry so clicks map directly to `PersonId`.
 */
export function drawVillage(canvas, geom, snap, state) {
  if (!canvas || !geom || !snap) return null;
  const dpr = Math.min((typeof window !== "undefined" && window.devicePixelRatio) || 1, 2);
  const cssW = canvas.clientWidth || 760;
  const cssH = canvas.clientHeight || 475;
  if (canvas.width !== Math.round(cssW * dpr) || canvas.height !== Math.round(cssH * dpr)) {
    canvas.width = Math.round(cssW * dpr);
    canvas.height = Math.round(cssH * dpr);
  }
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;

  ctx.save();
  ctx.scale(dpr, dpr);
  ctx.clearRect(0, 0, cssW, cssH);

  const r = snap.readouts;
  const split = state.scene === "vaccination" || state.scene === "distancing";

  if (!split) {
    const title =
      state.scene === "fizzle"
        ? `Small town (N=${Math.round(r.population)}, R₀=${r.r0.toFixed(2)}, seed ${state.seed})`
        : `Village contacts (N=${Math.round(r.population)}, ⟨k⟩=${r.meanDegree.toFixed(1)})`;
    const sub = `I=${Math.round(r.infected)} · R=${Math.round(r.recovered)} · V=${Math.round(r.vaccinated)}`;
    const hit = drawSingleVillage(
      ctx,
      { x: 0, y: 0, w: cssW, h: cssH },
      geom,
      snap.statuses,
      title,
      sub,
    );
    ctx.restore();
    return { split: false, panels: [hit] };
  }

  const halfW = cssW * 0.5;
  const leftLabel =
    state.scene === "vaccination"
      ? `Random vaccination (${Math.round(state.vax * 100)}%)`
      : `Distancing (${Math.round(state.dist * 100)}% tx, ${Math.round(state.isolate * 100)}% iso)`;
  const rightLabel =
    state.scene === "vaccination"
      ? `${state.strategy === "ring" ? "Ring" : "Hub-targeted"} vaccination (${Math.round(state.vax * 100)}%)`
      : "Unmitigated baseline (100% tx)";

  const leftSub = `Ever infected: ${Math.round(r.totalEverInfected)} (peak ${Math.round(r.peakInfected)})`;
  const rightSub = `Ever infected: ${Math.round(r.cmpTotalEverInfected)} (peak ${Math.round(r.cmpPeakInfected)})`;

  const leftHit = drawSingleVillage(
    ctx,
    { x: 0, y: 0, w: halfW - 1, h: cssH },
    geom,
    snap.statuses,
    leftLabel,
    leftSub,
    true,
  );
  const rightHit = drawSingleVillage(
    ctx,
    { x: halfW + 1, y: 0, w: halfW - 1, h: cssH },
    geom,
    snap.cmpStatuses,
    rightLabel,
    rightSub,
    true,
  );

  // Clean vertical divider
  ctx.strokeStyle = "#dfdcd3";
  ctx.lineWidth = 1.5;
  ctx.beginPath();
  ctx.moveTo(halfW, 8);
  ctx.lineTo(halfW, cssH - 8);
  ctx.stroke();

  ctx.restore();
  return { split: true, halfW, panels: [leftHit, rightHit] };
}

/** Finds the closest `PersonId` within `maxDistPx` of a canvas pointer event. */
export function pickVillager(hitLayout, geom, offsetX, offsetY, maxDistPx = 18) {
  if (!hitLayout || !geom) return null;
  const panel =
    hitLayout.split && offsetX >= hitLayout.halfW ? hitLayout.panels[1] : hitLayout.panels[0];
  if (!panel) return null;

  let bestId = null;
  let bestD2 = maxDistPx * maxDistPx;
  const { nodeCount, positions } = geom;
  for (let i = 0; i < nodeCount; i++) {
    const px = panel.cx + positions[i * 3] * panel.radius;
    const py = panel.cy + positions[i * 3 + 1] * panel.radius;
    const dx = px - offsetX;
    const dy = py - offsetY;
    const d2 = dx * dx + dy * dy;
    if (d2 < bestD2) {
      bestD2 = d2;
      bestId = i;
    }
  }
  return bestId;
}
