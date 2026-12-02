# The image of the project's CI runners (README.md here): Ubuntu 24.04 as ubuntu-latest, stable
# Rust with the checks' components, sccache, gh, Node 22 with npm (a job's tools call npm even when
# it sets up only Bun: attw packs with it), shellcheck, and the Actions runner, each download
# checked against its checksum, and the libraries the runner's .NET needs (libicu, Kerberos, LTTng,
# zlib).
# A job runs as the user `runner`, who may sudo: apt-get alone would give root in the container
# anyway, and Playwright's --with-deps runs `sudo sh -c`. WITH_DOCKER=1 adds Docker's client for a
# set whose runners reach a Docker daemon through its socket (compose.docker.yml).
FROM ubuntu:24.04

ARG WITH_DOCKER=0
ARG RUNNER_VERSION=2.338.2
ARG RUNNER_SHA256=baebf204307bac6193480852732f0aba2ae97b6c5597c244f4d5558390147c40
ARG NODE_VERSION=22.23.5
ARG NODE_SHA256=cdeb8670a0c81f51b4dc4ac61919f9b1ad917b304bf8221eb939570663d240f8
ARG SCCACHE_VERSION=0.10.0
ARG SCCACHE_SHA256=1fbb35e135660d04a2d5e42b59c7874d39b3deb17de56330b25b713ec59f849b
ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update -q && apt-get install -y -q --no-install-recommends \
      build-essential ca-certificates curl git jq libssl-dev perl pkg-config python3 ripgrep \
      shellcheck sudo unzip xz-utils zip \
      libicu74 libkrb5-3 liblttng-ust1t64 zlib1g \
    && install -d -m 0755 /etc/apt/keyrings \
    && curl -fsSL https://cli.github.com/packages/githubcli-archive-keyring.gpg -o /etc/apt/keyrings/gh.gpg \
    && echo "deb [signed-by=/etc/apt/keyrings/gh.gpg] https://cli.github.com/packages stable main" > /etc/apt/sources.list.d/gh.list \
    && apt-get update -q && apt-get install -y -q gh \
    && if [ "$WITH_DOCKER" = 1 ]; then apt-get install -y -q --no-install-recommends docker.io docker-compose-v2 docker-buildx; fi \
    && rm -rf /var/lib/apt/lists/* \
    && curl -fsSL -o /tmp/node.txz "https://nodejs.org/dist/v${NODE_VERSION}/node-v${NODE_VERSION}-linux-x64.tar.xz" \
    && echo "${NODE_SHA256}  /tmp/node.txz" | sha256sum -c - \
    && tar -xJf /tmp/node.txz -C /usr/local --strip-components=1 --exclude CHANGELOG.md --exclude README.md --exclude LICENSE \
    && rm /tmp/node.txz && node --version && npm --version

# The runner refuses root; sudo for a workflow's own packages and Playwright's browsers' libraries.
RUN useradd -m -s /bin/bash runner \
    && echo 'runner ALL=(root) NOPASSWD: ALL' > /etc/sudoers.d/runner \
    && chmod 0440 /etc/sudoers.d/runner \
    && install -d -o runner -g runner /cache /cache/sccache /toolcache \
         /home/runner/.cargo /home/runner/.cargo/registry /home/runner/.cargo/registry/index \
         /home/runner/.cargo/registry/cache /home/runner/.rustup

USER runner
WORKDIR /home/runner
ENV PATH=/home/runner/.cargo/bin:$PATH \
    CARGO_HOME=/home/runner/.cargo \
    RUSTC_WRAPPER=sccache \
    SCCACHE_DIR=/cache/sccache \
    SCCACHE_CACHE_SIZE=40G \
    AGENT_TOOLSDIRECTORY=/toolcache

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
      | sh -s -- -y -q --profile minimal --default-toolchain stable -c clippy,rustfmt \
    && curl -fsSL -o /tmp/sccache.tgz "https://github.com/mozilla/sccache/releases/download/v${SCCACHE_VERSION}/sccache-v${SCCACHE_VERSION}-x86_64-unknown-linux-musl.tar.gz" \
    && echo "${SCCACHE_SHA256}  /tmp/sccache.tgz" | sha256sum -c - \
    && tar -xzf /tmp/sccache.tgz -C /tmp && install /tmp/sccache-*/sccache /home/runner/.cargo/bin/ \
    && rm -rf /tmp/sccache* \
    && curl -fsSL -o /tmp/runner.tgz "https://github.com/actions/runner/releases/download/v${RUNNER_VERSION}/actions-runner-linux-x64-${RUNNER_VERSION}.tar.gz" \
    && echo "${RUNNER_SHA256}  /tmp/runner.tgz" | sha256sum -c - \
    && mkdir actions-runner && tar -xzf /tmp/runner.tgz -C actions-runner && rm /tmp/runner.tgz

COPY --chmod=0755 entrypoint.sh /usr/local/bin/entrypoint.sh
ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
