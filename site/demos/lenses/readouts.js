// readouts.js — formats the optical numbers returned by Rust into clear
// equations (`1/u + 1/v = 1/f`), magnification, image kind, prescription in
// dioptres and blur circle. Pure apart from `writeReadouts`.

/** Formats a small distance in metres directly as millimetres (e.g. "4.6 mm"). */
export function fmtMm(m) {
  if (!Number.isFinite(m)) return "∞";
  const sign = m < 0 ? "−" : "";
  return `${sign}${(Math.abs(m) * 1000).toFixed(1)} mm`;
}

/** Formats a distance in metres cleanly as cm or m. */
export function fmtLen(m) {
  if (!Number.isFinite(m)) return "∞";
  const sign = m < 0 ? "−" : "";
  const abs = Math.abs(m);
  if (abs < 0.01) return `${sign}${(abs * 1000).toFixed(1)} mm`;
  if (abs < 1.0) return `${sign}${(abs * 100).toFixed(1)} cm`;
  return `${sign}${abs.toFixed(2)} m`;
}

/** Formats lens power in signed dioptres (e.g. "+3.0 D", "−2.0 D"). */
export function fmtDioptres(d) {
  if (!Number.isFinite(d)) return "0 D";
  if (Math.abs(d) < 0.005) return "0.0 D";
  const sign = d > 0 ? "+" : "−";
  return `${sign}${Math.abs(d).toFixed(1)} D`;
}

/** Formats the thin-lens equation `1/u + 1/v = 1/f` with numbers filled in. */
export function formatThinLensEquation(u, v, f, atInfinity) {
  const invU = (1 / u).toFixed(1);
  const invF = (1 / f).toFixed(1);
  if (atInfinity || !Number.isFinite(v)) {
    return `1/${u.toFixed(3)} + 0 = 1/${f.toFixed(3)} (${invU} + 0 = ${invF} D)`;
  }
  const invV = 1 / v;
  const vSign = invV >= 0 ? "+" : "−";
  const vStr = v < 0 ? `(−${Math.abs(v).toFixed(3)})` : v.toFixed(3);
  return `1/${u.toFixed(3)} + 1/${vStr} = 1/${f.toFixed(3)} (${invU} ${vSign} ${Math.abs(invV).toFixed(1)} = ${invF} D)`;
}

/** Formats the spherical-aberration readout block when edge-ray tracing is active. Pure. */
export function edgeRaysReadoutText(r) {
  const formLabel =
    r.lensForm === "curved-first"
      ? "Plano-convex (curved first, q = +1)"
      : r.lensForm === "best-form"
        ? "Best-form singlet (q = +0.71)"
        : "Plano-convex (flat first, q = −1)";
  const lsa = fmtMm(r.lsaM);
  const seidel = fmtMm(r.seidelLsaM);
  const hMm = fmtMm(r.rayHeightM);
  return {
    equation: `LSA = ${lsa} · Seidel ${seidel} (h = ${hMm})`,
    distances: `f ${fmtLen(r.focalLengthM)} · h ${hMm} · n = 1.5`,
    magnification: `Seidel ${(r.seidelCoeff ?? 0).toFixed(2)} m⁻¹`,
    kind: "Exact Snell trace (5 rays across aperture)",
    power: `${fmtDioptres(r.powerDioptres)} ${formLabel}`,
    blur: `${lsa} longitudinal aberration (Seidel ${seidel})`,
  };
}

/** Formats the Descartes' rainbow readout block for the raindrop bench. Pure. */
export function raindropReadoutText(r) {
  const isSecondary = r.internalReflections === 2;
  const primary = `primary ${r.primaryGreenDeg.toFixed(2)}° (Descartes: ${r.descartesPrimaryDeg.toFixed(2)}°)`;
  const equation = isSecondary
    ? `secondary ${r.secondaryGreenDeg.toFixed(2)}° (Descartes: ${r.descartesSecondaryDeg.toFixed(2)}°) · ${primary}`
    : primary;
  const impact = isSecondary ? r.secondaryImpact : r.primaryImpact;
  return {
    equation,
    distances: `Primary R ${r.primaryRedDeg.toFixed(1)}° · G ${r.primaryGreenDeg.toFixed(1)}° · B ${r.primaryBlueDeg.toFixed(1)}°`,
    magnification: `Secondary R ${r.secondaryRedDeg.toFixed(1)}° · G ${r.secondaryGreenDeg.toFixed(1)}° · B ${r.secondaryBlueDeg.toFixed(1)}°`,
    kind: isSecondary
      ? "2 internal reflections (colours reversed)"
      : "1 internal reflection (red outside blue)",
    power: `Alexander's band ${r.alexanderBandDeg.toFixed(2)}° · b/R = ${impact.toFixed(4)}`,
    blur: `n = 4/3 textbook ${r.textbookPrimaryDeg.toFixed(2)}° · RGB spread ${r.primarySpreadDeg.toFixed(2)}°`,
  };
}

/** Formats the anamorphic mirror readout block (cylinder or cone). Pure. */
export function anamorphicReadoutText(r) {
  if (r.anamorphicMirror === "cone") {
    return {
      equation: "r = d − 2(d·n)n → radial ring on y = 0",
      distances: `Cone α = ${(r.coneHalfAngleDeg ?? 30).toFixed(0)}° (base R ${fmtLen(r.focalLengthM)}), eye ${fmtLen(r.eyePointM)} above`,
      magnification: `${r.magnification.toFixed(2)}× radial stretch (apex → outer rim)`,
      kind: "Virtual, inside-out ring restored in cone",
      power: `Ring band ${fmtLen(r.objectDistanceM)} wide`,
      blur: "Exact specular reflection",
    };
  }
  return {
    equation: "r = d − 2(d·n)n → table y = 0",
    distances: `Cylinder R = ${fmtLen(r.focalLengthM)}, eye ${fmtLen(r.eyePointM)} away`,
    magnification: `${r.magnification.toFixed(2)}× radial stretch on table`,
    kind: "Virtual, upright, restored in cylinder",
    power: `Smear band ${fmtLen(r.objectDistanceM)} deep`,
    blur: "Exact specular reflection",
  };
}

/**
 * Formats all readout rows for a decoded `LensesBench.eval()` result. Pure.
 */
export function readoutText(r) {
  if (r.bench === "raindrop") return raindropReadoutText(r);
  if (r.bench === "magnifier") {
    if (r.edgeRays) return edgeRaysReadoutText(r);
    const kind = r.atInfinity
      ? "At infinity (relaxed eye)"
      : `${r.isReal ? "Real" : "Virtual"}, ${r.isInverted ? "inverted" : "upright"}`;
    const mag = r.atInfinity
      ? `${r.magRelaxed.toFixed(1)}× relaxed / ${r.magNearPoint.toFixed(1)}× near`
      : `${r.magnification >= 0 ? "+" : "−"}${Math.abs(r.magnification).toFixed(2)}× (${r.magRelaxed.toFixed(1)}× loupe)`;
    const baseBlur =
      r.blurM < 1e-5 ? "0 mm — sharp" : `${(r.blurM * 1000).toFixed(1)} mm — blurred`;
    const blur =
      r.focusNearM > 0
        ? `${baseBlur} (focus ${fmtLen(r.focusNearM)}–${fmtLen(r.focalLengthM)})`
        : baseBlur;
    return {
      equation: formatThinLensEquation(r.objectDistanceM, r.imageDistanceM, r.focalLengthM, r.atInfinity),
      distances: `u ${fmtLen(r.objectDistanceM)} · v ${fmtLen(r.imageDistanceM)} · f ${fmtLen(r.focalLengthM)}`,
      magnification: mag,
      kind,
      power: `${fmtDioptres(r.powerDioptres)} converging lens`,
      blur,
    };
  }

  if (r.bench === "spectacles") {
    const isDist = r.submode > 0.5;
    const task = isDist ? "distant sign (∞)" : "book page (25 cm)";
    const label = isDist ? "distance glasses" : "reading glasses";
    const eq = isDist
      ? `P = −1/${r.eyePointM.toFixed(2)} = ${fmtDioptres(r.powerDioptres)}`
      : `P = 1/0.25 − 1/${r.eyePointM.toFixed(2)} = ${fmtDioptres(r.powerDioptres)}`;
    const blur = r.worn
      ? "0 mm — sharp on retina"
      : `${(r.blurM * 1000).toFixed(2)} mm retinal blur — uncorrected`;
    return {
      equation: eq,
      distances: `${isDist ? "Far point" : "Near point"} ${fmtLen(r.eyePointM)} · ${task}`,
      magnification: r.worn ? "Focused at retina" : isDist ? "Focuses in front of retina" : "Focuses behind retina",
      kind: r.worn ? "Corrected (virtual image placed in range)" : "Uncorrected bare eye",
      power: `${fmtDioptres(r.powerDioptres)} ${label}`,
      blur,
    };
  }

  return anamorphicReadoutText(r);
}

/** Returns the caption titles and diagram hint for the active bench state. Pure. */
export function viewCopyForState(state, viewCount) {
  if (viewCount === 2) {
    if (state.anamorphicMirror === "cone") {
      return {
        mainTitle: "On the table (conical ring smear)",
        secondTitle: "Seen in the cone from above (made whole)",
        hint: "Side view: eye rays from above bounce off the cone slopes into an inside-out ring on the table.",
      };
    }
    return {
      mainTitle: "On the table (anamorphic smear)",
      secondTitle: "Seen in the cylinder (made whole)",
      hint: "Side view: eye rays bounce off the cylinder onto the smeared table.",
    };
  }
  if (state.bench === "magnifier") {
    return {
      mainTitle: "What the eye sees through the glass",
      secondTitle: "",
      hint: state.edgeRays
        ? "Exact Snell trace at 5 aperture heights: marginal rays cross short of the paraxial focus F′. Flip the lens to compare."
        : "Drag left or right on the ray diagram — or up and down on the glass — to focus the engraved plate in the focus zone.",
    };
  }
  if (state.bench === "raindrop") {
    return {
      mainTitle: "Sky strip from traced histograms (34°–58°): primary, Alexander's band, secondary",
      secondTitle: "",
      hint:
        state.raindropReflections === 2
          ? "Two internal reflections: exit rays bunch at 50.4° (red), 51.4° (green), and 52.7° (blue) with reversed colour order."
          : "Exact Snell trace through a water drop: exit rays bunch at 42.4° (red), 41.8° (green), and 41.1° (blue).",
    };
  }
  return {
    mainTitle: state.worn
      ? "What the eye sees with prescribed glasses"
      : "What the bare eye sees (uncorrected)",
    secondTitle: "",
    hint: "Toggle between bare eye and prescribed spectacles to see rays focus onto the retina.",
  };
}

/** Writes each `readoutText` entry into `#r-<key>` inside `doc`. */
export function writeReadouts(doc, text) {
  for (const [key, value] of Object.entries(text)) {
    const el = doc.getElementById(`r-${key}`);
    if (el) el.textContent = value;
  }
}
