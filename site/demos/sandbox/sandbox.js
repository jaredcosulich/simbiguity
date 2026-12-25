import { boot } from "../../js/boot.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import "./components/app.js";
export { SANDBOX_PARTS, partMeta } from "./parts.js";
export { seedStarterCircuit } from "./board-controller.js";

async function main() {
  markReadyAfterFirstFrame();
}

if (typeof document !== "undefined") {
  boot(main);
}
