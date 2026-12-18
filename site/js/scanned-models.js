// scanned-models.js — Shared runtime fetcher for shipped CC0 `.sbmesh` models
// under `site/models/`, used by the house, flagship-room, and landscape demos.

/**
 * Fetches `.sbmesh` model payloads for each entry in `specs`, skipping missing
 * or empty responses cleanly so demos fall back to procedural stand-ins when
 * offline.
 *
 * Each spec is either a string id (resolving `<baseUrl><id>.sbmesh` and
 * returning `[id, Uint8Array]`) or a `[key, filename]` pair (resolving
 * `<baseUrl><filename>` and returning `[key, Uint8Array]`).
 *
 * @param {Array<string | [string | number, string]>} specs
 * @param {string | URL} baseUrl directory URL containing `.sbmesh` files
 * @param {(url: URL) => Promise<Response>} [fetchImpl]
 * @returns {Promise<Array<[string | number, Uint8Array]>>}
 */
export async function fetchScannedModels(specs, baseUrl, fetchImpl = globalThis.fetch) {
  if (!Array.isArray(specs) || specs.length === 0 || typeof fetchImpl !== "function") {
    return [];
  }
  const entries = await Promise.all(
    specs.map(async (spec) => {
      const [key, filename] = Array.isArray(spec) ? spec : [spec, `${spec}.sbmesh`];
      try {
        const res = await fetchImpl(new URL(filename, baseUrl));
        if (!res || !res.ok) return [key, null];
        const buf = await res.arrayBuffer();
        const bytes = new Uint8Array(buf);
        return [key, bytes.byteLength > 0 ? bytes : null];
      } catch {
        return [key, null];
      }
    }),
  );
  return entries.filter(([, bytes]) => bytes && bytes.byteLength > 0);
}
