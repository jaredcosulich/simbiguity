// Tests for the tiny Markdown renderer behind the browser-API docs page.

import assert from "node:assert/strict";
import { test } from "node:test";

import { inline, markdownToHtml } from "./markdown.js";

// markdown_renders_headings_by_level: "## Title" is a second-level heading.
test("markdown_renders_headings_by_level", () => {
  assert.equal(markdownToHtml("# One\n## Two"), "<h1>One</h1>\n<h2>Two</h2>");
});

// markdown_joins_a_paragraph_onto_one_line: lines without a blank line between
// them belong to one paragraph.
test("markdown_joins_a_paragraph_onto_one_line", () => {
  assert.equal(markdownToHtml("first line\nsecond line"), "<p>first line second line</p>");
});

// markdown_escapes_html_instead_of_running_it: the docs are text, so a tag in
// them is shown, never inserted into the page.
test("markdown_escapes_html_instead_of_running_it", () => {
  assert.equal(markdownToHtml("<script>x</script>"), "<p>&lt;script&gt;x&lt;/script&gt;</p>");
});

// markdown_keeps_code_blocks_verbatim: inside a fence, ** and # are code, not
// formatting.
test("markdown_keeps_code_blocks_verbatim", () => {
  assert.equal(markdownToHtml("```\n# not a heading **x**\n```"), "<pre><code># not a heading **x**</code></pre>");
});

// markdown_renders_tables_with_a_header_row: the first row is the header, the
// dashed row is skipped, the rest are body rows.
test("markdown_renders_tables_with_a_header_row", () => {
  assert.equal(
    markdownToHtml("| a | b |\n|---|---|\n| 1 | 2 |"),
    "<table><thead><tr><th>a</th><th>b</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr></tbody></table>",
  );
});

// markdown_renders_ordered_and_unordered_lists: "1." starts an ol, "-" a ul,
// and an indented line continues the item above it.
test("markdown_renders_ordered_and_unordered_lists", () => {
  assert.equal(markdownToHtml("1. one\n   more\n2. two"), "<ol><li>one more</li><li>two</li></ol>");
  assert.equal(markdownToHtml("- a\n- b"), "<ul><li>a</li><li>b</li></ul>");
});

// markdown_renders_block_quotes: "> note" becomes a blockquote.
test("markdown_renders_block_quotes", () => {
  assert.equal(markdownToHtml("> careful\n> here"), "<blockquote>careful here</blockquote>");
});

// inline_formats_code_bold_and_links: the three inline forms the docs use,
// with code left unformatted inside its backticks.
test("inline_formats_code_bold_and_links", () => {
  assert.equal(inline("`a**b**` **bold** [docs](x.html)"), '<code>a**b**</code> <strong>bold</strong> <a href="x.html">docs</a>');
});
