#ifndef ARKEON_SAVE_PROBE_TEXT_BANK_ABILITY_NAMES_UPPERCASE_H
#define ARKEON_SAVE_PROBE_TEXT_BANK_ABILITY_NAMES_UPPERCASE_H

/*
 * Empty parse-only text-bank shim for the SaveTable size probe.
 * The UnlockedEasyChatWords persisted layout is declared in
 * easy_chat_words.h and contains only two u32 bitfields. The size probe does
 * not compile Easy Chat gameplay or need text-bank identifiers/data.
 * Actual game builds must use the upstream-generated text-bank headers.
 */

#endif
