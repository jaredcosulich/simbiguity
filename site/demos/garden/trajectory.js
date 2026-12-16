// trajectory.js — 2D side-view trajectory plot for single-leaf flutter,
// heavy-leaf tumble, and autorotating maple samara drops computed in Rust.

const SERIES_STYLE = Object.freeze({
  0: { stroke: "#c98512", fill: "#e6a817", label: "Light leaf (flutter)" },
  1: { stroke: "#a82a16", fill: "#c83b22", label: "Heavy leaf (tumble)" },
  2: { stroke: "#2c6e49", fill: "#3c8d5e", label: "Maple samara (spin)" },
});

/**
 * Splits a flat Rust `[x, y, angle_rad, series_id]` Float32Array into
 * per-series point arrays. Pure and testable in Node without a DOM.
 */
export function splitTrajectorySeries(flat) {
  const bySeries = new Map();
  if (!flat || flat.length < 4) return bySeries;
  for (let i = 0; i + 3 < flat.length; i += 4) {
    const sid = Math.round(flat[i + 3]);
    let arr = bySeries.get(sid);
    if (!arr) {
      arr = [];
      bySeries.set(sid, arr);
    }
    arr.push({ x: flat[i], y: flat[i + 1], angle: flat[i + 2] });
  }
  return bySeries;
}

/**
 * Computes symmetric/padded world bounds `(minX, maxX, minY, maxY)` for the
 * 2D trajectory canvas so flutter oscillations and downwind glides fill the frame.
 */
export function trajectoryBounds(bySeries) {
  let minX = -1.2;
  let maxX = 1.2;
  let maxY = 4.2;
  for (const pts of bySeries.values()) {
    for (const p of pts) {
      if (p.x < minX) minX = p.x;
      if (p.x > maxX) maxX = p.x;
      if (p.y > maxY) maxY = p.y;
    }
  }
  const spanX = Math.max(2.4, maxX - minX);
  const padX = spanX * 0.14;
  return { minX: minX - padX, maxX: maxX + padX, minY: 0, maxY: maxY + 0.35 };
}

/**
 * Renders the Rust-computed single-drop `(x, y, angle)` trajectories onto
 * `canvas`, drawing oriented mini-plate segments along each path so flutter
 * rocking and end-over-end tumbling are immediately visible.
 */
export function drawFallTrajectory(canvas, flat) {
  if (!canvas) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const dpr = Math.min(2, window.devicePixelRatio || 1);
  const cssW = Math.max(180, canvas.clientWidth || 280);
  const cssH = Math.max(110, canvas.clientHeight || 156);
  const w = Math.round(cssW * dpr);
  const h = Math.round(cssH * dpr);
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }

  ctx.save();
  ctx.scale(dpr, dpr);
  ctx.clearRect(0, 0, cssW, cssH);
  ctx.fillStyle = "#fcfbf8";
  ctx.fillRect(0, 0, cssW, cssH);

  const bySeries = splitTrajectorySeries(flat);
  if (bySeries.size === 0) {
    ctx.restore();
    return;
  }

  const bounds = trajectoryBounds(bySeries);
  const padL = 28;
  const padR = 10;
  const padT = 10;
  const padB = 20;
  const plotW = Math.max(20, cssW - padL - padR);
  const plotH = Math.max(20, cssH - padT - padB);
  const toX = (x) => padL + ((x - bounds.minX) / (bounds.maxX - bounds.minX)) * plotW;
  const toY = (y) => padT + (1 - (y - bounds.minY) / (bounds.maxY - bounds.minY)) * plotH;

  // Subtle height grid and ground line.
  ctx.strokeStyle = "#ece7dc";
  ctx.lineWidth = 1;
  ctx.font = "10px system-ui, -apple-system, sans-serif";
  ctx.fillStyle = "#6c7382";
  ctx.textAlign = "right";
  ctx.textBaseline = "middle";
  for (let ym = 0; ym <= 4; ym += 2) {
    const py = toY(ym);
    ctx.beginPath();
    ctx.moveTo(padL, py);
    ctx.lineTo(cssW - padR, py);
    ctx.stroke();
    ctx.fillText(`${ym.toFixed(0)}m`, padL - 4, py);
  }

  // Release vertical reference x = 0.
  const x0 = toX(0);
  ctx.save();
  ctx.setLineDash([3, 3]);
  ctx.strokeStyle = "#d4cec2";
  ctx.beginPath();
  ctx.moveTo(x0, padT);
  ctx.lineTo(x0, padT + plotH);
  ctx.stroke();
  ctx.restore();

  // Meadow ground line.
  const gy = toY(0);
  ctx.strokeStyle = "#7a8d5a";
  ctx.lineWidth = 1.5;
  ctx.beginPath();
  ctx.moveTo(padL, gy);
  ctx.lineTo(cssW - padR, gy);
  ctx.stroke();

  // Draw each series curve + oriented plate / rotor ticks.
  for (const [sid, pts] of bySeries.entries()) {
    const style = SERIES_STYLE[sid] || SERIES_STYLE[0];
    ctx.strokeStyle = style.stroke;
    ctx.lineWidth = 1.75;
    ctx.beginPath();
    for (let i = 0; i < pts.length; i++) {
      const px = toX(pts[i].x);
      const py = toY(pts[i].y);
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.stroke();

    // Oriented plate / samara markers sampled evenly along the fall path.
    const stride = Math.max(1, Math.floor(pts.length / 16));
    ctx.strokeStyle = style.fill;
    ctx.lineWidth = 2.2;
    for (let i = 0; i < pts.length; i += stride) {
      const p = pts[i];
      const px = toX(p.x);
      const py = toY(p.y);
      const halfLen = sid === 2 ? 6.5 : 7.5;
      const ca = Math.cos(p.angle);
      const sa = Math.sin(p.angle);
      ctx.beginPath();
      if (sid === 2) {
        // Spinning samara: horizontal rotor disc bar + seed dot.
        ctx.moveTo(px - halfLen * ca, py - 2.0);
        ctx.lineTo(px + halfLen * ca, py + 2.0);
      } else {
        // Plate chord tilted at pitch angle theta.
        ctx.moveTo(px - halfLen * ca, py + halfLen * sa);
        ctx.lineTo(px + halfLen * ca, py - halfLen * sa);
      }
      ctx.stroke();
      if (sid === 2) {
        ctx.fillStyle = "#5c3b14";
        ctx.beginPath();
        ctx.arc(px, py, 2.0, 0, Math.PI * 2);
        ctx.fill();
      }
    }
  }

  // X-axis drift labels.
  ctx.fillStyle = "#6c7382";
  ctx.textAlign = "center";
  ctx.textBaseline = "top";
  ctx.fillText("0 m", x0, gy + 4);
  const rightX = Math.round(bounds.maxX - (bounds.maxX - bounds.minX) * 0.14);
  if (Math.abs(rightX) >= 1) {
    ctx.fillText(`${rightX} m`, toX(rightX), gy + 4);
  }
  ctx.restore();
}
