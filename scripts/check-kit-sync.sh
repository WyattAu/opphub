#!/usr/bin/env bash
# kit-sync: the vendored .forgejo/workflows/rust-kit.yml must be
# byte-identical to the estate pin (kit-fj-v3 on the Forgejo copy of
# engineering-standards). Vendored same-repo because forgejo 17
# cross-repo reusable calls drop `inputs` (ADR: ROADMAP/notes); the
# cost is a manual sync cadence, enforced by this check.
# Env: FORGEJO_INTERNAL (default http://192.168.0.136:3000),
#      FORGEJO_TOKEN_FILE (default ~/.config/opencode/keys/forgejo-api),
#      KIT_REF (default kit-fj-v3).
set -euo pipefail
cd "$(dirname "$0")/.."

internal=${FORGEJO_INTERNAL:-http://192.168.0.136:3000}
token_file=${FORGEJO_TOKEN_FILE:-$HOME/.config/opencode/keys/forgejo-api}
ref=${KIT_REF:-kit-fj-v3}
vendored=".forgejo/workflows/rust-kit.yml"

[ -f "$token_file" ] || { echo "kit-sync: no token file $token_file" >&2; exit 2; }

# Token travels via stdin to the remote-side curl (never argv); the
# internal URL works from this LAN, else pipe through services01.
fetch=$(cat <<EOF
read -r T
curl -s --max-time 30 "http://localhost:3000/api/v1/repos/wyatt_admin/engineering-standards/contents/.forgejo/workflows/rust-kit.yml?ref=$ref" -H "Authorization: token \$T" \\
  | python3 -c "import sys, json, base64; sys.stdout.write(base64.b64decode(json.load(sys.stdin)['content']).decode())"
EOF
)

if curl -s --max-time 10 -o /dev/null "$internal/api/v1/version"; then
  upstream=$(printf '%s\n' "$(cat "$token_file")" | ssh -o BatchMode=yes wyatt@192.168.0.136 "$fetch" 2>/dev/null || true)
fi
if [ -z "${upstream:-}" ]; then
  upstream=$(printf '%s\n' "$(cat "$token_file")" | timeout 25 ssh -i ~/.config/opencode/keys/hosting01-deploy-ed25519 -o BatchMode=yes wyatt@192.168.0.136 "$fetch" 2>/dev/null || true)
fi
case "$upstream" in
  *workflow_call*) : ;;  # real workflow file
  *) echo "kit-sync: could not fetch upstream $ref (edge/proxy junk or auth) — skipping (informational)" >&2; exit 0 ;;
esac
# $(...) strips the trailing newline — hash via a temp file so the
# comparison is exact-byte.
tmp=$(mktemp)
printf '%s\n' "$upstream" > "$tmp"
upstream_sha=$(sha256sum "$tmp" | cut -d' ' -f1)
rm -f "$tmp"
vendored_sha=$(sha256sum "$vendored" | cut -d' ' -f1)
if [ "$upstream_sha" = "$vendored_sha" ]; then
  echo "kit-sync: vendored rust-kit.yml matches $ref ($vendored_sha)"
else
  echo "kit-sync: DRIFT — vendored rust-kit.yml differs from $ref" >&2
  echo "  upstream: $upstream_sha" >&2
  echo "  vendored: $vendored_sha" >&2
  echo "  re-vendor deliberately: fetch the tag into $vendored, update the pin in this script, commit" >&2
  exit 1
fi
