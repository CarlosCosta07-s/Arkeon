#ifndef ARKEON_EIDOS_MODEL_API_H
#define ARKEON_EIDOS_MODEL_API_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Opaque NSBMD parser handle owned by arkeon-eidos-native. */
void *arkeon_eidos_model_open_bytes(const uint8_t *data, size_t size);
void arkeon_eidos_model_close(void *opaque);

uint32_t arkeon_eidos_model_shape_count(const void *opaque);
uint32_t arkeon_eidos_model_node_count(const void *opaque);
uint32_t arkeon_eidos_model_draw_count(const void *opaque);

/* Deterministic probe for opcode-first SBC material and node associations. */
int32_t arkeon_eidos_sbc_draw_material_probe(void);

/*
 * Returns one shape's SBC material index, material-derived texture name,
 * vertex/polygon counts and convenience node index. texture_name is a
 * caller-owned 17-byte output buffer and is always NUL-terminated on success.
 */
int32_t arkeon_eidos_model_shape_info(
    const void *opaque,
    uint32_t index,
    char texture_name[17],
    uint32_t *material,
    uint32_t *vertices,
    uint32_t *polygons,
    uint32_t *node
);

/*
 * Returns the MDL0 block's offset/size and model dictionary count within the
 * parser-owned input. The caller may use the offset against its original
 * resource allocation while that allocation remains alive.
 */
int32_t arkeon_eidos_model_resource_info(
    const void *opaque,
    uint32_t *mdl0_offset,
    uint32_t *mdl0_size,
    uint32_t *model_count
);

/* Draw item follows render-command order; if no SBC draws exist, shape order. */
int32_t arkeon_eidos_model_draw_item_info(
    const void *opaque,
    uint32_t index,
    uint32_t *shape,
    uint32_t *node,
    int32_t world_matrix[16]
);

/* Returns the active SBC material for a draw occurrence, not just its shape. */
int32_t arkeon_eidos_model_draw_material_info(
    const void *opaque,
    uint32_t index,
    uint32_t *material
);

/* Returns parsed per-occurrence SBC rendering state. */
int32_t arkeon_eidos_model_draw_sbc_state(
    const void *opaque,
    uint32_t index,
    uint32_t *billboard_mode,
    uint32_t *pos_scale_mode
);

/* Returns the exact parsed GX stream, borrowed from the opaque handle. */
int32_t arkeon_eidos_model_shape_display_list(
    const void *opaque,
    uint32_t shape,
    const uint8_t **bytes,
    uint32_t *size
);

#ifdef __cplusplus
}
#endif

#endif
