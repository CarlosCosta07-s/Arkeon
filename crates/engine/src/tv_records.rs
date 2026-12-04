//! Integração entre o RTC civil hospedeiro e o efeito TV Records de Platinum.
//!
//! O módulo fica no runtime: mantém a dependência do relógio e dos serviços de
//! plataforma fora do crate que compila o código de jogo. O contexto de callback
//! vive na pilha somente durante a chamada C síncrona.

use std::error::Error;
use std::ffi::c_void;
use std::fmt::{self, Display, Formatter};
use std::ptr::NonNull;

use arkeon_ds_services::{HostRtcClock, RtcError};
use arkeon_pokeplatinum::pokedex_height::PokedexHeightData;
use arkeon_pokeplatinum::size_contest::{
    NativeSizeContestEvaluationError, NativeSizeContestGameplayOutcome, NativeTvRecordSaveError,
    SizeContestResult, evaluate_native_size_contest_for_party_slot_with_pokedex_data,
    native_ffi::{
        NativeSizeContestPartyApi, TvRecordsCallbacks, TvSetChecksumCallback,
        TvValidateChecksumCallback,
    },
};

/// Serviços de checksum da página TVBroadcast fornecidos pelo runtime/save host.
#[derive(Clone, Copy)]
pub struct TvRecordsChecksumServices {
    context: NonNull<c_void>,
    validate_checksum: TvValidateChecksumCallback,
    set_checksum: TvSetChecksumCallback,
}

impl TvRecordsChecksumServices {
    /// Cria os callbacks que validam e atualizam o checksum da página TVBroadcast.
    ///
    /// # Safety
    ///
    /// O contexto deve permanecer válido durante a operação síncrona que consumir
    /// estes serviços. Os callbacks precisam respeitar o ABI C declarado por
    /// Platinum e não podem reter o ponteiro SaveData recebido após retornar.
    pub unsafe fn new(
        context: NonNull<c_void>,
        validate_checksum: TvValidateChecksumCallback,
        set_checksum: TvSetChecksumCallback,
    ) -> Self {
        Self {
            context,
            validate_checksum,
            set_checksum,
        }
    }
}

/// Falha ao avaliar o concurso, ler o RTC ou persistir o segmento TV Records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TvRecordsRuntimeError {
    /// A leitura da Party, VarsFlags ou da tabela da Pokédex falhou.
    Evaluation(NativeSizeContestEvaluationError),
    /// A data civil do host não pôde ser convertida para o RTC de Platinum.
    Clock(RtcError),
    /// A rotina original de TV Records falhou ao validar ou gravar o save.
    Save(NativeTvRecordSaveError),
}

impl Display for TvRecordsRuntimeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Evaluation(error) => {
                write!(formatter, "avaliação do concurso falhou: {error:?}")
            }
            Self::Clock(error) => write!(formatter, "relógio RTC indisponível: {error}"),
            Self::Save(error) => write!(formatter, "gravação TV Records falhou: {error:?}"),
        }
    }
}

impl Error for TvRecordsRuntimeError {}

#[repr(C)]
struct TvRecordsCallbackContext {
    timestamp: u32,
    checksum: TvRecordsChecksumServices,
}

unsafe extern "C" fn rtc_timestamp_callback(context: *mut c_void) -> u32 {
    let Some(mut context) = NonNull::new(context.cast::<TvRecordsCallbackContext>()) else {
        return 0;
    };
    // SAFETY: o ponteiro aponta para o contexto local mantido vivo durante a chamada C.
    unsafe { context.as_mut().timestamp }
}

unsafe extern "C" fn validate_checksum_callback(
    save_data: *mut c_void,
    entry: i32,
    context: *mut c_void,
) -> i32 {
    let Some(context) = NonNull::new(context.cast::<TvRecordsCallbackContext>()) else {
        return 0;
    };
    // SAFETY: o contexto local permanece vivo até a chamada C síncrona retornar.
    let checksum = unsafe { context.as_ref().checksum };
    // SAFETY: os argumentos são encaminhados sem alteração ao callback fornecido pelo host.
    unsafe {
        (checksum.validate_checksum)(save_data, entry, checksum.context.as_ptr())
    }
}

unsafe extern "C" fn set_checksum_callback(
    save_data: *mut c_void,
    entry: i32,
    context: *mut c_void,
) {
    let Some(context) = NonNull::new(context.cast::<TvRecordsCallbackContext>()) else {
        return;
    };
    // SAFETY: o contexto local permanece vivo até a chamada C síncrona retornar.
    let checksum = unsafe { context.as_ref().checksum };
    // SAFETY: os argumentos são encaminhados sem alteração ao callback fornecido pelo host.
    unsafe {
        (checksum.set_checksum)(save_data, entry, checksum.context.as_ptr());
    }
}

/// Avalia um Pokémon da Party e grava TV Records quando ele supera o recorde.
///
/// O relógio civil é amostrado somente quando o resultado é Larger, evitando
/// falhas de RTC em caminhos que não geram o efeito de TV. O contexto C temporário
/// permanece válido durante toda a chamada síncrona da rotina original.
pub fn evaluate_native_size_contest_and_save_tv_if_larger_with_host_rtc(
    native_api: &mut NativeSizeContestPartyApi<'_>,
    party_slot: u16,
    pokedex_height_data: &PokedexHeightData,
    rtc: &HostRtcClock,
    checksum: TvRecordsChecksumServices,
) -> Result<NativeSizeContestGameplayOutcome, TvRecordsRuntimeError> {
    let evaluation = evaluate_native_size_contest_for_party_slot_with_pokedex_data(
        native_api,
        party_slot,
        pokedex_height_data,
    )
    .map_err(TvRecordsRuntimeError::Evaluation)?;

    let tv_segment_written = if evaluation.result == SizeContestResult::Larger {
        let timestamp = rtc
            .now()
            .map_err(TvRecordsRuntimeError::Clock)?
            .tv_record_timestamp();
        let mut context = TvRecordsCallbackContext {
            timestamp,
            checksum,
        };
        let callbacks = TvRecordsCallbacks {
            context: (&mut context as *mut TvRecordsCallbackContext).cast(),
            timestamp: rtc_timestamp_callback,
            validate_checksum: validate_checksum_callback,
            set_checksum: set_checksum_callback,
        };
        Some(
            native_api
                .save_records_pokemon_size(
                    party_slot,
                    evaluation.candidate_millimeters,
                    callbacks,
                )
                .map_err(TvRecordsRuntimeError::Save)?,
        )
    } else {
        None
    };

    Ok(NativeSizeContestGameplayOutcome {
        evaluation,
        tv_segment_written,
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::c_void;
    use std::ptr::NonNull;

    use arkeon_ds_services::{HostRtcClock, RtcDateTime};

    use super::{
        TvRecordsCallbackContext, TvRecordsChecksumServices, rtc_timestamp_callback,
        set_checksum_callback, validate_checksum_callback,
    };

    #[repr(C)]
    struct TestChecksumContext {
        calls: u32,
        last_entry: i32,
        last_save_data: *mut c_void,
    }

    unsafe extern "C" fn validate_test_checksum(
        save_data: *mut c_void,
        entry: i32,
        context: *mut c_void,
    ) -> i32 {
        let Some(mut context) = NonNull::new(context.cast::<TestChecksumContext>()) else {
            return 0;
        };
        // SAFETY: o teste mantém TestChecksumContext vivo durante a chamada.
        let state = unsafe { context.as_mut() };
        state.calls += 1;
        state.last_entry = entry;
        state.last_save_data = save_data;
        1
    }

    unsafe extern "C" fn set_test_checksum(
        save_data: *mut c_void,
        entry: i32,
        context: *mut c_void,
    ) {
        let Some(mut context) = NonNull::new(context.cast::<TestChecksumContext>()) else {
            return;
        };
        // SAFETY: o teste mantém TestChecksumContext vivo durante a chamada.
        let state = unsafe { context.as_mut() };
        state.calls += 1;
        state.last_entry = entry;
        state.last_save_data = save_data;
    }

    #[test]
    fn rtc_callback_exposes_the_platinum_date_encoding() {
        let mut clock = HostRtcClock::new(-180).unwrap();
        let fixed = RtcDateTime::new(2026, 12, 4, 8, 30, 0).unwrap();
        clock.set_fixed_time(fixed);

        let mut checksum_state = TestChecksumContext {
            calls: 0,
            last_entry: -1,
            last_save_data: std::ptr::null_mut(),
        };
        let checksum_context =
            NonNull::new((&mut checksum_state as *mut TestChecksumContext).cast()).unwrap();
        // SAFETY: checksum_state permanece vivo até a conclusão dos testes de callback.
        let checksum = unsafe {
            TvRecordsChecksumServices::new(
                checksum_context,
                validate_test_checksum,
                set_test_checksum,
            )
        };
        let context = TvRecordsCallbackContext {
            timestamp: clock.now().unwrap().tv_record_timestamp(),
            checksum,
        };
        let context_pointer = (&context as *const TvRecordsCallbackContext)
            .cast_mut()
            .cast::<c_void>();

        // SAFETY: o contexto permanece vivo durante a invocação.
        assert_eq!(
            unsafe { rtc_timestamp_callback(context_pointer) },
            0x1A0C_0405
        );
    }

    #[test]
    fn checksum_bridges_forward_the_original_arguments() {
        let mut checksum_state = TestChecksumContext {
            calls: 0,
            last_entry: -1,
            last_save_data: std::ptr::null_mut(),
        };
        let checksum_context =
            NonNull::new((&mut checksum_state as *mut TestChecksumContext).cast()).unwrap();
        // SAFETY: checksum_state permanece vivo durante as duas chamadas síncronas.
        let checksum = unsafe {
            TvRecordsChecksumServices::new(
                checksum_context,
                validate_test_checksum,
                set_test_checksum,
            )
        };
        let context = TvRecordsCallbackContext {
            timestamp: 0,
            checksum,
        };
        let context_pointer = (&context as *const TvRecordsCallbackContext)
            .cast_mut()
            .cast::<c_void>();
        let save_data = NonNull::<u8>::dangling().as_ptr().cast::<c_void>();

        // SAFETY: contexto e estado de checksum permanecem vivos durante a chamada.
        assert_eq!(
            unsafe { validate_checksum_callback(save_data, 7, context_pointer) },
            1
        );
        // SAFETY: contexto e estado de checksum permanecem vivos durante a chamada.
        unsafe { set_checksum_callback(save_data, 8, context_pointer) };

        assert_eq!(checksum_state.calls, 2);
        assert_eq!(checksum_state.last_entry, 8);
        assert_eq!(checksum_state.last_save_data, save_data);
    }
}
