//! Ponte ABI C para o RTC original de Pokémon Platinum.
//!
//! O relógio é consultado pelo responder ARM7 da sessão via PXI. O adaptador
//! C mantém o cache usando o subconjunto de ciclo de vida de src/rtc.c original.

use core::ffi::{c_int, c_void};
use std::sync::atomic::{AtomicBool, Ordering};

const RTC_RESULT_SUCCESS: c_int = 0;
const RTC_RESULT_ILLEGAL_PARAMETER: c_int = 2;
const RTC_RESULT_SEND_ERROR: c_int = 3;
const RTC_RESULT_ILLEGAL_STATUS: c_int = 5;
const RTC_RESULT_FATAL_ERROR: c_int = 6;

static RTC_INITIALIZED: AtomicBool = AtomicBool::new(false);

/// Devolve o adaptador RTC host ao estado anterior a `RTC_Init`.
pub(crate) fn reset_rtc_for_machine_reset() {
    RTC_INITIALIZED.store(false, Ordering::Release);
}

/// Layout C da data Nitro. Exposto porque faz parte da assinatura ABI.
#[doc(hidden)]
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NitroRtcDate {
    /// Ano relativo a 2000.
    pub year: u32,
    /// Mês, de 1 a 12.
    pub month: u32,
    /// Dia do mês.
    pub day: u32,
    /// Dia da semana Nitro.
    pub week: c_int,
}

/// Layout C da hora Nitro. Exposto porque faz parte da assinatura ABI.
#[doc(hidden)]
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NitroRtcTime {
    /// Hora em formato de 24 horas.
    pub hour: u32,
    /// Minuto.
    pub minute: u32,
    /// Segundo.
    pub second: u32,
}

/// Tipo de callback da API RTC Nitro.
#[doc(hidden)]
pub type NitroRtcCallback = extern "C" fn(c_int, *mut c_void);

/// Inicializa a API RTC Nitro para a sessão atual.
///
/// O dispositivo ARM7 é configurado antes de PXI_InitFifo pelo runner de
/// InitSystem; esta função inicializa somente o estado da ABI ARM9.
#[unsafe(export_name = "RTC_Init")]
pub extern "C" fn rtc_init() {
    RTC_INITIALIZED.store(true, Ordering::Release);
}

/// Lê data e hora pelo serviço PXI da sessão e conclui o callback Nitro.
///
/// # Safety
///
/// date e time devem apontar para estruturas graváveis compatíveis com
/// RTCDate e RTCTime. O callback, quando presente, deve ser uma função C válida
/// durante a chamada.
#[allow(unsafe_code)]
#[unsafe(export_name = "RTC_GetDateTimeAsync")]
pub unsafe extern "C" fn rtc_get_date_time_async(
    date: *mut NitroRtcDate,
    time: *mut NitroRtcTime,
    callback: Option<NitroRtcCallback>,
    argument: *mut c_void,
) -> c_int {
    if !RTC_INITIALIZED.load(Ordering::Acquire) {
        return RTC_RESULT_ILLEGAL_STATUS;
    }
    if date.is_null() || time.is_null() || callback.is_none() {
        return RTC_RESULT_ILLEGAL_PARAMETER;
    }

    let Some(now) = crate::pxi_ffi::pxi_read_rtc_datetime_via_fifo() else {
        return RTC_RESULT_SEND_ERROR;
    };

    // O NitroSDK armazena o ano de RTC relativo a 2000, não o ano completo.
    let output_date = NitroRtcDate {
        year: u32::from(now.year - 2000),
        month: u32::from(now.month),
        day: u32::from(now.day),
        week: c_int::from(now.weekday),
    };
    let output_time = NitroRtcTime {
        hour: u32::from(now.hour),
        minute: u32::from(now.minute),
        second: u32::from(now.second),
    };

    // SAFETY: os ponteiros foram validados contra null e o contrato C exige
    // estruturas válidas e graváveis. O callback é chamado somente depois
    // de ambas as estruturas estarem completas.
    unsafe {
        date.write(output_date);
        time.write(output_time);
        callback.expect("callback validado")(RTC_RESULT_SUCCESS, argument);
    }
    RTC_RESULT_SUCCESS
}

/// Converte uma data RTC Nitro no número de dias desde 2000-01-01.
///
/// Reproduz o contrato de RTC_ConvertDateToDay do NitroSDK fixado pelo
/// repositório pret: ano relativo a 2000, leap year por year % 4 e
/// validação de faixa dos campos públicos de RTC.
///
/// # Safety
///
/// `date` deve ser nulo ou apontar para uma `RTCDate` integralmente legível.
#[allow(unsafe_code)]
#[unsafe(export_name = "RTC_ConvertDateToDay")]
pub unsafe extern "C" fn rtc_convert_date_to_day(date: *const NitroRtcDate) -> c_int {
    if date.is_null() {
        return -1;
    }

    // SAFETY: o chamador Nitro fornece uma RTCDate legível conforme ABI.
    let date = unsafe { date.read() };
    if date.year >= 100
        || !(1..=12).contains(&date.month)
        || !(1..=31).contains(&date.day)
        || !(0..7).contains(&date.week)
    {
        return -1;
    }

    const DAYS_BEFORE_MONTH: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];

    let mut day_number = date.day - 1 + DAYS_BEFORE_MONTH[(date.month - 1) as usize];
    if date.month >= 3 && date.year % 4 == 0 {
        day_number += 1;
    }
    day_number += date.year * 365 + date.year.div_ceil(4);
    day_number as c_int
}

/// Converte estruturas RTC Nitro em segundos desde 2000-01-01.
///
/// Retorna -1 para campos fora do intervalo do calendário Nitro.
///
/// # Safety
///
/// date e time devem apontar para estruturas RTCDate/RTCTime legíveis.
#[allow(unsafe_code)]
#[unsafe(export_name = "RTC_ConvertDateTimeToSecond")]
pub unsafe extern "C" fn rtc_convert_date_time_to_second(
    date: *const NitroRtcDate,
    time: *const NitroRtcTime,
) -> i64 {
    if date.is_null() || time.is_null() {
        return -1;
    }

    // SAFETY: ponteiros não nulos são fornecidos pelo chamador C conforme ABI.
    let (date, time) = unsafe { (date.read(), time.read()) };
    if date.year > 99
        || !(0..7).contains(&date.week)
        || time.hour > 23
        || time.minute > 59
        || time.second > 59
    {
        return -1;
    }

    let year = i64::from(date.year);
    let month = date.month;
    let day = date.day;
    let days_in_month = [
        31_u32,
        if (2000 + date.year).is_multiple_of(4) {
            29
        } else {
            28
        },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if !(1..=12).contains(&month) || day == 0 || day > days_in_month[(month - 1) as usize] {
        return -1;
    }

    let mut days = year * 365 + (year + 3) / 4;
    for days_before_month in days_in_month.iter().take((month - 1) as usize) {
        days += i64::from(*days_before_month);
    }
    days += i64::from(day - 1);
    let seconds =
        i64::from(time.hour) * 3_600 + i64::from(time.minute) * 60 + i64::from(time.second);
    days * 86_400 + seconds
}

/// Relatório da execução do InitRTC C original, incluindo o cache preenchido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatinumRtcInitReport {
    /// Ano relativo a 2000 armazenado na estrutura RTCDate original.
    pub year_since_2000: u32,
    /// Mês civil do relógio.
    pub month: u32,
    /// Dia civil do relógio.
    pub day: u32,
    /// Dia da semana Nitro (domingo = 0).
    pub weekday: c_int,
    /// Hora em formato de 24 horas.
    pub hour: u32,
    /// Minuto.
    pub minute: u32,
    /// Segundo.
    pub second: u32,
    /// Timestamp retornado pela função original GetTimestamp.
    pub timestamp: i64,
}

unsafe extern "C" {
    fn InitRTC();
    fn GetCurrentDateTime(date: *mut NitroRtcDate, time: *mut NitroRtcTime);
    fn GetTimestamp() -> i64;
}

/// Executa o InitRTC original de Platinum e lê o cache produzido por ele.
///
/// Requer um binding PXI ARM9 ativo e o responder RTC registrado na sessão.
/// O código C original chama RTC_Init e RTC_GetDateTimeAsync por esta ABI.
#[allow(unsafe_code)]
pub fn run_original_platinum_rtc_init() -> Result<PlatinumRtcInitReport, c_int> {
    let mut date = NitroRtcDate::default();
    let mut time = NitroRtcTime::default();

    // SAFETY: os símbolos pertencem ao objeto C original src/rtc.c; os
    // buffers locais têm layouts repr(C) idênticos aos tipos Nitro e o
    // caller mantém a sessão PXI vinculada até o retorno.
    unsafe {
        InitRTC();
        GetCurrentDateTime(&mut date, &mut time);
        let timestamp = GetTimestamp();
        if !RTC_INITIALIZED.load(Ordering::Acquire) || timestamp < 0 {
            return Err(RTC_RESULT_FATAL_ERROR);
        }
        Ok(PlatinumRtcInitReport {
            year_since_2000: date.year,
            month: date.month,
            day: date.day,
            weekday: date.week,
            hour: time.hour,
            minute: time.minute,
            second: time.second,
            timestamp,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest_memory::{GuestMemoryDomain, GuestMemorySession};
    use crate::platinum_boot_ffi::bind_platinum_boot_api;
    use arkeon_ds_services::{HostRtcClock, RtcDateTime};

    #[test]
    fn rtc_convert_date_to_day_matches_the_pinned_nitro_contract() {
        let day = |year: u32, month: u32, date: u32, week: c_int| {
            let value = NitroRtcDate {
                year,
                month,
                day: date,
                week,
            };
            // SAFETY: value is a live repr(C) RTCDate for the duration of the call.
            unsafe { rtc_convert_date_to_day(&value) }
        };

        assert_eq!(day(0, 1, 1, 6), 0);
        assert_eq!(day(0, 3, 1, 3), 60);
        assert_eq!(day(1, 3, 1, 4), 425);
        assert_eq!(day(26, 12, 7, 1), 9837);
        assert_eq!(day(100, 1, 1, 6), -1);
        assert_eq!(day(26, 0, 1, 1), -1);
        assert_eq!(day(26, 13, 1, 1), -1);
        assert_eq!(day(26, 12, 0, 1), -1);
        assert_eq!(day(26, 12, 32, 1), -1);
        assert_eq!(day(26, 12, 7, -1), -1);
        assert_eq!(day(26, 12, 7, 7), -1);

        // NitroSDK validates field ranges, not month-specific lengths.
        assert_eq!(day(26, 2, 31, 1), 9558);
    }

    #[test]
    #[allow(clippy::redundant_closure)] // C ABI exige closure Rust para FnOnce.
    fn original_platinum_init_rtc_reads_host_clock_through_session_pxi() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut session = GuestMemorySession::new(16 * 1024, 16 * 1024);
        let mut clock = HostRtcClock::new(-180).expect("offset civil válido");
        clock.set_fixed_time(RtcDateTime::new(2026, 12, 7, 12, 34, 56).expect("data RTC válida"));
        let pxi = session.pxi_receive_service();
        pxi.configure_rtc_clock(clock);
        session.with_pxi_c_api(GuestMemoryDomain::Arm9, || crate::pxi_ffi::pxi_init_fifo());

        let _boot_binding = bind_platinum_boot_api(&mut session);
        let report = run_original_platinum_rtc_init().expect("InitRTC original deve concluir");

        assert_eq!(report.year_since_2000, 26);
        assert_eq!((report.month, report.day, report.weekday), (12, 7, 1));
        assert_eq!((report.hour, report.minute, report.second), (12, 34, 56));
        assert_eq!(
            report.timestamp,
            9_837_i64 * 86_400 + 12 * 3_600 + 34 * 60 + 56
        );
    }
}
