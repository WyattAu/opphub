#!/usr/bin/env bash
# capture-fixtures: capture ALL configured sources' raw bodies (the
# loop half of the redesign canary). Reads sources.toml for the source
# list; credentials come from the environment via ${VAR} header refs
# (ADR-0015). Diff the fixtures dir after each run: any drift is a
# commit-sized signal, not a silent scrape regression.
# Env: OPPHUB_SOURCES (default sources.toml), OPPHUB_ONLY (space-
#       separated subset of source ids).
set -euo pipefail
cd "$(dirname "$0")/.."

sources_file=${OPPHUB_SOURCES:-sources.toml}
# Quiet-until-configured (kill-switch spirit): no sources.toml = canary
# idle, exit 0 so the weekly timer stays green until sources exist.
[ -f "$sources_file" ] || { echo "capture: no $sources_file — canary idle"; exit 0; }

# mapfile first: a loop body that reads stdin (curl!) would otherwise
# eat the remaining source lines — the classic while-read piped bug.
mapfile -t SOURCES < <(python3 - "$sources_file" <<'PY'
import sys, tomllib
with open(sys.argv[1], "rb") as fh:
    cfg = tomllib.load(fh)
for s in cfg.get("sources", []):
    print(f"{s['id']}\t{s['url']}\t{s['type']}")
PY
)

only=${OPPHUB_ONLY:-}

for line in "${SOURCES[@]}"; do
  IFS=$'\t' read -r id url type <<<"$line"
  if [ -n "$only" ] && ! grep -qw "$id" <<<"$only"; then
    continue
  fi
  echo "==> capturing $id ($type)"
  # Credentials: source headers reference env vars; export them before
  # calling curl through capture-fixture.sh's single-header form for
  # each configured header (kept simple: capture is unauthenticated
  # unless OPPHUB_CAPTURE_HEADER is set, e.g. from capture.env).
  extra=()
  if [ -n "${OPPHUB_CAPTURE_HEADER:-}" ]; then
    extra+=(--header "$OPPHUB_CAPTURE_HEADER")
  fi
  scripts/capture-fixture.sh "$id" "$url" "${extra[@]}" || \
    echo "capture FAILED for $id (drift alarm — investigate)" >&2
done
