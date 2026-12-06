#ifndef ARKEON_OS_TICK_ABI_PROBE_H
#define ARKEON_OS_TICK_ABI_PROBE_H

#include <stdint.h>

/*
 * Host compatibility signatures from the documented NitroSDK contract:
 * void OS_InitTick(void);
 * BOOL OS_IsTickAvailable(void);
 * OSTick OS_GetTick(void);  // OSTick is u64.
 *
 * This probe verifies the host bridge and C calling convention. It does not
 * access DS timer registers or claim the hardware IRQ implementation.
 */
typedef struct ArkeonOsTickProbeResult {
    int32_t available_before;
    int32_t available_after;
    uint64_t first_tick;
    uint64_t second_tick;
    uint16_t low_tick;
} ArkeonOsTickProbeResult;

void OS_InitTick(void);
int32_t OS_IsTickAvailable(void);
uint64_t OS_GetTick(void);
uint16_t OS_GetTickLo(void);

int32_t arkeon_os_tick_probe_read(ArkeonOsTickProbeResult *result);

/* NitroSDK IRQ check-flag signatures used by the compatibility fixture. */
uint32_t OS_GetIrqCheckFlag(void);
void OS_ClearIrqCheckFlag(uint32_t intr);
void OS_SetIrqCheckFlag(uint32_t intr);
void OS_WaitIrq(int32_t clear, uint32_t irq_flags);
void OS_WaitVBlankIntr(void);
uint32_t OS_GetVBlankCount(void);
typedef void (*OSIrqFunction)(void);
void OS_InitIrqTable(void);
void OS_SetIrqFunction(uint32_t intr_bit, OSIrqFunction function);
OSIrqFunction OS_GetIrqFunction(uint32_t intr);
int32_t arkeon_os_irq_probe_handler_roundtrip(uint32_t mask);
int32_t arkeon_os_irq_probe_init_table(uint32_t mask);
uint32_t OS_GetIrqMask(void);
uint32_t OS_SetIrqMask(uint32_t intr);
uint32_t OS_EnableIrqMask(uint32_t intr);
uint32_t OS_DisableIrqMask(uint32_t intr);
int32_t OS_EnableIrq(void);
int32_t OS_DisableIrq(void);
int32_t OS_RestoreIrq(int32_t enable);
typedef uint32_t OSIntrMode;
OSIntrMode OS_DisableInterrupts(void);
OSIntrMode OS_EnableInterrupts(void);
OSIntrMode OS_RestoreInterrupts(OSIntrMode state);
OSIntrMode arkeon_os_irq_probe_restore_interrupts(OSIntrMode state);
void arkeon_os_irq_probe_wait_vblank(void);
uint32_t arkeon_os_irq_probe_get_mask(void);
uint32_t arkeon_os_irq_probe_set_mask(uint32_t mask);
uint32_t arkeon_os_irq_probe_enable_mask(uint32_t mask);
uint32_t arkeon_os_irq_probe_disable_mask(uint32_t mask);
int32_t arkeon_os_irq_probe_enable_master(void);
int32_t arkeon_os_irq_probe_disable_master(void);
int32_t arkeon_os_irq_probe_restore_master(int32_t enable);
uint32_t arkeon_os_irq_probe_get_vblank_count(void);
uint32_t arkeon_os_irq_probe_get(void);
void arkeon_os_irq_probe_clear(uint32_t mask);
void arkeon_os_irq_probe_signal(uint32_t mask);
void arkeon_os_irq_probe_wait(int32_t clear, uint32_t mask);

#endif
