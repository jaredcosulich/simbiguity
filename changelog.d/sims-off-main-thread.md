---
section: added
---
- **Simulations off the main thread (`site/js/engines/sim-worker.js`, `worker-client.js`, `bridge.js`).** A shared Web Worker host steps the WASM simulation with zero-copy ping-pong transferable buffers, frame acknowledgement back-pressure and display-rate interpolation, so the renderer stays smooth while the engine works; `site/demos/forest/`, `quakes/`, `fireflies/`, `gaits/` and `sea/` use it, and `?worker=0` restores main-thread stepping with bit-identical results.
