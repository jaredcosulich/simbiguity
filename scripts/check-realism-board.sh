#!/bin/sh
# Check every derived 3D demo in site/realism-floor.txt against its native
# path-traced reference. Runs in its own CI step so the default test partition
# stays fast (dev profile compiles simbiguity-reference and simbiguity-render
# at opt-level = 3).
set -eu
exec cargo run -q -p xtask -- check-realism site/realism-floor.txt "$@"
