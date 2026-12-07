// Tests for the browser-API docs viewer, with a stand-in for fetch.

import assert from "node:assert/strict";
import { test } from "node:test";

import { renderDoc } from "./viewer.js";

const ok = (text) => async () => ({ ok: true, status: 200, text: async () => text });

// viewer_renders_the_markdown_into_the_page: the fetched Markdown becomes HTML
// in the element (a heading here).
test("viewer_renders_the_markdown_into_the_page", async () => {
  const el = { innerHTML: "Loading…", textContent: "" };
  await renderDoc(el, "browser-api.md", ok("# Browser API"));
  assert.match(el.innerHTML, /<h1[^>]*>Browser API<\/h1>/);
});

// viewer_fetches_the_named_file: the viewer asks for exactly the URL given.
test("viewer_fetches_the_named_file", async () => {
  const asked = [];
  const fetchFn = async (url) => {
    asked.push(url);
    return { ok: true, status: 200, text: async () => "" };
  };
  await renderDoc({ innerHTML: "", textContent: "" }, "browser-api.md", fetchFn);
  assert.deepEqual(asked, ["browser-api.md"]);
});

// viewer_says_when_the_file_is_missing: a 404 replaces "Loading…" with a
// message naming the file, instead of leaving the page stuck.
test("viewer_says_when_the_file_is_missing", async () => {
  const el = { innerHTML: "Loading…", textContent: "" };
  await renderDoc(el, "browser-api.md", async () => ({ ok: false, status: 404 }));
  assert.equal(el.textContent, "Could not load browser-api.md (HTTP 404).");
});
