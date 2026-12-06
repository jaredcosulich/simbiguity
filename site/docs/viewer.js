// viewer.js — shows browser-api.md as a web page.

import { markdownToHtml } from "./markdown.js";

/**
 * Fetches a Markdown document and renders it into `el`. If the fetch fails
 * the element says so, instead of staying on "Loading…" forever.
 *
 * @param {{ innerHTML: string, textContent: string }} el where the page goes
 * @param {string} url the Markdown file, relative to the page
 * @param {typeof fetch} fetchFn `fetch`, or a stand-in in tests
 */
export async function renderDoc(el, url, fetchFn) {
  const response = await fetchFn(url);
  if (!response.ok) {
    el.textContent = `Could not load ${url} (HTTP ${response.status}).`;
    return;
  }
  el.innerHTML = markdownToHtml(await response.text());
}
