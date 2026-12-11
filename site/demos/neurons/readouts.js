// readouts.js — pure formatting for Neurons demo telemetry strips.

export function formatNumber(val, digits = 1, unit = "") {
  if (val == null || !Number.isFinite(val)) return "—";
  return `${val.toFixed(digits)}${unit ? ` ${unit}` : ""}`;
}

export function formatMembraneReadouts(hhMetrics, fiMetrics) {
  return [
    { label: "Rest", value: formatNumber(hhMetrics.restMv, 1, "mV") },
    { label: "Peak", value: formatNumber(hhMetrics.peakMv, 1, "mV") },
    { label: "Spikes", value: String(Math.round(hhMetrics.spikeCount)) },
    { label: "φ(T)", value: `${hhMetrics.phiTemp.toFixed(2)}×` },
    { label: "LIF rheobase", value: formatNumber(fiMetrics.rheobaseNa, 2, "nA") },
    { label: "LIF rate @ 2 nA", value: formatNumber(fiMetrics.rateAt2NaHz, 2, "Hz") },
  ];
}

export function formatAxonReadouts(propMetrics, helmMetrics, bareRefVel = null) {
  const items = [
    { label: "Velocity", value: formatNumber(propMetrics.velocityMPerS, 2, "m/s") },
    {
      label: "Electrode A",
      value: `${propMetrics.elecAPosMm.toFixed(1)} mm (${formatNumber(propMetrics.arrivalAMs, 2, "ms")})`,
    },
    {
      label: "Electrode B",
      value: `${propMetrics.elecBPosMm.toFixed(1)} mm (${formatNumber(propMetrics.arrivalBMs, 2, "ms")})`,
    },
  ];
  if (helmMetrics) {
    items.push(
      { label: "Helmholtz Δx", value: formatNumber(helmMetrics.separationMm, 1, "mm") },
      { label: "Helmholtz Δt", value: formatNumber(helmMetrics.deltaLatencyMs, 2, "ms") },
      { label: "Δx / Δt", value: formatNumber(helmMetrics.velocityMPerS, 2, "m/s") },
    );
  }
  if (bareRefVel != null && bareRefVel > 0 && propMetrics.velocityMPerS > 0) {
    items.push({
      label: "Myelin speedup",
      value: `${(propMetrics.velocityMPerS / bareRefVel).toFixed(1)}× vs bare`,
    });
  }
  return items;
}

export function formatNetworkReadouts(netMetrics) {
  const alternating = netMetrics.alternations >= Math.max(1, netMetrics.spikesA + netMetrics.spikesB - 2);
  return [
    { label: "Neuron A spikes", value: String(netMetrics.spikesA) },
    { label: "Neuron B spikes", value: String(netMetrics.spikesB) },
    { label: "Alternations", value: String(netMetrics.alternations) },
    {
      label: "Cycle period",
      value: netMetrics.meanPeriodMs > 0 ? formatNumber(netMetrics.meanPeriodMs, 1, "ms") : "—",
    },
    { label: "Phase pattern", value: alternating && netMetrics.alternations >= 4 ? "Anti-phase" : "Uncoupled" },
  ];
}

export function writeReadouts(container, items) {
  if (!container) return;
  container.replaceChildren(
    ...items.map(({ label, value }) => {
      const span = document.createElement("span");
      span.textContent = `${label}:`;
      const strong = document.createElement("strong");
      strong.textContent = value;
      span.appendChild(strong);
      return span;
    }),
  );
}
