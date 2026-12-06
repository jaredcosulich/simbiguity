// Turns the readouts JSON from the WASM bridge into table rows. The bridge
// has already formatted every number; this only arranges them.

// Rows for the temperatures list: [colour, name, value].
export function probeRows(readouts) {
  return readouts.probes.map((p) => [p.color, p.name, p.celsius]);
}

// Rows for the heat-flow list: [name, value].
export function gaugeRows(readouts) {
  return readouts.gauges.map((g) => [g.name, g.watts]);
}

// Rows for "the same network as a circuit": [part, acts as, value].
export function circuitRows(readouts) {
  return readouts.circuit.map((c) => [c.part, c.as, c.value]);
}

// The heater button's label, or null when the scene has no heater.
export function heaterLabel(readouts) {
  if (readouts.heater === null) return null;
  return readouts.heater === "on" ? `Heat on (${readouts.heaterWatts})` : "Heat off";
}

export function fillTable(tbody, rows, swatch = false) {
  tbody.replaceChildren(
    ...rows.map((cells) => {
      const tr = document.createElement("tr");
      cells.forEach((text, i) => {
        const td = document.createElement("td");
        if (swatch && i === 0) {
          td.className = "swatch";
          td.style.background = text;
        } else {
          td.textContent = text;
        }
        tr.appendChild(td);
      });
      return tr;
    }),
  );
}
