// format.js — Pure URL resolution, manifest loading, camera/score formatting,
// and advisory-floor evaluation for the Photo-versus-render gallery.

/**
 * Resolves the manifest URL from `location.search`. Only safe relative paths
 * without `..` or scheme prefixes are accepted; everything else falls back to
 * `"manifest.json"`.
 */
export function manifestUrlFromSearch(search = "") {
  const params = new URLSearchParams(String(search || ""));
  const raw = params.get("manifest");
  if (!raw) return "manifest.json";
  const trimmed = raw.trim();
  if (
    !trimmed ||
    trimmed.startsWith("/") ||
    trimmed.includes("..") ||
    /^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(trimmed)
  ) {
    return "manifest.json";
  }
  return trimmed;
}

/** Fetches and validates a gallery manifest JSON payload. */
export async function loadManifest(url = "manifest.json", fetchFn = fetch) {
  const res = await fetchFn(url, { cache: "no-store" });
  if (!res || !res.ok) {
    throw new Error(`Could not load ${url} (HTTP ${res ? res.status : "network error"})`);
  }
  const data = await res.json();
  if (!data || !Array.isArray(data.pairs)) {
    throw new Error(`Invalid manifest format in ${url}: expected { pairs: [...] }`);
  }
  return data;
}

/** Formats shutter speed in seconds as `"1/60 s"` or `"0.5 s"`. */
export function formatShutter(shutterS) {
  if (!Number.isFinite(shutterS) || shutterS <= 0) return "—";
  if (shutterS < 0.5) {
    const denom = Math.round(1 / shutterS);
    return `1/${denom} s`;
  }
  return `${Number(shutterS.toFixed(2))} s`;
}

/** Formats the shared physical camera dial summary for a pair. */
export function formatCameraLine(camera) {
  if (!camera || typeof camera !== "object") return "Camera settings pending";
  const focal = Number.isFinite(camera.focal35mm)
    ? `${Math.round(camera.focal35mm)} mm-equiv`
    : "— mm";
  const fNum = Number.isFinite(camera.fNumber)
    ? `f/${Number(camera.fNumber.toFixed(1))}`
    : "f/—";
  const shutter = formatShutter(camera.shutterS);
  const iso = Number.isFinite(camera.iso) ? `ISO ${Math.round(camera.iso)}` : "ISO —";
  const ev = Number.isFinite(camera.ev100) ? ` (EV₁₀₀ ${camera.ev100.toFixed(1)})` : "";
  return `${focal} · ${fNum} · ${shutter} · ${iso}${ev}`;
}

/** Formats a signed stop value like `"−0.4 stops"` or `"+1.6 stops"`. */
export function formatStops(stops) {
  if (!Number.isFinite(stops)) return "—";
  if (Math.abs(stops) < 0.005) return "0.0 stops";
  const sign = stops < 0 ? "−" : "+";
  return `${sign}${Math.abs(stops).toFixed(1)} stops`;
}

/** Evaluates a scored pair against its advisory floors (`gap`, `deltaE`, `flip`). */
export function evaluateFloorStatus(score, floors = {}) {
  const maxGap = Number.isFinite(floors?.gap) ? floors.gap : 1.0;
  const maxDeltaE = Number.isFinite(floors?.deltaE) ? floors.deltaE : 10.0;
  const maxFlip = Number.isFinite(floors?.flip) ? floors.flip : 0.45;

  const gapOver =
    Number.isFinite(score?.exposureGapStops) && Math.abs(score.exposureGapStops) > maxGap;
  const deltaEOver = Number.isFinite(score?.deltaEMean) && score.deltaEMean > maxDeltaE;
  const flipOver = Number.isFinite(score?.flipGlance) && score.flipGlance > maxFlip;
  const anyOver = gapOver || deltaEOver || flipOver;

  return {
    floors: { gap: maxGap, deltaE: maxDeltaE, flip: maxFlip },
    gapOver,
    deltaEOver,
    flipOver,
    anyOver,
  };
}

/** Builds the link URL to open a pair's matching live demo view. */
export function liveDemoHref(pair, demoBase = "../demos/") {
  const hash = pair.hash ? (pair.hash.startsWith("#") ? pair.hash : `#${pair.hash}`) : "";
  return `${demoBase}${pair.demo}/${hash}`;
}
