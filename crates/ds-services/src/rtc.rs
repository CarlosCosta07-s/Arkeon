//! Relógio civil hospedeiro e codificação dos registradores RTC do Nintendo DS.
//!
//! O serviço é independente do loop de frames: relógios monotônicos medem
//! duração e cadência; o RTC fornece data/hora civil para sistemas do jogo.
//! O adaptador da plataforma informa o deslocamento UTC local atual, inclusive
//! após mudanças de horário de verão.
//!
//! A API modela o intervalo de datas do RTC do DS (2000–2099), calcula o dia
//! da semana e oferece as codificações usadas pelo caminho RTC/TV de Platinum.
//! Não implementa PXI, interrupções ARM7 nem o bootstrap do jogo.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::time::{SystemTime, UNIX_EPOCH};

/// Primeiro ano representável pelo RTC do Nintendo DS.
pub const RTC_MIN_YEAR: u16 = 2000;
/// Último ano representável pelo RTC do Nintendo DS.
pub const RTC_MAX_YEAR: u16 = 2099;
/// Maior deslocamento UTC local aceito, em minutos.
pub const RTC_MAX_UTC_OFFSET_MINUTES: i16 = 14 * 60;
const SECONDS_PER_DAY: i64 = 86_400;
const UNIX_SECONDS_AT_2000: i64 = 946_684_800;
const UNIX_SECONDS_AT_2100: i64 = 4_102_444_800;

/// Erros de validação e leitura do relógio civil.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RtcError {
    /// Deslocamento UTC fora do intervalo civil aceito de -14:00 a +14:00.
    InvalidUtcOffset(i16),
    /// O relógio do sistema retornou um instante anterior à época Unix.
    SystemClockBeforeUnixEpoch,
    /// O instante fornecido não pode ser representado em segundos assinados.
    UnixTimestampOutOfRange,
    /// A data ficou fora do intervalo RTC de 2000 a 2099.
    YearOutOfRange(i64),
    /// Mês inválido; o intervalo aceito é 1 a 12.
    InvalidMonth(u8),
    /// Dia inválido para o mês e ano informados.
    InvalidDay {
        /// Ano civil completo.
        year: u16,
        /// Mês civil.
        month: u8,
        /// Dia civil recebido.
        day: u8,
    },
    /// Hora inválida; o intervalo aceito é 0 a 23.
    InvalidHour(u8),
    /// Minuto inválido; o intervalo aceito é 0 a 59.
    InvalidMinute(u8),
    /// Segundo inválido; o intervalo aceito é 0 a 59.
    InvalidSecond(u8),
}

impl Display for RtcError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUtcOffset(value) => {
                write!(
                    formatter,
                    "deslocamento UTC local inválido: {value} minutos"
                )
            }
            Self::SystemClockBeforeUnixEpoch => {
                formatter.write_str("relógio do sistema anterior à época Unix")
            }
            Self::UnixTimestampOutOfRange => {
                formatter.write_str("timestamp Unix fora do intervalo representável")
            }
            Self::YearOutOfRange(year) => {
                write!(formatter, "ano {year} fora do intervalo RTC 2000–2099")
            }
            Self::InvalidMonth(month) => write!(formatter, "mês RTC inválido: {month}"),
            Self::InvalidDay { year, month, day } => {
                write!(
                    formatter,
                    "data RTC inválida: {year:04}-{month:02}-{day:02}"
                )
            }
            Self::InvalidHour(hour) => write!(formatter, "hora RTC inválida: {hour}"),
            Self::InvalidMinute(minute) => write!(formatter, "minuto RTC inválido: {minute}"),
            Self::InvalidSecond(second) => write!(formatter, "segundo RTC inválido: {second}"),
        }
    }
}

impl Error for RtcError {}

/// Data e hora civil validadas no intervalo do RTC do Nintendo DS.
///
/// O dia da semana segue a convenção RTC/NitroSDK: domingo = 0 e sábado = 6.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RtcDateTime {
    /// Ano civil completo, entre 2000 e 2099.
    pub year: u16,
    /// Mês civil, entre 1 e 12.
    pub month: u8,
    /// Dia do mês.
    pub day: u8,
    /// Dia da semana; domingo = 0.
    pub weekday: u8,
    /// Hora em formato de 24 horas.
    pub hour: u8,
    /// Minuto.
    pub minute: u8,
    /// Segundo.
    pub second: u8,
}

impl RtcDateTime {
    /// Constrói uma data civil e calcula seu dia da semana.
    pub fn new(
        year: u16,
        month: u8,
        day: u8,
        hour: u8,
        minute: u8,
        second: u8,
    ) -> Result<Self, RtcError> {
        if !(RTC_MIN_YEAR..=RTC_MAX_YEAR).contains(&year) {
            return Err(RtcError::YearOutOfRange(i64::from(year)));
        }
        if !(1..=12).contains(&month) {
            return Err(RtcError::InvalidMonth(month));
        }
        let maximum_day = days_in_month(year, month);
        if day == 0 || day > maximum_day {
            return Err(RtcError::InvalidDay { year, month, day });
        }
        if hour > 23 {
            return Err(RtcError::InvalidHour(hour));
        }
        if minute > 59 {
            return Err(RtcError::InvalidMinute(minute));
        }
        if second > 59 {
            return Err(RtcError::InvalidSecond(second));
        }

        let days = days_since_unix_epoch(year, month, day);
        let weekday = (days + 4).rem_euclid(7) as u8;
        Ok(Self {
            year,
            month,
            day,
            weekday,
            hour,
            minute,
            second,
        })
    }

    /// Codifica a data no formato de Date_Encode usado pelo registro TV Records.
    ///
    /// Os bits 24–31 contêm o ano relativo a 2000; 16–23, o mês; 8–15, o dia;
    /// e os bits baixos, o dia da semana.
    #[must_use]
    pub const fn tv_record_timestamp(self) -> u32 {
        (((self.year - RTC_MIN_YEAR) as u32) << 24)
            | ((self.month as u32) << 16)
            | ((self.day as u32) << 8)
            | self.weekday as u32
    }

    /// Codifica o registrador de data RTC em BCD e na ordem do Nintendo DS.
    #[must_use]
    pub const fn raw_date_register(self) -> u32 {
        bcd((self.year - RTC_MIN_YEAR) as u8) as u32
            | ((bcd(self.month) as u32) << 8)
            | ((bcd(self.day) as u32) << 16)
            | ((self.weekday as u32) << 24)
    }

    /// Codifica o registrador de hora RTC em BCD e no formato de 24 horas.
    ///
    /// O bit PM acompanha horas iguais ou posteriores a 12, conforme o modo
    /// de 24 horas configurado pelo SDK do Nintendo DS.
    #[must_use]
    pub const fn raw_time_register(self) -> u32 {
        (bcd(self.hour) as u32)
            | (if self.hour >= 12 { 0x40 } else { 0 })
            | ((bcd(self.minute) as u32) << 8)
            | ((bcd(self.second) as u32) << 16)
    }
}

/// Relógio civil que combina o relógio do host com o deslocamento UTC local.
///
/// O offset é fornecido pelo adaptador da plataforma e deve ser atualizado
/// quando o fuso efetivo mudar, por exemplo numa transição de horário de verão.
/// Um instante fixo opcional permite testes e diagnósticos reproduzíveis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostRtcClock {
    local_utc_offset_minutes: i16,
    fixed_time: Option<RtcDateTime>,
}

impl HostRtcClock {
    /// Cria um relógio com o deslocamento UTC local atual informado pela plataforma.
    pub fn new(local_utc_offset_minutes: i16) -> Result<Self, RtcError> {
        validate_utc_offset(local_utc_offset_minutes)?;
        Ok(Self {
            local_utc_offset_minutes,
            fixed_time: None,
        })
    }

    /// Retorna o deslocamento UTC local aplicado nas leituras.
    #[must_use]
    pub const fn local_utc_offset_minutes(&self) -> i16 {
        self.local_utc_offset_minutes
    }

    /// Atualiza o deslocamento UTC local após uma mudança de fuso/horário de verão.
    pub fn set_local_utc_offset_minutes(&mut self, offset_minutes: i16) -> Result<(), RtcError> {
        validate_utc_offset(offset_minutes)?;
        self.local_utc_offset_minutes = offset_minutes;
        Ok(())
    }

    /// Congela as leituras em uma data validada, útil para testes de gameplay.
    pub fn set_fixed_time(&mut self, date_time: RtcDateTime) {
        self.fixed_time = Some(date_time);
    }

    /// Remove a data fixa e volta a consultar o relógio civil do host.
    pub fn clear_fixed_time(&mut self) {
        self.fixed_time = None;
    }

    /// Informa se o relógio está usando uma data fixa.
    #[must_use]
    pub const fn is_fixed(&self) -> bool {
        self.fixed_time.is_some()
    }

    /// Lê a data fixa ou amostra o relógio do sistema.
    pub fn now(&self) -> Result<RtcDateTime, RtcError> {
        if let Some(fixed_time) = self.fixed_time {
            return Ok(fixed_time);
        }

        let elapsed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| RtcError::SystemClockBeforeUnixEpoch)?;
        let unix_seconds =
            i64::try_from(elapsed.as_secs()).map_err(|_| RtcError::UnixTimestampOutOfRange)?;
        self.read_unix_seconds(unix_seconds)
    }

    /// Converte um instante Unix em hora civil local usando o offset configurado.
    ///
    /// Este método não consulta nem altera o relógio real, permitindo testes
    /// determinísticos de virada de dia, mês, ano e horário de verão.
    pub fn read_unix_seconds(&self, unix_seconds: i64) -> Result<RtcDateTime, RtcError> {
        let offset_seconds = i64::from(self.local_utc_offset_minutes) * 60;
        let local_seconds = unix_seconds
            .checked_add(offset_seconds)
            .ok_or(RtcError::UnixTimestampOutOfRange)?;

        if !(UNIX_SECONDS_AT_2000..UNIX_SECONDS_AT_2100).contains(&local_seconds) {
            let approximate_year = if local_seconds < UNIX_SECONDS_AT_2000 {
                1999
            } else {
                2100
            };
            return Err(RtcError::YearOutOfRange(approximate_year));
        }

        let days_since_2000 = (local_seconds - UNIX_SECONDS_AT_2000) / SECONDS_PER_DAY;
        let seconds_in_day = (local_seconds - UNIX_SECONDS_AT_2000) % SECONDS_PER_DAY;
        let mut remaining_days = days_since_2000;
        let mut year = RTC_MIN_YEAR;
        while remaining_days >= i64::from(days_in_year(year)) {
            remaining_days -= i64::from(days_in_year(year));
            year += 1;
        }

        let mut month = 1_u8;
        while remaining_days >= i64::from(days_in_month(year, month)) {
            remaining_days -= i64::from(days_in_month(year, month));
            month += 1;
        }
        let day = remaining_days as u8 + 1;
        let hour = (seconds_in_day / 3_600) as u8;
        let minute = ((seconds_in_day % 3_600) / 60) as u8;
        let second = (seconds_in_day % 60) as u8;

        RtcDateTime::new(year, month, day, hour, minute, second)
    }
}

const fn validate_utc_offset(offset_minutes: i16) -> Result<(), RtcError> {
    if offset_minutes < -RTC_MAX_UTC_OFFSET_MINUTES || offset_minutes > RTC_MAX_UTC_OFFSET_MINUTES {
        Err(RtcError::InvalidUtcOffset(offset_minutes))
    } else {
        Ok(())
    }
}

const fn is_leap_year(year: u16) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

const fn days_in_year(year: u16) -> u16 {
    if is_leap_year(year) { 366 } else { 365 }
}

const fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn days_since_unix_epoch(year: u16, month: u8, day: u8) -> i64 {
    let mut days = 0_i64;
    for previous_year in 1970..year {
        days += i64::from(days_in_year(previous_year));
    }
    for previous_month in 1..month {
        days += i64::from(days_in_month(year, previous_month));
    }
    days + i64::from(day) - 1
}

const fn bcd(value: u8) -> u8 {
    ((value / 10) << 4) | (value % 10)
}

#[cfg(test)]
mod tests {
    use super::{HostRtcClock, RtcDateTime, RtcError};

    #[test]
    fn leap_day_has_the_expected_weekday_and_tv_timestamp() {
        let date_time = RtcDateTime::new(2024, 2, 29, 12, 34, 56).unwrap();

        assert_eq!(date_time.weekday, 4);
        assert_eq!(date_time.tv_record_timestamp(), 0x1802_1D04);
    }

    #[test]
    fn raw_registers_match_the_ds_bcd_layout() {
        let date_time = RtcDateTime::new(2024, 2, 29, 23, 5, 9).unwrap();

        assert_eq!(date_time.raw_date_register(), 0x0429_0224);
        assert_eq!(date_time.raw_time_register(), 0x0009_0563);
    }

    #[test]
    fn local_offset_can_cross_year_boundary() {
        let clock = HostRtcClock::new(-120).unwrap();
        let date_time = clock.read_unix_seconds(1_735_695_000).unwrap();

        assert_eq!(
            date_time,
            RtcDateTime::new(2024, 12, 31, 23, 30, 0).unwrap()
        );
    }

    #[test]
    fn invalid_calendar_values_are_rejected() {
        assert!(matches!(
            RtcDateTime::new(2023, 2, 29, 0, 0, 0),
            Err(RtcError::InvalidDay { .. })
        ));
        assert!(matches!(
            HostRtcClock::new(841),
            Err(RtcError::InvalidUtcOffset(841))
        ));
    }

    #[test]
    fn fixed_time_is_used_until_cleared() {
        let mut clock = HostRtcClock::new(0).unwrap();
        let fixed = RtcDateTime::new(2026, 12, 4, 8, 15, 0).unwrap();

        clock.set_fixed_time(fixed);
        assert!(clock.is_fixed());
        assert_eq!(clock.now().unwrap(), fixed);

        clock.clear_fixed_time();
        assert!(!clock.is_fixed());
    }

    #[test]
    fn unix_time_outside_the_ds_rtc_range_is_rejected() {
        let clock = HostRtcClock::new(0).unwrap();

        assert!(matches!(
            clock.read_unix_seconds(946_684_799),
            Err(RtcError::YearOutOfRange(1999))
        ));
        assert!(matches!(
            clock.read_unix_seconds(4_102_444_800),
            Err(RtcError::YearOutOfRange(2100))
        ));
    }
}
