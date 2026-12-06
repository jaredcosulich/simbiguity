// error-panel.js — what the box-drop page shows when it cannot start.

/**
 * Reveals the error panel with `err`'s name and message, and hides the
 * parts of the page that need a running world (canvas, readouts, button).
 * A version mismatch is the expected example: the message says which
 * versions met and to download both files from the same release.
 *
 * @param {(id: string) => { hidden: boolean, textContent: string }} byId
 *   looks an element up by id (`document.getElementById` on the page)
 * @param {Error} err
 */
export function showLoadError(byId, err) {
  byId("error").hidden = false;
  byId("error-text").textContent = `${err.name}: ${err.message}`;
  for (const id of ["readouts", "view", "again"]) byId(id).hidden = true;
}
