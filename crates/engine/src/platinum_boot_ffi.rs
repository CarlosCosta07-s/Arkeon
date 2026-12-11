//! Serviços de bootstrap Nitro implementados em Rust para Pokémon Platinum.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};

static API_FAILURES: AtomicU64 = AtomicU64::new(0);
static ENTROPY_SEQUENCE: AtomicU64 = AtomicU64::new(1);
static FX_INITIALIZED: AtomicBool = AtomicBool::new(false);
static CARD_INITIALIZED: AtomicBool = AtomicBool::new(false);
static PM_INITIALIZED: AtomicBool = AtomicBool::new(false);
static CARD_CACHE_MINIMUM: AtomicU32 = AtomicU32::new(0);
static CARD_CACHE_MAXIMUM: AtomicU32 = AtomicU32::new(0);
static CRC16_TABLE: AtomicPtr<u16> = AtomicPtr::new(core::ptr::null_mut());
static RESET_PARAMETER: AtomicU32 = AtomicU32::new(0);
static OS_INIT_MISSING_STAGES: AtomicU32 = AtomicU32::new(0);

// Snapshot atômico: buttons[0..11], lid[12], touch[13], x[14..21], y[22..29].
const HOST_INPUT_BUTTON_MASK: u32 = 0x0FFF;
const HOST_INPUT_LID_SHIFT: u32 = 12;
const HOST_INPUT_TOUCH_SHIFT: u32 = 13;
const HOST_INPUT_X_SHIFT: u32 = 14;
const HOST_INPUT_Y_SHIFT: u32 = 22;
static HOST_INPUT_STATE: AtomicU32 = AtomicU32::new(0);
static TOUCH_INITIALIZED: AtomicBool = AtomicBool::new(false);
static TOUCH_CALIBRATION_X0: AtomicU32 = AtomicU32::new(0);
static TOUCH_CALIBRATION_Y0: AtomicU32 = AtomicU32::new(0);
static TOUCH_CALIBRATION_X_DOT_SIZE: AtomicU32 = AtomicU32::new(0);
static TOUCH_CALIBRATION_Y_DOT_SIZE: AtomicU32 = AtomicU32::new(0);

#[repr(C)]
#[derive(Clone, Copy, Default)]
/// Estrutura wire Nitro para uma amostra bruta/calibrada de touchscreen.
pub struct NitroTouchData {
    /// Coordenada horizontal do stylus.
    pub x: u16,
    /// Coordenada vertical do stylus.
    pub y: u16,
    /// Primeira medida de pressão do painel.
    pub z1: u16,
    /// Segunda medida de pressão do painel.
    pub z2: u16,
    /// Estado de contato: 1 pressionado, 0 liberado.
    pub touch: u16,
    /// Estado de validade Nitro: 0 válido, 3 inválido.
    pub validity: u16,
}

/// Parâmetros de calibração do touchscreen no layout NitroSDK.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct NitroTouchCalibration {
    /// Offset X do sensor.
    pub x0: u16,
    /// Offset Y do sensor.
    pub y0: u16,
    /// Escala horizontal do sensor.
    pub x_dot_size: u16,
    /// Escala vertical do sensor.
    pub y_dot_size: u16,
}

const _: () = {
    assert!(core::mem::size_of::<NitroTouchData>() == 12);
    assert!(core::mem::align_of::<NitroTouchData>() == 2);
    assert!(core::mem::offset_of!(NitroTouchData, x) == 0);
    assert!(core::mem::offset_of!(NitroTouchData, y) == 2);
    assert!(core::mem::offset_of!(NitroTouchData, z1) == 4);
    assert!(core::mem::offset_of!(NitroTouchData, z2) == 6);
    assert!(core::mem::offset_of!(NitroTouchData, touch) == 8);
    assert!(core::mem::offset_of!(NitroTouchData, validity) == 10);

    assert!(core::mem::size_of::<NitroTouchCalibration>() == 8);
    assert!(core::mem::align_of::<NitroTouchCalibration>() == 2);
    assert!(core::mem::offset_of!(NitroTouchCalibration, x0) == 0);
    assert!(core::mem::offset_of!(NitroTouchCalibration, y0) == 2);
    assert!(core::mem::offset_of!(NitroTouchCalibration, x_dot_size) == 4);
    assert!(core::mem::offset_of!(NitroTouchCalibration, y_dot_size) == 6);
};

/// Publica a última amostra de entrada host para os serviços Nitro de Platinum.
///
/// Usa a máscara DS A/B/Select/Start/direções/L/R/X/Y nos bits 0–11.
/// As coordenadas do stylus devem estar normalizadas para 256×192, como no
/// snapshot SDL3 do Arkeon. Retorna false sem alterar o estado para valores inválidos.
pub fn publish_platinum_input_snapshot(
    buttons: u16,
    lid_closed: bool,
    stylus_down: bool,
    stylus_x: u16,
    stylus_y: u16,
) -> bool {
    if buttons & !0x0FFF != 0 || (stylus_down && (stylus_x >= 256 || stylus_y >= 192)) {
        return false;
    }
    let packed = u32::from(buttons)
        | (u32::from(lid_closed) << HOST_INPUT_LID_SHIFT)
        | (u32::from(stylus_down) << HOST_INPUT_TOUCH_SHIFT)
        | (u32::from(stylus_x) << HOST_INPUT_X_SHIFT)
        | (u32::from(stylus_y) << HOST_INPUT_Y_SHIFT);
    HOST_INPUT_STATE.store(packed, Ordering::Release);
    true
}

fn write_touch_sample(destination: *mut NitroTouchData) -> bool {
    if destination.is_null()
        || !(destination as usize).is_multiple_of(core::mem::align_of::<NitroTouchData>())
    {
        record_failure();
        return false;
    }
    if !TOUCH_INITIALIZED.load(Ordering::Acquire) {
        record_failure();
        return false;
    }

    let input = HOST_INPUT_STATE.load(Ordering::Acquire);
    let pressed = input & (1 << HOST_INPUT_TOUCH_SHIFT) != 0;
    let sample = NitroTouchData {
        x: ((input >> HOST_INPUT_X_SHIFT) & 0xFF) as u16,
        y: ((input >> HOST_INPUT_Y_SHIFT) & 0xFF) as u16,
        z1: u16::from(pressed),
        z2: u16::from(pressed),
        touch: u16::from(pressed),
        // TP_VALIDITY_VALID=0; TP_VALIDITY_INVALID_XY=3.
        validity: if pressed { 0 } else { 3 },
    };
    // SAFETY: caller supplies an aligned writable NitroTouchData object.
    unsafe { destination.write(sample) };
    true
}

/// Guarda a sessão ARM9 compartilhada pelos serviços Nitro, GX LCDC e MI.
///
/// O mesmo binding da tradução C é usado por OS/MI, GX_SetBankForLCDC,
/// GX_DisableBankForLCDC e pelas demais APIs que resolvem endereços guest.
#[must_use = "mantenha o binding vivo durante todas as chamadas C de bootstrap"]
pub struct PlatinumBootApiBindingGuard<'session> {
    _ds_address_binding: crate::ds_address_ffi::DsAddressApiBindingGuard<'session>,
    _pxi_binding: crate::pxi_ffi::PxiApiBindingGuard,
}

/// Vincula uma sessão Platinum às APIs de endereço e PXI no domínio ARM9.
pub fn bind_platinum_boot_api(session: &mut GuestMemorySession) -> PlatinumBootApiBindingGuard<'_> {
    let pxi_service = session.pxi_receive_service();
    let pxi_binding = crate::pxi_ffi::bind_pxi_api(pxi_service, GuestMemoryDomain::Arm9);
    let ds_address_binding =
        crate::ds_address_ffi::bind_ds_address_api(session, GuestMemoryDomain::Arm9);
    PlatinumBootApiBindingGuard {
        _ds_address_binding: ds_address_binding,
        _pxi_binding: pxi_binding,
    }
}

pub(crate) fn with_active_session_mut<R>(
    operation: impl FnOnce(&mut GuestMemorySession) -> R,
) -> Option<R> {
    crate::ds_address_ffi::with_active_session_mut(|session, _domain| operation(session))
}

fn record_failure() {
    API_FAILURES.fetch_add(1, Ordering::Relaxed);
}

/// Número acumulado de falhas dos serviços Nitro deste módulo.
#[must_use]
pub fn platinum_boot_api_failure_count() -> u64 {
    API_FAILURES.load(Ordering::Acquire)
}

/// NitroSDK OS_GetLockID: reserva um ID dinâmico ARM9 no bitmap OSSystemWork.
///
/// A alocação só é aceita depois do handshake OS_InitLock da sessão. O pool
/// compartilhado segue o intervalo Nitro 0x40..=0x6F; 0x70 e 0x7F são reservados.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_GetLockID")]
pub extern "C" fn os_get_lock_id() -> i32 {
    let result = with_active_session_mut(|session| {
        if !session.os_init_lock_pair_complete() {
            return None;
        }
        session.os_system_work().get_main_lock_id().ok()
    });
    match result.flatten() {
        Some(lock_id) => i32::from(lock_id),
        None => {
            record_failure();
            arkeon_ds_services::OS_LOCK_ID_ERROR
        }
    }
}

/// NitroSDK OS_ReleaseLockID: devolve um ID dinâmico ARM9 ao bitmap original.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_ReleaseLockID")]
pub extern "C" fn os_release_lock_id(lock_id: u16) {
    let result = with_active_session_mut(|session| {
        session.os_init_lock_pair_complete()
            && session
                .os_system_work()
                .release_main_lock_id(lock_id)
                .is_ok()
    });
    if result != Some(true) {
        record_failure();
    }
}

/// Máscara de etapas de OS_Init ainda não completas: bit 0 Reset, 1 CTRDG,
/// 2 CARD, 3 PM. Zero significa que todas as etapas estão disponíveis.
#[must_use]
pub fn platinum_os_init_missing_stage_mask() -> u32 {
    OS_INIT_MISSING_STAGES.load(Ordering::Acquire)
}

/// Estado host do parâmetro de reset.
#[must_use]
pub fn os_reset_parameter() -> u32 {
    RESET_PARAMETER.load(Ordering::Acquire)
}

/// Mistura determinística de um valor de entropia em um word de 32 bits.
fn mix_entropy_word(mut value: u64) -> u32 {
    value ^= value >> 30;
    value = value.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value ^= value >> 27;
    value = value.wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^= value >> 31;
    (value ^ (value >> 32)) as u32
}

/// NitroSDK OS_GetLowEntropyData: grava oito palavras de 32 bits.
///
/// # Safety
///
/// destination deve apontar para oito u32 alinhados e graváveis.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_GetLowEntropyData")]
pub unsafe extern "C" fn os_get_low_entropy_data(destination: *mut u32) {
    if destination.is_null() || !(destination as usize).is_multiple_of(core::mem::align_of::<u32>())
    {
        record_failure();
        return;
    }

    let clock = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_u128, |duration| duration.as_nanos());
    let sequence = ENTROPY_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let seed = (clock as u64) ^ ((std::process::id() as u64) << 32) ^ sequence.rotate_left(19);
    let mut words = [0_u32; 8];
    for (index, word) in words.iter_mut().enumerate() {
        *word =
            mix_entropy_word(seed.wrapping_add((index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)));
    }

    // SAFETY: o ABI Nitro requer um destino alinhado e gravável para oito words.
    unsafe { core::ptr::copy_nonoverlapping(words.as_ptr(), destination, words.len()) };
}

/// MD5 conforme RFC 1321, implementado sem dependência externa.
fn md5_digest(input: &[u8]) -> Option<[u8; 16]> {
    const SHIFT: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];

    let bit_length = (input.len() as u64).wrapping_mul(8);
    let padded_length = input.len().checked_add(9)?.div_ceil(64).checked_mul(64)?;
    let mut message = Vec::new();
    message.try_reserve_exact(padded_length).ok()?;
    message.resize(padded_length, 0);
    message[..input.len()].copy_from_slice(input);
    message[input.len()] = 0x80;
    message[padded_length - 8..].copy_from_slice(&bit_length.to_le_bytes());

    let mut state = [0x67452301_u32, 0xefcdab89, 0x98badcfe, 0x10325476];
    for block in message.as_chunks::<64>().0 {
        let mut words = [0_u32; 16];
        for (index, word) in words.iter_mut().enumerate() {
            let offset = index * 4;
            *word = u32::from_le_bytes([
                block[offset],
                block[offset + 1],
                block[offset + 2],
                block[offset + 3],
            ]);
        }

        let [mut a, mut b, mut c, mut d] = state;
        for index in 0..64 {
            let (function, word_index) = match index {
                0..=15 => ((b & c) | (!b & d), index),
                16..=31 => ((d & b) | (!d & c), (5 * index + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * index + 5) % 16),
                _ => (c ^ (b | !d), (7 * index) % 16),
            };
            let next = a
                .wrapping_add(function)
                .wrapping_add(K[index])
                .wrapping_add(words[word_index])
                .rotate_left(SHIFT[index])
                .wrapping_add(b);
            a = d;
            d = c;
            c = b;
            b = next;
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
    }

    let mut digest = [0_u8; 16];
    for (index, word) in state.iter().enumerate() {
        digest[index * 4..index * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    Some(digest)
}

/// NitroSDK MATH_CalcMD5: calcula MD5 e grava 16 bytes no destino.
///
/// # Safety
///
/// digest_destination deve cobrir 16 bytes graváveis. Quando size é maior
/// que zero, input deve cobrir size bytes legíveis.
#[allow(non_snake_case)]
#[unsafe(export_name = "MATH_CalcMD5")]
pub unsafe extern "C" fn math_calc_md5(
    digest_destination: *mut u8,
    input: *const c_void,
    size: u32,
) {
    if digest_destination.is_null() || (size != 0 && input.is_null()) {
        record_failure();
        return;
    }
    let bytes = if size == 0 {
        &[][..]
    } else {
        // SAFETY: o chamador Nitro fornece uma região de entrada válida por size bytes.
        unsafe { core::slice::from_raw_parts(input.cast::<u8>(), size as usize) }
    };
    let Some(digest) = md5_digest(bytes) else {
        record_failure();
        return;
    };
    // SAFETY: o ABI Nitro requer um destino gravável de 16 bytes.
    unsafe { core::ptr::copy_nonoverlapping(digest.as_ptr(), digest_destination, 16) };
}

/// NitroSDK FX_Init: ativa o estado de aritmética fixa executada em software.
#[allow(non_snake_case)]
#[unsafe(export_name = "FX_Init")]
pub extern "C" fn fx_init() {
    FX_INITIALIZED.store(true, Ordering::Release);
}

/// Indica se FX_Init foi chamado nesta sessão do processo.
#[must_use]
pub fn fx_is_initialized() -> bool {
    FX_INITIALIZED.load(Ordering::Acquire)
}

/// Wait síncrono de DMA. Um canal ainda ativo é recusado em vez de entrar em spin.
#[allow(non_snake_case)]
#[unsafe(export_name = "MI_WaitDma")]
pub extern "C" fn mi_wait_dma(channel: u32) {
    const DMA_BASE: u32 = 0x0400_00B0;
    const DMA_CHANNEL_BYTES: u32 = 12;
    const DMA_ENABLE: u16 = 0x8000;
    if channel >= 4 {
        record_failure();
        return;
    }
    let address = DMA_BASE + channel * DMA_CHANNEL_BYTES + 10;
    let result = with_active_session_mut(|session| {
        session
            .read_u16_le(
                crate::guest_memory::GuestMemoryDomain::Arm9,
                crate::guest_memory::GuestAddress::new(address),
            )
            .is_ok_and(|control| control & DMA_ENABLE == 0)
    });
    if result != Some(true) {
        record_failure();
    }
}

/// Inicializa a interface de cartão local usada pela ROM NitroFS.
///
/// CARD_Init ocorre antes de FS_Init. Portanto, valida a presença do runtime
/// NitroFS vinculado e do responder ARM7 CARD (tag 14); não declara inicializado
/// um arquivo de save/backup que ainda não tenha sido conectado ao SaveData.
fn initialize_card_for_session(session: &GuestMemorySession) -> bool {
    let service = session.pxi_receive_service();
    let card_peer_ready = service
        .is_callback_ready(GuestMemoryDomain::Arm7, 14)
        .unwrap_or(false);
    let cartridge_runtime_bound = crate::nitro_fs_ffi::nitro_fs_api_is_bound();
    let ready = card_peer_ready && cartridge_runtime_bound;
    CARD_INITIALIZED.store(ready, Ordering::Release);
    ready
}

/// NitroSDK CARD_Init, limitado ao cartão ROM e ao peer de cartucho do host.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_Init")]
pub extern "C" fn card_init() {
    let result = with_active_session_mut(|session| initialize_card_for_session(session));
    if result != Some(true) {
        record_failure();
    }
}

/// Indica se CARD_Init concluiu para uma sessão que já tem NitroFS vinculado.
#[must_use]
pub fn card_is_initialized() -> bool {
    CARD_INITIALIZED.load(Ordering::Acquire)
}

/// Nitro CARD_IsPulledOut: a mounted host cartridge remains present for the
/// lifetime of the validated CARD/NitroFS session.
///
/// The host does not expose a physically removable DS slot. If CARD_Init could
/// not bind the selected cartridge and ARM7 peer, Platinum sees the cartridge
/// as absent; later file I/O failures are reported by NitroFS itself.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_IsPulledOut")]
pub extern "C" fn card_is_pulled_out() -> i32 {
    i32::from(!CARD_INITIALIZED.load(Ordering::Acquire))
}

/// Mantém a política de flush de cache do cartão solicitada por Platinum.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_SetCacheFlushThreshold")]
pub extern "C" fn card_set_cache_flush_threshold(minimum_size: u32, maximum_size: u32) {
    if !CARD_INITIALIZED.load(Ordering::Acquire) || maximum_size < minimum_size {
        record_failure();
        return;
    }
    CARD_CACHE_MINIMUM.store(minimum_size, Ordering::Release);
    CARD_CACHE_MAXIMUM.store(maximum_size, Ordering::Release);
}

/// Readback da política de cache do cartão.
#[must_use]
pub fn card_cache_flush_thresholds() -> (u32, u32) {
    (
        CARD_CACHE_MINIMUM.load(Ordering::Acquire),
        CARD_CACHE_MAXIMUM.load(Ordering::Acquire),
    )
}

/// Inicializa a tabela CRC-16/CCITT no heap Platinum solicitado.
#[allow(non_snake_case)]
#[unsafe(export_name = "InitCRC16Table")]
pub extern "C" fn init_crc16_table(heap_id: u32) {
    const ENTRIES: usize = 256;
    if !CRC16_TABLE.load(Ordering::Acquire).is_null() {
        record_failure();
        return;
    }
    let bytes = (ENTRIES * core::mem::size_of::<u16>()) as u32;
    let table = arkeon_ds_services::platinum_heap_ffi::Heap_Alloc(heap_id, bytes).cast::<u16>();
    if table.is_null() {
        record_failure();
        return;
    }
    // SAFETY: Heap_Alloc reservou exatamente bytes para o payload.
    let values = unsafe { core::slice::from_raw_parts_mut(table, ENTRIES) };
    for (index, entry) in values.iter_mut().enumerate() {
        let mut crc = (index as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
        *entry = crc;
    }
    if CRC16_TABLE
        .compare_exchange(
            core::ptr::null_mut(),
            table,
            Ordering::AcqRel,
            Ordering::Acquire,
        )
        .is_err()
    {
        // SAFETY: a alocação ainda não foi publicada e pertence a heap_id.
        unsafe {
            arkeon_ds_services::platinum_heap_ffi::Heap_FreeExplicit(
                heap_id,
                table.cast::<c_void>(),
            );
        }
        record_failure();
    }
}

/// Calcula CRC-16/CCITT para os chamadores Platinum.
///
/// # Safety
///
/// Quando size é maior que zero, input deve cobrir size bytes legíveis.
#[allow(non_snake_case)]
#[unsafe(export_name = "CalcCRC16Checksum")]
pub unsafe extern "C" fn calc_crc16_checksum(input: *const u8, size: u32) -> u16 {
    const ENTRIES: usize = 256;
    if size != 0 && input.is_null() {
        record_failure();
        return 0;
    }
    let table = CRC16_TABLE.load(Ordering::Acquire);
    if table.is_null() {
        record_failure();
        return 0;
    }
    let data = if size == 0 {
        &[][..]
    } else {
        // SAFETY: o chamador Nitro fornece size bytes válidos.
        unsafe { core::slice::from_raw_parts(input, size as usize) }
    };
    // SAFETY: a tabela publicada possui 256 elementos u16.
    let entries = unsafe { core::slice::from_raw_parts(table, ENTRIES) };
    let mut crc = 0xFFFF_u16;
    for byte in data {
        let index = ((crc >> 8) as u8 ^ *byte) as usize;
        crc = (crc << 8) ^ entries[index];
    }
    crc
}

/// Verifica se o FS real do cartucho está disponível após FS_Init.
#[allow(non_snake_case)]
#[unsafe(export_name = "CheckForMemoryTampering")]
pub extern "C" fn check_for_memory_tampering() {
    let available = crate::nitro_fs_ffi::fs_is_available() == 1;
    let table_size = crate::nitro_fs_ffi::fs_get_table_size();
    if !available || table_size == 0 {
        record_failure();
    }
}

/// Inicializa CTRDG: registra Slot-2 ausente e executa o dummy-init PXI.
fn initialize_ctrdg_for_session(session: &mut GuestMemorySession) -> bool {
    const CTRDG_MODULE_INFO: u32 = 0x027F_FC30;
    const CTRDG_NO_SLOT2_MODULE: u16 = 0xFFFF;

    if session
        .write_u16_le(
            GuestMemoryDomain::Arm9,
            GuestAddress::new(CTRDG_MODULE_INFO),
            CTRDG_NO_SLOT2_MODULE,
        )
        .is_err()
    {
        return false;
    }

    let before = crate::pxi_ffi::pxi_ctrdg_receive_count();
    let sent_and_consumed = session.with_pxi_c_api(GuestMemoryDomain::Arm9, || {
        if crate::pxi_ffi::pxi_send_word_by_fifo(13, 1, 0) != 0 {
            return false;
        }
        crate::pxi_ffi::service_bound_arm7_fifo_step();
        crate::pxi_ffi::pxi_ctrdg_receive_count() == before + 1
    });
    if !sent_and_consumed {
        return false;
    }

    session
        .read_u16_le(
            GuestMemoryDomain::Arm9,
            GuestAddress::new(CTRDG_MODULE_INFO),
        )
        .is_ok_and(|module_id| module_id == CTRDG_NO_SLOT2_MODULE)
}

/// NitroSDK CTRDG_Init para um host sem Slot-2.
#[allow(non_snake_case)]
#[unsafe(export_name = "CTRDG_Init")]
pub extern "C" fn ctrdg_init() {
    let result = with_active_session_mut(initialize_ctrdg_for_session);
    if result != Some(true) {
        record_failure();
    }
}

/// CTRDG_IsExistedAtInit lê o module ID no shared work do firmware ARM7.
///
/// 0xFFFF identifica explicitamente a ausência de um cartucho Slot-2.
#[allow(non_snake_case)]
#[unsafe(export_name = "CTRDG_IsExistedAtInit")]
pub extern "C" fn ctrdg_is_existed_at_init() -> i32 {
    with_active_session_mut(|session| {
        session
            .read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(0x027F_FC30))
            .is_ok_and(|module_id| module_id != 0xFFFF)
    })
    .map_or(0, i32::from)
}

/// Nitro CTRDG_IsPulledOut: the host has no Slot-2/GBA cartridge connector.
/// Because the Arkeon platform does not model a removable Slot-2 device, this
/// condition is always false (distinct from CTRDG_IsExistedAtInit, which is
/// false because no Slot-2 cartridge was present at process initialization).
#[allow(non_snake_case)]
#[unsafe(export_name = "CTRDG_IsPulledOut")]
pub extern "C" fn ctrdg_is_pulled_out() -> i32 {
    0
}

/// PM_Init valida o peer ARM7 e o estado inicial de backlight do device PM.
///
/// A consulta usa o mesmo comando de utilitário Nitro (get backlight), cujo
/// estado padrão é 0x0C: telas principal e secundária habilitadas.
fn initialize_pm_for_session(session: &GuestMemorySession) -> bool {
    let service = session.pxi_receive_service();
    let callback_ready = service
        .is_callback_ready(GuestMemoryDomain::Arm7, 8)
        .unwrap_or(false);
    if !callback_ready {
        PM_INITIALIZED.store(false, Ordering::Release);
        return false;
    }
    let response = session.with_pxi_c_api(GuestMemoryDomain::Arm9, || {
        crate::pxi_ffi::pxi_probe_pm_backlight_via_fifo()
    });
    let ready = response == Some(0x610C);
    PM_INITIALIZED.store(ready, Ordering::Release);
    ready
}

/// NitroSDK PM_Init com o responder ARM7 PM do Arkeon.
#[allow(non_snake_case)]
#[unsafe(export_name = "PM_Init")]
pub extern "C" fn pm_init() {
    let result = with_active_session_mut(|session| initialize_pm_for_session(session));
    if result != Some(true) {
        record_failure();
    }
}

/// Indica se o responder PM ARM7 passou pela validação de inicialização.
#[must_use]
pub fn pm_is_initialized() -> bool {
    PM_INITIALIZED.load(Ordering::Acquire)
}

/// Consulta o estado das duas luzes no responder PM ARM7 da sessão ativa.
#[must_use]
pub fn platinum_pm_backlight_state() -> Option<(bool, bool)> {
    crate::pxi_ffi::pxi_probe_pm_backlight_via_fifo()
        .map(|state| (state & 0x08 != 0, state & 0x04 != 0))
}

/// NitroSDK PM_GetBackLight: consulta o estado real do responder PM via PXI.
///
/// # Safety
///
/// Cada ponteiro não nulo deve apontar para um PMBackLightSwitch gravável.
#[allow(unsafe_code)]
#[allow(non_snake_case)]
#[unsafe(export_name = "PM_GetBackLight")]
pub unsafe extern "C" fn pm_get_backlight(
    top: *mut core::ffi::c_int,
    bottom: *mut core::ffi::c_int,
) -> u32 {
    let Some((top_on, bottom_on)) = platinum_pm_backlight_state() else {
        record_failure();
        return 1;
    };

    // SAFETY: o contrato C exige que os ponteiros não nulos sejam saídas válidas.
    unsafe {
        if !top.is_null() {
            top.write(core::ffi::c_int::from(top_on));
        }
        if !bottom.is_null() {
            bottom.write(core::ffi::c_int::from(bottom_on));
        }
    }
    0
}

/// NitroSDK PM_SetBackLight: aplica um comando de luz pelo responder ARM7 PXI.
///
/// Target e state usam os enums Nitro declarados em nitro/pm.h:
/// TOP/BOTTOM/ALL = 0/1/2 e OFF/ON = 0/1.
#[allow(non_snake_case)]
#[unsafe(export_name = "PM_SetBackLight")]
pub extern "C" fn pm_set_backlight(target: i32, state: i32) -> u32 {
    if !PM_INITIALIZED.load(Ordering::Acquire) {
        record_failure();
        return 1;
    }

    let utility = match (target, state) {
        (0, 0) => 7, // top off
        (0, 1) => 6, // top on
        (1, 0) => 5, // bottom off
        (1, 1) => 4, // bottom on
        (2, 0) => 9, // both off
        (2, 1) => 8, // both on
        _ => {
            record_failure();
            return 1;
        }
    };

    match crate::pxi_ffi::pxi_pm_utility_command_via_fifo(utility, 0) {
        Some(0x6100) => 0,
        _ => {
            record_failure();
            1
        }
    }
}

/// NitroSDK PM_ForceToPowerOff: envia o utilitário de desligamento ao responder
/// ARM7 e registra o pedido no estado PM da sessão. O processo host não é
/// encerrado; o estado pode ser observado pelo ciclo de vida do aplicativo.
#[allow(non_snake_case)]
#[unsafe(export_name = "PM_ForceToPowerOff")]
pub extern "C" fn pm_force_to_power_off() -> u32 {
    if !PM_INITIALIZED.load(Ordering::Acquire) {
        record_failure();
        return 1;
    }

    match crate::pxi_ffi::pxi_pm_utility_command_via_fifo(0x0E, 0) {
        Some(0x6100) => 0,
        _ => {
            record_failure();
            1
        }
    }
}

/// Backend de comunicação offline do Arkeon.
///
/// O port não cria CommManager, CommSystem, CommServerClient ou CommTool. Com
/// esses singletons ausentes, os contratos originais de Platinum consideram o
/// reset de comunicação concluído, retornam reset type zero e não indicam Wi-Fi.
/// CommSys_Update mantém o retorno TRUE esperado pelo loop principal; não há
/// filas, tarefas ou pacotes de rede a processar nesta configuração.
#[allow(non_snake_case)]
#[unsafe(export_name = "CommManager_CheckResetFinished")]
pub extern "C" fn comm_manager_check_reset_finished() -> i32 {
    1
}

/// Informa que o encerramento terminou quando não existe CommManager.
///
/// No código original, CommSys_StartShutdown só altera o estado quando há um
/// CommunicationSystem ativo; neste backend offline não há sessão a encerrar.
#[allow(non_snake_case)]
#[unsafe(export_name = "CommManager_ExitOrReset")]
pub extern "C" fn comm_manager_exit_or_reset() -> i32 {
    1
}

/// Tipo de reset da comunicação; sem CommManager o upstream retorna zero.
#[allow(non_snake_case)]
#[unsafe(export_name = "CommManager_GetResetType")]
pub extern "C" fn comm_manager_get_reset_type() -> u8 {
    0
}

/// O backend host atual não implementa Wi-Fi nem multiplayer sem fio.
#[allow(non_snake_case)]
#[unsafe(export_name = "CommManager_IsConnectedToWifi")]
pub extern "C" fn comm_manager_is_connected_to_wifi() -> i32 {
    0
}

/// Avança a atualização do frame no modo offline.
///
/// O upstream retorna TRUE mesmo com sCommunicationSystem nulo; os helpers
/// CommServerClient/CommTool também são inativos quando seus singletons faltam.
#[allow(non_snake_case)]
#[unsafe(export_name = "CommSys_Update")]
pub extern "C" fn comm_sys_update() -> i32 {
    1
}

/// Executa a sequência OS_Init e não mascara falhas das etapas dependentes de ARM7.
///
/// Bits pendentes: bit 1 CTRDG, bit 2 CARD, bit 3 PM. O bit 0 (Reset) é limpo
/// somente depois da chamada explícita a OS_InitReset.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_Init")]
pub extern "C" fn os_init() {
    let result = with_active_session_mut(|session| {
        crate::platinum_os_init::initialize_platinum_os_init_foundation(session, 128)
            .map_err(|error| error.to_string())?;
        crate::platinum_os_init::initialize_platinum_post_exception_services(session)
            .map_err(|error| error.to_string())?;

        os_init_reset();
        let mut missing_stages = 0_u32;

        if !initialize_ctrdg_for_session(session) {
            missing_stages |= 1 << 1;
            record_failure();
        }
        if !initialize_card_for_session(session) {
            missing_stages |= 1 << 2;
            record_failure();
        }
        if !initialize_pm_for_session(session) {
            missing_stages |= 1 << 3;
            record_failure();
        }

        osi_wait_vcount0();
        OS_INIT_MISSING_STAGES.store(missing_stages, Ordering::Release);
        Ok::<(), String>(())
    });

    if !matches!(result, Some(Ok(()))) {
        record_failure();
        OS_INIT_MISSING_STAGES.store(0b1111, Ordering::Release);
    }
}

/// Espera de VCount zero usada no final do OS_Init do NitroSDK.
///
/// Eidos também mantém este ponto sem espera no host: o display ainda não
/// está sendo varrido e o primeiro VBlank será produzido pelo frame pump
/// depois que NitroMain iniciar o loop principal.
#[allow(non_snake_case)]
#[unsafe(export_name = "OSi_WaitVCount0")]
pub extern "C" fn osi_wait_vcount0() {}

/// Estado host usado pelo NitroSDK OS_InitReset.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_InitReset")]
pub extern "C" fn os_init_reset() {
    RESET_PARAMETER.store(0, Ordering::Release);
}

/// NitroSDK OS_GetResetParameter: returns the reset cause retained by the host
/// boot state. A new host session starts with RESET_CLEAN (zero).
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_GetResetParameter")]
pub extern "C" fn os_get_reset_parameter() -> i32 {
    RESET_PARAMETER.load(Ordering::Acquire) as i32
}

/// Limpa os contadores host ao construir uma sessão nova.
pub fn reset_platinum_boot_api_state_for_session() {
    API_FAILURES.store(0, Ordering::Release);
    FX_INITIALIZED.store(false, Ordering::Release);
    CARD_INITIALIZED.store(false, Ordering::Release);
    PM_INITIALIZED.store(false, Ordering::Release);
    CARD_CACHE_MINIMUM.store(0, Ordering::Release);
    CARD_CACHE_MAXIMUM.store(0, Ordering::Release);
    RESET_PARAMETER.store(0, Ordering::Release);
    OS_INIT_MISSING_STAGES.store(0, Ordering::Release);
    HOST_INPUT_STATE.store(0, Ordering::Release);
    TOUCH_INITIALIZED.store(false, Ordering::Release);
    TOUCH_CALIBRATION_X0.store(0, Ordering::Release);
    TOUCH_CALIBRATION_Y0.store(0, Ordering::Release);
    TOUCH_CALIBRATION_X_DOT_SIZE.store(0, Ordering::Release);
    TOUCH_CALIBRATION_Y_DOT_SIZE.store(0, Ordering::Release);
}

/// NitroSDK PAD_DetectFold: informa se a tampa está fechada no host.
#[allow(non_snake_case)]
#[unsafe(export_name = "PAD_DetectFold")]
pub extern "C" fn pad_detect_fold() -> i32 {
    ((HOST_INPUT_STATE.load(Ordering::Acquire) >> HOST_INPUT_LID_SHIFT) & 1) as i32
}

/// NitroSDK PAD_Read: devolve a máscara DS publicada pelo backend host.
#[allow(non_snake_case)]
#[unsafe(export_name = "PAD_Read")]
pub extern "C" fn pad_read() -> u32 {
    HOST_INPUT_STATE.load(Ordering::Acquire) & HOST_INPUT_BUTTON_MASK
}

/// Informa se TP_Init original já inicializou o adaptador host.
#[must_use]
pub fn touch_adapter_is_initialized() -> bool {
    TOUCH_INITIALIZED.load(Ordering::Acquire)
}

/// NitroSDK TP_Init: inicializa o adaptador de touchscreen host.
#[allow(non_snake_case)]
#[unsafe(export_name = "TP_Init")]
pub extern "C" fn tp_init() {
    TOUCH_INITIALIZED.store(true, Ordering::Release);
}

/// O host não possui calibração persistida do touchscreen DS; Platinum aplica
/// seus próprios parâmetros de fallback quando este getter retorna FALSE.
#[allow(non_snake_case)]
#[unsafe(export_name = "TP_GetUserInfo")]
pub extern "C" fn tp_get_user_info(_parameter: *mut NitroTouchCalibration) -> i32 {
    0
}

/// NitroSDK TP_SetCalibrateParam: retém os parâmetros para diagnóstico.
///
/// A posição fornecida pelo backend já está em coordenadas lógicas calibradas.
///
/// # Safety
///
/// parameter deve apontar para uma estrutura NitroTouchCalibration legível.
#[allow(non_snake_case)]
#[unsafe(export_name = "TP_SetCalibrateParam")]
pub unsafe extern "C" fn tp_set_calibrate_param(parameter: *const NitroTouchCalibration) {
    if parameter.is_null()
        || !(parameter as usize).is_multiple_of(core::mem::align_of::<NitroTouchCalibration>())
    {
        record_failure();
        return;
    }
    // SAFETY: caller provides a readable calibration structure for this call.
    let value = unsafe { parameter.read() };
    TOUCH_CALIBRATION_X0.store(u32::from(value.x0), Ordering::Release);
    TOUCH_CALIBRATION_Y0.store(u32::from(value.y0), Ordering::Release);
    TOUCH_CALIBRATION_X_DOT_SIZE.store(u32::from(value.x_dot_size), Ordering::Release);
    TOUCH_CALIBRATION_Y_DOT_SIZE.store(u32::from(value.y_dot_size), Ordering::Release);
}

/// NitroSDK TP_RequestRawSampling: publica a última amostra e encerra a fila.
///
/// O host mantém somente o snapshot mais recente; a escrita acontece mesmo
/// quando FALSE é retornado para que o loop de polling de Platinum tenha dados.
///
/// # Safety
///
/// destination deve apontar para uma estrutura NitroTouchData alinhada e gravável.
#[allow(non_snake_case)]
#[unsafe(export_name = "TP_RequestRawSampling")]
pub unsafe extern "C" fn tp_request_raw_sampling(destination: *mut NitroTouchData) -> i32 {
    let _ = write_touch_sample(destination);
    0
}

/// NitroSDK TP_GetLatestRawPointInAuto: copia o snapshot atual do stylus.
///
/// # Safety
///
/// destination deve apontar para uma estrutura NitroTouchData alinhada e gravável.
#[allow(non_snake_case)]
#[unsafe(export_name = "TP_GetLatestRawPointInAuto")]
pub unsafe extern "C" fn tp_get_latest_raw_point_in_auto(destination: *mut NitroTouchData) {
    let _ = write_touch_sample(destination);
}

/// NitroSDK TP_GetCalibratedPoint: copia a amostra host já normalizada.
///
/// O backend SDL3 entrega coordenadas lógicas calibradas; portanto o adaptador
/// preserva os campos sem aplicar novamente a calibração analógica.
///
/// # Safety
///
/// destination deve ser gravável e source deve ser legível, ambos com alinhamento
/// e tamanho compatíveis com NitroTouchData.
#[allow(non_snake_case)]
#[unsafe(export_name = "TP_GetCalibratedPoint")]
pub unsafe extern "C" fn tp_get_calibrated_point(
    destination: *mut NitroTouchData,
    source: *const NitroTouchData,
) {
    if destination.is_null()
        || source.is_null()
        || !(destination as usize).is_multiple_of(core::mem::align_of::<NitroTouchData>())
        || !(source as usize).is_multiple_of(core::mem::align_of::<NitroTouchData>())
    {
        record_failure();
        return;
    }
    // SAFETY: caller provides valid readable/writable NitroTouchData pointers.
    let sample = unsafe { source.read() };
    // SAFETY: destination is a valid writable NitroTouchData pointer.
    unsafe { destination.write(sample) };
}

#[cfg(test)]
mod tests {
    use super::{
        bind_platinum_boot_api, card_is_pulled_out, comm_manager_check_reset_finished,
        comm_manager_exit_or_reset, comm_manager_get_reset_type, comm_manager_is_connected_to_wifi,
        comm_sys_update, ctrdg_init, ctrdg_is_existed_at_init, ctrdg_is_pulled_out, md5_digest,
        mix_entropy_word, os_get_lock_id, os_get_low_entropy_data, os_get_reset_parameter,
        os_release_lock_id, platinum_boot_api_failure_count, platinum_pm_backlight_state,
        pm_force_to_power_off, pm_get_backlight, pm_init, pm_is_initialized, pm_set_backlight,
        reset_platinum_boot_api_state_for_session, with_active_session_mut,
    };
    use crate::guest_memory::{GuestAddress, GuestMemoryDomain, GuestMemorySession};

    #[test]
    fn md5_matches_rfc_1321_known_vectors() {
        assert_eq!(
            md5_digest(b"").expect("MD5 vazio"),
            [
                0xd4, 0x1d, 0x8c, 0xd9, 0x8f, 0x00, 0xb2, 0x04, 0xe9, 0x80, 0x09, 0x98, 0xec, 0xf8,
                0x42, 0x7e
            ]
        );
        assert_eq!(
            md5_digest(b"abc").expect("MD5 abc"),
            [
                0x90, 0x01, 0x50, 0x98, 0x3c, 0xd2, 0x4f, 0xb0, 0xd6, 0x96, 0x3f, 0x7d, 0x28, 0xe1,
                0x7f, 0x72
            ]
        );
    }

    #[test]
    fn lock_id_exports_use_the_completed_shared_nitro_arm9_pool() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        session.with_pxi_c_api(GuestMemoryDomain::Arm9, || crate::pxi_ffi::pxi_init());
        session
            .initialize_os_lock_pair_with_host_peer(32)
            .expect("concluir handshake OS_InitLock antes de reservar IDs");

        let failures_before = platinum_boot_api_failure_count();
        let _boot_binding = bind_platinum_boot_api(&mut session);

        let first = os_get_lock_id();
        let second = os_get_lock_id();
        assert_eq!(first, 0x40);
        assert_eq!(second, 0x41);

        os_release_lock_id(first as u16);
        assert_eq!(os_get_lock_id(), 0x40);
        os_release_lock_id(0x40);
        os_release_lock_id(second as u16);

        assert_eq!(os_get_lock_id(), 0x40);
        let third = os_get_lock_id();
        assert_eq!(third, 0x41);
        os_release_lock_id(0x40);
        os_release_lock_id(third as u16);
        assert_eq!(platinum_boot_api_failure_count(), failures_before);
    }

    #[test]
    fn lock_id_exports_fail_closed_without_a_completed_session_handshake() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let failures_before = platinum_boot_api_failure_count();
        assert_eq!(os_get_lock_id(), arkeon_ds_services::OS_LOCK_ID_ERROR);
        os_release_lock_id(0x40);
        assert_eq!(platinum_boot_api_failure_count(), failures_before + 2);
    }

    #[test]
    fn ctrdg_init_sets_the_no_slot2_module_id_and_consumes_arm7_dummy_word() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(4096, 4096);
        session.with_pxi_c_api(GuestMemoryDomain::Arm9, || crate::pxi_ffi::pxi_init());

        let failures_before = platinum_boot_api_failure_count();
        let _boot_binding = bind_platinum_boot_api(&mut session);
        ctrdg_init();

        assert_eq!(ctrdg_is_existed_at_init(), 0);
        assert_eq!(
            with_active_session_mut(|active| {
                active
                    .read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(0x027F_FC30))
                    .expect("module info no shared work")
            }),
            Some(0xFFFF)
        );
        assert_eq!(platinum_boot_api_failure_count(), failures_before);
    }

    #[test]
    fn host_cartridge_presence_matches_the_mounted_media_contract() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        reset_platinum_boot_api_state_for_session();

        // Until CARD_Init validates the selected ROM and its ARM7 peer, the
        // game must treat the primary cartridge as absent.
        assert_eq!(card_is_pulled_out(), 1);

        // The host platform has no Slot-2/GBA connector.
        assert_eq!(ctrdg_is_pulled_out(), 0);
        assert_eq!(platinum_boot_api_failure_count(), 0);
        assert_eq!(os_get_reset_parameter(), 0);
    }

    #[test]
    fn pm_init_validates_the_arm7_backlight_utility_protocol() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        session.with_pxi_c_api(GuestMemoryDomain::Arm9, || crate::pxi_ffi::pxi_init());

        let failures_before = platinum_boot_api_failure_count();
        let _boot_binding = bind_platinum_boot_api(&mut session);
        pm_init();

        assert!(pm_is_initialized());

        let mut top = -1;
        let mut bottom = -1;
        // SAFETY: both pointers reference valid writable PMBackLightSwitch outputs.
        let result = unsafe { pm_get_backlight(&mut top, &mut bottom) };
        assert_eq!(result, 0);
        assert_eq!((top, bottom), (1, 1));
        assert_eq!(platinum_boot_api_failure_count(), failures_before);
    }

    #[test]
    fn pm_set_backlight_updates_the_arm7_session_device_over_pxi() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        session.with_pxi_c_api(GuestMemoryDomain::Arm9, || crate::pxi_ffi::pxi_init());

        let failures_before = platinum_boot_api_failure_count();
        let _boot_binding = bind_platinum_boot_api(&mut session);
        pm_init();
        assert!(pm_is_initialized());

        assert_eq!(pm_set_backlight(0, 0), 0);
        assert_eq!(platinum_pm_backlight_state(), Some((false, true)));

        assert_eq!(pm_set_backlight(1, 0), 0);
        assert_eq!(platinum_pm_backlight_state(), Some((false, false)));

        assert_eq!(pm_set_backlight(2, 1), 0);
        assert_eq!(platinum_pm_backlight_state(), Some((true, true)));
        assert_eq!(platinum_boot_api_failure_count(), failures_before);
    }

    #[test]
    fn pm_force_power_off_records_the_request_in_the_session_device() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(4096, 4096);
        session.with_pxi_c_api(GuestMemoryDomain::Arm9, || crate::pxi_ffi::pxi_init());

        let failures_before = platinum_boot_api_failure_count();
        let _boot_binding = bind_platinum_boot_api(&mut session);
        pm_init();
        assert!(pm_is_initialized());

        assert_eq!(pm_force_to_power_off(), 0);
        assert_eq!(
            with_active_session_mut(|active| active
                .pxi_receive_service()
                .pm_arm7_state()
                .powered_off),
            Some(true)
        );
        assert_eq!(platinum_boot_api_failure_count(), failures_before);
    }

    #[test]
    fn offline_communication_services_report_quiescent_state() {
        assert_eq!(comm_manager_check_reset_finished(), 1);
        assert_eq!(comm_manager_exit_or_reset(), 1);
        assert_eq!(comm_manager_get_reset_type(), 0);
        assert_eq!(comm_manager_is_connected_to_wifi(), 0);
        assert_eq!(comm_sys_update(), 1);
    }

    #[test]
    fn entropy_api_fills_eight_words() {
        let mut words = [0_u32; 8];
        // SAFETY: words is an aligned, writable array of eight u32 values.
        unsafe { os_get_low_entropy_data(words.as_mut_ptr()) };
        assert!(words.iter().any(|word| *word != 0));
        assert_ne!(mix_entropy_word(0), mix_entropy_word(0x1234_5678_9abc_def0));
    }

    #[test]
    fn host_pad_and_touch_apis_follow_the_published_ds_snapshot() {
        use super::{
            NitroTouchCalibration, NitroTouchData, pad_detect_fold, pad_read,
            publish_platinum_input_snapshot, tp_get_calibrated_point,
            tp_get_latest_raw_point_in_auto, tp_init, tp_request_raw_sampling,
            tp_set_calibrate_param,
        };

        assert!(publish_platinum_input_snapshot(
            0x0001 | 0x0080,
            false,
            true,
            120,
            64
        ));
        assert_eq!(pad_detect_fold(), 0);
        assert_eq!(pad_read(), 0x81);
        tp_init();

        let calibration = NitroTouchCalibration {
            x0: 0x02AE,
            y0: 0x058C,
            x_dot_size: 0x0E25,
            y_dot_size: 0x1208,
        };
        // SAFETY: calibration é uma estrutura alinhada e legível.
        unsafe { tp_set_calibrate_param(&calibration) };

        let mut raw = NitroTouchData::default();
        // SAFETY: raw é uma estrutura alinhada e gravável.
        assert_eq!(unsafe { tp_request_raw_sampling(&mut raw) }, 0);
        assert_eq!((raw.x, raw.y, raw.touch, raw.validity), (120, 64, 1, 0));

        let mut latest = NitroTouchData::default();
        // SAFETY: latest é uma estrutura alinhada e gravável.
        unsafe { tp_get_latest_raw_point_in_auto(&mut latest) };
        let mut calibrated = NitroTouchData::default();
        // SAFETY: calibrated é gravável e latest é legível.
        unsafe { tp_get_calibrated_point(&mut calibrated, &latest) };
        assert_eq!((calibrated.x, calibrated.y, calibrated.touch), (120, 64, 1));

        assert!(!publish_platinum_input_snapshot(0x1000, false, false, 0, 0));
        assert!(!publish_platinum_input_snapshot(0, false, true, 256, 1));
        assert!(publish_platinum_input_snapshot(0, true, false, 0, 0));
        assert_eq!(pad_detect_fold(), 1);
        assert_eq!(pad_read(), 0);
    }
}
