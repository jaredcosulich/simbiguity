---
section: breaking
---
- **Glaciers browser ABI bumped to version 2 (`simbiguity-glaciers-wasm`, `site/js/engines/glaciers.js`).** Raises `glaciers_abi_version()` and `glaciers.js`'s `ABI_VERSION` from `1` to `2` to reflect the removal of `glaciers_encode` and `glaciers_commands_ptr` in `v0.6.0`, so pairing an older `v0.5.0` `glaciers.js` with a new `.wasm` now fails cleanly with `BridgeVersionError`. All browser bridges now enforce version bumps against committed `api/browser-abi/<engine>.txt` export records and publish `browser-api-versions.json` with each release.
