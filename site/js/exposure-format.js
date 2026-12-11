// exposure-format.js — shared pure formatting for eye-adaptation readouts.

/**
 * Formats an eye adaptation luminance value in cd/m² across orders of magnitude
 * (sub-0.1 moonlight to bright daylight), returning an en-dash for non-positive
 * or non-finite values.
 * @param {number} cdm2
 * @returns {string}
 */
export function formatLuminance(cdm2) {
  if (!Number.isFinite(cdm2) || cdm2 <= 0) return "–";
  if (cdm2 < 0.1) return `${cdm2.toFixed(3)} cd/m²`;
  if (cdm2 < 10) return `${cdm2.toFixed(2)} cd/m²`;
  return `${cdm2.toFixed(1)} cd/m²`;
}
