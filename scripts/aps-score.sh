#!/bin/sh
# The Agent Plugins conformance score (apps/cli/tests/suite/aps/): builds the integration tests,
# runs each case alone and prints `score: <passed> / <total>` as its last line; exits 0 only when
# every case passes. Run from anywhere: `sh scripts/aps-score.sh`.
cd "$(dirname "$0")/.." || exit 2
TZ=UTC
export TZ
exec node scripts/aps-score.mjs "$@"
