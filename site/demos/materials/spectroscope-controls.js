// spectroscope-controls.js — interactive light-source selector (White / F / d / C)
// and Snell's-law deviation readout controller for the materials Spectroscope scene.

import { spectroscopeHudText } from "./readouts.js";
import { LIGHT_WAVELENGTH_NM, SF11_OPTICAL } from "./state.js";

/**
 * Binds the spectroscope light-source radios and synchronises the HUD readouts
 * with the current scene, light selection, and measured prism deviation angle.
 * @param {Document} doc
 * @param {{
 *   getScene: () => string,
 *   getLight: () => string,
 *   getView: () => object | null,
 *   minDeviationDeg: (nD: number, b: number, nm: number) => number,
 *   onChange: (nextLight: string) => void,
 * }} hooks
 */
export function createSpectroscopeControls(
  doc,
  { getScene, getLight, getView, minDeviationDeg, onChange },
) {
  const panel = doc.getElementById("spectroscope-controls");
  const readout = doc.getElementById("spectroscope-readout");
  const hud = doc.getElementById("spectroscope-hud");
  const radios = Array.from(doc.querySelectorAll('input[name="spectroscope-light"]'));

  function sync() {
    const active = getScene() === "spectroscope";
    if (panel) panel.hidden = !active;
    if (hud) hud.hidden = !active;
    if (!active) return;
    const choice = getLight();
    for (const r of radios) {
      r.checked = r.value === choice;
    }
    const probeNm = LIGHT_WAVELENGTH_NM[choice] || 589.3;
    const predicted = minDeviationDeg(SF11_OPTICAL.nD, SF11_OPTICAL.b, probeNm);
    const view = getView();
    const measured = view ? view.measuredDeviationDeg() : Number.NaN;
    const text = spectroscopeHudText(measured, predicted, choice);
    if (readout) readout.textContent = text;
    if (hud) hud.textContent = text;
  }

  for (const r of radios) {
    r.addEventListener("change", () => {
      if (!r.checked) return;
      onChange(r.value);
    });
  }

  return { sync };
}
