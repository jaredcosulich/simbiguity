// dom.js — element builders shared by every material-catalog component.
// Reads `document` when called so unit tests can inject a fake document.

export const SVG = "http://www.w3.org/2000/svg";

/** Creates an HTML element with attributes, optional `style` map, and children. */
export function el(tag, attrs = {}, ...children) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === null || v === undefined) continue;
    if (k === "style" && typeof v === "object") Object.assign(node.style, v);
    else node.setAttribute(k, String(v));
  }
  node.append(...children);
  return node;
}

/** Creates an SVG element in the SVG namespace with string attributes. */
export function svgEl(tag, attrs = {}) {
  const node = document.createElementNS(SVG, tag);
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, String(v));
  return node;
}
