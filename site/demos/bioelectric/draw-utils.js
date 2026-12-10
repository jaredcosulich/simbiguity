/**
 * Pure color, grid-sampling, and canvas annotation primitives shared across
 * the Bioelectric Engine visualizers.
 */

export function divergingColor(t, palette) {
  const c = Math.max(-1, Math.min(1, t));
  if (palette === "meg") {
    // Teal (-) -> near-white (0) -> Plum/Magenta (+)
    if (c >= 0) {
      return [
        Math.round(248 + (156 - 248) * c),
        Math.round(249 + (39 - 249) * c),
        Math.round(252 + (176 - 252) * c),
      ];
    }
    const a = -c;
    return [
      Math.round(248 + (0 - 248) * a),
      Math.round(249 + (137 - 249) * a),
      Math.round(252 + (123 - 252) * a),
    ];
  }
  // EEG: Cobalt blue (-) -> near-white (0) -> Vermilion red (+)
  if (c >= 0) {
    return [
      Math.round(249 + (214 - 249) * c),
      Math.round(248 + (48 - 248) * c),
      Math.round(246 + (49 - 246) * c),
    ];
  }
  const a = -c;
  return [
    Math.round(249 + (25 - 249) * a),
    Math.round(248 + (113 - 248) * a),
    Math.round(246 + (194 - 246) * a),
  ];
}

export function gridMaxAbs(grid) {
  let maxAbs = 0;
  for (let i = 0; i < grid.length; i++) {
    const val = grid[i];
    if (Number.isFinite(val)) {
      const a = Math.abs(val);
      if (a > maxAbs) maxAbs = a;
    }
  }
  return maxAbs;
}

export function bilinearSampleGrid(grid, gridRes, u, v) {
  if (gridRes <= 0 || u * u + v * v > 1.0) return null;
  const gx = ((u + 1) * 0.5) * gridRes - 0.5;
  const gy = ((v + 1) * 0.5) * gridRes - 0.5;
  const x0 = Math.max(0, Math.min(gridRes - 1, Math.floor(gx)));
  const y0 = Math.max(0, Math.min(gridRes - 1, Math.floor(gy)));
  const x1 = Math.min(gridRes - 1, x0 + 1);
  const y1 = Math.min(gridRes - 1, y0 + 1);
  const fx = Math.max(0, Math.min(1, gx - x0));
  const fy = Math.max(0, Math.min(1, gy - y0));

  const samples = [
    [grid[y0 * gridRes + x0], (1 - fx) * (1 - fy)],
    [grid[y0 * gridRes + x1], fx * (1 - fy)],
    [grid[y1 * gridRes + x0], (1 - fx) * fy],
    [grid[y1 * gridRes + x1], fx * fy],
  ];
  let val = 0;
  let wSum = 0;
  for (const [sv, sw] of samples) {
    if (Number.isFinite(sv)) {
      val += sv * sw;
      wSum += sw;
    }
  }
  return wSum === 0 ? null : val / wSum;
}

export function drawArrow(ctx, x1, y1, x2, y2, color, haloColor) {
  const angle = Math.atan2(y2 - y1, x2 - x1);
  const head = 8;
  const drawPath = () => {
    ctx.beginPath();
    ctx.moveTo(x1, y1);
    ctx.lineTo(x2, y2);
    ctx.moveTo(x2, y2);
    ctx.lineTo(x2 - head * Math.cos(angle - 0.5), y2 - head * Math.sin(angle - 0.5));
    ctx.moveTo(x2, y2);
    ctx.lineTo(x2 - head * Math.cos(angle + 0.5), y2 - head * Math.sin(angle + 0.5));
    ctx.stroke();
  };
  if (haloColor) {
    ctx.strokeStyle = haloColor;
    ctx.lineWidth = 5;
    ctx.lineCap = "round";
    drawPath();
  }
  ctx.strokeStyle = color;
  ctx.lineWidth = 2.5;
  ctx.lineCap = "round";
  drawPath();
}

export function drawColorbar(ctx, cx, y, barW, palette, scale, unit, isZero) {
  const barH = 8;
  const bx = cx - barW / 2;
  for (let i = 0; i < barW; i++) {
    const t = -1 + (2 * i) / barW;
    const [r, g, b] = divergingColor(t, palette);
    ctx.fillStyle = `rgb(${r},${g},${b})`;
    ctx.fillRect(bx + i, y, 1.5, barH);
  }
  ctx.strokeStyle = "#adb5bd";
  ctx.lineWidth = 1;
  ctx.strokeRect(bx, y, barW, barH);
  ctx.fillStyle = "#495057";
  ctx.font = "11px monospace";
  ctx.textAlign = "left";
  ctx.fillText(isZero ? `0.0 ${unit}` : `-${scale.toFixed(1)} ${unit}`, bx, y + 18);
  ctx.textAlign = "center";
  ctx.fillText("0", cx, y + 18);
  ctx.textAlign = "right";
  ctx.fillText(isZero ? `0.0 ${unit}` : `+${scale.toFixed(1)} ${unit}`, bx + barW, y + 18);
}
