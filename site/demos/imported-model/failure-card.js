// The dashed "This model could not be loaded" card that stands in for the
// canvas when the reader refuses a file.

/**
 * Shows the failure card with `reason` in place of the canvas and its hint,
 * or (when `reason` is null) hides the card and shows the canvas again.
 * @param {Document} doc
 * @param {HTMLCanvasElement} canvas
 * @param {string | null} reason the sentence from `failedReason`
 */
export function showFailure(doc, canvas, reason) {
  const failed = reason !== null;
  canvas.hidden = failed;
  doc.getElementById("hint").hidden = failed;
  doc.getElementById("failed").hidden = !failed;
  if (failed) doc.getElementById("failed-reason").textContent = reason;
}
