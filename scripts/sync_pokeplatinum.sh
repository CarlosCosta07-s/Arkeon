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

# Sparse checkout: fontes/headers dos pilotos e metadados LSF/SBIN auditados; nenhum binário de jogo.
mkdir -p "$destination/.git/info"
printf '%s\n' \
    '/src/coins.c' \
    '/src/party.c' \
    '/src/savedata.c' \
    '/src/pokemon.c' \
    '/src/unk_0202E2CC.c' \
    '/src/tv_segment.c' \
    '/src/math_util.c' \
    '/generated/vars_flags.txt' \
    '/generated/pokemon_data_params.txt' \
    '/generated/species.txt' \
    '/generated/seals.txt' \
    '/generated/pokemon_stats.txt' \
    '/generated/pokemon_types.txt' \
    '/generated/species_data_params.txt' \
    '/generated/move_attributes.txt' \
    '/generated/move_classes.txt' \
    '/generated/moves.txt' \
    '/src/vars_flags.c' \
    '/src/system_vars.c' \
    '/include/coins.h' \
    '/include/vars_flags.h' \
    '/include/system_vars.h' \
    '/include/constants/savedata/vars_flags.h' \
    '/include/save_player.h' \
    '/include/game_options.h' \
    '/include/play_time.h' \
    '/include/savedata.h' \
    '/include/constants/tv_broadcast.h' \
    '/include/struct_defs/tv.h' \
    '/include/field/field_system.h' \
    '/include/field_system.h' \
    '/include/struct_defs/struct_0202E7E4.h' \
    '/include/struct_defs/struct_0202E7F0.h' \
    '/include/struct_defs/struct_0202E7FC.h' \
    '/include/struct_defs/struct_0202E808.h' \
    '/include/struct_defs/struct_0202E810.h' \
    '/include/struct_defs/struct_0202E81C.h' \
    '/include/struct_defs/struct_0202E828.h' \
    '/include/struct_defs/struct_0202E834.h' \
    '/include/struct_defs/tv_segment_contest_hall_showcased_pokemon.h' \
    '/include/charcode.h' \
    '/include/party.h' \
    '/include/math_util.h' \
    '/include/struct_defs/pokemon.h' \
    '/include/struct_defs/seal_case.h' \
    '/include/constants/pokemon.h' \
    '/include/constants/moves.h' \
    '/include/constants/ball_capsule.h' \
    '/include/mail.h' \
    '/include/easy_chat_sentence.h' \
    '/include/constants/heap.h' \
    '/include/constants/game_options.h' \
    '/include/constants/savedata/save_table.h' \
    '/include/constants/savedata/savedata.h' \
    '/include/trainer_info.h' \
    '/include/constants/string.h' \
    '/include/string_gf.h' \
    '/include/charcode.h' \
    '/platinum.us/main.lsf.in' \
    '/platinum.us/sbins_shared.sha1' \
    '/platinum.us/sbins_rev0.sha1' \
    '/platinum.us/sbins_rev1.sha1' \
    '/platinum.us/rom_rev1.ini' > "$destination/.git/info/sparse-checkout"
git -C "$destination" config core.sparseCheckout true
git -C "$destination" config core.sparseCheckoutCone false

git -C "$destination" fetch --depth 1 --filter=blob:none origin "$pinned_revision"
git -C "$destination" checkout --detach FETCH_HEAD

actual_revision="$(git -C "$destination" rev-parse HEAD)"
if [[ "$actual_revision" != "$pinned_revision" ]]; then
    printf 'Erro: revisão obtida %s, esperada %s.\n' "$actual_revision" "$pinned_revision" >&2
    exit 1
fi

for path in \
    src/coins.c \
    src/party.c \
    src/savedata.c \
    src/pokemon.c \
    src/unk_0202E2CC.c \
    src/tv_segment.c \
    src/math_util.c \
    generated/vars_flags.txt \
    generated/pokemon_data_params.txt \
    generated/species.txt \
    generated/seals.txt \
    generated/pokemon_stats.txt \
    generated/pokemon_types.txt \
    generated/species_data_params.txt \
    generated/move_attributes.txt \
    generated/move_classes.txt \
    generated/moves.txt \
    src/vars_flags.c \
    src/system_vars.c \
    include/coins.h \
    include/vars_flags.h \
    include/system_vars.h \
    include/constants/savedata/vars_flags.h \
    include/save_player.h \
    include/game_options.h \
    include/play_time.h \
    include/savedata.h \
    include/constants/tv_broadcast.h \
    include/struct_defs/tv.h \
    include/field/field_system.h \
    include/field_system.h \
    include/struct_defs/struct_0202E7E4.h \
    include/struct_defs/struct_0202E7F0.h \
    include/struct_defs/struct_0202E7FC.h \
    include/struct_defs/struct_0202E808.h \
    include/struct_defs/struct_0202E810.h \
    include/struct_defs/struct_0202E81C.h \
    include/struct_defs/struct_0202E828.h \
    include/struct_defs/struct_0202E834.h \
    include/struct_defs/tv_segment_contest_hall_showcased_pokemon.h \
    include/charcode.h \
    include/party.h \
    include/math_util.h \
    include/struct_defs/pokemon.h \
    include/struct_defs/seal_case.h \
    include/constants/pokemon.h \
    include/constants/moves.h \
    include/constants/ball_capsule.h \
    include/mail.h \
    include/easy_chat_sentence.h \
    include/constants/heap.h \
    include/constants/game_options.h \
    include/constants/savedata/save_table.h \
    include/constants/savedata/savedata.h \
    include/trainer_info.h \
    include/constants/string.h \
    include/string_gf.h \
    include/charcode.h \
    platinum.us/main.lsf.in \
    platinum.us/sbins_shared.sha1 \
    platinum.us/sbins_rev0.sha1 \
    platinum.us/sbins_rev1.sha1 \
    platinum.us/rom_rev1.ini; do
    test -f "$destination/$path"
done

printf 'pret/pokeplatinum sincronizado em %s\n' "$actual_revision"
printf 'Créditos upstream obrigatórios: https://github.com/pret/pokeplatinum\n'
