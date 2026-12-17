/*
 * Native C smoke example for `simbiguity-wind-wasm`.
 *
 * Creates the WindOverRidge preset (scene code 2), advances 1.0 s, prints the
 * 64-bit FNV-1a simulation fingerprint, and verifies it matches the golden
 * value produced by the WebAssembly build (`site/integration/wind-wasm.test.js`).
 */

#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>

#include "simbiguity_wind.h"

static const uint64_t GOLDEN_RIDGE_FINGERPRINT = 4816072482693169175ULL;

static void print_last_error(const char* step) {
    const uint8_t* ptr = wind_last_error_ptr();
    uintptr_t len = wind_last_error_len();
    if (ptr != NULL && len > 0) {
        fprintf(stderr, "%s failed: %.*s\n", step, (int)len, (const char*)ptr);
    } else {
        fprintf(stderr, "%s failed (no error message)\n", step);
    }
}

int main(void) {
    uint32_t abi = wind_abi_version();
    if (abi != 1U) {
        fprintf(stderr, "unexpected wind_abi_version: %" PRIu32 " (expected 1)\n", abi);
        return 1;
    }

    uintptr_t handle = wind_new(2U); /* 2 = WindOverRidge */
    if (handle == 0) {
        print_last_error("wind_new");
        return 1;
    }

    if (wind_advance(handle, 1.0) < 0) {
        print_last_error("wind_advance");
        wind_free(handle);
        return 1;
    }

    uint64_t fp = wind_fingerprint(handle);
    wind_free(handle);

    printf("%" PRIu64 "\n", fp);
    if (fp != GOLDEN_RIDGE_FINGERPRINT) {
        fprintf(
            stderr,
            "fingerprint mismatch: got %" PRIu64 ", expected %" PRIu64 "\n",
            fp,
            GOLDEN_RIDGE_FINGERPRINT
        );
        return 1;
    }

    return 0;
}
