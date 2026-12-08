//! Adaptadores de integração entre os formatos Nitro do Arkeon e o núcleo C99 Eidos.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_cartridge::{NarcArchive, NarcError};

use crate::g3d::G3dMatrix4;

pub use arkeon_eidos_native::{
    EidosClipVertex, EidosGxFrame, EidosModelShape, EidosModelTextureBinding, EidosNativeError,
    EidosNsbmdModel, EidosRgbaImage, decode_texture_rgba, rasterize_solid_triangle,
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
