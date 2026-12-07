//! Sessão que conecta o arquivo privado ao leitor real de SaveData de Platinum.
//!
//! Esta camada reúne o armazenamento genérico, o mapa medido das 38 sizeFunc
//! originais e o decodificador Normal/Boxes. Não inventa offsets nem trata um
//! arquivo estruturalmente legível como um save saudável: o relatório original
//! de SaveData permanece disponível ao chamador.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::path::{Path, PathBuf};

use arkeon_pokeplatinum::save_data_file::load_save_image;
use arkeon_pokeplatinum::{
    ReconstructedSaveData, SaveDataFileError, SaveDataLoadResult, SaveExtraLoadResult,
    UpstreamExtraSaveLoadError, UpstreamSaveDataPageMapError, build_upstream_save_data_page_map,
    load_upstream_extra_save_image, stage_full_save_recovery_image, stage_save_data_block_image,
    stage_upstream_extra_save_image,
};

use crate::save_file_store::{SaveFileStore, SaveFileStoreError};

/// Limite defensivo padrão para um arquivo de save local.
pub const DEFAULT_MAX_SAVE_FILE_BYTES: usize = 1024 * 1024;

/// Erros ao abrir, validar ou persistir uma sessão de SaveData.
#[derive(Debug)]
pub enum SaveDataFileSessionError {
    /// Erro na fronteira de arquivo.
    Storage(SaveFileStoreError),
    /// Não existe arquivo no caminho escolhido.
    MissingSaveFile,
    /// Falha ao medir as sizeFunc ou construir o mapa original de Platinum.
    PageMap(UpstreamSaveDataPageMapError),
    /// A imagem não pôde ser reconstruída pelo leitor de SaveData.
    SaveData(SaveDataFileError),
    /// A imagem candidata não contém um par Normal/Boxes coerente e válido.
    CandidateNotHealthy(SaveDataLoadResult),
    /// Falha ao ler ou preparar uma entrada da gExtraSaveTable.
    ExtraSave(UpstreamExtraSaveLoadError),
    /// A entrada extra não possui uma cópia íntegra para atualização.
    ExtraSaveNotHealthy(SaveExtraLoadResult),
    /// A imagem candidata não contém o payload extra esperado.
    ExtraSaveCandidateMismatch {
        /// ID da entrada extra validada.
        extra_save_id: u16,
    },
    /// Não há contador global disponível no SaveData reconstruído.
    MissingSaveCounter,
    /// O arquivo mudou desde que a sessão foi aberta.
    SourceSnapshotMismatch,
}

impl Display for SaveDataFileSessionError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(error) => Display::fmt(error, formatter),
            Self::MissingSaveFile => formatter.write_str("arquivo de save não encontrado"),
            Self::PageMap(error) => write!(formatter, "não foi possível montar SaveTable: {error}"),
            Self::SaveData(error) => {
                write!(formatter, "não foi possível reconstruir SaveData: {error}")
            }
            Self::CandidateNotHealthy(result) => write!(
                formatter,
                "imagem candidata recusada: resultado de SaveData é {result:?}, não Ok"
            ),
            Self::ExtraSave(error) => write!(formatter, "falha na entrada extra de save: {error}"),
            Self::ExtraSaveNotHealthy(result) => write!(
                formatter,
                "entrada extra recusada: resultado é {result:?}, não Ok"
            ),
            Self::ExtraSaveCandidateMismatch { extra_save_id } => write!(
                formatter,
                "entrada extra {extra_save_id} não corresponde ao payload preparado"
            ),
            Self::MissingSaveCounter => {
                formatter.write_str("contador global de SaveData indisponível")
            }
            Self::SourceSnapshotMismatch => {
                formatter.write_str("o arquivo de save mudou desde a abertura da sessão")
            }
        }
    }
}

impl Error for SaveDataFileSessionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Storage(error) => Some(error),
            Self::PageMap(error) => Some(error),
            Self::SaveData(error) => Some(error),
            Self::ExtraSave(error) => Some(error),
            Self::MissingSaveFile
            | Self::CandidateNotHealthy(_)
            | Self::ExtraSaveNotHealthy(_)
            | Self::ExtraSaveCandidateMismatch { .. }
            | Self::MissingSaveCounter
            | Self::SourceSnapshotMismatch => None,
        }
    }
}

/// Arquivo de save aberto e decodificado usando os metadados originais de Platinum.
///
/// A sessão mantém a imagem bruta original para diagnósticos e para que uma
/// futura etapa de staging possa produzir uma imagem completa de substituição.
/// Páginas reconstruídas podem ser transferidas por into_save_data e gravadas
/// em um bloco existente com persist_block. O save inicial de um jogo novo
/// (fullSaveRequired) ainda exige um fluxo separado.
#[derive(Debug)]
pub struct SaveDataFileSession {
    store: SaveFileStore,
    raw_image: Vec<u8>,
    save_data: ReconstructedSaveData,
}

impl SaveDataFileSession {
    /// Abre o caminho usando o limite padrão de 1 MiB.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, SaveDataFileSessionError> {
        Self::open_with_limit(path, DEFAULT_MAX_SAVE_FILE_BYTES)
    }

    /// Abre um arquivo com limite explícito, mede a SaveTable original e reconstrói Normal/Boxes.
    ///
    /// As 38 sizeFunc são executadas pela fonte C fixada de pret/pokeplatinum.
    /// Um arquivo inexistente ou acima do limite é recusado antes da decodificação.
    pub fn open_with_limit(
        path: impl Into<PathBuf>,
        maximum_bytes: usize,
    ) -> Result<Self, SaveDataFileSessionError> {
        let store = SaveFileStore::new(path);
        let raw_image = store
            .read(maximum_bytes)
            .map_err(SaveDataFileSessionError::Storage)?
            .ok_or(SaveDataFileSessionError::MissingSaveFile)?;
        let save_data = decode_save_image(&raw_image)?;

        Ok(Self {
            store,
            raw_image,
            save_data,
        })
    }

    /// Caminho privado do arquivo que originou a sessão.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.store.path()
    }

    /// Bytes originais lidos do arquivo, sem reconstrução ou modificação.
    #[must_use]
    pub fn raw_image(&self) -> &[u8] {
        &self.raw_image
    }

    /// Resultado e páginas reconstruídas pelo leitor SaveData.
    #[must_use]
    pub fn save_data(&self) -> &ReconstructedSaveData {
        &self.save_data
    }

    /// Transfere o estado reconstruído para integração com GameRuntime.
    ///
    /// Alterações feitas depois da transferência permanecem em memória até que
    /// uma camada de staging de Normal/Boxes produza uma imagem completa.
    #[must_use]
    pub fn into_save_data(self) -> ReconstructedSaveData {
        self.save_data
    }

    /// Prepara e persiste um bloco Normal/Boxes já existente a partir de um corpo modificado.
    ///
    /// Reproduz a gravação incremental de SaveData_SaveBlock: preserva o contador
    /// global, incrementa o contador do bloco, escreve na cópia inativa, recalcula
    /// o footer/CRC16 e relê o candidato antes da substituição atômica. O arquivo
    /// original é protegido por verificação do snapshot de origem. Não cobre a
    /// gravação inicial de um novo jogo (fullSaveRequired) nem saves extras.
    pub fn persist_block(
        &mut self,
        reconstructed: &ReconstructedSaveData,
        block_id: u8,
    ) -> Result<(), SaveDataFileSessionError> {
        let current_image = self
            .store
            .read(DEFAULT_MAX_SAVE_FILE_BYTES)
            .map_err(SaveDataFileSessionError::Storage)?
            .ok_or(SaveDataFileSessionError::MissingSaveFile)?;
        if current_image != self.raw_image {
            return Err(SaveDataFileSessionError::SourceSnapshotMismatch);
        }

        let map = build_upstream_save_data_page_map().map_err(SaveDataFileSessionError::PageMap)?;
        let staged = stage_save_data_block_image(&self.raw_image, &map, reconstructed, block_id)
            .map_err(SaveDataFileSessionError::SaveData)?;

        self.persist_validated_image(staged.image)
    }

    /// Reconcilia e persiste Normal/Boxes quando um save existente exige gravação completa.
    ///
    /// Este caminho cobre saves recuperáveis (resultado Ok ou Corrupt) com corpo
    /// reconstruído. Incrementa o contador global e os dois contadores de bloco,
    /// grava ambos nas cópias inativas e valida o novo par antes da troca atômica.
    /// Um arquivo vazio de primeiro jogo ainda precisa do inicializador das
    /// initFunc originais e não é aceito por este método.
    pub fn persist_full_save_recovery(
        &mut self,
        reconstructed: &ReconstructedSaveData,
    ) -> Result<(), SaveDataFileSessionError> {
        let current_image = self
            .store
            .read(DEFAULT_MAX_SAVE_FILE_BYTES)
            .map_err(SaveDataFileSessionError::Storage)?
            .ok_or(SaveDataFileSessionError::MissingSaveFile)?;
        if current_image != self.raw_image {
            return Err(SaveDataFileSessionError::SourceSnapshotMismatch);
        }

        let map = build_upstream_save_data_page_map().map_err(SaveDataFileSessionError::PageMap)?;
        let staged = stage_full_save_recovery_image(&self.raw_image, &map, reconstructed)
            .map_err(SaveDataFileSessionError::SaveData)?;

        self.persist_validated_image(staged.image)
    }

    /// Persiste a entrada não espelhada Hall of Fame (ID 0) de gExtraSaveTable.
    ///
    /// A cópia ativa vem do footer extra validado; o contador vem de
    /// SaveData.sectorCounter, reconstruído do bloco Normal. O staging usa a
    /// sizeFunc e o setor medidos da tabela Platinum, atualiza
    /// as cópias primária/backup e incrementa o contador com wrap u32. A imagem
    /// candidata é relida pela rotina original antes de ser substituída
    /// atomicamente. Os IDs 1..=5 usam SaveDataExtra_Mirror e são recusados por
    /// este caminho até que sua atualização de chaves e MiscSaveBlock seja
    /// coordenada na mesma transação.
    pub fn persist_hall_of_fame_save(
        &mut self,
        payload: &[u8],
    ) -> Result<(), SaveDataFileSessionError> {
        const HALL_OF_FAME_EXTRA_SAVE_ID: u16 = 0;

        if self.save_data.report.result != SaveDataLoadResult::Ok {
            return Err(SaveDataFileSessionError::CandidateNotHealthy(
                self.save_data.report.result,
            ));
        }
        let current_save_counter = self
            .save_data
            .report
            .global_counter
            .ok_or(SaveDataFileSessionError::MissingSaveCounter)?;

        let current_image = self
            .store
            .read(DEFAULT_MAX_SAVE_FILE_BYTES)
            .map_err(SaveDataFileSessionError::Storage)?
            .ok_or(SaveDataFileSessionError::MissingSaveFile)?;
        if current_image != self.raw_image {
            return Err(SaveDataFileSessionError::SourceSnapshotMismatch);
        }

        let current = load_upstream_extra_save_image(&self.raw_image, HALL_OF_FAME_EXTRA_SAVE_ID)
            .map_err(SaveDataFileSessionError::ExtraSave)?;
        if current.report.result != SaveExtraLoadResult::Ok {
            return Err(SaveDataFileSessionError::ExtraSaveNotHealthy(
                current.report.result,
            ));
        }
        let (Some(active_copy), Some(_footer)) =
            (current.report.selected_copy, current.report.footer)
        else {
            return Err(SaveDataFileSessionError::ExtraSaveNotHealthy(
                SaveExtraLoadResult::Corrupt,
            ));
        };

        let staged = stage_upstream_extra_save_image(
            &self.raw_image,
            HALL_OF_FAME_EXTRA_SAVE_ID,
            payload,
            current_save_counter,
            active_copy,
        )
        .map_err(SaveDataFileSessionError::ExtraSave)?;

        let expected_counter = current_save_counter.wrapping_add(1);
        let candidate = load_upstream_extra_save_image(&staged.image, HALL_OF_FAME_EXTRA_SAVE_ID)
            .map_err(SaveDataFileSessionError::ExtraSave)?;
        if candidate.report.result != SaveExtraLoadResult::Ok
            || candidate.payload.as_deref() != Some(payload)
            || candidate.report.footer.map(|value| value.save_counter) != Some(expected_counter)
            || candidate
                .report
                .diagnostics
                .iter()
                .any(|copy| copy.footer.is_none())
        {
            return Err(SaveDataFileSessionError::ExtraSaveCandidateMismatch {
                extra_save_id: HALL_OF_FAME_EXTRA_SAVE_ID,
            });
        }

        self.persist_validated_image(staged.image)
    }

    /// Valida e persiste uma imagem completa preparada por uma camada de staging.
    ///
    /// A imagem é decodificada novamente e só é gravada quando os blocos
    /// Normal/Boxes têm footers válidos e contadores coerentes (Ok). A
    /// substituição física é atômica. Esta função não gera os footers nem
    /// serializa páginas modificadas; a imagem candidata precisa vir de um
    /// estágio de escrita específico do formato Platinum.
    pub fn persist_validated_image(
        &mut self,
        candidate: Vec<u8>,
    ) -> Result<(), SaveDataFileSessionError> {
        let reconstructed = decode_save_image(&candidate)?;
        if reconstructed.report.result != SaveDataLoadResult::Ok {
            return Err(SaveDataFileSessionError::CandidateNotHealthy(
                reconstructed.report.result,
            ));
        }

        self.store
            .write_atomic(&candidate)
            .map_err(SaveDataFileSessionError::Storage)?;

        self.raw_image = candidate;
        self.save_data = reconstructed;
        Ok(())
    }
}

fn decode_save_image(raw_image: &[u8]) -> Result<ReconstructedSaveData, SaveDataFileSessionError> {
    let map = build_upstream_save_data_page_map().map_err(SaveDataFileSessionError::PageMap)?;
    load_save_image(raw_image, &map).map_err(SaveDataFileSessionError::SaveData)
}

#[cfg(test)]
mod tests {
    use super::{SaveDataFileSession, SaveDataFileSessionError};
    use arkeon_pokeplatinum::{
        PlayerSaveView, SaveCheckFooter, SaveDataLoadResult, SaveExtraLoadResult,
        build_upstream_save_data_page_map, crc16_ccitt, load_upstream_extra_save_image,
        save_data_layout, upstream_extra_save_table_entries,
    };
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let sequence = TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "arkeon-save-session-test-{}-{sequence}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("criar diretório temporário");
            Self(path)
        }

        fn file(&self) -> PathBuf {
            self.0.join("platinum.sav")
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn rewrite_block_footer_counters(
        image: &mut [u8],
        copy_base: usize,
        block_id: u8,
        save_counter: u32,
        block_counter: u32,
    ) {
        let map = build_upstream_save_data_page_map().expect("mapa de SaveTable medido");
        let block = map
            .blocks
            .get(usize::from(block_id))
            .expect("bloco Normal/Boxes medido");
        let block_start = copy_base + block.offset as usize;
        let block_end = block_start + block.size as usize;
        let block_bytes = &mut image[block_start..block_end];
        let footer_layout = save_data_layout().block_footer;
        let footer_start = block_bytes.len() - footer_layout.size;

        write_u32(
            block_bytes,
            footer_start + footer_layout.save_counter_offset,
            save_counter,
        );
        write_u32(
            block_bytes,
            footer_start + footer_layout.block_counter_offset,
            block_counter,
        );
        let checksum = crc16_ccitt(&block_bytes[..footer_start]);
        let checksum_start = footer_start + footer_layout.checksum_offset;
        block_bytes[checksum_start..checksum_start + 2].copy_from_slice(&checksum.to_le_bytes());
    }

    fn synthetic_save_image(coins: u16) -> Vec<u8> {
        let map = build_upstream_save_data_page_map().expect("mapa de SaveTable medido");
        let layout = save_data_layout();
        let sector_size = layout.constants.sector_size;
        let copy_size = sector_size * layout.constants.page_max;
        let primary_base = layout.constants.primary_sector_start * sector_size;
        let backup_base = layout.constants.backup_sector_start * sector_size;
        let mut image = vec![0_u8; backup_base + copy_size];

        for copy_base in [primary_base, backup_base] {
            let mut copy = vec![0_u8; copy_size];
            for block in &map.blocks {
                let mut block_bytes = vec![0x5A; block.size as usize];
                let player = map
                    .pages
                    .iter()
                    .find(|page| page.page_id == 1)
                    .expect("página Player original");
                if player.block_id == block.block_id {
                    let player_start = usize::try_from(player.location - block.offset)
                        .expect("offset da página Player no bloco");
                    let player_end = player_start + player.size as usize;
                    PlayerSaveView::new(&mut block_bytes[player_start..player_end])
                        .expect("layout PlayerSave medido")
                        .set_coin_balance(coins)
                        .expect("saldo sintético dentro do limite");
                }

                let footer = layout.block_footer;
                let footer_start = block_bytes.len() - footer.size;
                write_u32(
                    &mut block_bytes,
                    footer_start + footer.save_counter_offset,
                    12,
                );
                write_u32(
                    &mut block_bytes,
                    footer_start + footer.block_counter_offset,
                    3,
                );
                write_u32(
                    &mut block_bytes,
                    footer_start + footer.size_offset,
                    block.size,
                );
                write_u32(
                    &mut block_bytes,
                    footer_start + footer.signature_offset,
                    layout.constants.sector_signature,
                );
                block_bytes[footer_start + footer.save_block_id_offset] = block.block_id;
                let checksum = crc16_ccitt(&block_bytes[..footer_start]);
                block_bytes[footer_start + footer.checksum_offset
                    ..footer_start + footer.checksum_offset + 2]
                    .copy_from_slice(&checksum.to_le_bytes());

                let start = block.offset as usize;
                let end = start + block.size as usize;
                copy[start..end].copy_from_slice(&block_bytes);
            }

            image[copy_base..copy_base + copy_size].copy_from_slice(&copy);
        }

        image
    }

    fn install_hall_of_fame_extra_save(image: &mut Vec<u8>, payload: &[u8], save_counter: u32) {
        const HALL_OF_FAME_EXTRA_SAVE_ID: u16 = 0;
        let entry = upstream_extra_save_table_entries()
            .expect("medir gExtraSaveTable original")
            .into_iter()
            .find(|entry| entry.data_id == HALL_OF_FAME_EXTRA_SAVE_ID)
            .expect("entrada Hall of Fame original");
        assert_eq!(payload.len(), entry.raw_size as usize);

        let sealed = SaveCheckFooter::seal(payload, save_counter, entry.data_id)
            .expect("selar fixture extra com o footer original");
        let layout = save_data_layout();
        for region_start in [
            layout.constants.primary_sector_start,
            layout.constants.backup_sector_start,
        ] {
            let sector = region_start + entry.sector_offset as usize;
            let start = sector * layout.constants.sector_size;
            let end = start + sealed.len();
            if image.len() < end {
                image.resize(end, 0);
            }
            image[start..end].copy_from_slice(&sealed);
        }
    }

    fn coins_from_session(session: &SaveDataFileSession) -> u16 {
        let mut data = session.save_data().clone();
        let mut coins = None;
        data.with_page_mut(1, |page| {
            coins = Some(
                PlayerSaveView::new(page)
                    .expect("página Player válida")
                    .coin_balance(),
            );
        })
        .expect("página Player presente");
        coins.expect("saldo lido")
    }

    fn assert_same_file(path: &Path, expected: &[u8]) {
        assert_eq!(fs::read(path).expect("ler arquivo atual"), expected);
    }

    #[test]
    fn opens_file_and_reconstructs_original_platinum_save_table() {
        let directory = TestDirectory::new();
        let path = directory.file();
        let image = synthetic_save_image(1_234);
        fs::write(&path, &image).expect("criar imagem sintética");

        let session = SaveDataFileSession::open(&path).expect("abrir sessão SaveData");
        assert_eq!(session.raw_image(), image);
        assert_eq!(session.save_data().report.result, SaveDataLoadResult::Ok);
        assert_eq!(coins_from_session(&session), 1_234);
    }

    #[test]
    fn transfers_reconstructed_page_to_game_runtime() {
        use crate::{EnginePhase, GameRuntime};

        let directory = TestDirectory::new();
        let path = directory.file();
        fs::write(&path, synthetic_save_image(4_321)).expect("criar imagem sintética");
        let session = SaveDataFileSession::open(&path).expect("abrir sessão");
        let mut save_data = session.into_save_data();

        let mut runtime = GameRuntime::new();
        runtime
            .transition_to(EnginePhase::CartridgeValidated)
            .expect("cartucho validado");
        runtime
            .transition_to(EnginePhase::LoadingGameData)
            .expect("preparar dados");
        runtime
            .load_player_economy_from_save_data(&mut save_data)
            .expect("restaurar Coins da página Player");

        assert_eq!(
            runtime
                .player_economy()
                .map(|economy| economy.coin_balance()),
            Some(4_321)
        );
    }

    #[test]
    fn refuses_missing_and_oversized_files_before_decoding() {
        let directory = TestDirectory::new();
        let path = directory.file();
        assert!(matches!(
            SaveDataFileSession::open(&path),
            Err(SaveDataFileSessionError::MissingSaveFile)
        ));

        fs::write(&path, synthetic_save_image(10)).expect("criar imagem sintética");
        assert!(matches!(
            SaveDataFileSession::open_with_limit(&path, 128),
            Err(SaveDataFileSessionError::Storage(
                crate::save_file_store::SaveFileStoreError::FileTooLarge { maximum: 128, .. }
            ))
        ));
    }

    #[test]
    fn persists_full_save_recovery_after_a_single_block_save_was_interrupted() {
        let directory = TestDirectory::new();
        let path = directory.file();
        let mut image = synthetic_save_image(1_234);
        let layout = save_data_layout();
        let backup_base = layout.constants.backup_sector_start * layout.constants.sector_size;
        rewrite_block_footer_counters(&mut image, backup_base, 0, 13, 4);
        fs::write(&path, &image).expect("criar imagem parcialmente salva");

        let mut session = SaveDataFileSession::open(&path).expect("abrir sessão recuperável");
        assert_eq!(
            session.save_data().report.result,
            SaveDataLoadResult::Corrupt
        );
        assert_eq!(
            session.save_data().report.normal.selected_copy,
            Some(arkeon_pokeplatinum::SaveCopyId::Primary)
        );

        let mut updated = session.save_data().clone();
        updated
            .with_page_mut(1, |page| {
                PlayerSaveView::new(page)
                    .expect("PlayerSave medido")
                    .set_coin_balance(9_876)
                    .expect("saldo válido");
            })
            .expect("atualizar Coins");

        session
            .persist_full_save_recovery(&updated)
            .expect("reconciliar os dois blocos");
        assert_eq!(session.save_data().report.result, SaveDataLoadResult::Ok);
        assert_eq!(session.save_data().report.global_counter, Some(13));
        assert_eq!(
            session.save_data().report.normal.selected_copy,
            Some(arkeon_pokeplatinum::SaveCopyId::Backup)
        );
        assert_eq!(
            session.save_data().report.boxes.selected_copy,
            Some(arkeon_pokeplatinum::SaveCopyId::Backup)
        );
        assert_eq!(coins_from_session(&session), 9_876);
        assert_eq!(
            fs::read(&path).expect("arquivo recuperado"),
            session.raw_image()
        );
    }

    #[test]
    fn persists_mutated_player_coins_by_staging_the_measured_normal_block() {
        let directory = TestDirectory::new();
        let path = directory.file();
        fs::write(&path, synthetic_save_image(888)).expect("criar imagem sintética");
        let mut session = SaveDataFileSession::open(&path).expect("abrir sessão");

        let mut updated = session.save_data().clone();
        let player_block = updated
            .pages
            .iter()
            .find(|page| page.page_id == 1)
            .expect("página Player medida")
            .block_id;
        updated
            .with_page_mut(1, |page| {
                PlayerSaveView::new(page)
                    .expect("PlayerSave medido")
                    .set_coin_balance(9_876)
                    .expect("saldo válido");
            })
            .expect("atualizar Coins");

        session
            .persist_block(&updated, player_block)
            .expect("estagiar e persistir bloco Player");
        assert_eq!(session.save_data().report.result, SaveDataLoadResult::Ok);
        assert_eq!(coins_from_session(&session), 9_876);
        assert_eq!(
            fs::read(&path).expect("arquivo atualizado"),
            session.raw_image()
        );
    }

    #[test]
    fn persists_hall_of_fame_extra_save_using_original_table_metadata() {
        const HALL_OF_FAME_EXTRA_SAVE_ID: u16 = 0;
        const INITIAL_EXTRA_COUNTER: u32 = 41;
        const INITIAL_SAVE_DATA_COUNTER: u32 = 12;

        let entry = upstream_extra_save_table_entries()
            .expect("medir gExtraSaveTable original")
            .into_iter()
            .find(|entry| entry.data_id == HALL_OF_FAME_EXTRA_SAVE_ID)
            .expect("entrada Hall of Fame original");
        let original_payload = vec![0x31; entry.raw_size as usize];
        let replacement_payload = vec![0xA6; entry.raw_size as usize];

        let directory = TestDirectory::new();
        let path = directory.file();
        let mut image = synthetic_save_image(777);
        install_hall_of_fame_extra_save(&mut image, &original_payload, INITIAL_EXTRA_COUNTER);
        fs::write(&path, &image).expect("gravar imagem sintética completa");

        let mut session = SaveDataFileSession::open(&path).expect("abrir sessão SaveData");
        let before =
            load_upstream_extra_save_image(session.raw_image(), HALL_OF_FAME_EXTRA_SAVE_ID)
                .expect("ler entrada extra inicial");
        assert_eq!(before.report.result, SaveExtraLoadResult::Ok);
        assert_eq!(before.payload.as_deref(), Some(original_payload.as_slice()));

        session
            .persist_hall_of_fame_save(&replacement_payload)
            .expect("persistir Hall of Fame com staging original");

        let after = load_upstream_extra_save_image(session.raw_image(), HALL_OF_FAME_EXTRA_SAVE_ID)
            .expect("relêr entrada extra persistida");
        assert_eq!(after.report.result, SaveExtraLoadResult::Ok);
        assert_eq!(
            after.payload.as_deref(),
            Some(replacement_payload.as_slice())
        );
        assert_eq!(
            after.report.footer.map(|footer| footer.save_counter),
            Some(INITIAL_SAVE_DATA_COUNTER.wrapping_add(1))
        );
        assert!(
            after
                .report
                .diagnostics
                .iter()
                .all(|copy| copy.footer.is_some()),
            "as cópias primária e backup devem permanecer válidas"
        );
        assert_eq!(coins_from_session(&session), 777);
        assert_same_file(&path, session.raw_image());
    }

    #[test]
    fn refuses_to_stage_a_reconstruction_after_the_file_snapshot_changes() {
        let directory = TestDirectory::new();
        let path = directory.file();
        fs::write(&path, synthetic_save_image(321)).expect("criar imagem original");
        let mut session = SaveDataFileSession::open(&path).expect("abrir sessão");
        let mut stale = session.save_data().clone();
        stale
            .with_page_mut(1, |page| {
                PlayerSaveView::new(page)
                    .expect("PlayerSave medido")
                    .set_coin_balance(654)
                    .expect("saldo válido");
            })
            .expect("alterar snapshot");

        fs::write(&path, synthetic_save_image(987)).expect("simular outra gravação completa");
        let before = fs::read(&path).expect("ler imagem externa atual");
        let player_block = stale
            .pages
            .iter()
            .find(|page| page.page_id == 1)
            .expect("página Player")
            .block_id;

        assert!(matches!(
            session.persist_block(&stale, player_block),
            Err(SaveDataFileSessionError::SourceSnapshotMismatch)
        ));
        assert_eq!(fs::read(&path).expect("imagem preservada"), before);
    }

    #[test]
    fn only_persists_a_candidate_with_coherent_normal_and_boxes_copies() {
        let directory = TestDirectory::new();
        let path = directory.file();
        let original = synthetic_save_image(222);
        fs::write(&path, &original).expect("criar imagem original");
        let mut session = SaveDataFileSession::open(&path).expect("abrir sessão");

        assert!(matches!(
            session.persist_validated_image(vec![0; 64]),
            Err(SaveDataFileSessionError::SaveData(_))
        ));
        assert_same_file(&path, &original);

        let replacement = synthetic_save_image(999);
        session
            .persist_validated_image(replacement.clone())
            .expect("persistir imagem completa validada");
        assert_same_file(&path, &replacement);
        assert_eq!(session.raw_image(), replacement);
        assert_eq!(coins_from_session(&session), 999);
    }

    #[test]
    fn rejects_empty_save_candidates_without_replacing_the_previous_file() {
        let directory = TestDirectory::new();
        let path = directory.file();
        let original = synthetic_save_image(888);
        fs::write(&path, &original).expect("criar imagem original");
        let mut session = SaveDataFileSession::open(&path).expect("abrir sessão");
        let layout = save_data_layout();
        let empty_candidate = vec![
            0_u8;
            layout.constants.sector_size
                * (layout.constants.backup_sector_start
                    + layout.constants.page_max)
        ];

        assert!(matches!(
            session.persist_validated_image(empty_candidate),
            Err(SaveDataFileSessionError::CandidateNotHealthy(
                SaveDataLoadResult::Empty
            ))
        ));
        assert_same_file(&path, &original);
    }
}
