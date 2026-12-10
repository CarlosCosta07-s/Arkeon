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
readonly temp_dir="$(mktemp -d)"
readonly temp_definitions="$temp_dir/workspace-definitions.tsv"
trap 'rm -rf "$temp_dir"' EXIT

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

mapfile -t main_functions < <(
    nm --defined-only "$main_object" \
        | awk 'NF >= 3 && $2 ~ /^[tTwW]$/ { print $NF }' \
        | sort -u
)
mapfile -t main_definitions < <(
    nm --defined-only "$main_object" \
        | awk 'NF >= 3 { print $NF }' \
        | sort -u
)
if ! printf '%s\n' "${main_functions[@]}" | grep -Fxq 'NitroMain'; then
    printf 'Erro: o símbolo raiz NitroMain não foi encontrado em main_upstream.o.\n' >&2
    exit 1
fi

objdump -dr "$main_object" \
    | awk '
        /^Disassembly of section / { current = "" }
        /^[[:space:]]*[[:xdigit:]]+ <[^>]+>:/ {
            label = $0
            sub(/^[[:space:]]*[[:xdigit:]]+ </, "", label)
            sub(/>:.*/, "", label)
            current = label
            next
        }
        current != "" {
            for (i = 1; i < NF; i++) {
                if ($i ~ /^R_[A-Za-z0-9_]+$/) {
                    symbol = $(i + 1)
                    sub(/[-+]0x[[:xdigit:]]+$/, "", symbol)
                    sub(/@plt$/, "", symbol)
                    if (symbol != "") print current "\t" symbol
                }
            }
        }
    ' > "$temp_dir/main-relocations.tsv"

if [[ ! -s "$temp_dir/main-relocations.tsv" ]]; then
    printf 'Erro: objdump não encontrou relocações em main_upstream.o.\n' >&2
    exit 1
fi

declare -A function_set=()
declare -A definition_set=()
declare -A visited_functions=()
declare -A closure_external_set=()
for symbol in "${main_functions[@]}"; do function_set["$symbol"]=1; done
for symbol in "${main_definitions[@]}"; do definition_set["$symbol"]=1; done

queue=("NitroMain")
closure_functions=()
while (("${#queue[@]}" > 0)); do
    function="${queue[0]}"
    queue=("${queue[@]:1}")
    [[ -n "${visited_functions[$function]+yes}" ]] && continue
    visited_functions["$function"]=1
    closure_functions+=("$function")

    while IFS= read -r symbol; do
        [[ -z "$symbol" ]] && continue
        if [[ -n "${function_set[$symbol]+yes}" ]]; then
            [[ -n "${visited_functions[$symbol]+yes}" ]] || queue+=("$symbol")
        elif [[ -z "${definition_set[$symbol]+yes}" ]]; then
            closure_external_set["$symbol"]=1
        fi
    done < <(
        awk -F '\t' -v source="$function" '$1 == source { print $2 }' \
            "$temp_dir/main-relocations.tsv"
    )
done

mapfile -t closure_external < <(printf '%s\n' "${!closure_external_set[@]}" | sort -u)
mapfile -t closure_archive_resolved < <(
    comm -12 \
        <(printf '%s\n' "${closure_external[@]}" | sort -u) \
        <(printf '%s\n' "${archive_definitions[@]}" | sort -u)
)
mapfile -t closure_external_to_archive < <(
    comm -23 \
        <(printf '%s\n' "${closure_external[@]}" | sort -u) \
        <(printf '%s\n' "${archive_definitions[@]}" | sort -u)
)
mapfile -t closure_workspace_resolved < <(
    for symbol in "${closure_external_to_archive[@]}"; do
        awk -F '\t' -v symbol="$symbol" '$1 == symbol { print $1 "\t" $2 }' "$temp_definitions"
    done | sort -u
)
mapfile -t closure_workspace_missing < <(
    comm -23 \
        <(printf '%s\n' "${closure_external_to_archive[@]}" | sort -u) \
        <(cut -f 1 "$temp_definitions" | sort -u)
)

printf '\nClosure de funções alcançáveis a partir de NitroMain (relocações diretas):\n'
printf 'Funções internas alcançáveis em main_upstream.o: %s\n' "${#closure_functions[@]}"
printf 'Referências externas alcançáveis: %s\n' "${#closure_external[@]}"
printf '  Já resolvidas por outros membros de arkeon-pokeplatinum: %s\n' "${#closure_archive_resolved[@]}"
printf '  Encontradas nos demais arquivos estáticos/rlibs do workspace: %s\n' "${#closure_workspace_resolved[@]}"
printf '  Sem definição encontrada no workspace: %s\n' "${#closure_workspace_missing[@]}"

printf '\nFunções alcançáveis:\n'
printf '  %s\n' "${closure_functions[@]}"

printf '\nReferências alcançáveis sem definição no workspace:\n'
if (("${#closure_workspace_missing[@]}" == 0)); then
    printf '  (nenhuma)\n'
else
    printf '  %s\n' "${closure_workspace_missing[@]}"
fi

printf '\nNota: este é um grafo de relocações de primeiro objeto a partir de NitroMain. Ele não segue ponteiros de função indiretos, tabelas externas de callbacks ou dependências transitivas de objetos chamados; esses limites precisam ser considerados antes de declarar a closure de link completa. Nenhuma função é ligada ou executada por este relatório.\n'

printf '\nNota: esta é uma closure de primeiro nível. Símbolos encontrados em outro crate ainda exigem conferência de ABI, assinatura, ownership, pré-condições e binding ao mesmo GameRuntime. Referências do runtime C do sistema (por exemplo libc) também ficam fora da busca. Nenhuma função é ligada ou executada por este relatório.\n'
 | sort -u
)
if (("${#main_object_members[@]}" != 1)); then
    printf 'Erro: esperado exatamente um membro main_upstream*.o em %s; encontrados: %s.\\n' \
        "$archive" "${#main_object_members[@]}" >&2
    ar t "$archive" | grep -i 'main_upstream' >&2 || true
    exit 1
fi

main_object_member="${main_object_members[0]}"
main_object="$temp_dir/main_upstream.o"
if ! ar p "$archive" "$main_object_member" > "$main_object" || [[ ! -s "$main_object" ]]; then
    printf 'Erro: não foi possível extrair o membro %s de %s.\\n' \
        "$main_object_member" "$archive" >&2
    exit 1
fi

mapfile -t direct_symbols < <(
    nm -u "$main_object" \
        | awk 'NF >= 2 { print $NF }' \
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


# Follow relocations only through function sections reachable from NitroMain.
# The C wrapper is the root; its call to the renamed original body pulls the
# actual upstream entrypoint into the graph. This is still a first-object graph:
# indirect function pointers and symbols inside external template objects are
# reported but cannot be followed from this one object.
if ! command -v ar >/dev/null 2>&1 || ! command -v objdump >/dev/null 2>&1; then
    printf 'Erro: ar/objdump não está disponível para construir o call graph de NitroMain.\n' >&2
    exit 1
fi

main_object="$temp_dir/main_upstream.o"
if ! ar p "$archive" main_upstream.o > "$main_object" || [[ ! -s "$main_object" ]]; then
    printf 'Erro: não foi possível extrair main_upstream.o de %s.\n' "$archive" >&2
    exit 1
fi

mapfile -t main_functions < <(
    nm --defined-only "$main_object" \
        | awk 'NF >= 3 && $2 ~ /^[tTwW]$/ { print $NF }' \
        | sort -u
)
mapfile -t main_definitions < <(
    nm --defined-only "$main_object" \
        | awk 'NF >= 3 { print $NF }' \
        | sort -u
)
if ! printf '%s\n' "${main_functions[@]}" | grep -Fxq 'NitroMain'; then
    printf 'Erro: o símbolo raiz NitroMain não foi encontrado em main_upstream.o.\n' >&2
    exit 1
fi

objdump -dr "$main_object" \
    | awk '
        /^Disassembly of section / { current = "" }
        /^[[:space:]]*[[:xdigit:]]+ <[^>]+>:/ {
            label = $0
            sub(/^[[:space:]]*[[:xdigit:]]+ </, "", label)
            sub(/>:.*/, "", label)
            current = label
            next
        }
        current != "" {
            for (i = 1; i < NF; i++) {
                if ($i ~ /^R_[A-Za-z0-9_]+$/) {
                    symbol = $(i + 1)
                    sub(/[-+]0x[[:xdigit:]]+$/, "", symbol)
                    sub(/@plt$/, "", symbol)
                    if (symbol != "") print current "\t" symbol
                }
            }
        }
    ' > "$temp_dir/main-relocations.tsv"

if [[ ! -s "$temp_dir/main-relocations.tsv" ]]; then
    printf 'Erro: objdump não encontrou relocações em main_upstream.o.\n' >&2
    exit 1
fi

declare -A function_set=()
declare -A definition_set=()
declare -A visited_functions=()
declare -A closure_external_set=()
for symbol in "${main_functions[@]}"; do function_set["$symbol"]=1; done
for symbol in "${main_definitions[@]}"; do definition_set["$symbol"]=1; done

queue=("NitroMain")
closure_functions=()
while (("${#queue[@]}" > 0)); do
    function="${queue[0]}"
    queue=("${queue[@]:1}")
    [[ -n "${visited_functions[$function]+yes}" ]] && continue
    visited_functions["$function"]=1
    closure_functions+=("$function")

    while IFS= read -r symbol; do
        [[ -z "$symbol" ]] && continue
        if [[ -n "${function_set[$symbol]+yes}" ]]; then
            [[ -n "${visited_functions[$symbol]+yes}" ]] || queue+=("$symbol")
        elif [[ -z "${definition_set[$symbol]+yes}" ]]; then
            closure_external_set["$symbol"]=1
        fi
    done < <(
        awk -F '\t' -v source="$function" '$1 == source { print $2 }' \
            "$temp_dir/main-relocations.tsv"
    )
done

mapfile -t closure_external < <(printf '%s\n' "${!closure_external_set[@]}" | sort -u)
mapfile -t closure_archive_resolved < <(
    comm -12 \
        <(printf '%s\n' "${closure_external[@]}" | sort -u) \
        <(printf '%s\n' "${archive_definitions[@]}" | sort -u)
)
mapfile -t closure_external_to_archive < <(
    comm -23 \
        <(printf '%s\n' "${closure_external[@]}" | sort -u) \
        <(printf '%s\n' "${archive_definitions[@]}" | sort -u)
)
mapfile -t closure_workspace_resolved < <(
    for symbol in "${closure_external_to_archive[@]}"; do
        awk -F '\t' -v symbol="$symbol" '$1 == symbol { print $1 "\t" $2 }' "$temp_definitions"
    done | sort -u
)
mapfile -t closure_workspace_missing < <(
    comm -23 \
        <(printf '%s\n' "${closure_external_to_archive[@]}" | sort -u) \
        <(cut -f 1 "$temp_definitions" | sort -u)
)

printf '\nClosure de funções alcançáveis a partir de NitroMain (relocações diretas):\n'
printf 'Funções internas alcançáveis em main_upstream.o: %s\n' "${#closure_functions[@]}"
printf 'Referências externas alcançáveis: %s\n' "${#closure_external[@]}"
printf '  Já resolvidas por outros membros de arkeon-pokeplatinum: %s\n' "${#closure_archive_resolved[@]}"
printf '  Encontradas nos demais arquivos estáticos/rlibs do workspace: %s\n' "${#closure_workspace_resolved[@]}"
printf '  Sem definição encontrada no workspace: %s\n' "${#closure_workspace_missing[@]}"

printf '\nFunções alcançáveis:\n'
printf '  %s\n' "${closure_functions[@]}"

printf '\nReferências alcançáveis sem definição no workspace:\n'
if (("${#closure_workspace_missing[@]}" == 0)); then
    printf '  (nenhuma)\n'
else
    printf '  %s\n' "${closure_workspace_missing[@]}"
fi

printf '\nNota: este é um grafo de relocações de primeiro objeto a partir de NitroMain. Ele não segue ponteiros de função indiretos, tabelas externas de callbacks ou dependências transitivas de objetos chamados; esses limites precisam ser considerados antes de declarar a closure de link completa. Nenhuma função é ligada ou executada por este relatório.\n'

printf '\nNota: esta é uma closure de primeiro nível. Símbolos encontrados em outro crate ainda exigem conferência de ABI, assinatura, ownership, pré-condições e binding ao mesmo GameRuntime. Referências do runtime C do sistema (por exemplo libc) também ficam fora da busca. Nenhuma função é ligada ou executada por este relatório.\n'
