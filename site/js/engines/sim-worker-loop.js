// sim-worker-loop.js — autonomous fixed-step simulation loop, `frameAck`
// backpressure, and coalesced input-encode scheduler for `sim-worker.js`.

import { collectTransferables } from "./worker-protocol.js";

/** Posts one state envelope with deduplicated transferable buffers. */
function emitWorkerState(postMessage, pool, seq, state, { isLoop = false, done = false }, transfer) {
  postMessage(
    {
      type: "state",
      seq,
      simTime: state?.simTime ?? 0,
      stepMs: state?.stepMs ?? 0,
      encodeMs: state?.encodeMs ?? 0,
      isLoop,
      done,
      state,
      pool: pool.stats(),
    },
    collectTransferables(transfer),
  );
}

/**
 * Manages the fixed-step simulation timer, in-flight backpressure, coalesced
 * camera/control input re-encodes, and state message posting for a worker host.
 */
export function createWorkerLoopController({
  pool,
  postMessage,
  nowMs,
  setTimer,
  clearTimer,
  getAdapter,
}) {
  let loopTimer = null;
  let loopRunning = false;
  let loopIntervalMs = 1000 / 60;
  let loopArgs = {};
  let loopMaxSteps = Infinity;
  let loopStepsDone = 0;
  let lastLoopTickAt = 0;
  let inFlight = 0;
  let maxInFlight = 1;
  let seq = 0;
  let stepsRun = 0;
  let lastStepMs = 0;
  let lastEncodeMs = 0;
  let pendingInputEncode = false;

  const stop = () => {
    loopRunning = false;
    if (loopTimer !== null) { clearTimer(loopTimer); loopTimer = null; }
  };

  function postState(state, flags = {}, transfer = []) {
    seq += 1;
    if (state?.stepMs > 0) lastStepMs = state.stepMs;
    if (state?.encodeMs > 0) lastEncodeMs = state.encodeMs;
    if (flags.isLoop) inFlight += 1;
    emitWorkerState(postMessage, pool, seq, state, flags, transfer);
  }

  function scheduleTick(delayMs) {
    if (!loopRunning || loopTimer !== null) return;
    loopTimer = setTimer(() => { loopTimer = null; runTick(); }, Math.max(0, delayMs));
  }

  function runTick() {
    const adapter = getAdapter();
    if (!loopRunning || !adapter || inFlight >= maxInFlight) return;
    if (loopStepsDone >= loopMaxSteps) {
      stop();
      postMessage({ type: "loopDone", seq, stepsRun });
      return;
    }
    const tickStart = nowMs();
    lastLoopTickAt = tickStart;
    const transfer = [];
    try {
      const outcome = adapter.loopStep(loopArgs, transfer);
      loopStepsDone += 1;
      stepsRun += 1;
      pendingInputEncode = false;
      if (outcome?.state && !outcome.state.empty) {
        postState(outcome.state, { isLoop: true, done: Boolean(outcome.done) }, transfer);
      }
      if (outcome?.done || loopStepsDone >= loopMaxSteps) {
        stop();
        postMessage({ type: "loopDone", seq, stepsRun });
        return;
      }
    } catch (err) {
      stop();
      postMessage({ type: "error", message: err?.message ?? String(err) });
      return;
    }
    if (loopRunning && inFlight < maxInFlight) {
      scheduleTick(Math.max(1, loopIntervalMs - (nowMs() - tickStart)));
    }
  }

  function flushInputEncode() {
    const adapter = getAdapter();
    if (!pendingInputEncode || !adapter || inFlight >= maxInFlight) return;
    pendingInputEncode = false;
    const transfer = [];
    const state = adapter.encodeOnly(transfer);
    if (state && !state.empty) postState(state, { isLoop: true, done: false }, transfer);
  }

  return {
    stop,
    recordCmdTiming(result) {
      if (result?.stepMs > 0) lastStepMs = result.stepMs;
      if (result?.encodeMs > 0) lastEncodeMs = result.encodeMs;
    },
    start(msg) {
      stop();
      loopIntervalMs = Math.max(4, Number(msg.intervalMs) || 1000 / 60);
      loopArgs = { ...(msg.loopArgs ?? {}) };
      loopMaxSteps = Number.isFinite(msg.maxSteps) ? msg.maxSteps : Infinity;
      maxInFlight = Math.max(1, msg.maxInFlight | 0 || 1);
      loopStepsDone = 0;
      loopRunning = true;
      inFlight = 0;
      scheduleTick(msg.immediate ? 0 : loopIntervalMs);
    },
    onFrameAck(msg) {
      if (msg.buffers) pool.recycle(msg.buffers);
      inFlight = Math.max(0, inFlight - 1);
      if (pendingInputEncode) flushInputEncode();
      else if (loopRunning && inFlight < maxInFlight && loopTimer === null) {
        scheduleTick(Math.max(1, loopIntervalMs - (nowMs() - lastLoopTickAt)));
      }
    },
    onInput(msg) {
      if (msg.loopArgs) loopArgs = { ...loopArgs, ...msg.loopArgs };
      const adapter = getAdapter();
      if (!adapter) return;
      if (adapter.applyInput(msg.input) && msg.encode !== false) {
        pendingInputEncode = true;
        if (!loopRunning || inFlight < maxInFlight) flushInputEncode();
      }
    },
    snapshotStats() { return { running: loopRunning, stepsRun, lastStepMs, lastEncodeMs }; },
  };
}
