#!/usr/bin/env bash
# llvm-cov gate — tier b threshold (>=80%, ADR-0009). Override: ./scripts/coverage.sh 80
set -euo pipefail
cd "$(dirname "$0")/.."
exec cargo llvm-cov --workspace --all-features --summary-only --fail-under "${1:-80}"
