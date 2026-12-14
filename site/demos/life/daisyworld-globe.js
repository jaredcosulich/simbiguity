// daisyworld-globe.js — deterministic canvas illustration of Daisyworld:
// a lit planet populated with black and white daisy patches proportional to
// the Rust simulation's exact fractional coverages, beside a glowing star whose
// brightness reflects relative luminosity L.

const GOLDEN_ANGLE = Math.PI * (3 - Math.sqrt(5));
const PATCH_COUNT = 240;

/**
 * Computes deterministic Fibonacci-sphere surface patches classified into
 * `"black"`, `"white"`, or `"bare"` matching the given coverage fractions. Pure.
 * @param {number} blackCoverage
 * @param {number} whiteCoverage
 * @param {number} [count]
 */
export function buildDaisyPatches(blackCoverage, whiteCoverage, count = PATCH_COUNT) {
  const bFrac = Math.max(0, Math.min(1, Number(blackCoverage) || 0));
  const wFrac = Math.max(0, Math.min(1 - bFrac, Number(whiteCoverage) || 0));
  const nBlack = Math.round(bFrac * count);
  const nWhite = Math.round(wFrac * count);

  const raw = [];
  for (let i = 0; i < count; i++) {
    // Fibonacci hemisphere facing the viewer (z > 0)
    const t = (i + 0.5) / count;
    const r = Math.sqrt(t);
    const theta = i * GOLDEN_ANGLE;
    const x = r * Math.cos(theta);
    const y = r * Math.sin(theta);
    const z = Math.sqrt(Math.max(0, 1 - x * x - y * y));
    // Smooth deterministic meadow clustering field on the sphere
    const score =
      Math.sin(3.4 * x + 2.2 * y + 0.5) +
      0.65 * Math.cos(4.1 * y - 3.3 * z) +
      0.35 * Math.sin(6.8 * x - 5.2 * y + 2.1 * z);
    raw.push({ x, y, z, score, idx: i, kind: "bare" });
  }

  // Assign contiguous meadow clusters by sorted field score: lowest scores to
  // black daisies (absorbing sun), highest scores to white daisies (reflecting).
  const order = raw.slice().sort((a, b) => a.score - b.score || a.idx - b.idx);
  for (let k = 0; k < nBlack && k < order.length; k++) {
    order[k].kind = "black";
  }
  for (let k = 0; k < nWhite && k < order.length - nBlack; k++) {
    order[order.length - 1 - k].kind = "white";
  }
  return raw.map(({ x, y, z, kind }) => ({ x, y, z, kind }));
}

/**
 * Returns an RGB hex colour representing the planet's thermal atmosphere halo
 * from freezing blue (< 0 °C) through temperate emerald (~22.5 °C) to scorching
 * amber/red (> 45 °C). Pure.
 * @param {number} tempC
 */
export function temperatureHaloColor(tempC) {
  if (tempC < 5) return "rgba(76, 152, 224, 0.36)";
  if (tempC <= 32) return "rgba(56, 168, 112, 0.30)";
  if (tempC <= 48) return "rgba(226, 146, 52, 0.36)";
  return "rgba(218, 72, 42, 0.42)";
}

function drawStarfieldBackdrop(ctx, cssW, cssH) {
  const bg = ctx.createLinearGradient(0, 0, cssW, cssH);
  bg.addColorStop(0, "#101726");
  bg.addColorStop(1, "#1b2436");
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, cssW, cssH);

  ctx.fillStyle = "rgba(255, 255, 255, 0.45)";
  for (let i = 0; i < 28; i++) {
    const sx = ((i * 97 + 13) % 100) / 100 * cssW;
    const sy = ((i * 53 + 29) % 100) / 100 * cssH;
    const sr = i % 3 === 0 ? 1.2 : 0.7;
    ctx.beginPath();
    ctx.arc(sx, sy, sr, 0, Math.PI * 2);
    ctx.fill();
  }
}

function drawHostStar(ctx, cssW, cssH, lum) {
  const starX = Math.max(38, cssW * 0.14);
  const starY = cssH * 0.30;
  const starR = 10 + Math.max(0, Math.min(1.5, lum - 0.3)) * 12;
  const glowR = starR * (2.6 + lum * 0.8);
  const starGlow = ctx.createRadialGradient(starX, starY, starR * 0.3, starX, starY, glowR);
  starGlow.addColorStop(0, "rgba(255, 248, 214, 0.98)");
  starGlow.addColorStop(
    0.35,
    lum > 1.35 ? "rgba(255, 200, 110, 0.65)" : "rgba(255, 224, 140, 0.55)",
  );
  starGlow.addColorStop(1, "rgba(255, 200, 110, 0)");
  ctx.fillStyle = starGlow;
  ctx.beginPath();
  ctx.arc(starX, starY, glowR, 0, Math.PI * 2);
  ctx.fill();

  ctx.fillStyle = lum > 1.45 ? "#fffdf0" : "#ffefc2";
  ctx.beginPath();
  ctx.arc(starX, starY, starR * 0.72, 0, Math.PI * 2);
  ctx.fill();
}

function drawDaisyPatch(ctx, px, py, pr, kind) {
  const petalColor = kind === "black" ? "#181d25" : "#f4f7fb";
  const centerColor = kind === "black" ? "#c9a23f" : "#e2b23b";
  ctx.fillStyle = petalColor;
  ctx.beginPath();
  ctx.arc(px, py, pr, 0, Math.PI * 2);
  ctx.fill();
  ctx.fillStyle = centerColor;
  ctx.beginPath();
  ctx.arc(px, py, pr * 0.28, 0, Math.PI * 2);
  ctx.fill();
}

function drawPlanetBody(ctx, cx, cy, radius, tempC, blackCov, whiteCov) {
  const halo = ctx.createRadialGradient(cx, cy, radius * 0.9, cx, cy, radius * 1.32);
  halo.addColorStop(0, temperatureHaloColor(tempC));
  halo.addColorStop(1, "rgba(0, 0, 0, 0)");
  ctx.fillStyle = halo;
  ctx.beginPath();
  ctx.arc(cx, cy, radius * 1.32, 0, Math.PI * 2);
  ctx.fill();

  ctx.save();
  ctx.beginPath();
  ctx.arc(cx, cy, radius, 0, Math.PI * 2);
  ctx.clip();

  const soilGrad = ctx.createRadialGradient(
    cx - radius * 0.35,
    cy - radius * 0.35,
    radius * 0.1,
    cx,
    cy,
    radius * 1.1,
  );
  if (tempC < 0) {
    soilGrad.addColorStop(0, "#9baab8");
    soilGrad.addColorStop(1, "#4e5d6c");
  } else if (tempC > 45) {
    soilGrad.addColorStop(0, "#c8956e");
    soilGrad.addColorStop(1, "#6d462e");
  } else {
    soilGrad.addColorStop(0, "#b59d78");
    soilGrad.addColorStop(1, "#6c5b43");
  }
  ctx.fillStyle = soilGrad;
  ctx.fillRect(cx - radius, cy - radius, radius * 2, radius * 2);

  const patches = buildDaisyPatches(blackCov, whiteCov, PATCH_COUNT);
  const patchBaseR = Math.max(2.6, radius * 0.068);
  for (const p of patches) {
    if (p.kind === "bare") continue;
    const px = cx + p.x * radius * 0.93;
    const py = cy + p.y * radius * 0.93;
    const pr = patchBaseR * (0.55 + 0.45 * p.z);
    drawDaisyPatch(ctx, px, py, pr, p.kind);
  }

  const shade = ctx.createRadialGradient(
    cx - radius * 0.42,
    cy - radius * 0.36,
    radius * 0.15,
    cx + radius * 0.12,
    cy + radius * 0.12,
    radius * 1.15,
  );
  shade.addColorStop(0, "rgba(255, 255, 240, 0.12)");
  shade.addColorStop(0.65, "rgba(0, 0, 0, 0.05)");
  shade.addColorStop(1, "rgba(8, 12, 22, 0.56)");
  ctx.fillStyle = shade;
  ctx.fillRect(cx - radius, cy - radius, radius * 2, radius * 2);
  ctx.restore();

  ctx.strokeStyle = "rgba(255, 255, 255, 0.24)";
  ctx.lineWidth = 1.2;
  ctx.beginPath();
  ctx.arc(cx, cy, radius, 0, Math.PI * 2);
  ctx.stroke();
}

function drawGlobeTelemetry(ctx, cssW, cssH, lum, tempC, albedo) {
  ctx.fillStyle = "rgba(240, 244, 250, 0.9)";
  ctx.font = "600 11px system-ui, -apple-system, sans-serif";
  ctx.fillText(`Star L = ${lum.toFixed(2)}`, 12, cssH - 12);

  ctx.textAlign = "right";
  const tempLabel = `T = ${tempC.toFixed(1)} °C  (albedo ${albedo.toFixed(2)})`;
  ctx.fillText(tempLabel, cssW - 12, cssH - 12);
  ctx.textAlign = "left";
}

/**
 * Renders the Daisyworld planet globe and host star onto `canvas` from readout `r`.
 * @param {HTMLCanvasElement} canvas
 * @param {Record<string, any>} r
 */
export function drawDaisyworldGlobe(canvas, r) {
  if (!canvas) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const dpr = Math.min((typeof window !== "undefined" && window.devicePixelRatio) || 1, 2);
  const cssW = canvas.clientWidth || 320;
  const cssH = canvas.clientHeight || 190;
  const pxW = Math.max(1, Math.round(cssW * dpr));
  const pxH = Math.max(1, Math.round(cssH * dpr));
  if (canvas.width !== pxW || canvas.height !== pxH) {
    canvas.width = pxW;
    canvas.height = pxH;
  }

  ctx.save();
  ctx.scale(dpr, dpr);
  drawStarfieldBackdrop(ctx, cssW, cssH);

  const lum = Number(r.luminosity ?? 1.0);
  const tempC = Number(r.planet_temp_c ?? 22.5);
  const albedo = Number(r.planetary_albedo ?? 0.5);
  const blackCov = r.lifeless ? 0 : Number(r.black_coverage ?? 0);
  const whiteCov = r.lifeless ? 0 : Number(r.white_coverage ?? 0);

  drawHostStar(ctx, cssW, cssH, lum);
  const cx = cssW * 0.56;
  const cy = cssH * 0.45;
  const radius = Math.min(cssW * 0.27, cssH * 0.36);
  drawPlanetBody(ctx, cx, cy, radius, tempC, blackCov, whiteCov);
  drawGlobeTelemetry(ctx, cssW, cssH, lum, tempC, albedo);
  ctx.restore();
}
