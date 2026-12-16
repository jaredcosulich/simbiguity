// controls.js — binds scene tabs, species buttons, growth & season controls.

import { SCENE_META, formatDayOfYear, isFallScene } from "./state.js";

export function syncControls(doc, state, growing) {
  const meta = SCENE_META[state.scene] || SCENE_META["field-oak"];
  doc.body?.classList?.toggle("root-focus", state.scene.startsWith("root-"));
  const titleEl = doc.getElementById("scene-title");
  if (titleEl) titleEl.textContent = meta.title;
  const blurbEl = doc.getElementById("scene-blurb");
  if (blurbEl) blurbEl.textContent = meta.blurb;
  const hintEl = doc.getElementById("scene-hint");
  if (hintEl) hintEl.textContent = meta.hint;

  for (const btn of doc.querySelectorAll(".tabs button[data-scene]")) {
    btn.setAttribute("aria-selected", String(btn.dataset.scene === state.scene));
  }
  for (const btn of doc.querySelectorAll("[data-species]")) {
    btn.setAttribute("aria-pressed", String(btn.dataset.species === state.species));
  }
  for (const btn of doc.querySelectorAll("[data-comp]")) {
    btn.setAttribute("aria-pressed", String(btn.dataset.comp === state.competition));
  }

  const ageSlider = doc.getElementById("age-slider");
  if (ageSlider) ageSlider.value = String(state.age);
  const ageVal = doc.getElementById("age-val");
  if (ageVal) ageVal.textContent = `${state.age} yr`;

  const doySlider = doc.getElementById("doy-slider");
  if (doySlider) doySlider.value = String(Math.round(state.doy));
  const doyVal = doc.getElementById("doy-val");
  if (doyVal) doyVal.textContent = `${formatDayOfYear(state.doy)} (day ${Math.round(state.doy)})`;

  const tempSlider = doc.getElementById("temp-slider");
  if (tempSlider) tempSlider.value = String(state.temp);
  const tempVal = doc.getElementById("temp-val");
  if (tempVal) tempVal.textContent = `${state.temp.toFixed(1)} °C`;

  const hourSlider = doc.getElementById("hour-slider");
  if (hourSlider) hourSlider.value = String(state.hour);
  const hourVal = doc.getElementById("hour-val");
  if (hourVal) {
    const h = Math.floor(state.hour);
    const m = Math.round((state.hour - h) * 60);
    hourVal.textContent = `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")} UTC`;
  }

  const windSlider = doc.getElementById("wind-slider");
  if (windSlider) windSlider.value = String(state.wind);
  const windVal = doc.getElementById("wind-val");
  if (windVal) {
    windVal.textContent = state.wind <= 0.05 ? "0.0 m/s (still)" : `${state.wind.toFixed(1)} m/s`;
  }
  for (const btn of doc.querySelectorAll("[data-wind]")) {
    const target = Number(btn.dataset.wind);
    btn.setAttribute("aria-pressed", String(Math.abs(state.wind - target) < 0.6));
  }

  const growBtn = doc.getElementById("grow-toggle");
  if (growBtn) growBtn.textContent = growing ? "Pause growth" : "Animate growth";

  const fallActive = isFallScene(state.scene);
  const fallGroup = doc.getElementById("fall-controls");
  if (fallGroup) fallGroup.hidden = !fallActive;
  const fallCard = doc.getElementById("fall-trajectory-card");
  if (fallCard) fallCard.hidden = !fallActive;
  const fallRows = doc.getElementById("fall-readout-rows");
  if (fallRows) fallRows.hidden = !fallActive;
  for (const btn of doc.querySelectorAll("[data-fall-mode]")) {
    btn.setAttribute("aria-pressed", String(btn.dataset.fallMode === state.fallMode));
  }
  for (const btn of doc.querySelectorAll("[data-probe]")) {
    btn.setAttribute("aria-pressed", String(btn.dataset.probe === state.probeKind));
  }

  const drought = state.drought ?? 0;
  const droughtSlider = doc.getElementById("drought-slider");
  if (droughtSlider) droughtSlider.value = String(Math.round(drought * 100));
  const droughtVal = doc.getElementById("drought-val");
  if (droughtVal) {
    const pct = Math.round(drought * 100);
    const label = pct >= 85 ? "wilted" : pct >= 45 ? "stressed" : "moist";
    droughtVal.textContent = `${pct}% (${label})`;
  }

  const isTrunk = state.scene === "cut-trunk";
  const gardenStage = doc.getElementById("garden-stage");
  if (gardenStage) gardenStage.hidden = isTrunk;
  const trunkStage = doc.getElementById("trunk-stage");
  if (trunkStage) {
    trunkStage.hidden = !isTrunk;
    trunkStage.dataset.trunkView = state.trunkView || "end-grain";
  }
  const trunkHint = doc.getElementById("trunk-hint");
  if (trunkHint) trunkHint.textContent = meta.hint;

  for (const btn of doc.querySelectorAll("[data-trunk-view]")) {
    btn.setAttribute("aria-pressed", String(btn.dataset.trunkView === (state.trunkView || "end-grain")));
  }
  for (const btn of doc.querySelectorAll("[data-trunk-species]")) {
    btn.setAttribute("aria-pressed", String(btn.dataset.trunkSpecies === state.species));
  }

  const droughtStart = state.droughtStart ?? 40;
  const droughtStartSlider = doc.getElementById("drought-start-slider");
  if (droughtStartSlider) droughtStartSlider.value = String(droughtStart);
  const droughtStartVal = doc.getElementById("drought-start-val");
  if (droughtStartVal) {
    droughtStartVal.textContent = `Years ${droughtStart + 1}–${droughtStart + 10}`;
  }

  const droughtSev = state.droughtSeverity ?? 0.85;
  const droughtSevSlider = doc.getElementById("drought-sev-slider");
  if (droughtSevSlider) droughtSevSlider.value = String(Math.round(droughtSev * 100));
  const droughtSevVal = doc.getElementById("drought-sev-val");
  if (droughtSevVal) {
    droughtSevVal.textContent = droughtSev <= 0.01 ? "0% (none)" : `${Math.round(droughtSev * 100)}%`;
  }

  const shift = state.sampleShift ?? 24;
  const shiftSlider = doc.getElementById("sample-shift-slider");
  if (shiftSlider) shiftSlider.value = String(shift);
  const shiftVal = doc.getElementById("sample-shift-val");
  if (shiftVal) shiftVal.textContent = `+${shift} yr`;

  const chartTitle = doc.getElementById("rings-chart-title");
  const chartSub = doc.getElementById("rings-chart-subtitle");
  if (chartTitle && chartSub) {
    if (state.trunkView === "cross-date") {
      chartTitle.textContent = "Standardised ring-width indices (detrended cross-dating)";
      chartSub.textContent = "Age trend removed · aligned at recovered offset";
    } else {
      chartTitle.textContent = "Annual ring width (mm) across 100 years";
      chartSub.textContent = `Drought yrs ${droughtStart + 1}–${droughtStart + 10} shaded`;
    }
  }
}

export function bindControls(doc, handlers) {
  for (const btn of doc.querySelectorAll(".tabs button[data-scene]")) {
    btn.addEventListener("click", () => handlers.onScene(btn.dataset.scene));
  }
  for (const btn of doc.querySelectorAll("[data-species]")) {
    btn.addEventListener("click", () => handlers.onSpecies(btn.dataset.species));
  }
  for (const btn of doc.querySelectorAll("[data-comp]")) {
    btn.addEventListener("click", () => handlers.onCompetition(btn.dataset.comp));
  }
  for (const btn of doc.querySelectorAll("[data-season-doy]")) {
    btn.addEventListener("click", () => {
      const doy = Number(btn.dataset.seasonDoy);
      const temp = Number(btn.dataset.seasonTemp);
      handlers.onSeasonPreset(doy, temp);
    });
  }
  doc.getElementById("step-year")?.addEventListener("click", () => handlers.onStepYear());
  doc.getElementById("grow-toggle")?.addEventListener("click", () => handlers.onToggleGrow());
  doc.getElementById("reset-seedling")?.addEventListener("click", () => handlers.onResetSeedling());
  doc.getElementById("cut-trunk-btn")?.addEventListener("click", () => handlers.onCutTrunk?.());

  for (const btn of doc.querySelectorAll("[data-trunk-view]")) {
    btn.addEventListener("click", () => handlers.onTrunkView?.(btn.dataset.trunkView));
  }
  for (const btn of doc.querySelectorAll("[data-trunk-species]")) {
    btn.addEventListener("click", () => handlers.onTrunkSpecies?.(btn.dataset.trunkSpecies));
  }
  doc.getElementById("drought-start-slider")?.addEventListener("input", (e) => {
    handlers.onDroughtStart?.(Number(e.target.value));
  });
  doc.getElementById("drought-sev-slider")?.addEventListener("input", (e) => {
    handlers.onDroughtSeverity?.(Number(e.target.value) / 100);
  });
  doc.getElementById("sample-shift-slider")?.addEventListener("input", (e) => {
    handlers.onSampleShift?.(Number(e.target.value));
  });

  doc.getElementById("age-slider")?.addEventListener("input", (e) => {
    handlers.onAge(Number(e.target.value));
  });
  doc.getElementById("doy-slider")?.addEventListener("input", (e) => {
    handlers.onDoy(Number(e.target.value));
  });
  doc.getElementById("temp-slider")?.addEventListener("input", (e) => {
    handlers.onTemp(Number(e.target.value));
  });
  doc.getElementById("hour-slider")?.addEventListener("input", (e) => {
    handlers.onHour(Number(e.target.value));
  });
  doc.getElementById("wind-slider")?.addEventListener("input", (e) => {
    handlers.onWind?.(Number(e.target.value));
  });
  for (const btn of doc.querySelectorAll("[data-wind]")) {
    btn.addEventListener("click", () => {
      handlers.onWind?.(Number(btn.dataset.wind));
    });
  }
  for (const btn of doc.querySelectorAll("[data-fall-mode]")) {
    btn.addEventListener("click", () => {
      handlers.onFallMode?.(btn.dataset.fallMode);
    });
  }
  for (const btn of doc.querySelectorAll("[data-probe]")) {
    btn.addEventListener("click", () => {
      handlers.onDropSingle?.(btn.dataset.probe);
    });
  }
  doc.getElementById("drought-slider")?.addEventListener("input", (e) => {
    handlers.onDrought?.(Number(e.target.value) / 100);
  });
  doc.getElementById("water-left")?.addEventListener("click", () => {
    handlers.onWaterSoil?.(0.24, 0.34, 1.4);
  });
  doc.getElementById("water-right")?.addEventListener("click", () => {
    handlers.onWaterSoil?.(0.76, 0.34, 1.4);
  });
  doc.getElementById("water-even")?.addEventListener("click", () => {
    handlers.onDrought?.(0.0);
  });
  doc.getElementById("step-roots")?.addEventListener("click", () => {
    handlers.onStepRoots?.(5.0);
  });
  doc.getElementById("reset-roots")?.addEventListener("click", () => {
    handlers.onResetRoots?.();
  });
}
