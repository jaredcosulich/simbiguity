// The scene tabs and what goes with them: which tab is selected, which
// paragraph explains it, and which sliders it uses.

/**
 * Selects the tab for `name`, shows only its explanation, hides the light
 * slider for the black-body strip (which has no lamp) and shows the fade
 * slider only for fading.
 */
export function showScene(name, doc = document) {
  for (const b of doc.querySelectorAll("[data-scene]")) b.setAttribute("aria-selected", String(b.dataset.scene === name));
  for (const p of doc.querySelectorAll("[data-about]")) p.hidden = p.dataset.about !== name;
  doc.getElementById("light-controls").hidden = name === "blackbody";
  doc.getElementById("fade-controls").hidden = name !== "fading";
}

/** Calls `onPick(scene)` when a tab is clicked. */
export function onSceneTab(onPick, doc = document) {
  for (const b of doc.querySelectorAll("[data-scene]")) b.addEventListener("click", () => onPick(b.dataset.scene));
}
