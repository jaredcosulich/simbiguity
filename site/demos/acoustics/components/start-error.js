// The box at the top of the page shown if the demo cannot start at all
// (for example, the WASM file failed to load).

/** Shows `err`'s message in the page's #start-error box. */
export function showStartError(err) {
  const box = document.getElementById("start-error");
  box.textContent = `The acoustics engine could not start: ${err.message}`;
  box.hidden = false;
}
