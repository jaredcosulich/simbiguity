import { boot } from "../../js/boot.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { loadCircuitsView } from "../../js/engines/circuits-view.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { isSoftwareExecutor } from "../../js/renderer-select.js";
import { bindLevelSelect, updateLevelSelectUI, updateLevelHintUI } from "./components/level-select.js";
import { bindControls } from "./components/controls.js";
import { GameState } from "./game-state.js";
import { $, stringFromWasm } from "./components/utils.js";
import { updateGoalsUI } from "./components/goals.js";
import { updateExplanationUI, showExplanation } from "./components/explanation-ui.js";
import { handleHash } from "./components/url-state.js";
import { bindPartsTray } from "./components/parts-tray.js";
import { bindBoardInteraction } from "./components/board-interaction.js";
import { applyShareCode, uploadViewMeshes } from "./components/level-loader.js";
import { updateSwapCellUI, bindSwapCellAction } from "./components/swap-cell-action.js";
import { drawView } from "./components/viewport.js";

async function main() {
  const canvas = $("view");
  const gl = canvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const [{ Circuit3D, bridge: { exports: w } }, exec] = await Promise.all([
    loadCircuitsView(new URL("../../pkg/simbiguity_circuits_view_wasm.wasm", import.meta.url)),
    WebGL2Executor.create(gl),
  ]);

  const state = new GameState(w);
  let view = null;
  let currentLevel = "1";
  let activeShareCode = null;
  let selectedKind = 4;
  let currentRot = 0;

  const draw = () => drawView(view, canvas, exec);

  function swapFreshCell() {
    if (!state.levelHandle) return;
    w.circuits_view_puzzle_place(state.levelHandle, 1, 0, 0, 0);
    state.check();
    if (view) {
      view.advance(0.6);
      uploadViewMeshes(view, exec);
    }
    updateUI();
    draw();
  }

  function loadLevel(id, shareCode, swap = false) {
    if (view) view.free();
    currentLevel = id;
    const handle = state.loadLevel(id);
    view = new Circuit3D({ handle });

    if (shareCode) {
      const outcome = applyShareCode(w, handle, shareCode);
      if (!outcome.ok) {
        showExplanation("Error", outcome.error, true);
      } else {
        state.check();
      }
    }

    uploadViewMeshes(view, exec);
    if (w.circuits_view_puzzle_level_title(parseInt(id, 10) - 1) === 0) {
      $("level-desc").textContent = stringFromWasm(w);
    }

    updateLevelHintUI(currentLevel);
    if (swap) {
      swapFreshCell();
    } else {
      updateUI();
      draw();
    }
  }

  function updateUI() {
    const handle = state.levelHandle;
    if (!handle) return;

    const { allPassed, goalCount } = updateGoalsUI(handle, w);
    const solved = JSON.parse(localStorage.getItem("simbiguity.puzzles.solved") || "[]");
    updateLevelSelectUI(w, currentLevel, solved);
    updateSwapCellUI(currentLevel, allPassed);

    activeShareCode = updateExplanationUI(
      handle,
      w,
      allPassed,
      goalCount,
      currentLevel,
      activeShareCode,
      () => {
        if (!solved.includes(currentLevel)) {
          solved.push(currentLevel);
          localStorage.setItem("simbiguity.puzzles.solved", JSON.stringify(solved));
          setTimeout(updateUI, 0);
        }
      },
    );
  }

  const loadLevelCallback = (lvl, s, swap) => {
    if (!view || lvl !== currentLevel || s || swap) {
      loadLevel(lvl, s, swap);
    }
  };
  window.addEventListener("hashchange", () => handleHash(currentLevel, loadLevelCallback));
  bindPartsTray((kind) => { selectedKind = kind; });
  bindBoardInteraction(
    canvas,
    state,
    w,
    () => selectedKind,
    () => currentRot,
    (rot) => { currentRot = rot; },
    exec,
    () => view,
    updateUI,
    draw,
  );
  bindLevelSelect((levelId) => { window.location.hash = `#level=${levelId}`; });
  bindControls(state, () => {
    if (view) {
      uploadViewMeshes(view, exec);
      updateUI();
      draw();
    }
  });
  bindSwapCellAction(swapFreshCell);
  handleHash(currentLevel, loadLevelCallback);

  if (!isSoftwareExecutor(gl)) {
    let last = performance.now();
    const loop = (now) => {
      if (view) {
        view.advance(Math.min(0.25, (now - last) / 1000));
        draw();
      }
      last = now;
      requestAnimationFrame(loop);
    };
    requestAnimationFrame(loop);
  }
  markReadyAfterFirstFrame();
}

boot(main);
