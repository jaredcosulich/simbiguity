// The box shown at the top of the page if the demo cannot start at all
// (for example, the WASM file failed to load).

export function showStartError(err) {
  console.error(err);
  const box = document.createElement("div");
  box.className = "cfl-error visible";
  box.setAttribute("role", "alert");
  box.textContent = `The demo could not start: ${err.message}`;
  document.body.prepend(box);
}
