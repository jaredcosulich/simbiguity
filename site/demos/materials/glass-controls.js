// glass-controls.js — interactive glass-of-water slider controls (IOR,
// roughness, and Beer–Lambert absorption tint) for the materials demo.

/**
 * Pure label and slider value strings for the interactive glass controls.
 * @param {{ ior: number, roughness: number, tint: number }} glassState
 */
export function formatGlassReadouts({ ior, roughness, tint }) {
  const safeIor = Number.isFinite(ior) ? Math.min(2.42, Math.max(1.0, ior)) : 1.333;
  const safeRough = Number.isFinite(roughness) ? Math.min(0.8, Math.max(0.0, roughness)) : 0.02;
  const safeTint = Number.isFinite(tint) ? Math.min(1.0, Math.max(0.0, tint)) : 0.15;
  return {
    iorValue: safeIor.toFixed(2),
    roughValue: safeRough.toFixed(2),
    tintValue: safeTint.toFixed(2),
    tintLabel: `${Math.round(safeTint * 100)}%`,
  };
}

/**
 * Binds the glass-of-water sliders in `doc` and returns `{ sync }` to reflect
 * the current scene and slider values.
 * @param {Document} doc
 * @param {{
 *   getScene: () => string,
 *   getState: () => { ior: number, roughness: number, tint: number },
 *   onChange: (next: { ior: number, roughness: number, tint: number }) => void,
 * }} hooks
 */
export function createGlassControls(doc, { getScene, getState, onChange }) {
  const panel = doc.getElementById("glass-controls");
  const iorInput = doc.getElementById("glass-ior");
  const iorLabel = doc.getElementById("glass-ior-value");
  const roughInput = doc.getElementById("glass-rough");
  const roughLabel = doc.getElementById("glass-rough-value");
  const tintInput = doc.getElementById("glass-tint");
  const tintLabel = doc.getElementById("glass-tint-value");

  function sync() {
    panel.hidden = getScene() !== "glass";
    const fmt = formatGlassReadouts(getState());
    iorInput.value = fmt.iorValue;
    iorLabel.textContent = fmt.iorValue;
    roughInput.value = fmt.roughValue;
    roughLabel.textContent = fmt.roughValue;
    tintInput.value = fmt.tintValue;
    tintLabel.textContent = fmt.tintLabel;
  }

  function onInput() {
    onChange({
      ior: Number(iorInput.value),
      roughness: Number(roughInput.value),
      tint: Number(tintInput.value),
    });
    sync();
  }

  iorInput.addEventListener("input", onInput);
  roughInput.addEventListener("input", onInput);
  tintInput.addEventListener("input", onInput);

  return { sync };
}
