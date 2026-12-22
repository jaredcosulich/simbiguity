// stepping.js — how many fixed simulation steps to take each animation
// frame. The engine only ever moves in whole steps of `dt`; the page owes it
// whatever real time has passed and pays that debt in whole steps. Pure.

/** At most this many fixed steps per animation frame (keeps slow machines responsive). */
export const MAX_STEPS_PER_FRAME = 2;

/** Target per-step solver budget, milliseconds (half a 60 fps frame). */
export const STEP_BUDGET_MS = 8.0;

/** Milliseconds of warm-up stepping per animation frame. */
export const WARM_BUDGET_MS = 40;

/** The longest gap between frames counted, seconds: a hidden tab does not come back owing minutes. */
export const MAX_GAP_S = 0.1;

/**
 * Selects the execution path (`"gpu"`, `"worker"`, or `"main"`) for fluids
 * stepping based on measured step time, runtime capabilities, and URL override.
 * Pure.
 * @param {{
 *   supportsWorker?: boolean,
 *   gpuAvailable?: boolean,
 *   measuredStepMs?: number | null,
 *   budgetMs?: number,
 *   override?: "auto" | "worker" | "gpu" | "main" | "cpu",
 * }} [opts]
 * @returns {"gpu" | "worker" | "main"}
 */
export function chooseExecutionPath({
  supportsWorker = false,
  gpuAvailable = false,
  measuredStepMs = null,
  budgetMs = STEP_BUDGET_MS,
  override = "auto",
} = {}) {
  if (override === "main") return "main";
  if (override === "gpu") return gpuAvailable ? "gpu" : (supportsWorker ? "worker" : "main");
  if (override === "worker" || override === "cpu") return supportsWorker ? "worker" : "main";
  // Prefer worker whenever available so stepping stays off the main thread;
  // escalate to GPU compute when available and CPU step time exceeds budget.
  if (gpuAvailable && Number.isFinite(measuredStepMs) && measuredStepMs > budgetMs) {
    return "gpu";
  }
  if (supportsWorker) return "worker";
  return "main";
}

/**
 * The steps to take this frame.
 * @param {number} owed simulated seconds still owed from earlier frames
 * @param {number} elapsedMs real milliseconds since the last frame
 * @param {number} dt the engine's fixed step, seconds
 * @param {number} [max] the most steps one frame may take
 * @returns {{ steps: number, owed: number }} the steps to take now and the time still owed after them.
 *   If the frame hit the cap, the debt is forgiven: a slow machine runs slow instead of falling further behind.
 */
export function stepsFor(owed, elapsedMs, dt, max = MAX_STEPS_PER_FRAME) {
  const total = owed + Math.min(MAX_GAP_S, Math.max(0, elapsedMs) / 1000);
  const steps = Math.min(max, Math.floor(total / dt));
  return { steps, owed: steps === max ? 0 : total - steps * dt };
}

/**
 * How many steps a `#warm=N` link asks for before the first picture: N
 * simulated seconds, rounded to whole steps.
 */
export function warmSteps(warmSeconds, dt) {
  return warmSeconds > 0 && dt > 0 ? Math.round(warmSeconds / dt) : 0;
}
