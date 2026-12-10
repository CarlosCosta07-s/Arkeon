#!/usr/bin/env bash
set -euo pipefail

# Report first-level undefined references from the isolated upstream NitroMain
# object, separating symbols supplied by other objects in the same archive,
# symbols exported by other Arkeon archives, and symbols outside workspace
# archives. This is a symbol audit only; it does not link or execute NitroMain.
#
# Source object: pret/pokeplatinum@79f40c44924565dc1e88a498db9728f633dabe01

readonly target_root="${CARGO_TARGET_DIR:-target}"
readonly build_root="${target_root}/debug/build"
readonly deps_root="${target_root}/debug/deps"
readonly temp_definitions="$(mktemp)"
trap 'rm -f "$temp_definitions"' EXIT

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

# Index exported symbols from the other Arkeon C archives and Rust rlibs.
# This tells us whether an external-to-pokeplatinum reference already has an
# implementation in another crate. System libraries are intentionally omitted.
library_count=0
while IFS= read -r -d '' library; do
    [[ "$library" == "$archive" ]] && continue
    nm -g --defined-only "$library" 2>/dev/null \
        | awk -v library="$library" 'NF >= 2 { print $NF "\t" library }' \
        >> "$temp_definitions"
    library_count=$((library_count + 1))
done < <(
    find "$target_root/debug" -type f \
        \( -name '*.a' -o -name 'libarkeon*.rlib' \) -print0
)

if ((library_count == 0)); then
    printf 'Erro: nenhum outro arquivo estático/rlib foi encontrado para cruzar a closure. Execute este relatório depois de cargo test.\n' >&2
    exit 1
fi

mapfile -t provided_by_other_crates < <(
    for symbol in "${external_symbols[@]}"; do
        awk -F '\t' -v symbol="$symbol" '$1 == symbol { print $1 "\t" $2 }' "$temp_definitions"
    done | sort -u
)

mapfile -t workspace_missing < <(
    comm -23 \
        <(printf '%s\n' "${external_symbols[@]}" | sort -u) \
        <(cut -f 1 "$temp_definitions" | sort -u)
)

printf 'Arquivo estático de Platinum: %s\n' "$archive"
printf 'Revisão do código de jogo: 79f40c44924565dc1e88a498db9728f633dabe01\n'
printf 'Referências indefinidas diretas em main_upstream.o: %s\n' "${#direct_symbols[@]}"
printf 'Resolvidas dentro de arkeon-pokeplatinum: %s\n' "$((${#direct_symbols[@]} - ${#external_symbols[@]}))"
printf 'Externas à biblioteca Platinum: %s\n' "${#external_symbols[@]}"
printf 'Arquivos estáticos/rlibs de workspace inspecionados: %s\n' "$library_count"
printf 'Encontradas como exports em outros arquivos estáticos/rlibs Arkeon: %s\n' "${#provided_by_other_crates[@]}"
printf 'Ainda sem definição em arquivos estáticos/rlibs Arkeon: %s\n' "${#workspace_missing[@]}"

printf '\nExports de outros crates que correspondem às referências de NitroMain:\n'
if (("${#provided_by_other_crates[@]}" == 0)); then
    printf '  (nenhum)\n'
else
    while IFS=$'\t' read -r symbol library; do
        printf '  %-40s %s\n' "$symbol" "$library"
    done < <(printf '%s\n' "${provided_by_other_crates[@]}")
fi

printf '\nReferências ainda sem definição nos arquivos estáticos/rlibs Arkeon:\n'
if (("${#workspace_missing[@]}" == 0)); then
    printf '  (nenhuma)\n'
else
    printf '  %s\n' "${workspace_missing[@]}"
fi

printf '\nNota: esta é uma closure de primeiro nível. Símbolos encontrados em outro crate ainda exigem conferência de ABI, assinatura, ownership, pré-condições e binding ao mesmo GameRuntime. Referências do runtime C do sistema (por exemplo libc) também ficam fora da busca. Nenhuma função é ligada ou executada por este relatório.\n'
