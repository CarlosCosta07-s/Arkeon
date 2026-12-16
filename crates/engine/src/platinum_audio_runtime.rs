//! Sessão host que conecta os controles de áudio de Platinum à saída SDAT/SSEQ.
//!
//! A sessão usa implementações Arkeon próprias e dados SDAT fornecidos pelo
//! chamador. Ela não declara compatibilidade ABI Nitro/NNS nem substitui o
//! driver ARM7; os símbolos NNS só poderão ser ligados após essa integração.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{Read, Seek};

use arkeon_cartridge::{
    SdatArchive, SdatGroupError, SdatGroupResource, SdatInfo, SdatMetadataError, SdatRecordKind,
    SdatSymbols,
};
use arkeon_ds_services::{
    PlatinumAudioError, PlatinumAudioHandle, PlatinumAudioPlayerState, PlatinumAudioSequence,
    PlatinumAudioService,
};

use crate::nitro_fs_runtime::{NitroFsRuntime, NitroFsRuntimeError};

/// Caminho lógico usado pelo código original de SoundSystem_Init.
pub const PLATINUM_SOUND_ARCHIVE_PATH: &str = "data/sound/pl_sound_data.sdat";

/// Caminho físico encontrado no FNT da ROM Pokémon Platinum USA Rev. 1.
pub const PLATINUM_SOUND_ARCHIVE_REV1_FNT_PATH: &str =
    "arc/tr_ai/graphic/mmodel/pl_sound_data.sdat";

/// Limite defensivo de memória para a cópia do SDAT a partir do cartucho.
pub const PLATINUM_SOUND_ARCHIVE_MAX_SIZE: usize = 64 * 1024 * 1024;

const PLATINUM_SOUND_ARCHIVE_CANDIDATE_PATHS: &[&str] = &[
    PLATINUM_SOUND_ARCHIVE_PATH,
    PLATINUM_SOUND_ARCHIVE_REV1_FNT_PATH,
];

fn select_platinum_sound_archive_path(
    mut path_exists: impl FnMut(&str) -> bool,
) -> Option<&'static str> {
    PLATINUM_SOUND_ARCHIVE_CANDIDATE_PATHS
        .iter()
        .copied()
        .find(|path| path_exists(path))
}

/// Resolve o nome que está realmente presente na FAT/FNT desta ROM.
///
/// Mantém o caminho lógico original como primeira escolha e reconhece o
/// caminho físico usado pela revisão USA Rev. 1 quando a FNT não contém o alias.
#[must_use]
pub fn platinum_sound_archive_rom_path<R>(
    nitro_fs: &NitroFsRuntime<'_, R>,
) -> Option<&'static str>
where
    R: Read + Seek + Send,
{
    select_platinum_sound_archive_path(|path| nitro_fs.files().file_id_by_path(path).is_some())
}

/// Lê o SDAT original do ROM para um buffer de propriedade do chamador.
///
/// O buffer retornado deve permanecer vivo enquanto PlatinumAudioRuntime o
/// utilizar. A resolução considera o caminho lógico de Platinum e o caminho
/// físico observado no FNT de Platinum USA Rev. 1. A função apenas lê o SDAT;
/// não simula NNS_SndArcInit, não cria o heap NNS nem inicia a reprodução.
pub fn read_platinum_sound_archive<R>(
    nitro_fs: &NitroFsRuntime<'_, R>,
) -> Result<Vec<u8>, NitroFsRuntimeError>
where
    R: Read + Seek + Send,
{
    let path = platinum_sound_archive_rom_path(nitro_fs).unwrap_or(PLATINUM_SOUND_ARCHIVE_PATH);
    nitro_fs.read_rom_file_by_path(path, PLATINUM_SOUND_ARCHIVE_MAX_SIZE)
}

use crate::audio_output::{AudioEngineOutputSession, AudioOutputError};
use crate::audio_sequence::{
    AudioSequencePreparationError, prepare_sdat_sequence_into_output_from_archive,
};
use crate::platinum_audio_scene::{PlatinumAudioSceneController, PlatinumAudioSceneDecision};

/// Erros da sessão host de áudio Platinum.
#[derive(Debug)]
pub enum PlatinumAudioRuntimeError {
    /// Uma transição de controle de player ou handle foi recusada.
    Service(PlatinumAudioError),
    /// O nome solicitado não existe no bloco SYMB do SDAT.
    SequenceSymbolUnavailable {
        /// Nome da sequência solicitado pelo chamador.
        name: String,
    },
    /// O índice não cabe no identificador INFO SEQ de 16 bits.
    SequenceIndexOutOfRange(usize),
    /// O player foi registrado, mas seu owner não pôde ser consultado.
    SequenceTrackMaskUnavailable {
        /// Identificador exclusivo do owner no mixer host.
        output_owner: u64,
    },
    /// O bloco SYMB opcional do SDAT não pôde ser indexado.
    Symbols(SdatMetadataError),
    /// O grupo solicitado não pôde ser resolvido através das tabelas INFO/FAT.
    Group(SdatGroupError),
    /// O nome de grupo solicitado não existe no bloco SYMB.
    GroupSymbolUnavailable {
        /// Nome do grupo solicitado pelo chamador.
        name: String,
    },
    /// O SoundSystem host já foi inicializado nesta sessão.
    SoundSystemAlreadyInitialized,
    /// O SoundSystem host ainda não foi inicializado nesta sessão.
    SoundSystemNotInitialized,
    /// O SDAT/SSEQ ou seus instrumentos não puderam ser preparados.
    Sequence(AudioSequencePreparationError),
    /// Os controles ou a saída PCM falharam.
    Output(AudioOutputError),
}

impl Display for PlatinumAudioRuntimeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Service(error) => write!(formatter, "controle de áudio Platinum: {error}"),
            Self::SequenceSymbolUnavailable { name } => {
                write!(
                    formatter,
                    "símbolo de sequência SDAT não encontrado: {name}"
                )
            }
            Self::SequenceIndexOutOfRange(index) => {
                write!(formatter, "índice INFO SEQ fora de 0..=65535: {index}")
            }
            Self::SequenceTrackMaskUnavailable { output_owner } => write!(
                formatter,
                "máscara de trilhas indisponível para o owner de áudio {output_owner}"
            ),
            Self::Symbols(error) => write!(formatter, "símbolos SDAT: {error}"),
            Self::Group(error) => write!(formatter, "grupo SDAT: {error}"),
            Self::GroupSymbolUnavailable { name } => {
                write!(formatter, "símbolo de grupo SDAT não encontrado: {name}")
            }
            Self::SoundSystemAlreadyInitialized => {
                formatter.write_str("SoundSystem host já foi inicializado nesta sessão")
            }
            Self::SoundSystemNotInitialized => {
                formatter.write_str("SoundSystem host ainda não foi inicializado nesta sessão")
            }
            Self::Sequence(error) => write!(formatter, "preparação da sequência: {error}"),
            Self::Output(error) => write!(formatter, "saída de áudio Platinum: {error}"),
        }
    }
}

impl Error for PlatinumAudioRuntimeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Service(error) => Some(error),
            Self::Symbols(error) => Some(error),
            Self::Group(error) => Some(error),
            Self::Sequence(error) => Some(error),
            Self::Output(error) => Some(error),
            Self::SequenceSymbolUnavailable { .. }
            | Self::GroupSymbolUnavailable { .. }
            | Self::SoundSystemAlreadyInitialized
            | Self::SoundSystemNotInitialized
            | Self::SequenceIndexOutOfRange(_)
            | Self::SequenceTrackMaskUnavailable { .. } => None,
        }
    }
}

impl From<PlatinumAudioError> for PlatinumAudioRuntimeError {
    fn from(error: PlatinumAudioError) -> Self {
        Self::Service(error)
    }
}

impl From<AudioSequencePreparationError> for PlatinumAudioRuntimeError {
    fn from(error: AudioSequencePreparationError) -> Self {
        Self::Sequence(error)
    }
}

impl From<AudioOutputError> for PlatinumAudioRuntimeError {
    fn from(error: AudioOutputError) -> Self {
        Self::Output(error)
    }
}

#[derive(Debug, Clone, Copy)]
struct ActiveSequence {
    handle: PlatinumAudioHandle,
    output_owner: u64,
}

#[derive(Debug)]
struct PreparedSdatGroup<'a> {
    group_index: usize,
    resources: Vec<SdatGroupResource<'a>>,
}

/// Sessão de áudio por jogo, com estado de controles e mixer compartilhado.
///
/// Os bytes SDAT devem permanecer vivos enquanto a sessão existir. A resolução
/// de recursos ocorre ao iniciar uma sequência, fora do callback de áudio.
pub struct PlatinumAudioRuntime<'a> {
    archive: SdatArchive<'a>,
    info: SdatInfo<'a>,
    symbols: Option<SdatSymbols<'a>>,
    sample_rate: u32,
    service: PlatinumAudioService,
    output: AudioEngineOutputSession<'a>,
    sequences: Vec<ActiveSequence>,
    prepared_groups: Vec<PreparedSdatGroup<'a>>,
    sound_system_initialized: bool,
    scene_controller: PlatinumAudioSceneController,
}

impl<'a> PlatinumAudioRuntime<'a> {
    /// Valida o SDAT e indexa suas tabelas INFO uma vez para toda a sessão.
    ///
    /// A resolução de SSEQ/SBNK/SWAR/SWAV de cada sequência continua ocorrendo
    /// fora do callback, mas não reinterpreta o contêiner SDAT inteiro.
    pub fn new(sdat_bytes: &'a [u8], sample_rate: u32) -> Result<Self, PlatinumAudioRuntimeError> {
        if sample_rate == 0 {
            return Err(PlatinumAudioRuntimeError::Sequence(
                AudioSequencePreparationError::ZeroOutputSampleRate,
            ));
        }
        let archive =
            SdatArchive::parse(sdat_bytes).map_err(AudioSequencePreparationError::from)?;
        let info = archive
            .parse_info()
            .map_err(AudioSequencePreparationError::from)?;
        let symbols = archive
            .parse_symbols()
            .map_err(PlatinumAudioRuntimeError::Symbols)?;
        let mut service = PlatinumAudioService::new();
        service.initialize();
        // Estes estados representam disponibilidade no runtime host. Não são
        // handles de heap NNS nem confirmação de inicialização do driver ARM7.
        service.set_heap_ready(true)?;
        service.set_archive_ready(true)?;
        Ok(Self {
            archive,
            info,
            symbols,
            sample_rate,
            service,
            output: AudioEngineOutputSession::new(),
            sequences: Vec::new(),
            prepared_groups: Vec::new(),
            sound_system_initialized: false,
            scene_controller: PlatinumAudioSceneController::new(),
        })
    }

    /// Resolve o índice INFO SEQ pelo nome exato presente no bloco SYMB.
    ///
    /// Retorna None quando SYMB não existe, o slot não tem nome ou o índice
    /// não cabe no identificador de sequência de 16 bits.
    #[must_use]
    pub fn sequence_index_by_name(&self, name: &str) -> Option<u16> {
        self.symbol_index(SdatRecordKind::Sequence, name)
    }

    /// Resolve o índice INFO GROUP pelo nome exato presente no bloco SYMB.
    #[must_use]
    pub fn group_index_by_name(&self, name: &str) -> Option<u16> {
        self.symbol_index(SdatRecordKind::Group, name)
    }

    fn symbol_index(&self, kind: SdatRecordKind, name: &str) -> Option<u16> {
        let table = self.symbols.as_ref()?.table(kind)?;
        for index in 0..table.slot_count() {
            if table.entry(index).and_then(|entry| entry.name()) == Some(name) {
                return u16::try_from(index).ok();
            }
        }
        None
    }

    /// Inicia uma sequência pelo nome exato registrado no SYMB do SDAT.
    ///
    /// Usa os índices validados na criação da sessão e delega a preparação
    /// SSEQ/instrumentos ao mesmo caminho do início por índice.
    pub fn start_sequence_by_name(
        &mut self,
        name: &str,
        player_no: u8,
    ) -> Result<PlatinumAudioHandle, PlatinumAudioRuntimeError> {
        let sequence_index = self.sequence_index_by_name(name).ok_or_else(|| {
            PlatinumAudioRuntimeError::SequenceSymbolUnavailable {
                name: name.to_owned(),
            }
        })?;
        self.start_sequence(usize::from(sequence_index), player_no)
    }

    /// Resolve os membros de um GROUP pelas tabelas INFO e FAT.
    ///
    /// O retorno fornece fatias dos recursos do archive. Isto valida a
    /// composição do grupo; não representa alocação em heap NNS nem confirma
    /// que NNS_SndArcLoadGroup foi executado.
    pub fn resolve_group(
        &self,
        group_index: usize,
    ) -> Result<Vec<SdatGroupResource<'a>>, PlatinumAudioRuntimeError> {
        self.archive
            .resolve_group(&self.info, group_index)
            .map_err(PlatinumAudioRuntimeError::Group)
    }

    /// Prepara e retém os descritores de recursos de um GROUP pelo índice INFO.
    ///
    /// Os recursos permanecem emprestados do SDAT da sessão; não são copiados
    /// para um heap NNS nem registrados como handles NitroSystem. Repetir a
    /// operação para o mesmo grupo reutiliza os descritores já preparados.
    pub fn prepare_group(
        &mut self,
        group_index: usize,
    ) -> Result<usize, PlatinumAudioRuntimeError> {
        if let Some(prepared) = self
            .prepared_groups
            .iter()
            .find(|prepared| prepared.group_index == group_index)
        {
            return Ok(prepared.resources.len());
        }

        let resources = self.resolve_group(group_index)?;
        let resource_count = resources.len();
        self.prepared_groups.push(PreparedSdatGroup {
            group_index,
            resources,
        });
        Ok(resource_count)
    }

    /// Prepara um GROUP usando o nome exacto do bloco SYMB.
    pub fn prepare_group_by_name(
        &mut self,
        name: &str,
    ) -> Result<usize, PlatinumAudioRuntimeError> {
        let group_index = self.group_index_by_name(name).ok_or_else(|| {
            PlatinumAudioRuntimeError::GroupSymbolUnavailable {
                name: name.to_owned(),
            }
        })?;
        self.prepare_group(usize::from(group_index))
    }

    /// Inicializa a adaptação host chamada por NitroMain::SoundSystem_Init.
    ///
    /// A sessão prepara GROUP_GLOBAL pelos metadados reais do SDAT e retém seus
    /// descritores emprestados. Isto não cria heap NNS, NNSSndArc nem driver ARM7;
    /// o host continua responsável por bind, saída PCM e diagnóstico de status.
    pub fn initialize_sound_system(&mut self) -> Result<usize, PlatinumAudioRuntimeError> {
        if self.sound_system_initialized {
            return Err(PlatinumAudioRuntimeError::SoundSystemAlreadyInitialized);
        }
        let persistent_group_count = self.prepare_group_by_name("GROUP_GLOBAL")?;
        self.sound_system_initialized = true;
        Ok(persistent_group_count)
    }

    /// Avança o plano de controle host chamado por NitroMain::SoundSystem_Tick.
    ///
    /// Este tick não substitui NNS_SndMain, a atualização original de fades,
    /// captura MIC ou tarefas de cries; a renderização PCM host é separada.
    pub fn tick_sound_system(&mut self) -> Result<u64, PlatinumAudioRuntimeError> {
        if !self.sound_system_initialized {
            return Err(PlatinumAudioRuntimeError::SoundSystemNotInitialized);
        }
        self.service
            .tick()
            .map_err(PlatinumAudioRuntimeError::Service)
    }

    /// Indica se a adaptação host de SoundSystem_Init concluiu nesta sessão.
    #[must_use]
    pub const fn is_sound_system_initialized(&self) -> bool {
        self.sound_system_initialized
    }

    /// Consulta quantos recursos o runtime reteve para um grupo preparado.
    #[must_use]
    pub fn prepared_group_resource_count(&self, group_index: usize) -> Option<usize> {
        self.prepared_groups
            .iter()
            .find(|prepared| prepared.group_index == group_index)
            .map(|prepared| prepared.resources.len())
    }

    /// Retorna um descritor emprestado de recurso de um grupo preparado.
    #[must_use]
    pub fn prepared_group_resource(
        &self,
        group_index: usize,
        member_index: usize,
    ) -> Option<SdatGroupResource<'a>> {
        self.prepared_groups
            .iter()
            .find(|prepared| prepared.group_index == group_index)?
            .resources
            .get(member_index)
            .copied()
    }

    /// Registra e inicia uma sequência SDAT no player Platinum solicitado.
    ///
    /// Se parsing, resolução de instrumentos ou registro no mixer falhar, o
    /// handle lógico recém-reservado é liberado antes de retornar o erro.
    pub fn start_sequence(
        &mut self,
        sequence_index: usize,
        player_no: u8,
    ) -> Result<PlatinumAudioHandle, PlatinumAudioRuntimeError> {
        let sequence_id = u16::try_from(sequence_index)
            .map_err(|_| PlatinumAudioRuntimeError::SequenceIndexOutOfRange(sequence_index))?;
        let output_owner = prepare_sdat_sequence_into_output_from_archive(
            &mut self.output,
            &self.archive,
            &self.info,
            sequence_index,
            player_no,
            self.sample_rate,
        )
        .map_err(PlatinumAudioRuntimeError::Sequence)?;

        // O parser SSEQ sabe quais trilhas foram abertas; registrar sempre
        // u16::MAX no plano de controle mascara a ocupação real da sequência.
        let Some(track_mask) = self.output.sequence_track_mask(output_owner) else {
            let _ = self.output.stop_sequence(output_owner);
            return Err(PlatinumAudioRuntimeError::SequenceTrackMaskUnavailable { output_owner });
        };
        let handle = match self
            .service
            .start_sequence(sequence_id, player_no, track_mask)
        {
            Ok(handle) => handle,
            Err(error) => {
                let _ = self.output.stop_sequence(output_owner);
                return Err(PlatinumAudioRuntimeError::Service(error));
            }
        };

        self.sequences.push(ActiveSequence {
            handle,
            output_owner,
        });
        if let Err(error) = self.output.sync_player_controls(&self.service, player_no) {
            let _ = self.service.stop_sequence(handle);
            let _ = self.output.stop_sequence(output_owner);
            let _ = self.sequences.pop();
            return Err(PlatinumAudioRuntimeError::Output(error));
        }
        Ok(handle)
    }

    /// Para uma sequência iniciada por este runtime e libera seu handle.
    ///
    /// Retorna true se o mixer ainda tinha a sequência ativa. O handle lógico
    /// pode continuar válido no serviço após o término PCM natural.
    pub fn stop_sequence(
        &mut self,
        handle: PlatinumAudioHandle,
    ) -> Result<bool, PlatinumAudioRuntimeError> {
        self.service.stop_sequence(handle)?;
        let Some(index) = self
            .sequences
            .iter()
            .position(|active| active.handle == handle)
        else {
            return Ok(false);
        };
        let active = self.sequences.swap_remove(index);
        Ok(self.output.stop_sequence(active.output_owner))
    }

    /// Para todas as instâncias da sequência indicada e libera seus handles.
    pub fn stop_sequence_by_id(
        &mut self,
        sequence_id: u16,
    ) -> Result<usize, PlatinumAudioRuntimeError> {
        self.stop_matching_sequences(|sequence| sequence.sequence_id == sequence_id)
    }

    /// Para todas as sequências associadas ao player indicado.
    pub fn stop_sequences_by_player(
        &mut self,
        player_no: u8,
    ) -> Result<usize, PlatinumAudioRuntimeError> {
        self.stop_matching_sequences(|sequence| sequence.player_no == player_no)
    }

    /// Para todas as sequências ativas nesta sessão.
    pub fn stop_all_sequences(&mut self) -> Result<usize, PlatinumAudioRuntimeError> {
        self.stop_matching_sequences(|_| true)
    }

    fn stop_matching_sequences(
        &mut self,
        mut predicate: impl FnMut(PlatinumAudioSequence) -> bool,
    ) -> Result<usize, PlatinumAudioRuntimeError> {
        let handles = self
            .sequences
            .iter()
            .filter_map(|active| {
                self.service
                    .sequence(active.handle)
                    .filter(|sequence| predicate(*sequence))
                    .map(|_| active.handle)
            })
            .collect::<Vec<_>>();
        let stopped_count = handles.len();
        for handle in handles {
            self.stop_sequence(handle)?;
        }
        Ok(stopped_count)
    }

    /// Aplica o mesmo estado de player ao serviço Platinum e às vozes do mixer.
    pub fn set_player_controls(
        &mut self,
        player_no: u8,
        state: PlatinumAudioPlayerState,
    ) -> Result<(), PlatinumAudioRuntimeError> {
        self.output
            .update_player_controls(&mut self.service, player_no, state)?;
        Ok(())
    }

    /// Renderiza PCM float estéreo normalizado para o dispositivo host.
    ///
    /// O processamento do bloco usa memória de stack e não lê o arquivo SDAT.
    pub fn render_f32(
        &mut self,
        output_stereo: &mut [f32],
    ) -> Result<usize, PlatinumAudioRuntimeError> {
        self.output
            .render_f32(output_stereo)
            .map_err(PlatinumAudioRuntimeError::Output)
    }

    /// Atualiza o estado principal/subcena e devolve a rota Platinum observada.
    ///
    /// A decisão informa se a solicitação é repetida e qual ação de cena o
    /// dispatcher precisa executar. Carregamento SDAT, configuração de canais,
    /// fades e início de BGM ainda são operações explícitas do host.
    pub fn request_scene_transition(
        &mut self,
        scene: u8,
        bgm_id: u16,
    ) -> PlatinumAudioSceneDecision {
        self.scene_controller.request(scene, bgm_id)
    }

    /// Número de sequências atualmente registradas no mixer compartilhado.
    #[must_use]
    pub fn active_sequence_count(&self) -> usize {
        self.output.active_sequence_count()
    }

    /// Taxa de amostragem PCM configurada para esta sessão.
    #[must_use]
    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Número de canais físicos ocupados no mixer de 16 canais.
    #[must_use]
    pub fn occupied_channel_count(&self) -> usize {
        self.output.occupied_channel_count()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PLATINUM_SOUND_ARCHIVE_PATH, PLATINUM_SOUND_ARCHIVE_REV1_FNT_PATH, PlatinumAudioRuntime,
        PlatinumAudioRuntimeError, select_platinum_sound_archive_path,
    };
    use crate::audio_sequence::AudioSequencePreparationError;
    use arkeon_cartridge::{SdatGroupResourceKind, SdatRecordKind};

    fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn align4(bytes: &mut Vec<u8>) {
        while !bytes.len().is_multiple_of(4) {
            bytes.push(0);
        }
    }

    fn new_block(signature: &[u8; 4]) -> Vec<u8> {
        // INFO/SYMB reserve 0x40 bytes for their fixed header and eight
        // relative table offsets, matching SDAT_METADATA_HEADER_SIZE.
        let mut block = vec![0; 0x40];
        block[..4].copy_from_slice(signature);
        put_u32(&mut block, 4, 0x40);
        block
    }

    fn finish_block(block: &mut [u8]) {
        let size = u32::try_from(block.len()).unwrap();
        put_u32(block, 4, size);
    }

    fn add_info_table(info: &mut Vec<u8>, kind_index: usize, records: &[Vec<u8>]) {
        align4(info);
        let table_offset = info.len();
        put_u32(
            info,
            8 + kind_index * 4,
            u32::try_from(table_offset).unwrap(),
        );
        info.extend_from_slice(&u32::try_from(records.len()).unwrap().to_le_bytes());
        let entries_start = info.len();
        info.resize(entries_start + records.len() * 4, 0);

        for (index, record) in records.iter().enumerate() {
            align4(info);
            let record_offset = info.len();
            put_u32(
                info,
                entries_start + index * 4,
                u32::try_from(record_offset).unwrap(),
            );
            info.extend_from_slice(record);
        }
    }

    fn append_symbol_name(symbols: &mut Vec<u8>, name: &[u8]) -> u32 {
        align4(symbols);
        let offset = u32::try_from(symbols.len()).unwrap();
        symbols.extend_from_slice(name);
        symbols.push(0);
        offset
    }

    fn add_symbol_table(symbols: &mut Vec<u8>, kind: SdatRecordKind, names: &[Option<&[u8]>]) {
        align4(symbols);
        let kind_index = match kind {
            SdatRecordKind::Sequence => 0,
            SdatRecordKind::Group => 5,
            _ => panic!("tipo inesperado para fixture"),
        };
        let table_offset = symbols.len();
        put_u32(
            symbols,
            8 + kind_index * 4,
            u32::try_from(table_offset).unwrap(),
        );
        symbols.extend_from_slice(&u32::try_from(names.len()).unwrap().to_le_bytes());
        let entries_start = symbols.len();
        symbols.resize(entries_start + names.len() * 4, 0);
        for (index, name) in names.iter().enumerate() {
            if let Some(name) = name {
                let offset = append_symbol_name(symbols, name);
                put_u32(symbols, entries_start + index * 4, offset);
            }
        }
        finish_block(symbols);
    }

    fn synthetic_sdat_with_symbol_tables() -> Vec<u8> {
        let mut info = new_block(b"INFO");

        let mut group = Vec::new();
        group.extend_from_slice(&1_u32.to_le_bytes());
        group.extend_from_slice(&0x0601_u32.to_le_bytes());
        group.extend_from_slice(&0_u32.to_le_bytes());
        add_info_table(&mut info, 5, &[group]);

        let mut bank = Vec::new();
        bank.extend_from_slice(&0_u16.to_le_bytes());
        bank.extend_from_slice(&0_u16.to_le_bytes());
        for _ in 0..4 {
            bank.extend_from_slice(&u16::MAX.to_le_bytes());
        }
        add_info_table(&mut info, 2, &[bank]);
        finish_block(&mut info);

        let mut symbols = new_block(b"SYMB");
        add_symbol_table(
            &mut symbols,
            SdatRecordKind::Sequence,
            &[None, Some(b"SEQ_TITLE01")],
        );
        add_symbol_table(
            &mut symbols,
            SdatRecordKind::Group,
            &[Some(b"GROUP_GLOBAL")],
        );
        finish_block(&mut symbols);

        let symbol_offset = 0x40_usize;
        let info_offset = symbol_offset + symbols.len();
        let fat_offset = info_offset + info.len();
        let fat_size = 12 + 16;
        let files_offset = fat_offset + fat_size;
        let files_size = 12 + 4;
        let resource_offset = files_offset + 12;
        let total_size = resource_offset + 4;
        let mut bytes = vec![0; total_size];

        bytes[..4].copy_from_slice(b"SDAT");
        put_u16(&mut bytes, 4, 0xFEFF);
        put_u16(&mut bytes, 6, 0x0100);
        put_u32(&mut bytes, 8, u32::try_from(total_size).unwrap());
        put_u16(&mut bytes, 0x0C, 0x40);
        put_u16(&mut bytes, 0x0E, 4);

        put_u32(&mut bytes, 0x10, u32::try_from(symbol_offset).unwrap());
        put_u32(&mut bytes, 0x14, u32::try_from(symbols.len()).unwrap());
        bytes[symbol_offset..info_offset].copy_from_slice(&symbols);

        put_u32(&mut bytes, 0x18, u32::try_from(info_offset).unwrap());
        put_u32(&mut bytes, 0x1C, u32::try_from(info.len()).unwrap());
        bytes[info_offset..fat_offset].copy_from_slice(&info);

        put_u32(&mut bytes, 0x20, u32::try_from(fat_offset).unwrap());
        put_u32(&mut bytes, 0x24, u32::try_from(fat_size).unwrap());
        bytes[fat_offset..fat_offset + 4].copy_from_slice(b"FAT ");
        put_u32(&mut bytes, fat_offset + 4, u32::try_from(fat_size).unwrap());
        put_u32(&mut bytes, fat_offset + 8, 1);
        put_u32(
            &mut bytes,
            fat_offset + 12,
            u32::try_from(resource_offset).unwrap(),
        );
        put_u32(&mut bytes, fat_offset + 16, 4);

        // Keep the raw INFO extent and its internal size field in sync. The
        // BANK table follows the GROUP table in the 0x40-byte fixed header.
        assert_eq!(info.len(), 104);
        assert_eq!(
            u32::from_le_bytes([bytes[0x1C], bytes[0x1D], bytes[0x1E], bytes[0x1F]]) as usize,
            info.len()
        );
        assert_eq!(
            u32::from_le_bytes([
                bytes[info_offset + 4],
                bytes[info_offset + 5],
                bytes[info_offset + 6],
                bytes[info_offset + 7],
            ]) as usize,
            info.len()
        );
        assert_eq!(
            u32::from_le_bytes([
                bytes[info_offset + 16],
                bytes[info_offset + 17],
                bytes[info_offset + 18],
                bytes[info_offset + 19],
            ]),
            84
        );

        put_u32(&mut bytes, 0x28, u32::try_from(files_offset).unwrap());
        put_u32(&mut bytes, 0x2C, u32::try_from(files_size).unwrap());
        bytes[files_offset..files_offset + 4].copy_from_slice(b"FILE");
        put_u32(
            &mut bytes,
            files_offset + 4,
            u32::try_from(files_size).unwrap(),
        );
        put_u32(&mut bytes, files_offset + 8, 1);
        bytes[resource_offset..resource_offset + 4].copy_from_slice(b"SBNK");
        bytes
    }

    #[test]
    fn sound_archive_path_prefers_the_original_logical_path() {
        assert_eq!(
            select_platinum_sound_archive_path(|path| {
                path == PLATINUM_SOUND_ARCHIVE_PATH
                    || path == PLATINUM_SOUND_ARCHIVE_REV1_FNT_PATH
            }),
            Some(PLATINUM_SOUND_ARCHIVE_PATH)
        );
    }

    #[test]
    fn sound_archive_path_falls_back_to_the_rev1_fnt_entry() {
        assert_eq!(
            select_platinum_sound_archive_path(|path| {
                path == PLATINUM_SOUND_ARCHIVE_REV1_FNT_PATH
            }),
            Some(PLATINUM_SOUND_ARCHIVE_REV1_FNT_PATH)
        );
    }

    #[test]
    fn sound_archive_path_reports_missing_when_no_known_path_exists() {
        assert_eq!(select_platinum_sound_archive_path(|_| false), None);
    }

    #[test]
    fn rejects_zero_sample_rate_before_reading_sdat() {
        assert!(matches!(
            PlatinumAudioRuntime::new(&[], 0),
            Err(PlatinumAudioRuntimeError::Sequence(
                AudioSequencePreparationError::ZeroOutputSampleRate
            ))
        ));
    }

    #[test]
    fn validates_sdat_before_reporting_the_archive_ready() {
        assert!(matches!(
            PlatinumAudioRuntime::new(&[], 32_768),
            Err(PlatinumAudioRuntimeError::Sequence(
                AudioSequencePreparationError::Archive(_)
            ))
        ));
    }

    #[test]
    fn resolves_title_sequence_and_persistent_group_from_sdat_symbols() {
        let bytes = synthetic_sdat_with_symbol_tables();
        let mut runtime = PlatinumAudioRuntime::new(&bytes, 32_768).unwrap();

        assert_eq!(runtime.sequence_index_by_name("SEQ_TITLE01"), Some(1));
        assert_eq!(runtime.sequence_index_by_name("MISSING"), None);
        assert_eq!(runtime.group_index_by_name("GROUP_GLOBAL"), Some(0));
        let resources = runtime.resolve_group(0).unwrap();
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].kind(), SdatGroupResourceKind::Bank);
        assert_eq!(resources[0].bytes(), b"SBNK");
        assert_eq!(runtime.prepare_group_by_name("GROUP_GLOBAL").unwrap(), 1);
        assert_eq!(runtime.prepared_group_resource_count(0), Some(1));
        assert_eq!(
            runtime.prepared_group_resource(0, 0).unwrap().bytes(),
            b"SBNK"
        );
        // The upstream C symbols used by NitroMain must reach the bound Rust
        // runtime. A nested session must restore the previous binding on drop.
        let mut nested_runtime = PlatinumAudioRuntime::new(&bytes, 32_768).unwrap();
        {
            let _binding =
                crate::platinum_audio_native_ffi::bind_platinum_audio_runtime(&mut runtime);
            assert_eq!(
                crate::platinum_audio_native_ffi::invoke_sound_system_init_through_c_shim(),
                crate::platinum_audio_native_ffi::SOUND_SYSTEM_HOST_STATUS_OK
            );
            assert_eq!(
                crate::platinum_audio_native_ffi::arkeon_sound_system_host_status(),
                crate::platinum_audio_native_ffi::SOUND_SYSTEM_HOST_STATUS_OK
            );
            {
                let _nested_binding = crate::platinum_audio_native_ffi::bind_platinum_audio_runtime(
                    &mut nested_runtime,
                );
                assert_eq!(
                    crate::platinum_audio_native_ffi::invoke_sound_system_init_through_c_shim(),
                    crate::platinum_audio_native_ffi::SOUND_SYSTEM_HOST_STATUS_OK
                );
                assert_eq!(
                    crate::platinum_audio_native_ffi::invoke_sound_system_tick_through_c_shim(),
                    crate::platinum_audio_native_ffi::SOUND_SYSTEM_HOST_STATUS_OK
                );
            }
            assert_eq!(
                crate::platinum_audio_native_ffi::invoke_sound_system_tick_through_c_shim(),
                crate::platinum_audio_native_ffi::SOUND_SYSTEM_HOST_STATUS_OK
            );
            assert_eq!(
                crate::platinum_audio_native_ffi::invoke_sound_system_init_through_c_shim(),
                crate::platinum_audio_native_ffi::SOUND_SYSTEM_HOST_STATUS_INIT_FAILED
            );
        }
        assert!(runtime.is_sound_system_initialized());
        assert!(nested_runtime.is_sound_system_initialized());
        assert_eq!(runtime.prepared_group_resource_count(0), Some(1));
        assert_eq!(
            crate::platinum_audio_native_ffi::invoke_sound_system_tick_through_c_shim(),
            crate::platinum_audio_native_ffi::SOUND_SYSTEM_HOST_STATUS_NO_BINDING
        );
        // The second group preparation reuses the resource descriptor.
        assert_eq!(runtime.prepare_group(0).unwrap(), 1);
        assert!(
            matches!(runtime.prepare_group_by_name("MISSING_GROUP"), Err(
                PlatinumAudioRuntimeError::GroupSymbolUnavailable { name }
            ) if name == "MISSING_GROUP")
        );
        assert!(matches!(
            runtime.start_sequence_by_name("MISSING", 0),
            Err(PlatinumAudioRuntimeError::SequenceSymbolUnavailable { name })
                if name == "MISSING"
        ));
        assert!(matches!(
            runtime.start_sequence_by_name("SEQ_TITLE01", 0),
            Err(PlatinumAudioRuntimeError::Sequence(
                AudioSequencePreparationError::MissingSequenceEntry { sequence_index: 1 }
            ))
        ));
    }
}
