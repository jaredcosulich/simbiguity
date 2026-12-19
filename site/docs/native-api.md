# The simbiguity native C API

Every `crates/simbiguity-<engine>-wasm` bridge crate already speaks a plain
C ABI (`#[no_mangle] pub extern "C" fn` exports using only integers, floats,
and raw pointers). Nothing in those signatures is browser-specific: the same
bridges compile natively with `[profile.native]` (`opt-level = 3`,
`lto = true`, `panic = "abort"`, `strip = "debuginfo"`) into dynamic
(`cdylib`: `.so` / `.dylib` / `.dll`) and static (`staticlib`: `.a` / `.lib`)
libraries, paired with checked-in C99/C11 headers
(`include/simbiguity_<engine>.h`).

Download a per-platform archive (`simbiguity-native-<tag>-<triple>.zip`) from
GitHub Releases, or build locally from source with:

```sh
sh scripts/build-native.sh
```

Each archive contains:

| Path | Contents |
|---|---|
| `lib/` | `libsimbiguity_<engine>_wasm.{so,dylib,a}` or `simbiguity_<engine>_wasm.{dll,dll.lib,lib}` |
| `include/` | One generated C/C++ header per bridge (`simbiguity_<engine>.h`) |
| `LINKING.txt` | Target triple and platform system libraries reported by `rustc --print native-static-libs` |
| `docs/native-api.md` | This reference |
| `examples/native-c/` | Standalone C smoke example (`wind_fingerprint.c`) |

## Calling contract

Every native bridge follows the same rules as the [browser API](browser-api.md):

- **ABI version check:** Call `<engine>_abi_version()` before any other
  function and verify it matches the version noted at the top of
  `simbiguity_<engine>.h` (currently `1`).
- **Status codes:** Functions that can fail return `int32_t`: `>= 0` means
  success (often a count or byte length), `< 0` means an error (`-1` is an
  invalid or freed handle). Constructor functions (`<engine>_new`) return
  handle `0` on failure.
- **Error messages:** Immediately after a failure, `<engine>_last_error_ptr()`
  and `<engine>_last_error_len()` return a pointer and byte length to a
  **UTF-8 string that is NOT NUL-terminated**. Copy or print with an explicit
  length (e.g. `printf("%.*s", (int)len, (const char*)ptr)`).
- **Zero-copy array views:** Pointers returned by `*_ptr` / `*_len` (meshes,
  textures, draw commands, JSON readouts, field grids) are **owned by the
  bridge** and remain valid only until the next mutating call into that
  bridge. Copy the bytes into your engine's buffers if you need them across
  frames, and **never `free()` them**.
- **Handles vs. singletons:**
  - *Handle-based bridges* (such as `wind`, `snow`, `glaciers`, `aeolian`,
    `lava`, `physics`, `render`) return an opaque `uintptr_t` (`size_t`-sized)
    handle from `<engine>_new` and release it with `<engine>_free`. Multiple
    independent scenes may coexist in one process.
  - *Singleton bridges* keep one active scene in `static mut` storage
    (one scene per process). The top banner of every `simbiguity_<engine>.h`
    states which model that bridge uses.
- **Thread safety:** Bridges are **not thread-safe**. Serialize calls to any
  singleton bridge and never call into the same handle from two threads
  concurrently.
- **Panics:** Native builds inherit `panic = "abort"`, so a Rust panic never
  unwinds across the C ABI boundary.

## Linking (`cdylib` vs. `staticlib`)

- **Prefer `cdylib` (`.so` / `.dylib` / `.dll`) when using more than one
  engine.** Each bridge is a self-contained shared library with prefixed
  `<engine>_*` symbols, so multiple engines load cleanly side by side in
  Godot, Unity, Unreal, or a C++ host.
- **Use `staticlib` (`.a` / `.lib`) for a single engine only.** Every Rust
  staticlib embeds its own copy of Rust's `std`/`core`; linking two
  simbiguity staticlibs into the same executable causes duplicate-symbol
  linker errors.
- When linking a `staticlib`, append the platform system libraries listed in
  `LINKING.txt` (recorded from `cargo rustc -- --print native-static-libs`,
  typically `-lpthread -ldl -lm` on Linux, `-liconv -lSystem -lc -lm` on
  macOS, and `ws2_32.lib userenv.lib bcrypt.lib ntdll.lib` on Windows MSVC).

## Plain C example

The runnable example in `site/examples/native-c/wind_fingerprint.c` links
against `simbiguity_wind.h` and checks the deterministic Ridge preset
fingerprint:

```c
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include "simbiguity_wind.h"

int main(void) {
    if (wind_abi_version() != 1U) return 1;

    uintptr_t h = wind_new(2U); /* 2 = WindOverRidge */
    if (h == 0) {
        fprintf(stderr, "wind_new: %.*s\n",
                (int)wind_last_error_len(), (const char*)wind_last_error_ptr());
        return 1;
    }

    if (wind_advance(h, 1.0) < 0) {
        wind_free(h);
        return 1;
    }

    printf("%" PRIu64 "\n", wind_fingerprint(h)); /* 4288617992353376105 */
    wind_free(h);
    return 0;
}
```

Build and run the local smoke test with `sh scripts/native-smoke.sh`.

## Godot 4 GDExtension (`godot-cpp`)

List the per-platform `cdylib` alongside your GDExtension library in your
`.gdextension` manifest:

```ini
[libraries]
linux.release.x86_64 = "res://bin/libsimbiguity_wind_wasm.so"
macos.release = "res://bin/libsimbiguity_wind_wasm.dylib"
windows.release.x86_64 = "res://bin/simbiguity_wind_wasm.dll"
```

Include `"simbiguity_wind.h"` in a `godot::Node` subclass, advance the handle
in `_process`, and copy a zero-copy `*_ptr` view into a Godot packed array:

```cpp
#include <cstring>
#include <godot_cpp/classes/node.hpp>
#include <godot_cpp/variant/packed_float32_array.hpp>
#include "simbiguity_wind.h"

class SimbiguityWindNode : public godot::Node {
    GDCLASS(SimbiguityWindNode, godot::Node)
    uintptr_t handle = 0;

protected:
    static void _bind_methods() {}

public:
    void _ready() override {
        if (wind_abi_version() == 1U) {
            handle = wind_new(2U); // WindOverRidge
        }
    }

    void _process(double delta) override {
        if (handle == 0) return;
        wind_advance(handle, delta);

        uintptr_t len = wind_mesh_vertices_len(handle, 0);
        const float* ptr = wind_mesh_vertices_ptr(handle, 0);
        if (ptr != nullptr && len > 0) {
            godot::PackedFloat32Array verts;
            verts.resize(static_cast<int64_t>(len));
            std::memcpy(verts.ptrw(), ptr, len * sizeof(float));
        }
    }

    void _exit_tree() override {
        if (handle != 0) {
            wind_free(handle);
            handle = 0;
        }
    }
};
```

## Unity (C# P/Invoke)

Drop `libsimbiguity_wind_wasm.so`, `libsimbiguity_wind_wasm.dylib`, or
`simbiguity_wind_wasm.dll` into `Assets/Plugins/<Platform>/` and bind the C
symbols with `[DllImport]`:

```csharp
using System;
using System.Runtime.InteropServices;
using UnityEngine;

public sealed class SimbiguityWindBehaviour : MonoBehaviour
{
    private const string Lib = "simbiguity_wind_wasm";

    [DllImport(Lib)] private static extern uint wind_abi_version();
    [DllImport(Lib)] private static extern UIntPtr wind_new(uint sceneCode);
    [DllImport(Lib)] private static extern int wind_advance(UIntPtr handle, double seconds);
    [DllImport(Lib)] private static extern IntPtr wind_mesh_vertices_ptr(UIntPtr handle, uint meshId);
    [DllImport(Lib)] private static extern UIntPtr wind_mesh_vertices_len(UIntPtr handle, uint meshId);
    [DllImport(Lib)] private static extern ulong wind_fingerprint(UIntPtr handle);
    [DllImport(Lib)] private static extern void wind_free(UIntPtr handle);

    private UIntPtr _handle;
    private float[] _vertices = Array.Empty<float>();

    private void Start()
    {
        if (wind_abi_version() != 1u)
            throw new InvalidOperationException("Unsupported simbiguity wind ABI version");
        _handle = wind_new(2u); // WindOverRidge
    }

    private void FixedUpdate()
    {
        if (_handle == UIntPtr.Zero) return;
        wind_advance(_handle, Time.fixedDeltaTime);

        int len = checked((int)wind_mesh_vertices_len(_handle, 0u));
        IntPtr ptr = wind_mesh_vertices_ptr(_handle, 0u);
        if (ptr != IntPtr.Zero && len > 0)
        {
            if (_vertices.Length != len) _vertices = new float[len];
            Marshal.Copy(ptr, _vertices, 0, len);
        }
    }

    private void OnDestroy()
    {
        if (_handle != UIntPtr.Zero)
        {
            wind_free(_handle);
            _handle = UIntPtr.Zero;
        }
    }
}
```

## Determinism across native and browser

All simbiguity engines use fixed timesteps and explicitly seeded deterministic
arithmetic with no hidden clock or OS randomness. Given the same inputs, a
native library produces the **same bit-exact simulation state and 64-bit
fingerprint** as the `.wasm` module in the browser — for example, the Wind
Over Ridge preset advanced by `1.0` second yields `4288617992353376105` in
both `site/examples/native-c/wind_fingerprint.c` and
`site/integration/wind-wasm.test.js`.
