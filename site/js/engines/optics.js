import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./optics.exports.js";
import {
  ANAMORPHIC_MIRRORS,
  LENS_BENCHES,
  LENS_FORMS,
  createLensesBench,
  decodeLensesEval,
} from "./optics-lenses.js";
import {
  encodeBasinCode,
  renderCausticFrame,
  uploadCausticMeshes,
  uploadCausticTextures,
} from "./optics-scene.js";

export {
  ANAMORPHIC_MIRRORS,
  EXPORTS,
  LENS_BENCHES,
  LENS_FORMS,
  decodeLensesEval,
  encodeBasinCode,
  renderCausticFrame,
  uploadCausticMeshes,
  uploadCausticTextures,
};

export const ENGINE = "optics";
export const ABI_VERSION = 1;

export function decodePoolEval(buf) {
  return {
    nx: buf[0] | 0,
    ny: buf[1] | 0,
    flatIrradiance: buf[2],
    transmittance: buf[3],
    meanRatio: buf[4],
    peakRatio: buf[5],
    incidentPower: buf[6],
    transmittedPower: buf[7],
    totalFloorPower: buf[8],
    time: buf[9],
    lensFocalDepth: buf[10],
    surfaceMaxAbs: buf[11],
  };
}

export function decodeSpectralEval(buf) {
  const base = decodePoolEval(buf);
  return {
    ...base,
    nRed: buf[12],
    nGreen: buf[13],
    nBlue: buf[14],
    peakRed: buf[15],
    peakGreen: buf[16],
    peakBlue: buf[17],
    maxChannelEnergyError: buf[18],
    focalSeparation: buf[19],
  };
}

export function decodeDepthProfile(buf) {
  const points = [];
  for (let i = 0; i + 1 < buf.length; i += 2) {
    points.push({ depth: buf[i], peakRatio: buf[i + 1] });
  }
  return points;
}

function wrapBridge(bridge) {
  const wasm = bridge.exports;

  class CausticPool {
    constructor(nx = 128, ny = 128, cellSize = 0.015) {
      const handle = wasm.optics_pool_new(nx, ny, cellSize) >>> 0;
      if (handle === 0) throw new Error(bridge.lastError());
      this.handle = handle;
      this.nx = nx;
      this.ny = ny;
      this.cellSize = cellSize;
    }

    free() {
      if (this.handle !== 0) {
        bridge.check(wasm.optics_pool_free(this.handle));
        this.handle = 0;
      }
    }

    calm() {
      bridge.check(wasm.optics_pool_calm(this.handle));
    }

    addSource(x, y, frequency, amplitude) {
      bridge.check(wasm.optics_pool_add_source(this.handle, x, y, frequency, amplitude));
    }

    drop(x, y, radius, amplitude) {
      bridge.check(wasm.optics_pool_drop(this.handle, x, y, radius, amplitude));
    }

    step(steps = 1) {
      bridge.check(wasm.optics_pool_step(this.handle, steps));
    }

    setLens(radius = 0.25, aperture = 0.08) {
      bridge.check(wasm.optics_pool_set_lens(this.handle, radius, aperture));
    }

    eval({ sunAltDeg = 75, sunAzDeg = 25, depth = 1.0, nWater = 1.333 } = {}) {
      bridge.check(wasm.optics_pool_eval(this.handle, sunAltDeg, sunAzDeg, depth, nWater));
      const metrics = decodePoolEval(bridge.f64(wasm.optics_out_ptr(), wasm.optics_out_len()));
      const rgbaLen = wasm.optics_rgba_len();
      const half = rgbaLen >> 1;
      const all = bridge.u8(wasm.optics_rgba_ptr(), rgbaLen);
      return {
        metrics,
        surfaceRgba: new Uint8ClampedArray(all.buffer, all.byteOffset, half),
        floorRgba: new Uint8ClampedArray(all.buffer, all.byteOffset + half, half),
      };
    }

    depthProfile({
      sunAltDeg = 75,
      sunAzDeg = 25,
      nWater = 1.333,
      minDepth = 0.25,
      maxDepth = 2.5,
      samples = 24,
    } = {}) {
      bridge.check(
        wasm.optics_pool_depth_profile(
          this.handle,
          sunAltDeg,
          sunAzDeg,
          nWater,
          minDepth,
          maxDepth,
          samples,
        ),
      );
      return decodeDepthProfile(bridge.f64(wasm.optics_out_ptr(), wasm.optics_out_len()));
    }

    setBasin(basin = "pool") {
      bridge.check(wasm.optics_caustics_set_basin(this.handle, encodeBasinCode(basin)));
    }

    setDispersion(scale = 1.0) {
      bridge.check(wasm.optics_caustics_set_dispersion(this.handle, scale));
    }

    setCamera({ yaw = 0.62, pitch = 0.64, distance = 3.15 } = {}) {
      bridge.check(wasm.optics_caustics_set_camera(this.handle, yaw, pitch, distance));
    }

    setCameraLens(focal35mm, ev100) {
      if (typeof wasm.optics_caustics_set_lens === "function") {
        bridge.check(wasm.optics_caustics_set_lens(this.handle, focal35mm, ev100));
      }
    }

    orbit(dYawDeg, dPitchDeg) {
      bridge.check(wasm.optics_caustics_orbit(this.handle, dYawDeg, dPitchDeg));
    }

    zoom(factor) {
      bridge.check(wasm.optics_caustics_zoom(this.handle, factor));
    }

    pokeAt(px, py, width, height, radius = 0.13, amplitude = 0.022) {
      const res = wasm.optics_caustics_poke_at(
        this.handle,
        px,
        py,
        width,
        height,
        radius,
        amplitude,
      );
      if (res < 0) throw new Error(bridge.lastError());
      return res > 0;
    }

    evalSpectral({ sunAltDeg = 75, sunAzDeg = 28, depth = 1.0, dispersion = 1.0 } = {}) {
      bridge.check(
        wasm.optics_caustics_eval_spectral(this.handle, sunAltDeg, sunAzDeg, depth, dispersion),
      );
      return decodeSpectralEval(bridge.f64(wasm.optics_out_ptr(), wasm.optics_out_len()));
    }

    uploadMeshes(exec) {
      uploadCausticMeshes(wasm, bridge, this.handle, exec);
    }

    uploadTextures(exec, dynamicOnly = false) {
      uploadCausticTextures(wasm, bridge, this.handle, exec, dynamicOnly);
    }

    renderFrame(width, height) {
      return renderCausticFrame(wasm, bridge, this.handle, width, height);
    }
  }

  const LensesBench = createLensesBench(wasm, bridge);

  return {
    bridge,
    CausticPool,
    LensesBench,
    fresnelTransmittance(cosI, n1 = 1.0, n2 = 1.333) {
      return wasm.optics_fresnel_transmittance(cosI, n1, n2);
    },
  };
}

export function opticsFromExports(exports) {
  const bridge = bridgeFromExports(exports, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}

export async function loadOptics(
  url = new URL("../../pkg/simbiguity_optics_wasm.wasm", import.meta.url),
) {
  const bridge = await loadBridge(url, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}
