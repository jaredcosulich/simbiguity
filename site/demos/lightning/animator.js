// Stepped-leader growth, return-stroke flash decay, Web Audio thunder rumble,
// and slow storm-cloud drift loop controller for Lightning.

import {
  DEFAULT_GROWTH_STEPS_PER_FRAME,
  createIncrementalLeaderDriver,
} from "./incremental-driver.js";
import { thunderWaveStatus } from "./render.js";

export { DEFAULT_GROWTH_STEPS_PER_FRAME };

/**
 * Schedules a synthesized Web Audio API thunder crack + low-pass rumble starting
 * at `delayS` seconds for `durationS` seconds. Returns true if scheduled, false
 * when Web Audio is unavailable or delay is invalid.
 */
export function playThunderCue(delayS, durationS, createAudioContext = null) {
  if (!Number.isFinite(delayS) || delayS < 0) return false;
  const factory =
    createAudioContext ||
    (() => {
      const Ctor =
        typeof window !== "undefined" && (window.AudioContext || window.webkitAudioContext);
      return Ctor ? new Ctor() : null;
    });
  let ctx = null;
  try {
    ctx = factory();
  } catch {
    return false;
  }
  if (!ctx || typeof ctx.createBuffer !== "function") return false;

  const dur = Math.min(4.0, Math.max(0.6, Number.isFinite(durationS) ? durationS : 1.2));
  const sr = ctx.sampleRate || 22050;
  const len = Math.max(1, Math.floor(sr * dur));
  const buf = ctx.createBuffer(1, len, sr);
  const data = buf.getChannelData(0);
  let last = 0;
  for (let i = 0; i < len; i++) {
    const white = Math.sin(i * 12.9898 + 78.233) * 43758.5453;
    const n = (white - Math.floor(white)) * 2 - 1;
    last = (last + 0.04 * n) / 1.04;
    const env = Math.exp((-2.6 * i) / len);
    data[i] = last * 3.2 * env;
  }

  const src = ctx.createBufferSource();
  src.buffer = buf;
  const filter = ctx.createBiquadFilter();
  filter.type = "lowpass";
  filter.frequency.value = 180;
  const gain = ctx.createGain();
  gain.gain.value = 0.35;

  src.connect(filter);
  filter.connect(gain);
  gain.connect(ctx.destination);

  const startAt = (ctx.currentTime || 0) + Math.min(delayS, 15.0);
  if (typeof ctx.resume === "function") {
    ctx.resume().catch(() => {});
  }
  src.start(startAt);
  src.stop(startAt + dur);
  return true;
}

/**
 * Manages stepped-leader descent, return-stroke flash animation (`requestAnimationFrame`),
 * incremental per-frame leader growth, acoustic thunder cue playback, and idle
 * storm-cloud drift (`setTimeout`).
 */
export class StormAnimator {
  constructor({
    onTick,
    onLeaderStart = () => {},
    onStatus = () => {},
    playThunder = (d, dur) => playThunderCue(d, dur),
    leaderDurationS = 0.16,
    isHidden = () => (typeof document !== "undefined" ? document.hidden : false),
    now = () => performance.now(),
    requestFrame = (cb) => requestAnimationFrame(cb),
    cancelFrame = (id) => cancelAnimationFrame(id),
    setTimer = (cb, ms) => window.setTimeout(cb, ms),
    clearTimer = (id) => window.clearTimeout(id),
  }) {
    this.onTick = onTick;
    this.onLeaderStart = onLeaderStart;
    this.onStatus = onStatus;
    this.playThunder = playThunder;
    this.leaderDurationS = leaderDurationS;
    this.isHidden = isHidden;
    this.now = now;
    this.requestFrame = requestFrame;
    this.cancelFrame = cancelFrame;
    this.setTimer = setTimer;
    this.clearTimer = clearTimer;
    this.flashRafId = 0;
    this.driftTimerId = 0;
    this.lastLeaderStart = null;
    this.lastThunderCue = null;
    this.growthDriver = createIncrementalLeaderDriver({ requestFrame, cancelFrame, onStatus });
  }

  /** Number of incremental growth frames completed during the most recent strike. */
  get lastGrowthFrames() {
    return this.growthDriver.lastGrowthFrames();
  }

  /** Returns true while a transient stepped-leader / return-stroke animation is in flight. */
  isFlashing() {
    return this.flashRafId !== 0 || this.growthDriver.isActive();
  }

  /** Cancels any active strike growth or flash animation frame. */
  stopReturnStroke() {
    this.growthDriver.stop();
    if (this.flashRafId) {
      this.cancelFrame(this.flashRafId);
      this.flashRafId = 0;
    }
  }

  /**
   * Drives incremental leader growth across animation frames via `stepGrowth(n)`
   * so the leader visibly steps down at 60 fps without blocking the main thread,
   * then triggers the return stroke flash and thunder cue on contact.
   */
  startIncrementalStrike(scene, opts) {
    this.stopReturnStroke();
    this.growthDriver.start(scene, {
      ...opts,
      onFinish: (finishedScene, res) => {
        this.startReturnStroke(finishedScene, res?.readouts ?? null, { skipLeaderRamp: true });
      },
    });
  }

  /** Starts stepped-leader descent, return-stroke flash, thunder ring, and audio cue. */
  startReturnStroke(scene, readouts, { skipLeaderRamp = false } = {}) {
    this.stopReturnStroke();
    const strikeStartedAt = this.now();
    let lastTs = strikeStartedAt;
    let thunderTriggered = false;
    const leaderDur = skipLeaderRamp ? 0 : this.leaderDurationS;

    this.lastLeaderStart = skipLeaderRamp ? 0 : -this.leaderDurationS;
    this.lastThunderCue = null;
    this.onLeaderStart(this.lastLeaderStart);
    if (!skipLeaderRamp) {
      this.onStatus("Stepped leader descending from cloud base…");
    }

    const stepFrame = (ts) => {
      const dt = Math.min(0.08, Math.max(0.008, (ts - lastTs) / 1000));
      lastTs = ts;
      const elapsedS = (ts - strikeStartedAt) / 1000;
      const postContactS = elapsedS - leaderDur;
      this.onTick(dt);

      if (postContactS < 0) {
        this.onStatus("Stepped leader descending from cloud base…");
      } else {
        if (!thunderTriggered && scene === "storm" && readouts) {
          thunderTriggered = true;
          this.lastThunderCue = {
            delayS: readouts.thunderDelayS,
            durationS: readouts.thunderDurationS,
          };
          this.playThunder(readouts.thunderDelayS, readouts.thunderDurationS);
        }
        if (scene === "storm" && readouts) {
          this.onStatus(
            thunderWaveStatus(postContactS, readouts.thunderDelayS, readouts.thunderDurationS),
          );
        }
      }

      const thunderWindow =
        scene === "storm" && readouts ? readouts.thunderDelayS + 1.2 : 0;
      if (postContactS < 0.85 || postContactS < thunderWindow) {
        this.flashRafId = this.requestFrame(stepFrame);
      } else {
        this.flashRafId = 0;
        this.onStatus("");
      }
    };

    this.flashRafId = this.requestFrame(stepFrame);
  }

  /** Starts a low-frequency storm cloud drift loop when no flash animation is active. */
  startCloudDrift(hasSnapshot) {
    if (this.driftTimerId) return;
    let last = this.now();
    const schedule = (delayMs) => {
      this.driftTimerId = this.setTimer(() => {
        this.driftTimerId = 0;
        const ts = this.now();
        const dt = Math.min(0.25, Math.max(0.02, (ts - last) / 1000));
        last = ts;
        if (!this.isHidden() && !this.flashRafId && hasSnapshot()) {
          this.onTick(dt);
        }
        schedule(1500);
      }, delayMs);
    };
    schedule(2500);
  }

  /** Stops both the flash animation and the cloud drift timer. */
  dispose() {
    this.stopReturnStroke();
    if (this.driftTimerId) {
      this.clearTimer(this.driftTimerId);
      this.driftTimerId = 0;
    }
  }
}
