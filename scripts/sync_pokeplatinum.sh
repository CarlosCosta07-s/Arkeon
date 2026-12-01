#!/usr/bin/env bash
set -euo pipefail

readonly upstream_url="https://github.com/pret/pokeplatinum.git"
readonly pinned_revision="79f40c44924565dc1e88a498db9728f633dabe01"
readonly destination="external/pokeplatinum"

if [[ -e "$destination" ]]; then
    if ! git -C "$destination" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
        printf 'Erro: %s já existe e não é um repositório Git. Não vou sobrescrever.\n' "$destination" >&2
        exit 1
    fi
    origin="$(git -C "$destination" remote get-url origin 2>/dev/null || true)"
    if [[ "$origin" != "$upstream_url" && "$origin" != "https://github.com/pret/pokeplatinum" ]]; then
        printf 'Erro: a origem de %s não corresponde a %s.\n' "$destination" "$upstream_url" >&2
        exit 1
    fi
    if [[ -n "$(git -C "$destination" status --porcelain)" ]]; then
        printf 'Erro: %s contém alterações locais. Faça commit ou guarde-as antes de sincronizar.\n' "$destination" >&2
        exit 1
    fi
else
    mkdir -p "$(dirname "$destination")"
    git init "$destination"
    git -C "$destination" remote add origin "$upstream_url"
fi

# Checkout esparso: apenas as fontes necessárias à primeira unidade.
mkdir -p "$destination/.git/info"
printf '/src/coins.c\n/include/coins.h\n' > "$destination/.git/info/sparse-checkout"
git -C "$destination" config core.sparseCheckout true
git -C "$destination" config core.sparseCheckoutCone false

git -C "$destination" fetch --depth 1 --filter=blob:none origin "$pinned_revision"
git -C "$destination" checkout --detach FETCH_HEAD

actual_revision="$(git -C "$destination" rev-parse HEAD)"
if [[ "$actual_revision" != "$pinned_revision" ]]; then
    printf 'Erro: revisão obtida %s, esperada %s.\n' "$actual_revision" "$pinned_revision" >&2
    exit 1
fi

test -f "$destination/src/coins.c"
test -f "$destination/include/coins.h"

printf 'pret/pokeplatinum sincronizado em %s\n' "$actual_revision"
printf 'Créditos upstream obrigatórios: https://github.com/pret/pokeplatinum\n'
