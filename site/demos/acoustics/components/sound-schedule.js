// sound-schedule.js — Pure playback-scheduling helpers for SoundPlayer:
// rigid-body multi-impact book drop scheduling and physics pendulum-escapement
// clock loop priming and polling.

/** Stepping interval (ms) for advancing the physics pendulum escapement clock. */
export const CLOCK_POLL_MS = 50;

/**
 * Schedules a book drop in the listener's room on `mixer`. When `dropResult`
 * carries real rigid-body contact impulses from `simbiguity-physics` and the
 * bridge exposes `impactImpulse`, every bounce is synthesized at its simulated
 * time offset; otherwise falls back to a 1 kg / 1 m floor impact.
 */
export function playDropImpacts(mixer, audio, heard, dropResult = null) {
  if (
    dropResult &&
    Array.isArray(dropResult.events) &&
    dropResult.events.length > 0 &&
    typeof audio.impactImpulse === "function"
  ) {
    const t0 = dropResult.events[0].time;
    const base = Number.isFinite(mixer.ctx?.currentTime) ? mixer.ctx.currentTime : null;
    const massKg = dropResult.massKg ?? 1.0;
    for (let i = 0; i < dropResult.events.length; i++) {
      const ev = dropResult.events[i];
      const samples = audio.impactImpulse(heard.room, massKg, ev.impulse);
      const offset = Math.max(0, ev.time - t0);
      const when = base !== null && offset > 0 ? base + offset : undefined;
      mixer.play(samples, { gain: 1, direct: 0.6, pan: 0, cutoffHz: 20000, room: heard.room, when });
    }
    return dropResult.events.length;
  }
  mixer.play(audio.impact(heard.room, 1.0, 1.0), { gain: 1, direct: 0.6, pan: 0, cutoffHz: 20000, room: heard.room });
  return 1;
}

/**
 * Primes a physics pendulum escapement clock to its first beat (so the user
 * hears a tick immediately on click) and schedules periodic stepping via
 * `every`. Every tick is emitted strictly from `clock.step(dt).deltaTicks`.
 */
export function startPendulumClockLoop({
  clock,
  every,
  onTick,
  isActive = () => true,
  pollMs = CLOCK_POLL_MS,
  maxPrimeSteps = 40,
}) {
  const dtS = pollMs / 1000;
  let firstTickDone = false;
  const advance = () => {
    if (!isActive()) return;
    const st = clock.step(dtS);
    if (st.deltaTicks > 0) {
      firstTickDone = true;
      onTick(st);
    }
  };
  for (let i = 0; i < maxPrimeSteps && !firstTickDone; i++) {
    advance();
  }
  return every(advance, pollMs);
}
