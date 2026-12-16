export function formatBandStatus(isGrayScott, readouts) {
  if (isGrayScott && !readouts.turingUnstable) {
    return {
      stateText: "Excitable (Gray–Scott)",
      stateClass: "badge-ok",
      badgeText: "Excitable Gray–Scott",
      badgeClass: "badge-ok",
    };
  }
  if (readouts.turingUnstable) {
    return {
      stateText: "Turing unstable",
      stateClass: "badge-ok",
      badgeText: `Band k ∈ [${readouts.kMin.toFixed(2)}, ${readouts.kMax.toFixed(2)}]`,
      badgeClass: "badge-ok",
    };
  }
  return {
    stateText: "Stable (decays)",
    stateClass: "badge-warn",
    badgeText: "Band closed (d < d_c)",
    badgeClass: "badge-warn",
  };
}

export function formatReadoutValues(r) {
  return {
    ratio: r.diffusionRatio.toFixed(2),
    dc: r.criticalDiffusionRatio > 0 ? r.criticalDiffusionRatio.toFixed(2) : "—",
    lambdaTheory: r.fastestWavelength > 0 ? r.fastestWavelength.toFixed(2) : "—",
    lambdaFft: r.measuredWavelength > 0 ? r.measuredWavelength.toFixed(2) : "—",
    contrast: r.contrast.toFixed(3),
    bodyAniso: r.bodyAnisotropy.toFixed(2),
    tailAniso: r.tailTipAnisotropy.toFixed(2),
    scale: `${r.scale.toFixed(2)}× / t=${r.elapsed.toFixed(1)}`,
  };
}

export function updateReadouts(doc, els, state, snap) {
  const r = snap.readouts;
  const status = formatBandStatus(state.isGrayScott, r);
  const stateEl = doc.getElementById("r-state");
  stateEl.textContent = status.stateText;
  stateEl.className = status.stateClass;
  els.bandBadge.textContent = status.badgeText;
  els.bandBadge.className = status.badgeClass;

  const vals = formatReadoutValues(r);
  doc.getElementById("r-ratio").textContent = vals.ratio;
  doc.getElementById("r-dc").textContent = vals.dc;
  doc.getElementById("r-lambda-th").textContent = vals.lambdaTheory;
  doc.getElementById("r-lambda-fft").textContent = vals.lambdaFft;
  doc.getElementById("r-contrast").textContent = vals.contrast;
  doc.getElementById("r-body-aniso").textContent = vals.bodyAniso;
  doc.getElementById("r-tail-aniso").textContent = vals.tailAniso;
  doc.getElementById("r-scale").textContent = vals.scale;

  els.statusEl.textContent = `WASM live · ${snap.width}×${snap.height} body + ${snap.tailWidth}×${snap.tailHeight} tail`;
}

export function syncControlsFromSnap(doc, els, state, snap, targetGrowth) {
  els.ratioSlider.value = String(snap.readouts.diffusionRatio);
  els.ratioVal.textContent = snap.readouts.diffusionRatio.toFixed(1);
  if (state.isGrayScott) {
    els.feedSlider.value = String(snap.readouts.paramA);
    els.feedVal.textContent = snap.readouts.paramA.toFixed(3);
    els.killSlider.value = String(snap.readouts.paramB);
    els.killVal.textContent = snap.readouts.paramB.toFixed(4);
  }
  els.growthSlider.value = String(targetGrowth);
  els.growthVal.textContent = targetGrowth.toFixed(3);
  updateControlsVisibility(doc, els, state);
}

export function updateControlsVisibility(doc, els, state) {
  els.feedWrap.hidden = !state.isGrayScott;
  els.killWrap.hidden = !state.isGrayScott;
  els.ratioWrap.hidden = false;
  els.playBtn.textContent = state.playing ? "Pause" : "Play";

  doc.querySelectorAll(".tabs button").forEach((btn) => {
    btn.setAttribute("aria-selected", String(btn.dataset.tab === state.tab));
  });
  doc.querySelectorAll(".coat-pills button").forEach((btn) => {
    btn.setAttribute("aria-pressed", String(btn.dataset.coat === state.preset));
  });
}
