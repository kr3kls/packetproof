#!/usr/bin/env bash
set -uo pipefail

WORKSPACE_DIR="$(cd "$(dirname "$0")/.." && pwd)"
REPO_NAME="$(basename "$(cd "$(dirname "$0")" && pwd)")"

# Format: "filter|default_path_sat (1=on, 0=off)"
# Split by group across containers so GHC's heap is reclaimed between runs.
PROOF_GROUPS=(
  "kiss_proofs|1"
  "verify_ax25_|1"
  "verify_tnc2_|1"
  "hdlc_proofs|1"
  "verify_bch_encode_|1"
  "verify_bch_rejects_|1"
  "verify_bch_correct_|0"
  "gf_proofs|0"
  "rs_proofs|0"
  "verify_uaprs_|1"
  "uaprs_verify_tail_|1"
  "uaprs_verify_weather_|1"
)

usage() {
  cat <<'EOF'
Usage: ./run-proofs.sh [options] [group ...]

Options:
  --path-sat           Force --path-sat ON for all selected runs
  --no-path-sat        Force --path-sat OFF for all selected runs
  --solver=<name>      Pass --solver=<name> to crux-mir (e.g., z3, yices)
  -t, --test <filter>  Run a specific harness filter directly (repeatable)
  -- <flags...>        Pass remaining flags verbatim to crux-mir
  -h, --help           Show this help

Groups (substring matched; omit to run all):
  kiss_proofs, verify_ax25_, verify_tnc2_, hdlc_proofs, bch_proofs
EOF
}

PATH_SAT_MODE="default"
EXTRA_FLAGS=()
GROUP_ARGS=()
TEST_FILTERS=()

while [[ $# -gt 0 ]]; do
  case "$1" in
    --path-sat)
      PATH_SAT_MODE="on"
      shift
      ;;
    --no-path-sat)
      PATH_SAT_MODE="off"
      shift
      ;;
    --solver=*)
      EXTRA_FLAGS+=("$1")
      shift
      ;;
    --solver)
      if [[ $# -lt 2 ]]; then
        echo "Error: --solver requires a value (e.g., --solver z3)" >&2
        exit 1
      fi
      EXTRA_FLAGS+=("--solver=$2")
      shift 2
      ;;
    -t|--test)
      if [[ $# -lt 2 ]]; then
        echo "Error: $1 requires a harness filter" >&2
        exit 1
      fi
      TEST_FILTERS+=("$2")
      shift 2
      ;;
    --)
      shift
      while [[ $# -gt 0 ]]; do
        EXTRA_FLAGS+=("$1")
        shift
      done
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    -*)
      echo "Unknown option: $1" >&2
      usage >&2
      exit 1
      ;;
    *)
      GROUP_ARGS+=("$1")
      shift
      ;;
  esac
done

SELECTED=()
if [[ -z "${GROUP_ARGS[*]:-}" && -z "${TEST_FILTERS[*]:-}" ]]; then
  SELECTED=("${PROOF_GROUPS[@]}")
else
  for arg in ${GROUP_ARGS[@]+"${GROUP_ARGS[@]}"}; do
    matched=0
    for entry in "${PROOF_GROUPS[@]}"; do
      IFS='|' read -r filter _ <<< "$entry"
      if [[ "$filter" == *"$arg"* ]]; then
        matched=1
        already=0
        for s in ${SELECTED[@]+"${SELECTED[@]}"}; do
          [[ "$s" == "$entry" ]] && already=1 && break
        done
        [[ $already -eq 0 ]] && SELECTED+=("$entry")
      fi
    done
    if [[ $matched -eq 0 ]]; then
      echo "No proof group matched '$arg'. Use -t '$arg' for a single harness, or pick a group:" >&2
      for entry in "${PROOF_GROUPS[@]}"; do
        IFS='|' read -r filter _ <<< "$entry"
        echo "  - $filter" >&2
      done
      exit 1
    fi
  done

  for tf in ${TEST_FILTERS[@]+"${TEST_FILTERS[@]}"}; do
    if [[ "$tf" == *bch* ]]; then
      SELECTED+=("${tf}|0")
    else
      SELECTED+=("${tf}|1")
    fi
  done
fi

fmt_time() {
  local s=$1
  if (( s >= 60 )); then
    printf '%dm %02ds' $((s / 60)) $((s % 60))
  else
    printf '%ds' "$s"
  fi
}

# Reclaim the MIR heap between shortened layouts.
RUNS=()
for entry in "${SELECTED[@]}"; do
  if [[ "$entry" == "rs_proofs|0" ]]; then
    RUNS+=("verify_rs16_error_boundaries|0" "verify_rs16_shortened|0" "verify_rs32_shortened|0" "verify_rs64_shortened|0")
  else
    RUNS+=("$entry")
  fi
done

TMPFILE="$(mktemp)"
trap 'rm -f "$TMPFILE"' EXIT

ROWS=()
GRAND_TESTS=0
GRAND_TOTAL=0
GRAND_PROVED=0
GRAND_DISPROVED=0
ANY_FAIL=0
SUITE_START=$SECONDS

for entry in "${RUNS[@]}"; do
  IFS='|' read -r filter default_ps <<< "$entry"

  run_flags=()
  if [[ "$PATH_SAT_MODE" == "on" ]] || [[ "$PATH_SAT_MODE" == "default" && "$default_ps" == "1" ]]; then
    run_flags+=("--path-sat")
  fi
  for f in ${EXTRA_FLAGS[@]+"${EXTRA_FLAGS[@]}"}; do
    run_flags+=("$f")
  done

  cmd=(
    docker run --rm --platform linux/amd64
    --mount "type=bind,source=$WORKSPACE_DIR/$REPO_NAME,target=/crux-mir/workspace/$REPO_NAME"
    --mount "type=bind,source=$WORKSPACE_DIR/ferrite,target=/crux-mir/workspace/ferrite,readonly"
    --workdir="/crux-mir/workspace/$REPO_NAME"
    ghcr.io/galoisinc/crux-mir:0.13@sha256:5644c719a18de094cfb02cd82bbfca3439f4a6d72502e761a241b1013d460696
    --lib "$filter"
  )

  if [[ -n "${run_flags[*]:-}" ]]; then
    echo "=== $filter (${run_flags[*]}) ==="
    cmd+=(-- "${run_flags[@]}")
  else
    echo "=== $filter (no extra flags) ==="
  fi

  group_start=$SECONDS
  "${cmd[@]}" 2>&1 \
    | sed '/Ticker: poll failed/d' \
    | tee "$TMPFILE"
  rc=${PIPESTATUS[0]}
  elapsed=$((SECONDS - group_start))
  elapsed_fmt="$(fmt_time "$elapsed")"

  tests_run="$(grep -c '^test ' "$TMPFILE" || true)"
  total="$(awk '/\[Crux\][[:space:]]+Total:/ {print $3}' "$TMPFILE" | tail -n 1)"
  proved="$(awk '/\[Crux\][[:space:]]+Proved:/ {print $3}' "$TMPFILE" | tail -n 1)"
  disproved="$(awk '/\[Crux\][[:space:]]+Disproved:/ {print $3}' "$TMPFILE" | tail -n 1)"

  total="${total:-0}"
  proved="${proved:-0}"
  disproved="${disproved:-0}"

  if [[ $rc -ne 0 ]]; then
    if grep -q 'SIGKILL' "$TMPFILE" || [[ $rc -eq 137 ]]; then
      status="OOM/KILL"
    else
      status="FAIL"
    fi
    ANY_FAIL=1
  elif [[ $tests_run -eq 0 ]]; then
    status="NO TESTS"
    ANY_FAIL=1
  elif grep -q 'Overall status: Valid\.' "$TMPFILE"; then
    status="PASS"
  else
    status="FAIL"
    ANY_FAIL=1
  fi

  echo "--- $filter: $status ($elapsed_fmt) ---"

  ROWS+=("$(printf '%-30s %9s %12s %10s %8s   %s' "$filter" "$tests_run" "${proved}/${total}" "$disproved" "$elapsed_fmt" "$status")")
  GRAND_TESTS=$((GRAND_TESTS + tests_run))
  GRAND_TOTAL=$((GRAND_TOTAL + total))
  GRAND_PROVED=$((GRAND_PROVED + proved))
  GRAND_DISPROVED=$((GRAND_DISPROVED + disproved))
done

SUITE_ELAPSED="$(fmt_time $((SECONDS - SUITE_START)))"

echo ""
echo "========================================================================================="
echo "                            Crux-MIR Verification Summary"
echo "========================================================================================="
printf '%-30s %9s %12s %10s %8s   %s\n' "Target" "Harnesses" "Goals Proved" "Disproved" "Time" "Status"
echo "-----------------------------------------------------------------------------------------"
for row in "${ROWS[@]}"; do
  echo "$row"
done
echo "-----------------------------------------------------------------------------------------"
if [[ $ANY_FAIL -eq 0 ]]; then
  OVERALL="ALL VALID"
else
  OVERALL="FAILED"
fi
printf '%-30s %9s %12s %10s %8s   %s\n' "TOTAL" "$GRAND_TESTS" "${GRAND_PROVED}/${GRAND_TOTAL}" "$GRAND_DISPROVED" "$SUITE_ELAPSED" "$OVERALL"
echo "========================================================================================="

exit "$ANY_FAIL"