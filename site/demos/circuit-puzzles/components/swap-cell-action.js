import { $ } from "./utils.js";

/**
 * Returns true when the level 9 quick-swap button should be shown.
 */
export function shouldShowSwapCellAction(currentLevel, allPassed) {
  return String(currentLevel) === "9" && !allPassed;
}

/**
 * Updates visibility of the `#btn-swap-cell` action button and returns the
 * applied visibility state.
 */
export function updateSwapCellUI(currentLevel, allPassed) {
  const visible = shouldShowSwapCellAction(currentLevel, allPassed);
  const swapBtn = $("btn-swap-cell");
  if (swapBtn) {
    swapBtn.classList.toggle("visible", visible);
  }
  return visible;
}

/**
 * Wires the `#btn-swap-cell` button click to `onSwap`, returning true when the
 * button element exists.
 */
export function bindSwapCellAction(onSwap) {
  const swapBtn = $("btn-swap-cell");
  if (!swapBtn) return false;
  swapBtn.addEventListener("click", onSwap);
  return true;
}
