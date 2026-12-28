// The "torch running down" preset's wiring: build the torches in a circuit
// and write their readouts into the page. `doc` is the page (`document`),
// passed in so these run under node tests with a stand-in.
import { TORCH_CELLS, formatClock, formatPercent, torchStatus } from "./torch.js";

/** Shows only the readout block matching the active preset. */
export function showPresetReadouts(doc, preset) {
  doc.getElementById("rc-readouts").hidden = preset === "torch" || preset === "recharge";
  doc.getElementById("torch-readouts").hidden = preset !== "torch";
  const recharge = doc.getElementById("recharge-readouts");
  if (recharge) recharge.hidden = preset !== "recharge";
}

/** Builds one torch (a cell lighting a 1.5 V, 0.75 W bulb) per entry of TORCH_CELLS; returns `[{ cell, bulb }]`. */
export function buildTorches(c, doc) {
  const torches = TORCH_CELLS.map(({ chemistry, capacityAh }) => {
    const plus = c.node();
    const minus = c.node();
    return {
      cell: c.cell(plus, minus, chemistry, capacityAh),
      bulb: c.bulb(plus, minus, 1.5, 0.75),
    };
  });
  TORCH_CELLS.forEach(({ label }, i) => {
    doc.getElementById(`torch-label-${i}`).textContent = label;
  });
  return torches;
}

/**
 * Writes each torch's charge, terminal voltage, brightness and status, plots
 * its voltage (first torch on line 1, second on line 2) and shows the clock.
 * `parts` is the step's flat results (4 numbers per part: volts, amps, …, glow).
 */
export function updateTorches(c, torches, parts, issues, doc) {
  torches.forEach(({ cell, bulb }, i) => {
    const volts = parts[cell * 4];
    const glow = parts[bulb * 4 + 3];
    if (i === 0) c.plotPush(volts || 0);
    else c.plotPush2(volts || 0);
    doc.getElementById(`torch-soc-${i}`).textContent = formatPercent(c.stateOfCharge(cell));
    doc.getElementById(`torch-v-${i}`).textContent = `${(volts || 0).toFixed(3)} V`;
    doc.getElementById(`torch-glow-${i}`).textContent = formatPercent(glow);
    doc.getElementById(`torch-status-${i}`).textContent = torchStatus(issues, cell, glow);
  });
  doc.getElementById("torch-clock").textContent = formatClock(c.time());
}
