//! Session-owned subset of the NitroSystem GFD VRAM allocators.
//!
//! Texture and palette keys retain the packed Nitro ABI. Allocations are
//! session-local and are admitted only when their complete destination ranges
//! are currently backed by mapped DS VRAM pages. The 4x4 path reserves both
//! the compressed texel span and its separately remapped index span.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Span {
    start: u32,
    end: u32,
}

impl Span {
    fn new(start: u32, size: u32) -> Option<Self> {
        Some(Self {
            start,
            end: start.checked_add(size)?,
        })
    }

    fn overlaps(self, other: Self) -> bool {
        self.start < other.end && other.start < self.end
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TextureAllocation {
    key: u32,
    texels: Span,
    indices: Option<Span>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PaletteAllocation {
    key: u32,
    bytes: Span,
}

/// Per-guest-session allocations for DS 3D texture and texture-palette VRAM.
#[derive(Debug, Default)]
pub struct GfdVramAllocator {
    textures: Vec<TextureAllocation>,
    palettes: Vec<PaletteAllocation>,
    texture_limit: Option<u32>,
    palette_limit: Option<u32>,
}

impl GfdVramAllocator {
    /// Configures the physical VRAM window owned by a Nitro GFD manager.
    ///
    /// Limits are per guest session and may only change before any key is live.
    /// Passing None restores the allocator's full mapped-window policy.
    pub fn configure_limits(
        &mut self,
        texture_bytes: Option<u32>,
        palette_bytes: Option<u32>,
    ) -> bool {
        let texture_limit = texture_bytes.unwrap_or(0x80000);
        let palette_limit = palette_bytes.unwrap_or(0x18000);
        if texture_limit == 0
            || texture_limit > 0x80000
            || palette_limit == 0
            || palette_limit > 0x18000
            || !self.textures.is_empty()
            || !self.palettes.is_empty()
        {
            return false;
        }
        self.texture_limit = texture_bytes;
        self.palette_limit = palette_bytes;
        true
    }

    /// Allocates a texture block and returns its packed Nitro GFD texture key.
    ///
    /// For 4x4-compressed data, the companion palette-index region is reserved
    /// at the Nitro remapped destination and is included in overlap checks.
    pub fn allocate_texture(
        &mut self,
        requested_size: u32,
        compressed_4x4: bool,
        mut is_mapped: impl FnMut(u32, u32) -> bool,
    ) -> Option<u32> {
        let size = align_up(
            if requested_size == 0 {
                16
            } else {
                requested_size
            },
            16,
        )?;
        if size >= 0x7fff0 {
            return None;
        }

        let regions: &[(u32, u32)] = if compressed_4x4 {
            &[(0x00000, 0x20000), (0x40000, 0x20000)]
        } else {
            &[(0x00000, 0x80000)]
        };
        let index_size = size >> 1;

        let texture_limit = self.texture_limit.unwrap_or(0x80000);
        for &(region_start, region_size) in regions {
            let region_end = region_start.checked_add(region_size)?.min(texture_limit);
            let available_size = region_end.saturating_sub(region_start);
            if size > available_size {
                continue;
            }
            let last_start = region_end - size;
            let mut start = region_start;
            while start <= last_start {
                let texels = Span::new(start, size)?;
                let indices = if compressed_4x4 {
                    let remapped = remap_4x4_index_address(start)?;
                    let span = Span::new(remapped, index_size)?;
                    if span.end > texture_limit {
                        start = start.checked_add(16)?;
                        continue;
                    }
                    Some(span)
                } else {
                    None
                };

                let mut free = !self.textures.iter().any(|allocation| {
                    allocation.texels.overlaps(texels)
                        || allocation
                            .indices
                            .is_some_and(|existing| existing.overlaps(texels))
                        || indices.is_some_and(|candidate| {
                            allocation.texels.overlaps(candidate)
                                || allocation
                                    .indices
                                    .is_some_and(|existing| existing.overlaps(candidate))
                        })
                });

                if free {
                    free = is_mapped(texels.start, size)
                        && indices.is_none_or(|span| is_mapped(span.start, span.end - span.start));
                }
                if free {
                    let flag = u32::from(compressed_4x4) << 31;
                    let key = ((size >> 4) << 16) | (start >> 3) | flag;
                    if key != 0 {
                        self.textures.push(TextureAllocation {
                            key,
                            texels,
                            indices,
                        });
                        return Some(key);
                    }
                }

                start = start.checked_add(16)?;
            }
        }
        None
    }

    /// Releases a previously allocated texture key. Unknown keys are rejected.
    pub fn free_texture(&mut self, key: u32) -> bool {
        let Some(index) = self.textures.iter().position(|entry| entry.key == key) else {
            return false;
        };
        self.textures.swap_remove(index);
        true
    }

    /// Allocates a texture palette and returns its packed Nitro GFD palette key.
    ///
    /// Four-colour palettes use eight-byte alignment and must remain below the
    /// 64 KiB hardware boundary. Other palettes use sixteen-byte alignment.
    pub fn allocate_palette(
        &mut self,
        requested_size: u32,
        four_colour: bool,
        mut is_mapped: impl FnMut(u32, u32) -> bool,
    ) -> Option<u32> {
        let alignment = if four_colour { 8 } else { 16 };
        let size = align_up(
            if requested_size == 0 {
                alignment
            } else {
                requested_size
            },
            alignment,
        )?;
        if size >= 0x7fff8 {
            return None;
        }

        let mut start = 0_u32;
        let view_end = self.palette_limit.unwrap_or(0x18000);
        while start.checked_add(size)? <= view_end {
            let end = start + size;
            if (!four_colour || end <= 0x10000)
                && is_mapped(start, size)
                && !self
                    .palettes
                    .iter()
                    .any(|entry| entry.bytes.overlaps(Span { start, end }))
            {
                let key = ((size >> 3) << 16) | (start >> 3);
                if key != 0 {
                    self.palettes.push(PaletteAllocation {
                        key,
                        bytes: Span { start, end },
                    });
                    return Some(key);
                }
            }
            start = start.checked_add(alignment)?;
        }
        None
    }

    /// Releases a previously allocated palette key. Unknown keys are rejected.
    pub fn free_palette(&mut self, key: u32) -> bool {
        let Some(index) = self.palettes.iter().position(|entry| entry.key == key) else {
            return false;
        };
        self.palettes.swap_remove(index);
        true
    }

    /// Number of live texture and compressed-texture allocations.
    #[must_use]
    pub fn texture_allocation_count(&self) -> usize {
        self.textures.len()
    }

    /// Number of live texture-palette allocations.
    #[must_use]
    pub fn palette_allocation_count(&self) -> usize {
        self.palettes.len()
    }
}

fn align_up(value: u32, alignment: u32) -> Option<u32> {
    value
        .checked_add(alignment - 1)
        .map(|aligned| aligned & !(alignment - 1))
}

fn remap_4x4_index_address(texture_address: u32) -> Option<u32> {
    if texture_address & 0x20000 != 0 {
        return None;
    }
    Some(((texture_address & 0x1ffff) >> 1) + 0x20000 + ((texture_address & 0x40000) >> 2))
}

#[cfg(test)]
mod tests {
    use super::GfdVramAllocator;

    #[test]
    fn configured_manager_limits_bound_texture_and_palette_allocations() {
        let mut normal_allocator = GfdVramAllocator::default();
        assert!(normal_allocator.configure_limits(Some(0x40000), Some(0x8000)));

        let texture = normal_allocator.allocate_texture(0x40000, false, |_, _| true);
        assert!(texture.is_some());
        assert!(
            normal_allocator
                .allocate_texture(16, false, |_, _| true)
                .is_none()
        );

        let mut compressed_allocator = GfdVramAllocator::default();
        assert!(compressed_allocator.configure_limits(Some(0x40000), Some(0x8000)));
        assert!(
            compressed_allocator
                .allocate_texture(16, true, |_, _| true)
                .is_some()
        );
        assert!(
            compressed_allocator
                .allocate_texture(0x1FFF0, true, |_, _| true)
                .is_some()
        );
        assert!(
            compressed_allocator
                .allocate_texture(16, true, |_, _| true)
                .is_none()
        );

        let palette = normal_allocator.allocate_palette(0x8000, false, |_, _| true);
        assert!(palette.is_some());
        assert!(
            normal_allocator
                .allocate_palette(8, false, |_, _| true)
                .is_none()
        );
    }

    #[test]
    fn manager_limits_cannot_change_while_texture_or_palette_keys_are_live() {
        let mut allocator = GfdVramAllocator::default();
        let key = allocator.allocate_texture(16, false, |_, _| true).unwrap();
        assert!(!allocator.configure_limits(Some(0x40000), Some(0x8000)));
        assert!(allocator.free_texture(key));
        assert!(allocator.configure_limits(Some(0x40000), Some(0x8000)));
        assert!(!allocator.configure_limits(Some(0x80001), Some(0x8000)));
    }

    #[test]
    fn normal_texture_keys_keep_nitro_packing_and_allocations_do_not_overlap() {
        let mut allocator = GfdVramAllocator::default();
        let mapped =
            |offset: u32, size: u32| offset.checked_add(size).is_some_and(|end| end <= 0x40000);

        let first = allocator.allocate_texture(17, false, mapped).unwrap();
        let second = allocator.allocate_texture(32, false, mapped).unwrap();

        assert_eq!((first & 0xffff) << 3, 0);
        assert_eq!(((first >> 16) & 0x7fff) << 4, 32);
        assert_eq!((first >> 31) & 1, 0);
        assert_eq!((second & 0xffff) << 3, 32);
        assert_ne!(first, second);
        assert_eq!(allocator.texture_allocation_count(), 2);
    }

    #[test]
    fn compressed_texture_reserves_nitro_remapped_index_span() {
        let mut allocator = GfdVramAllocator::default();
        let key = allocator
            .allocate_texture(32, true, |offset, size| {
                offset.checked_add(size).is_some_and(|end| end <= 0x80000)
            })
            .unwrap();
        let texture_address = (key & 0xffff) << 3;
        let remapped =
            ((texture_address & 0x1ffff) >> 1) + 0x20000 + ((texture_address & 0x40000) >> 2);

        assert_eq!(key >> 31, 1);
        assert_eq!(texture_address, 0);
        assert_eq!(remapped, 0x20000);
        let ordinary = allocator
            .allocate_texture(16, false, |offset, size| {
                offset.checked_add(size).is_some_and(|end| end <= 0x80000)
            })
            .unwrap();
        let ordinary_start = (ordinary & 0xffff) << 3;
        assert_eq!(ordinary_start, 32);
        assert_ne!(ordinary_start, remapped);
    }

    #[test]
    fn compressed_allocation_rejects_when_either_hardware_region_is_unmapped() {
        let mut allocator = GfdVramAllocator::default();
        let key = allocator.allocate_texture(32, true, |offset, size| {
            let end = offset + size;
            offset < 0x20000 && end <= 0x20000
        });
        assert!(key.is_none());
        assert_eq!(allocator.texture_allocation_count(), 0);
    }

    #[test]
    fn palette_keys_obey_alignment_and_four_colour_boundary() {
        let mut allocator = GfdVramAllocator::default();
        let first = allocator.allocate_palette(9, false, |_, _| true).unwrap();
        let second = allocator.allocate_palette(9, true, |_, _| true).unwrap();

        assert_eq!((first & 0xffff) << 3, 0);
        assert_eq!(((first >> 16) & 0xffff) << 3, 16);
        assert_eq!((second & 0xffff) << 3, 16);
        assert_eq!(((second >> 16) & 0xffff) << 3, 16);
    }

    #[test]
    fn palette_allocation_requires_contiguous_mapped_vram_and_releases_cleanly() {
        let mut allocator = GfdVramAllocator::default();
        let key = allocator
            .allocate_palette(8, false, |offset, size| {
                offset.checked_add(size).is_some_and(|end| end <= 0x10000)
            })
            .unwrap();

        assert_eq!(allocator.palette_allocation_count(), 1);
        assert!(allocator.free_palette(key));
        assert!(!allocator.free_palette(key));
        assert_eq!(allocator.palette_allocation_count(), 0);
        assert_eq!(
            allocator.allocate_palette(8, false, |offset, size| {
                offset.checked_add(size).is_some_and(|end| end <= 0x10000)
            }),
            Some(key)
        );
    }

    #[test]
    fn texture_allocation_release_reuses_key_and_rejects_double_free() {
        let mut allocator = GfdVramAllocator::default();
        let key = allocator.allocate_texture(64, false, |_, _| true).unwrap();

        assert!(allocator.free_texture(key));
        assert!(!allocator.free_texture(key));
        assert_eq!(
            allocator.allocate_texture(64, false, |_, _| true),
            Some(key)
        );
    }
}
