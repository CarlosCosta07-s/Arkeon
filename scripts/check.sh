#!/usr/bin/env bash
# Repete localmente as verificações principais da CI antes de enviar a main.
set -euo pipefail

cd "$(dirname "$0")/.."

bash scripts/sync_pokeplatinum.sh
cargo fmt --all -- --check
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo run -p arkeon-icon-generator -- assets/branding/arkeon.svg
git diff --exit-code -- assets/branding/arkeon.svg

printf 'Verificações locais concluídas. Android arm64 e Windows são conferidos pela CI.\n'
