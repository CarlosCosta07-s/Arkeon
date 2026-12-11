# Inventário de fontes de overlays Pokémon Platinum

## Proveniência

- Repositório: https://github.com/pret/pokeplatinum
- Revisão fixada: `79f40c44924565dc1e88a498db9728f633dabe01`
- Manifesto de linker: [platinum.us/main.lsf.in](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/platinum.us/main.lsf.in)
- Configuração de ROM: [platinum.us/rom_rev1.ini](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/platinum.us/rom_rev1.ini)
- Listas de outputs: [sbins_shared.sha1](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/platinum.us/sbins_shared.sha1), [sbins_rev0.sha1](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/platinum.us/sbins_rev0.sha1) e [sbins_rev1.sha1](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/platinum.us/sbins_rev1.sha1)
- Catálogo estruturado mantido pelo Arkeon: [crates/pokeplatinum/overlay_sources.tsv](../crates/pokeplatinum/overlay_sources.tsv)

Este inventário foi derivado dos nomes de seção e diretivas `Object` do LSF fixado. Ele contém metadados de caminhos e de build; não contém código-fonte, binários, ROM, payloads ou conteúdo de Pokémon Platinum.

## Resultado da auditoria

O LSF contém **122 seções Overlay ARM9**, com **662 entradas Object**: 661 fontes C e um objeto `.o` auxiliar. Seis seções dummy não declaram objetos e foram preservadas para manter a sequência original de seções. O inventário inclui grupos nomeados por função, não apenas diretórios numéricos.

As 32 pastas `src/overlayNNN` contêm 318 das unidades C e todas correspondem a uma seção LSF. Em todas as 32 correspondências, o sufixo numérico da pasta coincide com a posição zero-based da declaração LSF; em `overlay008`, por exemplo, a seção simbólica real chama-se `gym_features`. O restante dos fontes está distribuído por grupos funcionais, como `battle_anim`, `pokedex`, `poketch`, `applications`, `cutscenes` e `battle`.

O conjunto de nomes das 122 seções confere com os outputs `.sbin` declarados nas listas shared e revision-specific. A lista shared inclui `main.sbin` mais os overlays comuns; `gts_application.sbin` aparece na lista de revisão. Isso confirma a correspondência simbólica seção→output, mas não adiciona os binários ao Arkeon.

O arquivo [rom_rev1.ini](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/platinum.us/rom_rev1.ini) indica `main_defs.sbin` e `main_table.sbin` como artefatos gerados para ARM9. A lista [sbins_arm7.sha1](https://github.com/pret/pokeplatinum/blob/79f40c44924565dc1e88a498db9728f633dabe01/platinum.us/sbins_arm7.sha1) registra o binário `ichneumon_sub.sbin`; o LSF auditado neste documento é o manifesto de overlays ARM9, não uma lista de fontes ARM7.

## Regra para IDs

O nome de cada seção LSF é a chave simbólica usada pelas declarações `FS_EXTERN_OVERLAY(name)` e `FS_OVERLAY_ID(name)`. O SDK gera o valor de `FSOverlayID` no link por meio de `makerom`; a configuração Platinum referencia os outputs `main_defs.sbin` e `main_table.sbin`. Portanto:

- `lsf_order` no catálogo do Arkeon é somente a posição zero-based no texto LSF;
- `linker_name` é o nome simbólico real da seção;
- o sufixo de `src/overlayNNN` é uma correlação de proveniência, não uma regra geral que converte qualquer nome em ID;
- o Arkeon não grava um `overlay_id` numérico estimado a partir dessa ordem;
- a ligação final entre IDs da tabela do cartucho e módulos host deve usar os dados `OverlayDefs/OverlayTable` gerados para a revisão correspondente ou outra evidência auditada da mesma revisão.

Referências técnicas do NitroSDK: [formato LSF e seções Overlay](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/tools/makelcf.html) e [FSOverlayID/FS_OVERLAY_ID](https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/fs_overlay_id_types.html).

## Seções LSF na ordem de origem

| Posição LSF | Nome simbólico | Entradas Object |
| ---: | --- | ---: |
| 0 | `dummy1` | 0 |
| 1 | `dummy2` | 1 |
| 2 | `dummy3` | 0 |
| 3 | `dummy4` | 0 |
| 4 | `nintendo_wfc` | 2 |
| 5 | `overlay5` | 93 |
| 6 | `overlay6` | 31 |
| 7 | `overlay7` | 4 |
| 8 | `gym_features` | 1 |
| 9 | `overlay9` | 1 |
| 10 | `overlay10` | 1 |
| 11 | `overlay11` | 2 |
| 12 | `battle_anim` | 23 |
| 13 | `battle_sub_menus` | 10 |
| 14 | `trainer_ai` | 2 |
| 15 | `dummy5` | 0 |
| 16 | `battle` | 16 |
| 17 | `overlay17` | 25 |
| 18 | `wfc_settings` | 1 |
| 19 | `pc_boxes` | 15 |
| 20 | `easy_chat` | 9 |
| 21 | `pokedex` | 30 |
| 22 | `overlay22` | 17 |
| 23 | `underground` | 20 |
| 24 | `poketch_unavailable` | 1 |
| 25 | `poketch` | 6 |
| 26 | `poketch_digital_watch` | 2 |
| 27 | `poketch_stopwatch` | 2 |
| 28 | `poketch_calculator` | 3 |
| 29 | `poketch_memo_pad` | 2 |
| 30 | `poketch_analog_watch` | 2 |
| 31 | `poketch_dot_artist` | 2 |
| 32 | `poketch_party_status` | 2 |
| 33 | `poketch_friendship_checker` | 2 |
| 34 | `poketch_dowsing_machine` | 2 |
| 35 | `poketch_counter` | 2 |
| 36 | `poketch_pedometer` | 2 |
| 37 | `poketch_backlight_toggle` | 2 |
| 38 | `poketch_unused_1` | 2 |
| 39 | `poketch_unused_2` | 2 |
| 40 | `poketch_daycare_checker` | 2 |
| 41 | `poketch_roulette` | 2 |
| 42 | `poketch_coin_toss` | 2 |
| 43 | `poketch_move_tester` | 2 |
| 44 | `poketch_matchup_checker` | 2 |
| 45 | `poketch_alarm_clock` | 2 |
| 46 | `poketch_kitchen_timer` | 2 |
| 47 | `poketch_marking_map` | 2 |
| 48 | `poketch_berry_searcher` | 2 |
| 49 | `poketch_color_changer` | 2 |
| 50 | `poketch_calendar` | 2 |
| 51 | `poketch_unused_3` | 2 |
| 52 | `poketch_link_searcher` | 2 |
| 53 | `poketch_trainer_counter` | 2 |
| 54 | `poketch_pokemon_history` | 2 |
| 55 | `poketch_unused_4` | 2 |
| 56 | `overlay56` | 1 |
| 57 | `game_start` | 1 |
| 58 | `overlay58` | 1 |
| 59 | `overlay59` | 4 |
| 60 | `http` | 2 |
| 61 | `overlay61` | 4 |
| 62 | `overlay62` | 16 |
| 63 | `overlay63` | 8 |
| 64 | `overlay64` | 1 |
| 65 | `overlay65` | 4 |
| 66 | `overlay66` | 8 |
| 67 | `overlay67` | 1 |
| 68 | `overlay68` | 1 |
| 69 | `overlay69` | 1 |
| 70 | `overlay70` | 17 |
| 71 | `trainer_case` | 4 |
| 72 | `signature` | 1 |
| 73 | `rowan_intro` | 2 |
| 74 | `options_menu` | 1 |
| 75 | `mail_viewer` | 1 |
| 76 | `capsule_menu` | 3 |
| 77 | `game_opening` | 5 |
| 78 | `choose_starter` | 1 |
| 79 | `poffin_case` | 5 |
| 80 | `town_map` | 5 |
| 81 | `journal_display` | 2 |
| 82 | `poffin_berry_selection` | 2 |
| 83 | `overlay83` | 7 |
| 84 | `bag` | 3 |
| 85 | `berry_tag` | 1 |
| 86 | `hall_of_fame` | 1 |
| 87 | `pc_hall_of_fame` | 2 |
| 88 | `trade_room` | 2 |
| 89 | `dummy6` | 0 |
| 90 | `battle_tower_records_app` | 1 |
| 91 | `move_reminder` | 1 |
| 92 | `wifi_earth` | 1 |
| 93 | `cutscenes` | 2 |
| 94 | `gts_application` | 13 |
| 95 | `trade_sequence` | 9 |
| 96 | `wifi_battle_tower` | 3 |
| 97 | `main_menu` | 21 |
| 98 | `overlay98` | 3 |
| 99 | `end_credits` | 10 |
| 100 | `spear_pillar_cutscene` | 8 |
| 101 | `overlay101` | 5 |
| 102 | `diploma` | 1 |
| 103 | `dummy7` | 0 |
| 104 | `overlay104` | 33 |
| 105 | `battle_factory_app` | 7 |
| 106 | `battle_hall_app` | 4 |
| 107 | `battle_castle_app` | 6 |
| 108 | `battle_arcade_app` | 4 |
| 109 | `overlay109` | 2 |
| 110 | `frontier_records_app` | 2 |
| 111 | `scratch_off_cards` | 4 |
| 112 | `wifi_plaza_news` | 1 |
| 113 | `overlay113` | 4 |
| 114 | `overlay114` | 3 |
| 115 | `overlay115` | 5 |
| 116 | `overlay116` | 7 |
| 117 | `overlay117` | 7 |
| 118 | `party_menu_form_change` | 1 |
| 119 | `egg_hatch_cutscene` | 2 |
| 120 | `library_tv` | 1 |
| 121 | `dw_warp` | 1 |

## Pastas com sufixo numérico

| Pasta de origem | Nome simbólico LSF | Posição LSF | Entradas Object |
| --- | --- | ---: | ---: |
| `overlay005` | `overlay5` | 5 | 93 |
| `overlay006` | `overlay6` | 6 | 31 |
| `overlay007` | `overlay7` | 7 | 4 |
| `overlay008` | `gym_features` | 8 | 1 |
| `overlay009` | `overlay9` | 9 | 1 |
| `overlay010` | `overlay10` | 10 | 1 |
| `overlay011` | `overlay11` | 11 | 2 |
| `overlay017` | `overlay17` | 17 | 25 |
| `overlay022` | `overlay22` | 22 | 17 |
| `overlay056` | `overlay56` | 56 | 1 |
| `overlay058` | `overlay58` | 58 | 1 |
| `overlay059` | `overlay59` | 59 | 4 |
| `overlay061` | `overlay61` | 61 | 4 |
| `overlay062` | `overlay62` | 62 | 16 |
| `overlay063` | `overlay63` | 63 | 8 |
| `overlay064` | `overlay64` | 64 | 1 |
| `overlay065` | `overlay65` | 65 | 4 |
| `overlay066` | `overlay66` | 66 | 8 |
| `overlay067` | `overlay67` | 67 | 1 |
| `overlay068` | `overlay68` | 68 | 1 |
| `overlay069` | `overlay69` | 69 | 1 |
| `overlay070` | `overlay70` | 70 | 17 |
| `overlay083` | `overlay83` | 83 | 7 |
| `overlay098` | `overlay98` | 98 | 3 |
| `overlay101` | `overlay101` | 101 | 5 |
| `overlay104` | `overlay104` | 104 | 33 |
| `overlay109` | `overlay109` | 109 | 2 |
| `overlay113` | `overlay113` | 113 | 4 |
| `overlay114` | `overlay114` | 114 | 3 |
| `overlay115` | `overlay115` | 115 | 5 |
| `overlay116` | `overlay116` | 116 | 7 |
| `overlay117` | `overlay117` | 117 | 7 |

## Estado no Arkeon

`OverlaySourceCatalog` em `arkeon-pokeplatinum` carrega e valida o TSV versionado. Durante o build, `build.rs` também compara seção por seção e objeto por objeto o TSV com `platinum.us/main.lsf.in` do checkout fixado, confere os nomes com `sbins_shared.sha1`/listas revisionais e exige as referências `main_defs.sbin`/`main_table.sbin` em `rom_rev1.ini`. A API permite pesquisar por nome simbólico ou pela posição LSF e inspecionar cada caminho de objeto. `OverlayIdMap` valida um manifesto externo que liga cada símbolo do catálogo a um valor numérico FSOverlayID; não inventa valores nem compila os fontes em módulos host.

A próxima etapa de implementação deve obter a correspondência simbólico→numérico dos artefatos de link apropriados, definir a fronteira de dependências por grupo e compilar um primeiro grupo real para o host. O build host já compila uma seleção de unidades de sistema/jogo autorizadas (incluindo `main.c`, `system.c`, `overlay_manager.c`, fontes piloto de SaveData e probes ABI), mas os 662 objetos agrupados nas 122 seções LSF ainda não fazem parte da build nativa. O `ApplicationManager` original é exercitado apenas com `FS_OVERLAY_ID_NONE`; isto não carrega overlays.

Na árvore Git da revisão upstream fixada, `main_defs.sbin` e `main_table.sbin` não estão versionados: `rom_rev1.ini` apenas os declara como saídas do build. Por isso, o Arkeon ainda não possui os valores reais de FSOverlayID para os 122 símbolos. O mapa só poderá ser preenchido a partir de evidência de link da mesma revisão, não por uma conversão de `lsf_order`.

## Manifesto de entradas de funções nativas

O motor também define o schema `ARKEON_OVERLAY_FUNCTION_MANIFEST\t1` para importar entradas de funções vinculadas ao host. Cada linha associa um `FSOverlayID` decimal, o nome LSF, um endereço wire de oito dígitos hexadecimais e um símbolo host. O importador compara repositório, revisão e processador com o catálogo e o `OverlayIdMap`, e rejeita IDs ausentes, pares ID/nome inconsistentes, endereços inválidos e duplicidades.

O schema é apenas uma fronteira de validação. Não há arquivo de manifesto real no repositório, porque os artefatos de link da revisão fixada ainda não foram produzidos/auditados; os endereços e símbolos usados pela suíte são fixtures sintéticas. A importação atualmente cobre ARM9, que é o processador para o qual o inventário LSF está disponível.

## Importação do mapa numérico de IDs

O FSOverlayID do NitroSDK é um u32, mas seu valor não é a posição no LSF: FS_OVERLAY_ID(nome) usa o endereço do símbolo SDK_OVERLAY_<nome>_ID, gerado durante o link por makerom. O rom_rev1.ini de Platinum configura main_defs.sbin e main_table.sbin como saídas do build. Referências do contrato: https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/fs/fs_overlay_id_types.html, https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/tools/makelcf.html e https://twlsdk.randommeaninglesscharacters.com/docs/nitro/NitroSDK/tools/makerom.html.

O OverlayIdMap do Arkeon importa um manifesto TSV com o cabeçalho ARKEON_OVERLAY_ID_MAP<TAB>1, metadados upstream, revision e processor, seguido de registros binding<TAB><ID decimal><TAB><nome LSF>. O parser exige:
- mesma origem, revisão e processador do OverlaySourceCatalog;
- exatamente uma associação para cada seção catalogada;
- nomes simbólicos e IDs numéricos sem duplicidade;
- nenhum símbolo que não exista no catálogo.

As associações retornadas são organizadas na ordem do catálogo para inspeção, mas a consulta de IDs usa exclusivamente o valor importado. O parser não tenta gerar os IDs a partir de LSF order, endereços RAM, File IDs ou ordem da tabela.

**Limite atual:** o repositório ainda não inclui um mapa real produzido a partir dos artefatos de link da revisão fixada. Os valores usados nos testes são sintéticos. A nova API estabelece uma fronteira validada para importar a evidência quando ela estiver disponível; não declara a correspondência real Platinum→símbolo concluída nem habilita carga de overlays nativos.
