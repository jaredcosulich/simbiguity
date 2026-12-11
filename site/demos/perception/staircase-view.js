// View 2: 2-down 1-up Levitt staircase, Weber/Stevens references & interactive grey-patch task.

import { setupCanvas } from "./canvas.js";
import { greyPatchLevels, lighterPatchSide } from "./state.js";

const byId = (id) => document.getElementById(id);

/** Creates the stateful visitor grey-patch 2AFC staircase controller. */
export function createUserStaircase() {
  return {
    seed: 1337,
    responses: [],
    currentDelta: 0.24,
    lighterSide: "left",
  };
}

/** Draws the trial-by-trial staircase trajectory, reversals and threshold lines. */
export function drawStaircaseChart(res) {
  const { ctx, w, h } = setupCanvas(byId("staircase-canvas"));
  const pad = { l: 46, r: 16, t: 16, b: 30 };
  const pw = w - pad.l - pad.r;
  const ph = h - pad.t - pad.b;

  const n = res.history.length;
  const yMax = 0.4;
  const tx = (trial) => pad.l + ((trial - 1) / Math.max(1, n - 1)) * pw;
  const ty = (stim) => pad.t + ph - (stim / yMax) * ph;

  ctx.strokeStyle = "#ecebe6";
  ctx.lineWidth = 1;
  for (let v = 0; v <= 0.401; v += 0.1) {
    ctx.beginPath();
    ctx.moveTo(pad.l, ty(v));
    ctx.lineTo(pad.l + pw, ty(v));
    ctx.stroke();
    ctx.fillStyle = "#5b6170";
    ctx.font = "11px system-ui, sans-serif";
    ctx.textAlign = "right";
    ctx.fillText(`${Math.round(v * 100)}%`, pad.l - 6, ty(v) + 4);
  }

  const drawHLine = (val, color, dash, width) => {
    ctx.save();
    ctx.strokeStyle = color;
    ctx.lineWidth = width;
    ctx.setLineDash(dash);
    ctx.beginPath();
    ctx.moveTo(pad.l, ty(val));
    ctx.lineTo(pad.l + pw, ty(val));
    ctx.stroke();
    ctx.restore();
  };
  drawHLine(res.trueStimulus, "#0f766e", [6, 4], 1.6);
  drawHLine(res.estimatedThreshold, "#d97706", [3, 3], 1.5);

  ctx.strokeStyle = "#64748b";
  ctx.lineWidth = 1.6;
  ctx.beginPath();
  res.history.forEach((pt, i) => {
    if (i === 0) ctx.moveTo(tx(pt.trial), ty(pt.stimulus));
    else ctx.lineTo(tx(pt.trial), ty(pt.stimulus));
  });
  ctx.stroke();

  for (const pt of res.history) {
    const x = tx(pt.trial);
    const y = ty(pt.stimulus);
    if (pt.reversal) {
      ctx.fillStyle = "#d97706";
      ctx.beginPath();
      ctx.moveTo(x, y - 6);
      ctx.lineTo(x + 6, y);
      ctx.lineTo(x, y + 6);
      ctx.lineTo(x - 6, y);
      ctx.closePath();
      ctx.fill();
    } else if (pt.correct) {
      ctx.fillStyle = "#1d4ed8";
      ctx.beginPath();
      ctx.arc(x, y, 3.2, 0, Math.PI * 2);
      ctx.fill();
    } else {
      ctx.fillStyle = "#ffffff";
      ctx.strokeStyle = "#b91c1c";
      ctx.lineWidth = 1.8;
      ctx.beginPath();
      ctx.arc(x, y, 3.4, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    }
  }

  ctx.fillStyle = "#5b6170";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText(`Trial (1..${n})`, pad.l + pw / 2, h - 6);
}

/** Updates the two interactive grey patches and personal staircase readouts via WASM. */
export function renderUserPatches(api, userStaircase) {
  const replay = api.replayStaircase(userStaircase.responses, {
    down: 2,
    up: 1,
    initial: 0.24,
    stepDelta: 0.02,
    minStim: 0.01,
    maxStim: 0.42,
  });
  userStaircase.currentDelta = replay.nextStimulus;
  userStaircase.lighterSide = lighterPatchSide(userStaircase.seed, userStaircase.responses.length);
  const { left, right } = greyPatchLevels(128, userStaircase.currentDelta, userStaircase.lighterSide);

  byId("patch-left").style.background = `rgb(${left}, ${left}, ${left})`;
  byId("patch-right").style.background = `rgb(${right}, ${right}, ${right})`;
  byId("user-sc-delta").textContent = `${(userStaircase.currentDelta * 100).toFixed(1)}%`;
  byId("user-sc-trials").textContent = String(userStaircase.responses.length);
  byId("user-sc-rev").textContent = String(replay.reversalCount);
  byId("user-sc-thresh").textContent =
    replay.estimatedThreshold !== null
      ? `k ≈ ${(replay.estimatedThreshold * 100).toFixed(1)}%`
      : "Keep going…";
}

/** Records a visitor's grey-patch click and advances their personal staircase. */
export function handlePatchChoice(api, userStaircase, side) {
  const correct = side === userStaircase.lighterSide;
  userStaircase.responses.push(correct);
  renderUserPatches(api, userStaircase);
}

/** Evaluates the seeded model staircase, Weber/Stevens references, and updates the view. */
export function renderStaircaseView(api, state, userStaircase) {
  const res = api.runStaircase({
    down: 2,
    up: 1,
    initial: 0.34,
    stepDelta: state.stepDelta,
    minStim: 0.01,
    maxStim: 0.42,
    obsThreshold: state.obsThreshold,
    obsSigma: state.obsSigma,
    guess: 0.5,
    trials: state.trials,
    seed: state.seed,
  });

  byId("sc-target").textContent = `${(res.targetProp * 100).toFixed(1)}%`;
  byId("sc-true").textContent = `${(res.trueStimulus * 100).toFixed(1)}%`;
  byId("sc-est").textContent = `${(res.estimatedThreshold * 100).toFixed(1)}%`;
  byId("sc-reversals").textContent = String(res.reversalCount);

  const web = api.weberEval(100.0, 0.02, 10.0, 0.33);
  const shock = api.weberEval(2.0, 0.013, 1.0, 3.5);
  const bright = api.weberEval(2.0, 0.079, 1.0, 0.33);
  byId("weber-jnd-ref").textContent = `${web.jnd.toFixed(2)} g`;
  byId("stevens-ref").textContent = `2× stimulus → ${bright.stevens.toFixed(2)}× vs ${shock.stevens.toFixed(1)}×`;

  drawStaircaseChart(res);
  renderUserPatches(api, userStaircase);
}
