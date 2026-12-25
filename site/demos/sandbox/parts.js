/** All placeable sandbox part kinds, matching `crates/simbiguity-circuits-view-wasm/src/part_codes.rs`. */
export const SANDBOX_PARTS = Object.freeze([
  { kind: 1, name: "Battery", unit: "V", defaultValue: 9 },
  { kind: 2, name: "Switch", unit: "", defaultValue: 0 },
  { kind: 3, name: "Bulb", unit: "V", defaultValue: 9 },
  { kind: 4, name: "Wire", unit: "", defaultValue: 0 },
  { kind: 5, name: "Resistor", unit: "Ω", defaultValue: 100 },
  { kind: 6, name: "Capacitor", unit: "F", defaultValue: 0.01 },
  { kind: 7, name: "Inductor", unit: "H", defaultValue: 0.01 },
]);

/** Looks up metadata for a sandbox part kind code, falling back to a generic label. */
export function partMeta(kind) {
  return SANDBOX_PARTS.find((p) => p.kind === kind) || { kind, name: `Part ${kind}`, unit: "", defaultValue: 0 };
}
