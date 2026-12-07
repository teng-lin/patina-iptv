#!/usr/bin/env bash
# Allocation budgets run explicitly, including the ignored million-program EPG.
set -euo pipefail
cd "$(dirname "$0")/../.."

preflight() {
  local tool missing=0 probe
  for tool in cc ar ranlib make clang cmake ninja pkg-config perl; do
    if ! "$tool" --version > /dev/null 2>&1; then
      echo "Missing or unusable import stress build tool: $tool"
      missing=1
    fi
  done
  # SQLCipher uses the native C toolchain and vendored OpenSSL uses Perl.
  if ! perl -MIPC::Cmd -MFile::Compare -e 1; then
    echo "Missing Perl modules for vendored OpenSSL"
    missing=1
  fi
  probe=$(mktemp -d) || return
  if ! printf '#include <stdint.h>\nint main(void) { return 0; }\n' |
    cc -x c - -o "$probe/probe" || ! "$probe/probe"; then
    echo "The native C compiler could not build and run the import stress probe"
    missing=1
  fi
  rm -r "$probe"
  return "$missing"
}

if [ "${1:-}" = --preflight ]; then
  preflight
  exit
fi

oom_kills() {
  # The memory lane has its own VM. This also picks up global OOM kills when
  # the runner's cgroup does not expose a memory controller.
  awk '$1 == "oom_kill" { print $2 }' "${PATINA_MEMORY_VMSTAT:-/proc/vmstat}" 2> /dev/null || true
}

run_phase() {
  local phase=$1 log="$logs/$1.log" before after status budget_failed=false
  local -a pipeline
  shift
  before=$(oom_kills)
  # The pipeline is conditional so a failed command can still be classified.
  if "$@" 2>&1 | tee "$log"; then
    return 0
  else
    pipeline=("${PIPESTATUS[@]}")
  fi
  after=$(oom_kills)
  status=${pipeline[0]}
  if [ "$status" -eq 0 ]; then
    echo '::error::Import stress could not record its output'
    return "${pipeline[1]}"
  fi
  if [ "$phase" = test ] && grep -q 'allocation budget exceeded:' "$log"; then
    budget_failed=true
    echo '::error::Import stress exceeded an allocation budget. See the measured bytes and limits above.'
  fi
  if [[ "$before" =~ ^[0-9]+$ && "$after" =~ ^[0-9]+$ ]] && [ "$after" -gt "$before" ]; then
    # A compiler or test child can be killed and its parent can return a
    # normal error code. Retain the kernel evidence in either case.
    echo "::error::Runner OOM recorded during failed import stress $phase (kernel oom_kill: $before -> $after)"
  elif [ "$status" -eq 137 ] || grep -Eq 'signal(: | )9([^0-9]|$)|SIGKILL' "$log"; then
    echo "::error::Import stress $phase was killed by SIGKILL. Runner OOM could not be confirmed."
  elif [ "$budget_failed" = false ]; then
    echo "::error::Import stress $phase failed (exit $status)"
  fi
  return "$status"
}

logs=$(mktemp -d)
trap 'rm -r "$logs"' EXIT
test=(cargo test --locked --release -p iptv-store-sqlite --test memory)
run_phase build "${test[@]}" --no-run
run_phase test "${test[@]}" -- --include-ignored --format=pretty --show-output
