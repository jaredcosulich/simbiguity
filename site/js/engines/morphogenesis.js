// morphogenesis.js — the browser API for simbiguity's Turing reaction-diffusion bridge.

import { bridgeFromExports, loadBridge } from "./bridge.js";

export const ENGINE = "morphogenesis";
export const EXPORT_PREFIX = "morphogenesis_";
export const ABI_VERSION = 1;

export const PRESET_CODES = Object.freeze({
  leopard: 0,
  tail: 1,
  mitosis: 2,
  vanish: 3,
  zebra: 4,
  cheetah: 5,
  giraffe: 6,
  pufferfish: 7,
  "gierer-meinhardt": 8,
});

export const EXPORTS = Object.freeze([
  "morphogenesis_abi_version",
  "morphogenesis_activator_ptr",
  "morphogenesis_dispersion_len",
  "morphogenesis_dispersion_ptr",
  "morphogenesis_height",
  "morphogenesis_last_error_len",
  "morphogenesis_last_error_ptr",
  "morphogenesis_new",
  "morphogenesis_paint_spot",
  "morphogenesis_preset_code",
  "morphogenesis_preset_turing_unstable",
  "morphogenesis_readouts_len",
  "morphogenesis_readouts_ptr",
  "morphogenesis_set_diffusion_ratio",
  "morphogenesis_set_gray_scott",
  "morphogenesis_set_growth",
  "morphogenesis_step",
  "morphogenesis_tail_activator_ptr",
  "morphogenesis_tail_height",
  "morphogenesis_tail_width",
  "morphogenesis_width",
]);

/** Decodes the flat 20-element `Float64Array` summary readouts buffer. */
export function decodeReadouts(buf) {
  return {
    elapsed: buf[0] ?? 0,
    turingUnstable: (buf[1] ?? 0) > 0.5,
    diffusionRatio: buf[2] ?? 0,
    criticalDiffusionRatio: buf[3] ?? 0,
    fastestWavelength: buf[4] ?? 0,
    measuredWavelength: buf[5] ?? 0,
    bodyAnisotropy: buf[6] ?? 0,
    tailBaseAnisotropy: buf[7] ?? 0,
    tailTipAnisotropy: buf[8] ?? 0,
    contrast: buf[9] ?? 0,
    minActivator: buf[10] ?? 0,
    maxActivator: buf[11] ?? 0,
    scale: buf[12] ?? 1,
    kMin: buf[13] ?? 0,
    kMax: buf[14] ?? 0,
    kPeak: buf[15] ?? 0,
    maxGrowthRate: buf[16] ?? 0,
    tailTipCutoffK: buf[17] ?? 0,
    paramA: buf[18] ?? 0,
    paramB: buf[19] ?? 0,
  };
}

/** Resolves a preset name or numeric code to its WASM preset code. */
export function presetCodeFor(preset) {
  if (typeof preset === "number" && Number.isInteger(preset) && preset >= 0 && preset <= 8) {
    return preset;
  }
  const code = PRESET_CODES[preset];
  if (code === undefined) {
    throw new Error(`unknown morphogenesis preset: ${String(preset)}`);
  }
  return code;
}

function wrapBridge(bridge) {
  const wasm = bridge.exports;

  const check = (ok) => {
    if (ok === 0) throw new Error(bridge.lastError() || "morphogenesis bridge error");
  };

  const snapshot = () => {
    const width = wasm.morphogenesis_width() | 0;
    const height = wasm.morphogenesis_height() | 0;
    const count = width * height;
    const activator =
      count > 0 ? bridge.f64(wasm.morphogenesis_activator_ptr(), count).slice() : new Float64Array(0);

    const tailWidth = wasm.morphogenesis_tail_width() | 0;
    const tailHeight = wasm.morphogenesis_tail_height() | 0;
    const tailCount = tailWidth * tailHeight;
    const tailActivator =
      tailCount > 0
        ? bridge.f64(wasm.morphogenesis_tail_activator_ptr(), tailCount).slice()
        : new Float64Array(0);

    const dispLen = wasm.morphogenesis_dispersion_len() | 0;
    const dispersion =
      dispLen > 0
        ? bridge.f64(wasm.morphogenesis_dispersion_ptr(), dispLen * 2).slice()
        : new Float64Array(0);

    const rLen = wasm.morphogenesis_readouts_len() | 0;
    const readouts = decodeReadouts(
      rLen > 0 ? bridge.f64(wasm.morphogenesis_readouts_ptr(), rLen) : new Float64Array(20),
    );

    return {
      width,
      height,
      activator,
      tailWidth,
      tailHeight,
      tailActivator,
      dispersion,
      dispersionCount: dispLen,
      readouts,
    };
  };

  return {
    bridge,
    createScene({
      preset = "leopard",
      seed = 42,
      diffusionRatio = 0,
      feed = 0,
      kill = 0,
      growthRate = 0,
    } = {}) {
      const code = presetCodeFor(preset);
      check(wasm.morphogenesis_new(code, seed >>> 0, diffusionRatio, feed, kill, growthRate));
      return snapshot();
    },
    step(steps = 10, dt = 0.05) {
      check(wasm.morphogenesis_step(steps >>> 0, dt));
      return snapshot();
    },
    setDiffusionRatio(ratio) {
      check(wasm.morphogenesis_set_diffusion_ratio(ratio));
      return snapshot();
    },
    setGrayScott(feed, kill) {
      check(wasm.morphogenesis_set_gray_scott(feed, kill));
      return snapshot();
    },
    setGrowth(rate) {
      check(wasm.morphogenesis_set_growth(rate));
      return snapshot();
    },
    paintSpot(target, u, v, radius = 0.06) {
      check(wasm.morphogenesis_paint_spot(target >>> 0, u, v, radius));
      return snapshot();
    },
    snapshot,
  };
}

export function morphogenesisFromExports(exports) {
  const bridge = bridgeFromExports(exports, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}

export async function loadMorphogenesis(
  url = new URL("../../pkg/simbiguity_morphogenesis_wasm.wasm", import.meta.url),
) {
  const bridge = await loadBridge(url, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}
