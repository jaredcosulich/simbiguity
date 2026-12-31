// source-chip.js — clickable citation badge linking to the bibliography entry.

import { el } from "./dom.js";

/** Renders a citation chip for source `key`, highlighting `estimate` entries. */
export function sourceChip(key, sourceMap) {
  const src = sourceMap.get(key);
  const title = src ? `${src.title} (${src.locator})` : key;
  const isEst = key === "estimate";
  return el("a", {
    class: isEst ? "src-chip estimate" : "src-chip",
    href: `#src-${key}`,
    title,
  }, key);
}
