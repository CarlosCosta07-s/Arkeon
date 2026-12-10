#!/usr/bin/env bash
set -euo pipefail

# Report first-level undefined references from the isolated upstream NitroMain
# object, separating symbols supplied by other objects in the same static
# archive from references that must be provided by other Arkeon crates.
#
# Source object: pret/pokeplatinum@79f40c44924565dc1e88a498db9728f633dabe01
# This is a symbol audit only; it does not link or execute NitroMain.

readonly target_root="${CARGO_TARGET_DIR:-target}"
readonly build_root="${target_root}/debug/build"

if ! command -v nm >/dev/null 2>&1; then
    printf 'Erro: nm não está disponível no PATH.\n' >&2
    exit 1
fi

archive="$(
    find "$build_root" -type f -name 'libarkeon_pokeplatinum.a' -printf '%T@ %p\n' \
        | sort -nr \
        | head -n 1 \
        | cut -d ' ' -f 2-
)"

if [[ -z "$archive" || ! -f "$archive" ]]; then
    printf 'Erro: libarkeon_pokeplatinum.a não foi encontrada em %s. Compile o alvo host antes.\n' "$build_root" >&2
    exit 1
fi

mapfile -t direct_symbols < <(
    nm -A -u "$archive" \
        | awk 'index($0, "main_upstream.o") > 0 { print $NF }' \
        | sort -u
)

if (("${#direct_symbols[@]}" == 0)); then
    printf 'Erro: nenhum símbolo indefinido foi encontrado para o membro main_upstream.o em %s.\n' "$archive" >&2
    printf 'Membros encontrados:\n' >&2
    nm -A "$archive" | grep -F 'main_upstream' | head -n 20 >&2 || true
    exit 1
fi

mapfile -t archive_definitions < <(
    nm -g --defined-only "$archive" \
        | awk 'NF >= 2 { print $NF }' \
        | sort -u
)

mapfile -t external_symbols < <(
    comm -23 \
        <(printf '%s\n' "${direct_symbols[@]}" | sort -u) \
        <(printf '%s\n' "${archive_definitions[@]}" | sort -u)
)

printf 'Arquivo estático: %s\n' "$archive"
printf 'Revisão do código de jogo: 79f40c44924565dc1e88a498db9728f633dabe01\n'
printf 'Referências indefinidas diretas em main_upstream.o: %s\n' "${#direct_symbols[@]}"
printf 'Referências que outros membros do mesmo arquivo resolvem: %s\n' "$((${#direct_symbols[@]} - ${#external_symbols[@]}))"
printf 'Referências ainda externas ao arquivo arkeon-pokeplatinum: %s\n' "${#external_symbols[@]}"

printf '\nSímbolos indefinidos diretos (inclui referências resolvidas por outros membros do mesmo arquivo):\n'
printf '  %s\n' "${direct_symbols[@]}"

printf '\nSímbolos não definidos por nenhum outro membro de arkeon-pokeplatinum:\n'
if (("${#external_symbols[@]}" == 0)); then
    printf '  (nenhum)\n'
else
    printf '  %s\n' "${external_symbols[@]}"
fi

printf '\nNota: esta é a closure de primeiro nível do objeto, não a closure transitiva de todos os crates host. A lista externa ainda precisa ser cruzada com os símbolos exportados por arkeon-engine, arkeon-ds-services, renderer e plataforma. Nenhuma função é ligada ou executada por este relatório.\n'
