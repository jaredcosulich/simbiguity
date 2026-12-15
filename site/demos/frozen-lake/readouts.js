// readouts.js — writes structured physical telemetry and Gold safe-load badges
// from `IceScene.readouts()` into the DOM sidebar.

function setText(doc, id, text) {
  const el = doc.getElementById(id);
  if (el) el.textContent = text;
}

function setBadge(doc, id, ok, label) {
  const el = doc.getElementById(id);
  if (!el) return;
  el.textContent = `${label}: ${ok ? "SAFE" : "UNSAFE"}`;
  el.dataset.status = ok ? "safe" : "unsafe";
}

/** Populates all numeric readouts, Gold safety badges, and polar pack metrics. */
export function writeReadouts(doc, r) {
  if (!r) return;

  setText(doc, "r-days", `${r.days.toFixed(1)} days`);
  setText(doc, "r-fdd", `${r.fdd.toFixed(0)} °C·d`);
  setText(doc, "r-tf", `${r.freezingPointC.toFixed(2)} °C`);
  setText(doc, "r-tsurf", `${r.surfaceTempC.toFixed(2)} °C`);
  setText(doc, "r-tbed", `${r.bedTempC.toFixed(2)} °C`);

  setText(doc, "r-total-ice", `${r.totalIceCm.toFixed(1)} cm`);
  setText(doc, "r-black-ice", `${r.blackIceCm.toFixed(1)} cm`);
  setText(doc, "r-snow-ice", `${r.snowIceCm.toFixed(1)} cm`);
  setText(doc, "r-refs", `Stefan ${r.stefanCm.toFixed(1)} · And. ${r.andersonCm.toFixed(1)} cm`);

  setText(doc, "r-snow", `${r.snowDepthCm.toFixed(1)} cm`);
  setText(doc, "r-snow-eq", `${r.snowEquivIceM.toFixed(2)} m ice-eq`);
  setText(
    doc,
    "r-freeboard",
    `${r.freeboardCm >= 0 ? "+" : ""}${r.freeboardCm.toFixed(1)} cm ${r.flooded ? "(flooding!)" : ""}`,
  );
  setText(doc, "r-flood-thresh", `${r.floodThresholdCm.toFixed(1)} cm snow`);

  setText(doc, "r-eff-ice", `${r.effectiveIceCm.toFixed(1)} cm`);
  setText(doc, "r-safe-kg", `${Math.round(r.goldSafeKg).toLocaleString("en-US")} kg`);
  setText(doc, "r-load-class", r.loadClass);
  setText(doc, "r-disclaimer", r.disclaimer);

  setBadge(doc, "badge-walker", r.walkerSafe, "Walker (~10 cm)");
  setBadge(doc, "badge-sled", r.snowmobileSafe, "Snowmobile (~13 cm)");
  setBadge(doc, "badge-car", r.carSafe, "Car (20 cm)");

  const polarBox = doc.getElementById("polar-box");
  if (polarBox) polarBox.hidden = !r.isPolar && r.salinityPsu < 1.0;

  setText(doc, "r-ice-sal", `${r.iceSalinityPsu.toFixed(1)} ‰`);
  setText(
    doc,
    "r-brine-vol",
    `${r.brineVolumePpt.toFixed(1)} ‰ (${r.brinePermeable ? "≥ 50‰ permeable" : "< 50‰ sealed"})`,
  );
  setText(doc, "r-brine-rej", `${Math.round(r.brineRejectedGM2).toLocaleString("en-US")} g/m²`);
  setText(doc, "r-leads", `${r.openWaterPct.toFixed(1)}%`);
  setText(doc, "r-ridge", `${r.maxRidgeM.toFixed(2)} m`);
}
