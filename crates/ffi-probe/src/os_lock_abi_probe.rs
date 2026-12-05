//! Fixture C/Rust para o layout Nitro do OSLockWord.

use std::mem::{align_of, size_of};

use arkeon_ds_services::OsLockWord;

/// Valores medidos pelo compilador C para a estrutura OSLockWord.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsLockWordCLayout {
    /// Tamanho total do wire struct.
    pub size: usize,
    /// Alinhamento do wire struct.
    pub alignment: usize,
    /// Offset de lockFlag.
    pub lock_flag_offset: usize,
    /// Offset de ownerID.
    pub owner_id_offset: usize,
    /// Offset de extension.
    pub extension_offset: usize,
}

/// Consulta o layout medido do lado C.
#[must_use]
pub fn c_layout() -> OsLockWordCLayout {
    ffi::layout()
}

#[allow(unsafe_code)]
mod ffi {
    use super::OsLockWordCLayout;

    unsafe extern "C" {
        fn arkeon_os_lock_word_size() -> usize;
        fn arkeon_os_lock_word_alignment() -> usize;
        fn arkeon_os_lock_flag_offset() -> usize;
        fn arkeon_os_lock_owner_id_offset() -> usize;
        fn arkeon_os_lock_extension_offset() -> usize;
    }

    pub(super) fn layout() -> OsLockWordCLayout {
        // SAFETY: as funções C consultam somente sizeof, _Alignof e offsetof;
        // não recebem ponteiros nem acessam memória de sessão.
        unsafe {
            OsLockWordCLayout {
                size: arkeon_os_lock_word_size(),
                alignment: arkeon_os_lock_word_alignment(),
                lock_flag_offset: arkeon_os_lock_flag_offset(),
                owner_id_offset: arkeon_os_lock_owner_id_offset(),
                extension_offset: arkeon_os_lock_extension_offset(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::mem::{align_of, offset_of, size_of};

    use arkeon_ds_services::OsLockWord;

    use super::c_layout;

    #[test]
    fn c_and_rust_agree_on_the_nitro_os_lock_word_layout() {
        let c = c_layout();
        let rust = OsLockWord::layout();

        assert_eq!(c.size, size_of::<OsLockWord>());
        assert_eq!(c.alignment, align_of::<OsLockWord>());
        assert_eq!(c.lock_flag_offset, rust.lock_flag_offset);
        assert_eq!(c.owner_id_offset, rust.owner_id_offset);
        assert_eq!(c.extension_offset, rust.extension_offset);

        assert_eq!(rust.size, 8);
        assert_eq!(rust.alignment, 4);
        assert_eq!(rust.owner_id_offset, 4);
        assert_eq!(rust.extension_offset, 6);
    }
}
