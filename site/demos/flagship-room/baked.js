// baked.js — baked lightmap fetching, live light-mixing state, URL hash sync,
// and control handler wiring for the Flagship Period Room demo.

import { isSoftwareExecutor } from "../../js/renderer-select.js";
import { hashFromState } from "./state.js";

const bakeCache = new Map();

/** Clears the in-memory `.sbbake` fetch cache (primarily for tests). */
export function clearBakeCache() {
  bakeCache.clear();
}

/** Caps backing-store DPR to 1 on software rasterisers and to any active device-tier DPR cap. */
export function effectiveDpr(execOrGl, rawDpr = 1, dprCap = null) {
  let dpr = rawDpr || 1;
  if (execOrGl && dpr > 1 && isSoftwareExecutor(execOrGl)) {
    dpr = 1;
  }
  if (typeof dprCap === "number" && Number.isFinite(dprCap) && dprCap > 0) {
    dpr = Math.min(dpr, dprCap);
  }
  return dpr;
}

/** Fetches and caches the `.sbbake` binary for `noon` or `lamplight`. */
export async function fetchBakeBytes(preset, baseUrl = import.meta.url, fetchImpl = fetch) {
  const slug = preset === "lamplight" ? "lamplight" : "noon";
  const cacheKey = `${baseUrl}::${slug}`;
  if (bakeCache.has(cacheKey)) return bakeCache.get(cacheKey);
  const pending = (async () => {
    const res = await fetchImpl(new URL(`ref/flagship-room-${slug}.sbbake`, baseUrl));
    if (!res.ok) {
      bakeCache.delete(cacheKey);
      return null;
    }
    const bytes = new Uint8Array(await res.arrayBuffer());
    bakeCache.set(cacheKey, bytes);
    return bytes;
  })();
  bakeCache.set(cacheKey, pending);
  return pending;
}

/** Applies live per-light scales, exposure override, and carried-box offset to `view`. */
export function applyLightMixing(view, state) {
  if (state.mode !== "room") return;
  const lamp = state.lamp ?? 1;
  if (state.preset === "lamplight") {
    if (state.lampOnly) {
      view.setLightScales(0, lamp, 0, 0, 0);
      view.setEv100(2.4);
    } else {
      view.setLightScales(1, lamp, 1, 1, 1);
      view.setEv100(3.8);
    }
  } else {
    view.setLightScales(1, 1, 1, 1, 1);
  }
  view.setCarriedBox(state.carry ?? 0);
  view.setAirEnabled?.(state.air !== false);
}

/** Loads and enables the preset's `.sbbake` when baked mode is active, then mixes lights. */
export async function syncBakedState(
  view,
  state,
  { baseUrl = import.meta.url, fetchImpl = fetch, yieldTask = () => Promise.resolve() } = {},
) {
  if (
    state.mode === "room" &&
    state.baked &&
    (state.preset === "noon" || state.preset === "lamplight")
  ) {
    const bytes = await fetchBakeBytes(state.preset, baseUrl, fetchImpl);
    if (bytes) {
      view.loadBake(bytes);
      view.setBakeEnabled(true);
      await yieldTask();
    }
  } else {
    view.setBakeEnabled(false);
  }
  applyLightMixing(view, state);
}

/** Returns `true` when any hash-driven room/baked field changed and requires a rebuild. */
export function stateChangedForRebuild(prev, next) {
  return (
    next.preset !== prev.preset ||
    next.mode !== prev.mode ||
    next.seed !== prev.seed ||
    next.baked !== prev.baked ||
    next.lampOnly !== prev.lampOnly ||
    next.lamp !== prev.lamp ||
    next.carry !== prev.carry ||
    (next.air !== false) !== (prev.air !== false)
  );
}

/** Builds the `bindFlagshipControls` callback object for the flagship demo. */
export function createFlagshipHandlers({
  getState,
  setState,
  getView,
  rebuild,
  syncBaked,
  uploadAssets,
  uploadWears = null,
  onSceneRefit,
  onAfterBakeToggle = null,
  syncUi,
  draw,
  drawSync,
  requestRedraw,
  loop,
  replaceHash,
}) {
  const pushHash = (next) => {
    setState(next);
    replaceHash(hashFromState(next));
  };
  const triggerRefitAndRedraw = () => {
    if (requestRedraw) {
      requestRedraw(onSceneRefit);
    } else {
      void onSceneRefit?.();
      drawSync?.();
    }
  };
  return {
    onRebuild: (patch) => {
      void rebuild(patch);
    },
    onSetBaked: async (baked) => {
      const state = getState();
      const targetPreset =
        baked && state.preset !== "noon" && state.preset !== "lamplight"
          ? "lamplight"
          : state.preset;
      if (targetPreset !== state.preset) {
        await rebuild({ preset: targetPreset, mode: "room", baked });
        return;
      }
      pushHash({ ...state, baked });
      await syncBaked();
      await uploadAssets();
      if (onAfterBakeToggle) await onAfterBakeToggle(baked);
      syncUi();
      await draw();
    },
    onToggleLampOnly: async () => {
      const state = getState();
      await rebuild({
        preset: "lamplight",
        mode: "room",
        baked: true,
        lampOnly: !state.lampOnly,
        lamp: state.lamp ?? 1,
      });
    },
    onLampDimmer: (lamp) => {
      const next = { ...getState(), lamp };
      pushHash(next);
      applyLightMixing(getView(), next);
      syncUi();
      triggerRefitAndRedraw();
    },
    onCarryBox: (carry) => {
      const next = { ...getState(), carry };
      pushHash(next);
      applyLightMixing(getView(), next);
      syncUi();
      triggerRefitAndRedraw();
    },
    onLivedIn: async (age, use) => {
      const next = { ...getState(), age, use };
      pushHash(next);
      const view = getView();
      const res = await view.setLivedIn?.(age, use);
      if (uploadWears) {
        await uploadWears(res?.wears ?? null);
      } else {
        await uploadAssets();
      }
      syncUi();
      triggerRefitAndRedraw();
    },
    onToggleBreeze: () => loop.toggleBreeze(),
    onToggleAir: () => {
      const prev = getState();
      const air = prev.air === false;
      const next = { ...prev, air };
      pushHash(next);
      getView().setAirEnabled?.(air);
      syncUi();
      if (requestRedraw) requestRedraw();
      else drawSync?.();
      return air;
    },
    onReset: () => {
      getView().reset();
      setState({ ...getState(), carry: 0, lamp: 1, lampOnly: false, age: 40, use: 0.5 });
      void syncBaked()
        .then(() => uploadAssets())
        .then(() => {
          syncUi();
          void draw();
        });
    },
  };
}
