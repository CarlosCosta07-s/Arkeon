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
    use super::{EidosModelVfsError, load_eidos_nsbca_archive_from_vfs, read_narc_member_from_vfs};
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
