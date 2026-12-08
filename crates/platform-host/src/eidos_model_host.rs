//! Carregamento de cenas 3D do Eidos através do VFS de dados e mods do Arkeon.
//!
//! A resolução do NARC pertence ao DataVfs. O Eidos recebe apenas os membros
//! NSBMD/NSBTX já selecionados, sem conhecer caminhos de arquivo ou diretórios de mods.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::Read;

use arkeon_cartridge::{NarcArchive, NarcError};
use arkeon_engine::data_vfs::{DataVfs, DataVfsError};
use arkeon_renderer::eidos_native::{EidosNsbmdNsbtxScene, EidosNsbmdSceneError};
use arkeon_renderer::nsbca::{
    EidosNsbcaArchive, EidosNsbcaError, EidosNsbcaPlayback, EidosNsbcaPlaybackMode,
};

/// Erros ao resolver e abrir recursos NSBMD/NSBTX através do DataVfs.
#[derive(Debug)]
pub enum EidosModelVfsError {
    /// A consulta ao VFS ou a uma camada de mod falhou.
    Vfs(DataVfsError),
    /// Não existe NARC base nem override para o recurso solicitado.
    MissingArchive {
        /// Caminho do recurso procurado no NitroFS.
        path: String,
    },
    /// A leitura do arquivo NARC falhou.
    Io(std::io::Error),
    /// O NARC base não passou pela validação Nitro do Arkeon.
    InvalidNarc {
        /// Caminho do arquivo que falhou na validação.
        path: String,
        /// Causa reportada pelo parser NARC.
        source: NarcError,
    },
    /// O membro solicitado não está no NARC e não foi substituído por mod.
    MissingMember {
        /// Caminho NitroFS do NARC.
        path: String,
        /// Índice do membro solicitado.
        index: usize,
        /// Quantidade de membros na FAT do NARC base.
        member_count: usize,
    },
    /// Não foi possível copiar o membro do NARC para a sessão Eidos.
    AllocationFailed,
    /// O membro NSBMD ou NSBTX foi recusado pelo decoder Eidos.
    Scene(EidosNsbmdSceneError),
}

impl Display for EidosModelVfsError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vfs(error) => write!(formatter, "VFS de modelo 3D: {error}"),
            Self::MissingArchive { path } => {
                write!(formatter, "NARC não encontrado no VFS: {path}")
            }
            Self::Io(error) => write!(formatter, "leitura de NARC: {error}"),
            Self::InvalidNarc { path, source } => {
                write!(formatter, "NARC inválido em {path}: {source}")
            }
            Self::MissingMember {
                path,
                index,
                member_count,
            } => write!(
                formatter,
                "membro {index} ausente em {path}; o NARC contém {member_count} membros"
            ),
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar o membro NARC para o Eidos")
            }
            Self::Scene(error) => write!(formatter, "cena NSBMD/NSBTX: {error}"),
        }
    }
}

impl Error for EidosModelVfsError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Vfs(error) => Some(error),
            Self::Io(error) => Some(error),
            Self::InvalidNarc { source, .. } => Some(source),
            Self::Scene(error) => Some(error),
            Self::MissingArchive { .. } | Self::MissingMember { .. } | Self::AllocationFailed => {
                None
            }
        }
    }
}

/// Erros ao resolver e decodificar NSBCA através do VFS de dados/mods.
#[derive(Debug)]
pub enum EidosNsbcaVfsError {
    /// O recurso NARC ou o membro solicitado não pôde ser resolvido.
    Resource(EidosModelVfsError),
    /// O membro não contém um BCA0/JNT0 válido.
    Decoder(EidosNsbcaError),
}

impl Display for EidosNsbcaVfsError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Resource(error) => write!(formatter, "recurso NSBCA no VFS: {error}"),
            Self::Decoder(error) => write!(formatter, "decoder NSBCA: {error}"),
        }
    }
}

impl Error for EidosNsbcaVfsError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Resource(error) => Some(error),
            Self::Decoder(error) => Some(error),
        }
    }
}

/// Resolve um membro NSBCA pelo DataVfs, respeitando overrides de mods.
///
/// O retorno contém todas as animações nomeadas do BCA0; o chamador seleciona
/// por índice ou nome e aplica quadros com EidosNsbmdNsbtxScene::apply_nsbca_frame.
pub fn load_eidos_nsbca_archive_from_vfs(
    vfs: &DataVfs,
    narc_path: &str,
    member_index: usize,
) -> Result<EidosNsbcaArchive, EidosNsbcaVfsError> {
    let member = read_narc_member_from_vfs(vfs, narc_path, member_index)
        .map_err(EidosNsbcaVfsError::Resource)?;
    EidosNsbcaArchive::parse(&member).map_err(EidosNsbcaVfsError::Decoder)
}

/// Caminho NitroFS do catálogo de animações de MapProp do Platinum.
pub const MAP_PROP_ANIMATION_LIST_NARC_PATH: &str = "arc/bm_anime_list.narc";
/// Caminho NitroFS do NARC que contém os recursos NSBCA de MapProp.
pub const MAP_PROP_ANIMATION_NARC_PATH: &str = "arc/bm_anime.narc";
/// Cada entrada do catálogo referencia até quatro animações.
pub const MAP_PROP_ANIMATION_SLOTS: usize = 4;

/// Entrada MapPropAnimeListFile de Platinum, decodificada em little-endian.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EidosMapPropAnimationListEntry {
    /// Campo upstream hasAnimations. Em alguns dados distribuídos seu valor
    /// é 0xFF mesmo quando os slots contêm o sentinel; por isso não controla
    /// sozinho a disponibilidade das animações.
    pub has_animations: u8,
    /// Bit 0 adia o carregamento; bit 1 adia a associação ao RenderObj.
    pub flags: u8,
    /// Indica que o recurso representa uma animação de rampa de bicicleta.
    pub is_bicycle_slope: bool,
    /// Campo reservado do formato.
    pub reserved: u8,
    /// IDs dos membros em arc/bm_anime.narc; -1 significa slot inexistente.
    pub animation_archive_ids: [Option<u32>; MAP_PROP_ANIMATION_SLOTS],
}

/// Seleção de um slot de animação para um modelo MapProp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EidosMapPropAnimationSpec {
    /// Índice do modelo na lista bm_anime_list.narc.
    pub map_prop_model_id: u32,
    /// Slot selecionado, entre zero e três.
    pub animation_index: u8,
    /// ID do membro NSBCA em arc/bm_anime.narc.
    pub animation_archive_id: u32,
    /// A carga do NSBCA deve ser adiada.
    pub deferred_loading: bool,
    /// A associação ao objeto de renderização deve ser adiada.
    pub deferred_render_object_binding: bool,
    /// O slot pertence ao sistema de rampas de bicicleta.
    pub is_bicycle_slope: bool,
}

/// Erros ao ler o catálogo de animações MapProp do VFS.
#[derive(Debug)]
pub enum EidosMapPropAnimationVfsError {
    /// O NARC do catálogo ou o membro solicitado não pôde ser lido.
    Resource(EidosModelVfsError),
    /// A entrada não tem o tamanho binário esperado (20 bytes).
    InvalidEntryLength {
        /// Tamanho real do membro.
        actual: usize,
    },
    /// O índice de slot solicitado não está entre zero e três.
    InvalidAnimationIndex {
        /// Índice de slot recebido.
        index: usize,
    },
}

impl Display for EidosMapPropAnimationVfsError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Resource(error) => write!(formatter, "catálogo MapProp no VFS: {error}"),
            Self::InvalidEntryLength { actual } => {
                write!(
                    formatter,
                    "entrada MapProp tem {actual} bytes; esperados 20"
                )
            }
            Self::InvalidAnimationIndex { index } => {
                write!(formatter, "slot MapProp {index} fora do intervalo 0..4")
            }
        }
    }
}

impl Error for EidosMapPropAnimationVfsError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Resource(error) => Some(error),
            Self::InvalidEntryLength { .. } | Self::InvalidAnimationIndex { .. } => None,
        }
    }
}

/// Decodifica os 20 bytes de MapPropAnimeListFile.
pub fn parse_map_prop_animation_list_entry(
    bytes: &[u8],
) -> Result<EidosMapPropAnimationListEntry, EidosMapPropAnimationVfsError> {
    if bytes.len() != 20 {
        return Err(EidosMapPropAnimationVfsError::InvalidEntryLength {
            actual: bytes.len(),
        });
    }
    let mut animation_archive_ids = [None; MAP_PROP_ANIMATION_SLOTS];
    for (index, slot) in animation_archive_ids.iter_mut().enumerate() {
        let offset = 4 + index * 4;
        let member_id = i32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ]);
        if member_id >= 0 {
            *slot = Some(member_id as u32);
        }
    }
    Ok(EidosMapPropAnimationListEntry {
        has_animations: bytes[0],
        flags: bytes[1],
        is_bicycle_slope: bytes[2] != 0,
        reserved: bytes[3],
        animation_archive_ids,
    })
}

/// Resolve a animação de um MapPropModelID pelo catálogo original de Platinum.
///
/// A entrada do catálogo vem de arc/bm_anime_list.narc; o ID de membro
/// resultante aponta para arc/bm_anime.narc. Ambos respeitam overrides de
/// membros do DataVfs/mods. O sentinel -1 indica que o slot não existe; o
/// campo upstream hasAnimations não é usado como autoridade, pois o código
/// de Platinum documenta que alguns NARCs o geram como 0xFF.
///
/// # Errors
///
/// Retorna erro quando o catálogo não existe, a entrada não tem 20 bytes ou
/// o índice do slot está fora de 0..4.
pub fn resolve_map_prop_animation_from_vfs(
    vfs: &DataVfs,
    map_prop_model_id: u32,
    animation_index: usize,
) -> Result<Option<EidosMapPropAnimationSpec>, EidosMapPropAnimationVfsError> {
    if animation_index >= MAP_PROP_ANIMATION_SLOTS {
        return Err(EidosMapPropAnimationVfsError::InvalidAnimationIndex {
            index: animation_index,
        });
    }
    let entry_bytes = read_narc_member_from_vfs(
        vfs,
        MAP_PROP_ANIMATION_LIST_NARC_PATH,
        map_prop_model_id as usize,
    )
    .map_err(EidosMapPropAnimationVfsError::Resource)?;
    let entry = parse_map_prop_animation_list_entry(&entry_bytes)?;
    let Some(animation_archive_id) = entry.animation_archive_ids[animation_index] else {
        return Ok(None);
    };
    Ok(Some(EidosMapPropAnimationSpec {
        map_prop_model_id,
        animation_index: animation_index as u8,
        animation_archive_id,
        deferred_loading: entry.flags & 1 != 0,
        deferred_render_object_binding: entry.flags & 2 != 0,
        is_bicycle_slope: entry.is_bicycle_slope,
    }))
}

/// Recursos NARC usados para criar um player de modelo/animação pelo VFS.
pub struct EidosNsbmdPlayerResources<'a> {
    /// Caminho NitroFS do NARC do modelo.
    pub model_narc_path: &'a str,
    /// Índice NSBMD dentro do NARC do modelo.
    pub model_member_index: usize,
    /// Caminho NitroFS do NARC de texturas.
    pub texture_narc_path: &'a str,
    /// Índice NSBTX dentro do NARC de texturas.
    pub texture_member_index: usize,
    /// Caminho NitroFS do NARC de animação.
    pub animation_narc_path: &'a str,
    /// Índice NSBCA dentro do NARC de animação.
    pub animation_member_index: usize,
    /// Índice da animação nomeada dentro do JNT0.
    pub animation_index: usize,
    /// Reprodução em loop ou execução única.
    pub playback_mode: EidosNsbcaPlaybackMode,
}

/// Recursos de modelo e identificação usados para carregar uma animação MapProp.
pub struct EidosMapPropPlayerResources<'a> {
    /// Caminho NitroFS do NARC de modelos.
    pub model_narc_path: &'a str,
    /// Membro NSBMD no NARC de modelos.
    pub model_member_index: usize,
    /// Caminho NitroFS do NARC de texturas.
    pub texture_narc_path: &'a str,
    /// Membro NSBTX no NARC de texturas.
    pub texture_member_index: usize,
    /// Índice MapPropModelID na lista de animações Platinum.
    pub map_prop_model_id: u32,
    /// Slot de animação no intervalo 0..4.
    pub animation_index: usize,
    /// Indica se esta chamada corresponde à fase de carregamento adiado.
    pub is_deferred_loading: bool,
    /// Relógio de reprodução escolhido pelo chamador.
    pub playback_mode: EidosNsbcaPlaybackMode,
}

/// Player NSBMD criado por uma entrada do catálogo MapProp de Platinum.
pub struct EidosMapPropNsbmdPlayer {
    /// Entrada original do catálogo, incluindo flags de deferred/bicycle slope.
    pub spec: EidosMapPropAnimationSpec,
    /// Player NSBMD/NSBCA que atualiza a hierarquia de bones.
    pub player: EidosNsbmdPlayer,
}

/// Erro ao resolver um MapProp e construir seu player animado.
#[derive(Debug)]
pub enum EidosMapPropPlayerLoadError {
    /// O catálogo de MapProp não pôde ser resolvido.
    Catalog(EidosMapPropAnimationVfsError),
    /// O modelo, a textura ou o NSBCA não pôde ser carregado.
    Player(EidosNsbmdPlayerError),
}

impl Display for EidosMapPropPlayerLoadError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Catalog(error) => write!(formatter, "catálogo MapProp: {error}"),
            Self::Player(error) => write!(formatter, "player MapProp: {error}"),
        }
    }
}

impl Error for EidosMapPropPlayerLoadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Catalog(error) => Some(error),
            Self::Player(error) => Some(error),
        }
    }
}

/// Erros ao montar e atualizar um player NSBMD/NSBCA.
#[derive(Debug)]
pub enum EidosNsbmdPlayerError {
    /// O modelo/NSBTX não pôde ser resolvido através do VFS.
    Model(EidosModelVfsError),
    /// O NSBCA não pôde ser resolvido através do VFS.
    Animation(EidosNsbcaVfsError),
    /// O índice solicitado não existe no arquivo de animações.
    AnimationIndexOutOfRange {
        /// Índice de animação solicitado.
        index: usize,
        /// Número de animações existentes.
        animation_count: usize,
    },
    /// A pose NSBCA não pôde ser aplicada ao modelo.
    Scene(EidosNsbmdSceneError),
}

impl Display for EidosNsbmdPlayerError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Model(error) => write!(formatter, "modelo NSBMD no player: {error}"),
            Self::Animation(error) => write!(formatter, "animação NSBCA no player: {error}"),
            Self::AnimationIndexOutOfRange {
                index,
                animation_count,
            } => write!(
                formatter,
                "animação {index} inexistente; arquivo contém {animation_count} animações"
            ),
            Self::Scene(error) => write!(formatter, "atualização do modelo animado: {error}"),
        }
    }
}

impl Error for EidosNsbmdPlayerError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Model(error) => Some(error),
            Self::Animation(error) => Some(error),
            Self::Scene(error) => Some(error),
            Self::AnimationIndexOutOfRange { .. } => None,
        }
    }
}

/// Resultado da atualização de um player em um frame do host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EidosNsbmdPlayerUpdate {
    /// A animação atingiu uma extremidade nesta atualização.
    pub reached_end: bool,
    /// Quantidade de bones que receberam algum canal TRS.
    pub applied_nodes: usize,
}

/// Player de cena NSBMD com animação NSBCA e relógio compatível com Easy3D/Simple3D.
///
/// Mantém o modelo, o arquivo de animações e a seleção dentro de uma única
/// sessão. Todos os recursos são resolvidos pelo DataVfs, incluindo overrides
/// de membros de mods.
pub struct EidosNsbmdPlayer {
    scene: EidosNsbmdNsbtxScene,
    animations: EidosNsbcaArchive,
    animation_index: usize,
    playback: EidosNsbcaPlayback,
}

impl EidosNsbmdPlayer {
    /// Carrega modelo, texturas e animações usando somente o VFS do Arkeon.
    pub fn load(
        vfs: &DataVfs,
        resources: &EidosNsbmdPlayerResources<'_>,
    ) -> Result<Self, EidosNsbmdPlayerError> {
        let scene = load_eidos_nsbmd_scene_from_vfs(
            vfs,
            resources.model_narc_path,
            resources.model_member_index,
            resources.texture_narc_path,
            resources.texture_member_index,
        )
        .map_err(EidosNsbmdPlayerError::Model)?;
        let animations = load_eidos_nsbca_archive_from_vfs(
            vfs,
            resources.animation_narc_path,
            resources.animation_member_index,
        )
        .map_err(EidosNsbmdPlayerError::Animation)?;
        let animation = animations.animation(resources.animation_index).ok_or(
            EidosNsbmdPlayerError::AnimationIndexOutOfRange {
                index: resources.animation_index,
                animation_count: animations.animation_count(),
            },
        )?;
        let playback = EidosNsbcaPlayback::new(animation, resources.playback_mode);

        Ok(Self {
            scene,
            animations,
            animation_index: resources.animation_index,
            playback,
        })
    }

    /// Número de animações disponíveis no arquivo NSBCA.
    #[must_use]
    pub fn animation_count(&self) -> usize {
        self.animations.animation_count()
    }

    /// Nome da animação selecionada.
    #[must_use]
    pub fn animation_name(&self) -> &str {
        self.animations
            .animation(self.animation_index)
            .map_or("", |animation| animation.name.as_str())
    }

    /// Seleciona outra animação e reinicia seu relógio no primeiro frame.
    pub fn set_animation(
        &mut self,
        animation_index: usize,
        mode: EidosNsbcaPlaybackMode,
    ) -> Result<(), EidosNsbmdPlayerError> {
        let animation = self.animations.animation(animation_index).ok_or(
            EidosNsbmdPlayerError::AnimationIndexOutOfRange {
                index: animation_index,
                animation_count: self.animations.animation_count(),
            },
        )?;
        let playback = EidosNsbcaPlayback::new(animation, mode);
        self.animation_index = animation_index;
        self.playback = playback;
        Ok(())
    }

    /// Avança ou retrocede o relógio em unidades fx32 20.12.
    ///
    /// Retorna verdadeiro quando a atualização cruzou uma extremidade.
    pub fn advance(&mut self, frame_delta_fx32: i32) -> bool {
        self.playback.advance(frame_delta_fx32)
    }

    /// Define a posição da animação em fx32 20.12.
    pub fn set_frame_fx32(&mut self, frame_fx32: i32) {
        self.playback.set_frame_fx32(frame_fx32);
    }

    /// Frame atual em fx32 20.12.
    #[must_use]
    pub fn frame_fx32(&self) -> i32 {
        self.playback.frame_fx32()
    }

    /// Informa se a última atualização atingiu o fim da animação.
    #[must_use]
    pub fn has_reached_end(&self) -> bool {
        self.playback.has_reached_end()
    }

    /// Aplica a pose correspondente ao relógio atual na hierarquia NSBMD.
    pub fn apply_current_frame(&mut self) -> Result<usize, EidosNsbmdPlayerError> {
        let animation = self.animations.animation(self.animation_index).ok_or(
            EidosNsbmdPlayerError::AnimationIndexOutOfRange {
                index: self.animation_index,
                animation_count: self.animations.animation_count(),
            },
        )?;
        self.scene
            .apply_nsbca_playback(animation, &self.playback)
            .map_err(EidosNsbmdPlayerError::Scene)
    }

    /// Avança o relógio e aplica a pose na mesma chamada.
    pub fn update_and_apply(
        &mut self,
        frame_delta_fx32: i32,
    ) -> Result<EidosNsbmdPlayerUpdate, EidosNsbmdPlayerError> {
        let reached_end = self.advance(frame_delta_fx32);
        let applied_nodes = self.apply_current_frame()?;
        Ok(EidosNsbmdPlayerUpdate {
            reached_end,
            applied_nodes,
        })
    }

    /// Acesso imutável à cena para renderização/composição.
    #[must_use]
    pub fn scene(&self) -> &EidosNsbmdNsbtxScene {
        &self.scene
    }

    /// Acesso mutável à cena para ajustes adicionais de pose ou estado.
    pub fn scene_mut(&mut self) -> &mut EidosNsbmdNsbtxScene {
        &mut self.scene
    }
}

/// Resolve o catálogo Platinum e carrega um player para um slot MapProp.
///
/// O slot selecionado aponta para um membro em arc/bm_anime.narc e, nesta
/// revisão de Platinum, a animação NSBCA dentro desse membro é a posição zero.
/// A entrada é ignorada quando o flag de carregamento adiado não corresponde
/// à fase informada pelo chamador.
///
/// # Errors
///
/// Retorna erro se o catálogo MapProp, o NARC de modelo/textura ou o NSBCA for
/// inválido ou não puder ser resolvido pelo DataVfs.
pub fn load_eidos_map_prop_nsbmd_player_from_vfs(
    vfs: &DataVfs,
    resources: &EidosMapPropPlayerResources<'_>,
) -> Result<Option<EidosMapPropNsbmdPlayer>, EidosMapPropPlayerLoadError> {
    let Some(spec) = resolve_map_prop_animation_from_vfs(
        vfs,
        resources.map_prop_model_id,
        resources.animation_index,
    )
    .map_err(EidosMapPropPlayerLoadError::Catalog)?
    else {
        return Ok(None);
    };
    if spec.deferred_loading != resources.is_deferred_loading {
        return Ok(None);
    }

    let player = EidosNsbmdPlayer::load(
        vfs,
        &EidosNsbmdPlayerResources {
            model_narc_path: resources.model_narc_path,
            model_member_index: resources.model_member_index,
            texture_narc_path: resources.texture_narc_path,
            texture_member_index: resources.texture_member_index,
            animation_narc_path: MAP_PROP_ANIMATION_NARC_PATH,
            animation_member_index: spec.animation_archive_id as usize,
            animation_index: 0,
            playback_mode: resources.playback_mode,
        },
    )
    .map_err(EidosMapPropPlayerLoadError::Player)?;

    Ok(Some(EidosMapPropNsbmdPlayer { spec, player }))
}

/// Resolve e carrega um modelo NSBMD e seu arquivo NSBTX através do VFS do Arkeon.
///
/// Os dois recursos podem pertencer ao mesmo NARC ou a arquivos distintos.
/// Overrides por membro dos mods têm precedência sobre a FAT do NARC base.
/// Um mod também pode fornecer diretamente o membro solicitado sem distribuir
/// uma cópia completa do arquivo NARC.
///
/// # Errors
///
/// Retorna erro se o VFS não localizar os arquivos/membros, se um contêiner
/// estiver malformado ou se o decoder NSBMD/NSBTX do Eidos recusar os membros.
pub fn load_eidos_nsbmd_scene_from_vfs(
    vfs: &DataVfs,
    model_narc_path: &str,
    model_member_index: usize,
    texture_narc_path: &str,
    texture_member_index: usize,
) -> Result<EidosNsbmdNsbtxScene, EidosModelVfsError> {
    let model_member = read_narc_member_from_vfs(vfs, model_narc_path, model_member_index)?;
    let texture_member = read_narc_member_from_vfs(vfs, texture_narc_path, texture_member_index)?;
    EidosNsbmdNsbtxScene::from_narc_members(&model_member, &texture_member)
        .map_err(EidosModelVfsError::Scene)
}

fn read_narc_member_from_vfs(
    vfs: &DataVfs,
    path: &str,
    member_index: usize,
) -> Result<Vec<u8>, EidosModelVfsError> {
    let mut layers = vfs
        .resolve_narc_layers(path)
        .map_err(EidosModelVfsError::Vfs)?;

    // A substituição mais específica do VFS já contém apenas os bytes do
    // membro. Ela pode existir mesmo quando o NARC completo não está montado.
    if let Some(override_member) = layers
        .member_overrides
        .into_iter()
        .find(|member| member.index == member_index)
    {
        return Ok(override_member.bytes);
    }

    let mut file = layers
        .base_file
        .take()
        .ok_or_else(|| EidosModelVfsError::MissingArchive {
            path: path.to_owned(),
        })?;
    let mut narc_bytes = Vec::new();
    file.read_to_end(&mut narc_bytes)
        .map_err(EidosModelVfsError::Io)?;
    let archive =
        NarcArchive::parse(&narc_bytes).map_err(|source| EidosModelVfsError::InvalidNarc {
            path: path.to_owned(),
            source,
        })?;
    let member = archive
        .member(member_index)
        .ok_or_else(|| EidosModelVfsError::MissingMember {
            path: path.to_owned(),
            index: member_index,
            member_count: archive.member_count(),
        })?;

    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(member.len())
        .map_err(|_| EidosModelVfsError::AllocationFailed)?;
    bytes.extend_from_slice(member);
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::{
        EidosMapPropPlayerResources, EidosModelVfsError, load_eidos_map_prop_nsbmd_player_from_vfs,
        load_eidos_nsbca_archive_from_vfs, parse_map_prop_animation_list_entry,
        read_narc_member_from_vfs, resolve_map_prop_animation_from_vfs,
    };
    use arkeon_engine::data_vfs::DataVfs;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEST_ROOT: AtomicU64 = AtomicU64::new(1);

    struct TestRoot(PathBuf);

    impl TestRoot {
        fn new() -> Self {
            let id = NEXT_TEST_ROOT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "arkeon-eidos-model-vfs-{}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("criar raiz temporária de teste");
            Self(path)
        }

        fn write(&self, relative: &str, bytes: &[u8]) {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().expect("diretório pai")).expect("criar diretório");
            fs::write(path, bytes).expect("escrever fixture");
        }

        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TestRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn one_member_narc(member: &[u8]) -> Vec<u8> {
        let btaf_size = 20_u32;
        let gmif_size = 8_u32 + u32::try_from(member.len()).expect("fixture size fits u32");
        let file_size = 16_u32 + btaf_size + gmif_size;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"NARC");
        bytes.extend_from_slice(&0xFFFE_u16.to_le_bytes());
        bytes.extend_from_slice(&0x0100_u16.to_le_bytes());
        bytes.extend_from_slice(&file_size.to_le_bytes());
        bytes.extend_from_slice(&0x0010_u16.to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());

        bytes.extend_from_slice(b"BTAF");
        bytes.extend_from_slice(&btaf_size.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&0_u16.to_le_bytes());
        bytes.extend_from_slice(&0_u32.to_le_bytes());
        bytes.extend_from_slice(
            &u32::try_from(member.len())
                .expect("fixture size fits u32")
                .to_le_bytes(),
        );

        bytes.extend_from_slice(b"GMIF");
        bytes.extend_from_slice(&gmif_size.to_le_bytes());
        bytes.extend_from_slice(member);
        bytes
    }

    fn one_animation_nsbca() -> Vec<u8> {
        let section_start = 20_usize;
        let animation_offset = 48_usize;
        let section_size = 68_usize;
        let file_size = section_start + section_size;
        let mut bytes = vec![0_u8; file_size];

        bytes[0..4].copy_from_slice(b"BCA0");
        bytes[4..6].copy_from_slice(&0xFEFF_u16.to_le_bytes());
        bytes[6..8].copy_from_slice(&0x0100_u16.to_le_bytes());
        bytes[8..12].copy_from_slice(
            &u32::try_from(file_size)
                .expect("NSBCA size fits u32")
                .to_le_bytes(),
        );
        bytes[12..14].copy_from_slice(&16_u16.to_le_bytes());
        bytes[14..16].copy_from_slice(&1_u16.to_le_bytes());
        bytes[16..20].copy_from_slice(
            &u32::try_from(section_start)
                .expect("section offset fits u32")
                .to_le_bytes(),
        );

        let jnt = section_start;
        bytes[jnt..jnt + 4].copy_from_slice(b"JNT0");
        bytes[jnt + 4..jnt + 8].copy_from_slice(
            &u32::try_from(section_size)
                .expect("section size fits u32")
                .to_le_bytes(),
        );

        let name_list = jnt + 8;
        bytes[name_list + 1] = 1;
        bytes[name_list + 2..name_list + 4].copy_from_slice(&40_u16.to_le_bytes());
        bytes[name_list + 16..name_list + 18].copy_from_slice(&4_u16.to_le_bytes());
        bytes[name_list + 18..name_list + 20].copy_from_slice(&4_u16.to_le_bytes());
        bytes[name_list + 20..name_list + 24].copy_from_slice(
            &u32::try_from(animation_offset)
                .expect("animation offset fits u32")
                .to_le_bytes(),
        );
        bytes[name_list + 24..name_list + 28].copy_from_slice(b"Idle");

        let animation = jnt + animation_offset;
        bytes[animation..animation + 4].copy_from_slice(b"J\0AC");
        bytes[animation + 4..animation + 6].copy_from_slice(&2_u16.to_le_bytes());
        bytes[animation + 6..animation + 8].copy_from_slice(&0_u16.to_le_bytes());
        bytes
    }

    #[test]
    fn loads_nsbca_from_narc_member_override() {
        let base = TestRoot::new();
        let mods = TestRoot::new();
        base.write(
            "field/animation.narc",
            &one_member_narc(b"not-an-animation"),
        );
        mods.write("field/animation.narc/0.bin", &one_animation_nsbca());
        let mut vfs = DataVfs::new(Some(base.path())).expect("montar VFS base");
        vfs.add_mod_root(mods.path()).expect("montar mod");

        let archive = load_eidos_nsbca_archive_from_vfs(&vfs, "field/animation.narc", 0)
            .expect("carregar NSBCA do override");
        assert_eq!(archive.animation_count(), 1);
        let animation = archive.animation_named("Idle").expect("animação Idle");
        assert_eq!(animation.frame_count, 2);
        assert_eq!(animation.track_count(), 0);
    }

    fn map_prop_animation_entry(flags: u8, bicycle_slope: u8, ids: [i32; 4]) -> Vec<u8> {
        let mut bytes = vec![0xFF, flags, bicycle_slope, 0];
        for id in ids {
            bytes.extend_from_slice(&id.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn parses_map_prop_animation_list_slots_and_flags() {
        let bytes = map_prop_animation_entry(0b11, 1, [17, -1, 42, -1]);
        let entry = parse_map_prop_animation_list_entry(&bytes).unwrap();

        assert_eq!(entry.has_animations, 0xFF);
        assert_eq!(entry.flags, 0b11);
        assert!(entry.is_bicycle_slope);
        assert_eq!(
            entry.animation_archive_ids,
            [Some(17), None, Some(42), None]
        );
    }

    #[test]
    fn resolves_map_prop_animation_slot_through_mod_override() {
        let base = TestRoot::new();
        let mods = TestRoot::new();
        base.write(
            "arc/bm_anime_list.narc",
            &one_member_narc(b"invalid-base-entry"),
        );
        mods.write(
            "arc/bm_anime_list.narc/3.bin",
            &map_prop_animation_entry(0b10, 1, [7, 8, -1, -1]),
        );
        let mut vfs = DataVfs::new(Some(base.path())).expect("montar VFS base");
        vfs.add_mod_root(mods.path()).expect("montar mod");

        let spec = resolve_map_prop_animation_from_vfs(&vfs, 3, 1)
            .expect("resolver slot MapProp")
            .expect("slot selecionado");
        assert_eq!(spec.map_prop_model_id, 3);
        assert_eq!(spec.animation_index, 1);
        assert_eq!(spec.animation_archive_id, 8);
        assert!(!spec.deferred_loading);
        assert!(spec.deferred_render_object_binding);
        assert!(spec.is_bicycle_slope);
    }

    #[test]
    fn map_prop_animation_missing_slot_returns_none() {
        let root = TestRoot::new();
        root.write(
            "arc/bm_anime_list.narc",
            &one_member_narc(&map_prop_animation_entry(0, 0, [5, -1, -1, -1])),
        );
        let vfs = DataVfs::new(Some(root.path())).expect("montar VFS");

        assert_eq!(
            resolve_map_prop_animation_from_vfs(&vfs, 0, 2).expect("resolver slot vazio"),
            None
        );
    }

    #[test]
    fn map_prop_player_respects_deferred_loading_phase() {
        let mods = TestRoot::new();
        mods.write(
            "arc/bm_anime_list.narc/0.bin",
            &map_prop_animation_entry(0b01, 0, [12, -1, -1, -1]),
        );
        let mut vfs = DataVfs::empty();
        vfs.add_mod_root(mods.path()).expect("montar mod");

        let resources = EidosMapPropPlayerResources {
            model_narc_path: "missing/model.narc",
            model_member_index: 0,
            texture_narc_path: "missing/texture.narc",
            texture_member_index: 0,
            map_prop_model_id: 0,
            animation_index: 0,
            is_deferred_loading: false,
            playback_mode: super::EidosNsbcaPlaybackMode::Loop,
        };
        let player = load_eidos_map_prop_nsbmd_player_from_vfs(&vfs, &resources)
            .expect("fase normal não deve tentar carregar o recurso diferido");
        assert!(player.is_none());
    }

    #[test]
    fn rejects_map_prop_animation_slots_outside_catalog_range() {
        let vfs = DataVfs::empty();
        assert!(matches!(
            resolve_map_prop_animation_from_vfs(&vfs, 0, 4),
            Err(super::EidosMapPropAnimationVfsError::InvalidAnimationIndex { index: 4 })
        ));
    }

    #[test]
    fn reads_member_from_base_narc() {
        let root = TestRoot::new();
        root.write("field/model.narc", &one_member_narc(b"nsbmd-member"));
        let vfs = DataVfs::new(Some(root.path())).expect("montar VFS");

        let member =
            read_narc_member_from_vfs(&vfs, "field/model.narc", 0).expect("ler membro NSBMD");
        assert_eq!(member, b"nsbmd-member");
    }

    #[test]
    fn mod_member_override_wins_over_base_narc() {
        let base = TestRoot::new();
        let mods = TestRoot::new();
        base.write("field/model.narc", &one_member_narc(b"base-member"));
        mods.write("field/model.narc/0.bin", b"mod-member");
        let mut vfs = DataVfs::new(Some(base.path())).expect("montar VFS");
        vfs.add_mod_root(mods.path()).expect("montar mod");

        let member = read_narc_member_from_vfs(&vfs, "field/model.narc", 0)
            .expect("ler membro com override");
        assert_eq!(member, b"mod-member");
    }

    #[test]
    fn member_override_can_supply_resource_without_base_narc() {
        let mods = TestRoot::new();
        mods.write("field/model.narc/2.bin", b"new-model-member");
        let mut vfs = DataVfs::empty();
        vfs.add_mod_root(mods.path()).expect("montar mod");

        let member =
            read_narc_member_from_vfs(&vfs, "field/model.narc", 2).expect("ler membro só do mod");
        assert_eq!(member, b"new-model-member");
    }

    #[test]
    fn reports_missing_narc_and_member() {
        let root = TestRoot::new();
        root.write("field/model.narc", &one_member_narc(b"only-member"));
        let vfs = DataVfs::new(Some(root.path())).expect("montar VFS");

        assert!(matches!(
            read_narc_member_from_vfs(&vfs, "field/missing.narc", 0),
            Err(EidosModelVfsError::MissingArchive { .. })
        ));
        assert!(matches!(
            read_narc_member_from_vfs(&vfs, "field/model.narc", 4),
            Err(EidosModelVfsError::MissingMember { .. })
        ));
    }
}
