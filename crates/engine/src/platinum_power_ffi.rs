//! Serviços de energia, reset e presença de cartucho de NitroMain no host.
//!
//! Código próprio do Arkeon. Referência funcional: Project-Holon/eidos main
//! c2624cf264163c4746adf4f370f443485cc692a9 (10/12/2026) trata dobra da tampa,
//! backlight e reset como estado de plataforma que o host controla; nenhum
//! código foi copiado.
//!
//! Contrato Platinum (`src/main.c`, `HandleConsoleFold` e `SoftReset`):
//! - `OS_ResetSystem(parâmetro)` reinicia a CPU preservando o parâmetro, que o
//!   boot seguinte lê com `OS_GetResetParameter`. No host o reinício é
//!   solicitado ao runtime (`take_platinum_reset_request`); a chamada retorna e
//!   o loop do jogo deve ser abandonado pelo chamador do runtime.
//! - `PM_GoSleepMode` suspende a CPU até um gatilho. No host a thread do jogo
//!   espera (1 ms por verificação) até a tampa abrir, o cartucho correspondente
//!   ser removido, `request_platinum_wake` ou o desligamento. O host deve
//!   publicar os snapshots de entrada de outra thread.
//! - `PM_SetBackLight` e `PM_ForceToPowerOff` usam os utilitários 4–9 e 0x0E do
//!   responder PM ARM7 pela FIFO PXI da sessão.

use core::ffi::c_int;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

static RESET_REQUESTED: AtomicBool = AtomicBool::new(false);
static RESET_REQUEST_PARAMETER: AtomicU32 = AtomicU32::new(0);
static POWER_OFF_REQUESTED: AtomicBool = AtomicBool::new(false);
static WAKE_REQUESTED: AtomicBool = AtomicBool::new(false);
static SLEEP_ENTRIES: AtomicU32 = AtomicU32::new(0);
static SLEEP_WAIT_POLLS: AtomicU32 = AtomicU32::new(0);
static LAST_SLEEP_TRIGGER: AtomicU32 = AtomicU32::new(0);
static CARD_PULLED: AtomicBool = AtomicBool::new(false);
static CTRDG_PULLED: AtomicBool = AtomicBool::new(false);

const PM_TRIGGER_COVER_OPEN: u32 = 1 << 2;
const PM_TRIGGER_CARD: u32 = 1 << 3;
const PM_TRIGGER_CARTRIDGE: u32 = 1 << 4;
const PM_RESULT_SUCCESS: u32 = 0;
const PM_RESULT_ERROR: u32 = 1;

/// NitroSDK OS_ResetSystem: registra o parâmetro e solicita o reinício.
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_ResetSystem")]
pub extern "C" fn os_reset_system(parameter: i32) {
    crate::platinum_boot_ffi::set_soft_reset_parameter(parameter as u32);
    RESET_REQUEST_PARAMETER.store(parameter as u32, Ordering::Release);
    RESET_REQUESTED.store(true, Ordering::Release);
}

/// NitroSDK OS_GetResetParameter: parâmetro do último OS_ResetSystem (0 em boot frio).
#[allow(non_snake_case)]
#[unsafe(export_name = "OS_GetResetParameter")]
pub extern "C" fn os_get_reset_parameter() -> i32 {
    crate::platinum_boot_ffi::os_reset_parameter() as i32
}

/// Consome o pedido de reinício feito por `OS_ResetSystem`, se houver.
#[must_use]
pub fn take_platinum_reset_request() -> Option<i32> {
    RESET_REQUESTED
        .swap(false, Ordering::AcqRel)
        .then(|| RESET_REQUEST_PARAMETER.load(Ordering::Acquire) as i32)
}

/// Executa um utilitário PM e converte o resultado para `PMResult`.
fn pm_utility(utility: u32) -> u32 {
    match crate::pxi_ffi::pxi_pm_utility_via_fifo(utility, 0) {
        Some(response) if response & 0xFFFF_0000 == 0x6100_0000 || response >> 8 == 0x61 => {
            PM_RESULT_SUCCESS
        }
        _ => PM_RESULT_ERROR,
    }
}

/// NitroSDK PM_SetBackLight (alvo: 0 superior, 1 inferior, 2 ambos; estado 1 liga).
#[allow(non_snake_case)]
#[unsafe(export_name = "PM_SetBackLight")]
pub extern "C" fn pm_set_backlight(target: c_int, state: c_int) -> u32 {
    let on = match state {
        0 => false,
        1 => true,
        _ => return PM_RESULT_ERROR,
    };
    let utility = match (target, on) {
        // Utilitários PM do NitroSDK: 4/5 inferior, 6/7 superior, 8/9 ambos.
        (0, true) => 6,
        (0, false) => 7,
        (1, true) => 4,
        (1, false) => 5,
        (2, true) => 8,
        (2, false) => 9,
        _ => return PM_RESULT_ERROR,
    };
    pm_utility(utility)
}

/// NitroSDK PM_GoSleepMode: espera o gatilho de despertar descrito no módulo.
#[allow(non_snake_case)]
#[unsafe(export_name = "PM_GoSleepMode")]
pub extern "C" fn pm_go_sleep_mode(trigger: u32, _logic: c_int, _key_pattern: u16) {
    SLEEP_ENTRIES.fetch_add(1, Ordering::AcqRel);
    LAST_SLEEP_TRIGGER.store(trigger, Ordering::Release);
    WAKE_REQUESTED.store(false, Ordering::Release);
    loop {
        if WAKE_REQUESTED.swap(false, Ordering::AcqRel)
            || POWER_OFF_REQUESTED.load(Ordering::Acquire)
            || (trigger & PM_TRIGGER_COVER_OPEN != 0
                && crate::platinum_boot_ffi::pad_detect_fold() == 0)
            || (trigger & PM_TRIGGER_CARD != 0 && CARD_PULLED.load(Ordering::Acquire))
            || (trigger & PM_TRIGGER_CARTRIDGE != 0 && CTRDG_PULLED.load(Ordering::Acquire))
        {
            return;
        }
        SLEEP_WAIT_POLLS.fetch_add(1, Ordering::AcqRel);
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// NitroSDK PM_ForceToPowerOff: pede o desligamento ao responder PM e ao host.
#[allow(non_snake_case)]
#[unsafe(export_name = "PM_ForceToPowerOff")]
pub extern "C" fn pm_force_to_power_off() {
    let _ = pm_utility(0x0E);
    POWER_OFF_REQUESTED.store(true, Ordering::Release);
}

/// NitroSDK CARD_IsPulledOut: o cartão DS (a ROM do usuário) foi removido.
#[allow(non_snake_case)]
#[unsafe(export_name = "CARD_IsPulledOut")]
pub extern "C" fn card_is_pulled_out() -> i32 {
    i32::from(CARD_PULLED.load(Ordering::Acquire))
}

/// NitroSDK CTRDG_IsPulledOut: o cartucho Slot-2 foi removido.
#[allow(non_snake_case)]
#[unsafe(export_name = "CTRDG_IsPulledOut")]
pub extern "C" fn ctrdg_is_pulled_out() -> i32 {
    i32::from(CTRDG_PULLED.load(Ordering::Acquire))
}

/// O host informa remoção do cartão (ROM inacessível) e do Slot-2.
pub fn publish_platinum_cartridge_removal(card_pulled: bool, slot2_pulled: bool) {
    CARD_PULLED.store(card_pulled, Ordering::Release);
    CTRDG_PULLED.store(slot2_pulled, Ordering::Release);
}

/// Acorda `PM_GoSleepMode` (botão de energia/Home do host, por exemplo).
pub fn request_platinum_wake() {
    WAKE_REQUESTED.store(true, Ordering::Release);
}

/// Houve `PM_ForceToPowerOff`: o runtime deve encerrar a sessão.
#[must_use]
pub fn platinum_power_off_requested() -> bool {
    POWER_OFF_REQUESTED.load(Ordering::Acquire)
}

/// Quantas vezes o jogo entrou em suspensão e o último gatilho pedido.
#[must_use]
pub fn platinum_sleep_diagnostics() -> (u32, u32) {
    (
        SLEEP_ENTRIES.load(Ordering::Acquire),
        LAST_SLEEP_TRIGGER.load(Ordering::Acquire),
    )
}

/// Restaura o estado de energia ao construir uma sessão nova.
pub fn reset_platinum_power_state_for_session() {
    RESET_REQUESTED.store(false, Ordering::Release);
    RESET_REQUEST_PARAMETER.store(0, Ordering::Release);
    POWER_OFF_REQUESTED.store(false, Ordering::Release);
    WAKE_REQUESTED.store(false, Ordering::Release);
    SLEEP_ENTRIES.store(0, Ordering::Release);
    SLEEP_WAIT_POLLS.store(0, Ordering::Release);
    LAST_SLEEP_TRIGGER.store(0, Ordering::Release);
    CARD_PULLED.store(false, Ordering::Release);
    CTRDG_PULLED.store(false, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_memory::{GuestMemoryDomain, GuestMemorySession};
    use crate::platinum_boot_ffi::{
        bind_platinum_boot_api, pad_detect_fold, platinum_pm_backlight_state, pm_get_backlight,
        pm_init, publish_platinum_input_snapshot,
    };
    use std::sync::{Mutex, MutexGuard};

    static LOCK: Mutex<()> = Mutex::new(());

    struct TestGuard {
        _power: MutexGuard<'static, ()>,
        _global: MutexGuard<'static, ()>,
    }

    fn guard() -> TestGuard {
        let power = LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let global = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        reset_platinum_power_state_for_session();
        TestGuard {
            _power: power,
            _global: global,
        }
    }

    #[test]
    fn reset_parameter_round_trips_and_request_is_consumed_once() {
        let _g = guard();
        crate::platinum_boot_ffi::os_init_reset();
        assert_eq!(os_get_reset_parameter(), 0);
        assert_eq!(take_platinum_reset_request(), None);

        os_reset_system(0x1234);
        assert_eq!(os_get_reset_parameter(), 0x1234);
        assert_eq!(take_platinum_reset_request(), Some(0x1234));
        assert_eq!(take_platinum_reset_request(), None);

        // O boot seguinte (OS_InitReset) preserva o parâmetro uma única vez.
        crate::platinum_boot_ffi::os_init_reset();
        assert_eq!(os_get_reset_parameter(), 0x1234);
        crate::platinum_boot_ffi::os_init_reset();
        assert_eq!(os_get_reset_parameter(), 0);
    }

    #[test]
    fn cartridge_removal_is_published_by_the_host() {
        let _g = guard();
        assert_eq!((card_is_pulled_out(), ctrdg_is_pulled_out()), (0, 0));
        publish_platinum_cartridge_removal(false, true);
        assert_eq!((card_is_pulled_out(), ctrdg_is_pulled_out()), (0, 1));
        publish_platinum_cartridge_removal(true, false);
        assert_eq!((card_is_pulled_out(), ctrdg_is_pulled_out()), (1, 0));
    }

    #[test]
    fn sleep_waits_for_the_lid_and_wakes_when_it_opens() {
        let _g = guard();
        assert!(publish_platinum_input_snapshot(0, true, false, 0, 0));
        assert_eq!(pad_detect_fold(), 1);
        let blocked_polls_before = SLEEP_WAIT_POLLS.load(Ordering::Acquire);
        let opener = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(1);
            while SLEEP_WAIT_POLLS.load(Ordering::Acquire) == blocked_polls_before {
                if std::time::Instant::now() >= deadline {
                    request_platinum_wake();
                    return false;
                }
                std::thread::yield_now();
            }
            publish_platinum_input_snapshot(0, false, false, 0, 0)
        });
        pm_go_sleep_mode(PM_TRIGGER_COVER_OPEN | PM_TRIGGER_CARD, 0, 0);
        assert!(
            opener.join().unwrap(),
            "the sleep loop must observe a closed lid before the opener publishes it"
        );
        assert_eq!(
            platinum_sleep_diagnostics(),
            (1, PM_TRIGGER_COVER_OPEN | PM_TRIGGER_CARD)
        );
    }

    #[test]
    fn sleep_wakes_on_card_removal_host_wake_and_power_off() {
        let _g = guard();
        publish_platinum_input_snapshot(0, true, false, 0, 0);

        publish_platinum_cartridge_removal(true, false);
        pm_go_sleep_mode(PM_TRIGGER_COVER_OPEN | PM_TRIGGER_CARD, 0, 0);
        publish_platinum_cartridge_removal(false, false);

        // Sem o bit CARTRIDGE a remoção do Slot-2 não acorda; o wake do host sim.
        publish_platinum_cartridge_removal(false, true);
        let waker = std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(20));
            request_platinum_wake();
        });
        pm_go_sleep_mode(PM_TRIGGER_COVER_OPEN | PM_TRIGGER_CARD, 0, 0);
        waker.join().unwrap();

        pm_force_to_power_off();
        assert!(platinum_power_off_requested());
        pm_go_sleep_mode(PM_TRIGGER_COVER_OPEN, 0, 0);
        publish_platinum_input_snapshot(0, false, false, 0, 0);
    }

    #[test]
    #[allow(clippy::redundant_closure)] // C ABI exige closure Rust para FnOnce.
    fn backlight_requests_reach_the_arm7_pm_responder() {
        let _g = guard();
        let mut session = GuestMemorySession::new(4096, 4096);
        session.with_pxi_c_api(GuestMemoryDomain::Arm9, || crate::pxi_ffi::pxi_init());
        let _binding = bind_platinum_boot_api(&mut session);
        pm_init();

        assert_eq!(platinum_pm_backlight_state(), Some((true, true)));
        assert_eq!(pm_set_backlight(2, 0), PM_RESULT_SUCCESS);
        assert_eq!(platinum_pm_backlight_state(), Some((false, false)));
        assert_eq!(pm_set_backlight(0, 1), PM_RESULT_SUCCESS);
        assert_eq!(platinum_pm_backlight_state(), Some((true, false)));
        assert_eq!(pm_set_backlight(1, 1), PM_RESULT_SUCCESS);
        let (mut top, mut bottom) = (-1, -1);
        // SAFETY: ponteiros para saídas locais graváveis.
        unsafe { pm_get_backlight(&mut top, &mut bottom) };
        assert_eq!((top, bottom), (1, 1));

        assert_eq!(pm_set_backlight(3, 1), PM_RESULT_ERROR);
        assert_eq!(pm_set_backlight(0, 2), PM_RESULT_ERROR);
    }
}
