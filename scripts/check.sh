#!/usr/bin/env bash
# Lokale Prüfung vor dem Commit: Formatierung, Lints, Tests, Frontend-Build.
# Aufruf: bun run check  (oder: bash scripts/check.sh)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

section() {
  printf '\n==> %s\n' "$1"
}

cd "$ROOT/src-tauri"

section "cargo fmt --check"
cargo fmt --check

section "cargo clippy --all-targets -- -D warnings"
cargo clippy --all-targets -- -D warnings

section "cargo test"
cargo test

cd "$ROOT"

section "bun run build"
bun run build

printf '\n==> Alle Prüfungen bestanden.\n'
