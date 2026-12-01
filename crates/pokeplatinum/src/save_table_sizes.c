/*
 * Host-side measurement of the 38 entries in pret/pokeplatinum gSaveTable.
 *
 * The type sizes and special formulas below mirror each upstream sizeFunc at
 * revision 79f40c44924565dc1e88a498db9728f633dabe01. The IDs and block
 * assignments come from the upstream save-table enum.
 * No ROM, save file, or extracted game data is used by this probe.
 */
#include <nitro.h>

#include "constants/savedata/save_table.h"

#include "system_data.h"
#include "save_player.h"
#include "party.h"
#include "bag.h"
#include "vars_flags.h"
#include "poketch.h"
#include "field_overworld_state.h"
#include "pokedex.h"
#include "daycare_save.h"
#include "pal_pad.h"
#include "savedata_misc.h"
#include "underground.h"
#include "battle_regulation.h"
#include "unk_020298BC.h"
#include "mail.h"
#include "poffin.h"
#include "record_mixed_rng.h"
#include "journal.h"
#include "trainer_case_save_data.h"
#include "game_records.h"
#include "struct_defs/seal_case.h"
#include "chatot_cry.h"
#include "battle_frontier_save.h"
#include "ribbon_save_data.h"
#include "special_encounter.h"
#include "global_trade.h"
#include "unk_0202E2CC.h"
#include "rankings.h"
#include "wifi_list.h"
#include "wifi_history_save_data.h"
#include "mystery_gift.h"
#include "pal_park_transfers.h"
#include "link_contest_records.h"
#include "easy_chat_words.h"
#include "unk_02030CE8.h"
#include "wifi_plaza_question_data.h"
#include "pc_boxes.h"

_Static_assert(SAVE_TABLE_ENTRY_MAX == 38,
               "unexpected gSaveTable entry count for the pinned revision");

void Arkeon_SaveTable_Entries(u32 *output)
{
    static const u32 entries[SAVE_TABLE_ENTRY_MAX][3] = {
        [SAVE_TABLE_ENTRY_SYSTEM] = {
            SAVE_TABLE_ENTRY_SYSTEM, SAVE_BLOCK_ID_NORMAL, sizeof(SystemData)
        },
        [SAVE_TABLE_ENTRY_PLAYER] = {
            SAVE_TABLE_ENTRY_PLAYER, SAVE_BLOCK_ID_NORMAL, sizeof(PlayerSave)
        },
        [SAVE_TABLE_ENTRY_PARTY] = {
            SAVE_TABLE_ENTRY_PARTY, SAVE_BLOCK_ID_NORMAL, sizeof(Party)
        },
        [SAVE_TABLE_ENTRY_BAG] = {
            SAVE_TABLE_ENTRY_BAG, SAVE_BLOCK_ID_NORMAL, sizeof(Bag)
        },
        [SAVE_TABLE_ENTRY_VARS_FLAGS] = {
            SAVE_TABLE_ENTRY_VARS_FLAGS, SAVE_BLOCK_ID_NORMAL, sizeof(VarsFlags)
        },
        [SAVE_TABLE_ENTRY_POKETCH] = {
            SAVE_TABLE_ENTRY_POKETCH, SAVE_BLOCK_ID_NORMAL, sizeof(Poketch)
        },
        [SAVE_TABLE_ENTRY_FIELD_PLAYER_STATE] = {
            SAVE_TABLE_ENTRY_FIELD_PLAYER_STATE, SAVE_BLOCK_ID_NORMAL,
            sizeof(FieldOverworldState)
        },
        [SAVE_TABLE_ENTRY_POKEDEX] = {
            SAVE_TABLE_ENTRY_POKEDEX, SAVE_BLOCK_ID_NORMAL, sizeof(Pokedex)
        },
        [SAVE_TABLE_ENTRY_DAYCARE] = {
            SAVE_TABLE_ENTRY_DAYCARE, SAVE_BLOCK_ID_NORMAL, sizeof(Daycare)
        },
        [SAVE_TABLE_ENTRY_PAL_PAD] = {
            SAVE_TABLE_ENTRY_PAL_PAD, SAVE_BLOCK_ID_NORMAL,
            sizeof(PalPad) * PAL_PAD_ENTRIES
        },
        [SAVE_TABLE_ENTRY_MISC] = {
            SAVE_TABLE_ENTRY_MISC, SAVE_BLOCK_ID_NORMAL, sizeof(MiscSaveBlock)
        },
        [SAVE_TABLE_ENTRY_FIELD_OVERWORLD_STATE] = {
            SAVE_TABLE_ENTRY_FIELD_OVERWORLD_STATE, SAVE_BLOCK_ID_NORMAL,
            sizeof(FieldOverworldSave)
        },
        [SAVE_TABLE_ENTRY_UNDERGROUND] = {
            SAVE_TABLE_ENTRY_UNDERGROUND, SAVE_BLOCK_ID_NORMAL, sizeof(Underground)
        },
        [SAVE_TABLE_ENTRY_REGULATION_BATTLES] = {
            SAVE_TABLE_ENTRY_REGULATION_BATTLES, SAVE_BLOCK_ID_NORMAL,
            sizeof(BattleRegulationData)
        },
        [SAVE_TABLE_ENTRY_IMAGE_CLIPS] = {
            SAVE_TABLE_ENTRY_IMAGE_CLIPS, SAVE_BLOCK_ID_NORMAL, sizeof(ImageClips)
        },
        [SAVE_TABLE_ENTRY_MAILBOX] = {
            SAVE_TABLE_ENTRY_MAILBOX, SAVE_BLOCK_ID_NORMAL, sizeof(Mailbox)
        },
        [SAVE_TABLE_ENTRY_POFFINS] = {
            SAVE_TABLE_ENTRY_POFFINS, SAVE_BLOCK_ID_NORMAL, sizeof(PoffinCase)
        },
        [SAVE_TABLE_ENTRY_RECORD_MIXED_RNG] = {
            SAVE_TABLE_ENTRY_RECORD_MIXED_RNG, SAVE_BLOCK_ID_NORMAL,
            sizeof(RecordMixedRNG) * RECORD_MIXED_RNG_MAX
        },
        [SAVE_TABLE_ENTRY_JOURNAL] = {
            SAVE_TABLE_ENTRY_JOURNAL, SAVE_BLOCK_ID_NORMAL,
            sizeof(JournalEntry) * MAX_JOURNAL_ENTRIES
        },
        [SAVE_TABLE_ENTRY_TRAINER_CASE] = {
            SAVE_TABLE_ENTRY_TRAINER_CASE, SAVE_BLOCK_ID_NORMAL,
            sizeof(TrainerCaseSaveData)
        },
        [SAVE_TABLE_ENTRY_GAME_RECORDS] = {
            SAVE_TABLE_ENTRY_GAME_RECORDS, SAVE_BLOCK_ID_NORMAL, sizeof(GameRecords)
        },
        [SAVE_TABLE_ENTRY_SEAL_CASE] = {
            SAVE_TABLE_ENTRY_SEAL_CASE, SAVE_BLOCK_ID_NORMAL, sizeof(SealCase)
        },
        [SAVE_TABLE_ENTRY_CHATOT] = {
            SAVE_TABLE_ENTRY_CHATOT, SAVE_BLOCK_ID_NORMAL, sizeof(ChatotCry)
        },
        [SAVE_TABLE_ENTRY_FRONTIER] = {
            SAVE_TABLE_ENTRY_FRONTIER, SAVE_BLOCK_ID_NORMAL, sizeof(BattleFrontierSave)
        },
        [SAVE_TABLE_ENTRY_RIBBONS] = {
            SAVE_TABLE_ENTRY_RIBBONS, SAVE_BLOCK_ID_NORMAL, RIBBONS_SAVE_SIZE
        },
        [SAVE_TABLE_ENTRY_ENCOUNTERS] = {
            SAVE_TABLE_ENTRY_ENCOUNTERS, SAVE_BLOCK_ID_NORMAL, sizeof(SpecialEncounter)
        },
        [SAVE_TABLE_ENTRY_GLOBAL_TRADE] = {
            SAVE_TABLE_ENTRY_GLOBAL_TRADE, SAVE_BLOCK_ID_NORMAL, sizeof(GlobalTrade)
        },
        [SAVE_TABLE_ENTRY_TV_BROADCAST] = {
            SAVE_TABLE_ENTRY_TV_BROADCAST, SAVE_BLOCK_ID_NORMAL, sizeof(TVBroadcast)
        },
        [SAVE_TABLE_ENTRY_RANKINGS] = {
            SAVE_TABLE_ENTRY_RANKINGS, SAVE_BLOCK_ID_NORMAL, sizeof(Rankings)
        },
        [SAVE_TABLE_ENTRY_WIFI_LIST] = {
            SAVE_TABLE_ENTRY_WIFI_LIST, SAVE_BLOCK_ID_NORMAL, sizeof(WiFiList)
        },
        [SAVE_TABLE_ENTRY_WIFI_HISTORY] = {
            SAVE_TABLE_ENTRY_WIFI_HISTORY, SAVE_BLOCK_ID_NORMAL, sizeof(WiFiHistory)
        },
        [SAVE_TABLE_ENTRY_MYSTERY_GIFT] = {
            SAVE_TABLE_ENTRY_MYSTERY_GIFT, SAVE_BLOCK_ID_NORMAL, sizeof(MysteryGift)
        },
        [SAVE_TABLE_ENTRY_PAL_PARK_TRANSFER] = {
            SAVE_TABLE_ENTRY_PAL_PARK_TRANSFER, SAVE_BLOCK_ID_NORMAL,
            sizeof(MigratedPokemon)
        },
        [SAVE_TABLE_ENTRY_LINK_CONTEST_RECORDS] = {
            SAVE_TABLE_ENTRY_LINK_CONTEST_RECORDS, SAVE_BLOCK_ID_NORMAL,
            sizeof(LinkContestRecords)
        },
        [SAVE_TABLE_ENTRY_UNLOCKED_EASY_CHAT_WORDS] = {
            SAVE_TABLE_ENTRY_UNLOCKED_EASY_CHAT_WORDS, SAVE_BLOCK_ID_NORMAL,
            sizeof(UnlockedEasyChatWords)
        },
        [SAVE_TABLE_ENTRY_EMAIL] = {
            SAVE_TABLE_ENTRY_EMAIL, SAVE_BLOCK_ID_NORMAL, sizeof(UnkStruct_02030CEC)
        },
        [SAVE_TABLE_ENTRY_WIFI_PLAZA_QUESTIONS] = {
            SAVE_TABLE_ENTRY_WIFI_PLAZA_QUESTIONS, SAVE_BLOCK_ID_NORMAL,
            sizeof(WiFiPlazaQuestion)
        },
        [SAVE_TABLE_ENTRY_PC_BOXES] = {
            SAVE_TABLE_ENTRY_PC_BOXES, SAVE_BLOCK_ID_BOXES, sizeof(PCBoxes)
        },
    };

    for (u32 i = 0; i < SAVE_TABLE_ENTRY_MAX; i++) {
        output[i * 3] = entries[i][0];
        output[i * 3 + 1] = entries[i][1];
        output[i * 3 + 2] = entries[i][2];
    }
}
