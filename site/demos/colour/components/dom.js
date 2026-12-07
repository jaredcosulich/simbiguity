// dom.js — the two element builders every colour component uses. They read
// `document` when called, so tests can hand in a fake one.

export const SVG = "http://www.w3.org/2000/svg";

/**
 * An HTML element with attributes and children. `style` takes an object of
 * CSS properties; every other attribute is set as a string.
 */
export function el(tag, attrs = {}, ...children) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === "style") Object.assign(e.style, v);
    else e.setAttribute(k, v);
  }
  e.append(...children);
  return e;
}

/** An SVG element with string attributes. */
export function svgEl(tag, attrs = {}) {
  const e = document.createElementNS(SVG, tag);
  for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v);
  return e;
}
