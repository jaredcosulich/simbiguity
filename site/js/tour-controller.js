// tour-controller.js — Wires a demo's "Take the tour" button (`#tour`) and
// optional `?tour=` / `tourClock=` query launch around `createTourPlayer`.
// Lazily fetches `tour.json` only on first play (zero bytes on normal loads).

import { createTourPlayer, loadTourJson, readTourParams } from "./tour-player.js";

/**
 * Wires a demo's "Take the tour" button (`#tour`) and optional `?tour=` query
 * launch, lazily fetching `tour.json` only on first play.
 */
export function createDemoTourController({
  tourUrl,
  applyPose,
  renderFrame,
  button = null,
  cancelTarget = globalThis.window ?? null,
  doc = globalThis.document ?? null,
  search = globalThis.location?.search ?? "",
  fetchImpl = globalThis.fetch,
  raf = (fn) => globalThis.requestAnimationFrame(fn),
  now = () => globalThis.performance?.now?.() ?? Date.now(),
  onStart = null,
  onStop = null,
  onEnd = null,
}) {
  let cachedTour = null;
  let loadPromise = null;
  let player = null;
  let lastTs = 0;
  let rafId = null;

  function syncButton(running) {
    if (!button) return;
    button.setAttribute("aria-pressed", String(Boolean(running)));
    button.textContent = running ? "Stop tour" : "Take the tour";
  }

  async function ensureTour() {
    if (cachedTour) return cachedTour;
    if (!loadPromise) {
      loadPromise = loadTourJson(tourUrl, fetchImpl).then((data) => {
        cachedTour = data;
        return data;
      });
    }
    return loadPromise;
  }

  function stop() {
    if (player && player.isActive()) {
      player.cancel();
    }
  }

  async function start({ clock = "time" } = {}) {
    stop();
    const tour = await ensureTour();
    const useClock = clock === "frame" ? "frame" : "time";
    onStart?.(tour, useClock);
    syncButton(true);

    player = createTourPlayer({
      tour,
      clock: useClock,
      applyPose,
      doc,
      onStop,
      onEnd: (info) => {
        rafId = null;
        syncButton(false);
        onEnd?.(info);
      },
    });
    if (useClock === "time") {
      player.bindCancelOnInput(cancelTarget, { ignoreElement: button });
    }
    lastTs = now();

    const step = async (ts) => {
      if (!player || !player.isActive()) return;
      const t = typeof ts === "number" && Number.isFinite(ts) ? ts : now();
      const dt = Math.max(0, (t - lastTs) / 1000);
      lastTs = t;
      player.tick(dt);
      await renderFrame?.();
      if (player && player.isActive()) {
        rafId = raf(step);
      }
    };

    // Apply frame 0 immediately so frame-clock harnesses observe pose 0 on start.
    player.tick(0);
    await renderFrame?.();
    if (player && player.isActive()) {
      rafId = raf(step);
    }
    return player;
  }

  if (button) {
    syncButton(false);
    button.addEventListener("click", () => {
      if (player && player.isActive()) {
        stop();
      } else {
        void start({ clock: "time" });
      }
    });
  }

  const params = readTourParams(search);

  return {
    start,
    stop,
    isActive: () => Boolean(player?.isActive?.()),
    hasUrlTour: () => Boolean(params.tourName),
    urlClock: () => params.clock,
    autoStartIfRequested: () =>
      (params.tourName ? start({ clock: params.clock }) : Promise.resolve(null)),
    getRafId: () => rafId,
  };
}
