// credit-line.js — Attribution, licence link, and adaptation notice for a
// licensed photograph in the Photo-versus-render gallery.

import { el } from "../dom.js";

/** Builds the credit and licence line shown beneath a scored photograph. */
export function renderCreditLine(photo) {
  if (!photo || typeof photo !== "object") return null;
  const license = photo.license || "CC0-1.0";
  const licenseNode = photo.licenseUrl
    ? el("a", { href: photo.licenseUrl, rel: "noopener noreferrer" }, license)
    : license;
  const sourceNode =
    photo.sourceUrl && photo.sourceUrl !== "self"
      ? el("a", { href: photo.sourceUrl, rel: "noopener noreferrer" }, "Source")
      : null;

  const parts = [];
  if (photo.attribution) {
    parts.push("Photo: ", photo.attribution, " · ", licenseNode);
  } else {
    parts.push("Photo: ", photo.author || "Unknown photographer", ", ", licenseNode);
  }
  if (photo.changes) {
    parts.push(", changes: ", photo.changes);
  }
  if (sourceNode) {
    parts.push(" · ", sourceNode);
  }
  return el("div", { class: "credit-line" }, ...parts);
}
