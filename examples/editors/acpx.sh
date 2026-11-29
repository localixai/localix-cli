#!/bin/sh
# Run in a project after signing in with `llx` and `/login`.
set -eu
npx --yes acpx@0.22.0 --agent 'llx acp --mode plan' \
  exec 'Read the README and summarize the project in two sentences.'
