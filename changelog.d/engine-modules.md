---
section: changed
---
- **Versioned JS engine modules for every bridge (`site/js/engines/*.js`).** All 52 WASM bridges now have a versioned engine module, every demo loads through them, and the ad-hoc unversioned loaders `loadCircuits`, `loadCircuit3D` and `loadPhysics` are retired.
