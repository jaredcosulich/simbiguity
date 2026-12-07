// simbiguity.js — the whole JavaScript side of the simbiguity WASM bridge.
//
// No bundler, no npm, no generated glue. Copy this file next to the .wasm
// and import it:
//
//   import { loadCircuits } from "./simbiguity.js";
//   const { Circuit } = await loadCircuits("./pkg/simbiguity_circuits_wasm.wasm");
//   const c = new Circuit();
//
// The Rust side (crates/simbiguity-circuits-wasm) exports plain functions
// over numbers. This file turns them into a small class.

/** Numbers per component in the results buffer: across, current, power, brightness. */
const RESULT_STRIDE = 4;

/** Issue kinds, as numbered by `circuits_issue_kind`. */
export const IssueKind = Object.freeze({
  1: "invalid-value",
  2: "short-circuit",
  3: "battery-loop",
  4: "floating-node",
  5: "open-circuit",
  6: "bulb-blown",
  7: "solver-failure",
  8: "inrush",
  9: "invalid-time-step",
  10: "battery-drained",
  11: "charge-refused",
});

/** Thrown when a bridge call returns a negative status code. */
export class SimbiguityError extends Error {
  constructor(code, message) {
    super(message);
    this.name = "SimbiguityError";
    this.code = code;
  }
}

/**
 * Fetches and instantiates the circuits bridge.
 * @param {string | URL} url where simbiguity_circuits_wasm.wasm is served
 * @returns {Promise<{ Circuit: typeof Circuit, exports: WebAssembly.Exports }>}
 */
export async function loadCircuits(source) {
  // The module imports nothing: the engine needs no host functions.
  const isUrl = typeof source === "string" || source instanceof URL;
  
  let instance;
  if (isUrl) {
    const response = fetch(source);
    if (WebAssembly.instantiateStreaming) {
      instance = (await WebAssembly.instantiateStreaming(response, {}).catch(async () =>
        // Some servers send .wasm without `application/wasm`; fall back.
        WebAssembly.instantiate(await (await fetch(source)).arrayBuffer(), {})
      )).instance;
    } else {
      instance = (await WebAssembly.instantiate(await (await response).arrayBuffer(), {})).instance;
    }
  } else if (source instanceof WebAssembly.Module) {
    instance = await WebAssembly.instantiate(source, {});
  } else {
    // ArrayBuffer, Uint8Array
    instance = (await WebAssembly.instantiate(source, {})).instance;
  }
  const w = instance.exports;
  return { Circuit: circuitClass(w), exports: w };
}

/**
 * The `Circuit` class bound to already-instantiated circuits exports `w`
 * (engines/circuits.js uses this after checking the bridge's version).
 * @param {WebAssembly.Exports} w
 */
export function circuitClass(w) {
  const utf8 = new TextDecoder();
  return class extends Circuit {
    constructor() { super(w, utf8); }
  };
}

/** Turns `NaN` from WASM into `null`, preserving finite numbers including `0`. */
function nanToNull(value) {
  return Number.isNaN(value) ? null : value;
}

/** Turns a negative bridge status into a SimbiguityError carrying Rust's message. */
function checkStatus(w, utf8, status) {
  if (status < 0) {
    const ptr = w.circuits_last_error_ptr();
    const len = w.circuits_last_error_len();
    const bytes = new Uint8Array(w.memory.buffer, ptr, len);
    throw new SimbiguityError(status, utf8.decode(bytes));
  }
  return status;
}

/** Reads back the last solve's issues as `{ kind, part, message }`. */
function readIssues(w, utf8, h, issueCount, check) {
  const issues = [];
  for (let i = 0; i < issueCount; i++) {
    const msgLen = check(w.circuits_issue_message(h, i));
    const ptr = w.circuits_out_ptr();
    const bytes = new Uint8Array(w.memory.buffer, ptr, msgLen);
    issues.push({
      kind: IssueKind[check(w.circuits_issue_kind(h, i))],
      part: check(w.circuits_issue_part(h, i)),
      message: utf8.decode(bytes),
    });
  }
  return issues;
}

/** Copies the solve results buffer out of WASM memory as per-part objects. */
function readSolvedParts(w, h, check) {
  const len = check(w.circuits_results_len(h));
  const raw = Array.from(new Float64Array(w.memory.buffer, w.circuits_results_ptr(h), len));
  const parts = [];
  for (let i = 0; i < len; i += RESULT_STRIDE) {
    parts.push({
      across: nanToNull(raw[i]),
      current: nanToNull(raw[i + 1]),
      power: nanToNull(raw[i + 2]),
      brightness: nanToNull(raw[i + 3]),
    });
  }
  return parts;
}

/** Builds a probe reader handle for a registered probe id. */
function createProbeReader(w, h, probeId) {
  return {
    read: () => {
      const ptr = w.circuits_sim_probe_samples_ptr(h, probeId);
      const len = w.circuits_sim_probe_samples_len();
      return new Float64Array(w.memory.buffer, ptr, len);
    },
  };
}

/** A DC circuit living inside WASM. Call `free()` when done with it. */
class Circuit {
  constructor(w, utf8) {
    this.w = w;
    this.utf8 = utf8;
    this.handle = w.circuits_new();
  }

  /** Turns a negative status into a SimbiguityError carrying Rust's message. */
  check(status) { return checkStatus(this.w, this.utf8, status); }

  /** Adds a junction; returns its node id. */
  node() { return this.check(this.w.circuits_node(this.handle)); }

  /** An ideal battery, `+` at `plus`; returns its component id. */
  battery(plus, minus, volts) { return this.check(this.w.circuits_add_battery(this.handle, plus, minus, volts)); }

  /** A full battery that runs down, `+` at `plus`; `chemistry`: 0 alkaline AA, 1 NiMH AA, 2 9 V, 3 12 V lead-acid. */
  cell(plus, minus, chemistry, capacityAh) {
    return this.check(this.w.circuits_add_cell(this.handle, plus, minus, chemistry, capacityAh));
  }

  /** A battery's state of charge, 0..1 (1 = full). */
  stateOfCharge(id) { return this.w.circuits_state_of_charge(this.handle, id); }

  resistor(a, b, ohms) { return this.check(this.w.circuits_add_resistor(this.handle, a, b, ohms)); }
  capacitor(a, b, farads) { return this.check(this.w.circuits_add_capacitor(this.handle, a, b, farads)); }
  inductor(a, b, henries) { return this.check(this.w.circuits_add_inductor(this.handle, a, b, henries)); }

  /** A bulb rated `watts` at `volts`. */
  bulb(a, b, volts, watts) { return this.check(this.w.circuits_add_bulb(this.handle, a, b, volts, watts)); }

  /** A tungsten-filament bulb rated `watts` at `volts`. */
  tungstenBulb(a, b, volts, watts) { return this.check(this.w.circuits_add_tungsten_bulb(this.handle, a, b, volts, watts)); }

  /** A bulb's filament temperature in kelvin from the last solve, or null. */
  bulbKelvin(id) { return nanToNull(this.w.circuits_bulb_kelvin(this.handle, id)); }

  /** A bulb's luminous flux in lumens from the last solve, or null. */
  bulbLumens(id) { return nanToNull(this.w.circuits_bulb_lumens(this.handle, id)); }

  addBjt(c, b, e, is_pnp, saturation_amps = 1e-14, beta_f = 100, beta_r = 1) {
    return this.check(this.w.circuits_add_bjt(this.handle, c, b, e, is_pnp ? 1 : 0, saturation_amps, beta_f, beta_r));
  }

  addVcvs(out_plus, out_minus, ctrl_plus, ctrl_minus, gain) {
    return this.check(this.w.circuits_add_vcvs(this.handle, out_plus, out_minus, ctrl_plus, ctrl_minus, gain));
  }

  addOpAmp(ctrl_plus, ctrl_minus, out, gain = 1e5, v_sat = 12.0) {
    return this.check(this.w.circuits_add_opamp(this.handle, ctrl_plus, ctrl_minus, out, gain, v_sat));
  }

  diode(a, b, is = 1e-14, n = 1.0) { return this.check(this.w.circuits_add_diode(this.handle, a, b, is, n)); }

  signal(a, b, waveform, amplitude, frequency, phase = 0.0, offset = 0.0) {
    return this.check(this.w.circuits_add_signal(this.handle, a, b, waveform, amplitude, frequency, phase, offset));
  }

  time() { return this.w.circuits_sim_time(this.handle); }

  addProbe(probeType, targetId, capacity) {
    const typeNum = typeof probeType === "boolean" ? (probeType ? 1 : 0) : probeType;
    const probeId = this.check(this.w.circuits_sim_add_probe(this.handle, typeNum, targetId, capacity));
    return createProbeReader(this.w, this.handle, probeId);
  }

  led(a, b, color = "red", rated_amps = 0.02, is = 1.5195e-17, n = 2.0) {
    return this.check(this.w.circuits_add_led(this.handle, a, b, rated_amps, is, n));
  }

  switch(a, b, closed = false) { return this.check(this.w.circuits_add_switch(this.handle, a, b, closed ? 1 : 0)); }
  wire(a, b) { return this.check(this.w.circuits_add_wire(this.handle, a, b)); }

  /** Flips a switch; returns `true` when it is now closed. */
  toggle(id) { return this.check(this.w.circuits_toggle(this.handle, id)) === 1; }

  /** Sets a battery's volts, a resistor's ohms, a bulb's rated volts. */
  setValue(id, value) { this.check(this.w.circuits_set_value(this.handle, id, value)); }

  setIntegrator(method) { this.check(this.w.circuits_set_integrator(this.handle, method)); }
  plotPush(v) { this.check(this.w.circuits_plot_push(this.handle, v)); }
  plotPush2(v) { this.check(this.w.circuits_plot_push2(this.handle, v)); }
  plotDraw(width, height, yMin = 0.0, yMax = 12.0) { this.check(this.w.circuits_plot_draw(this.handle, width, height, yMin, yMax)); }
  replaceBulb(id) { this.check(this.w.circuits_replace_bulb(this.handle, id)); }

  /** Steps the circuit by dt. */
  step(dt) {
    const h = this.handle;
    const issueCount = this.check(this.w.circuits_step(h, dt));
    const solved = this.check(this.w.circuits_has_solution(h)) === 1;
    const len = this.check(this.w.circuits_results_len(h));
    const parts = Array.from(new Float64Array(this.w.memory.buffer, this.w.circuits_results_ptr(h), len));
    return { solved, parts, issues: this.readIssues(issueCount) };
  }

  /** Reads back the last solve's issues as `{ kind, part, message }`. */
  readIssues(issueCount) {
    return readIssues(this.w, this.utf8, this.handle, issueCount, (s) => this.check(s));
  }

  /**
   * Solves the circuit and reads everything back in one go.
   * @returns {{ solved: boolean, parts: Array<{across:number|null,current:number|null,power:number|null,brightness:number|null}>, issues: Array<{kind:string, part:number, message:string}> }}
   */
  solve() {
    const h = this.handle;
    const issueCount = this.check(this.w.circuits_solve(h));
    const solved = this.check(this.w.circuits_has_solution(h)) === 1;
    const parts = readSolvedParts(this.w, h, (s) => this.check(s));
    return { solved, parts, issues: this.readIssues(issueCount) };
  }

  /** Releases the circuit. Using it afterwards throws. */
  free() { this.check(this.w.circuits_free(this.handle)); }
}
