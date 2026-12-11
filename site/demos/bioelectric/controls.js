/**
 * DOM control synchronization, tab switching, event wiring, and EEG scalp-map
 * pointer projection for the Bioelectric Engine demo.
 */

import { parseHash } from "./state.js";

function byId(id) {
  return document.getElementById(id);
}

/**
 * Maps a pointer coordinate over the EEG topoplot canvas to `{ posAngle, depth }`
 * or returns `null` if the pointer lies outside the head disk.
 */
export function pointerToDipoleControls(clientX, clientY, rect, canvasHeight) {
  if (!rect || rect.width <= 0 || rect.height <= 0 || canvasHeight <= 0) {
    return null;
  }
  const cx = rect.width / 2;
  const cy = rect.height / 2 + 6 * (rect.height / canvasHeight);
  const radius = Math.min(rect.width, rect.height) * 0.40;
  const u = (clientX - rect.left - cx) / radius;
  const v = (clientY - rect.top - cy) / radius;
  const dist = Math.hypot(u, v);
  if (dist > 1.05) return null;
  const azDeg = dist > 1e-9 ? (Math.atan2(u, -v) * 180) / Math.PI : 0;
  return {
    posAngle: Math.round(azDeg),
    depth: Math.round(Math.min(72, dist * 72)),
  };
}

export function setActiveTab(view) {
  for (const btn of document.querySelectorAll("[data-view-tab]")) {
    const active = btn.dataset.viewTab === view;
    btn.classList.toggle("active", active);
    btn.setAttribute("aria-selected", String(active));
  }
  for (const panel of document.querySelectorAll("[data-view-panel]")) {
    panel.hidden = panel.dataset.viewPanel !== view;
  }
}

export function syncControlsFromState(state) {
  setActiveTab(state.view);
  byId("head-model").value = state.model;
  byId("head-ref").value = state.reference;
  byId("head-angle").value = String(state.angle);
  byId("head-angle-val").textContent = `${Math.round(state.angle)}°`;
  byId("head-depth").value = String(state.depth);
  byId("head-depth-val").textContent = `${Math.round(state.depth)} mm`;
  byId("head-pos").value = String(state.posAngle);
  byId("head-pos-val").textContent = `${Math.round(state.posAngle)}°`;

  byId("heart-axis").value = String(state.axis);
  byId("heart-axis-val").textContent = `${Math.round(state.axis)}°`;
  byId("heart-swap").value = state.swap;
  byId("heart-mislabel").checked = state.mislabel;

  byId("silent-amp").value = String(state.silentAmp);
  byId("silent-amp-val").textContent = `${state.silentAmp.toFixed(2)}×`;
  byId("silent-site").value = String(state.trueIdx);
}

function wireHeadControls(getState, update) {
  byId("head-model").addEventListener("change", (e) => {
    getState().model = e.target.value;
    update();
  });
  byId("head-ref").addEventListener("change", (e) => {
    getState().reference = e.target.value;
    update();
  });
  byId("head-angle").addEventListener("input", (e) => {
    getState().angle = Number(e.target.value);
    update();
  });
  byId("head-depth").addEventListener("input", (e) => {
    getState().depth = Number(e.target.value);
    update();
  });
  byId("head-pos").addEventListener("input", (e) => {
    getState().posAngle = Number(e.target.value);
    update();
  });
  byId("preset-tangential").addEventListener("click", () => {
    getState().angle = 90;
    getState().depth = 62;
    update();
  });
  byId("preset-radial").addEventListener("click", () => {
    getState().angle = 0;
    getState().depth = 62;
    update();
  });
  byId("preset-center").addEventListener("click", () => {
    getState().depth = 0;
    getState().angle = 90;
    update();
  });

  let draggingHead = false;
  const eegCanvas = byId("eeg-canvas");
  const moveDipole = (ev) => {
    const next = pointerToDipoleControls(
      ev.clientX,
      ev.clientY,
      eegCanvas.getBoundingClientRect(),
      eegCanvas.height,
    );
    if (!next) return;
    getState().posAngle = next.posAngle;
    getState().depth = next.depth;
    update();
  };
  eegCanvas.addEventListener("pointerdown", (ev) => {
    draggingHead = true;
    eegCanvas.setPointerCapture(ev.pointerId);
    moveDipole(ev);
  });
  eegCanvas.addEventListener("pointermove", (ev) => {
    if (draggingHead) moveDipole(ev);
  });
  eegCanvas.addEventListener("pointerup", () => {
    draggingHead = false;
  });
}

function wireHeartControls(getState, update) {
  byId("heart-axis").addEventListener("input", (e) => {
    getState().axis = Number(e.target.value);
    update();
  });
  byId("heart-swap").addEventListener("change", (e) => {
    getState().swap = e.target.value;
    update();
  });
  byId("heart-mislabel").addEventListener("change", (e) => {
    getState().mislabel = e.target.checked;
    update();
  });
  const setAxisPreset = (axis) => () => {
    getState().axis = axis;
    getState().swap = "none";
    getState().mislabel = false;
    update();
  };
  byId("preset-axis-left").addEventListener("click", setAxisPreset(-45));
  byId("preset-axis-normal").addEventListener("click", setAxisPreset(60));
  byId("preset-axis-right").addEventListener("click", setAxisPreset(135));
}

function wireSilentControls(getState, update) {
  byId("silent-amp").addEventListener("input", (e) => {
    getState().silentAmp = Number(e.target.value);
    update();
  });
  byId("silent-site").addEventListener("change", (e) => {
    getState().trueIdx = Number(e.target.value);
    update();
  });
  byId("preset-silent-off").addEventListener("click", () => {
    getState().silentAmp = 0.0;
    update();
  });
  byId("preset-silent-on").addEventListener("click", () => {
    getState().silentAmp = 1.5;
    update();
  });
}

export function wireControls(getState, setState, update) {
  for (const btn of document.querySelectorAll("[data-view-tab]")) {
    btn.addEventListener("click", () => {
      getState().view = btn.dataset.viewTab;
      update();
    });
  }
  wireHeadControls(getState, update);
  wireHeartControls(getState, update);
  wireSilentControls(getState, update);

  window.addEventListener("hashchange", () => {
    setState(parseHash(window.location.hash));
    update();
  });
}
