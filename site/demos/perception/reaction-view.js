// View 3: Ex-Gaussian reaction times, Donders subtraction, Hick's law & interactive lamp test.

import { setupCanvas } from "./canvas.js";
import { buildHistogramDensity } from "./state.js";

const byId = (id) => document.getElementById(id);

/** Creates the stateful visitor simple/choice reaction-time controller. */
export function createUserRt() {
  return {
    mode: null,
    phase: "idle",
    litSide: "left",
    litAtMs: 0,
    timerId: null,
    simpleSamples: [],
    choiceSamples: [],
  };
}

/** Draws simple & choice reaction-time histograms overlaid with exact ex-Gaussian PDFs. */
export function drawReactionDistributions(res) {
  const { ctx, w, h } = setupCanvas(byId("rt-dist-canvas"));
  const pad = { l: 42, r: 16, t: 16, b: 30 };
  const pw = w - pad.l - pad.r;
  const ph = h - pad.t - pad.b;

  const tMin = 0.08;
  const tMax = 0.55;
  const sHist = buildHistogramDensity(res.simpleSamples, tMin, tMax, 28);
  const cHist = buildHistogramDensity(res.choiceSamples, tMin, tMax, 28);

  let yMax = 12;
  for (const pt of res.pdf) {
    yMax = Math.max(yMax, pt.simple, pt.choice);
  }
  yMax *= 1.12;

  const tx = (t) => pad.l + ((t - tMin) / (tMax - tMin)) * pw;
  const ty = (d) => pad.t + ph - (d / yMax) * ph;

  const drawHist = (hist, fill) => {
    ctx.fillStyle = fill;
    for (const b of hist.bins) {
      const x0 = tx(b.x0);
      const x1 = tx(b.x1);
      const y = ty(b.density);
      ctx.fillRect(x0, y, Math.max(1, x1 - x0 - 1), ty(0) - y);
    }
  };
  drawHist(sHist, "rgba(15, 118, 110, 0.22)");
  drawHist(cHist, "rgba(185, 28, 28, 0.20)");

  const drawCurve = (key, color) => {
    ctx.strokeStyle = color;
    ctx.lineWidth = 2.3;
    ctx.beginPath();
    let started = false;
    for (const pt of res.pdf) {
      if (pt.t < tMin || pt.t > tMax) continue;
      if (!started) {
        ctx.moveTo(tx(pt.t), ty(pt[key]));
        started = true;
      } else {
        ctx.lineTo(tx(pt.t), ty(pt[key]));
      }
    }
    ctx.stroke();
  };
  drawCurve("simple", "#0f766e");
  drawCurve("choice", "#b91c1c");

  const sx = tx(res.simpleMean);
  const cx = tx(res.choiceMean);
  ctx.strokeStyle = "#1b1f27";
  ctx.lineWidth = 1.4;
  ctx.beginPath();
  ctx.moveTo(sx, pad.t + 12);
  ctx.lineTo(cx, pad.t + 12);
  ctx.stroke();
  ctx.fillStyle = "#1b1f27";
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText(`Δ = ${(res.decisionTime * 1000).toFixed(0)} ms`, 0.5 * (sx + cx), pad.t + 9);

  ctx.strokeStyle = "#cbd5e1";
  ctx.beginPath();
  ctx.moveTo(pad.l, ty(0));
  ctx.lineTo(pad.l + pw, ty(0));
  ctx.stroke();
  ctx.fillStyle = "#5b6170";
  ctx.font = "11px system-ui, sans-serif";
  for (let ms = 100; ms <= 500; ms += 100) {
    ctx.fillText(`${ms} ms`, tx(ms / 1000), h - 10);
  }
}

/** Draws Hick's law RT curve for n = 1..8 choices, highlighting n = 3 (500 ms). */
export function drawHickChart(res) {
  const { ctx, w, h } = setupCanvas(byId("rt-hick-canvas"));
  const pad = { l: 50, r: 18, t: 16, b: 30 };
  const pw = w - pad.l - pad.r;
  const ph = h - pad.t - pad.b;

  const yMin = 0.15;
  const yMax = 0.72;
  const tx = (n) => pad.l + ((n - 1) / 7) * pw;
  const ty = (rt) => pad.t + ph - ((rt - yMin) / (yMax - yMin)) * ph;

  ctx.strokeStyle = "#ecebe6";
  ctx.lineWidth = 1;
  for (let ms = 200; ms <= 700; ms += 100) {
    const y = ty(ms / 1000);
    ctx.beginPath();
    ctx.moveTo(pad.l, y);
    ctx.lineTo(pad.l + pw, y);
    ctx.stroke();
    ctx.fillStyle = "#5b6170";
    ctx.font = "11px system-ui, sans-serif";
    ctx.textAlign = "right";
    ctx.fillText(`${ms} ms`, pad.l - 6, y + 4);
  }

  ctx.strokeStyle = "#1d4ed8";
  ctx.lineWidth = 2.4;
  ctx.beginPath();
  res.hick.forEach((pt, i) => {
    if (i === 0) ctx.moveTo(tx(pt.choices), ty(pt.rt));
    else ctx.lineTo(tx(pt.choices), ty(pt.rt));
  });
  ctx.stroke();

  for (const pt of res.hick) {
    const x = tx(pt.choices);
    const y = ty(pt.rt);
    const highlight = pt.choices === 3;
    ctx.fillStyle = highlight ? "#b91c1c" : "#1d4ed8";
    ctx.beginPath();
    ctx.arc(x, y, highlight ? 5.5 : 3.8, 0, Math.PI * 2);
    ctx.fill();
    if (highlight) {
      ctx.fillStyle = "#b91c1c";
      ctx.font = "600 11px system-ui, sans-serif";
      ctx.textAlign = "center";
      ctx.fillText("n = 3: 500 ms", x, y - 12);
    }
    ctx.fillStyle = "#5b6170";
    ctx.font = "11px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(String(pt.choices), x, h - 10);
  }
  ctx.fillText("Number of choices (n)", pad.l + pw / 2, h - 0);
}

/** Starts a timed simple or 2-choice lamp reaction trial for the visitor. */
export function startUserRtTrial(userRt, mode) {
  if (userRt.timerId) clearTimeout(userRt.timerId);
  userRt.mode = mode;
  userRt.phase = "waiting";
  byId("rt-lamp-left").classList.remove("lit");
  byId("rt-lamp-right").classList.remove("lit");
  byId("rt-prompt").textContent =
    mode === "simple"
      ? "Wait for the Left lamp to turn amber, then tap it!"
      : "Wait for Left OR Right lamp to turn amber, then tap the lit one!";

  const delayMs = 600 + Math.random() * 1100;
  userRt.timerId = setTimeout(() => {
    userRt.phase = "lit";
    userRt.litSide = mode === "simple" ? "left" : Math.random() < 0.5 ? "left" : "right";
    userRt.litAtMs = performance.now();
    byId(userRt.litSide === "left" ? "rt-lamp-left" : "rt-lamp-right").classList.add("lit");
  }, delayMs);
}

/** Updates visitor simple/choice RT summary and WASM Donders subtraction readout. */
export function updateUserRtReadout(api, userRt) {
  const ns = userRt.simpleSamples.length;
  const nc = userRt.choiceSamples.length;
  if (ns === 0 && nc === 0) {
    byId("rt-user-readout").textContent = "No visitor trials recorded yet.";
    return;
  }
  if (ns > 0 && nc > 0 && api) {
    const est = api.dondersFromSamples(userRt.simpleSamples, userRt.choiceSamples);
    byId("rt-user-readout").textContent =
      `Your simple (${ns}): ${(est.simpleMean * 1000).toFixed(0)} ms · Your choice (${nc}): ${(est.choiceMean * 1000).toFixed(0)} ms · Your Donders decision time: ${(est.decisionTime * 1000).toFixed(0)} ms`;
  } else {
    const meanS =
      ns > 0
        ? userRt.simpleSamples.reduce((a, b) => a + b, 0) / ns
        : userRt.choiceSamples.reduce((a, b) => a + b, 0) / nc;
    const label = ns > 0 ? "simple" : "choice";
    const other = ns > 0 ? "choice" : "simple";
    byId("rt-user-readout").textContent = `Your ${label} mean (${ns + nc}): ${(meanS * 1000).toFixed(0)} ms — run at least one ${other} trial to compute Donders subtraction.`;
  }
}

/** Handles a visitor lamp tap, recording latency and updating Donders readout. */
export function handleLampTap(api, userRt, side) {
  if (userRt.phase !== "lit") return;
  const elapsedS = (performance.now() - userRt.litAtMs) / 1000;
  byId("rt-lamp-left").classList.remove("lit");
  byId("rt-lamp-right").classList.remove("lit");
  userRt.phase = "idle";
  if (userRt.mode === "choice" && side !== userRt.litSide) {
    byId("rt-prompt").textContent = "Wrong lamp — try another Choice trial!";
    return;
  }
  if (userRt.mode === "simple") userRt.simpleSamples.push(elapsedS);
  else userRt.choiceSamples.push(elapsedS);
  byId("rt-prompt").textContent = `Recorded ${(elapsedS * 1000).toFixed(0)} ms (${userRt.mode}).`;
  updateUserRtReadout(api, userRt);
}

/** Evaluates model reaction times + Hick's law via WASM and renders both charts. */
export function renderReactionView(api, state) {
  const res = api.reactionEval({
    simpleMu: 0.175,
    simpleSigma: 0.014,
    simpleTau: 0.025,
    choiceMu: 0.24,
    choiceSigma: 0.018,
    choiceTau: 0.04,
    trials: state.trials,
    seed: state.seed,
    hickA: state.hickA,
    hickB: state.hickB,
  });

  byId("rt-simple-mean").textContent = `${(res.simpleMean * 1000).toFixed(1)} ms`;
  byId("rt-choice-mean").textContent = `${(res.choiceMean * 1000).toFixed(1)} ms`;
  byId("rt-donders-delta").textContent = `${(res.decisionTime * 1000).toFixed(1)} ± ${(res.stdError * 1000).toFixed(1)} ms`;
  byId("rt-hick-1").textContent = `${(res.hick[0].rt * 1000).toFixed(0)} ms`;
  byId("rt-hick-3").textContent = `${(res.hick[2].rt * 1000).toFixed(0)} ms`;
  byId("rt-hick-7").textContent = `${(res.hick[6].rt * 1000).toFixed(0)} ms`;

  drawReactionDistributions(res);
  drawHickChart(res);
}
