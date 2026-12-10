// metal-controls.js — interactive metal picker and thin-film / temper
// thickness slider (0–400 nm) for the materials demo.

import { DEFAULT_METAL_FILM, METAL_CHOICES } from "./state.js";

/**
 * Human-readable heat-tint stage label for iron-oxide film thickness (nm).
 * @param {number} filmNm
 * @returns {string}
 */
export function temperStageLabel(filmNm) {
  const d = Number.isFinite(filmNm) ? Math.max(0, filmNm) : 0;
  if (d < 5) return "Bare";
  if (d < 26) return "Straw";
  if (d < 36) return "Bronze";
  if (d < 44) return "Purple";
  if (d < 78) return "Blue";
  if (d < 120) return "2nd-order straw";
  return "2nd-order band";
}

/**
 * Pure label and input value strings for the metal & thin-film controls.
 * @param {{ metal: string, film: number }} metalFilmState
 */
export function formatMetalFilmReadouts({ metal, film }) {
  const safeMetal = METAL_CHOICES.includes(metal) ? metal : DEFAULT_METAL_FILM.metal;
  const safeFilm = Number.isFinite(film) ? Math.min(400, Math.max(0, Math.round(film))) : DEFAULT_METAL_FILM.film;
  const stage = safeMetal === "iron" ? ` · ${temperStageLabel(safeFilm)}` : "";
  return {
    metalValue: safeMetal,
    filmValue: String(safeFilm),
    filmLabel: `${safeFilm} nm${stage}`,
  };
}

/**
 * Binds the metal picker and film-thickness/temper slider in `doc` and returns
 * `{ sync }` to reflect the current scene and control values.
 * @param {Document} doc
 * @param {{
 *   getScene: () => string,
 *   getState: () => { metal: string, film: number },
 *   onChange: (next: { metal: string, film: number }, meta: { metalChanged: boolean }) => void,
 * }} hooks
 */
export function createMetalControls(doc, { getScene, getState, onChange }) {
  const panel = doc.getElementById("metal-controls");
  const metalSelect = doc.getElementById("metal-picker");
  const filmInput = doc.getElementById("film-thickness");
  const filmLabel = doc.getElementById("film-thickness-value");

  function sync() {
    panel.hidden = getScene() !== "temper";
    const fmt = formatMetalFilmReadouts(getState());
    metalSelect.value = fmt.metalValue;
    filmInput.value = fmt.filmValue;
    filmLabel.textContent = fmt.filmLabel;
  }

  function emit(metalChanged) {
    onChange(
      {
        metal: metalSelect.value,
        film: Number(filmInput.value),
      },
      { metalChanged },
    );
    sync();
  }

  metalSelect.addEventListener("change", () => emit(true));
  filmInput.addEventListener("input", () => emit(false));

  return { sync };
}
