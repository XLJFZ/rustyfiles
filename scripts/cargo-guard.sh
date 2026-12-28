#!/usr/bin/env bash
# Runs cargo while other builds or agents may be running on this machine:
# one cargo build at a time, at most 4 compiler jobs, no incremental cache and
# no debug info in dev/test builds. Pass a toolchain first if needed
# (scripts/cargo-guard.sh +1.100.1 test -p rf-core).
set -euo pipefail

: "${CARGO_BUILD_JOBS:=4}"
: "${CARGO_INCREMENTAL:=0}"
: "${CARGO_PROFILE_DEV_DEBUG:=0}"
: "${CARGO_PROFILE_TEST_DEBUG:=0}"
export CARGO_BUILD_JOBS CARGO_INCREMENTAL CARGO_PROFILE_DEV_DEBUG CARGO_PROFILE_TEST_DEBUG

lock="${TMPDIR:-/tmp}/rustyfiles-cargo-guard.lock"
if command -v flock >/dev/null 2>&1; then
    exec flock "$lock" nice -n 10 cargo "$@"
fi

# macOS has no flock; a directory lock is enough for one build at a time.
lockdir="${lock}.d"
while ! mkdir "$lockdir" 2>/dev/null; do
    sleep 1
done
trap 'rmdir "$lockdir" 2>/dev/null || true' EXIT
nice -n 10 cargo "$@"
