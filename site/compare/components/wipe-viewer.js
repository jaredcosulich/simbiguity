// wipe-viewer.js — CSS-clipped photograph-versus-render wipe slider component.

import { el } from "../dom.js";

/** Renders the CSS-clipped photo/render wipe comparison viewer. */
export function renderWipeViewer(pair, { initialSplit = 50, assetBase = "" } = {}) {
  const split = Math.max(0, Math.min(100, Number(initialSplit) || 50));
  const photoSrc = `${assetBase}${pair.photo.path}`;
  const renderSrc = `${assetBase}${pair.render.path}`;

  const renderLayer = el(
    "div",
    { class: "wipe-layer wipe-render" },
    el("img", {
      src: renderSrc,
      alt: `${pair.title} — simbiguity render`,
      loading: "lazy",
    }),
  );
  const photoLayer = el(
    "div",
    {
      class: "wipe-layer wipe-photo",
      style: `clip-path: inset(0 ${100 - split}% 0 0);`,
    },
    el("img", {
      src: photoSrc,
      alt: `${pair.title} — real photograph`,
      loading: "lazy",
    }),
  );
  const divider = el("div", {
    class: "wipe-divider",
    style: `left: ${split}%;`,
    "aria-hidden": "true",
  });

  const stage = el(
    "div",
    { class: "wipe-stage", "data-pair": pair.id },
    renderLayer,
    photoLayer,
    divider,
    el("span", { class: "wipe-tag left" }, "Photograph"),
    el("span", { class: "wipe-tag right" }, "Render"),
  );

  const slider = el("input", {
    type: "range",
    min: "0",
    max: "100",
    value: String(split),
    "aria-label": `Wipe between photograph and render for ${pair.title}`,
  });
  const readout = el("span", { class: "mono" }, `${split}%`);

  if (typeof slider.addEventListener === "function") {
    slider.addEventListener("input", () => {
      const pct = Math.max(0, Math.min(100, Number(slider.value) || 0));
      photoLayer.style.clipPath = `inset(0 ${100 - pct}% 0 0)`;
      divider.style.left = `${pct}%`;
      readout.textContent = `${pct}%`;
    });
  }

  return el(
    "div",
    { class: "wipe-wrap" },
    stage,
    el("label", { class: "wipe-controls" }, "Photo", slider, "Render", readout),
  );
}
