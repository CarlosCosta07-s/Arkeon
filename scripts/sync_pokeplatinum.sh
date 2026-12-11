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

# Sparse checkout: fontes/headers dos pilotos e da SaveTable; nenhum binário ou dado de jogo.
mkdir -p "$destination/.git/info"
printf '%s\n' \
    '/src/coins.c' \
    '/src/party.c' \
    '/src/savedata.c' \
    '/src/pokemon.c' \
    '/src/unk_0202E2CC.c' \
    '/src/tv_segment.c' \
    '/src/math_util.c' \
    '/src/main.c' \
    '/src/game_start.c' \
    '/src/overlay_manager.c' \
    '/src/game_overlay.c' \
    '/src/system.c' \
    '/generated/fade_types.txt' \
    '/src/narc.c' \
    '/src/message.c' \
    '/src/string_gf.c' \
    '/src/charcode.c' \
    '/src/font.c' \
    '/src/font_manager.c' \
    '/src/text.c' \
    '/res/fonts/pl_font.order' \
    '/res/text/greetings.json' \
    '/res/text/pokemon_type_names.json' \
    '/res/text/ability_names_uppercase.json' \
    '/res/text/people_words.json' \
    '/res/text/lifestyle_words.json' \
    '/res/text/tough_words.json' \
    '/res/text/union_words.json' \
    '/res/text/union_room_sentences.json' \
    '/res/text/feelings.json' \
    '/res/text/loss_sentences.json' \
    '/res/text/pre_battle_sentences.json' \
    '/res/text/trainer_words.json' \
    '/res/text/win_sentences.json' \
    '/res/text/rankings_machine.json' \
    '/res/text/pokemon_storage_system.json' \
    '/generated/vars_flags.txt' \
    '/generated/game_records.txt' \
    '/generated/player_transitions.txt' \
    '/generated/pokemon_data_params.txt' \
    '/generated/species.txt' \
    '/generated/seals.txt' \
    '/generated/pokemon_stats.txt' \
    '/generated/pokemon_types.txt' \
    '/generated/species_data_params.txt' \
    '/generated/move_attributes.txt' \
    '/generated/move_classes.txt' \
    '/generated/moves.txt' \
    '/generated/items.txt' \
    '/generated/poketch_apps.txt' \
    '/generated/backdrops.txt' \
    '/generated/trainer_classes.txt' \
    '/generated/pokemon_sprite_attributes.txt' \
    '/generated/pokemon_contest_types.txt' \
    '/generated/first_arrival_to_zones.txt' \
    '/generated/villa_furniture_type.txt' \
    '/generated/goods.txt' \
    '/generated/sphere_types.txt' \
    '/generated/traps.txt' \
    '/generated/pokemon_contest_ranks.txt' \
    '/generated/item_ai_categories.txt' \
    '/generated/item_battle_categories.txt' \
    '/generated/item_hold_effects.txt' \
    '/generated/object_events_gfx.txt' \
    '/generated/move_flags.txt' \
    '/generated/move_ranges.txt' \
    '/generated/evolution_methods.txt' \
    '/generated/time_of_day.txt' \
    '/generated/abilities.txt' \
    '/generated/genders.txt' \
    '/generated/badges.txt' \
    '/generated/text_banks.txt' \
    '/generated/movement_actions.txt' \
    '/generated/berry_growth_stages.txt' \
    '/generated/roaming_slots.txt' \
    '/generated/battle_actions.txt' \
    '/generated/battle_boot_states.txt' \
    '/generated/battle_context_params.txt' \
    '/generated/battle_message_tags.txt' \
    '/generated/battle_mon_params.txt' \
    '/generated/battle_move_subscript_ptrs.txt' \
    '/generated/battle_side_effect_types.txt' \
    '/generated/battle_stats.txt' \
    '/generated/battle_sub_animations.txt' \
    '/generated/battle_terrains.txt' \
    '/generated/move_battle_effects.txt' \
    '/src/vars_flags.c' \
    '/src/system_vars.c' \
    '/include/' \
    '/src/savedata/save_table.c' \
    '/src/hall_of_fame_entries.c' \
    '/src/battle_hall_win_records.c' \
    '/src/unk_0202F1D4.c' \
    '/src/system_data.c' \
    '/src/save_player.c' \
    '/src/game_options.c' \
    '/src/trainer_info.c' \
    '/src/play_time.c' \
    '/src/game_version.c' \
    '/src/charcode_util.c' \
    '/src/easy_chat_sentence.c' \
    '/src/bag.c' \
    '/src/poketch.c' \
    '/src/field_overworld_state.c' \
    '/src/overworld_map_history.c' \
    '/src/player_avatar.c' \
    '/src/spawn_locations.c' \
    '/src/pokedex.c' \
    '/src/daycare_save.c' \
    '/src/pal_pad.c' \
    '/src/savedata_misc.c' \
    '/src/berry_patches.c' \
    '/src/persisted_map_features.c' \
    '/src/battle_tower_save.c' \
    '/src/battle_factory_save.c' \
    '/src/battle_hall_save.c' \
    '/src/battle_castle_save.c' \
    '/src/battle_arcade_save.c' \
    '/src/underground.c' \
    '/src/battle_regulation.c' \
    '/src/unk_020298BC.c' \
    '/src/mail.c' \
    '/src/poffin.c' \
    '/src/record_mixed_rng.c' \
    '/src/journal.c' \
    '/src/trainer_case_save_data.c' \
    '/src/game_records.c' \
    '/src/ball_seal_info.c' \
    '/src/chatot_cry.c' \
    '/src/battle_frontier_save.c' \
    '/src/ribbon_save_data.c' \
    '/src/special_encounter.c' \
    '/src/global_trade.c' \
    '/src/rankings.c' \
    '/src/wifi_list.c' \
    '/src/unk_02038FFC.c' \
    '/src/wifi_history_save_data.c' \
    '/src/mystery_gift.c' \
    '/src/pal_park_transfers.c' \
    '/src/link_contest_records.c' \
    '/src/easy_chat_words.c' \
    '/src/unk_02030CE8.c' \
    '/src/wifi_plaza_question_data.c' \
    '/src/pc_boxes.c' \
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
    '/include/constants/charcode.h' \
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
    src/main.c \
    src/game_start.c \
    src/overlay_manager.c \
    src/system.c \
    src/narc.c \
    src/message.c \
    src/string_gf.c \
    generated/fade_types.txt \
    generated/vars_flags.txt \
    generated/game_records.txt \
    generated/pokemon_data_params.txt \
    generated/species.txt \
    generated/seals.txt \
    generated/pokemon_stats.txt \
    generated/pokemon_types.txt \
    generated/species_data_params.txt \
    generated/move_attributes.txt \
    generated/move_classes.txt \
    generated/moves.txt \
    generated/items.txt \
    generated/poketch_apps.txt \
    generated/backdrops.txt \
    generated/trainer_classes.txt \
    generated/pokemon_sprite_attributes.txt \
    generated/pokemon_contest_types.txt \
    generated/first_arrival_to_zones.txt \
    generated/villa_furniture_type.txt \
    generated/goods.txt \
    generated/sphere_types.txt \
    generated/traps.txt \
    generated/pokemon_contest_ranks.txt \
    generated/item_ai_categories.txt \
    generated/item_battle_categories.txt \
    generated/item_hold_effects.txt \
    generated/object_events_gfx.txt \
    generated/move_flags.txt \
    generated/move_ranges.txt \
    generated/evolution_methods.txt \
    generated/time_of_day.txt \
    generated/abilities.txt \
    generated/genders.txt \
    generated/badges.txt \
    generated/text_banks.txt \
    res/text/greetings.json \
    res/text/pokemon_type_names.json \
    res/text/ability_names_uppercase.json \
    res/text/people_words.json \
    res/text/lifestyle_words.json \
    res/text/tough_words.json \
    res/text/union_words.json \
    res/text/union_room_sentences.json \
    res/text/feelings.json \
    res/text/loss_sentences.json \
    res/text/pre_battle_sentences.json \
    res/text/trainer_words.json \
    res/text/win_sentences.json \
    generated/movement_actions.txt \
    generated/berry_growth_stages.txt \
    generated/roaming_slots.txt \
    generated/battle_actions.txt \
    generated/battle_boot_states.txt \
    generated/battle_context_params.txt \
    generated/battle_message_tags.txt \
    generated/battle_mon_params.txt \
    generated/battle_move_subscript_ptrs.txt \
    generated/battle_side_effect_types.txt \
    generated/battle_stats.txt \
    generated/battle_sub_animations.txt \
    generated/battle_terrains.txt \
    generated/move_battle_effects.txt \
    src/vars_flags.c \
    src/system_vars.c \
    src/savedata/save_table.c \
    src/hall_of_fame_entries.c \
    src/battle_hall_win_records.c \
    src/unk_0202F1D4.c \
    src/system_data.c \
    src/save_player.c \
    src/game_options.c \
    src/trainer_info.c \
    src/play_time.c \
    src/game_version.c \
    src/charcode_util.c \
    src/easy_chat_sentence.c \
    src/bag.c \
    src/poketch.c \
    src/field_overworld_state.c \
    src/overworld_map_history.c \
    src/player_avatar.c \
    src/spawn_locations.c \
    src/pokedex.c \
    src/daycare_save.c \
    src/pal_pad.c \
    src/savedata_misc.c \
    src/berry_patches.c \
    src/persisted_map_features.c \
    src/battle_tower_save.c \
    src/battle_factory_save.c \
    src/battle_hall_save.c \
    src/battle_castle_save.c \
    src/battle_arcade_save.c \
    src/underground.c \
    src/battle_regulation.c \
    src/unk_020298BC.c \
    src/mail.c \
    src/poffin.c \
    src/record_mixed_rng.c \
    src/journal.c \
    src/trainer_case_save_data.c \
    src/game_records.c \
    src/ball_seal_info.c \
    src/chatot_cry.c \
    src/battle_frontier_save.c \
    src/ribbon_save_data.c \
    src/special_encounter.c \
    src/global_trade.c \
    src/rankings.c \
    src/wifi_list.c \
    src/unk_02038FFC.c \
    src/wifi_history_save_data.c \
    src/mystery_gift.c \
    src/pal_park_transfers.c \
    src/link_contest_records.c \
    src/easy_chat_words.c \
    src/unk_02030CE8.c \
    src/wifi_plaza_question_data.c \
    src/pc_boxes.c \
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
    include/constants/charcode.h \
    include/party.h \
    include/math_util.h \
    include/main.h \
    include/system.h \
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
