#!/usr/bin/env bash
# Run the fmt and clippy checks, writing their output and exit codes to lint.log.
# Run through `cargo make lint` or `cargo make watch-lint`.
#
# The last line of a finished run is `lint: PASS ...` or `lint: FAIL ...`. A log
# without that line is from a run that is still going or was interrupted.

log=lint.log
now() { date +%Y-%m-%dT%H:%M:%S; }

# Run a command, copying its output to the log, and return the command's own
# exit code rather than tee's.
run() {
  echo "\$ $*" | tee -a "$log"
  "$@" 2>&1 | tee -a "$log"
  local code=${PIPESTATUS[0]}
  echo "exit code: $code" | tee -a "$log"
  return "$code"
}

echo "lint: started $(now)" | tee "$log"

run cargo fmt --all -- --check
fmt=$?
run cargo clippy --all-targets -- -D warnings
clippy=$?

verdict=PASS
[ "$fmt" -eq 0 ] && [ "$clippy" -eq 0 ] || verdict=FAIL
echo "lint: $verdict fmt=$fmt clippy=$clippy finished $(now)" | tee -a "$log"
[ "$verdict" = PASS ]
