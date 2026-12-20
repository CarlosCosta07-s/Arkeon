//! Rotinas matemáticas do concurso de tamanho do Pokémon Platinum.
//!
//! Esta unidade porta helpers matemáticos de `CalcSizeFactor` e
//! `CalcMultFromSizeFactor` em `overlay005/size_contest.c`. Ela é independente
//! do estado do jogo e preserva a aritmética inteira de largura fixa do original.

use crate::pokedex_height::{PokedexHeightTableError, PokedexHeightTableView};
use crate::vars_flags::VarsFlagsView;

mod generated_pokemon_data_params {
    include!(concat!(
        env!("OUT_DIR"),
        "/size_contest_pokemon_data_params.rs"
    ));
}

#[derive(Debug, Clone, Copy)]
struct NormalApproxInterval {
    base: u16,
    divisor: u16,
    interval_start: u16,
}

// Valores e limites da tabela sUniformToNormalIntervals do código fixado.
const NORMAL_APPROX_INTERVALS: [NormalApproxInterval; 16] = [
    NormalApproxInterval {
        base: 290,
        divisor: 1,
        interval_start: 0,
    },
    NormalApproxInterval {
        base: 300,
        divisor: 1,
        interval_start: 10,
    },
    NormalApproxInterval {
        base: 400,
        divisor: 2,
        interval_start: 110,
    },
    NormalApproxInterval {
        base: 500,
        divisor: 4,
        interval_start: 310,
    },
    NormalApproxInterval {
        base: 600,
        divisor: 20,
        interval_start: 710,
    },
    NormalApproxInterval {
        base: 700,
        divisor: 50,
        interval_start: 2_710,
    },
    NormalApproxInterval {
        base: 800,
        divisor: 100,
        interval_start: 7_710,
    },
    NormalApproxInterval {
        base: 900,
        divisor: 150,
        interval_start: 17_710,
    },
    NormalApproxInterval {
        base: 1_000,
        divisor: 150,
        interval_start: 32_710,
    },
    NormalApproxInterval {
        base: 1_100,
        divisor: 100,
        interval_start: 47_710,
    },
    NormalApproxInterval {
        base: 1_200,
        divisor: 50,
        interval_start: 57_710,
    },
    NormalApproxInterval {
        base: 1_300,
        divisor: 20,
        interval_start: 62_710,
    },
    NormalApproxInterval {
        base: 1_400,
        divisor: 5,
        interval_start: 64_710,
    },
    NormalApproxInterval {
        base: 1_500,
        divisor: 2,
        interval_start: 65_210,
    },
    NormalApproxInterval {
        base: 1_600,
        divisor: 1,
        interval_start: 65_410,
    },
    NormalApproxInterval {
        base: 1_700,
        divisor: 1,
        interval_start: 65_510,
    },
];

/// Dados de personalidade e IVs usados pelo concurso de tamanho.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeContestAttributes {
    /// Valor de personalidade; somente os 16 bits inferiores são usados.
    pub personality: u32,
    /// IV de HP; somente os quatro bits inferiores são usados.
    pub hp_iv: u8,
    /// IV de Ataque; somente os quatro bits inferiores são usados.
    pub attack_iv: u8,
    /// IV de Defesa; somente os quatro bits inferiores são usados.
    pub defense_iv: u8,
    /// IV de Velocidade; somente os quatro bits inferiores são usados.
    pub speed_iv: u8,
    /// IV de Ataque Especial; somente os quatro bits inferiores são usados.
    pub special_attack_iv: u8,
    /// IV de Defesa Especial; somente os quatro bits inferiores são usados.
    pub special_defense_iv: u8,
}

/// Dados do Pokémon necessários para o concurso, já obtidos pelo leitor de Party.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeContestPokemonData {
    /// ID da espécie usado para indexar a altura da Pokédex.
    pub species_id: u16,
    /// Personalidade e IVs usados no cálculo do fator de tamanho.
    pub attributes: SizeContestAttributes,
}

/// Contrato para obter dados do Pokémon por um slot da Party.
///
/// A implementação de runtime deve resolver o slot com
/// `Party_GetPokemonBySlotIndex` e ler os campos por `Pokemon_GetValue`.
/// Essa função do upstream cuida dos contextos de descriptografia e
/// criptografia; não se deve ler diretamente os blocos cifrados do Pokémon.
pub trait SizeContestPokemonReader {
    /// Tipo de erro da implementação que acessa a Party.
    type Error;

    /// Lê espécie, personalidade e os seis IVs do slot solicitado.
    fn read_size_contest_pokemon(
        &mut self,
        party_slot: u16,
    ) -> Result<SizeContestPokemonData, Self::Error>;

    /// Lê somente personalidade e IVs quando a espécie não é necessária.
    ///
    /// A implementação padrão preserva compatibilidade com leitores
    /// existentes. Adaptadores ligados à API do jogo devem sobrescrevê-la
    /// para evitar a consulta de MON_DATA_SPECIES durante a atualização do
    /// recorde, como faz SizeContest_UpdateRecordFromPartyMon.
    fn read_size_contest_attributes(
        &mut self,
        party_slot: u16,
    ) -> Result<SizeContestAttributes, Self::Error> {
        self.read_size_contest_pokemon(party_slot)
            .map(|pokemon| pokemon.attributes)
    }
}

/// Campo consultado por Pokemon_GetValue na rotina de concurso de tamanho.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeContestPokemonField {
    /// Espécie (MON_DATA_SPECIES).
    Species,
    /// Personalidade (MON_DATA_PERSONALITY).
    Personality,
    /// IV de HP (MON_DATA_HP_IV).
    HpIv,
    /// IV de Ataque (MON_DATA_ATK_IV).
    AttackIv,
    /// IV de Defesa (MON_DATA_DEF_IV).
    DefenseIv,
    /// IV de Velocidade (MON_DATA_SPEED_IV).
    SpeedIv,
    /// IV de Ataque Especial (MON_DATA_SPATK_IV).
    SpecialAttackIv,
    /// IV de Defesa Especial (MON_DATA_SPDEF_IV).
    SpecialDefenseIv,
}

impl SizeContestPokemonField {
    /// Retorna o discriminante `PokemonDataParam` gerado da revisão upstream fixada.
    #[must_use]
    pub const fn upstream_data_param_id(self) -> i32 {
        match self {
            Self::Species => generated_pokemon_data_params::MON_DATA_SPECIES,
            Self::Personality => generated_pokemon_data_params::MON_DATA_PERSONALITY,
            Self::HpIv => generated_pokemon_data_params::MON_DATA_HP_IV,
            Self::AttackIv => generated_pokemon_data_params::MON_DATA_ATK_IV,
            Self::DefenseIv => generated_pokemon_data_params::MON_DATA_DEF_IV,
            Self::SpeedIv => generated_pokemon_data_params::MON_DATA_SPEED_IV,
            Self::SpecialAttackIv => generated_pokemon_data_params::MON_DATA_SPATK_IV,
            Self::SpecialDefenseIv => generated_pokemon_data_params::MON_DATA_SPDEF_IV,
        }
    }
}

/// Superfície mínima que a ponte hospedeira precisa fornecer para ler a Party.
///
/// A implementação ligada ao jogo deve encaminhar a resolução do slot para
/// Party_GetPokemonBySlotIndex e cada campo para Pokemon_GetValue. Não deve
/// interpretar diretamente os blocos criptografados de Pokemon: a função
/// original gerencia o contexto de descriptografia e restaura a criptografia.
/// Capacidade máxima de slots declarada por `MAX_PARTY_SIZE` em Platinum.
pub const SIZE_CONTEST_PARTY_MAX_CAPACITY: i32 = 6;

/// Superfície tipada das funções de Party e Pokemon do jogo.
pub trait SizeContestPartyApi {
    /// Erro da ponte hospedeira/ABI.
    type Error;

    /// Lê `Party_GetCurrentCount`; o resultado original é um `int` C.
    fn party_get_current_count(&mut self) -> Result<i32, Self::Error>;

    /// Lê `Party_GetCapacity`; o resultado original é um `int` C.
    fn party_get_capacity(&mut self) -> Result<i32, Self::Error>;

    /// Lê um campo do Pokémon resolvido para o slot informado.
    ///
    /// A implementação deve resolver o slot por `Party_GetPokemonBySlotIndex`
    /// e consultar o campo por `Pokemon_GetValue` sem retornar ponteiros nativos.
    fn pokemon_get_value(
        &mut self,
        party_slot: u16,
        field: SizeContestPokemonField,
    ) -> Result<u32, Self::Error>;
}

/// Erros da validação de slots e da ponte para as funções originais da Party.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartySizeContestReaderError<E> {
    /// A consulta de metadados ou de dados do Pokémon falhou.
    Api(E),
    /// A estrutura Party possui contagem/capacidade impossível para Platinum.
    InvalidPartyState {
        /// Quantidade de Pokémon registrada na Party.
        current_count: i32,
        /// Capacidade registrada na Party.
        capacity: i32,
    },
    /// O slot solicitado não está ocupado na Party atual.
    SlotOutOfRange {
        /// Slot solicitado pelo chamador.
        slot: u16,
        /// Quantidade atual de Pokémon.
        current_count: i32,
        /// Capacidade da Party.
        capacity: i32,
    },
}

/// Erros ao resolver a página VarsFlags dentro de um SaveData nativo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeSaveDataPageError {
    /// O pageInfo da página VarsFlags aponta para fora do buffer de SaveData.
    InvalidVarsFlagsPageMetadata,
    /// A página encontrada é menor que o layout VarsFlags da revisão upstream.
    VarsFlagsPageTooShort {
        /// Comprimento disponibilizado pelo SaveData.
        actual: usize,
        /// Comprimento mínimo exigido pelo layout upstream.
        required: usize,
    },
    /// A faixa global de variáveis fornecida pelo layout não é válida.
    VarsFlagsVariableOutOfRange {
        /// Identificador solicitado.
        variable_id: u16,
        /// Primeiro identificador aceito.
        vars_start: u16,
        /// Limite exclusivo da faixa aceita.
        vars_end: u16,
    },
}

/// Ponte ABI com as funções nativas de SaveData, Party e Pokemon.
#[allow(unsafe_code)]
pub mod native_ffi {
    use std::ffi::c_void;
    use std::marker::PhantomData;
    use std::ptr::NonNull;

    use super::{
        NativePartyApiError, NativeSaveDataPageError, NativeTvRecordSaveError,
        SIZE_CONTEST_PARTY_MAX_CAPACITY, SizeContestPartyApi, SizeContestPokemonField,
        VarsFlagsView,
    };
    use crate::vars_flags::VarsFlagsViewError;

    /// Assinatura C de `SaveData_GetParty` na revisão upstream fixada.
    pub type SaveDataGetPartyFn = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
    /// Assinatura C de `Party_GetCurrentCount`.
    pub type PartyGetCurrentCountFn = unsafe extern "C" fn(*const c_void) -> i32;
    /// Assinatura C de `Party_GetCapacity`.
    pub type PartyGetCapacityFn = unsafe extern "C" fn(*const c_void) -> i32;
    /// Assinatura C de `Party_GetPokemonBySlotIndex`.
    pub type PartyGetPokemonBySlotIndexFn = unsafe extern "C" fn(*const c_void, i32) -> *mut c_void;
    /// Assinatura C de `Pokemon_GetValue`.
    pub type PokemonGetValueFn = unsafe extern "C" fn(*mut c_void, i32, *mut c_void) -> u32;
    /// Callback do runtime para obter o timestamp codificado de um segmento de TV.
    pub type TvTimestampCallback = unsafe extern "C" fn(*mut c_void) -> u32;
    /// Callback do runtime para validar o checksum de uma entrada de save.
    pub type TvValidateChecksumCallback =
        unsafe extern "C" fn(*mut c_void, i32, *mut c_void) -> i32;
    /// Callback do runtime para atualizar o checksum de uma entrada de save.
    pub type TvSetChecksumCallback = unsafe extern "C" fn(*mut c_void, i32, *mut c_void);

    /// Marcador opaco para o tipo C `SaveData` da revisão upstream fixada.
    ///
    /// O tamanho é zero de propósito: Rust não deve criar referências nem
    /// acessar campos dessa estrutura. O runtime fornece somente um ponteiro
    /// para o objeto C real.
    #[repr(C, align(4))]
    pub struct SaveDataOpaque {
        _opaque: [u8; 0],
    }

    /// Empréstimo exclusivo de um FieldSystem C sem materializar seu layout em Rust.
    pub struct FieldSystemRef<'a> {
        pointer: NonNull<c_void>,
        _exclusive_borrow: PhantomData<&'a mut c_void>,
    }

    impl<'a> FieldSystemRef<'a> {
        /// Cria um empréstimo do ponteiro de FieldSystem fornecido pelo runtime.
        ///
        /// # Safety
        /// O ponteiro deve apontar para um FieldSystem real, alinhado, vivo e
        /// exclusivo durante 'a, usando a revisão upstream compilada no crate.
        pub unsafe fn from_raw(pointer: *mut c_void) -> Result<Self, NativePartyApiError> {
            let pointer = NonNull::new(pointer).ok_or(NativePartyApiError::NullFieldSystem)?;
            Ok(Self {
                pointer,
                _exclusive_borrow: PhantomData,
            })
        }
    }

    /// Serviços do runtime necessários para gravar a notícia Records no save.
    #[derive(Clone, Copy)]
    pub struct TvRecordsCallbacks {
        /// Contexto opaco pertencente ao runtime.
        pub context: *mut c_void,
        /// Retorna o valor compactado por `Date_Encode(&RTCDate)`: ano nos bits 24-31,
        /// mês nos bits 16-23, dia nos bits 8-15 e dia da semana nos bits baixos.
        /// Deve vir de um relógio civil/RTC do runtime; FrameClock mede frames, não datas.
        pub timestamp: TvTimestampCallback,
        /// Valida o checksum da entrada usando este SaveData e a página TVBroadcast.
        ///
        /// Deve reproduzir `SaveData_Checksum` sem depender do global `SaveData_Ptr`:
        /// CRC16 sobre `SaveTableEntry_BodySize(entry) - 4` bytes e comparação do
        /// u16 armazenado no offset desse comprimento.
        pub validate_checksum: TvValidateChecksumCallback,
        /// Recalcula e grava o u16 de checksum no final da página TVBroadcast.
        ///
        /// Deve usar o SaveData recebido e a mesma faixa usada na validação,
        /// correspondendo a `SaveData_SetChecksum` sem acessar estado global.
        pub set_checksum: TvSetChecksumCallback,
    }

    /// Empréstimo exclusivo de um `SaveData` nativo sem materializar seu layout em Rust.
    ///
    /// O ponteiro é opaco; todo acesso aos campos acontece nas funções C upstream.
    pub struct SaveDataRef<'a> {
        pointer: NonNull<c_void>,
        _exclusive_borrow: PhantomData<&'a mut c_void>,
    }

    impl<'a> SaveDataRef<'a> {
        /// Cria o empréstimo a partir do ponteiro opaco recebido do runtime.
        ///
        /// # Safety
        ///
        /// O ponteiro deve ser não nulo, alinhado a quatro bytes e apontar para
        /// uma alocação viva, exclusiva durante `'a`. O objeto e as funções
        /// fornecidas a `NativeSizeContestPartyApi::from_save_data` devem
        /// respeitar o ABI C da revisão upstream fixada. Um callback de teste
        /// que não dereferencia o ponteiro pode usar uma alocação sentinela.
        pub unsafe fn from_raw(pointer: *mut SaveDataOpaque) -> Result<Self, NativePartyApiError> {
            if pointer.is_null() {
                return Err(NativePartyApiError::NullSaveData);
            }
            if !pointer.is_aligned() {
                return Err(NativePartyApiError::MisalignedSaveData);
            }

            let pointer =
                NonNull::new(pointer.cast::<c_void>()).ok_or(NativePartyApiError::NullSaveData)?;
            Ok(Self {
                pointer,
                _exclusive_borrow: PhantomData,
            })
        }
    }

    #[repr(C)]
    struct UpstreamPartyFunctionTable {
        party_get_current_count: PartyGetCurrentCountFn,
        party_get_capacity: PartyGetCapacityFn,
        save_data_get_party: SaveDataGetPartyFn,
        party_get_pokemon_by_slot_index: PartyGetPokemonBySlotIndexFn,
        pokemon_get_value: PokemonGetValueFn,
    }

    #[cfg(test)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) struct UpstreamSaveDataLayout {
        pub total_size: usize,
        pub alignment: usize,
        pub body_data_offset: usize,
        pub page_info_offset: usize,
        pub page_info_size: usize,
        pub page_info_location_offset: usize,
        pub party_table_entry: usize,
        pub body_data_size: usize,
        pub page_info_size_offset: usize,
        pub vars_flags_table_entry: usize,
        pub tv_broadcast_table_entry: usize,
    }

    #[cfg(test)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) struct UpstreamFieldSystemLayout {
        pub size: usize,
        pub alignment: usize,
        pub save_data_offset: usize,
    }

    #[cfg(test)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) struct UpstreamTvBroadcastLayout {
        pub size: usize,
        pub alignment: usize,
        pub records_program_offset: usize,
        pub segment_instance_size: usize,
        pub segment_id_offset: usize,
        pub times_played_offset: usize,
        pub timestamp_offset: usize,
        pub segment_bytes_offset: usize,
        pub pokemon_size_size: usize,
        pub pokemon_size_alignment: usize,
        pub species_offset: usize,
        pub gender_offset: usize,
        pub language_offset: usize,
        pub met_game_offset: usize,
        pub millimeters_offset: usize,
        pub table_entry: usize,
    }

    #[cfg(test)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) struct UpstreamPartyLayout {
        pub size: usize,
        pub alignment: usize,
        pub capacity_offset: usize,
        pub current_count_offset: usize,
        pub pokemon_offset: usize,
        pub pokemon_size: usize,
        pub pokemon_alignment: usize,
    }

    unsafe extern "C" {
        fn Arkeon_Pokeplatinum_PartyFunctions(functions: *mut UpstreamPartyFunctionTable);
        fn Arkeon_Pokeplatinum_SaveDataGetVarsFlags(
            save_data: *mut c_void,
            page_out: *mut *mut c_void,
            page_size_out: *mut usize,
        ) -> i32;
        fn Arkeon_Pokeplatinum_FieldSystemGetSaveData(field_system: *mut c_void) -> *mut c_void;
        fn Arkeon_Pokeplatinum_FieldSystemSaveRecordsPokemonSize(
            field_system: *mut c_void,
            party_slot: u16,
            millimeters: u32,
            context: *mut c_void,
            timestamp: TvTimestampCallback,
            validate_checksum: TvValidateChecksumCallback,
            set_checksum: TvSetChecksumCallback,
        ) -> i32;
    }

    #[cfg(test)]
    unsafe extern "C" {
        fn Arkeon_Pokeplatinum_PartyLayout(values: *mut usize);
    }

    #[cfg(test)]
    unsafe extern "C" {
        fn Arkeon_Pokeplatinum_SaveDataLayout(values: *mut usize);
        fn Arkeon_Pokeplatinum_FieldSystemLayout(values: *mut usize);
        fn Arkeon_Pokeplatinum_TvBroadcastLayout(values: *mut usize);
    }

    /// Recupera o layout de SaveData e da entrada Party medido nos headers C upstream.
    #[cfg(test)]
    pub(super) fn upstream_save_data_layout() -> UpstreamSaveDataLayout {
        let mut values = [0_usize; 11];
        // SAFETY: o helper C escreve exatamente onze size_t no buffer fornecido.
        unsafe { Arkeon_Pokeplatinum_SaveDataLayout(values.as_mut_ptr()) };
        UpstreamSaveDataLayout {
            total_size: values[0],
            alignment: values[1],
            body_data_offset: values[2],
            page_info_offset: values[3],
            page_info_size: values[4],
            page_info_location_offset: values[5],
            party_table_entry: values[6],
            body_data_size: values[7],
            page_info_size_offset: values[8],
            vars_flags_table_entry: values[9],
            tv_broadcast_table_entry: values[10],
        }
    }

    /// Recupera o layout de FieldSystem medido pelo header C upstream.
    #[cfg(test)]
    pub(super) fn upstream_field_system_layout() -> UpstreamFieldSystemLayout {
        let mut values = [0_usize; 3];
        // SAFETY: o helper C escreve exatamente três size_t no buffer recebido.
        unsafe { Arkeon_Pokeplatinum_FieldSystemLayout(values.as_mut_ptr()) };
        UpstreamFieldSystemLayout {
            size: values[0],
            alignment: values[1],
            save_data_offset: values[2],
        }
    }

    /// Recupera o layout TVBroadcast/TVSegment medido pelos headers upstream.
    #[cfg(test)]
    pub(super) fn upstream_tv_broadcast_layout() -> UpstreamTvBroadcastLayout {
        let mut values = [0_usize; 16];
        // SAFETY: o helper C escreve exatamente dezesseis size_t no buffer recebido.
        unsafe { Arkeon_Pokeplatinum_TvBroadcastLayout(values.as_mut_ptr()) };
        UpstreamTvBroadcastLayout {
            size: values[0],
            alignment: values[1],
            records_program_offset: values[2],
            segment_instance_size: values[3],
            segment_id_offset: values[4],
            times_played_offset: values[5],
            timestamp_offset: values[6],
            segment_bytes_offset: values[7],
            pokemon_size_size: values[8],
            pokemon_size_alignment: values[9],
            species_offset: values[10],
            gender_offset: values[11],
            language_offset: values[12],
            met_game_offset: values[13],
            millimeters_offset: values[14],
            table_entry: values[15],
        }
    }

    /// Recupera medições e offsets da estrutura Party declarada pelo upstream.
    #[cfg(test)]
    pub(super) fn upstream_party_layout() -> UpstreamPartyLayout {
        let mut values = [0_usize; 7];
        // SAFETY: o helper compilado escreve exatamente sete size_t no buffer recebido.
        unsafe { Arkeon_Pokeplatinum_PartyLayout(values.as_mut_ptr()) };
        UpstreamPartyLayout {
            size: values[0],
            alignment: values[1],
            capacity_offset: values[2],
            current_count_offset: values[3],
            pokemon_offset: values[4],
            pokemon_size: values[5],
            pokemon_alignment: values[6],
        }
    }

    /// Tabela de funções fornecida pelo runtime host que compila o código de Platinum.
    #[derive(Clone, Copy)]
    pub struct SizeContestNativeFunctions {
        /// Função original `SaveData_GetParty`, que resolve a página Party pelo pageInfo do SaveData.
        pub save_data_get_party: SaveDataGetPartyFn,
        /// Função original `Party_GetCurrentCount` da revisão compilada.
        pub party_get_current_count: PartyGetCurrentCountFn,
        /// Função original `Party_GetCapacity` da revisão compilada.
        pub party_get_capacity: PartyGetCapacityFn,
        /// Função original `Party_GetPokemonBySlotIndex` da revisão compilada.
        pub party_get_pokemon_by_slot_index: PartyGetPokemonBySlotIndexFn,
        /// Leitor nativo dos campos BoxPokemon usados pelo concurso, com descriptografia e checksum upstream.
        pub pokemon_get_value: PokemonGetValueFn,
    }

    impl SizeContestNativeFunctions {
        /// Cria a tabela usando os acessores SaveData, Party e BoxPokemon compilados do upstream.
        ///
        /// A resolução da Party usa `SaveData_GetParty` e `SaveData_SaveTable`
        /// originais, que consultam o `pageInfo` do SaveData recebido.
        #[must_use]
        pub fn with_upstream_party_functions() -> Self {
            let mut upstream = std::mem::MaybeUninit::<UpstreamPartyFunctionTable>::uninit();
            // SAFETY: a função C vinculada preenche os cinco ponteiros com wrappers estáticos upstream.
            unsafe { Arkeon_Pokeplatinum_PartyFunctions(upstream.as_mut_ptr()) };
            // SAFETY: o helper acima escreve todos os campos antes de retornar.
            let upstream = unsafe { upstream.assume_init() };

            Self {
                save_data_get_party: upstream.save_data_get_party,
                party_get_current_count: upstream.party_get_current_count,
                party_get_capacity: upstream.party_get_capacity,
                party_get_pokemon_by_slot_index: upstream.party_get_pokemon_by_slot_index,
                pokemon_get_value: upstream.pokemon_get_value,
            }
        }

        /// Permite substituir callbacks de SaveData e BoxPokemon em testes/hosts alternativos.
        #[must_use]
        pub fn with_custom_save_data_and_pokemon_get_value(
            save_data_get_party: SaveDataGetPartyFn,
            pokemon_get_value: PokemonGetValueFn,
        ) -> Self {
            let mut functions = Self::with_upstream_party_functions();
            functions.save_data_get_party = save_data_get_party;
            functions.pokemon_get_value = pokemon_get_value;
            functions
        }
    }

    /// Adaptador que mantém a Party resolvida a partir de um SaveData nativo.
    ///
    /// Nenhum ponteiro de Party/Pokemon é retornado ao chamador: cada leitura
    /// resolve o slot e consome o ponteiro dentro desta fronteira ABI.
    pub struct NativeSizeContestPartyApi<'a> {
        functions: SizeContestNativeFunctions,
        save_data: NonNull<c_void>,
        party: NonNull<c_void>,
        field_system: Option<NonNull<c_void>>,
        _save_data_lifetime: PhantomData<&'a mut c_void>,
    }

    impl<'a> NativeSizeContestPartyApi<'a> {
        /// Resolve a Party usando a função `SaveData_GetParty` fornecida.
        ///
        /// # Safety
        ///
        /// O ponteiro encapsulado em `save_data` deve ser aceito pela função
        /// `save_data_get_party` fornecida. Ao usar o símbolo original de
        /// Platinum, ele deve apontar para um `SaveData` real, vivo, alinhado
        /// e exclusivo, com o layout da revisão upstream fixada. Todas as
        /// funções devem corresponder às assinaturas C declaradas, permanecer
        /// executáveis durante `'a` e respeitar os contratos do jogo.
        pub unsafe fn from_save_data(
            save_data: SaveDataRef<'a>,
            functions: SizeContestNativeFunctions,
        ) -> Result<Self, NativePartyApiError> {
            let save_data_pointer = save_data.pointer;
            // SAFETY: a validade e a exclusividade do ponteiro foram garantidas na criação de SaveDataRef e são mantidas durante 'a.
            let party = unsafe { (functions.save_data_get_party)(save_data_pointer.as_ptr()) };
            let party = NonNull::new(party).ok_or(NativePartyApiError::NullParty)?;

            Ok(Self {
                functions,
                save_data: save_data_pointer,
                party,
                field_system: None,
                _save_data_lifetime: PhantomData,
            })
        }

        /// Cria o adaptador a partir de um FieldSystem real do runtime.
        ///
        /// # Safety
        /// O FieldSystem precisa permanecer vivo e exclusivo durante 'a; seus
        /// SaveData/Party devem usar o ABI da revisão upstream fixada.
        pub unsafe fn from_field_system(
            field_system: FieldSystemRef<'a>,
            functions: SizeContestNativeFunctions,
        ) -> Result<Self, NativePartyApiError> {
            let field_system_pointer = field_system.pointer;
            // SAFETY: o ponteiro foi validado pelo construtor de FieldSystemRef.
            let save_data_pointer = unsafe {
                Arkeon_Pokeplatinum_FieldSystemGetSaveData(field_system_pointer.as_ptr())
            };
            if save_data_pointer.is_null() {
                return Err(NativePartyApiError::NullFieldSystemSaveData);
            }
            // SAFETY: o FieldSystem mantém o SaveData vivo e exclusivo pelo mesmo 'a.
            let save_data = unsafe { SaveDataRef::from_raw(save_data_pointer.cast()) }?;
            let mut api = unsafe { Self::from_save_data(save_data, functions) }?;
            api.field_system = Some(field_system_pointer);
            Ok(api)
        }

        /// Grava o efeito Records através do FieldSystem e do slot original da Party.
        ///
        /// `Ok(true)` significa que um slot TVBroadcast foi atualizado.
        /// `Ok(false)` significa que a política original preservou um segmento ainda não exibido.
        pub fn save_records_pokemon_size(
            &mut self,
            party_slot: u16,
            millimeters: u32,
            callbacks: TvRecordsCallbacks,
        ) -> Result<bool, NativeTvRecordSaveError> {
            let field_system = self
                .field_system
                .ok_or(NativeTvRecordSaveError::MissingFieldSystem)?;
            // SAFETY: o empréstimo exclusivo do FieldSystem permanece ativo durante 'a.
            let result = unsafe {
                Arkeon_Pokeplatinum_FieldSystemSaveRecordsPokemonSize(
                    field_system.as_ptr(),
                    party_slot,
                    millimeters,
                    callbacks.context,
                    callbacks.timestamp,
                    callbacks.validate_checksum,
                    callbacks.set_checksum,
                )
            };
            match result {
                1 => Ok(true),
                0 => Ok(false),
                -1 => Err(NativeTvRecordSaveError::InvalidTvBroadcastPage),
                -2 => Err(NativeTvRecordSaveError::InvalidTvBroadcastChecksum),
                -3 => Err(NativeTvRecordSaveError::PartySlotUnavailable { slot: party_slot }),
                other => Err(NativeTvRecordSaveError::UnexpectedNativeResult(other)),
            }
        }

        /// Abre a página VarsFlags indicada pelo pageInfo do SaveData original.
        ///
        /// O wrapper C valida location + size em SaveDataBody.data antes que
        /// Rust crie a fatia mutável.
        pub fn vars_flags_mut(&mut self) -> Result<VarsFlagsView<'_>, NativeSaveDataPageError> {
            let mut page = std::ptr::null_mut::<c_void>();
            let mut page_size = 0_usize;
            // SAFETY: save_data permanece vivo e exclusivamente emprestado por 'a.
            let resolved = unsafe {
                Arkeon_Pokeplatinum_SaveDataGetVarsFlags(
                    self.save_data.as_ptr(),
                    &mut page,
                    &mut page_size,
                )
            };
            if resolved == 0 || page.is_null() {
                return Err(NativeSaveDataPageError::InvalidVarsFlagsPageMetadata);
            }

            let required = crate::vars_flags::vars_flags_layout().page_size;
            if page_size < required {
                return Err(NativeSaveDataPageError::VarsFlagsPageTooShort {
                    actual: page_size,
                    required,
                });
            }

            // SAFETY: o wrapper C confirmou que a página está dentro de body.data
            // e que o intervalo inteiro cabe no buffer nativo de SaveData.
            let bytes = unsafe { std::slice::from_raw_parts_mut(page.cast::<u8>(), page_size) };
            match VarsFlagsView::new(bytes) {
                Ok(view) => Ok(view),
                Err(VarsFlagsViewError::PageTooShort { actual, required }) => {
                    Err(NativeSaveDataPageError::VarsFlagsPageTooShort { actual, required })
                }
                Err(VarsFlagsViewError::VariableOutOfRange {
                    variable_id,
                    vars_start,
                    vars_end,
                }) => Err(NativeSaveDataPageError::VarsFlagsVariableOutOfRange {
                    variable_id,
                    vars_start,
                    vars_end,
                }),
            }
        }

        fn resolve_pokemon(
            &mut self,
            party_slot: u16,
        ) -> Result<NonNull<c_void>, NativePartyApiError> {
            // SAFETY: party veio de SaveData_GetParty e o empréstimo exclusivo de SaveData continua ativo.
            let current_count =
                unsafe { (self.functions.party_get_current_count)(self.party.as_ptr()) };
            // SAFETY: mesmo contrato de validade da Party mantida em self.
            let capacity = unsafe { (self.functions.party_get_capacity)(self.party.as_ptr()) };

            if current_count < 0
                || capacity < 0
                || current_count > capacity
                || capacity > SIZE_CONTEST_PARTY_MAX_CAPACITY
            {
                return Err(NativePartyApiError::InvalidPartyState {
                    current_count,
                    capacity,
                });
            }
            if i32::from(party_slot) >= current_count {
                return Err(NativePartyApiError::SlotOutOfRange {
                    slot: party_slot,
                    current_count,
                    capacity,
                });
            }

            // SAFETY: o slot foi validado contra current_count/capacity antes da chamada original.
            let pokemon = unsafe {
                (self.functions.party_get_pokemon_by_slot_index)(
                    self.party.as_ptr(),
                    i32::from(party_slot),
                )
            };
            NonNull::new(pokemon).ok_or(NativePartyApiError::NullPokemon { slot: party_slot })
        }
    }

    impl SizeContestPartyApi for NativeSizeContestPartyApi<'_> {
        type Error = NativePartyApiError;

        fn party_get_current_count(&mut self) -> Result<i32, Self::Error> {
            // SAFETY: party veio de SaveData_GetParty e o empréstimo exclusivo de SaveData continua ativo.
            Ok(unsafe { (self.functions.party_get_current_count)(self.party.as_ptr()) })
        }

        fn party_get_capacity(&mut self) -> Result<i32, Self::Error> {
            // SAFETY: mesmo contrato de validade da Party mantida em self.
            Ok(unsafe { (self.functions.party_get_capacity)(self.party.as_ptr()) })
        }

        fn pokemon_get_value(
            &mut self,
            party_slot: u16,
            field: SizeContestPokemonField,
        ) -> Result<u32, Self::Error> {
            let pokemon = self.resolve_pokemon(party_slot)?;
            // SAFETY: pokemon foi resolvido pela função original para um slot validado e o discriminante veio da enumeração upstream.
            Ok(unsafe {
                (self.functions.pokemon_get_value)(
                    pokemon.as_ptr(),
                    field.upstream_data_param_id(),
                    std::ptr::null_mut(),
                )
            })
        }
    }
}

/// Erros detectáveis pela ponte ABI nativa da Party.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativePartyApiError {
    /// O runtime não forneceu um ponteiro FieldSystem.
    NullFieldSystem,
    /// O FieldSystem não possui SaveData associado.
    NullFieldSystemSaveData,
    /// O runtime não forneceu um ponteiro SaveData.
    NullSaveData,
    /// O ponteiro SaveData não está alinhado a quatro bytes.
    MisalignedSaveData,
    /// SaveData_GetParty retornou um ponteiro nulo.
    NullParty,
    /// A estrutura Party possui contagem/capacidade impossível para Platinum.
    InvalidPartyState {
        /// Quantidade de Pokémon registrada na Party.
        current_count: i32,
        /// Capacidade registrada na Party.
        capacity: i32,
    },
    /// O slot solicitado não está ocupado na Party atual.
    SlotOutOfRange {
        /// Slot solicitado pelo chamador.
        slot: u16,
        /// Quantidade atual de Pokémon.
        current_count: i32,
        /// Capacidade da Party.
        capacity: i32,
    },
    /// Party_GetPokemonBySlotIndex retornou um ponteiro nulo.
    NullPokemon {
        /// Slot solicitado na Party.
        slot: u16,
    },
}

/// Erros ao avaliar um slot nativo da Party com o SaveData e a Pokédex reais.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeSizeContestEvaluationError {
    /// Falha ao ler os metadados ou os campos do Pokémon na Party.
    Pokemon(PartySizeContestReaderError<NativePartyApiError>),
    /// Falha ao resolver a página VarsFlags no SaveData.
    SaveData(NativeSaveDataPageError),
    /// A tabela de altura da Pokédex não pôde ser consultada.
    Pokedex(PokedexHeightTableError),
}

/// Resultado de erro ao persistir o segmento Records de tamanho no TVBroadcast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeTvRecordSaveError {
    /// O adaptador foi criado a partir de SaveData isolado, não de FieldSystem.
    MissingFieldSystem,
    /// A entrada TVBroadcast não tem metadados/range compatíveis no SaveData.
    InvalidTvBroadcastPage,
    /// O checksum original da página TVBroadcast falhou.
    InvalidTvBroadcastChecksum,
    /// O slot não existe na Party atual.
    PartySlotUnavailable {
        /// Slot solicitado pelo runtime.
        slot: u16,
    },
    /// A ponte C retornou um código não documentado.
    UnexpectedNativeResult(i32),
}

/// Erros ao executar a comparação do concurso e seu efeito TV condicional.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeSizeContestGameplayError {
    /// Falha ao ler Party/Pokémon, VarsFlags ou a altura da Pokédex.
    Evaluation(NativeSizeContestEvaluationError),
    /// Falha ao validar ou gravar o segmento Records no TVBroadcast.
    TvRecord(NativeTvRecordSaveError),
}

/// Resultado da comparação original e da tentativa condicional de gravar TV Records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeSizeContestGameplayOutcome {
    /// Resultado integral da avaliação original em tamanho arredondado.
    pub evaluation: SizeContestEvaluation,
    /// `None` quando não superou o recorde; `Some(false)` quando a política TV preservou
    /// o segmento atual; `Some(true)` quando um slot Records foi atualizado.
    pub tv_segment_written: Option<bool>,
}

/// Erros ao atualizar o recorde nativo a partir de um slot da Party.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeSizeContestRecordUpdateError {
    /// Falha ao ler os atributos do Pokémon na Party.
    Pokemon(PartySizeContestReaderError<NativePartyApiError>),
    /// Falha ao resolver a página VarsFlags no SaveData.
    SaveData(NativeSaveDataPageError),
}

/// Adaptador tipado entre a API de Party/Pokemon e o leitor do concurso.
pub struct PartySizeContestReader<'a, A: SizeContestPartyApi> {
    api: &'a mut A,
}

impl<'a, A: SizeContestPartyApi> PartySizeContestReader<'a, A> {
    /// Cria um leitor ligado à API da Party sem expor handles de ponteiros.
    pub fn new(api: &'a mut A) -> Self {
        Self { api }
    }

    fn resolve_party_slot(
        &mut self,
        party_slot: u16,
    ) -> Result<(), PartySizeContestReaderError<A::Error>> {
        let current_count = self
            .api
            .party_get_current_count()
            .map_err(PartySizeContestReaderError::Api)?;
        let capacity = self
            .api
            .party_get_capacity()
            .map_err(PartySizeContestReaderError::Api)?;

        if current_count < 0
            || capacity < 0
            || current_count > capacity
            || capacity > SIZE_CONTEST_PARTY_MAX_CAPACITY
        {
            return Err(PartySizeContestReaderError::InvalidPartyState {
                current_count,
                capacity,
            });
        }

        if i32::from(party_slot) >= current_count {
            return Err(PartySizeContestReaderError::SlotOutOfRange {
                slot: party_slot,
                current_count,
                capacity,
            });
        }

        Ok(())
    }

    fn read_attributes(
        &mut self,
        party_slot: u16,
    ) -> Result<SizeContestAttributes, PartySizeContestReaderError<A::Error>> {
        let personality = self
            .api
            .pokemon_get_value(party_slot, SizeContestPokemonField::Personality)
            .map_err(PartySizeContestReaderError::Api)?;
        let hp_iv = self
            .api
            .pokemon_get_value(party_slot, SizeContestPokemonField::HpIv)
            .map_err(PartySizeContestReaderError::Api)?
            & 0x0F;
        let attack_iv = self
            .api
            .pokemon_get_value(party_slot, SizeContestPokemonField::AttackIv)
            .map_err(PartySizeContestReaderError::Api)?
            & 0x0F;
        let defense_iv = self
            .api
            .pokemon_get_value(party_slot, SizeContestPokemonField::DefenseIv)
            .map_err(PartySizeContestReaderError::Api)?
            & 0x0F;
        let speed_iv = self
            .api
            .pokemon_get_value(party_slot, SizeContestPokemonField::SpeedIv)
            .map_err(PartySizeContestReaderError::Api)?
            & 0x0F;
        let special_attack_iv = self
            .api
            .pokemon_get_value(party_slot, SizeContestPokemonField::SpecialAttackIv)
            .map_err(PartySizeContestReaderError::Api)?
            & 0x0F;
        let special_defense_iv = self
            .api
            .pokemon_get_value(party_slot, SizeContestPokemonField::SpecialDefenseIv)
            .map_err(PartySizeContestReaderError::Api)?
            & 0x0F;

        Ok(SizeContestAttributes {
            personality,
            hp_iv: hp_iv as u8,
            attack_iv: attack_iv as u8,
            defense_iv: defense_iv as u8,
            speed_iv: speed_iv as u8,
            special_attack_iv: special_attack_iv as u8,
            special_defense_iv: special_defense_iv as u8,
        })
    }
}

impl<A: SizeContestPartyApi> SizeContestPokemonReader for PartySizeContestReader<'_, A> {
    type Error = PartySizeContestReaderError<A::Error>;

    fn read_size_contest_pokemon(
        &mut self,
        party_slot: u16,
    ) -> Result<SizeContestPokemonData, Self::Error> {
        self.resolve_party_slot(party_slot)?;
        let species_id = self
            .api
            .pokemon_get_value(party_slot, SizeContestPokemonField::Species)
            .map_err(PartySizeContestReaderError::Api)? as u16;
        let attributes = self.read_attributes(party_slot)?;

        Ok(SizeContestPokemonData {
            species_id,
            attributes,
        })
    }

    fn read_size_contest_attributes(
        &mut self,
        party_slot: u16,
    ) -> Result<SizeContestAttributes, Self::Error> {
        self.resolve_party_slot(party_slot)?;
        self.read_attributes(party_slot)
    }
}

/// Erros ao combinar dados do Pokémon com a tabela de alturas da Pokédex.
#[derive(Debug, PartialEq, Eq)]
pub enum SizeContestPartySlotError<E> {
    /// A implementação do leitor não conseguiu ler o slot da Party.
    PokemonData(E),
    /// A tabela de alturas não continha uma entrada válida para a espécie.
    PokedexData(PokedexHeightTableError),
}

/// Calcula o fator uniforme de 16 bits a partir da personalidade e dos IVs.
///
/// A fórmula preserva as operações XOR, as multiplicações inteiras e as
/// máscaras de quatro bits da rotina `CalcSizeFactor` do jogo.
#[must_use]
pub fn calc_size_factor(attributes: SizeContestAttributes) -> u16 {
    let personality = attributes.personality as u16;
    let hp = u16::from(attributes.hp_iv & 0x0F);
    let attack = u16::from(attributes.attack_iv & 0x0F);
    let defense = u16::from(attributes.defense_iv & 0x0F);
    let speed = u16::from(attributes.speed_iv & 0x0F);
    let special_attack = u16::from(attributes.special_attack_iv & 0x0F);
    let special_defense = u16::from(attributes.special_defense_iv & 0x0F);

    let high = ((attack ^ defense) * hp) ^ (personality & 0x00FF);
    let low = ((special_attack ^ special_defense) * speed) ^ (personality >> 8);

    (high << 8) | low
}

fn approximate_interval_index(size_factor: u16) -> usize {
    let mut index = 1;

    while index < NORMAL_APPROX_INTERVALS.len() - 1 {
        if size_factor < NORMAL_APPROX_INTERVALS[index].interval_start {
            return index - 1;
        }
        index += 1;
    }

    index
}

/// Converte o fator uniforme de 16 bits no multiplicador inteiro de tamanho.
///
/// A implementação mantém a divisão truncada e a aritmética intermediária de
/// 64 bits da rotina original. O resultado varia de 290 a 1725.
#[must_use]
pub fn calc_multiplier_from_size_factor(size_factor: u16) -> u64 {
    let interval = NORMAL_APPROX_INTERVALS[approximate_interval_index(size_factor)];
    let base = u64::from(interval.base);
    let divisor = u64::from(interval.divisor);
    let start = u64::from(interval.interval_start);

    let offset = u64::from(size_factor).wrapping_sub(start);
    base.wrapping_add(offset / divisor)
}

/// Calcula a medida em milímetros a partir da altura da Pokédex e do fator.
///
/// A altura recebida usa a unidade armazenada pela tabela da Pokédex. O
/// resultado reproduz `height * size_multiplier / 10`, com produto intermediário
/// de 64 bits e conversão final para u32 como no código original.
#[must_use]
pub fn calc_millimeter_size(pokedex_height: u32, size_factor: u16) -> u32 {
    let size_multiplier = calc_multiplier_from_size_factor(size_factor);
    let millimeter_size = (u64::from(pokedex_height) * size_multiplier) / 10;

    millimeter_size as u32
}

/// Converte milímetros em décimos de polegada, com o arredondamento do jogo.
///
/// A multiplicação e a soma usam wrap-around u32 para preservar a semântica
/// inteira da macro `MM_TO_TENTH_OF_INCH`.
#[must_use]
pub fn millimeters_to_tenth_of_inches(length_mm: u32) -> u32 {
    let scaled = length_mm.wrapping_mul(1_000) / 254;
    scaled.wrapping_add(5) / 10
}

/// Compacta uma data RTC no mesmo formato de `Date_EncodeParams` de Platinum.
///
/// Os campos ano, mês, dia e dia da semana correspondem a `RTCDate`. A função
/// não lê o relógio: o runtime continua responsável por fornecer uma data civil válida.
#[must_use]
pub const fn encode_tv_record_date(year: u32, month: u32, day: u32, weekday: u32) -> u32 {
    (year << 24) | ((month & 0xff) << 16) | ((day & 0xff) << 8) | weekday
}

/// Resultado da comparação do concurso após arredondar para décimos de polegada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeContestResult {
    /// A medida exibida é igual ao recorde armazenado.
    SameSize,
    /// A medida exibida supera o recorde armazenado.
    Larger,
    /// A medida exibida é menor que o recorde armazenado.
    Smaller,
}

/// Medidas intermediárias e resultado da avaliação do concurso.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeContestEvaluation {
    /// Fator calculado a partir da personalidade e dos IVs do Pokémon candidato.
    pub candidate_size_factor: u16,
    /// Fator de tamanho lido do recorde salvo.
    pub record_size_factor: u16,
    /// Medida candidata em milímetros.
    pub candidate_millimeters: u32,
    /// Medida do recorde em milímetros.
    pub record_millimeters: u32,
    /// Medida candidata arredondada em décimos de polegada.
    pub candidate_tenth_inches: u32,
    /// Medida do recorde arredondada em décimos de polegada.
    pub record_tenth_inches: u32,
    /// Resultado da comparação feita pelo jogo.
    pub result: SizeContestResult,
}

/// Avalia uma medida candidata contra o fator de recorde salvo.
///
/// Reproduz a comparação de `SizeContest_CalcResultForPartyMon`: as medidas
/// são calculadas em milímetros, convertidas para décimos de polegada e só
/// então comparadas. O chamador fornece a altura da Pokédex e o fator de
/// recorde obtido do save; esta função não lê nem altera o save.
#[must_use]
pub fn evaluate_size_contest(
    pokedex_height: u32,
    candidate_size_factor: u16,
    record_size_factor: u16,
) -> SizeContestEvaluation {
    let candidate_millimeters = calc_millimeter_size(pokedex_height, candidate_size_factor);
    let record_millimeters = calc_millimeter_size(pokedex_height, record_size_factor);
    let candidate_tenth_inches = millimeters_to_tenth_of_inches(candidate_millimeters);
    let record_tenth_inches = millimeters_to_tenth_of_inches(record_millimeters);

    let result = if candidate_tenth_inches == record_tenth_inches {
        SizeContestResult::SameSize
    } else if candidate_tenth_inches > record_tenth_inches {
        SizeContestResult::Larger
    } else {
        SizeContestResult::Smaller
    };

    SizeContestEvaluation {
        candidate_size_factor,
        record_size_factor,
        candidate_millimeters,
        record_millimeters,
        candidate_tenth_inches,
        record_tenth_inches,
        result,
    }
}

/// Avalia diretamente os atributos extraídos do Pokémon candidato.
///
/// Esta é a fronteira pura entre os dados do Pokémon e a regra de comparação.
/// O chamador ainda é responsável por obter os campos reais do Pokémon,
/// a altura da Pokédex e o fator de recorde armazenado no save.
#[must_use]
pub fn evaluate_size_contest_for_attributes(
    pokedex_height: u32,
    candidate_attributes: SizeContestAttributes,
    record_size_factor: u16,
) -> SizeContestEvaluation {
    let candidate_size_factor = calc_size_factor(candidate_attributes);
    evaluate_size_contest(pokedex_height, candidate_size_factor, record_size_factor)
}

/// Avalia um Pokémon candidato usando o recorde presente na página VarsFlags.
///
/// A página precisa ter sido isolada e validada pelo leitor de SaveData antes
/// de ser entregue a `VarsFlagsView`. A função não procura nem carrega a página.
#[must_use]
pub fn evaluate_size_contest_from_vars_flags(
    pokedex_height: u32,
    candidate_attributes: SizeContestAttributes,
    vars_flags: &VarsFlagsView<'_>,
) -> SizeContestEvaluation {
    evaluate_size_contest_for_attributes(
        pokedex_height,
        candidate_attributes,
        vars_flags.size_contest_record(),
    )
}

/// Avalia um Pokémon usando a tabela de altura da Pokédex e o recorde do save.
///
/// `pokedex_height_member_zero` deve conter os bytes já extraídos do membro 0
/// do NARC da Pokédex. O ID da espécie é usado como índice, como em
/// `Pokedex_HeightWeightData_Height`. A página VarsFlags deve ter sido isolada
/// pelo leitor de SaveData antes de ser entregue à visualização.
pub fn evaluate_size_contest_from_pokedex_member_zero(
    pokedex_height_member_zero: &[u8],
    species_id: u16,
    candidate_attributes: SizeContestAttributes,
    vars_flags: &VarsFlagsView<'_>,
) -> Result<SizeContestEvaluation, PokedexHeightTableError> {
    let heights = PokedexHeightTableView::new(pokedex_height_member_zero)?;
    let pokedex_height = heights.height_for_species(species_id)?;

    Ok(evaluate_size_contest_from_vars_flags(
        pokedex_height,
        candidate_attributes,
        vars_flags,
    ))
}

/// Avalia o slot da Party usando um leitor de Pokémon fornecido pelo runtime.
///
/// O leitor é responsável pelo acesso original à Party e a `Pokemon_GetValue`;
/// esta função compõe os dados retornados com o membro 0 da Pokédex e o
/// recorde já isolado na página VarsFlags.
pub fn evaluate_size_contest_for_party_slot<R: SizeContestPokemonReader>(
    reader: &mut R,
    party_slot: u16,
    pokedex_height_member_zero: &[u8],
    vars_flags: &VarsFlagsView<'_>,
) -> Result<SizeContestEvaluation, SizeContestPartySlotError<R::Error>> {
    let pokemon = reader
        .read_size_contest_pokemon(party_slot)
        .map_err(SizeContestPartySlotError::PokemonData)?;

    evaluate_size_contest_from_pokedex_member_zero(
        pokedex_height_member_zero,
        pokemon.species_id,
        pokemon.attributes,
        vars_flags,
    )
    .map_err(SizeContestPartySlotError::PokedexData)
}

/// Atualiza o fator salvo usando os atributos lidos de um slot da Party.
///
/// Mantém a operação de gravação separada da comparação, como
/// `SizeContest_UpdateRecordFromPartyMon` no código original.
pub fn update_size_contest_record_for_party_slot<R: SizeContestPokemonReader>(
    reader: &mut R,
    party_slot: u16,
    vars_flags: &mut VarsFlagsView<'_>,
) -> Result<u16, R::Error> {
    let attributes = reader.read_size_contest_attributes(party_slot)?;
    Ok(update_size_contest_record_from_attributes(
        vars_flags, attributes,
    ))
}

/// Avalia um slot da Party usando Party/Pokemon, VarsFlags e altura nativos fornecidos.
pub fn evaluate_native_size_contest_for_party_slot(
    native_api: &mut native_ffi::NativeSizeContestPartyApi<'_>,
    party_slot: u16,
    pokedex_height_member_zero: &[u8],
) -> Result<SizeContestEvaluation, NativeSizeContestEvaluationError> {
    let pokemon = {
        let mut reader = PartySizeContestReader::new(native_api);
        reader
            .read_size_contest_pokemon(party_slot)
            .map_err(NativeSizeContestEvaluationError::Pokemon)?
    };

    let vars_flags = native_api
        .vars_flags_mut()
        .map_err(NativeSizeContestEvaluationError::SaveData)?;

    evaluate_size_contest_from_pokedex_member_zero(
        pokedex_height_member_zero,
        pokemon.species_id,
        pokemon.attributes,
        &vars_flags,
    )
    .map_err(NativeSizeContestEvaluationError::Pokedex)
}

/// Avalia um slot da Party nativa usando a tabela de alturas carregada do NARC.
pub fn evaluate_native_size_contest_for_party_slot_with_pokedex_data(
    native_api: &mut native_ffi::NativeSizeContestPartyApi<'_>,
    party_slot: u16,
    pokedex_height_data: &crate::pokedex_height::PokedexHeightData,
) -> Result<SizeContestEvaluation, NativeSizeContestEvaluationError> {
    evaluate_native_size_contest_for_party_slot(
        native_api,
        party_slot,
        pokedex_height_data.member_zero(),
    )
}

/// Avalia um slot nativo e grava TV Records somente quando o tamanho supera o recorde.
pub fn evaluate_native_size_contest_and_save_tv_if_larger(
    native_api: &mut native_ffi::NativeSizeContestPartyApi<'_>,
    party_slot: u16,
    pokedex_height_data: &crate::pokedex_height::PokedexHeightData,
    callbacks: native_ffi::TvRecordsCallbacks,
) -> Result<NativeSizeContestGameplayOutcome, NativeSizeContestGameplayError> {
    let evaluation = evaluate_native_size_contest_for_party_slot_with_pokedex_data(
        native_api,
        party_slot,
        pokedex_height_data,
    )
    .map_err(NativeSizeContestGameplayError::Evaluation)?;

    let tv_segment_written = if evaluation.result == SizeContestResult::Larger {
        Some(
            native_api
                .save_records_pokemon_size(party_slot, evaluation.candidate_millimeters, callbacks)
                .map_err(NativeSizeContestGameplayError::TvRecord)?,
        )
    } else {
        None
    };

    Ok(NativeSizeContestGameplayOutcome {
        evaluation,
        tv_segment_written,
    })
}

/// Atualiza o recorde VarsFlags usando os atributos de um Pokémon da Party nativa.
///
/// Corresponde à operação de `SizeContest_UpdateRecordFromPartyMon`; não
/// executa os efeitos separados de TVSegment associados à comparação do concurso.
pub fn update_native_size_contest_record_for_party_slot(
    native_api: &mut native_ffi::NativeSizeContestPartyApi<'_>,
    party_slot: u16,
) -> Result<u16, NativeSizeContestRecordUpdateError> {
    let attributes = {
        let mut reader = PartySizeContestReader::new(native_api);
        reader
            .read_size_contest_attributes(party_slot)
            .map_err(NativeSizeContestRecordUpdateError::Pokemon)?
    };

    let mut vars_flags = native_api
        .vars_flags_mut()
        .map_err(NativeSizeContestRecordUpdateError::SaveData)?;
    Ok(update_size_contest_record_from_attributes(
        &mut vars_flags,
        attributes,
    ))
}

/// Calcula e grava o recorde do concurso a partir dos atributos de um Pokémon.
///
/// Reproduz a operação central de `SizeContest_UpdateRecordFromPartyMon`.
/// Retorna o fator gravado para que o chamador possa confirmar a atualização.
pub fn update_size_contest_record_from_attributes(
    vars_flags: &mut VarsFlagsView<'_>,
    attributes: SizeContestAttributes,
) -> u16 {
    let size_factor = calc_size_factor(attributes);
    vars_flags.set_size_contest_record(size_factor);
    size_factor
}

#[cfg(test)]
mod tests {
    use std::ffi::c_void;

    use super::{
        NORMAL_APPROX_INTERVALS, approximate_interval_index, calc_multiplier_from_size_factor,
    };

    #[repr(C)]
    struct TvRecordCallbackState {
        expected_entry: i32,
        validate_calls: u32,
        set_calls: u32,
        last_set_entry: i32,
    }

    #[allow(unsafe_code)]
    unsafe extern "C" fn test_tv_timestamp(_context: *mut c_void) -> u32 {
        0x1234_5678
    }

    #[allow(unsafe_code)]
    unsafe extern "C" fn test_tv_validate_checksum(
        save_data: *mut c_void,
        entry: i32,
        context: *mut c_void,
    ) -> i32 {
        if save_data.is_null() || context.is_null() {
            return 0;
        }
        // SAFETY: the test passes a live TvRecordCallbackState for the full C call.
        let state = unsafe { &mut *context.cast::<TvRecordCallbackState>() };
        state.validate_calls += 1;
        i32::from(entry == state.expected_entry)
    }

    #[allow(unsafe_code)]
    unsafe extern "C" fn test_tv_set_checksum(
        save_data: *mut c_void,
        entry: i32,
        context: *mut c_void,
    ) {
        if save_data.is_null() || context.is_null() {
            return;
        }
        // SAFETY: the test passes a live TvRecordCallbackState for the full C call.
        let state = unsafe { &mut *context.cast::<TvRecordCallbackState>() };
        state.set_calls += 1;
        state.last_set_entry = entry;
    }

    #[test]
    fn size_factor_matches_the_original_personality_and_iv_formula() {
        let attributes = super::SizeContestAttributes {
            personality: 0xDEAD_1234,
            hp_iv: 15,
            attack_iv: 5,
            defense_iv: 3,
            speed_iv: 9,
            special_attack_iv: 8,
            special_defense_iv: 7,
        };

        assert_eq!(super::calc_size_factor(attributes), 0x6E95);
    }

    #[test]
    fn size_factor_ignores_upper_personality_bits_and_iv_nibbles() {
        let baseline = super::SizeContestAttributes {
            personality: 0x0000_1234,
            hp_iv: 15,
            attack_iv: 5,
            defense_iv: 3,
            speed_iv: 9,
            special_attack_iv: 8,
            special_defense_iv: 7,
        };
        let decorated = super::SizeContestAttributes {
            personality: 0xABCD_1234,
            hp_iv: 0xFF,
            attack_iv: 0xF5,
            defense_iv: 0xF3,
            speed_iv: 0xF9,
            special_attack_iv: 0xF8,
            special_defense_iv: 0xF7,
        };

        assert_eq!(
            super::calc_size_factor(baseline),
            super::calc_size_factor(decorated)
        );
    }

    #[test]
    fn interval_switches_at_each_declared_boundary() {
        assert_eq!(approximate_interval_index(0), 0);

        for (index, interval) in NORMAL_APPROX_INTERVALS
            .iter()
            .enumerate()
            .skip(1)
            .take(NORMAL_APPROX_INTERVALS.len() - 3)
        {
            let boundary = interval.interval_start;
            assert_eq!(approximate_interval_index(boundary - 1), index - 1);
            assert_eq!(approximate_interval_index(boundary), index);
        }

        let wrap_boundary =
            NORMAL_APPROX_INTERVALS[NORMAL_APPROX_INTERVALS.len() - 2].interval_start;
        let final_boundary =
            NORMAL_APPROX_INTERVALS[NORMAL_APPROX_INTERVALS.len() - 1].interval_start;
        assert_eq!(approximate_interval_index(wrap_boundary - 1), 13);
        assert_eq!(approximate_interval_index(wrap_boundary), 15);
        assert_eq!(approximate_interval_index(final_boundary - 1), 15);
        assert_eq!(approximate_interval_index(final_boundary), 15);
        assert_eq!(approximate_interval_index(u16::MAX), 15);
    }

    #[test]
    fn preserves_unsigned_wraparound_at_the_penultimate_boundary() {
        assert_eq!(calc_multiplier_from_size_factor(65_410), 1_600);
        assert_eq!(calc_multiplier_from_size_factor(65_411), 1_601);
        assert_eq!(calc_multiplier_from_size_factor(65_509), 1_699);
        assert_eq!(calc_multiplier_from_size_factor(65_510), 1_700);
    }

    #[test]
    fn every_interval_start_returns_its_declared_base() {
        for interval in NORMAL_APPROX_INTERVALS {
            assert_eq!(
                calc_multiplier_from_size_factor(interval.interval_start),
                u64::from(interval.base)
            );
        }
    }

    #[test]
    fn matches_the_piecewise_reference_for_the_complete_u16_domain() {
        for size_factor in u16::MIN..=u16::MAX {
            let interval = NORMAL_APPROX_INTERVALS
                .iter()
                .rev()
                .find(|interval| size_factor >= interval.interval_start)
                .expect("a primeira faixa começa em zero");
            let expected = u64::from(interval.base)
                + (u64::from(size_factor) - u64::from(interval.interval_start))
                    / u64::from(interval.divisor);

            assert_eq!(
                calc_multiplier_from_size_factor(size_factor),
                expected,
                "fator {size_factor}"
            );
        }
    }

    #[test]
    fn millimeter_size_preserves_the_pokedex_height_scale_and_u64_product() {
        assert_eq!(super::calc_millimeter_size(17, 0), 493);
        assert_eq!(super::calc_millimeter_size(17, 32_710), 1_700);
        assert_eq!(super::calc_millimeter_size(17, u16::MAX), 2_932);
    }

    #[test]
    fn inch_conversion_matches_the_games_tenth_inch_rounding() {
        assert_eq!(super::millimeters_to_tenth_of_inches(0), 0);
        assert_eq!(super::millimeters_to_tenth_of_inches(25), 10);
        assert_eq!(super::millimeters_to_tenth_of_inches(254), 100);
        assert_eq!(super::millimeters_to_tenth_of_inches(1_700), 669);
    }

    #[test]
    fn tv_record_date_encoding_matches_upstream_date_encode_params() {
        assert_eq!(super::encode_tv_record_date(24, 12, 4, 2), 0x180C_0402);
        assert_eq!(super::encode_tv_record_date(0, 1, 1, 0), 0x0001_0100);
    }

    #[test]
    fn contest_can_evaluate_the_candidate_directly_from_personality_and_ivs() {
        let attributes = super::SizeContestAttributes {
            personality: 0xDEAD_1234,
            hp_iv: 15,
            attack_iv: 5,
            defense_iv: 3,
            speed_iv: 9,
            special_attack_iv: 8,
            special_defense_iv: 7,
        };
        let evaluation = super::evaluate_size_contest_for_attributes(17, attributes, 0x6E95);

        assert_eq!(evaluation.candidate_size_factor, 0x6E95);
        assert_eq!(evaluation.record_size_factor, 0x6E95);
        assert_eq!(evaluation.result, super::SizeContestResult::SameSize);
    }

    #[test]
    fn contest_compares_the_rounded_tenth_inch_measurement() {
        let evaluation = super::evaluate_size_contest(5, 350, 342);

        assert_eq!(evaluation.candidate_millimeters, 255);
        assert_eq!(evaluation.record_millimeters, 254);
        assert_eq!(evaluation.candidate_tenth_inches, 100);
        assert_eq!(evaluation.record_tenth_inches, 100);
        assert_eq!(evaluation.result, super::SizeContestResult::SameSize);
    }

    #[test]
    fn contest_reports_a_larger_measurement_after_rounding() {
        let evaluation = super::evaluate_size_contest(5, 358, 342);

        assert_eq!(evaluation.candidate_millimeters, 256);
        assert_eq!(evaluation.record_millimeters, 254);
        assert_eq!(evaluation.candidate_tenth_inches, 101);
        assert_eq!(evaluation.record_tenth_inches, 100);
        assert_eq!(evaluation.result, super::SizeContestResult::Larger);
    }

    #[test]
    fn contest_reports_a_smaller_measurement_after_rounding() {
        let evaluation = super::evaluate_size_contest(5, 342, 358);

        assert_eq!(evaluation.candidate_tenth_inches, 100);
        assert_eq!(evaluation.record_tenth_inches, 101);
        assert_eq!(evaluation.result, super::SizeContestResult::Smaller);
    }

    #[test]
    fn keeps_the_original_minimum_and_maximum_outputs() {
        assert_eq!(calc_multiplier_from_size_factor(0), 290);
        assert_eq!(calc_multiplier_from_size_factor(u16::MAX), 1_725);
    }

    #[test]
    fn evaluation_reads_the_record_from_the_validated_vars_flags_page() {
        let layout = crate::vars_flags::vars_flags_layout();
        let mut page = vec![0_u8; layout.page_size];
        let attributes = super::SizeContestAttributes {
            personality: 0x6601,
            hp_iv: 0,
            attack_iv: 0,
            defense_iv: 0,
            speed_iv: 0,
            special_attack_iv: 0,
            special_defense_iv: 0,
        };

        let evaluation = {
            let mut vars_flags =
                crate::vars_flags::VarsFlagsView::new(&mut page).expect("página VarsFlags");
            vars_flags.set_size_contest_record(342);
            super::evaluate_size_contest_from_vars_flags(5, attributes, &vars_flags)
        };

        assert_eq!(evaluation.candidate_size_factor, 358);
        assert_eq!(evaluation.record_size_factor, 342);
        assert_eq!(evaluation.candidate_millimeters, 256);
        assert_eq!(evaluation.record_millimeters, 254);
        assert_eq!(evaluation.result, super::SizeContestResult::Larger);
    }

    #[test]
    fn record_update_writes_the_factor_calculated_from_attributes() {
        let layout = crate::vars_flags::vars_flags_layout();
        let mut page = vec![0_u8; layout.page_size];
        let attributes = super::SizeContestAttributes {
            personality: 0x6601,
            hp_iv: 0,
            attack_iv: 0,
            defense_iv: 0,
            speed_iv: 0,
            special_attack_iv: 0,
            special_defense_iv: 0,
        };
        let mut vars_flags =
            crate::vars_flags::VarsFlagsView::new(&mut page).expect("página VarsFlags");

        let stored_factor =
            super::update_size_contest_record_from_attributes(&mut vars_flags, attributes);

        assert_eq!(stored_factor, 358);
        assert_eq!(vars_flags.size_contest_record(), stored_factor);
    }

    #[test]
    fn evaluation_uses_species_height_from_pokedex_member_zero_and_save_record() {
        let layout = crate::vars_flags::vars_flags_layout();
        let mut page = vec![0_u8; layout.page_size];
        let height_member: Vec<u8> = [0_u32, 5, 5, 5]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        let attributes = super::SizeContestAttributes {
            personality: 0x6601,
            hp_iv: 0,
            attack_iv: 0,
            defense_iv: 0,
            speed_iv: 0,
            special_attack_iv: 0,
            special_defense_iv: 0,
        };

        let evaluation = {
            let mut vars_flags =
                crate::vars_flags::VarsFlagsView::new(&mut page).expect("página VarsFlags");
            vars_flags.set_size_contest_record(342);
            super::evaluate_size_contest_from_pokedex_member_zero(
                &height_member,
                3,
                attributes,
                &vars_flags,
            )
            .expect("espécie presente na tabela")
        };

        assert_eq!(evaluation.candidate_size_factor, 358);
        assert_eq!(evaluation.record_size_factor, 342);
        assert_eq!(evaluation.candidate_millimeters, 256);
        assert_eq!(evaluation.record_millimeters, 254);
        assert_eq!(evaluation.result, super::SizeContestResult::Larger);
    }

    #[test]
    fn evaluation_rejects_species_missing_from_pokedex_member_zero() {
        let layout = crate::vars_flags::vars_flags_layout();
        let mut page = vec![0_u8; layout.page_size];
        let height_member = [0_u32, 5]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        let attributes = super::SizeContestAttributes {
            personality: 0,
            hp_iv: 0,
            attack_iv: 0,
            defense_iv: 0,
            speed_iv: 0,
            special_attack_iv: 0,
            special_defense_iv: 0,
        };
        let vars_flags =
            crate::vars_flags::VarsFlagsView::new(&mut page).expect("página VarsFlags");

        assert_eq!(
            super::evaluate_size_contest_from_pokedex_member_zero(
                &height_member,
                2,
                attributes,
                &vars_flags,
            ),
            Err(
                crate::pokedex_height::PokedexHeightTableError::SpeciesOutOfRange {
                    species_id: 2,
                    entry_count: 2,
                }
            )
        );
    }

    #[test]
    fn party_slot_reader_connects_species_height_and_saved_record() {
        struct FixtureReader {
            data: super::SizeContestPokemonData,
            requested_slot: Option<u16>,
        }

        impl super::SizeContestPokemonReader for FixtureReader {
            type Error = ();

            fn read_size_contest_pokemon(
                &mut self,
                party_slot: u16,
            ) -> Result<super::SizeContestPokemonData, Self::Error> {
                self.requested_slot = Some(party_slot);
                Ok(self.data)
            }
        }

        let layout = crate::vars_flags::vars_flags_layout();
        let mut page = vec![0_u8; layout.page_size];
        let height_member = [0_u32, 5, 5, 5]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        let mut reader = FixtureReader {
            data: super::SizeContestPokemonData {
                species_id: 3,
                attributes: super::SizeContestAttributes {
                    personality: 0x6601,
                    hp_iv: 0,
                    attack_iv: 0,
                    defense_iv: 0,
                    speed_iv: 0,
                    special_attack_iv: 0,
                    special_defense_iv: 0,
                },
            },
            requested_slot: None,
        };

        let evaluation = {
            let mut vars_flags =
                crate::vars_flags::VarsFlagsView::new(&mut page).expect("página VarsFlags");
            vars_flags.set_size_contest_record(342);
            super::evaluate_size_contest_for_party_slot(&mut reader, 2, &height_member, &vars_flags)
                .expect("slot, espécie e recorde válidos")
        };

        assert_eq!(reader.requested_slot, Some(2));
        assert_eq!(evaluation.candidate_size_factor, 358);
        assert_eq!(evaluation.record_size_factor, 342);
        assert_eq!(evaluation.result, super::SizeContestResult::Larger);
    }

    #[test]
    fn party_slot_record_update_uses_the_read_attributes() {
        struct FixtureReader(super::SizeContestPokemonData);

        impl super::SizeContestPokemonReader for FixtureReader {
            type Error = ();

            fn read_size_contest_pokemon(
                &mut self,
                _party_slot: u16,
            ) -> Result<super::SizeContestPokemonData, Self::Error> {
                Ok(self.0)
            }
        }

        let layout = crate::vars_flags::vars_flags_layout();
        let mut page = vec![0_u8; layout.page_size];
        let mut reader = FixtureReader(super::SizeContestPokemonData {
            species_id: 3,
            attributes: super::SizeContestAttributes {
                personality: 0x6601,
                hp_iv: 0,
                attack_iv: 0,
                defense_iv: 0,
                speed_iv: 0,
                special_attack_iv: 0,
                special_defense_iv: 0,
            },
        });
        let mut vars_flags =
            crate::vars_flags::VarsFlagsView::new(&mut page).expect("página VarsFlags");

        let stored_factor =
            super::update_size_contest_record_for_party_slot(&mut reader, 2, &mut vars_flags)
                .expect("slot válido");

        assert_eq!(stored_factor, 358);
        assert_eq!(vars_flags.size_contest_record(), 358);
    }
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum PartyApiTestError {
        PokemonField(super::SizeContestPokemonField),
    }

    struct RecordingPartyApi {
        requested_slots: Vec<u16>,
        requested_fields: Vec<super::SizeContestPokemonField>,
        fail_field: Option<super::SizeContestPokemonField>,
        current_count: i32,
        capacity: i32,
    }

    impl RecordingPartyApi {
        fn new() -> Self {
            Self {
                requested_slots: Vec::new(),
                requested_fields: Vec::new(),
                fail_field: None,
                current_count: 6,
                capacity: 6,
            }
        }
    }

    impl super::SizeContestPartyApi for RecordingPartyApi {
        type Error = PartyApiTestError;

        fn party_get_current_count(&mut self) -> Result<i32, Self::Error> {
            Ok(self.current_count)
        }

        fn party_get_capacity(&mut self) -> Result<i32, Self::Error> {
            Ok(self.capacity)
        }

        fn pokemon_get_value(
            &mut self,
            party_slot: u16,
            field: super::SizeContestPokemonField,
        ) -> Result<u32, Self::Error> {
            self.requested_slots.push(party_slot);
            self.requested_fields.push(field);
            if self.fail_field == Some(field) {
                return Err(PartyApiTestError::PokemonField(field));
            }

            Ok(match field {
                super::SizeContestPokemonField::Species => 25,
                super::SizeContestPokemonField::Personality => 0x1_1234,
                super::SizeContestPokemonField::HpIv => 0xF2,
                super::SizeContestPokemonField::AttackIv => 0xF5,
                super::SizeContestPokemonField::DefenseIv => 0xF3,
                super::SizeContestPokemonField::SpeedIv => 0xF9,
                super::SizeContestPokemonField::SpecialAttackIv => 0xF8,
                super::SizeContestPokemonField::SpecialDefenseIv => 0xF7,
            })
        }
    }

    #[test]
    fn party_api_adapter_reads_species_then_the_exact_size_attributes() {
        use super::SizeContestPokemonField as Field;

        let mut api = RecordingPartyApi::new();
        let data = {
            let mut reader = super::PartySizeContestReader::new(&mut api);
            super::SizeContestPokemonReader::read_size_contest_pokemon(&mut reader, 4)
                .expect("dados do Pokémon")
        };

        assert_eq!(api.requested_slots, [4; 8]);
        assert_eq!(
            api.requested_fields,
            [
                Field::Species,
                Field::Personality,
                Field::HpIv,
                Field::AttackIv,
                Field::DefenseIv,
                Field::SpeedIv,
                Field::SpecialAttackIv,
                Field::SpecialDefenseIv,
            ]
        );
        assert_eq!(data.species_id, 25);
        assert_eq!(
            data.attributes,
            super::SizeContestAttributes {
                personality: 0x1_1234,
                hp_iv: 2,
                attack_iv: 5,
                defense_iv: 3,
                speed_iv: 9,
                special_attack_iv: 8,
                special_defense_iv: 7,
            }
        );
    }

    #[test]
    fn party_record_update_does_not_read_species() {
        use super::SizeContestPokemonField as Field;

        let mut api = RecordingPartyApi::new();
        api.fail_field = Some(Field::Species);
        let layout = crate::vars_flags::vars_flags_layout();
        let mut page = vec![0_u8; layout.page_size];
        let mut vars_flags =
            crate::vars_flags::VarsFlagsView::new(&mut page).expect("página VarsFlags");
        let stored_factor = {
            let mut reader = super::PartySizeContestReader::new(&mut api);
            super::update_size_contest_record_for_party_slot(&mut reader, 3, &mut vars_flags)
                .expect("a rotina de atualização não consulta a espécie")
        };

        assert_eq!(api.requested_slots, [3; 7]);
        assert_eq!(
            api.requested_fields,
            [
                Field::Personality,
                Field::HpIv,
                Field::AttackIv,
                Field::DefenseIv,
                Field::SpeedIv,
                Field::SpecialAttackIv,
                Field::SpecialDefenseIv,
            ]
        );
        assert_eq!(
            stored_factor,
            super::calc_size_factor(super::SizeContestAttributes {
                personality: 0x1_1234,
                hp_iv: 2,
                attack_iv: 5,
                defense_iv: 3,
                speed_iv: 9,
                special_attack_iv: 8,
                special_defense_iv: 7,
            })
        );
        assert_eq!(vars_flags.size_contest_record(), stored_factor);
    }

    #[test]
    fn party_api_errors_stop_reads_and_leave_the_saved_record_unchanged() {
        use super::SizeContestPokemonField as Field;

        let mut api = RecordingPartyApi::new();
        api.fail_field = Some(Field::DefenseIv);
        let layout = crate::vars_flags::vars_flags_layout();
        let mut page = vec![0_u8; layout.page_size];
        let mut vars_flags =
            crate::vars_flags::VarsFlagsView::new(&mut page).expect("página VarsFlags");
        vars_flags.set_size_contest_record(0xBEEF);
        let result = {
            let mut reader = super::PartySizeContestReader::new(&mut api);
            super::update_size_contest_record_for_party_slot(&mut reader, 1, &mut vars_flags)
        };

        assert_eq!(
            result,
            Err(super::PartySizeContestReaderError::Api(
                PartyApiTestError::PokemonField(Field::DefenseIv)
            ))
        );
        assert_eq!(vars_flags.size_contest_record(), 0xBEEF);
        assert_eq!(
            api.requested_fields,
            [
                Field::Personality,
                Field::HpIv,
                Field::AttackIv,
                Field::DefenseIv,
            ]
        );
    }
    #[test]
    fn party_adapter_rejects_an_empty_or_out_of_range_slot_before_resolving_it() {
        let mut api = RecordingPartyApi::new();
        api.current_count = 2;
        api.capacity = 6;
        let result = {
            let mut reader = super::PartySizeContestReader::new(&mut api);
            super::SizeContestPokemonReader::read_size_contest_pokemon(&mut reader, 2)
        };

        assert_eq!(
            result,
            Err(super::PartySizeContestReaderError::SlotOutOfRange {
                slot: 2,
                current_count: 2,
                capacity: 6,
            })
        );
        assert!(api.requested_slots.is_empty());
        assert!(api.requested_fields.is_empty());
    }

    #[test]
    fn party_adapter_rejects_impossible_party_metadata_before_reading_a_slot() {
        let mut api = RecordingPartyApi::new();
        api.current_count = 7;
        api.capacity = 7;
        let result = {
            let mut reader = super::PartySizeContestReader::new(&mut api);
            super::SizeContestPokemonReader::read_size_contest_pokemon(&mut reader, 0)
        };

        assert_eq!(
            result,
            Err(super::PartySizeContestReaderError::InvalidPartyState {
                current_count: 7,
                capacity: 7,
            })
        );
        assert!(api.requested_slots.is_empty());
        assert!(api.requested_fields.is_empty());
    }

    #[test]
    fn party_adapter_rejects_negative_or_inconsistent_counts() {
        for (current_count, capacity) in [(-1, 6), (2, -1), (3, 2)] {
            let mut api = RecordingPartyApi::new();
            api.current_count = current_count;
            api.capacity = capacity;
            let result = {
                let mut reader = super::PartySizeContestReader::new(&mut api);
                super::SizeContestPokemonReader::read_size_contest_pokemon(&mut reader, 0)
            };

            assert_eq!(
                result,
                Err(super::PartySizeContestReaderError::InvalidPartyState {
                    current_count,
                    capacity,
                })
            );
            assert!(api.requested_slots.is_empty());
            assert!(api.requested_fields.is_empty());
        }
    }
    #[test]
    fn contest_fields_use_generated_pokemon_data_param_ids() {
        use super::SizeContestPokemonField as Field;

        assert_eq!(Field::Personality.upstream_data_param_id(), 0);
        assert_eq!(Field::Species.upstream_data_param_id(), 5);
        assert_eq!(Field::HpIv.upstream_data_param_id(), 70);
        assert_eq!(Field::AttackIv.upstream_data_param_id(), 71);
        assert_eq!(Field::DefenseIv.upstream_data_param_id(), 72);
        assert_eq!(Field::SpeedIv.upstream_data_param_id(), 73);
        assert_eq!(Field::SpecialAttackIv.upstream_data_param_id(), 74);
        assert_eq!(Field::SpecialDefenseIv.upstream_data_param_id(), 75);
    }

    #[test]
    #[allow(unsafe_code)]
    fn native_party_api_calls_the_pinned_upstream_function_table() {
        use std::ffi::c_void;
        use std::sync::Mutex;

        use super::SizeContestPokemonField as Field;
        use super::native_ffi::{NativeSizeContestPartyApi, SizeContestNativeFunctions};

        static REQUESTED_PARAMS: Mutex<Vec<i32>> = Mutex::new(Vec::new());
        static PARTY_SENTINEL: u8 = 0;
        static POKEMON_SENTINEL: u8 = 0;

        unsafe extern "C" fn save_data_get_party(_: *mut c_void) -> *mut c_void {
            (&PARTY_SENTINEL as *const u8).cast_mut().cast()
        }

        unsafe extern "C" fn party_get_current_count(_: *const c_void) -> i32 {
            6
        }

        unsafe extern "C" fn party_get_capacity(_: *const c_void) -> i32 {
            6
        }

        unsafe extern "C" fn party_get_pokemon_by_slot_index(
            _: *const c_void,
            slot: i32,
        ) -> *mut c_void {
            assert_eq!(slot, 4);
            (&POKEMON_SENTINEL as *const u8).cast_mut().cast()
        }

        unsafe extern "C" fn pokemon_get_value(
            _: *mut c_void,
            parameter: i32,
            _: *mut c_void,
        ) -> u32 {
            REQUESTED_PARAMS
                .lock()
                .expect("registro de parâmetros")
                .push(parameter);
            match parameter {
                5 => 25,
                0 => 0x1_1234,
                70 => 0xF2,
                71 => 0xF5,
                72 => 0xF3,
                73 => 0xF9,
                74 => 0xF8,
                75 => 0xF7,
                _ => 0,
            }
        }

        let functions = SizeContestNativeFunctions {
            save_data_get_party,
            party_get_current_count,
            party_get_capacity,
            party_get_pokemon_by_slot_index,
            pokemon_get_value,
        };
        let mut save_data_storage = 0_u32;
        let save_data = unsafe {
            super::native_ffi::SaveDataRef::from_raw(
                std::ptr::from_mut(&mut save_data_storage).cast(),
            )
        }
        .expect("ponteiro sentinela alinhado");
        let mut native_api =
            unsafe { NativeSizeContestPartyApi::from_save_data(save_data, functions) }
                .expect("Party nativa resolvida");
        REQUESTED_PARAMS.lock().expect("registro").clear();

        let data = {
            let mut reader = super::PartySizeContestReader::new(&mut native_api);
            super::SizeContestPokemonReader::read_size_contest_pokemon(&mut reader, 4)
                .expect("dados nativos do Pokémon")
        };

        assert_eq!(data.species_id, 25);
        assert_eq!(
            data.attributes,
            super::SizeContestAttributes {
                personality: 0x1_1234,
                hp_iv: 2,
                attack_iv: 5,
                defense_iv: 3,
                speed_iv: 9,
                special_attack_iv: 8,
                special_defense_iv: 7,
            }
        );
        assert_eq!(
            *REQUESTED_PARAMS.lock().expect("registro"),
            [
                Field::Species.upstream_data_param_id(),
                Field::Personality.upstream_data_param_id(),
                Field::HpIv.upstream_data_param_id(),
                Field::AttackIv.upstream_data_param_id(),
                Field::DefenseIv.upstream_data_param_id(),
                Field::SpeedIv.upstream_data_param_id(),
                Field::SpecialAttackIv.upstream_data_param_id(),
                Field::SpecialDefenseIv.upstream_data_param_id(),
            ]
        );
    }

    #[test]
    #[allow(unsafe_code)]
    fn native_party_api_rejects_invalid_slot_before_party_lookup() {
        use std::ffi::c_void;
        use std::sync::atomic::{AtomicUsize, Ordering};

        use super::NativePartyApiError;
        use super::SizeContestPartyApi;
        use super::SizeContestPokemonField as Field;
        use super::native_ffi::{
            NativeSizeContestPartyApi, SaveDataRef, SizeContestNativeFunctions,
        };

        static PARTY_LOOKUPS: AtomicUsize = AtomicUsize::new(0);
        static PARTY_SENTINEL: u8 = 0;

        unsafe extern "C" fn save_data_get_party(_: *mut c_void) -> *mut c_void {
            (&PARTY_SENTINEL as *const u8).cast_mut().cast()
        }
        unsafe extern "C" fn current_count(_: *const c_void) -> i32 {
            2
        }
        unsafe extern "C" fn capacity(_: *const c_void) -> i32 {
            6
        }
        unsafe extern "C" fn party_lookup(_: *const c_void, _: i32) -> *mut c_void {
            PARTY_LOOKUPS.fetch_add(1, Ordering::SeqCst);
            std::ptr::null_mut()
        }
        unsafe extern "C" fn pokemon_get_value(_: *mut c_void, _: i32, _: *mut c_void) -> u32 {
            0
        }

        let functions = SizeContestNativeFunctions {
            save_data_get_party,
            party_get_current_count: current_count,
            party_get_capacity: capacity,
            party_get_pokemon_by_slot_index: party_lookup,
            pokemon_get_value,
        };
        let mut save_data_storage = 0_u32;
        let save_data =
            unsafe { SaveDataRef::from_raw(std::ptr::from_mut(&mut save_data_storage).cast()) }
                .expect("ponteiro sentinela alinhado");
        let mut native_api =
            unsafe { NativeSizeContestPartyApi::from_save_data(save_data, functions) }
                .expect("Party válida");
        PARTY_LOOKUPS.store(0, Ordering::SeqCst);

        assert_eq!(
            native_api.pokemon_get_value(2, Field::Species),
            Err(NativePartyApiError::SlotOutOfRange {
                slot: 2,
                current_count: 2,
                capacity: 6,
            })
        );
        assert_eq!(PARTY_LOOKUPS.load(Ordering::SeqCst), 0);
    }

    #[test]
    #[allow(unsafe_code)]
    fn native_party_api_rejects_null_pokemon_before_get_value() {
        use std::ffi::c_void;
        use std::sync::atomic::{AtomicUsize, Ordering};

        use super::NativePartyApiError;
        use super::SizeContestPartyApi;
        use super::SizeContestPokemonField as Field;
        use super::native_ffi::{
            NativeSizeContestPartyApi, SaveDataRef, SizeContestNativeFunctions,
        };

        static GET_VALUE_CALLS: AtomicUsize = AtomicUsize::new(0);
        static PARTY_SENTINEL: u8 = 0;

        unsafe extern "C" fn save_data_get_party(_: *mut c_void) -> *mut c_void {
            (&PARTY_SENTINEL as *const u8).cast_mut().cast()
        }
        unsafe extern "C" fn current_count(_: *const c_void) -> i32 {
            1
        }
        unsafe extern "C" fn capacity(_: *const c_void) -> i32 {
            6
        }
        unsafe extern "C" fn party_lookup(_: *const c_void, _: i32) -> *mut c_void {
            std::ptr::null_mut()
        }
        unsafe extern "C" fn pokemon_get_value(_: *mut c_void, _: i32, _: *mut c_void) -> u32 {
            GET_VALUE_CALLS.fetch_add(1, Ordering::SeqCst);
            0
        }

        let functions = SizeContestNativeFunctions {
            save_data_get_party,
            party_get_current_count: current_count,
            party_get_capacity: capacity,
            party_get_pokemon_by_slot_index: party_lookup,
            pokemon_get_value,
        };
        let mut save_data_storage = 0_u32;
        let save_data =
            unsafe { SaveDataRef::from_raw(std::ptr::from_mut(&mut save_data_storage).cast()) }
                .expect("ponteiro sentinela alinhado");
        let mut native_api =
            unsafe { NativeSizeContestPartyApi::from_save_data(save_data, functions) }
                .expect("Party válida");
        GET_VALUE_CALLS.store(0, Ordering::SeqCst);

        assert_eq!(
            native_api.pokemon_get_value(0, Field::Species),
            Err(NativePartyApiError::NullPokemon { slot: 0 })
        );
        assert_eq!(GET_VALUE_CALLS.load(Ordering::SeqCst), 0);
    }

    #[test]
    #[allow(unsafe_code)]
    fn save_data_ref_rejects_null_and_misaligned_pointers() {
        use super::NativePartyApiError;
        use super::native_ffi::{SaveDataOpaque, SaveDataRef};

        assert!(matches!(
            unsafe { SaveDataRef::from_raw(std::ptr::null_mut()) },
            Err(NativePartyApiError::NullSaveData)
        ));

        let mut storage = [0_u32; 2];
        let misaligned = storage
            .as_mut_ptr()
            .cast::<u8>()
            .wrapping_add(1)
            .cast::<SaveDataOpaque>();
        assert!(matches!(
            unsafe { SaveDataRef::from_raw(misaligned) },
            Err(NativePartyApiError::MisalignedSaveData)
        ));
    }

    #[test]
    #[allow(unsafe_code)]
    fn linked_upstream_savedata_party_and_boxpokemon_functions_read_encrypted_fields() {
        use super::SizeContestPartyApi;
        use super::native_ffi::{
            FieldSystemRef, NativeSizeContestPartyApi, SizeContestNativeFunctions,
            TvRecordsCallbacks,
        };

        unsafe extern "C" {
            fn Arkeon_Pokeplatinum_InitializeSizeContestPokemon(
                pokemon: *mut std::ffi::c_void,
                personality: u32,
            ) -> i32;
        }

        let save_layout = super::native_ffi::upstream_save_data_layout();
        let field_system_layout = super::native_ffi::upstream_field_system_layout();
        let tv_layout = super::native_ffi::upstream_tv_broadcast_layout();
        assert!(field_system_layout.size > 0);
        assert!(field_system_layout.alignment.is_power_of_two());
        assert!(
            field_system_layout.save_data_offset + std::mem::size_of::<*mut c_void>()
                <= field_system_layout.size
        );
        assert!(tv_layout.size > 0);
        assert!(tv_layout.alignment.is_power_of_two());
        assert_eq!(tv_layout.pokemon_size_size, 12);
        assert_eq!(tv_layout.pokemon_size_alignment, 4);
        assert_eq!(tv_layout.species_offset, 0);
        assert_eq!(tv_layout.gender_offset, 2);
        assert_eq!(tv_layout.language_offset, 3);
        assert_eq!(tv_layout.met_game_offset, 4);
        assert_eq!(tv_layout.millimeters_offset, 8);
        assert!(tv_layout.segment_bytes_offset + 40 <= tv_layout.segment_instance_size);
        assert!(save_layout.tv_broadcast_table_entry > 0);
        assert_eq!(tv_layout.table_entry, save_layout.tv_broadcast_table_entry);
        assert!(save_layout.total_size > 0);
        assert!(save_layout.alignment.is_power_of_two());
        assert!(save_layout.body_data_offset < save_layout.total_size);
        assert!(save_layout.body_data_size > 0);
        assert!(
            save_layout.body_data_offset + save_layout.body_data_size <= save_layout.total_size
        );
        assert!(save_layout.page_info_offset < save_layout.total_size);
        assert!(save_layout.page_info_size > 0);
        assert!(
            save_layout.page_info_location_offset + std::mem::size_of::<u32>()
                <= save_layout.page_info_size
        );
        assert!(
            save_layout.page_info_size_offset + std::mem::size_of::<u32>()
                <= save_layout.page_info_size
        );

        let party_layout = super::native_ffi::upstream_party_layout();
        assert!(party_layout.size > 0);
        assert!(party_layout.alignment.is_power_of_two());
        assert_eq!(party_layout.capacity_offset + std::mem::size_of::<i32>(), 4);
        assert_eq!(
            party_layout.current_count_offset + std::mem::size_of::<i32>(),
            8
        );
        assert!(party_layout.pokemon_offset < party_layout.size);
        assert!(party_layout.pokemon_size > 0);
        assert!(party_layout.pokemon_alignment.is_power_of_two());

        let word_count = save_layout.total_size.div_ceil(std::mem::size_of::<u64>());
        let mut save_storage = vec![0_u64; word_count];
        let save_bytes = save_storage.as_mut_ptr().cast::<u8>();
        let party_entry_offset = save_layout.page_info_offset
            + save_layout.party_table_entry * save_layout.page_info_size;
        let party_location_field = party_entry_offset + save_layout.page_info_location_offset;
        let vars_flags_layout = crate::vars_flags::vars_flags_layout();
        let party_location = 0x100_usize;
        let vars_flags_location = (party_location + party_layout.size + 3) & !3;
        let vars_flags_entry_offset = save_layout.page_info_offset
            + save_layout.vars_flags_table_entry * save_layout.page_info_size;
        let vars_flags_location_field =
            vars_flags_entry_offset + save_layout.page_info_location_offset;
        let vars_flags_size_field = vars_flags_entry_offset + save_layout.page_info_size_offset;
        let tv_location = (vars_flags_location + vars_flags_layout.page_size + 3) & !3;
        let tv_entry_offset = save_layout.page_info_offset
            + save_layout.tv_broadcast_table_entry * save_layout.page_info_size;
        let tv_location_field = tv_entry_offset + save_layout.page_info_location_offset;
        let tv_size_field = tv_entry_offset + save_layout.page_info_size_offset;

        assert!(party_location + party_layout.size <= save_layout.body_data_size);
        assert!(vars_flags_location + vars_flags_layout.page_size <= save_layout.body_data_size);
        assert!(tv_location + tv_layout.size <= save_layout.body_data_size);
        assert!(party_location_field + std::mem::size_of::<u32>() <= save_layout.total_size);
        assert!(vars_flags_location_field + std::mem::size_of::<u32>() <= save_layout.total_size);
        assert!(vars_flags_size_field + std::mem::size_of::<u32>() <= save_layout.total_size);
        assert!(tv_location_field + std::mem::size_of::<u32>() <= save_layout.total_size);
        assert!(tv_size_field + std::mem::size_of::<u32>() <= save_layout.total_size);

        let body_data = unsafe { save_bytes.add(save_layout.body_data_offset) };
        let party_bytes = unsafe { body_data.add(party_location) };
        let vars_flags_bytes = unsafe { body_data.add(vars_flags_location) };
        let tv_broadcast_bytes = unsafe { body_data.add(tv_location) };
        // O pageInfo aponta para páginas distintas em posições não zero de body.data.
        unsafe {
            save_bytes
                .add(party_location_field)
                .cast::<u32>()
                .write(u32::try_from(party_location).expect("location cabe em u32"));
            save_bytes
                .add(vars_flags_location_field)
                .cast::<u32>()
                .write(u32::try_from(vars_flags_location).expect("location cabe em u32"));
            save_bytes.add(vars_flags_size_field).cast::<u32>().write(
                u32::try_from(vars_flags_layout.page_size).expect("página VarsFlags cabe em u32"),
            );
            save_bytes
                .add(tv_location_field)
                .cast::<u32>()
                .write(u32::try_from(tv_location).expect("location TV cabe em u32"));
            save_bytes
                .add(tv_size_field)
                .cast::<u32>()
                .write(u32::try_from(tv_layout.size).expect("página TV cabe em u32"));
            party_bytes
                .add(party_layout.capacity_offset)
                .cast::<i32>()
                .write(6);
            party_bytes
                .add(party_layout.current_count_offset)
                .cast::<i32>()
                .write(1);
            let vars_flags_page =
                std::slice::from_raw_parts_mut(vars_flags_bytes, vars_flags_layout.page_size);
            let record_offset = vars_flags_layout.size_contest_record_offset;
            vars_flags_page[record_offset..record_offset + 2].copy_from_slice(&0_u16.to_le_bytes());
        }

        let mut field_system_storage = vec![
            0_u64;
            field_system_layout
                .size
                .div_ceil(std::mem::size_of::<u64>())
        ];
        let field_system_bytes = field_system_storage.as_mut_ptr().cast::<u8>();
        unsafe {
            field_system_bytes
                .add(field_system_layout.save_data_offset)
                .cast::<*mut c_void>()
                .write(save_bytes.cast::<c_void>());
        }

        let expected_pokemon = unsafe {
            party_bytes
                .add(party_layout.pokemon_offset)
                .cast::<std::ffi::c_void>()
        };
        let personality = 12_u32 << 13;
        assert_eq!(
            unsafe {
                Arkeon_Pokeplatinum_InitializeSizeContestPokemon(expected_pokemon, personality)
            },
            1
        );

        let updated_factor = {
            let functions = SizeContestNativeFunctions::with_upstream_party_functions();
            // SAFETY: a fixture escreve o ponteiro SaveData no offset medido de FieldSystem.
            let field_system =
                unsafe { FieldSystemRef::from_raw(field_system_bytes.cast::<c_void>()) }
                    .expect("FieldSystem sintético alinhado conforme o layout C");
            let mut native_api =
                unsafe { NativeSizeContestPartyApi::from_field_system(field_system, functions) }
                    .expect("FieldSystem deve resolver seu SaveData e Party originais");

            assert_eq!(native_api.party_get_current_count(), Ok(1));
            assert_eq!(native_api.party_get_capacity(), Ok(6));
            let data = {
                let mut reader = super::PartySizeContestReader::new(&mut native_api);
                super::SizeContestPokemonReader::read_size_contest_pokemon(&mut reader, 0)
                    .expect("BoxPokemon descriptografado pelo getter upstream")
            };
            assert_eq!(data.species_id, 25);
            assert_eq!(
                data.attributes,
                super::SizeContestAttributes {
                    personality,
                    hp_iv: 1,
                    attack_iv: 2,
                    defense_iv: 3,
                    speed_iv: 4,
                    special_attack_iv: 5,
                    special_defense_iv: 6,
                }
            );
            let mut pokedex_height_member_zero = vec![0_u8; 26 * 4];
            let height_offset = 25 * 4;
            pokedex_height_member_zero[height_offset..height_offset + 4]
                .copy_from_slice(&17_u32.to_le_bytes());

            let member_size = pokedex_height_member_zero.len();
            let fat_size = 20_u32;
            let gmif_size = 8_u32 + u32::try_from(member_size).expect("membro cabe em u32");
            let narc_size = 0x10_u32 + fat_size + gmif_size;
            let mut pokedex_narc = Vec::with_capacity(narc_size as usize);
            pokedex_narc.extend_from_slice(b"NARC");
            pokedex_narc.extend_from_slice(&0xFFFE_u16.to_le_bytes());
            pokedex_narc.extend_from_slice(&0x0100_u16.to_le_bytes());
            pokedex_narc.extend_from_slice(&narc_size.to_le_bytes());
            pokedex_narc.extend_from_slice(&0x10_u16.to_le_bytes());
            pokedex_narc.extend_from_slice(&2_u16.to_le_bytes());
            pokedex_narc.extend_from_slice(b"BTAF");
            pokedex_narc.extend_from_slice(&fat_size.to_le_bytes());
            pokedex_narc.extend_from_slice(&1_u16.to_le_bytes());
            pokedex_narc.extend_from_slice(&0_u16.to_le_bytes());
            pokedex_narc.extend_from_slice(&0_u32.to_le_bytes());
            pokedex_narc.extend_from_slice(
                &u32::try_from(member_size)
                    .expect("membro cabe em u32")
                    .to_le_bytes(),
            );
            pokedex_narc.extend_from_slice(b"GMIF");
            pokedex_narc.extend_from_slice(&gmif_size.to_le_bytes());
            pokedex_narc.extend_from_slice(&pokedex_height_member_zero);
            let pokedex_height_data =
                crate::pokedex_height::PokedexHeightData::from_narc_bytes(&pokedex_narc)
                    .expect("NARC da Pokédex sintético e válido");

            let mut callback_state = TvRecordCallbackState {
                expected_entry: i32::try_from(tv_layout.table_entry)
                    .expect("ID TVBroadcast cabe em int C"),
                validate_calls: 0,
                set_calls: 0,
                last_set_entry: -1,
            };
            let gameplay = super::evaluate_native_size_contest_and_save_tv_if_larger(
                &mut native_api,
                0,
                &pokedex_height_data,
                TvRecordsCallbacks {
                    context: (&mut callback_state as *mut TvRecordCallbackState).cast(),
                    timestamp: test_tv_timestamp,
                    validate_checksum: test_tv_validate_checksum,
                    set_checksum: test_tv_set_checksum,
                },
            )
            .expect("a avaliação deve aplicar o efeito TV quando o candidato for maior");
            let evaluation = gameplay.evaluation;
            assert_eq!(gameplay.tv_segment_written, Some(true));
            assert_eq!(evaluation.result, super::SizeContestResult::Larger);
            assert_eq!(evaluation.record_size_factor, 0);
            assert_eq!(
                evaluation.candidate_size_factor,
                super::calc_size_factor(data.attributes)
            );
            assert_eq!(
                evaluation.candidate_millimeters,
                super::calc_millimeter_size(17, evaluation.candidate_size_factor)
            );

            assert_eq!(callback_state.validate_calls, 1);
            assert_eq!(callback_state.set_calls, 1);
            assert_eq!(callback_state.last_set_entry, callback_state.expected_entry);

            let records_slot = unsafe { tv_broadcast_bytes.add(tv_layout.records_program_offset) };
            let read_u8 = |offset: usize| unsafe { records_slot.add(offset).read() };
            let read_u32 = |offset: usize| unsafe {
                u32::from_le_bytes([
                    records_slot.add(offset).read(),
                    records_slot.add(offset + 1).read(),
                    records_slot.add(offset + 2).read(),
                    records_slot.add(offset + 3).read(),
                ])
            };
            assert_eq!(read_u8(tv_layout.segment_id_offset), 3);
            assert_eq!(read_u8(tv_layout.times_played_offset), 0);
            assert_eq!(read_u32(tv_layout.timestamp_offset), 0x1234_5678);
            let segment = unsafe { records_slot.add(tv_layout.segment_bytes_offset) };
            let segment_u16 = unsafe {
                u16::from_le_bytes([
                    segment.add(tv_layout.species_offset).read(),
                    segment.add(tv_layout.species_offset + 1).read(),
                ])
            };
            let read_segment_u32 = |offset: usize| unsafe {
                u32::from_le_bytes([
                    segment.add(offset).read(),
                    segment.add(offset + 1).read(),
                    segment.add(offset + 2).read(),
                    segment.add(offset + 3).read(),
                ])
            };
            let segment_u32 = read_segment_u32(tv_layout.millimeters_offset);
            assert_eq!(segment_u16, data.species_id);
            assert_eq!(segment_u32, evaluation.candidate_millimeters);

            // O jogo preserva um segmento idêntico enquanto ele ainda não foi exibido três vezes.
            unsafe { records_slot.add(tv_layout.times_played_offset).write(2) };
            let preserved = native_api
                .save_records_pokemon_size(
                    0,
                    evaluation.candidate_millimeters + 20,
                    TvRecordsCallbacks {
                        context: (&mut callback_state as *mut TvRecordCallbackState).cast(),
                        timestamp: test_tv_timestamp,
                        validate_checksum: test_tv_validate_checksum,
                        set_checksum: test_tv_set_checksum,
                    },
                )
                .expect("TVBroadcast deve preservar o segmento ainda não exibido três vezes");
            assert!(!preserved);
            assert_eq!(callback_state.validate_calls, 2);
            assert_eq!(callback_state.set_calls, 1);
            assert_eq!(read_u32(tv_layout.timestamp_offset), 0x1234_5678);
            assert_eq!(segment_u32, evaluation.candidate_millimeters);

            // Depois da terceira exibição, o mesmo segmento pode ser substituído.
            unsafe { records_slot.add(tv_layout.times_played_offset).write(3) };
            let replaced = native_api
                .save_records_pokemon_size(
                    0,
                    evaluation.candidate_millimeters + 40,
                    TvRecordsCallbacks {
                        context: (&mut callback_state as *mut TvRecordCallbackState).cast(),
                        timestamp: test_tv_timestamp,
                        validate_checksum: test_tv_validate_checksum,
                        set_checksum: test_tv_set_checksum,
                    },
                )
                .expect("TVBroadcast deve substituir um segmento já exibido três vezes");
            assert!(replaced);
            assert_eq!(callback_state.validate_calls, 3);
            assert_eq!(callback_state.set_calls, 2);
            assert_eq!(read_u8(tv_layout.times_played_offset), 0);
            assert_eq!(
                read_segment_u32(tv_layout.millimeters_offset),
                evaluation.candidate_millimeters + 40
            );

            let updated_factor =
                super::update_native_size_contest_record_for_party_slot(&mut native_api, 0)
                    .expect("recorde atualizado a partir dos dados reais da Party");
            assert_eq!(updated_factor, super::calc_size_factor(data.attributes));
            {
                let mut vars_flags = native_api
                    .vars_flags_mut()
                    .expect("VarsFlags continua resolvida pelo pageInfo do SaveData original");
                assert_eq!(vars_flags.size_contest_record(), updated_factor);
                vars_flags.set_size_contest_record(u16::MAX);
            }

            let smaller_gameplay = super::evaluate_native_size_contest_and_save_tv_if_larger(
                &mut native_api,
                0,
                &pokedex_height_data,
                TvRecordsCallbacks {
                    context: (&mut callback_state as *mut TvRecordCallbackState).cast(),
                    timestamp: test_tv_timestamp,
                    validate_checksum: test_tv_validate_checksum,
                    set_checksum: test_tv_set_checksum,
                },
            )
            .expect("um Pokémon menor não deve criar um segmento Records");
            assert_eq!(
                smaller_gameplay.evaluation.result,
                super::SizeContestResult::Smaller
            );
            assert_eq!(smaller_gameplay.tv_segment_written, None);
            assert_eq!(callback_state.validate_calls, 3);
            assert_eq!(callback_state.set_calls, 2);
            updated_factor
        };

        let saved_tv = unsafe { std::slice::from_raw_parts(tv_broadcast_bytes, tv_layout.size) };
        assert_eq!(
            saved_tv[tv_layout.records_program_offset + tv_layout.segment_id_offset],
            3
        );
        let saved_vars_flags =
            unsafe { std::slice::from_raw_parts(vars_flags_bytes, vars_flags_layout.page_size) };
        let record_offset = vars_flags_layout.size_contest_record_offset;
        assert_eq!(
            &saved_vars_flags[record_offset..record_offset + 2],
            &u16::MAX.to_le_bytes()
        );
        assert_ne!(updated_factor, u16::MAX);
    }

    #[test]
    #[allow(unsafe_code)]
    fn upstream_boxpokemon_accessor_preserves_all_32_block_shuffle_orders() {
        unsafe extern "C" {
            fn Arkeon_Pokeplatinum_TestBoxPokemonContestFields(
                personality: u32,
                values: *mut u32,
            ) -> i32;
        }

        for shuffle in 0_u32..32 {
            let personality = shuffle << 13;
            let mut values = [0_u32; 10];
            // SAFETY: o helper C escreve exatamente dez u32 no buffer fornecido.
            assert_eq!(
                unsafe {
                    Arkeon_Pokeplatinum_TestBoxPokemonContestFields(
                        personality,
                        values.as_mut_ptr(),
                    )
                },
                1
            );
            assert_eq!(
                values,
                [personality, 25, 1, 2, 3, 4, 5, 6, 0, 0],
                "falha na ordem de blocos selecionada pela personalidade {shuffle}"
            );
        }
    }

    #[test]
    #[allow(unsafe_code)]
    fn native_party_api_rejects_a_null_party() {
        use std::ffi::c_void;

        use super::NativePartyApiError;
        use super::native_ffi::{NativeSizeContestPartyApi, SizeContestNativeFunctions};

        unsafe extern "C" fn null_party(_: *mut c_void) -> *mut c_void {
            std::ptr::null_mut()
        }
        unsafe extern "C" fn unused_count(_: *const c_void) -> i32 {
            0
        }
        unsafe extern "C" fn unused_capacity(_: *const c_void) -> i32 {
            0
        }
        unsafe extern "C" fn unused_mon(_: *const c_void, _: i32) -> *mut c_void {
            std::ptr::null_mut()
        }
        unsafe extern "C" fn unused_value(_: *mut c_void, _: i32, _: *mut c_void) -> u32 {
            0
        }

        let functions = SizeContestNativeFunctions {
            save_data_get_party: null_party,
            party_get_current_count: unused_count,
            party_get_capacity: unused_capacity,
            party_get_pokemon_by_slot_index: unused_mon,
            pokemon_get_value: unused_value,
        };

        let mut save_data_storage = 0_u32;
        let save_data = unsafe {
            super::native_ffi::SaveDataRef::from_raw(
                std::ptr::from_mut(&mut save_data_storage).cast(),
            )
        }
        .expect("ponteiro sentinela alinhado");
        assert!(matches!(
            unsafe { NativeSizeContestPartyApi::from_save_data(save_data, functions) },
            Err(NativePartyApiError::NullParty)
        ));
    }
}
