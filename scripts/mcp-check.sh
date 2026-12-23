#!/usr/bin/env bash
# mcp-check: gates the mcp/ sub-workspace (opphub-mcp). Excluded from
# the root workspace because it path-depends on the mcp-kit-core
# ESTATE SIBLING — keeping it out means the 23-lane root CI needs no
# sibling clones at all. Requires the sibling checkout beside this
# repo (~/dev/src/github.com/WyattAu/mcp-kit-core).
set -euo pipefail
cd "$(dirname "$0")/../mcp"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/cargo-target-opphub-mcp}"
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --quiet
