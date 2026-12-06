// The "What the importer said" list: one <li> per log line, warnings marked.

/**
 * Replaces the children of `ul` with one item per line.
 * @param {HTMLUListElement} ul
 * @param {{ warning: boolean, text: string }[]} lines from `logLines` / `failureLog`
 */
export function renderLog(ul, lines) {
  ul.replaceChildren(...lines.map(({ warning, text }) => {
    const li = ul.ownerDocument.createElement("li");
    li.textContent = text;
    if (warning) li.className = "warning";
    return li;
  }));
}
