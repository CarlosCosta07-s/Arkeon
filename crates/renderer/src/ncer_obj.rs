//! Renderiza uma célula NCER usando o rasterizador OBJ existente.
//!
//! A rotina constrói uma OAM temporária a partir dos atributos CEBK, resolve
//! as matrizes afins compartilhadas e delega a rasterização ao ObjLayer. Os
//! tiles continuam sendo fornecidos pelo chamador, já mapeados como VRAM OBJ.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use arkeon_cartridge::{NanrCellResolveError, NanrFrameProperty, NanrPlayer, NcerError, NcerFile};

use crate::mosaic::MosaicSize;
use crate::obj::{
    OAM_BYTES, ObjAffineMatrix, ObjError, ObjLayer, ObjMapping, ObjPixel, ObjRenderResult,
};

const OAM_ENTRY_BYTES: usize = 8;
const OAM_ENTRY_COUNT: usize = 128;
const AFFINE_MATRIX_COUNT: usize = 32;
const _: () = assert!(OAM_BYTES.is_multiple_of(OAM_ENTRY_BYTES));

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
    /// O frame NANR não pôde ser resolvido para uma célula NCER.
    NanrCellResolve(NanrCellResolveError),
    /// Uma escala NANR nula não possui transformação inversa.
    ZeroAffineScale,
    /// O tamanho do buffer calculado para uma translação excede o limite host.
    OutputSizeOverflow,
    /// Os buffers produzidos pelo rasterizador não correspondem às dimensões solicitadas.
    InvalidRenderedFrameBuffer {
        /// Número de pixels esperado.
        expected: usize,
        /// Número de pixels de cor recebido.
        pixels: usize,
        /// Número de bytes na máscara OBJ window recebida.
        window_mask: usize,
    },
}

impl Display for NcerObjRenderError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::CellBank(error) => write!(formatter, "banco NCER inválido: {error}"),
            Self::MissingAffineMatrix(index) => {
                write!(formatter, "a célula requer a matriz OBJ afim {index}")
            }
            Self::InvalidAffineMatrixIndex(index) => write!(
                formatter,
                "índice de matriz OBJ afim fora de 0..32: {index}"
            ),
            Self::DuplicateAffineMatrix(index) => write!(
                formatter,
                "matriz OBJ afim {index} foi definida mais de uma vez"
            ),
            Self::TooManyObjects { requested, maximum } => write!(
                formatter,
                "célula NCER contém {requested} objetos; OAM suporta no máximo {maximum}"
            ),
            Self::Obj(error) => write!(formatter, "falha no rasterizador OBJ: {error}"),
            Self::NanrCellResolve(error) => {
                write!(formatter, "falha ao resolver o frame NANR: {error}")
            }
            Self::ZeroAffineScale => formatter
                .write_str("a transformação afim NANR possui escala horizontal ou vertical nula"),
            Self::OutputSizeOverflow => {
                formatter.write_str("tamanho do frame animado excede o limite host")
            }
            Self::InvalidRenderedFrameBuffer {
                expected,
                pixels,
                window_mask,
            } => write!(
                formatter,
                "buffers OBJ inconsistentes: esperado {expected}, pixels {pixels}, máscara {window_mask}"
            ),
        }
    }
}

impl Error for NcerObjRenderError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::CellBank(error) => Some(error),
            Self::Obj(error) => Some(error),
            Self::NanrCellResolve(error) => Some(error),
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

impl From<NanrCellResolveError> for NcerObjRenderError {
    fn from(error: NanrCellResolveError) -> Self {
        Self::NanrCellResolve(error)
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
    frame_size: (u32, u32),
    mosaic: MosaicSize,
) -> Result<ObjRenderResult, NcerObjRenderError> {
    let (width, height) = frame_size;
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
    for entry in oam.as_mut_slice().as_chunks_mut::<OAM_ENTRY_BYTES>().0 {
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
    for (index, (matrix, required)) in matrix_table.into_iter().zip(required_matrices).enumerate() {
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

/// Renderiza a célula selecionada pelo frame atual de uma sequência NANR.
///
/// O relógio é fornecido pelo chamador e permanece independente do renderer.
/// Propriedades CellIndex e Translation são aplicadas; propriedades Affine
/// são recusadas explicitamente até a pilha de matrizes de sprite estar integrada.
/// Sequências MultiCell também são recusadas pelo resolvedor NANR/NCER.
pub fn render_nanr_cell_frame(
    player: &NanrPlayer<'_, '_>,
    cell_bank: &NcerFile<'_>,
    tiles: &[u8],
    mapping: ObjMapping,
    affine_matrices: &[(u8, ObjAffineMatrix)],
    frame_size: (u32, u32),
    mosaic: MosaicSize,
) -> Result<ObjRenderResult, NcerObjRenderError> {
    let (width, height) = frame_size;
    let animated_cell = player.current_ncer_cell(cell_bank)?;
    let frame = render_ncer_cell(
        cell_bank,
        usize::from(animated_cell.cell_index),
        tiles,
        mapping,
        affine_matrices,
        frame_size,
        mosaic,
    )?;

    match animated_cell.property {
        NanrFrameProperty::CellIndex { .. } => Ok(frame),
        NanrFrameProperty::Translation {
            translate_x,
            translate_y,
            ..
        } => translate_obj_render_result(frame, width, height, translate_x, translate_y),
        NanrFrameProperty::Affine {
            rotation,
            scale_x,
            scale_y,
            translate_x,
            translate_y,
            ..
        } => affine_obj_render_result(
            frame,
            width,
            height,
            rotation,
            scale_x,
            scale_y,
            translate_x,
            translate_y,
        ),
    }
}

/// Aplica a transformação afim do frame NANR ao resultado OBJ já rasterizado.
///
/// As escalas NANR usam 20.12; o ângulo percorre uma volta em 16 bits.
/// O mapeamento inverso mantém prioridade e máscara OBJ window durante o
/// reamostramento. A precisão deve ser comparada com cenas reais do jogo.
// The arguments mirror the fields of a single NANR affine property and its target frame.
#[allow(clippy::too_many_arguments)]
fn affine_obj_render_result(
    frame: ObjRenderResult,
    width: u32,
    height: u32,
    rotation: u16,
    scale_x: i32,
    scale_y: i32,
    translate_x: i16,
    translate_y: i16,
) -> Result<ObjRenderResult, NcerObjRenderError> {
    if scale_x == 0 || scale_y == 0 {
        return Err(NcerObjRenderError::ZeroAffineScale);
    }

    let width = usize::try_from(width).map_err(|_| NcerObjRenderError::OutputSizeOverflow)?;
    let height = usize::try_from(height).map_err(|_| NcerObjRenderError::OutputSizeOverflow)?;
    let expected = width
        .checked_mul(height)
        .ok_or(NcerObjRenderError::OutputSizeOverflow)?;
    if frame.pixels.len() != expected || frame.obj_window_mask.len() != expected {
        return Err(NcerObjRenderError::InvalidRenderedFrameBuffer {
            expected,
            pixels: frame.pixels.len(),
            window_mask: frame.obj_window_mask.len(),
        });
    }

    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(expected)
        .map_err(|_| NcerObjRenderError::Obj(ObjError::AllocationFailed))?;
    pixels.resize(expected, ObjPixel::default());

    let mut obj_window_mask = Vec::new();
    obj_window_mask
        .try_reserve_exact(expected)
        .map_err(|_| NcerObjRenderError::Obj(ObjError::AllocationFailed))?;
    obj_window_mask.resize(expected, 0);

    let angle = f64::from(rotation) * (std::f64::consts::TAU / 65_536.0);
    let (sin, cos) = angle.sin_cos();
    let sx = f64::from(scale_x) / 4096.0;
    let sy = f64::from(scale_y) / 4096.0;
    let tx = f64::from(translate_x);
    let ty = f64::from(translate_y);

    for destination_y in 0..height {
        for destination_x in 0..width {
            // Coordenadas no centro do pixel evitam deslocamento de meia unidade.
            let dx = destination_x as f64 + 0.5 - tx;
            let dy = destination_y as f64 + 0.5 - ty;
            let source_x = (cos * dx + sin * dy) / sx;
            let source_y = (-sin * dx + cos * dy) / sy;
            if !source_x.is_finite() || !source_y.is_finite() {
                continue;
            }
            let source_x = source_x.floor();
            let source_y = source_y.floor();
            if source_x < 0.0
                || source_y < 0.0
                || source_x >= width as f64
                || source_y >= height as f64
            {
                continue;
            }
            let source_index = source_y as usize * width + source_x as usize;
            let destination_index = destination_y * width + destination_x;
            pixels[destination_index] = frame.pixels[source_index];
            obj_window_mask[destination_index] = frame.obj_window_mask[source_index];
        }
    }

    Ok(ObjRenderResult {
        pixels,
        obj_window_mask,
    })
}

fn translate_obj_render_result(
    frame: ObjRenderResult,
    width: u32,
    height: u32,
    translate_x: i16,
    translate_y: i16,
) -> Result<ObjRenderResult, NcerObjRenderError> {
    let width = usize::try_from(width).map_err(|_| NcerObjRenderError::OutputSizeOverflow)?;
    let height = usize::try_from(height).map_err(|_| NcerObjRenderError::OutputSizeOverflow)?;
    let width_i64 = i64::try_from(width).map_err(|_| NcerObjRenderError::OutputSizeOverflow)?;
    let height_i64 = i64::try_from(height).map_err(|_| NcerObjRenderError::OutputSizeOverflow)?;
    let expected = width
        .checked_mul(height)
        .ok_or(NcerObjRenderError::OutputSizeOverflow)?;
    if frame.pixels.len() != expected || frame.obj_window_mask.len() != expected {
        return Err(NcerObjRenderError::InvalidRenderedFrameBuffer {
            expected,
            pixels: frame.pixels.len(),
            window_mask: frame.obj_window_mask.len(),
        });
    }

    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(expected)
        .map_err(|_| NcerObjRenderError::Obj(ObjError::AllocationFailed))?;
    pixels.resize(expected, ObjPixel::default());

    let mut obj_window_mask = Vec::new();
    obj_window_mask
        .try_reserve_exact(expected)
        .map_err(|_| NcerObjRenderError::Obj(ObjError::AllocationFailed))?;
    obj_window_mask.resize(expected, 0);

    for source_y in 0..height {
        let destination_y = i64::try_from(source_y)
            .map_err(|_| NcerObjRenderError::OutputSizeOverflow)?
            + i64::from(translate_y);
        if !(0..height_i64).contains(&destination_y) {
            continue;
        }
        let destination_y =
            usize::try_from(destination_y).map_err(|_| NcerObjRenderError::OutputSizeOverflow)?;

        for source_x in 0..width {
            let destination_x = i64::try_from(source_x)
                .map_err(|_| NcerObjRenderError::OutputSizeOverflow)?
                + i64::from(translate_x);
            if !(0..width_i64).contains(&destination_x) {
                continue;
            }
            let destination_x = usize::try_from(destination_x)
                .map_err(|_| NcerObjRenderError::OutputSizeOverflow)?;

            let source_index = source_y * width + source_x;
            let destination_index = destination_y * width + destination_x;
            pixels[destination_index] = frame.pixels[source_index];
            obj_window_mask[destination_index] = frame.obj_window_mask[source_index];
        }
    }

    Ok(ObjRenderResult {
        pixels,
        obj_window_mask,
    })
}

#[cfg(test)]
mod tests {
    use super::{NcerObjRenderError, render_nanr_cell_frame, render_ncer_cell};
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

    fn sample_translation_nanr(translate_x: i16, translate_y: i16) -> Vec<u8> {
        const BANK_HEADER_SIZE: usize = 0x18;
        const SEQUENCE_SIZE: usize = 0x10;
        const FRAME_SIZE: usize = 0x08;
        const PROPERTY_SIZE: usize = 0x08;

        let sequence_offset = BANK_HEADER_SIZE;
        let frame_offset = sequence_offset + SEQUENCE_SIZE;
        let properties_offset = frame_offset + FRAME_SIZE;
        let bank_size = properties_offset + PROPERTY_SIZE;
        let section_size = SECTION_HEADER_SIZE + bank_size;
        let file_size = FILE_HEADER_SIZE + section_size;
        let mut bytes = vec![0_u8; file_size];

        bytes[0..4].copy_from_slice(b"RNAN");
        bytes[4..6].copy_from_slice(&[0xFF, 0xFE]);
        write_u16(&mut bytes, 6, 0x0100);
        write_u32(&mut bytes, 8, file_size as u32);
        write_u16(&mut bytes, 0x0C, FILE_HEADER_SIZE as u16);
        write_u16(&mut bytes, 0x0E, 1);

        let section = FILE_HEADER_SIZE;
        bytes[section..section + 4].copy_from_slice(b"KNBA");
        write_u32(&mut bytes, section + 4, section_size as u32);
        let bank = section + SECTION_HEADER_SIZE;
        write_u16(&mut bytes, bank, 1);
        write_u16(&mut bytes, bank + 2, 1);
        write_u32(&mut bytes, bank + 4, sequence_offset as u32);
        write_u32(&mut bytes, bank + 8, frame_offset as u32);
        write_u32(&mut bytes, bank + 12, properties_offset as u32);

        let sequence = bank + sequence_offset;
        write_u32(&mut bytes, sequence, 1);
        write_u16(&mut bytes, sequence + 4, 2);
        write_u16(&mut bytes, sequence + 6, 1);
        write_u32(&mut bytes, sequence + 8, 1);
        write_u32(&mut bytes, sequence + 12, 0);

        let frame = bank + frame_offset;
        write_u32(&mut bytes, frame, 0);
        write_u16(&mut bytes, frame + 4, 1);
        write_u16(&mut bytes, frame + 6, 0);

        let property = bank + properties_offset;
        write_u16(&mut bytes, property, 0);
        write_u16(&mut bytes, property + 2, 0);
        write_u16(&mut bytes, property + 4, translate_x as u16);
        write_u16(&mut bytes, property + 6, translate_y as u16);
        bytes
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
            (8, 8),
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
    fn renders_the_current_nanr_cell_and_applies_frame_translation() {
        let ncer_bytes = sample_ncer(0, 0, (2 << 12) | (1 << 10));
        let nanr_bytes = sample_translation_nanr(1, 1);
        let cell_bank = arkeon_cartridge::NcerFile::parse(&ncer_bytes).unwrap();
        let animation = arkeon_cartridge::NanrFile::parse(&nanr_bytes).unwrap();
        let player = arkeon_cartridge::NanrPlayer::new(&animation, 0).unwrap();
        let tiles = sample_tiles();

        let frame = render_nanr_cell_frame(
            &player,
            &cell_bank,
            &tiles,
            ObjMapping::OneDimensional { boundary_shift: 0 },
            &[],
            (8, 8),
            MosaicSize::one(),
        )
        .unwrap();

        assert_eq!(frame.pixels.len(), 64);
        assert_eq!(frame.pixels[0].pixel.index, 0);
        assert_eq!(frame.pixels[9].pixel.index, 1);
        assert_eq!(frame.pixels[9].pixel.bank, 2);
        assert_eq!(frame.pixels[9].priority, 1);
        assert_eq!(frame.obj_window_mask.len(), 64);
    }

    fn sample_affine_nanr(
        rotation: u16,
        scale_x: i32,
        scale_y: i32,
        translate_x: i16,
        translate_y: i16,
    ) -> Vec<u8> {
        const BANK_HEADER_SIZE: usize = 0x18;
        const SEQUENCE_SIZE: usize = 0x10;
        const FRAME_SIZE: usize = 0x08;
        const PROPERTY_SIZE: usize = 0x10;

        let sequence_offset = BANK_HEADER_SIZE;
        let frame_offset = sequence_offset + SEQUENCE_SIZE;
        let properties_offset = frame_offset + FRAME_SIZE;
        let bank_size = properties_offset + PROPERTY_SIZE;
        let section_size = SECTION_HEADER_SIZE + bank_size;
        let file_size = FILE_HEADER_SIZE + section_size;
        let mut bytes = vec![0_u8; file_size];

        bytes[0..4].copy_from_slice(b"RNAN");
        bytes[4..6].copy_from_slice(&[0xFF, 0xFE]);
        write_u16(&mut bytes, 6, 0x0100);
        write_u32(&mut bytes, 8, file_size as u32);
        write_u16(&mut bytes, 0x0C, FILE_HEADER_SIZE as u16);
        write_u16(&mut bytes, 0x0E, 1);

        let section = FILE_HEADER_SIZE;
        bytes[section..section + 4].copy_from_slice(b"KNBA");
        write_u32(&mut bytes, section + 4, section_size as u32);
        let bank = section + SECTION_HEADER_SIZE;
        write_u16(&mut bytes, bank, 1);
        write_u16(&mut bytes, bank + 2, 1);
        write_u32(&mut bytes, bank + 4, sequence_offset as u32);
        write_u32(&mut bytes, bank + 8, frame_offset as u32);
        write_u32(&mut bytes, bank + 12, properties_offset as u32);

        let sequence = bank + sequence_offset;
        write_u32(&mut bytes, sequence, 1);
        write_u16(&mut bytes, sequence + 4, 1);
        write_u16(&mut bytes, sequence + 6, 1);
        write_u32(&mut bytes, sequence + 8, 1);

        let frame = bank + frame_offset;
        write_u32(&mut bytes, frame, 0);
        write_u16(&mut bytes, frame + 4, 1);

        let property = bank + properties_offset;
        write_u16(&mut bytes, property, 0);
        write_u16(&mut bytes, property + 2, rotation);
        write_u32(&mut bytes, property + 4, scale_x as u32);
        write_u32(&mut bytes, property + 8, scale_y as u32);
        write_u16(&mut bytes, property + 12, translate_x as u16);
        write_u16(&mut bytes, property + 14, translate_y as u16);
        bytes
    }

    #[test]
    fn renders_nanr_affine_transform_with_fixed_point_scale_and_translation() {
        let ncer_bytes = sample_ncer(0, 0, (2 << 12) | (1 << 10));
        let nanr_bytes = sample_affine_nanr(0, 8192, 4096, 1, 0);
        let cell_bank = arkeon_cartridge::NcerFile::parse(&ncer_bytes).unwrap();
        let animation = arkeon_cartridge::NanrFile::parse(&nanr_bytes).unwrap();
        let player = arkeon_cartridge::NanrPlayer::new(&animation, 0).unwrap();
        let frame = render_nanr_cell_frame(
            &player,
            &cell_bank,
            &sample_tiles(),
            ObjMapping::OneDimensional { boundary_shift: 0 },
            &[],
            (8, 8),
            MosaicSize::one(),
        )
        .unwrap();

        assert_eq!(frame.pixels[1].pixel.index, 1);
        assert_eq!(frame.pixels[3].pixel.index, 2);
        assert_eq!(frame.obj_window_mask.len(), 64);
    }

    #[test]
    fn rejects_nanr_affine_transform_with_zero_scale() {
        let ncer_bytes = sample_ncer(0, 0, (2 << 12) | (1 << 10));
        let nanr_bytes = sample_affine_nanr(0, 0, 4096, 0, 0);
        let cell_bank = arkeon_cartridge::NcerFile::parse(&ncer_bytes).unwrap();
        let animation = arkeon_cartridge::NanrFile::parse(&nanr_bytes).unwrap();
        let player = arkeon_cartridge::NanrPlayer::new(&animation, 0).unwrap();
        assert!(matches!(
            render_nanr_cell_frame(
                &player,
                &cell_bank,
                &sample_tiles(),
                ObjMapping::OneDimensional { boundary_shift: 0 },
                &[],
                (8, 8),
                MosaicSize::one(),
            ),
            Err(NcerObjRenderError::ZeroAffineScale)
        ));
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
                (8, 8),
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
            (8, 8),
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
                (8, 8),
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
                (8, 8),
                MosaicSize::one(),
            ),
            Err(NcerObjRenderError::InvalidAffineMatrixIndex(32))
        ));
    }
}
