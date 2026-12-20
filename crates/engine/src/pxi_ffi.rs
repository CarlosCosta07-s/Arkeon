//! ABI C session-aware para as chamadas de callback PXI do NitroSDK.
//!
//! Os símbolos exportados seguem os protótipos Nitro. O host liga cada chamada
//! C à sessão ativa por um guarda TLS explícito; não existe singleton global de
//! cartucho nem ponteiro cru armazenado fora da duração da sessão.

#![allow(unsafe_code)]

use core::cell::{Cell, RefCell};
use core::ffi::c_int;
use core::marker::PhantomData;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use arkeon_ds_services::TOUCH_PANEL_PXI_FIFO_TAG;
use arkeon_ds_services::pxi::{
    PxiArm7StartupPeer, PxiCReceiveCallback, PxiHandshakePeer, PxiMessage, PxiTransportError,
    run_pxi_startup_handshake,
};

use crate::guest_memory::{GuestMemoryDomain, PxiReceiveService};

#[derive(Clone)]
struct ActivePxiBinding {
    service: PxiReceiveService,
    domain: GuestMemoryDomain,
}

thread_local! {
    static ACTIVE_BINDINGS: RefCell<Vec<(u64, ActivePxiBinding)>> =
        const { RefCell::new(Vec::new()) };
    static NEXT_BINDING_ID: Cell<u64> = const { Cell::new(1) };
    static SERVICING_ARM7_FIFO: Cell<bool> = const { Cell::new(false) };
    static LAST_PM_RESPONSE: Cell<Option<u32>> = const { Cell::new(None) };
    static LAST_RTC_RESPONSE: Cell<Option<u32>> = const { Cell::new(None) };
}

/// Guarda que mantém os símbolos C de PXI ligados a uma sessão e endpoint.
///
/// O guarda não pode ser enviado a outra thread: o vínculo existe somente na
/// thread que executa o código C original. Drop remove o escopo correspondente,
/// preservando corretamente vínculos externos mesmo quando há chamadas aninhadas.
#[must_use = "mantenha o guarda vivo durante a chamada C que usa PXI"]
pub struct PxiApiBindingGuard {
    id: u64,
    _not_send_or_sync: PhantomData<Rc<()>>,
}

/// Instala o serviço PXI de uma sessão para as chamadas C feitas nesta thread.
///
/// O binding é empilhado e pode ser aninhado. Ao descartar o guarda, o binding
/// anterior volta a ser o ativo. A sessão continua sendo proprietária do estado.
pub fn bind_pxi_api(service: PxiReceiveService, domain: GuestMemoryDomain) -> PxiApiBindingGuard {
    let id = NEXT_BINDING_ID.with(|next| {
        let id = next.get();
        next.set(id.checked_add(1).unwrap_or(1));
        id
    });

    ACTIVE_BINDINGS.with(|bindings| {
        bindings
            .borrow_mut()
            .push((id, ActivePxiBinding { service, domain }));
    });

    PxiApiBindingGuard {
        id,
        _not_send_or_sync: PhantomData,
    }
}

fn active_binding() -> Option<ActivePxiBinding> {
    ACTIVE_BINDINGS.with(|bindings| bindings.borrow().last().map(|(_, binding)| binding.clone()))
}

impl Drop for PxiApiBindingGuard {
    fn drop(&mut self) {
        ACTIVE_BINDINGS.with(|bindings| {
            let mut bindings = bindings.borrow_mut();
            if let Some(index) = bindings.iter().rposition(|(id, _)| *id == self.id) {
                bindings.remove(index);
            }
        });
    }
}

static PXI_INIT_HANDSHAKE_FAILURES: AtomicU64 = AtomicU64::new(0);
static PXI_INIT_BINDING_FAILURES: AtomicU64 = AtomicU64::new(0);
static PXI_IRQ_SERVICE_FAILURES: AtomicU64 = AtomicU64::new(0);
static PXI_ARM7_SERVICE_FAILURES: AtomicU64 = AtomicU64::new(0);
static PXI_CTRDG_RECEIVED_WORDS: AtomicU64 = AtomicU64::new(0);

/// Zera os contadores PXI globais; o FIFO em si pertence à sessão ARM9.
pub(crate) fn reset_pxi_counters_for_machine_reset() {
    for counter in [
        &PXI_INIT_HANDSHAKE_FAILURES,
        &PXI_INIT_BINDING_FAILURES,
        &PXI_IRQ_SERVICE_FAILURES,
        &PXI_ARM7_SERVICE_FAILURES,
        &PXI_CTRDG_RECEIVED_WORDS,
    ] {
        counter.store(0, Ordering::Release);
    }
}

const PXI_FIFO_TAG_OS: u8 = 12;
const PXI_FIFO_TAG_CARD: u8 = 14;
const PXI_FIFO_TAG_CTRDG: u8 = 13;
const PXI_FIFO_TAG_RTC: u8 = 5;
const PXI_FIFO_TAG_PM: u8 = 8;
const OS_PXI_COMMAND_RESET: u32 = 0x10;

const PXI_FIFO_SUCCESS: c_int = 0;
const PXI_FIFO_FAIL_SEND_ERR: c_int = -1;
const PXI_FIFO_FAIL_SEND_FULL: c_int = -2;

/// Falhas observadas no handshake de inicialização PXI host.
#[must_use]
pub fn pxi_init_handshake_failure_count() -> u64 {
    PXI_INIT_HANDSHAKE_FAILURES.load(Ordering::Acquire)
}

/// Chamadas a PXI_InitFifo sem binding de sessão ARM9 válido.
///
/// Como a ABI Nitro retorna void, o host consulta esta métrica antes de
/// permitir que o bootstrap avance para a próxima etapa.
#[must_use]
pub fn pxi_init_binding_failure_count() -> u64 {
    PXI_INIT_BINDING_FAILURES.load(Ordering::Acquire)
}

/// Falhas ao drenar a FIFO pelo handler IRQ PXI.
#[must_use]
pub fn pxi_irq_service_failure_count() -> u64 {
    PXI_IRQ_SERVICE_FAILURES.load(Ordering::Acquire)
}

/// Falhas ao executar o serviço FIFO ARM7 no ponto cooperativo do scheduler.
#[must_use]
pub fn pxi_arm7_service_failure_count() -> u64 {
    PXI_ARM7_SERVICE_FAILURES.load(Ordering::Acquire)
}

/// Responder mínimo do Nitro OS no lado ARM7 (tag 12).
///
/// O SDK/Eidos indicam que o pedido RESET (0x10) é confirmado com a mesma
/// palavra; o comando de término não recebe resposta para evitar reentrada.
extern "C" fn arm7_os_receive_callback(_tag: c_int, data: u32, error: c_int) {
    if error != 0 {
        return;
    }
    let Some(binding) = active_binding() else {
        return;
    };
    let command = (data & 0x0000_7F00) >> 8;
    if command != OS_PXI_COMMAND_RESET {
        return;
    }

    let Ok(response) = PxiMessage::new(PXI_FIFO_TAG_OS, command << 8, false) else {
        return;
    };
    if binding
        .service
        .send_word(GuestMemoryDomain::Arm7, response)
        .is_err()
    {
        PXI_ARM7_SERVICE_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

/// Responder RTC mínimo do ARM7 (tag 5).
/// Executa comandos no RTC da sessão, atualiza OSSystemWork e responde pelo PXI.
extern "C" fn arm7_rtc_receive_callback(_tag: c_int, data: u32, error: c_int) {
    if error != 0 {
        return;
    }
    let Some(binding) = active_binding() else {
        return;
    };
    let command = ((data & 0x0000_7F00) >> 8) as u8;
    let Some(result) = binding.service.process_rtc_command(command) else {
        PXI_ARM7_SERVICE_FAILURES.fetch_add(1, Ordering::Relaxed);
        return;
    };
    let response_data = (u32::from(command) << 8) | u32::from(result);
    let Ok(response) = PxiMessage::new(PXI_FIFO_TAG_RTC, response_data, false) else {
        return;
    };
    if binding
        .service
        .send_word(GuestMemoryDomain::Arm7, response)
        .is_err()
    {
        PXI_ARM7_SERVICE_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

/// Responder PM do ARM7 (tag 8), com pacotes Nitro de uma a quatro palavras.
extern "C" fn arm7_pm_receive_callback(_tag: c_int, data: u32, error: c_int) {
    if error != 0 {
        return;
    }
    let Some(binding) = active_binding() else {
        return;
    };
    let replies = binding.service.process_pm_word(data);
    for response_data in replies.words() {
        let Ok(response) = PxiMessage::new(PXI_FIFO_TAG_PM, *response_data, false) else {
            PXI_ARM7_SERVICE_FAILURES.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        if binding
            .service
            .send_word(GuestMemoryDomain::Arm7, response)
            .is_err()
        {
            PXI_ARM7_SERVICE_FAILURES.fetch_add(1, Ordering::Relaxed);
            break;
        }
    }
}

/// Responder do Touch Panel ARM7 (tag 6), usando a entrada da sessão guest.
extern "C" fn arm7_touch_panel_receive_callback(_tag: c_int, data: u32, error: c_int) {
    if error != 0 {
        return;
    }
    let Some(binding) = active_binding() else {
        return;
    };
    let Some(response_data) = binding.service.process_touch_panel_word(data) else {
        return;
    };
    let Ok(response) = PxiMessage::new(TOUCH_PANEL_PXI_FIFO_TAG, response_data, false) else {
        PXI_ARM7_SERVICE_FAILURES.fetch_add(1, Ordering::Relaxed);
        return;
    };
    if binding
        .service
        .send_word(GuestMemoryDomain::Arm7, response)
        .is_err()
    {
        PXI_ARM7_SERVICE_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

/// Responder CARD mínimo do ARM7 (tag 14).
///
/// O cartão do host permanece inserido durante a sessão. O protocolo CARD
/// não recebe uma confirmação genérica para cada comando; este callback
/// consome apenas mensagens e não fabrica eventos de remoção/reset.
/// Responder CTRDG ARM7 (tag 13): Slot-2 ausente, consome o dummy-init sem resposta.
extern "C" fn arm7_ctrdg_receive_callback(_tag: c_int, _data: u32, error: c_int) {
    if error == 0 {
        PXI_CTRDG_RECEIVED_WORDS.fetch_add(1, Ordering::Relaxed);
    }
}

/// Número de palavras CTRDG válidas recebidas pelo responder ARM7 desta execução.
#[must_use]
pub fn pxi_ctrdg_receive_count() -> u64 {
    PXI_CTRDG_RECEIVED_WORDS.load(Ordering::Acquire)
}

extern "C" fn arm7_card_receive_callback(_tag: c_int, _data: u32, _error: c_int) {}

/// Executa o serviço ARM7 da sessão corrente em um ponto cooperativo.
///
/// O chamador só deve invocar esta função depois que o runtime confirmar a
/// posse do run-token. O guarda TLS impede despacho recursivo caso um callback
/// atravesse outra rotina que restaure interrupções.
/// Captura a resposta PXI ARM9 do protocolo PM.
extern "C" fn arm9_pm_receive_callback(_tag: c_int, data: u32, error: c_int) {
    if error == 0 {
        LAST_PM_RESPONSE.with(|last| last.set(Some(data)));
    }
}

extern "C" fn arm9_rtc_receive_callback(_tag: c_int, data: u32, error: c_int) {
    if error == 0 {
        LAST_RTC_RESPONSE.with(|last| last.set(Some(data)));
    }
}

fn decode_rtc_bcd(value: u32, mask: u32) -> Option<u8> {
    let packed = (value & mask) as u8;
    let ones = packed & 0x0F;
    let tens = (packed >> 4) & 0x0F;
    if ones > 9 || tens > 9 {
        return None;
    }
    Some(tens * 10 + ones)
}

/// Lê data e hora pela FIFO RTC da sessão e decodifica os registradores DS.
pub(crate) fn pxi_read_rtc_datetime_via_fifo() -> Option<arkeon_ds_services::RtcDateTime> {
    let binding = active_binding()?;
    if binding.domain != GuestMemoryDomain::Arm9
        || !binding.service.has_rtc_device()
        || !binding
            .service
            .is_callback_ready(GuestMemoryDomain::Arm7, PXI_FIFO_TAG_RTC)
            .unwrap_or(false)
    {
        return None;
    }

    if binding
        .service
        .set_c_callback(
            GuestMemoryDomain::Arm9,
            PXI_FIFO_TAG_RTC,
            Some(arm9_rtc_receive_callback),
        )
        .is_err()
    {
        return None;
    }

    LAST_RTC_RESPONSE.with(|last| last.set(None));
    if pxi_send_word_by_fifo(PXI_FIFO_TAG_RTC.into(), 0x0000_1000, 0) != PXI_FIFO_SUCCESS {
        return None;
    }
    service_bound_arm7_fifo_step();
    if binding
        .service
        .dispatch_pending(GuestMemoryDomain::Arm9)
        .is_err()
        || LAST_RTC_RESPONSE.with(Cell::get) != Some(0x0000_1000)
    {
        return None;
    }

    let mut raw_date = [0_u8; 4];
    let mut raw_time = [0_u8; 4];
    if !binding.service.read_rtc_register_bytes(0, &mut raw_date)
        || !binding.service.read_rtc_register_bytes(4, &mut raw_time)
    {
        return None;
    }

    let date = u32::from_le_bytes(raw_date);
    let time = u32::from_le_bytes(raw_time);
    let year = decode_rtc_bcd(date, 0xFF)?;
    let month = decode_rtc_bcd(date >> 8, 0x1F)?;
    let day = decode_rtc_bcd(date >> 16, 0x3F)?;
    let weekday = ((date >> 24) & 0x07) as u8;
    let hour = decode_rtc_bcd(time, 0x3F)?;
    let minute = decode_rtc_bcd(time >> 8, 0x7F)?;
    let second = decode_rtc_bcd(time >> 16, 0x7F)?;

    let date_time = arkeon_ds_services::RtcDateTime::new(
        u16::from(year) + 2000,
        month,
        day,
        hour,
        minute,
        second,
    )
    .ok()?;
    (date_time.weekday == weekday).then_some(date_time)
}

/// Executa uma consulta Nitro PM de duas palavras pela FIFO PXI bidirecional.
///
/// O pedido passa pela fila ARM9→ARM7, o responder ARM7 processa o pacote e
/// a resposta percorre a fila ARM7→ARM9 até o callback desta sessão.
pub(crate) fn pxi_probe_pm_backlight_via_fifo() -> Option<u32> {
    pxi_pm_utility_via_fifo(0x0F, 3)
}

/// Executa um utilitário Nitro PM (comando 0x61) pela FIFO PXI e devolve a
/// palavra de resposta do responder ARM7 (`0x6100 | resultado`).
///
/// Pacote de duas palavras: FIRST | 0x6100 | utilitário e LAST | parâmetro.
pub(crate) fn pxi_pm_utility_via_fifo(utility: u32, parameter: u32) -> Option<u32> {
    let binding = active_binding()?;
    if binding.domain != GuestMemoryDomain::Arm9
        || !binding
            .service
            .is_callback_ready(GuestMemoryDomain::Arm7, PXI_FIFO_TAG_PM)
            .unwrap_or(false)
    {
        return None;
    }

    if binding
        .service
        .set_c_callback(
            GuestMemoryDomain::Arm9,
            PXI_FIFO_TAG_PM,
            Some(arm9_pm_receive_callback),
        )
        .is_err()
    {
        return None;
    }

    LAST_PM_RESPONSE.with(|last| last.set(None));

    // Nitro PM packet: FIRST | command 0x6100 | utility.
    if pxi_send_word_by_fifo(PXI_FIFO_TAG_PM.into(), 0x0200_6100 | (utility & 0xFF), 0)
        != PXI_FIFO_SUCCESS
    {
        return None;
    }
    service_bound_arm7_fifo_step();

    // Nitro PM packet: LAST | parameter.
    if pxi_send_word_by_fifo(
        PXI_FIFO_TAG_PM.into(),
        0x0101_0000 | (parameter & 0xFFFF),
        0,
    ) != PXI_FIFO_SUCCESS
    {
        return None;
    }
    service_bound_arm7_fifo_step();

    if binding
        .service
        .dispatch_pending(GuestMemoryDomain::Arm9)
        .is_err()
    {
        return None;
    }

    LAST_PM_RESPONSE.with(Cell::get)
}

pub(crate) fn service_bound_arm7_fifo_step() {
    let Some(binding) = active_binding() else {
        return;
    };
    if binding.domain != GuestMemoryDomain::Arm9 {
        return;
    }

    let already_servicing = SERVICING_ARM7_FIFO.with(|active| active.replace(true));
    if already_servicing {
        return;
    }

    struct ServiceGuard;
    impl Drop for ServiceGuard {
        fn drop(&mut self) {
            SERVICING_ARM7_FIFO.with(|active| active.set(false));
        }
    }
    let _service_guard = ServiceGuard;

    if binding
        .service
        .dispatch_pending(GuestMemoryDomain::Arm7)
        .is_err()
    {
        PXI_ARM7_SERVICE_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

/// Entrada NitroSDK de alto nível. Mantém PXI_Init separado do shim
/// PXI_InitFifo que precisa coordenar o handshake com o peer ARM7 host.
#[unsafe(export_name = "PXI_Init")]
pub extern "C" fn pxi_init() {
    pxi_init_fifo();
}

/// NitroSDK PXI_InitFifo: inicializa a vista ARM9 uma única vez.
///
/// O peer ARM7 host executa o handshake IPCSYNC 8→0 e registra somente os
/// responders mínimos já implementados para OS (12), PM (8), Touch Panel (6),
/// CARD (14), CTRDG (13) e RTC (5, quando configurado). Ele não executa firmware ARM7 completo. O chamador deve manter o binding da
/// sessão vivo durante o código nativo e o despacho IRQ.
#[unsafe(export_name = "PXI_InitFifo")]
pub extern "C" fn pxi_init_fifo() {
    let Some(binding) = active_binding() else {
        PXI_INIT_BINDING_FAILURES.fetch_add(1, Ordering::Relaxed);
        return;
    };
    if binding.domain != GuestMemoryDomain::Arm9 {
        PXI_INIT_BINDING_FAILURES.fetch_add(1, Ordering::Relaxed);
        return;
    }

    let interrupt_state = crate::os_irq_ffi::OS_DisableInterrupts();
    if binding.service.initialize_endpoint(GuestMemoryDomain::Arm9) {
        // O host prepara a vista do peer para que a FIFO bidirecional tenha
        // os dois endpoints habilitados; isso não inicia firmware ARM7.
        binding.service.initialize_endpoint(GuestMemoryDomain::Arm7);
        if binding
            .service
            .set_c_callback(
                GuestMemoryDomain::Arm7,
                PXI_FIFO_TAG_OS,
                Some(arm7_os_receive_callback),
            )
            .is_err()
        {
            PXI_ARM7_SERVICE_FAILURES.fetch_add(1, Ordering::Relaxed);
        }

        if binding
            .service
            .set_c_callback(
                GuestMemoryDomain::Arm7,
                PXI_FIFO_TAG_PM,
                Some(arm7_pm_receive_callback),
            )
            .is_err()
        {
            PXI_ARM7_SERVICE_FAILURES.fetch_add(1, Ordering::Relaxed);
        }

        if binding.service.has_rtc_device()
            && binding
                .service
                .set_c_callback(
                    GuestMemoryDomain::Arm7,
                    PXI_FIFO_TAG_RTC,
                    Some(arm7_rtc_receive_callback),
                )
                .is_err()
        {
            PXI_ARM7_SERVICE_FAILURES.fetch_add(1, Ordering::Relaxed);
        }
        if binding
            .service
            .set_c_callback(
                GuestMemoryDomain::Arm7,
                TOUCH_PANEL_PXI_FIFO_TAG,
                Some(arm7_touch_panel_receive_callback),
            )
            .is_err()
        {
            PXI_ARM7_SERVICE_FAILURES.fetch_add(1, Ordering::Relaxed);
        }

        if binding
            .service
            .set_c_callback(
                GuestMemoryDomain::Arm7,
                PXI_FIFO_TAG_CARD,
                Some(arm7_card_receive_callback),
            )
            .is_err()
        {
            PXI_ARM7_SERVICE_FAILURES.fetch_add(1, Ordering::Relaxed);
        }

        if binding
            .service
            .set_c_callback(
                GuestMemoryDomain::Arm7,
                PXI_FIFO_TAG_CTRDG,
                Some(arm7_ctrdg_receive_callback),
            )
            .is_err()
        {
            PXI_ARM7_SERVICE_FAILURES.fetch_add(1, Ordering::Relaxed);
        }

        let _ = crate::os_irq_ffi::OS_ResetRequestIrqMask(crate::os_irq_ffi::OS_IE_FIFO_RECV);
        crate::os_irq_ffi::OS_SetIrqFunction(
            crate::os_irq_ffi::OS_IE_FIFO_RECV,
            Some(pxi_handler_recv_fifo_not_empty),
        );
        let _ = crate::os_irq_ffi::OS_EnableIrqMask(crate::os_irq_ffi::OS_IE_FIFO_RECV);

        let mut peer = PxiArm7StartupPeer::new(binding.service.ipc_sync_link());
        if run_pxi_startup_handshake(&mut peer, 1).is_ok() {
            // A última escrita zero encerra o lado ARM7 do protocolo.
            peer.step();
        } else {
            PXI_INIT_HANDSHAKE_FAILURES.fetch_add(1, Ordering::Relaxed);
        }
    }
    let _ = crate::os_irq_ffi::OS_RestoreInterrupts(interrupt_state);
}

/// NitroSDK PXI_SendWordByFifo: envia uma mensagem de 32 bits sem bloquear.
///
/// O contrato reconhece ERR antes da seção crítica; depois verifica SEND_FULL
/// sob interrupções desabilitadas e só então publica a palavra. Entradas fora
/// dos campos de tag/dados falham de forma fechada.
#[unsafe(export_name = "PXI_SendWordByFifo")]
pub extern "C" fn pxi_send_word_by_fifo(fifotag: c_int, data: u32, err: c_int) -> c_int {
    let Some(binding) = active_binding() else {
        return PXI_FIFO_FAIL_SEND_ERR;
    };
    let Ok(tag) = u8::try_from(fifotag) else {
        return PXI_FIFO_FAIL_SEND_ERR;
    };
    let Ok(message) = PxiMessage::new(tag, data, (err & 1) != 0) else {
        return PXI_FIFO_FAIL_SEND_ERR;
    };

    if binding.service.acknowledge_send_error(binding.domain) {
        return PXI_FIFO_FAIL_SEND_ERR;
    }

    let interrupt_state = crate::os_irq_ffi::OS_DisableInterrupts();
    let status = match binding.service.send_word(binding.domain, message) {
        Ok(()) => PXI_FIFO_SUCCESS,
        Err(PxiTransportError::Full) => PXI_FIFO_FAIL_SEND_FULL,
        Err(_) => PXI_FIFO_FAIL_SEND_ERR,
    };
    let _ = crate::os_irq_ffi::OS_RestoreInterrupts(interrupt_state);
    status
}

/// Handler host para PXIi_HandlerRecvFifoNotEmpty.
///
/// É chamado pelo dispatcher OS na fronteira IRQ18, nunca pela escrita MMIO.
/// O serviço copia cada function pointer e libera seus locks antes de chamar C.
#[unsafe(export_name = "PXIi_HandlerRecvFifoNotEmpty")]
pub extern "C" fn pxi_handler_recv_fifo_not_empty() {
    if let Some(binding) = active_binding()
        && binding.service.dispatch_pending(binding.domain).is_err()
    {
        PXI_IRQ_SERVICE_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

/// NitroSDK: PXI_SetFifoRecvCallback(int fifotag, PXIFifoCallback callback).
///
/// A tabela de callbacks e o bit correspondente de OSSystemWork são
/// atualizados no mesmo serviço PXI pertencente à sessão ativa. Sem binding
/// ativo ou com uma tag inválida, a chamada é ignorada com segurança.
#[unsafe(export_name = "PXI_SetFifoRecvCallback")]
pub extern "C" fn pxi_set_fifo_recv_callback(
    fifotag: c_int,
    callback: Option<PxiCReceiveCallback>,
) {
    let Ok(tag) = u8::try_from(fifotag) else {
        return;
    };
    let Some(binding) = active_binding() else {
        return;
    };

    let _ = binding
        .service
        .set_c_callback(binding.domain, tag, callback);
}

/// NitroSDK: BOOL PXI_IsCallbackReady(int fifotag, PXIProc proc).
///
/// Os valores proc seguem o enum NitroSDK: ARM9 = 0 e ARM7 = 1. Retorna
/// FALSE para tags/processadores inválidos ou quando não há sessão vinculada.
#[unsafe(export_name = "PXI_IsCallbackReady")]
pub extern "C" fn pxi_is_callback_ready(fifotag: c_int, proc: c_int) -> c_int {
    let Ok(tag) = u8::try_from(fifotag) else {
        return 0;
    };
    let domain = match proc {
        0 => GuestMemoryDomain::Arm9,
        1 => GuestMemoryDomain::Arm7,
        _ => return 0,
    };
    let Some(binding) = active_binding() else {
        return 0;
    };

    c_int::from(
        binding
            .service
            .is_callback_ready(domain, tag)
            .unwrap_or(false),
    )
}

#[cfg(test)]
mod tests {
    use super::{bind_pxi_api, pxi_init_fifo, pxi_is_callback_ready, pxi_set_fifo_recv_callback};
    use crate::guest_memory::{GuestMemoryDomain, GuestMemorySession};
    use arkeon_ds_services::{DsInputState, DsTouchPoint, PxiMessage};
    use core::ffi::c_int;
    use std::sync::atomic::{AtomicU32, Ordering};

    static TOUCH_PANEL_RESPONSE: AtomicU32 = AtomicU32::new(u32::MAX);

    extern "C" fn receive_touch_panel_response(_tag: c_int, data: u32, error: c_int) {
        if error == 0 {
            TOUCH_PANEL_RESPONSE.store(data, Ordering::Release);
        }
    }

    extern "C" fn receive_noop(_tag: c_int, _data: u32, _error: c_int) {}

    #[test]
    fn ctrdg_dummy_init_is_consumed_by_the_arm7_peer_without_a_reply() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let session = GuestMemorySession::new(4096, 4096);
        let service = session.pxi_receive_service();
        let _binding = bind_pxi_api(service.clone(), GuestMemoryDomain::Arm9);
        pxi_init_fifo();

        assert_eq!(pxi_is_callback_ready(13, 1), 1);
        let before = super::pxi_ctrdg_receive_count();
        assert_eq!(super::pxi_send_word_by_fifo(13, 1, 0), 0);
        super::service_bound_arm7_fifo_step();
        assert_eq!(super::pxi_ctrdg_receive_count(), before + 1);
        assert!(
            service
                .dispatch_pending(GuestMemoryDomain::Arm9)
                .expect("sem resposta do Slot-2")
                .is_empty()
        );
    }

    #[test]
    fn c_callback_abi_updates_the_bound_sessions_shared_checker() {
        let session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_pxi_api(session.pxi_receive_service(), GuestMemoryDomain::Arm9);

        pxi_set_fifo_recv_callback(13, Some(receive_noop));

        assert_eq!(pxi_is_callback_ready(13, 0), 1);
        assert_eq!(pxi_is_callback_ready(13, 1), 0);
        assert_eq!(
            session.pxi_callback_ready_mask(GuestMemoryDomain::Arm9),
            1 << 13
        );

        pxi_set_fifo_recv_callback(13, None);

        assert_eq!(pxi_is_callback_ready(13, 0), 0);
        assert_eq!(session.pxi_callback_ready_mask(GuestMemoryDomain::Arm9), 0);
    }

    #[test]
    fn pxi_touch_panel_sampling_updates_the_session_adc_and_returns_nitro_response() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let session = GuestMemorySession::new(4096, 4096);
        session
            .set_input_state(DsInputState {
                touch: Some(DsTouchPoint::new(32, 32).unwrap()),
                ..DsInputState::released()
            })
            .unwrap();
        session.publish_input_frame();
        assert_eq!(session.input_snapshot().touch_sample, 0);

        let service = session.pxi_receive_service();
        let _binding = bind_pxi_api(service.clone(), GuestMemoryDomain::Arm9);
        TOUCH_PANEL_RESPONSE.store(u32::MAX, Ordering::Release);
        pxi_init_fifo();

        assert_eq!(pxi_is_callback_ready(6, 1), 1);
        pxi_set_fifo_recv_callback(6, Some(receive_touch_panel_response));
        service
            .send_word(
                GuestMemoryDomain::Arm9,
                PxiMessage::new(6, 0x0300_0000, false).unwrap(),
            )
            .expect("ARM9 envia pedido TP_SAMPLING ao peer ARM7");
        service
            .dispatch_pending(GuestMemoryDomain::Arm7)
            .expect("ARM7 processa o pedido do Touch Panel");
        service
            .dispatch_pending(GuestMemoryDomain::Arm9)
            .expect("ARM9 recebe a resposta do Touch Panel");

        assert_eq!(session.input_snapshot().touch_sample, 0x0132_9287);
        assert_eq!(TOUCH_PANEL_RESPONSE.load(Ordering::Acquire), 0x0300_0000);
    }

    #[test]
    fn nested_bindings_restore_the_previous_game_session() {
        let outer = GuestMemorySession::new(4096, 4096);
        let inner = GuestMemorySession::new(4096, 4096);
        let _outer_binding = bind_pxi_api(outer.pxi_receive_service(), GuestMemoryDomain::Arm9);

        pxi_set_fifo_recv_callback(7, Some(receive_noop));
        assert_eq!(pxi_is_callback_ready(7, 0), 1);

        {
            let _inner_binding = bind_pxi_api(inner.pxi_receive_service(), GuestMemoryDomain::Arm9);
            assert_eq!(pxi_is_callback_ready(7, 0), 0);
            pxi_set_fifo_recv_callback(8, Some(receive_noop));
            assert_eq!(pxi_is_callback_ready(8, 0), 1);
        }

        assert_eq!(pxi_is_callback_ready(7, 0), 1);
        assert_eq!(pxi_is_callback_ready(8, 0), 0);
        assert_eq!(
            outer.pxi_callback_ready_mask(GuestMemoryDomain::Arm9),
            1 << 7
        );
        assert_eq!(
            inner.pxi_callback_ready_mask(GuestMemoryDomain::Arm9),
            1 << 8
        );
    }

    #[test]
    fn invalid_tags_and_processor_ids_fail_closed() {
        let session = GuestMemorySession::new(4096, 4096);
        let _binding = bind_pxi_api(session.pxi_receive_service(), GuestMemoryDomain::Arm9);

        pxi_set_fifo_recv_callback(-1, Some(receive_noop));
        pxi_set_fifo_recv_callback(32, Some(receive_noop));

        assert_eq!(pxi_is_callback_ready(-1, 0), 0);
        assert_eq!(pxi_is_callback_ready(32, 0), 0);
        assert_eq!(pxi_is_callback_ready(13, 2), 0);
        assert_eq!(session.pxi_callback_ready_mask(GuestMemoryDomain::Arm9), 0);
    }

    #[test]
    fn calls_without_an_active_session_do_not_retain_or_share_callbacks() {
        pxi_set_fifo_recv_callback(5, Some(receive_noop));
        assert_eq!(pxi_is_callback_ready(5, 0), 0);
    }
}
