# Releasing

A release is a pushed tag `vX.Y.Z`; CI builds and publishes the rest.

## Steps

1. On an up-to-date `main` with green CI, run what CI does not: the line coverage, at least 90%
   (`scripts/check --all --coverage`), and the minimum Rust version
   (`cargo +1.89 check --workspace --all-targets --locked`, the workspace's `rust-version`).
   Then bump the workspace version in `Cargo.toml` (`[workspace.package] version = "X.Y.Z"`) and
   run `cargo check --workspace` so `Cargo.lock` follows.
2. In `CHANGELOG.md`, rename `## Unreleased` to `## X.Y.Z` and start a new, empty
   `## Unreleased` above it. `scripts/release-notes.sh X.Y.Z` prints the section that becomes the
   release notes; it must not be empty.
3. Commit (`Release X.Y.Z`) and push to `main`.
4. Tag and push the tag:

   ```bash
   git tag -a vX.Y.Z -m "llx X.Y.Z"
   git push origin vX.Y.Z
   ```

A version with a suffix (`v1.0.0-rc.1`) is published as a prerelease, which `install.sh`'s
"latest" skips.

After the release is published, bring the `localix-cli` entry of
`localixd/crates/registry/data/extra.json` in
[localix-code](https://github.com/localixai/localix-code) to it: the version, the archives'
addresses and their digests from `SHA256SUMS`. People who add llx from localixd get it with
localixd's next release.

## What CI does

`.github/workflows/release.yml`, on the tag:

1. **check**: the tag must equal `v` + the workspace version, and `CHANGELOG.md` must have its
   section; otherwise nothing is built.
2. **test**: clippy and the tests on macOS, Linux x86_64 and Linux arm64, and `scripts/check --only windows`
   on Windows.
3. **build**, one job per platform, each running `scripts/dist.sh` from a clean state (no cache):
   - macOS (`macos-15`, or the lab's own, [below](#the-macs)): `aarch64-apple-darwin`, `x86_64-apple-darwin`, and
     `universal-apple-darwin` joined with `lipo`;
   - Linux (`ubuntu-22.04`, for an older glibc): `x86_64-unknown-linux-gnu`;
   - Linux arm64 (`ubuntu-22.04-arm`): `aarch64-unknown-linux-gnu`;
   - Windows (`windows-latest`): `x86_64-pc-windows-msvc`, and `aarch64-pc-windows-msvc`, which is
     built there and not run. The C runtime is in the binary (`.cargo/config.toml`).

   Each archive (`localix-cli-<target>.tar.gz`) holds the binary (`llx.exe` for Windows), `README.md` and
   `LICENSE`. The x86_64 Windows archive is unpacked and must answer an editor's `initialize`. The binary
   is run with `--version` before upload; on Linux it must also run `--version` in a plain
   `ubuntu:22.04` container with no network, and on macOS the universal archive must unpack, run
   and hold both architectures.
4. **publish**: joins every platform's `SHA256SUMS`, checks them against the archives, attests
   where each archive was built (`gh attestation verify localix-cli-<target>.tar.gz --repo localixai/localix-cli`),
   and runs `gh release create vX.Y.Z` with the archives, `SHA256SUMS` and `install.sh`, and the
   CHANGELOG section as the notes.
5. **image-arch** and **image**: on each architecture's runner, the image of
   `scripts/image/Dockerfile` with the release's Linux archive, run with `--version` and pushed as
   `ghcr.io/localixai/localix-cli:X.Y.Z-amd64` and `-arm64`; then both joined under `X.Y.Z` (and `latest`,
   but for a prerelease). The package is public, as the repository is (an anonymous `docker pull`
   works).
6. **npm**, for a version without a suffix (`npm.yml`, below).
7. **major**, for a version without a suffix: the major tag (`v0` for `0.x.y`) moves to the
   released commit, so `uses: localixai/localix-cli@v0` follows the releases. It starts no workflow. The
   workflow's token cannot move it onto a commit whose `.github/workflows` differ from `main`'s
   (when `main` gained a workflow change after the tag); the job then fails with the two `git`
   commands that move it by hand.

`scripts/install.sh` reads `releases/latest` (or `LLX_VERSION`) and verifies the archive against
`SHA256SUMS`, so a release is installable as soon as it is published.
`llx.sh/install` is the same script (the site copies it at each deploy, `site/prerender.mjs`).
`mise use -g github:localixai/localix-cli` picks the archive for the machine by its name, and
`cargo binstall --git https://github.com/localixai/localix-cli localix-cli` takes it by
`[package.metadata.binstall]` in `apps/cli/Cargo.toml`: keep the archives' names
`localix-cli-<target>.tar.gz`, with `llx` (`llx.exe`) at their top, or both break. After a release that changes the
archives, their targets or the image, try each once (`mise`, `cargo binstall`, the image) on a
clean machine.

## npm

`.github/workflows/npm.yml` publishes `@localix-ai/llx`, a Node launcher (`npm/llx/`), and four
platform packages `@localix-ai/llx-<os>-<arch>` (`npm/platform/`), each holding the executable of
the release's archive for it. It downloads the archives from the GitHub release, checks with
`gh attestation verify` that this repository's release workflow built them, then
`scripts/npm-pack` checks them against `SHA256SUMS` and packs, and `scripts/npm-smoke` installs
the tarballs with no registry and runs them on macOS and Linux. The platform packages are
published before the launcher, with provenance, with the organisation secret `NPM_TOKEN`; a
package npm has at that version already is skipped, so a failed run can run again. For a version
released before the workflow existed, or to run again:

```bash
gh workflow run npm.yml --ref main -f version=X.Y.Z -f publish=true
```

Locally, with the release's archives and `SHA256SUMS` in a folder:
`scripts/npm-pack X.Y.Z <folder> <out>` and `scripts/npm-smoke X.Y.Z <out>`.

## The Macs

A release takes a Mac three times: for the tests, the build and the install of the npm packages.
They run on GitHub's `macos-latest` and `macos-15`, or, while the repository's variable `MAC_RUNNER`
is set, on the runner it names: a virtual Mac on the lab's own machine, made new for that one job and
deleted after it (the workspace's `lab-mac-ci`), for the days GitHub has none to give. While it is
set, `lab-mac-ci run <run-id>` has to go beside the release, or its Mac jobs wait. The runner is
registered only while a job of our own push waits, since the repository is public.

## The GitHub Marketplace

The action (`action.yml` at the root) is listed by hand: the release CI made is edited on GitHub,
"Publish this Action to the GitHub Marketplace" ticked, with the categories Continuous
integration and Code review (the first time, GitHub asks the publisher to accept the
Marketplace's agreement and to have two-factor authentication). `action.yml`'s `description`
stays under 125 characters, the Marketplace's limit, and its `name` unique there: `llx agent`, as
a GitHub user is named `llx` (the listing is `github.com/marketplace/actions/llx-agent`; workflows
still say `uses: localixai/localix-cli@v0`).

## Locally

`scripts/dist.sh` builds the same archives for the host (on a Mac: both architectures and the
universal one; on Linux its own architecture) into `dist/`, with their `SHA256SUMS`;
`scripts/dist.sh <target>…` builds only those. If a release went wrong, delete the GitHub release
and the tag (`git push --delete origin vX.Y.Z`), fix, and tag again; never reuse a version that
was installable.
