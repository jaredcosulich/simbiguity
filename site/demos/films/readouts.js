// readouts.js — DOM readout formatting, live Newton interference colour strip,
// and live 2D foam <A>(t) scaling plot for site/demos/films/.

const MAX_THICKNESS_NM = 1500.0;

/** Updates the readout <dl> list and scene-specific auxiliary visualisations. */
export function writeReadouts(doc, ro) {
  if (!ro) return;
  const rows = [];
  if (ro.scene === "bubble") {
    const stateLabel = ro.ruptured
      ? "Popped!"
      : ro.isBlack
        ? "Black film"
        : ro.capThicknessNm < 350
          ? "1st-order Newton"
          : "Multi-order bands";
    rows.push(["Regime", stateLabel]);
    rows.push(["Cap thickness", `${ro.capThicknessNm.toFixed(0)} nm`]);
    rows.push(["Thinnest point", `${ro.minThicknessNm.toFixed(0)} nm (floor ${ro.blackFilmFloorNm.toFixed(0)} nm)`]);
    rows.push(["Laplace Δp = 4γ/r", `${ro.laplacePressurePa.toFixed(2)} Pa`]);
    rows.push(["Drainage time", `${ro.timeS.toFixed(1)} s`]);
    if (ro.timeToBlackS !== null) {
      rows.push(["Time to black film", `${ro.timeToBlackS.toFixed(1)} s`]);
    }
  } else if (ro.scene === "catenoid") {
    const regime = ro.pinched
      ? "Snapped → two flat discs"
      : ro.ratio > ro.goldschmidtRatio
        ? "Metastable catenoid"
        : "Minimal catenoid";
    rows.push(["State", regime]);
    rows.push(["Separation h/R", `${ro.ratio.toFixed(3)} (crit ${ro.criticalRatio.toFixed(3)})`]);
    rows.push([
      "Neck radius a/R",
      ro.pinched
        ? "0.000 (pinched)"
        : ro.analyticNeckRatio !== null
          ? `${ro.neckRatio.toFixed(4)} (exact ${ro.analyticNeckRatio.toFixed(4)})`
          : `${ro.neckRatio.toFixed(4)}`,
    ]);
    rows.push(["Film area", `${ro.area.toFixed(4)} m²`]);
    rows.push(["Two-discs area", `${ro.twoDiscsArea.toFixed(4)} m² (G = ${ro.goldschmidtRatio.toFixed(3)})`]);
  } else if (ro.scene === "plateau") {
    rows.push(["Film dihedral angle", `${ro.filmAngleDeg.toFixed(1)}° (exact ${ro.targetFilmDeg.toFixed(1)}°)`]);
    rows.push(["Border junction", `${ro.borderAngleDeg.toFixed(1)}° (exact ${ro.targetBorderDeg.toFixed(1)}°)`]);
    rows.push(["Total film area", `${ro.area.toFixed(4)} m²`]);
    rows.push(["Relaxation steps", `${ro.relaxSteps}`]);
  } else if (ro.scene === "foam") {
    rows.push(["Alive bubbles", `${ro.aliveCells}`]);
    rows.push(["Mean area ⟨A⟩", `${ro.meanArea.toFixed(3)}`]);
    rows.push(["n < 6 / 6 / > 6", `${ro.shrinkingCount} / ${ro.hexCount} / ${ro.growingCount}`]);
    rows.push(["T1 swaps / T2 vanished", `${ro.t1Swaps} / ${ro.t2Vanished}`]);
    rows.push(["Coarsening time", `${ro.timeS.toFixed(1)} s`]);
  }

  const dl = doc.getElementById("readouts");
  if (dl) {
    dl.innerHTML = rows
      .map(([k, v]) => `<dt>${k}</dt><dd>${v}</dd>`)
      .join("");
  }

  // Toggle scene-specific visualisation widgets.
  const newtonBox = doc.getElementById("newton-box");
  if (newtonBox) {
    newtonBox.hidden = ro.scene !== "bubble";
    if (ro.scene === "bubble" && Array.isArray(ro.newtonStrip)) {
      drawNewtonStrip(doc.getElementById("newton-strip"), ro.newtonStrip, ro.capThicknessNm);
    }
  }

  const foamBox = doc.getElementById("foam-plot-box");
  if (foamBox) {
    foamBox.hidden = ro.scene !== "foam";
    if (ro.scene === "foam" && Array.isArray(ro.areaHistory)) {
      drawFoamPlot(doc.getElementById("foam-plot"), ro.areaHistory);
    }
  }
}

/** Draws the 0..1500 nm Airy interference colour strip and live cap-thickness marker. */
export function drawNewtonStrip(canvas, strip, capNm) {
  if (!canvas || !strip.length) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);

  const barH = h - 22;
  const grad = ctx.createLinearGradient(0, 0, w, 0);
  for (const [dNm, r, g, b] of strip) {
    const stop = Math.min(1, Math.max(0, dNm / MAX_THICKNESS_NM));
    grad.addColorStop(stop, `rgb(${r},${g},${b})`);
  }
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, w, barH);

  // Subtle frame & reference ticks.
  ctx.strokeStyle = "rgba(255,255,255,0.22)";
  ctx.strokeRect(0.5, 0.5, w - 1, barH - 1);

  ctx.fillStyle = "rgba(220,230,245,0.8)";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "center";
  for (const [d, lbl] of [[30, "Black"], [180, "Gold"], [310, "Blue"], [750, "750 nm"], [1400, "1400 nm"]]) {
    const x = (d / MAX_THICKNESS_NM) * w;
    ctx.fillRect(x - 0.5, barH, 1, 4);
    ctx.fillText(lbl, Math.min(w - 28, Math.max(22, x)), h - 4);
  }

  // Live marker tracking cap thickness.
  const mx = Math.min(w - 2, Math.max(2, (capNm / MAX_THICKNESS_NM) * w));
  ctx.strokeStyle = "#ffffff";
  ctx.lineWidth = 2.5;
  ctx.beginPath();
  ctx.moveTo(mx, 0);
  ctx.lineTo(mx, barH);
  ctx.stroke();

  ctx.fillStyle = "#ffffff";
  ctx.beginPath();
  ctx.moveTo(mx, barH + 1);
  ctx.lineTo(mx - 5, barH + 8);
  ctx.lineTo(mx + 5, barH + 8);
  ctx.closePath();
  ctx.fill();
}

/** Draws the live <A>(t) linear coarsening plot for the 2D Hele-Shaw foam. */
export function drawFoamPlot(canvas, history) {
  if (!canvas) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);

  ctx.fillStyle = "#101620";
  ctx.fillRect(0, 0, w, h);

  const padL = 34;
  const padR = 10;
  const padT = 10;
  const padB = 20;
  const pw = w - padL - padR;
  const ph = h - padT - padB;

  ctx.strokeStyle = "rgba(255,255,255,0.18)";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(padL, padT);
  ctx.lineTo(padL, padT + ph);
  ctx.lineTo(padL + pw, padT + ph);
  ctx.stroke();

  if (!history.length) return;
  const maxT = Math.max(2.0, history[history.length - 1][0]);
  const minA = 0.8;
  const maxA = Math.max(2.0, ...history.map((p) => p[1]) ) * 1.1;

  ctx.strokeStyle = "#38bdf8";
  ctx.lineWidth = 2;
  ctx.beginPath();
  history.forEach(([t, a], i) => {
    const x = padL + (t / maxT) * pw;
    const y = padT + ph - ((a - minA) / (maxA - minA)) * ph;
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  });
  ctx.stroke();

  ctx.fillStyle = "rgba(220,230,245,0.82)";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.fillText(`⟨A⟩ ${history[history.length - 1][1].toFixed(2)}`, padL + 6, padT + 13);
  ctx.textAlign = "right";
  ctx.fillText(`t = ${maxT.toFixed(1)} s`, padL + pw, h - 5);
}
