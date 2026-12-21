/*
 * Nitro data-cache maintenance adapter for the host build.
 *
 * Guest DS memory is ordinary coherent host memory in Arkeon. The render and
 * VRAM services copy data explicitly; there is no ARM9 data cache to clean
 * before these CPU-side consumers read it. Keep the original API boundary
 * without pretending to perform a hardware cache operation.
 */
#include <nitro.h>

void DC_FlushAll(void)
{
}

void DC_FlushRange(const void *address, u32 length)
{
    (void)address;
    (void)length;
}
