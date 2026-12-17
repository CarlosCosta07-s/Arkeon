#!/usr/bin/env bash
set -euo pipefail

# Classify the native title/opening overlay's unresolved C references against
# every Arkeon static C archive and Rust rlib available after the workspace
# tests have built all crates. This is a provider inventory, not a proof of
# ABI compatibility or a successful final executable link.
readonly target_root="${CARGO_TARGET_DIR:-target}"
readonly build_root="${target_root}/debug/build"
readonly temp_dir="$(mktemp -d)"
readonly definitions_file="$temp_dir/workspace-definitions.tsv"
readonly unresolved_file="$temp_dir/opening-undefined.txt"
trap 'rm -rf "$temp_dir"' EXIT

for tool in nm find sort comm awk; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        printf 'Erro: %s não está disponível no PATH.\n' "$tool" >&2
        exit 1
    fi
done

closure_object="$(
    find "$build_root" -type f -name 'game_opening_link_closure.o' -printf '%T@ %p\n' \
        | sort -nr \
        | head -n 1 \
        | cut -d ' ' -f 2-
)"

if [[ -z "$closure_object" || ! -f "$closure_object" ]]; then
    printf 'Erro: game_opening_link_closure.o não foi encontrado em %s. Compile o workspace primeiro.\n' "$build_root" >&2
    exit 1
fi

nm --undefined-only "$closure_object" \
    | awk 'NF > 1 { print $NF }' \
    | sort -u > "$unresolved_file"

if [[ ! -s "$unresolved_file" ]]; then
    printf 'Nenhuma referência indefinida restou no objeto parcial de game_opening.\n'
    printf 'Objeto: %s\n' "$closure_object"
    exit 0
fi

library_count=0
while IFS= read -r -d '' library; do
    nm -g --defined-only "$library" 2>/dev/null \
        | awk -v library="$library" 'NF >= 2 { print $NF "\t" library }' \
        >> "$definitions_file" || true
    library_count=$((library_count + 1))
done < <(
    find "$target_root/debug" -type f \
        \( -name '*.a' -o -name 'libarkeon*.rlib' \) -print0
)

if ((library_count == 0)); then
    printf 'Erro: nenhum archive/rlib de workspace foi encontrado em %s.\n' "$target_root/debug" >&2
    exit 1
fi

sort -u "$definitions_file" -o "$definitions_file"
mapfile -t provided < <(
    awk -F '\t' 'NR == FNR { wanted[$1] = 1; next } wanted[$1] { print $1 "\t" $2 }' \
        "$unresolved_file" "$definitions_file"
)
mapfile -t provided_symbols < <(
    if (("${#provided[@]}" > 0)); then
        printf '%s\n' "${provided[@]}" | cut -f 1 | sort -u
    fi
)
mapfile -t unresolved < "$unresolved_file"
mapfile -t workspace_missing < <(
    comm -23 \
        <(printf '%s\n' "${unresolved[@]}" | sort -u) \
        <(cut -f 1 "$definitions_file" | sort -u)
)

printf 'Objeto parcial de title/opening: %s\n' "$closure_object"
printf 'Referências indefinidas no link parcial C: %s\n' "${#unresolved[@]}"
printf 'Arquivos estáticos/rlibs Arkeon inspecionados: %s\n' "$library_count"
printf 'Símbolos com provider nominal em outros arquivos: %s\n' "${#provided_symbols[@]}"
printf 'Símbolos sem provider encontrado no workspace: %s\n' "${#workspace_missing[@]}"

printf '\nProviders já presentes (símbolo e arquivo):\n'
if (("${#provided[@]}" == 0)); then
    printf '  (nenhum)\n'
else
    printf '  %s\n' "${provided[@]}"
fi

printf '\nSímbolos sem provider encontrado:\n'
if (("${#workspace_missing[@]}" == 0)); then
    printf '  (nenhum)\n'
else
    printf '  %s\n' "${workspace_missing[@]}"
fi

printf '\nLimite: correspondência de nome não comprova ABI, assinatura, ownership, binding ao mesmo GameRuntime ou dependências indiretas. Este relatório não liga nem executa NitroMain/game_opening e não autoriza registrar o overlay.\n'
