//! Renderiza uma célula NCER usando o rasterizador OBJ existente.
//!
//! A rotina constrói uma OAM temporária a partir dos atributos CEBK, resolve
//! as matrizes afins compartilhadas e delega a rasterização ao ObjLayer. Os
//! tiles continuam sendo fornecidos pelo chamador, já mapeados como VRAM OBJ.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_cartridge::{NcerError, NcerFile};

use crate::mosaic::MosaicSize;
use crate::obj::{
    OAM_BYTES, ObjAffineMatrix, ObjError, ObjLayer, ObjMapping, ObjRenderResult,
};

const OAM_ENTRY_BYTES: usize = 8;
const OAM_ENTRY_COUNT: usize = 128;
const AFFINE_MATRIX_COUNT: usize = 32;

/// Erros ao preparar ou rasterizar uma célula NCER.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NcerObjRenderError {
    /// O banco NCER ou o índice de célula é inválido.
    CellBank(NcerError),
    /// Um dos atributos de objeto referencia uma matriz não fornecida.
    MissingAffineMatrix(u8),
    /// A lista fornecida contém um índice de matriz fora de 0..32.
    InvalidAffineMatrixIndex(u8),
    /// A lista fornecida contém mais de uma definição para a mesma matriz.
    DuplicateAffineMatrix(u8),
    /// A célula contém mais objetos do que a OAM do DS comporta.
    TooManyObjects {
        /// Número de objetos declarado pela célula.
        requested: usize,
        /// Número máximo de entradas OAM.
        maximum: usize,
    },
    /// O rasterizador OBJ recusou a OAM, os tiles ou um recurso do hardware.
    Obj(ObjError),
}

impl Display for NcerObjRenderError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::CellBank(error) => write!(formatter, "banco NCER inválido: {error}"),
            Self::MissingAffineMatrix(index) => {
                write!(formatter, "a célula requer a matriz OBJ afim {index}")
            }
            Self::InvalidAffineMatrixIndex(index) => {
                write!(formatter, "índice de matriz OBJ afim fora de 0..32: {index}")
            }
            Self::DuplicateAffineMatrix(index) => {
                write!(formatter, "matriz OBJ afim {index} foi definida mais de uma vez")
            }
            Self::TooManyObjects { requested, maximum } => write!(
                formatter,
                "célula NCER contém {requested} objetos; OAM suporta no máximo {maximum}"
            ),
            Self::Obj(error) => write!(formatter, "falha no rasterizador OBJ: {error}"),
        }
    }
}

impl Error for NcerObjRenderError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::CellBank(error) => Some(error),
            Self::Obj(error) => Some(error),
            _ => None,
        }
    }
}

impl From<NcerError> for NcerObjRenderError {
    fn from(error: NcerError) -> Self {
        Self::CellBank(error)
    }
}

impl From<ObjError> for NcerObjRenderError {
    fn from(error: ObjError) -> Self {
        Self::Obj(error)
    }
}

/// Rasteriza os objetos de uma célula NCER em uma camada OBJ indexada.
///
/// tiles deve conter o banco de caracteres OBJ já carregado em ordem de VRAM.
/// mapping escolhe o mapeamento 1D/2D usado pelo hardware. Cada matriz afim
/// referenciada pelos objetos da célula deve aparecer em affine_matrices com
/// seu índice de 5 bits e os quatro parâmetros PA/PB/PC/PD em 8.8.
///
/// O resultado mantém índice de cor, banco de paleta e prioridade. A conversão
/// BGR555/RGBA e a composição com BGs continuam a cargo do compositor 2D.
pub fn render_ncer_cell(
    cell_bank: &NcerFile<'_>,
    cell_index: usize,
    tiles: &[u8],
    mapping: ObjMapping,
    affine_matrices: &[(u8, ObjAffineMatrix)],
    width: u32,
    height: u32,
    mosaic: MosaicSize,
) -> Result<ObjRenderResult, NcerObjRenderError> {
    let cell = cell_bank.cell(cell_index)?;
    let object_count = cell.number_objects();
    if object_count > OAM_ENTRY_COUNT {
        return Err(NcerObjRenderError::TooManyObjects {
            requested: object_count,
            maximum: OAM_ENTRY_COUNT,
        });
    }

    let mut matrix_table = [None; AFFINE_MATRIX_COUNT];
    for (index, matrix) in affine_matrices {
        let slot = usize::from(*index);
        if slot >= AFFINE_MATRIX_COUNT {
            return Err(NcerObjRenderError::InvalidAffineMatrixIndex(*index));
        }
        if matrix_table[slot].replace(*matrix).is_some() {
            return Err(NcerObjRenderError::DuplicateAffineMatrix(*index));
        }
    }

    let mut oam = vec![0_u8; OAM_BYTES];
    // OAM 0x0200 esconde uma entrada não-afim sem alterar os outros registros.
    for entry in oam.chunks_exact_mut(OAM_ENTRY_BYTES) {
        entry[..2].copy_from_slice(&0x0200_u16.to_le_bytes());
    }

    let mut required_matrices = [false; AFFINE_MATRIX_COUNT];
    for (entry, object) in cell_bank.objects(cell_index)?.enumerate() {
        let offset = entry * OAM_ENTRY_BYTES;
        oam[offset..offset + 2].copy_from_slice(&object.attr0.to_le_bytes());
        oam[offset + 2..offset + 4].copy_from_slice(&object.attr1.to_le_bytes());
        oam[offset + 4..offset + 6].copy_from_slice(&object.attr2.to_le_bytes());

        if let Some(index) = object.affine_index() {
            let slot = usize::from(index);
            if matrix_table[slot].is_none() {
                return Err(NcerObjRenderError::MissingAffineMatrix(index));
            }
            required_matrices[slot] = true;
        }
    }

    // Os quatro halfwords de parâmetros de cada matriz ocupam attr3 de um
    // grupo de quatro entradas OAM; esses campos não afetam attr0/attr1/attr2.
    for (index, (matrix, required)) in matrix_table
        .into_iter()
        .zip(required_matrices)
        .enumerate()
    {
        if !required {
            continue;
        }
        let Some(matrix) = matrix else {
            continue;
        };
        for (part, value) in [matrix.pa, matrix.pb, matrix.pc, matrix.pd]
            .into_iter()
            .enumerate()
        {
            let entry = index * 4 + part;
            let offset = entry * OAM_ENTRY_BYTES + 6;
            oam[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }
    }

    let layer = ObjLayer::new(&oam, tiles, mapping)?;
    Ok(layer.render_frame_with_mosaic(width, height, mosaic)?)
}

#[cfg(test)]
mod tests {
    use super::{NcerObjRenderError, render_ncer_cell};
    use crate::mosaic::MosaicSize;
    use crate::obj::{ObjAffineMatrix, ObjMapping};

    const FILE_HEADER_SIZE: usize = 0x10;
    const SECTION_HEADER_SIZE: usize = 0x08;
    const CELL_BANK_HEADER_SIZE: usize = 0x18;
    const CELL_RECORD_SIZE: usize = 0x08;
    const OBJECT_ATTRIBUTE_SIZE: usize = 0x06;

    fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn sample_ncer(attr0: u16, attr1: u16, attr2: u16) -> Vec<u8> {
        let cell_offset = CELL_BANK_HEADER_SIZE;
        let objects_offset = cell_offset + CELL_RECORD_SIZE;
        let bank_size = objects_offset + OBJECT_ATTRIBUTE_SIZE;
        let section_size = SECTION_HEADER_SIZE + bank_size;
        let file_size = FILE_HEADER_SIZE + section_size;
        let mut bytes = vec![0_u8; file_size];

        bytes[0..4].copy_from_slice(b"RECN");
        bytes[4..6].copy_from_slice(&[0xFF, 0xFE]);
        write_u16(&mut bytes, 6, 0x0100);
        write_u32(&mut bytes, 8, file_size as u32);
        write_u16(&mut bytes, 0x0C, FILE_HEADER_SIZE as u16);
        write_u16(&mut bytes, 0x0E, 1);

        let section = FILE_HEADER_SIZE;
        bytes[section..section + 4].copy_from_slice(b"KBEC");
        write_u32(&mut bytes, section + 4, section_size as u32);
        let bank = section + SECTION_HEADER_SIZE;
        write_u16(&mut bytes, bank, 1);
        write_u16(&mut bytes, bank + 2, 0);
        write_u32(&mut bytes, bank + 4, cell_offset as u32);
        write_u32(&mut bytes, bank + 8, 0x20);

        let cell = bank + cell_offset;
        write_u16(&mut bytes, cell, 1);
        write_u32(&mut bytes, cell + 4, 0);
        let object = bank + objects_offset;
        write_u16(&mut bytes, object, attr0);
        write_u16(&mut bytes, object + 2, attr1);
        write_u16(&mut bytes, object + 4, attr2);
        bytes
    }

    fn sample_tiles() -> [u8; 32] {
        let mut tiles = [0_u8; 32];
        tiles[0] = 0x21;
        tiles[1] = 0x43;
        tiles
    }

    #[test]
    fn rasterizes_static_ncer_cell_through_obj_layer() {
        let bytes = sample_ncer(0, 0, (2 << 12) | (1 << 10));
        let cell = arkeon_cartridge::NcerFile::parse(&bytes).unwrap();
        let tiles = sample_tiles();
        let frame = render_ncer_cell(
            &cell,
            0,
            &tiles,
            ObjMapping::OneDimensional { boundary_shift: 0 },
            &[],
            8,
            8,
            MosaicSize::one(),
        )
        .unwrap();

        assert_eq!(frame.pixels.len(), 64);
        assert_eq!(frame.pixels[0].pixel.index, 1);
        assert_eq!(frame.pixels[0].pixel.bank, 2);
        assert_eq!(frame.pixels[0].priority, 1);
        assert_eq!(frame.pixels[1].pixel.index, 2);
        assert_eq!(frame.pixels[2].pixel.index, 3);
        assert_eq!(frame.pixels[3].pixel.index, 4);
    }

    #[test]
    fn rasterizes_affine_ncer_cell_using_five_bit_oam_matrix_index() {
        let affine_index = 26_u8;
        let bytes = sample_ncer(0x0100, u16::from(affine_index) << 9, 0);
        let cell = arkeon_cartridge::NcerFile::parse(&bytes).unwrap();
        let tiles = sample_tiles();
        let identity = ObjAffineMatrix::identity();

        assert!(matches!(
            render_ncer_cell(
                &cell,
                0,
                &tiles,
                ObjMapping::OneDimensional { boundary_shift: 0 },
                &[],
                8,
                8,
                MosaicSize::one(),
            ),
            Err(NcerObjRenderError::MissingAffineMatrix(index)) if index == affine_index
        ));

        let frame = render_ncer_cell(
            &cell,
            0,
            &tiles,
            ObjMapping::OneDimensional { boundary_shift: 0 },
            &[(affine_index, identity)],
            8,
            8,
            MosaicSize::one(),
        )
        .unwrap();
        assert_eq!(frame.pixels[0].pixel.index, 1);
        assert_eq!(frame.pixels[1].pixel.index, 2);
    }

    #[test]
    fn rejects_duplicate_or_out_of_range_affine_definitions() {
        let bytes = sample_ncer(0x0100, 2 << 9, 0);
        let cell = arkeon_cartridge::NcerFile::parse(&bytes).unwrap();
        let tiles = sample_tiles();
        let identity = ObjAffineMatrix::identity();

        assert!(matches!(
            render_ncer_cell(
                &cell,
                0,
                &tiles,
                ObjMapping::OneDimensional { boundary_shift: 0 },
                &[(2, identity), (2, identity)],
                8,
                8,
                MosaicSize::one(),
            ),
            Err(NcerObjRenderError::DuplicateAffineMatrix(2))
        ));
        assert!(matches!(
            render_ncer_cell(
                &cell,
                0,
                &tiles,
                ObjMapping::OneDimensional { boundary_shift: 0 },
                &[(32, identity)],
                8,
                8,
                MosaicSize::one(),
            ),
            Err(NcerObjRenderError::InvalidAffineMatrixIndex(32))
        ));
    }
}
