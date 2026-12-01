# The CI runners

`.github/workflows/ci.yml` runs its `check`, `size` and `site` jobs on the project's own runners
(the labels `self-hosted` and `llx`), each a container that takes one job and is replaced: the
compiler's cache (sccache), the cargo registry and rustup's toolchains stay between jobs, nothing
else does. A pull request from a fork runs on GitHub's runners instead, and only once a
maintainer approves it (the repository's Actions settings: "Require approval for all external
contributors"). The site's deployment and the release's Linux x64 steps run here too; the release's
builds stay on GitHub's machines, where the targets are: macOS, ARM, and Ubuntu 22.04 for an older
glibc, and the container images until these runners have Docker.

- `Dockerfile`: the image (Ubuntu 24.04, stable Rust, sccache, gh, Node 22 with npm, shellcheck, the
  Actions runner).
- `entrypoint.sh`: registers an ephemeral runner and takes one job; the access token never
  reaches the job.
- `compose.yml`: one runner, its volumes and limits.
- `llx-ci-runner@.service`: systemd runs runner N in a fresh container, again after each job.
- `compose.docker.yml`, `docker-runner@.service`: the set whose runners reach a Docker daemon
  (below, "The Docker set").
- `warm.sh`: fills a set's rustup volume with the toolchains the lab's repositories pin (stable
  with the wasm target, localixd's, Localix Code's release pin, the MSRVs), so no job downloads one.

## Setting a machine up

On a Linux machine with Docker, as root:

```bash
install -d -m 0700 /opt/llx-ci-runner
cp Dockerfile entrypoint.sh compose.yml /opt/llx-ci-runner/
cp llx-ci-runner@.service /etc/systemd/system/
# One fine-grained token for every runner set on the machine: resource owner localixai,
# organisation permission "Self-hosted runners: read and write", nothing else. It stays here.
install -d -m 0700 /opt/localixai-runner
install -m 0600 /dev/null /opt/localixai-runner/.env
echo 'ACCESS_TOKEN=github_pat_...' > /opt/localixai-runner/.env
cd /opt/llx-ci-runner && docker compose build
systemctl daemon-reload && systemctl enable --now llx-ci-runner@1 llx-ci-runner@2
```

`gh api orgs/localixai/actions/runners` then lists `llx-ci-1` and `llx-ci-2`, online. After
a change here, copy the files again and `docker compose build`: each job starts a fresh container
from the image's tag, so the next job of every runner takes the new image with no restart (a
restart stops a busy runner's job). Then `warm.sh /opt/llx-ci-runner`, and again whenever a
repository moves a Rust pin: the rustup volume hides the image's own toolchains once it exists.

## Registered in the organisation

The runners register in the `localixai` organisation, not in one repository, and a job reaches a
runner by its labels: `llx` here, `localix` for Localix Studio, `llxterm` for Localix Terminal (its runners keep `llx-desk` too).
Those sets live beside this one on the same machine (`/opt/localix-runner`, `/opt/llx-desk-runner`,
each with its own image); they read the same token and mount this `entrypoint.sh` from
`/opt/localixai-runner`. The organisation's runner group allows public repositories; a pull
request from a fork still runs on GitHub's runners, as the workflows choose.

A runner registered in one repository stops when that repository moves or is renamed: GitHub
redirects the old address for everything except registering a runner, which answers 404.

## The Docker set

Five more runners, `ovh-ci-1` to `ovh-ci-5`, labelled `self-hosted, linux, x64, docker`, run on
the lab's second server (8 cores, 22 GB) beside its Docker daemon; each runner may take up to 6
cores and 10 GB (a cap of 3 cores made a test suite four times slower than on GitHub, and clippy
on a large crate was killed at 4 and 5 GB). A runner reaches that Docker through its socket, so a job can build an image or start a
compose stack; each works under `/work/<host>-N`, the same path for the daemon and the job, so
`docker run -v "$PWD":…` names the same files; each has a tool cache of its own. A workflow that
needs Docker asks for the `docker` label; any other Linux job may land here too.

On that machine, with Docker, Compose, Buildx and `qemu-user-binfmt` (arm64 images) installed, as
root: the files of this folder in `/opt/docker-runner`, the shared token in
`/opt/localixai-runner/.env`, and `/opt/docker-runner/.env` with `RUNNER_PREFIX=ovh-ci` and
`DOCKER_GID=` the machine's docker group (`getent group docker`). Then:

```bash
cd /opt/docker-runner && set -a && . ./.env && set +a
docker compose -f compose.docker.yml build
cp docker-runner@.service /etc/systemd/system/ && systemctl daemon-reload
systemctl enable --now docker-runner@{1..5}
```

Then `./warm.sh /opt/docker-runner compose.docker.yml` fills the toolchains (above).


## The Mac set (macOS jobs in Tart VMs)

macOS jobs run on the owner's Mac (Apple Silicon), each in a macOS virtual machine of its own
that is deleted after the job: nothing a job does reaches the Mac's own files, tools or running
programs, and nothing outlives it. A runner that ran jobs as the person, in their home, once had
`Swatinem/rust-cache` empty their `~/.cargo/bin`. The VMs are Tart's (Apple's Virtualization
framework; at most two macOS VMs at a time on one Mac).

- `mac/golden.sh`: builds `ci-golden` from cirruslabs' `macos-sequoia-base` (macOS 15, Homebrew,
  the Command Line Tools with `codesign` and `notarytool`, Tart's guest agent), adding the Actions
  runner and rustup with stable (and wasm32), 1.100.0 and 1.99.1. Run again to update.
- `mac/tart-runner.sh`: forever, one job per fresh clone of `ci-golden`: a just-in-time runner
  config from GitHub (one job, labels `self-hosted, macOS, ARM64, tart`), handed to the VM on
  stdin, then the VM deleted. It needs `gh` logged in with `admin:org`.
- `mac/ai.localix.tart-runner.plist`: launchd keeps it running for the person logged in.

On the Mac, once:

```bash
brew trust openai/tools && brew install openai/tools/tart
scripts/runner/mac/golden.sh
install -m 0755 scripts/runner/mac/tart-runner.sh ~/.local/libexec/localix-tart-runner.sh
sed "s|HOME_DIR|$HOME|g" scripts/runner/mac/ai.localix.tart-runner.plist > ~/Library/LaunchAgents/ai.localix.tart-runner.plist
launchctl bootstrap "gui/$(id -u)" ~/Library/LaunchAgents/ai.localix.tart-runner.plist
gh variable set MACOS_RUNNER --org localixai --body '["self-hosted","macOS","ARM64"]'
```

A workflow sends a macOS job there with
`runs-on: ${{ vars.MACOS_RUNNER && fromJSON(vars.MACOS_RUNNER) || 'macos-latest' }}` (a fork's pull
request keeps GitHub's); without the variable every such job runs on GitHub's macOS runners.
The log is `~/Library/Logs/localix-tart-runner.log`; stop it with
`launchctl bootout "gui/$(id -u)/ai.localix.tart-runner"`.
