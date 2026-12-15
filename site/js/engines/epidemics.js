// epidemics.js — the browser API for simbiguity's contact-network & SIR/SEIR epidemics bridge.
//
//   const epidemics = await loadEpidemics("./simbiguity_epidemics_wasm.wasm");
//   const scene = epidemics.scene({ scene: "well-mixed", r0: 2.5 });

import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "epidemics";

/** The browser API version this module speaks (`epidemics_abi_version`). */
export const ABI_VERSION = 1;

/** Numeric codes for the four built-in epidemic demonstration scenes. */
export const SCENES = Object.freeze({
  "well-mixed": 0,
  fizzle: 1,
  vaccination: 2,
  distancing: 3,
});

/** Numeric codes for the three contact-network generators. */
export const NETWORKS = Object.freeze({
  "erdos-renyi": 0,
  "scale-free": 1,
  "small-world": 2,
});

/** Numeric codes for vaccination targeting strategies. */
export const STRATEGIES = Object.freeze({
  random: 0,
  targeted: 1,
  ring: 2,
});

/** Every export of simbiguity_epidemics_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "epidemics_abi_version",
  "epidemics_cmp_statuses_ptr",
  "epidemics_edge_count",
  "epidemics_edges_ptr",
  "epidemics_ensemble_ptr",
  "epidemics_ensemble_runs",
  "epidemics_ensemble_stride",
  "epidemics_free",
  "epidemics_history_len",
  "epidemics_history_ptr",
  "epidemics_history_stride",
  "epidemics_last_error_len",
  "epidemics_last_error_ptr",
  "epidemics_new",
  "epidemics_node_count",
  "epidemics_node_positions_ptr",
  "epidemics_readouts_len",
  "epidemics_readouts_ptr",
  "epidemics_statuses_ptr",
  "epidemics_step",
  "epidemics_toggle_person",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Wraps one WASM epidemic scene handle with typed-array snapshot readers.
 */
export class EpidemicSceneHandle {
  constructor(bridge, handle) {
    this.bridge = bridge;
    this.handle = handle;
    this._freed = false;
  }

  /** Releases the underlying WASM handle (idempotent). */
  free() {
    if (this._freed) return;
    this._freed = true;
    this.bridge.exports.epidemics_free(this.handle);
  }

  /** Advances the scene by `steps` fixed steps of `dt` days. */
  step(dt, steps = 1) {
    this.bridge.check(this.bridge.exports.epidemics_step(this.handle, dt, steps));
  }

  /** Applies an interactive action (`0=vaccinate`, `1=infect`, `2=toggle isolate`) to one person. */
  togglePerson(personId, action = 0) {
    this.bridge.check(this.bridge.exports.epidemics_toggle_person(this.handle, personId, action));
  }

  /** Copies the static network layout (`positions`: `[x,y,deg,...]`, `edges`: `[u,v,...]`). */
  networkGeometry() {
    const w = this.bridge.exports;
    const nodeCount = w.epidemics_node_count(this.handle) >>> 0;
    const edgeCount = w.epidemics_edge_count(this.handle) >>> 0;
    const positions = new Float32Array(
      this.bridge.f32(w.epidemics_node_positions_ptr(this.handle), nodeCount * 3),
    );
    const edges = new Uint32Array(
      this.bridge.u32(w.epidemics_edges_ptr(this.handle), edgeCount * 2),
    );
    return { nodeCount, edgeCount, positions, edges };
  }

  /** Reads the latest statuses, time-series history, Gillespie ensemble, and summary readouts. */
  snapshot() {
    const w = this.bridge.exports;
    const nodeCount = w.epidemics_node_count(this.handle) >>> 0;
    const statuses = new Uint8Array(
      this.bridge.u8(w.epidemics_statuses_ptr(this.handle), nodeCount),
    );
    const cmpStatuses = new Uint8Array(
      this.bridge.u8(w.epidemics_cmp_statuses_ptr(this.handle), nodeCount),
    );
    const historyLen = w.epidemics_history_len(this.handle) >>> 0;
    const historyStride = w.epidemics_history_stride() >>> 0;
    const history = new Float32Array(
      this.bridge.f32(w.epidemics_history_ptr(this.handle), historyLen * historyStride),
    );
    const ensembleRuns = w.epidemics_ensemble_runs() >>> 0;
    const ensembleStride = w.epidemics_ensemble_stride() >>> 0;
    const ensemble = new Float32Array(
      this.bridge.f32(w.epidemics_ensemble_ptr(this.handle), ensembleRuns * ensembleStride),
    );
    const rLen = w.epidemics_readouts_len() >>> 0;
    const r = this.bridge.f64(w.epidemics_readouts_ptr(this.handle), rLen);

    return {
      nodeCount,
      statuses,
      cmpStatuses,
      historyLen,
      historyStride,
      history,
      ensembleRuns,
      ensembleStride,
      ensemble,
      readouts: {
        time: r[0],
        r0: r[1],
        herdImmunityThreshold: r[2],
        analyticalFinalSize: r[3],
        susceptible: r[4],
        infected: r[5],
        recovered: r[6],
        vaccinated: r[7],
        isolated: r[8],
        peakInfected: r[9],
        totalEverInfected: r[10],
        effectiveR: r[11],
        meanDegree: r[12],
        clustering: r[13],
        odeInfected: r[14],
        odePeakInfected: r[15],
        odeSPeakRatio: r[16],
        cmpInfected: r[17],
        cmpPeakInfected: r[18],
        cmpTotalEverInfected: r[19],
        cmpVaccinated: r[20],
        ensembleFizzles: r[21],
        ensembleOutbreaks: r[22],
        population: r[23],
      },
    };
  }
}

/**
 * Fetches, instantiates and checks the epidemics bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadEpidemics(source) {
  return epidemicsApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function epidemicsFromExports(exports) {
  return epidemicsApi(bridgeFromExports(exports, SPEC));
}

function epidemicsApi(bridge) {
  return {
    bridge,
    SCENES,
    NETWORKS,
    STRATEGIES,
    /** Creates an interactive epidemic scene from named options. */
    scene(opts = {}) {
      const sceneCode =
        typeof opts.scene === "number" ? opts.scene : (SCENES[opts.scene] ?? SCENES["well-mixed"]);
      const networkCode =
        typeof opts.network === "number"
          ? opts.network
          : (NETWORKS[opts.network] ?? NETWORKS["erdos-renyi"]);
      const strategyCode =
        typeof opts.strategy === "number"
          ? opts.strategy
          : (STRATEGIES[opts.strategy] ?? STRATEGIES.targeted);
      const r0 = opts.r0 ?? 2.5;
      const vaxCov = opts.vax ?? 0.0;
      const distScale = opts.dist ?? 1.0;
      const isoRate = opts.isolate ?? 0.0;
      const seed = (opts.seed ?? 42) >>> 0;

      const handle = bridge.exports.epidemics_new(
        sceneCode,
        networkCode,
        r0,
        vaxCov,
        strategyCode,
        distScale,
        isoRate,
        seed,
      );
      if (handle === 0) {
        bridge.check(-2);
      }
      return new EpidemicSceneHandle(bridge, handle);
    },
  };
}
