#!/usr/bin/env bash
# Blind comparison of two tip target times with tearing (KRITZEL_TEARING_LIGHT_MS), without knowing which one runs.
#
#   bash tools/ink/blindtest_vorlauf.sh [A_ms] [B_ms] [rounds]     # default: 24 28 6
#
# Each round starts Kritzel twice, with A and B in random order. Write briefly, close the app, then
# enter 1 or 2 for the better run (0 = no difference). At the end it shows how often each value won.
set -u
cd "$(dirname "$0")/../.."
a="${1:-24}"; b="${2:-28}"; rounds="${3:-6}"
wins_a=0; wins_b=0; ties=0
for round in $(seq 1 "$rounds"); do
  if [ $((RANDOM % 2)) -eq 0 ]; then first="$a"; second="$b"; else first="$b"; second="$a"; fi
  echo "Runde $round von $rounds: Durchgang 1 (App schliessen, wenn du genug gesehen hast)"
  KRITZEL_TEARING_LIGHT_MS="$first" ./target/release/kritzel-desktop >/dev/null 2>&1
  echo "Runde $round von $rounds: Durchgang 2"
  KRITZEL_TEARING_LIGHT_MS="$second" ./target/release/kritzel-desktop >/dev/null 2>&1
  read -r -p "Welcher war besser? 1, 2 oder 0 für gleich: " choice
  case "$choice" in
    1) winner="$first" ;;
    2) winner="$second" ;;
    *) winner="" ;;
  esac
  if [ "$winner" = "$a" ]; then wins_a=$((wins_a + 1)); elif [ "$winner" = "$b" ]; then wins_b=$((wins_b + 1)); else ties=$((ties + 1)); fi
done
echo
echo "Ergebnis: $a ms gewann $wins_a-mal, $b ms gewann $wins_b-mal, $ties-mal kein Unterschied."
