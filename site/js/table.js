// Fills a table body from rows of ready-formatted text. Shared by every demo
// whose bridge hands back table rows: the bridge formats, this only arranges.

// Replaces `tbody`'s rows with one <tr> per row of `rows`, one <td> per cell.
// With `swatch`, each row's first cell is a CSS colour painted as a swatch
// (the curve's colour) instead of shown as text.
export function fillTable(tbody, rows, swatch = false) {
  tbody.replaceChildren(
    ...rows.map((cells) => {
      const tr = document.createElement("tr");
      cells.forEach((text, i) => {
        const td = document.createElement("td");
        if (swatch && i === 0) {
          td.className = "swatch";
          td.style.background = text;
        } else {
          td.textContent = text;
        }
        tr.appendChild(td);
      });
      return tr;
    }),
  );
}
