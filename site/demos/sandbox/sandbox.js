import { boot } from "../../js/boot.js";
import "./components/app.js";

async function main() {
  const canvas = document.querySelector("sandbox-board-area").querySelector("#board-canvas");
  console.log("Booted sandbox UI");
}

boot(main);
