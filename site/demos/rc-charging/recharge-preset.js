// The "Recharging from a bench supply" preset's wiring: place a flat NiMH AA
// and a flat alkaline AA each across a 1.6 V supply through a 1 Ω resistor,
// and write their readouts into the page. `doc` is passed in so these run
// under node tests with a stand-in.
import { formatClock, formatPercent } from "./torch.js";

/** The two flat cells compared on the bench charger: NiMH first (plot line 1), alkaline second (line 2). */
export const RECHARGE_CELLS = Object.freeze([
  Object.freeze({ chemistry: 1, capacityAh: 2.0, label: "NiMH AA" }),
  Object.freeze({ chemistry: 0, capacityAh: 2.5, label: "Alkaline AA" }),
]);

/** Starting state of charge for both flat cells on the bench charger. */
export const RECHARGE_INITIAL_SOC = 0.1;

/** Bench supply voltage (V) and series charging resistor (Ω). */
export const RECHARGE_SUPPLY_VOLTS = 1.6;
export const RECHARGE_RESISTOR_OHMS = 1.0;

/** Formats charging current pushed into a cell (negative solver amps) in milliamps, e.g. `"404 mA"`. */
export function formatChargingMilliamps(amps) {
  if (amps === null || amps === undefined || Number.isNaN(amps)) return "–";
  const chargingMa = Math.round(Math.max(0, -amps) * 1000);
  return `${chargingMa} mA`;
}

/** Shows the engine's own `charge-refused` warning for a non-rechargeable cell, else empty string. */
export function rechargeStatus(issues, cellId) {
  const refused = issues.find((i) => i.kind === "charge-refused" && i.part === cellId);
  return refused ? refused.message : "";
}

/**
 * Wires one flat cell (10% SoC) across a 1.6 V bench supply through a 1 Ω
 * charging resistor for each entry in RECHARGE_CELLS; returns `[{ cell, supply, resistor }]`.
 */
export function buildRecharge(c, doc) {
  const chargers = RECHARGE_CELLS.map(({ chemistry, capacityAh }) => {
    const gnd = c.node();
    const supPlus = c.node();
    const cellPlus = c.node();
    return {
      supply: c.battery(supPlus, gnd, RECHARGE_SUPPLY_VOLTS),
      resistor: c.resistor(supPlus, cellPlus, RECHARGE_RESISTOR_OHMS),
      cell: c.cellAt(cellPlus, gnd, chemistry, capacityAh, RECHARGE_INITIAL_SOC),
    };
  });
  RECHARGE_CELLS.forEach(({ label }, i) => {
    doc.getElementById(`recharge-label-${i}`).textContent = label;
  });
  return chargers;
}

/**
 * Writes each cell's charge, terminal voltage, charging current and status,
 * plots NiMH terminal voltage on line 1 and alkaline on line 2, and updates the clock.
 */
export function updateRecharge(c, chargers, parts, issues, doc) {
  chargers.forEach(({ cell }, i) => {
    const volts = parts[cell * 4];
    const amps = parts[cell * 4 + 1];
    if (i === 0) c.plotPush(volts || 0);
    else c.plotPush2(volts || 0);
    doc.getElementById(`recharge-soc-${i}`).textContent = formatPercent(c.stateOfCharge(cell));
    doc.getElementById(`recharge-v-${i}`).textContent = `${(volts || 0).toFixed(3)} V`;
    doc.getElementById(`recharge-i-${i}`).textContent = formatChargingMilliamps(amps);
    doc.getElementById(`recharge-status-${i}`).textContent = rechargeStatus(issues, cell);
  });
  doc.getElementById("recharge-clock").textContent = formatClock(c.time());
}
