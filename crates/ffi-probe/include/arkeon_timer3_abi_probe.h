#ifndef ARKEON_TIMER3_ABI_PROBE_H
#define ARKEON_TIMER3_ABI_PROBE_H

#include <stdint.h>

void Timer_Start(void);
uint64_t Timer_GetCurrentTimestamp(void);
uint64_t Timer_TicksToSeconds(uint64_t ticks);
uint64_t Timer_TicksToMilliSeconds(uint64_t ticks);

/*
 * Synthetic ABI fixture based on the timestamp composition in
 * pret/pokeplatinum/src/timer.c at
 * 79f40c44924565dc1e88a498db9728f633dabe01.
 *
 * It validates the fixed-width Platinum Timer C ABI exported by Arkeon and
 * the synthetic low/high composition helper. It is not a hardware timer.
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

void arkeon_timer3_probe_start_timer(void);
uint64_t arkeon_timer3_probe_get_timestamp(void);
uint64_t arkeon_timer3_probe_ticks_to_seconds(uint64_t ticks);
uint64_t arkeon_timer3_probe_ticks_to_milliseconds(uint64_t ticks);
uint32_t arkeon_timer3_probe_get_irq_mask(void);
uint32_t arkeon_timer3_probe_restore_irq_mask(uint32_t mask);
int32_t arkeon_timer3_probe_timer3_handler_installed(void);
void arkeon_timer3_probe_cleanup_irq_state(void);

#endif
