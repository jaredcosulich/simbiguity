---
title: "Analogies demo omits material texture uploads before rendering"
mode: backend
createdAt: "2026-12-10T21:02:49Z"
source: proposed-plan
---

## Root cause
`initEngines()` in `site/demos/analogies/analogies.js` uploads mesh buffers to `physExecutor` and `circExecutor` but never uploads any textures to either WebGL2 executor, so draw commands referencing material texture 0 fail at runtime with `texture 0 was never uploaded`.

## Evidence
Finding `fnd-63e1830cda41` (`wrong-result`); confirmed on HEAD at `site/demos/analogies/analogies.js:98` (`physExecutor.uploadMesh(...)` loop with no texture upload) and `site/demos/analogies/analogies.js:149` (`circExecutor.uploadMesh(...)` loop with no texture upload).

## Smallest fix
Upload the textures exposed by the physics and circuit 3D views (or bind a fallback material texture) in `site/demos/analogies/analogies.js` alongside the mesh uploads in `initEngines()`.

## Cost of leaving it
The `analogies-heavily-damped` scenario fails `client-errors` on every full audit and renders with missing textures.