#!/usr/bin/env bash
# capture-fixture: fetch a source URL once and store the raw body as a
# scrape fixture, so adapter changes are tested against what the site
# emits *today* (roadmap #27/#30). Authenticated sources: pass headers
# with env references — the same ${VAR} rule as sources.toml (ADR-0015).
# Usage:
#   scripts/capture-fixture.sh <source-id> <url> [--header 'Name: ${ENV_VAR}']...
# Output: crates/opphub-scrape/tests/fixtures/<source-id>.body
set -euo pipefail
cd "$(dirname "$0")"/..

id=${1:?usage: capture-fixture.sh <source-id> <url> [--header 'Name: ${ENV_VAR}']...}
url=${2:?usage: capture-fixture.sh <source-id> <url> [--header 'Name: ${ENV_VAR}']...}
shift 2

out="crates/opphub-scrape/tests/fixtures/${id}.body"
mkdir -p "$(dirname "$out")"

curl_args=(--silent --show-error --location --max-time 60 \
  --user-agent "opphub-capture/${id}" \
  --output "$out" --write-out '%{http_code}' \
  "$url")

while [ $# -gt 0 ]; do
  case $1 in
    --header)
      h=${2:?--header needs 'Name: value'}
      # ${VAR} references expand here too — secrets stay in the env.
      if [[ $h == *'${'*'}'* ]]; then
        var=${h#*'${'}; var=${var%%'}'*}
        [ -n "${!var:-}" ] || { echo "missing env var: $var" >&2; exit 2; }
        h=${h//'${'$var'}'/${!var}}
      fi
      curl_args+=(--header "$h")
      shift 2
      ;;
    *) echo "unknown arg: $1" >&2; exit 2 ;;
  esac
done

code=$(curl "${curl_args[@]}")
if [ "$code" != 200 ]; then
  echo "capture failed: HTTP $code for $id" >&2
  exit 1
fi
echo "captured $url -> $out ($(wc -c <"$out") bytes)"
echo "next: add a source block to sources.toml, then a test parsing this fixture"
