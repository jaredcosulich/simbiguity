/**
 * The Breeze slider for the cloth presets: a wind in m/s blowing through
 * the curtain, flag or rope along +z.
 *
 * Until the slider is touched (or the URL names a breeze) each cloth preset
 * keeps its own wind: still air for the curtain, a steady wind for the flag.
 * That "not set" state is `null`, shown as "preset".
 */

/** The slider's markup, placed inside the physics controls panel. */
export const BREEZE_HTML = `
      <label>Breeze (m/s):
        <input type="range" id="wind" min="0" max="10" step="0.5" value="0">
        <output id="wind-value"></output>
      </label>`;

/** Whether a state names its own breeze (`null`/`undefined` mean "the preset's"). */
export function windIsSet(wind) {
  return wind !== null && wind !== undefined;
}

/** What the readout beside the slider says. */
export function windLabel(set, value) {
  return set ? String(value) : "preset";
}

/**
 * Wires the slider inside `container` (which holds `BREEZE_HTML`) to
 * `state.wind`. `onChange` runs when the user lets go of the slider.
 * Returns `read()` (the breeze to put in the state: a number, or `null`
 * while untouched) and `sync(state)` (show a state from the URL).
 */
export function bindBreeze(container, state, onChange) {
  const input = container.querySelector("#wind");
  const output = container.querySelector("#wind-value");
  let set = false;
  const show = () => { output.textContent = windLabel(set, input.value); };
  const sync = (s) => {
    set = windIsSet(s.wind);
    input.value = set ? s.wind : 0;
    show();
  };
  input.oninput = () => { set = true; show(); };
  input.onchange = onChange;
  sync(state);
  return { read: () => (set ? parseFloat(input.value) : null), sync };
}

/**
 * The Breeze slider as its own element, for the controls panel (or shown
 * on its own). Returns `{ container, read, sync }` like the panel itself.
 */
export function BreezeControl(state = {}, onChange = () => {}) {
  const container = document.createElement("span");
  container.className = "breeze-control";
  container.innerHTML = BREEZE_HTML;
  return { container, ...bindBreeze(container, { wind: state.wind ?? null }, onChange) };
}
