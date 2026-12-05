#!/usr/bin/env bash
# Run a command and run it again when it failed for one known, transient reason.
#
# Usage: scripts/run-with-retry.sh <regex> <max-attempts> <delay-seconds> -- <command> [args...]
#
# The command's output goes to the screen and is also searched. A failure whose output
# matches <regex> (grep -E) is retried after <delay-seconds> (doubled each time), up to
# <max-attempts> runs in all. Any other failure, and success, end the script at once with
# the command's exit status. Used by .github/workflows/release.yml for the Apple
# time-stamp server ("A timestamp was expected but was not found"), which is down for a
# few minutes now and then; a failed signature of the app is never retried for other reasons.
set -uo pipefail

if [ "$#" -lt 5 ] || [ "$4" != "--" ]; then
  echo "usage: $0 <regex> <max-attempts> <delay-seconds> -- <command> [args...]" >&2
  exit 2
fi
pattern="$1"
max_attempts="$2"
delay="$3"
shift 4
case "$max_attempts$delay" in
  *[!0-9]* | "") echo "error: attempts and delay must be whole numbers" >&2; exit 2 ;;
esac

log="$(mktemp)"
trap 'rm -f "$log"' EXIT
attempt=1
while true; do
  "$@" 2>&1 | tee "$log"
  status="${PIPESTATUS[0]}"
  if [ "$status" -eq 0 ]; then
    exit 0
  fi
  if ! grep -Eq -- "$pattern" "$log"; then
    exit "$status"
  fi
  if [ "$attempt" -ge "$max_attempts" ]; then
    echo "::error::Still failing with the same transient error after $attempt attempts."
    exit "$status"
  fi
  echo "::warning::Attempt $attempt of $max_attempts failed with a transient error matching '$pattern'; trying again in ${delay}s."
  sleep "$delay"
  delay=$((delay * 2))
  attempt=$((attempt + 1))
done
