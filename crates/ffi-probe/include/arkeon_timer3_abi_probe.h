#ifndef ARKEON_TIMER3_ABI_PROBE_H
#define ARKEON_TIMER3_ABI_PROBE_H

#include <stdint.h>

/*
 * Synthetic ABI fixture based on the timestamp composition in
 * pret/pokeplatinum/src/timer.c at
 * 79f40c44924565dc1e88a498db9728f633dabe01.
 *
 * It validates fixed-width C/Rust calls and the low/high composition only.
 * It is not an implementation of the NitroSDK or the hardware timer.
 */

uint64_t arkeon_timer3_probe_compose_timestamp(
    uint64_t overflow_count,
    uint16_t counter_low
);

uint64_t arkeon_timer3_probe_compose_timestamp_with_pending_irq(
    uint64_t overflow_count,
    uint16_t counter_low,
    uint32_t irq_pending
);

uint64_t arkeon_timer3_probe_overflow_count(uint64_t timestamp);
uint16_t arkeon_timer3_probe_counter_low(uint64_t timestamp);

#endif
