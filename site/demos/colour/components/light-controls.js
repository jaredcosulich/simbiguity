// The light and fade sliders, with the light's name and a chip of its
// colour beside them.

/** Puts both sliders where `state` says and writes the fade amount. */
export function showControls(state, doc = document) {
  doc.getElementById("light").value = String(state.light);
  doc.getElementById("fade").value = String(state.fade);
  doc.getElementById("fade-value").textContent = `${state.fade} %`;
}

/** Names the light (`{ name, hex }` from the bridge) and paints its chip; `null` leaves them. */
export function showLight(light, doc = document) {
  if (!light) return;
  doc.getElementById("light-name").textContent = light.name;
  doc.getElementById("light-chip").style.background = light.hex;
}

/** Calls `onChange({ light })` or `onChange({ fade })` as a slider moves. */
export function onSliders(onChange, doc = document) {
  const light = doc.getElementById("light");
  const fade = doc.getElementById("fade");
  light.addEventListener("input", () => onChange({ light: Number(light.value) }));
  fade.addEventListener("input", () => onChange({ fade: Number(fade.value) }));
}
