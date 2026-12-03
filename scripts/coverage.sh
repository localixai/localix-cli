#!/bin/sh
# Line coverage of the whole workspace, every test run by cargo-nextest: fails under 90%; the
# floor is raised as coverage rises, never lowered. Needs cargo-llvm-cov and cargo-nextest
# (cargo install cargo-llvm-cov cargo-nextest). Extra arguments go to cargo llvm-cov, e.g.
# `scripts/coverage.sh --html` or `--lcov --output-path lcov.info`.
# After a crate is removed or renamed, run `cargo llvm-cov clean` once first: the old crate's test
# binaries stay in target/llvm-cov-target and are read as code of this workspace never run (on
# 2026-12-03 they showed 65% where the workspace had 94%).
set -eu
cd "$(dirname "$0")/.."
exec cargo llvm-cov nextest --workspace --fail-under-lines 90 "$@"
