// controls.js — binds and syncs the Lenses & Mirrors bench tabs, sliders and
// toggles. Pure helpers plus DOM bindings matching the obscura demo's pattern.

import { LENS_BENCHES } from "../../js/engines/optics.js";

/** Which bench tab reads as selected for `state`. Pure. */
export function pressedBenches(state) {
  const out = {};
  for (const b of LENS_BENCHES) out[b] = b === state.bench;
  return out;
}

/** Syncs every button, panel visibility, and slider in `doc` to `state`. */
export function syncControls(doc, state) {
  const pressed = pressedBenches(state);
  for (const b of doc.querySelectorAll("[data-bench]")) {
    b.setAttribute("aria-pressed", String(pressed[b.dataset.bench] === true));
  }
  for (const sec of doc.querySelectorAll("[data-bench-panel]")) {
    sec.hidden = sec.dataset.benchPanel !== state.bench;
  }
  for (const b of doc.querySelectorAll("[data-spec-mode]")) {
    b.setAttribute("aria-pressed", String(b.dataset.specMode === state.spectaclesMode));
  }
  for (const b of doc.querySelectorAll("[data-glasses]")) {
    b.setAttribute("aria-pressed", String((b.dataset.glasses === "on") === state.worn));
  }
  for (const b of doc.querySelectorAll("[data-edge-rays]")) {
    b.setAttribute("aria-pressed", String((b.dataset.edgeRays === "on") === Boolean(state.edgeRays)));
  }
  for (const b of doc.querySelectorAll("[data-lens-form]")) {
    b.setAttribute("aria-pressed", String(b.dataset.lensForm === (state.lensForm ?? "flat-first")));
  }
  for (const b of doc.querySelectorAll("[data-raindrop-k]")) {
    b.setAttribute("aria-pressed", String(Number(b.dataset.raindropK) === (state.raindropReflections ?? 1)));
  }
  const mirror = state.anamorphicMirror ?? "cylinder";
  for (const b of doc.querySelectorAll("[data-anamorphic-mirror]")) {
    b.setAttribute("aria-pressed", String(b.dataset.anamorphicMirror === mirror));
  }
  const cylGroup = doc.getElementById("cylinder-radius-group");
  if (cylGroup) cylGroup.hidden = mirror === "cone";
  const coneGroup = doc.getElementById("cone-angle-group");
  if (coneGroup) coneGroup.hidden = mirror !== "cone";
  const flipBtn = doc.getElementById("flip-lens");
  if (flipBtn) {
    flipBtn.dataset.nextForm = state.lensForm === "flat-first" ? "curved-first" : "flat-first";
  }

  const setVal = (id, v) => {
    const el = doc.getElementById(id);
    if (el) el.value = String(v);
  };
  setVal("u-slider", Math.round(state.objectDistanceM * 1000));
  setVal("f-slider", Math.round(state.focalLengthM * 1000));
  setVal("eye-point-slider", state.eyePointM.toFixed(2));
  setVal("radius-slider", Math.round(state.radiusM * 1000));
  setVal("cone-angle-slider", Math.round(state.coneHalfAngleDeg ?? 30));
  setVal("eye-dist-slider", Math.round(state.eyeDistanceM * 100));

  const eyeDistLabel = doc.getElementById("eye-dist-label");
  if (eyeDistLabel) {
    eyeDistLabel.textContent = mirror === "cone" ? "Eye height above table" : "Eye distance";
  }

  const eyeLabel = doc.getElementById("eye-point-label");
  if (eyeLabel) {
    eyeLabel.textContent =
      state.spectaclesMode === "distance" ? "Far point (furthest sharp)" : "Near point (closest sharp)";
  }
}

/** Connects all interactive controls in `doc` to `go(patch)`. */
export function bindControls(doc, go) {
  for (const b of doc.querySelectorAll("[data-bench]")) {
    b.addEventListener("click", () => go({ bench: b.dataset.bench }));
  }
  for (const b of doc.querySelectorAll("[data-spec-mode]")) {
    b.addEventListener("click", () => {
      const mode = b.dataset.specMode;
      go({ spectaclesMode: mode, eyePointM: mode === "distance" ? 0.5 : 1.0 });
    });
  }
  for (const b of doc.querySelectorAll("[data-glasses]")) {
    b.addEventListener("click", () => go({ worn: b.dataset.glasses === "on" }));
  }
  for (const b of doc.querySelectorAll("[data-edge-rays]")) {
    b.addEventListener("click", () => {
      const on = b.dataset.edgeRays === "on";
      go(on ? { edgeRays: true, focalLengthM: 0.1 } : { edgeRays: false });
    });
  }
  for (const b of doc.querySelectorAll("[data-lens-form]")) {
    b.addEventListener("click", () => go({ edgeRays: true, lensForm: b.dataset.lensForm }));
  }
  for (const b of doc.querySelectorAll("[data-raindrop-k]")) {
    b.addEventListener("click", () =>
      go({ raindropReflections: Number(b.dataset.raindropK) === 2 ? 2 : 1 }),
    );
  }
  for (const b of doc.querySelectorAll("[data-anamorphic-mirror]")) {
    b.addEventListener("click", () =>
      go({ anamorphicMirror: b.dataset.anamorphicMirror === "cone" ? "cone" : "cylinder" }),
    );
  }
  const flipBtn = doc.getElementById("flip-lens");
  flipBtn?.addEventListener("click", () =>
    go({ edgeRays: true, lensForm: flipBtn.dataset.nextForm || "curved-first" }),
  );

  const uSlider = doc.getElementById("u-slider");
  uSlider?.addEventListener("input", () => go({ objectDistanceM: Number(uSlider.value) / 1000 }));

  const fSlider = doc.getElementById("f-slider");
  fSlider?.addEventListener("input", () => go({ focalLengthM: Number(fSlider.value) / 1000 }));

  doc.getElementById("preset-close")?.addEventListener("click", () =>
    go({ bench: "magnifier", focalLengthM: 0.05, objectDistanceM: 0.02, edgeRays: false }),
  );
  doc.getElementById("preset-focus")?.addEventListener("click", () =>
    go({ bench: "magnifier", focalLengthM: 0.05, objectDistanceM: 0.042, edgeRays: false }),
  );
  doc.getElementById("preset-inside")?.addEventListener("click", () =>
    go({ bench: "magnifier", focalLengthM: 0.05, objectDistanceM: 0.04 }),
  );
  doc.getElementById("preset-past")?.addEventListener("click", () =>
    go({ bench: "magnifier", focalLengthM: 0.05, objectDistanceM: 0.085 }),
  );

  const eyeSlider = doc.getElementById("eye-point-slider");
  eyeSlider?.addEventListener("input", () => go({ eyePointM: Number(eyeSlider.value) }));

  const radSlider = doc.getElementById("radius-slider");
  radSlider?.addEventListener("input", () => go({ radiusM: Number(radSlider.value) / 1000 }));

  const coneAngleSlider = doc.getElementById("cone-angle-slider");
  coneAngleSlider?.addEventListener("input", () =>
    go({ coneHalfAngleDeg: Number(coneAngleSlider.value) }),
  );

  const distSlider = doc.getElementById("eye-dist-slider");
  distSlider?.addEventListener("input", () => go({ eyeDistanceM: Number(distSlider.value) / 100 }));
}
