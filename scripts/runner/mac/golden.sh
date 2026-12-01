#!/bin/sh
# Builds the Tart image every macOS job starts from (README.md here): cirruslabs' macOS 15 base
# (Homebrew, the Command Line Tools with codesign and notarytool, Tart's guest agent), plus the
# Actions runner and rustup with the toolchains the lab's repositories pin, so no job downloads one.
# Run it again to take a newer base, runner or toolchain; a job running meanwhile keeps its clone.
set -eu

base=${BASE:-ghcr.io/cirruslabs/macos-sequoia-base:latest}
golden=${GOLDEN:-ci-golden}
runner=2.338.2
runner_sha=25a065af409ffa317ab4d5a3b614dd15fc9c40f2172bc1b35a1b1258e919a388

work="$golden-new"
tart delete "$work" 2>/dev/null || true
tart clone "$base" "$work"
tart set "$work" --cpu "${CPUS:-8}" --memory "${MEMORY_MB:-12288}" --disk-size "${DISK_GB:-100}"
tart run "$work" --no-graphics >/dev/null 2>&1 &
vm=$!
# A failed step leaves no VM running and no half-built image behind.
trap 'tart stop "$work" >/dev/null 2>&1; tart delete "$work" >/dev/null 2>&1' EXIT
tries=0
until tart exec "$work" true 2>/dev/null; do
  tries=$((tries + 1)); [ "$tries" -lt 90 ] || { echo "the VM did not come up" >&2; exit 1; }
  sleep 2
done

tart exec "$work" /bin/bash -lc "
  set -euo pipefail
  curl --proto =https --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y -q --no-modify-path --profile minimal -c clippy,rustfmt
  export PATH=\"\$HOME/.cargo/bin:\$PATH\"
  for v in 1.100.0 1.99.1; do rustup toolchain install \"\$v\" --profile minimal -c clippy,rustfmt; done
  rustup target add wasm32-unknown-unknown
  grep -q cargo/bin ~/.zprofile 2>/dev/null || echo 'export PATH=\"\$HOME/.cargo/bin:\$PATH\"' >> ~/.zprofile
  grep -q cargo/bin ~/.bash_profile 2>/dev/null || echo 'export PATH=\"\$HOME/.cargo/bin:\$PATH\"' >> ~/.bash_profile
  mkdir -p ~/actions-runner && cd ~/actions-runner
  curl -fsSL -o runner.tgz https://github.com/actions/runner/releases/download/v$runner/actions-runner-osx-arm64-$runner.tar.gz
  echo '$runner_sha  runner.tgz' | shasum -a 256 -c - && tar -xzf runner.tgz && rm runner.tgz
  rustup toolchain list
"

tart stop "$work"
wait "$vm" 2>/dev/null || true
trap - EXIT
tart delete "$golden" 2>/dev/null || true
tart rename "$work" "$golden"
echo "$golden is ready"
