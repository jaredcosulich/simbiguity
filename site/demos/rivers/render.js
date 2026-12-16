// Longitudinal water-surface and bed elevation profile helper for the 3D Rivers demo.

/**
 * Samples the centerline (`z = floor(height / 2)`) bed elevation, water surface
 * elevation (`bed + depth`), and Froude number from a river snapshot.
 */
export function sampleCenterlineProfile(snapshot) {
  const width = snapshot?.width | 0;
  const height = snapshot?.height | 0;
  const cellSize = Number.isFinite(snapshot?.cellSize) && snapshot.cellSize > 0
    ? snapshot.cellSize
    : 1.0;

  if (width <= 0 || height <= 0 || !snapshot.bed || !snapshot.depth) {
    return {
      xMeters: [],
      bed: [],
      surface: [],
      froude: [],
      minElev: 0,
      maxElev: 1,
    };
  }

  const row = Math.floor(height / 2);
  const xMeters = new Array(width);
  const bed = new Array(width);
  const surface = new Array(width);
  const froude = new Array(width);
  let minElev = Infinity;
  let maxElev = -Infinity;

  for (let x = 0; x < width; x++) {
    const idx = row * width + x;
    const b = Number.isFinite(snapshot.bed[idx]) ? snapshot.bed[idx] : 0;
    const d = Number.isFinite(snapshot.depth[idx]) ? Math.max(0, snapshot.depth[idx]) : 0;
    const s = b + d;
    xMeters[x] = x * cellSize;
    bed[x] = b;
    surface[x] = s;
    froude[x] = Number.isFinite(snapshot.froude?.[idx]) ? snapshot.froude[idx] : 0;
    if (b < minElev) minElev = b;
    if (s > maxElev) maxElev = s;
  }

  if (!Number.isFinite(minElev) || maxElev - minElev < 1e-3) {
    minElev = Number.isFinite(minElev) ? minElev : 0;
    maxElev = minElev + 1;
  }

  return { xMeters, bed, surface, froude, minElev, maxElev };
}

/**
 * Renders a compact longitudinal bed and water-surface profile onto a 2D canvas,
 * highlighting supercritical (`Fr > 1`) hydraulic-jump zones in warm whitewater gold.
 */
export function renderProfileCanvas(canvas, snapshot) {
  if (!canvas || !snapshot) return;
  const ctx = canvas.getContext?.("2d");
  if (!ctx) return;

  const profile = sampleCenterlineProfile(snapshot);
  const n = profile.bed.length;
  const w = canvas.width || 250;
  const h = canvas.height || 110;

  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = "#16202b";
  ctx.fillRect(0, 0, w, h);

  if (n < 2) return;

  const padL = 8;
  const padR = 8;
  const padT = 16;
  const padB = 14;
  const plotW = Math.max(1, w - padL - padR);
  const plotH = Math.max(1, h - padT - padB);
  const span = Math.max(profile.maxElev - profile.minElev, 0.25);

  const px = (i) => padL + (i / (n - 1)) * plotW;
  const py = (elev) => padT + (1 - (elev - profile.minElev) / span) * plotH;

  // Water body fill between water surface and bed.
  ctx.beginPath();
  ctx.moveTo(px(0), py(profile.surface[0]));
  for (let i = 1; i < n; i++) ctx.lineTo(px(i), py(profile.surface[i]));
  for (let i = n - 1; i >= 0; i--) ctx.lineTo(px(i), py(profile.bed[i]));
  ctx.closePath();
  ctx.fillStyle = "rgba(52, 168, 214, 0.62)";
  ctx.fill();

  // Terrain bed polygon.
  ctx.beginPath();
  ctx.moveTo(px(0), h - padB);
  for (let i = 0; i < n; i++) ctx.lineTo(px(i), py(profile.bed[i]));
  ctx.lineTo(px(n - 1), h - padB);
  ctx.closePath();
  ctx.fillStyle = "#6e614e";
  ctx.fill();

  // Water surface line (cool cyan for subcritical, bright gold/white for Fr > 1 jumps).
  ctx.lineWidth = 1.75;
  for (let i = 1; i < n; i++) {
    const depthHere = profile.surface[i] - profile.bed[i];
    if (depthHere <= 0.015) continue;
    ctx.strokeStyle = profile.froude[i] >= 1.0 ? "#f8d464" : "#8ce6ff";
    ctx.beginPath();
    ctx.moveTo(px(i - 1), py(profile.surface[i - 1]));
    ctx.lineTo(px(i), py(profile.surface[i]));
    ctx.stroke();
  }

  ctx.fillStyle = "#dbe7f3";
  ctx.font = "10px system-ui, sans-serif";
  ctx.fillText("Centerline profile (Fr > 1 gold)", padL, 11);
}
