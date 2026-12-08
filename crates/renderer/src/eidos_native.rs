//! Adaptadores de integração entre os formatos Nitro do Arkeon e o núcleo C99 Eidos.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_cartridge::{NarcArchive, NarcError};

use crate::g3d::{G3dError, G3dFrameBuffer, G3dMatrix4};
use crate::nsbca::{EidosNsbcaAnimation, EidosNsbcaError};

pub use arkeon_eidos_native::{
    EidosClipVertex, EidosGxFrame, EidosMatrix4, EidosModelDraw, EidosModelNode, EidosModelShape,
    EidosModelTextureBinding, EidosNativeError, EidosNsbmdModel, EidosNsbtxArchive,
    EidosNsbtxTextureInfo, EidosRgbaImage, decode_texture_rgba, rasterize_solid_triangle,
    render_gx_display_list,
};

/// Constrói a identidade 4x4 do Eidos como uma matriz do renderer Rust.
#[must_use]
pub fn identity_matrix() -> G3dMatrix4 {
    let elements = arkeon_eidos_native::matrix_identity().elements;
    G3dMatrix4::from_rows([
        [elements[0], elements[1], elements[2], elements[3]],
        [elements[4], elements[5], elements[6], elements[7]],
        [elements[8], elements[9], elements[10], elements[11]],
        [elements[12], elements[13], elements[14], elements[15]],
    ])
}

#[cfg(test)]
mod tests {
    use crate::g3d::G3dMatrix4;
    use crate::g3d_texture::GxTextureFormat;

    use super::identity_matrix;

    #[test]
    fn eidos_matrix_identity_matches_rust_renderer_layout() {
        assert_eq!(identity_matrix(), G3dMatrix4::identity());
    }

    #[test]
    fn eidos_and_rust_texture_layouts_match_for_ds_formats() {
        for raw_format in 1_u8..=7 {
            let format = GxTextureFormat::from_raw(raw_format).expect("valid DS format");
            let native = arkeon_eidos_native::texture_byte_size(u32::from(raw_format), 8, 8)
                .expect("Eidos accepts 8x8 texture");
            assert_eq!(format.data_size(8, 8), Some(native));
        }
    }
}
/// Erros ao localizar e carregar um modelo NSBMD em um arquivo NARC.
#[derive(Debug)]
pub enum EidosNarcModelError {
    /// O NARC não passou pela validação do parser Nitro do Arkeon.
    InvalidArchive(NarcError),
    /// O índice solicitado não existe na tabela FAT do NARC.
    MissingMember {
        /// Índice solicitado.
        index: usize,
        /// Quantidade de membros presentes.
        member_count: usize,
    },
    /// O membro existe, mas não é um NSBMD válido para o loader Eidos.
    InvalidModel(EidosNativeError),
}

impl Display for EidosNarcModelError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidArchive(error) => write!(formatter, "NARC inválido: {error}"),
            Self::MissingMember {
                index,
                member_count,
            } => write!(
                formatter,
                "membro NARC {index} inexistente; arquivo contém {member_count} membros"
            ),
            Self::InvalidModel(error) => write!(formatter, "modelo NSBMD inválido: {error}"),
        }
    }
}

impl Error for EidosNarcModelError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidArchive(error) => Some(error),
            Self::InvalidModel(error) => Some(error),
            Self::MissingMember { .. } => None,
        }
    }
}

/// Valida um NARC com o parser Rust do Arkeon e carrega um de seus membros como NSBMD.
///
/// O parser NARC é a única autoridade para offsets e limites do contêiner.
/// O loader C99 Eidos recebe somente a fatia já validada do membro e não abre
/// caminhos de arquivo próprios.
pub fn load_nsbmd_from_narc(
    narc_bytes: &[u8],
    member_index: usize,
) -> Result<EidosNsbmdModel, EidosNarcModelError> {
    let archive = NarcArchive::parse(narc_bytes).map_err(EidosNarcModelError::InvalidArchive)?;
    let member = archive
        .member(member_index)
        .ok_or(EidosNarcModelError::MissingMember {
            index: member_index,
            member_count: archive.member_count(),
        })?;
    EidosNsbmdModel::from_narc_member(member).map_err(EidosNarcModelError::InvalidModel)
}

/// Erros ao localizar e abrir um membro NSBTX em um arquivo NARC.
#[derive(Debug)]
pub enum EidosNarcTextureError {
    /// O NARC não passou pela validação do parser Nitro do Arkeon.
    InvalidArchive(NarcError),
    /// O índice solicitado não existe na tabela FAT do NARC.
    MissingMember {
        /// Índice solicitado.
        index: usize,
        /// Quantidade de membros presentes.
        member_count: usize,
    },
    /// O membro existe, mas não contém um arquivo NSBTX/TEX0 válido.
    InvalidTextureArchive(EidosNativeError),
}

impl Display for EidosNarcTextureError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidArchive(error) => write!(formatter, "NARC inválido: {error}"),
            Self::MissingMember {
                index,
                member_count,
            } => write!(
                formatter,
                "membro NARC {index} inexistente; arquivo contém {member_count} membros"
            ),
            Self::InvalidTextureArchive(error) => {
                write!(formatter, "arquivo NSBTX inválido: {error}")
            }
        }
    }
}

impl Error for EidosNarcTextureError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidArchive(error) => Some(error),
            Self::InvalidTextureArchive(error) => Some(error),
            Self::MissingMember { .. } => None,
        }
    }
}

/// Valida o NARC com o parser Rust do Arkeon e abre um membro como NSBTX.
pub fn load_nsbtx_from_narc(
    narc_bytes: &[u8],
    member_index: usize,
) -> Result<EidosNsbtxArchive, EidosNarcTextureError> {
    let archive = NarcArchive::parse(narc_bytes).map_err(EidosNarcTextureError::InvalidArchive)?;
    let member = archive
        .member(member_index)
        .ok_or(EidosNarcTextureError::MissingMember {
            index: member_index,
            member_count: archive.member_count(),
        })?;
    EidosNsbtxArchive::from_narc_member(member)
        .map_err(EidosNarcTextureError::InvalidTextureArchive)
}

/// Erros ao construir e renderizar uma cena NSBMD com as texturas NSBTX correspondentes.
#[derive(Debug)]
pub enum EidosNsbmdSceneError {
    /// O modelo não pôde ser localizado/carregado.
    Model(EidosNarcModelError),
    /// A imagem RGBA8 não pôde ser convertida para o framebuffer Platinum.
    FrameBuffer(G3dError),
    /// O arquivo de texturas não pôde ser localizado/carregado.
    TextureArchive(EidosNarcTextureError),
    /// O membro já extraído não contém um NSBMD válido.
    InvalidModelMember(EidosNativeError),
    /// O membro já extraído não contém um NSBTX válido.
    InvalidTextureArchiveMember(EidosNativeError),
    /// Uma shape referencia uma textura que não está no NSBTX fornecido.
    MissingTextureName {
        /// Nome Nitro esperado pelo material/shape.
        name: String,
    },
    /// A imagem RGBA8 de uma textura não pôde ser decodificada.
    TextureDecode {
        /// Nome da textura em falha.
        name: String,
        /// Erro do decoder nativo.
        source: EidosNativeError,
    },
    /// Não foi possível reservar estruturas temporárias para bindings.
    AllocationFailed,
    /// A renderização do modelo falhou.
    Render(EidosNativeError),
    /// A pose de um node/bone foi recusada.
    NodePose(EidosNativeError),
    /// O recurso NSBCA ou sua aplicação ao modelo falhou.
    Nsbca(EidosNsbcaError),
}

impl Display for EidosNsbmdSceneError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Model(error) => write!(formatter, "modelo NSBMD: {error}"),
            Self::FrameBuffer(error) => write!(formatter, "framebuffer NSBMD: {error}"),
            Self::TextureArchive(error) => write!(formatter, "arquivo NSBTX: {error}"),
            Self::InvalidModelMember(error) => write!(formatter, "membro NSBMD inválido: {error}"),
            Self::InvalidTextureArchiveMember(error) => {
                write!(formatter, "membro NSBTX inválido: {error}")
            }
            Self::MissingTextureName { name } => {
                write!(formatter, "textura NSBTX não encontrada: {name}")
            }
            Self::TextureDecode { name, source } => {
                write!(formatter, "falha ao decodificar a textura {name}: {source}")
            }
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar os bindings de textura")
            }
            Self::Render(error) => write!(formatter, "renderização NSBMD: {error}"),
            Self::NodePose(error) => write!(formatter, "pose NSBMD: {error}"),
            Self::Nsbca(error) => write!(formatter, "animação NSBCA: {error}"),
        }
    }
}

impl Error for EidosNsbmdSceneError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Model(error) => Some(error),
            Self::FrameBuffer(error) => Some(error),
            Self::TextureArchive(error) => Some(error),
            Self::InvalidModelMember(error) | Self::InvalidTextureArchiveMember(error) => {
                Some(error)
            }
            Self::TextureDecode { source, .. } | Self::Render(source) | Self::NodePose(source) => {
                Some(source)
            }
            Self::Nsbca(error) => Some(error),
            Self::MissingTextureName { .. } | Self::AllocationFailed => None,
        }
    }
}

/// Modelo NSBMD e imagens RGBA8 decodificadas apenas para as texturas referenciadas.
pub struct EidosNsbmdNsbtxScene {
    model: EidosNsbmdModel,
    textures: Vec<(String, EidosRgbaImage)>,
    bind_pose: Vec<G3dMatrix4>,
}

impl EidosNsbmdNsbtxScene {
    /// Abre o modelo e o arquivo de texturas a partir de membros NARC já selecionados pelo VFS.
    ///
    /// Os dois NARC podem ser iguais ou diferentes. O decoder só materializa as texturas
    /// referenciadas pelas shapes do modelo, evitando carregar imagens não utilizadas.
    pub fn from_narcs(
        model_narc_bytes: &[u8],
        model_member_index: usize,
        texture_narc_bytes: &[u8],
        texture_member_index: usize,
    ) -> Result<Self, EidosNsbmdSceneError> {
        let model = load_nsbmd_from_narc(model_narc_bytes, model_member_index)
            .map_err(EidosNsbmdSceneError::Model)?;
        let texture_archive = load_nsbtx_from_narc(texture_narc_bytes, texture_member_index)
            .map_err(EidosNsbmdSceneError::TextureArchive)?;
        Self::from_archives(model, texture_archive)
    }

    /// Abre diretamente os bytes NSBMD e NSBTX de membros já resolvidos pelo VFS.
    ///
    /// Use esta entrada quando o VFS já aplicou overrides de membros NARC.
    /// Os bytes recebidos são os membros Nitro, não os contêineres NARC.
    pub fn from_narc_members(
        model_member: &[u8],
        texture_member: &[u8],
    ) -> Result<Self, EidosNsbmdSceneError> {
        let model = EidosNsbmdModel::from_narc_member(model_member)
            .map_err(EidosNsbmdSceneError::InvalidModelMember)?;
        let texture_archive = EidosNsbtxArchive::from_narc_member(texture_member)
            .map_err(EidosNsbmdSceneError::InvalidTextureArchiveMember)?;
        Self::from_archives(model, texture_archive)
    }

    fn from_archives(
        model: EidosNsbmdModel,
        texture_archive: EidosNsbtxArchive,
    ) -> Result<Self, EidosNsbmdSceneError> {
        const MAX_MODEL_SHAPES: u32 = 4096;
        let shape_count = model.shape_count();
        if shape_count > MAX_MODEL_SHAPES {
            return Err(EidosNsbmdSceneError::AllocationFailed);
        }
        let mut names = Vec::<String>::new();
        names
            .try_reserve_exact(shape_count as usize)
            .map_err(|_| EidosNsbmdSceneError::AllocationFailed)?;
        for shape_index in 0..shape_count {
            if let Some(name) = model
                .shape(shape_index)
                .and_then(|shape| shape.texture_name)
                && !names.iter().any(|existing| existing == &name)
            {
                names.push(name);
            }
        }

        let mut textures = Vec::new();
        textures
            .try_reserve_exact(names.len())
            .map_err(|_| EidosNsbmdSceneError::AllocationFailed)?;
        for name in names {
            let mut found = None;
            for texture_index in 0..texture_archive.texture_count() {
                if let Some(info) = texture_archive.texture_info(texture_index)
                    && info.name == name
                {
                    found = Some(texture_index);
                    break;
                }
            }
            let texture_index = found
                .ok_or_else(|| EidosNsbmdSceneError::MissingTextureName { name: name.clone() })?;
            let image = texture_archive
                .decode_texture(texture_index)
                .map_err(|source| EidosNsbmdSceneError::TextureDecode {
                    name: name.clone(),
                    source,
                })?;
            textures.push((name, image));
        }

        const MAX_MODEL_NODES: u32 = 4096;
        let node_count = model.node_count();
        if node_count > MAX_MODEL_NODES {
            return Err(EidosNsbmdSceneError::AllocationFailed);
        }
        let mut bind_pose = Vec::new();
        bind_pose
            .try_reserve_exact(node_count as usize)
            .map_err(|_| EidosNsbmdSceneError::AllocationFailed)?;
        for index in 0..node_count {
            let node = model.node(index).ok_or_else(|| {
                EidosNsbmdSceneError::NodePose(EidosNativeError::ModelNodeIndexOutOfRange(index))
            })?;
            bind_pose.push(G3dMatrix4::from_rows([
                [
                    node.local.elements[0],
                    node.local.elements[1],
                    node.local.elements[2],
                    node.local.elements[3],
                ],
                [
                    node.local.elements[4],
                    node.local.elements[5],
                    node.local.elements[6],
                    node.local.elements[7],
                ],
                [
                    node.local.elements[8],
                    node.local.elements[9],
                    node.local.elements[10],
                    node.local.elements[11],
                ],
                [
                    node.local.elements[12],
                    node.local.elements[13],
                    node.local.elements[14],
                    node.local.elements[15],
                ],
            ]));
        }

        Ok(Self { model, textures, bind_pose })
    }

    /// Número de imagens decodificadas e associadas ao modelo.
    #[must_use]
    pub fn texture_count(&self) -> usize {
        self.textures.len()
    }

    /// Número de nodes/bones da hierarquia NSBMD.
    #[must_use]
    pub fn node_count(&self) -> u32 {
        self.model.node_count()
    }

    /// Metadados e matrizes atuais de um node/bone.
    #[must_use]
    pub fn node(&self, index: u32) -> Option<EidosModelNode> {
        self.model.node(index)
    }

    /// Número de ocorrências shape/node preservadas pelo render-command stream.
    #[must_use]
    pub fn draw_count(&self) -> u32 {
        self.model.draw_count()
    }

    /// Shape e node associados a uma ocorrência de desenho.
    #[must_use]
    pub fn draw(&self, index: u32) -> Option<EidosModelDraw> {
        self.model.draw(index)
    }

    /// Atualiza a pose local de um node e recalcula a hierarquia mundial.
    ///
    /// O pai original e as demais associações do modelo são preservados.
    pub fn set_node_local(
        &mut self,
        index: u32,
        local: &EidosMatrix4,
    ) -> Result<(), EidosNsbmdSceneError> {
        self.model
            .set_node_local(index, local)
            .map_err(EidosNsbmdSceneError::NodePose)
    }

    /// Aplica as trilhas NSBCA aos bones e atualiza a hierarquia local/world.
    ///
    /// Retorna a quantidade de nodes que receberam pelo menos um canal TRS.
    /// Cada quadro começa na pose-base NSBMD; nodes sem trilha voltam à pose-base.
    /// Isso evita acumular poses antigas ao alternar animações.
    ///
    /// # Errors
    ///
    /// Retorna erro para índices de bone inválidos, curvas corrompidas ou matrizes
    /// que excedam o intervalo fx32.
    pub fn apply_nsbca_frame(
        &mut self,
        animation: &EidosNsbcaAnimation,
        frame: u16,
    ) -> Result<usize, EidosNsbmdSceneError> {
        let mut updates = Vec::new();
        updates
            .try_reserve_exact(animation.track_count())
            .map_err(|_| EidosNsbmdSceneError::AllocationFailed)?;
        for target in animation.target_indices() {
            let index = u32::from(target);
            let node = self.node(index).ok_or_else(|| {
                EidosNsbmdSceneError::Nsbca(EidosNsbcaError::TargetNodeOutOfRange {
                    target,
                    node_count: self.node_count(),
                })
            })?;
            if let Some(local) = animation
                .sample_local_matrix(&node, frame)
                .map_err(EidosNsbmdSceneError::Nsbca)?
            {
                updates.push((index, local));
            }
        }

        // Stage all curve samples before mutating the model. Then restore the
        // original NSBMD pose so tracks missing from this animation cannot
        // retain a stale transform from the previously displayed animation.
        for (index, local) in self.bind_pose.iter().enumerate() {
            let index = u32::try_from(index)
                .map_err(|_| EidosNsbmdSceneError::AllocationFailed)?;
            self.model
                .set_node_local(index, local)
                .map_err(EidosNsbmdSceneError::NodePose)?;
        }
        for (index, local) in updates.iter() {
            self.model
                .set_node_local(*index, local)
                .map_err(EidosNsbmdSceneError::NodePose)?;
        }
        Ok(updates.len())
    }

    /// Renderiza o modelo e converte sua imagem final para BG0 3D de Platinum.
    ///
    /// O framebuffer resultante pode ser passado para
    /// `Hardware2dHostSession::render_with_main_3d`. A conversão preserva RGBA8
    /// e reinicia a profundidade porque o decoder Eidos retorna a imagem já
    /// rasterizada, não o Z-buffer original.
    pub fn render_g3d_frame_buffer(
        &self,
        width: u32,
        height: u32,
        view: &EidosMatrix4,
        projection: &EidosMatrix4,
    ) -> Result<G3dFrameBuffer, EidosNsbmdSceneError> {
        let image = self.render_rgba(width, height, view, projection)?;
        G3dFrameBuffer::from_rgba8_bytes(image.width, image.height, &image.pixels)
            .map_err(EidosNsbmdSceneError::FrameBuffer)
    }

    /// Renderiza o modelo com view/projection em fx32 20.12 e suas texturas NSBTX.
    pub fn render_rgba(
        &self,
        width: u32,
        height: u32,
        view: &EidosMatrix4,
        projection: &EidosMatrix4,
    ) -> Result<EidosRgbaImage, EidosNsbmdSceneError> {
        let mut bindings = Vec::new();
        bindings
            .try_reserve_exact(self.textures.len())
            .map_err(|_| EidosNsbmdSceneError::AllocationFailed)?;
        for (name, image) in &self.textures {
            bindings.push(EidosModelTextureBinding { name, image });
        }
        self.model
            .render_rgba_with_textures(width, height, view, projection, &bindings)
            .map_err(EidosNsbmdSceneError::Render)
    }
}

/// Carrega e associa um NSBMD e seu NSBTX usando os parsers NARC do Arkeon.
pub fn load_nsbmd_scene_from_narcs(
    model_narc_bytes: &[u8],
    model_member_index: usize,
    texture_narc_bytes: &[u8],
    texture_member_index: usize,
) -> Result<EidosNsbmdNsbtxScene, EidosNsbmdSceneError> {
    EidosNsbmdNsbtxScene::from_narcs(
        model_narc_bytes,
        model_member_index,
        texture_narc_bytes,
        texture_member_index,
    )
}

#[cfg(test)]
mod narc_bridge_tests {
    use super::{EidosNarcModelError, load_nsbmd_from_narc};
    use arkeon_cartridge::NarcError;

    #[test]
    fn narc_bridge_uses_the_existing_nitro_parser() {
        let result = load_nsbmd_from_narc(b"not a NARC", 0);
        assert!(matches!(
            result,
            Err(EidosNarcModelError::InvalidArchive(NarcError::TooShort(_)))
        ));
    }
}
