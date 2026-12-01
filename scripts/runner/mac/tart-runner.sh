#!/bin/bash
# The Mac's macOS runner (README.md here): forever, one job per fresh Tart VM. Each turn clones the
# golden image (an APFS clone, instant), asks GitHub for a just-in-time runner config (one job,
# then the runner is gone), hands it to the VM on stdin, waits for the job, and deletes the VM:
# nothing a job does outlives it, and nothing of the Mac's own is in reach of it.
# launchd keeps this running (ai.localix.tart-runner.plist); it needs `gh` logged in with admin:org.
set -u
export PATH=/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin

golden=${GOLDEN:-ci-golden}
org=${ORG:-localixai}
labels='["self-hosted","macOS","ARM64","tart"]'
host=$(scutil --get LocalHostName)

say() { echo "$(date '+%F %T') $*"; }

# A VM left by a crash or a reboot is nobody's now.
for left in $(tart list --format json | python3 -c 'import json,sys; print("\n".join(v["Name"] for v in json.load(sys.stdin) if v["Name"].startswith("ci-job-")))'); do
  tart stop "$left" >/dev/null 2>&1; tart delete "$left" && say "deleted $left, left from before"
done

while :; do
  vm="ci-job-$(date +%Y%m%d-%H%M%S)"
  body=$(printf '{"name":"%s-%s","runner_group_id":1,"labels":%s,"work_folder":"_work"}' "$host" "$vm" "$labels")
  if ! config=$(gh api -X POST "orgs/$org/actions/runners/generate-jitconfig" --input - --jq .encoded_jit_config <<<"$body"); then
    say "no runner config from GitHub; again in a minute"; sleep 60; continue
  fi
  if ! tart clone "$golden" "$vm"; then
    say "cannot clone $golden; again in a minute"; sleep 60; continue
  fi
  tart run "$vm" --no-graphics >/dev/null 2>&1 &
  tries=0
  until tart exec "$vm" true 2>/dev/null; do
    tries=$((tries + 1)); [ "$tries" -lt 90 ] || break
    sleep 2
  done
  say "$vm takes a job"
  # The config is read inside the VM, from stdin: it never stands on a command line of the Mac's.
  # shellcheck disable=SC2016
  tart exec -i "$vm" /bin/bash -lc 'read -r config; cd ~/actions-runner && exec ./run.sh --jitconfig "$config"' <<<"$config"
  say "$vm done ($?)"
  tart stop "$vm" --timeout 20 >/dev/null 2>&1
  tart delete "$vm"
done
