//! Leitor BTA0/SRT0 e amostrador de curvas SRT por material.
//!
//! A leitura segue os registros Nitro de SRT0 e as regras de avaliação
//! observadas em NitroSystem nsbta.c: constantes, FX16/FX32, passos 1/2/4 e
//! interpolação ponderada entre amostras. O envio da matriz GX é feito pelo NNS.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_SECTIONS: usize = 64;
const MAX_ANIMATIONS: usize = 1024;
const MAX_MATERIALS: usize = 256;
const MAX_SAMPLES: usize = 65_536;
const FX32_ONE: i32 = 4096;
const CONST: u32 = 0x2000_0000;
const FX16: u32 = 0x1000_0000;
const STEP_MASK: u32 = 0xC000_0000;
const STEP_2: u32 = 0x4000_0000;
const STEP_4: u32 = 0x8000_0000;
const LAST_INTERP_MASK: u32 = 0x0000_FFFF;

/// Erro de validação ou decodificação de um recurso BTA0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EidosNsbtaError {
    /// O recurso ou a seção solicitada foi truncada.
    Truncated {
        /// Offset do primeiro byte que não pôde ser lido.
        offset: usize,
        /// Número de bytes solicitados.
        length: usize,
    },
    /// O cabeçalho Nitro, bloco SRT0 ou dicionário é inválido.
    InvalidStructure(&'static str),
    /// O contêiner não contém um bloco SRT0.
    MissingTextureSrtSection,
    /// Um nome Nitro não é ASCII válido.
    InvalidName {
        /// Índice da entrada no dicionário Nitro.
        index: usize,
    },
    /// Um offset ou intervalo de dados está fora do bloco.
    InvalidOffset {
        /// Offset relativo ou absoluto rejeitado.
        offset: usize,
    },
    /// A quantidade de entradas ou amostras excede os limites aceitos.
    ResourceLimit,
    /// Os bits de uma curva ou seu intervalo são inválidos.
    InvalidCurve,
    /// Uma amostra excedeu o intervalo numérico suportado.
    SampleOverflow,
    /// Não foi possível reservar memória para o recurso.
    AllocationFailed,
}

impl Display for EidosNsbtaError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated { offset, length } => {
                write!(
                    formatter,
                    "BTA0 truncado em {offset:#x} ao ler {length} bytes"
                )
            }
            Self::InvalidStructure(reason) => {
                write!(formatter, "estrutura BTA0 inválida: {reason}")
            }
            Self::MissingTextureSrtSection => formatter.write_str("BTA0 não contém seção SRT0"),
            Self::InvalidName { index } => {
                write!(formatter, "nome Nitro inválido no índice {index}")
            }
            Self::InvalidOffset { offset } => {
                write!(formatter, "offset BTA0 inválido: {offset:#x}")
            }
            Self::ResourceLimit => {
                formatter.write_str("BTA0 excede os limites de recursos aceitos")
            }
            Self::InvalidCurve => formatter.write_str("curva BTA0 inválida"),
            Self::SampleOverflow => formatter.write_str("amostra BTA0 excedeu o intervalo FX32"),
            Self::AllocationFailed => formatter.write_str("não foi possível reservar memória BTA0"),
        }
    }
}

impl Error for EidosNsbtaError {}

/// Resultado de uma faixa de transformação de textura para um material.
///
/// Componentes None preservam o valor SRT do material NSBMD, como ocorre no
/// avaliador Nitro quando o canal da amostra é identidade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EidosNsbtaTexSrtSample {
    /// Escala horizontal FX32, quando diferente de 1.
    pub scale_s: Option<i32>,
    /// Escala vertical FX32, quando diferente de 1.
    pub scale_t: Option<i32>,
    /// Seno da rotação FX16, quando diferente de zero.
    pub sin_r: Option<i16>,
    /// Cosseno da rotação FX16, quando diferente de 1.
    pub cos_r: Option<i16>,
    /// Translação horizontal FX32, quando diferente de zero.
    pub trans_s: Option<i32>,
    /// Translação vertical FX32, quando diferente de zero.
    pub trans_t: Option<i32>,
    /// A amostra manteve a escala identidade.
    pub scale_one: bool,
    /// A amostra manteve a rotação identidade.
    pub rotation_zero: bool,
    /// A amostra manteve a translação identidade.
    pub translation_zero: bool,
}

/// Arquivo BTA0 que contém animações SRT nomeadas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EidosNsbtaArchive {
    animations: Vec<EidosNsbtaAnimation>,
}

/// Animação SRT para os materiais de um modelo NSBMD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EidosNsbtaAnimation {
    /// Nome Nitro da animação, sem padding NUL.
    pub name: String,
    /// Quantidade de quadros declarada no recurso.
    pub frame_count: u16,
    /// Flags originais NNSG3dTexSRTAnmOption.
    pub flags: u8,
    /// Modo de matriz de textura do exportador Nitro (0..=3).
    pub texture_matrix_mode: u8,
    materials: Vec<MaterialTrack>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MaterialTrack {
    name: String,
    scale_s: VectorCurve,
    scale_t: VectorCurve,
    rotation: RotationCurve,
    trans_s: VectorCurve,
    trans_t: VectorCurve,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum VectorCurve {
    Constant(i32),
    Samples { info: u32, values: Vec<i32> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RotationCurve {
    Constant(u32),
    Samples { info: u32, values: Vec<(i16, i16)> },
}

#[derive(Debug, Clone)]
struct NitroDictionary {
    records: Vec<Vec<u8>>,
    names: Vec<String>,
}

impl EidosNsbtaArchive {
    /// Decodifica um membro BTA0 extraído de NARC.
    ///
    /// # Errors
    ///
    /// Retorna erro para blocos truncados, dicionários inconsistentes, offsets
    /// de curvas fora do SRT0 ou curvas que excedam os limites definidos.
    pub fn parse(bytes: &[u8]) -> Result<Self, EidosNsbtaError> {
        if bytes.len() < 16 || &bytes[0..4] != b"BTA0" {
            return Err(EidosNsbtaError::InvalidStructure("magic BTA0 ausente"));
        }
        if read_u16(bytes, 4, bytes.len())? != 0xFEFF {
            return Err(EidosNsbtaError::InvalidStructure(
                "BOM não é little-endian Nitro",
            ));
        }
        let file_size = read_u32(bytes, 8, bytes.len())? as usize;
        let header_size = usize::from(read_u16(bytes, 12, bytes.len())?);
        let section_count = usize::from(read_u16(bytes, 14, bytes.len())?);
        if header_size != 16 || file_size < 16 || file_size > bytes.len() {
            return Err(EidosNsbtaError::InvalidStructure(
                "tamanho do contêiner inválido",
            ));
        }
        if file_size > MAX_BYTES || section_count > MAX_SECTIONS {
            return Err(EidosNsbtaError::ResourceLimit);
        }
        checked_range(
            bytes,
            header_size,
            section_count
                .checked_mul(4)
                .ok_or(EidosNsbtaError::ResourceLimit)?,
            file_size,
        )?;

        let mut animations = Vec::new();
        for index in 0..section_count {
            let section_start = read_u32(bytes, header_size + index * 4, file_size)? as usize;
            checked_range(bytes, section_start, 8, file_size)?;
            if checked_range(bytes, section_start, 4, file_size)? != b"SRT0" {
                continue;
            }
            let section_size = read_u32(bytes, section_start + 4, file_size)? as usize;
            if section_size < 16 {
                return Err(EidosNsbtaError::InvalidStructure(
                    "SRT0 menor que cabeçalho e dicionário",
                ));
            }
            let section_end =
                section_start
                    .checked_add(section_size)
                    .ok_or(EidosNsbtaError::InvalidOffset {
                        offset: section_start,
                    })?;
            checked_range(bytes, section_start, section_size, file_size)?;
            let mut parsed = parse_srt_section(bytes, section_start, section_end)?;
            if animations.len() + parsed.len() > MAX_ANIMATIONS {
                return Err(EidosNsbtaError::ResourceLimit);
            }
            animations
                .try_reserve(parsed.len())
                .map_err(|_| EidosNsbtaError::AllocationFailed)?;
            animations.append(&mut parsed);
        }

        if animations.is_empty() {
            return Err(EidosNsbtaError::MissingTextureSrtSection);
        }
        Ok(Self { animations })
    }

    /// Quantidade de animações SRT nomeadas no contêiner.
    #[must_use]
    pub fn animation_count(&self) -> usize {
        self.animations.len()
    }

    /// Obtém uma animação pelo índice do dicionário SRT0.
    #[must_use]
    pub fn animation(&self, index: usize) -> Option<&EidosNsbtaAnimation> {
        self.animations.get(index)
    }

    /// Obtém uma animação pelo nome Nitro.
    #[must_use]
    pub fn animation_named(&self, name: &str) -> Option<&EidosNsbtaAnimation> {
        self.animations
            .iter()
            .find(|animation| animation.name == name)
    }
}

impl EidosNsbtaAnimation {
    /// Quantidade de materiais com trilhas SRT nesta animação.
    #[must_use]
    pub fn material_count(&self) -> usize {
        self.materials.len()
    }

    /// Nomes dos materiais na mesma ordem do dicionário do recurso.
    pub fn material_names(&self) -> impl Iterator<Item = &str> {
        self.materials.iter().map(|material| material.name.as_str())
    }

    /// Amostra a trilha pelo índice ordinal do dicionário Nitro de materiais.
    ///
    /// O BTA usa frame inteiro via FX_Whole, embora o objeto NNS mantenha seu
    /// relógio em FX32.
    pub fn sample_material(
        &self,
        material_index: usize,
        frame: u16,
    ) -> Result<Option<EidosNsbtaTexSrtSample>, EidosNsbtaError> {
        let Some(material) = self.materials.get(material_index) else {
            return Ok(None);
        };
        material
            .sample(frame.min(self.frame_count.saturating_sub(1)))
            .map(Some)
    }

    /// Localiza um material pelo nome e amostra suas curvas SRT.
    pub fn sample_material_named(
        &self,
        material_name: &str,
        frame: u16,
    ) -> Result<Option<EidosNsbtaTexSrtSample>, EidosNsbtaError> {
        let Some(index) = self
            .materials
            .iter()
            .position(|item| item.name == material_name)
        else {
            return Ok(None);
        };
        self.sample_material(index, frame)
    }
}

impl MaterialTrack {
    fn sample(&self, frame: u16) -> Result<EidosNsbtaTexSrtSample, EidosNsbtaError> {
        let scale_s = self.scale_s.sample(frame)?;
        let scale_t = self.scale_t.sample(frame)?;
        let (sin_r, cos_r) = self.rotation.sample(frame)?;
        let trans_s = self.trans_s.sample(frame)?;
        let trans_t = self.trans_t.sample(frame)?;

        let scale_one = scale_s == FX32_ONE && scale_t == FX32_ONE;
        let rotation_zero = sin_r == 0 && cos_r == FX32_ONE as i16;
        let translation_zero = trans_s == 0 && trans_t == 0;
        Ok(EidosNsbtaTexSrtSample {
            scale_s: (!scale_one).then_some(scale_s),
            scale_t: (!scale_one).then_some(scale_t),
            sin_r: (!rotation_zero).then_some(sin_r),
            cos_r: (!rotation_zero).then_some(cos_r),
            trans_s: (!translation_zero).then_some(trans_s),
            trans_t: (!translation_zero).then_some(trans_t),
            scale_one,
            rotation_zero,
            translation_zero,
        })
    }
}

impl VectorCurve {
    fn sample(&self, frame: u16) -> Result<i32, EidosNsbtaError> {
        match self {
            Self::Constant(value) => Ok(*value),
            Self::Samples { info, values } => sample_vector_curve(*info, values, u32::from(frame)),
        }
    }
}

impl RotationCurve {
    fn sample(&self, frame: u16) -> Result<(i16, i16), EidosNsbtaError> {
        match self {
            Self::Constant(value) => Ok(unpack_sincos(*value)),
            Self::Samples { info, values } => {
                sample_rotation_curve(*info, values, u32::from(frame))
            }
        }
    }
}

fn parse_srt_section(
    bytes: &[u8],
    section_start: usize,
    section_end: usize,
) -> Result<Vec<EidosNsbtaAnimation>, EidosNsbtaError> {
    let set_dictionary = parse_dictionary(bytes, section_start + 8, section_end, 4)?;
    if set_dictionary.names.len() > MAX_ANIMATIONS {
        return Err(EidosNsbtaError::ResourceLimit);
    }
    let mut animations = Vec::new();
    animations
        .try_reserve_exact(set_dictionary.names.len())
        .map_err(|_| EidosNsbtaError::AllocationFailed)?;
    for (index, name) in set_dictionary.names.iter().enumerate() {
        let record = set_dictionary
            .records
            .get(index)
            .ok_or(EidosNsbtaError::InvalidStructure(
                "registro de animação ausente",
            ))?;
        let relative_offset = read_u32(record, 0, record.len())? as usize;
        let animation_start =
            section_start
                .checked_add(relative_offset)
                .ok_or(EidosNsbtaError::InvalidOffset {
                    offset: relative_offset,
                })?;
        animations.push(parse_srt_animation(
            bytes,
            section_end,
            animation_start,
            name.clone(),
        )?);
    }
    Ok(animations)
}

fn parse_srt_animation(
    bytes: &[u8],
    section_end: usize,
    animation_start: usize,
    name: String,
) -> Result<EidosNsbtaAnimation, EidosNsbtaError> {
    checked_range(bytes, animation_start, 16, section_end)?;
    if checked_range(bytes, animation_start, 4, section_end)? != b"M\0TA" {
        return Err(EidosNsbtaError::InvalidStructure("stamp M\\0TA ausente"));
    }
    if read_u8(bytes, animation_start + 1, section_end)? != 0 {
        return Err(EidosNsbtaError::InvalidStructure(
            "revision de animação SRT diferente de zero",
        ));
    }
    let frame_count = read_u16(bytes, animation_start + 4, section_end)?;
    let flags = read_u8(bytes, animation_start + 6, section_end)?;
    let texture_matrix_mode = read_u8(bytes, animation_start + 7, section_end)?;
    if frame_count == 0 || texture_matrix_mode > 3 {
        return Err(EidosNsbtaError::InvalidStructure(
            "duração ou modo da matriz de textura inválido",
        ));
    }

    let dictionary = parse_dictionary(bytes, animation_start + 8, section_end, 40)?;
    if dictionary.names.len() > MAX_MATERIALS {
        return Err(EidosNsbtaError::ResourceLimit);
    }
    let minimum_data_offset = 8_usize
        .checked_add(dictionary_size(bytes, animation_start + 8, section_end)?)
        .ok_or(EidosNsbtaError::ResourceLimit)?;
    let mut materials = Vec::new();
    materials
        .try_reserve_exact(dictionary.names.len())
        .map_err(|_| EidosNsbtaError::AllocationFailed)?;
    for (index, material_name) in dictionary.names.iter().enumerate() {
        let record = dictionary
            .records
            .get(index)
            .ok_or(EidosNsbtaError::InvalidStructure(
                "registro SRT de material ausente",
            ))?;
        materials.push(parse_material_track(
            bytes,
            section_end,
            animation_start,
            minimum_data_offset,
            material_name.clone(),
            record,
            frame_count,
        )?);
    }

    Ok(EidosNsbtaAnimation {
        name,
        frame_count,
        flags,
        texture_matrix_mode,
        materials,
    })
}

fn parse_material_track(
    bytes: &[u8],
    section_end: usize,
    animation_start: usize,
    minimum_data_offset: usize,
    name: String,
    record: &[u8],
    frame_count: u16,
) -> Result<MaterialTrack, EidosNsbtaError> {
    if record.len() < 40 {
        return Err(EidosNsbtaError::InvalidStructure(
            "registro SRT de material menor que 40 bytes",
        ));
    }
    let mut value = [0_u32; 10];
    for (index, slot) in value.iter_mut().enumerate() {
        *slot = read_u32(record, index * 4, record.len())?;
    }

    Ok(MaterialTrack {
        name,
        scale_s: parse_vector_curve(
            bytes,
            section_end,
            animation_start,
            minimum_data_offset,
            value[0],
            value[1],
            frame_count,
        )?,
        scale_t: parse_vector_curve(
            bytes,
            section_end,
            animation_start,
            minimum_data_offset,
            value[2],
            value[3],
            frame_count,
        )?,
        rotation: parse_rotation_curve(
            bytes,
            section_end,
            animation_start,
            minimum_data_offset,
            value[4],
            value[5],
            frame_count,
        )?,
        trans_s: parse_vector_curve(
            bytes,
            section_end,
            animation_start,
            minimum_data_offset,
            value[6],
            value[7],
            frame_count,
        )?,
        trans_t: parse_vector_curve(
            bytes,
            section_end,
            animation_start,
            minimum_data_offset,
            value[8],
            value[9],
            frame_count,
        )?,
    })
}

fn parse_vector_curve(
    bytes: &[u8],
    section_end: usize,
    animation_start: usize,
    minimum_data_offset: usize,
    info: u32,
    data: u32,
    frame_count: u16,
) -> Result<VectorCurve, EidosNsbtaError> {
    if info & CONST != 0 {
        return Ok(VectorCurve::Constant(data as i32));
    }
    let count = required_sample_count(info, frame_count)?;
    let width = if info & FX16 != 0 { 2 } else { 4 };
    let offset = curve_data_offset(animation_start, minimum_data_offset, data)?;
    let length = count
        .checked_mul(width)
        .ok_or(EidosNsbtaError::ResourceLimit)?;
    checked_range(bytes, offset, length, section_end)?;

    let mut values = Vec::new();
    values
        .try_reserve_exact(count)
        .map_err(|_| EidosNsbtaError::AllocationFailed)?;
    for index in 0..count {
        let sample_offset = offset + index * width;
        let value = if width == 2 {
            i32::from(read_u16(bytes, sample_offset, section_end)? as i16)
        } else {
            read_i32(bytes, sample_offset, section_end)?
        };
        values.push(value);
    }
    Ok(VectorCurve::Samples { info, values })
}

fn parse_rotation_curve(
    bytes: &[u8],
    section_end: usize,
    animation_start: usize,
    minimum_data_offset: usize,
    info: u32,
    data: u32,
    frame_count: u16,
) -> Result<RotationCurve, EidosNsbtaError> {
    if info & CONST != 0 {
        return Ok(RotationCurve::Constant(data));
    }
    if info & FX16 != 0 {
        return Err(EidosNsbtaError::InvalidCurve);
    }
    let count = required_sample_count(info, frame_count)?;
    let offset = curve_data_offset(animation_start, minimum_data_offset, data)?;
    let length = count.checked_mul(4).ok_or(EidosNsbtaError::ResourceLimit)?;
    checked_range(bytes, offset, length, section_end)?;

    let mut values = Vec::new();
    values
        .try_reserve_exact(count)
        .map_err(|_| EidosNsbtaError::AllocationFailed)?;
    for index in 0..count {
        let sample_offset = offset + index * 4;
        let sine = read_u16(bytes, sample_offset, section_end)? as i16;
        let cosine = read_u16(bytes, sample_offset + 2, section_end)? as i16;
        values.push((sine, cosine));
    }
    Ok(RotationCurve::Samples { info, values })
}

fn curve_data_offset(
    animation_start: usize,
    minimum_data_offset: usize,
    relative_offset: u32,
) -> Result<usize, EidosNsbtaError> {
    let relative = usize::try_from(relative_offset).map_err(|_| EidosNsbtaError::ResourceLimit)?;
    if relative < minimum_data_offset {
        return Err(EidosNsbtaError::InvalidOffset { offset: relative });
    }
    animation_start
        .checked_add(relative)
        .ok_or(EidosNsbtaError::InvalidOffset { offset: relative })
}

fn required_sample_count(info: u32, frame_count: u16) -> Result<usize, EidosNsbtaError> {
    if frame_count == 0 {
        return Err(EidosNsbtaError::InvalidCurve);
    }
    let last = info & LAST_INTERP_MASK;
    let mut largest = 0_usize;
    for frame in 0..u32::from(frame_count) {
        let index = match info & STEP_MASK {
            0 => frame as usize,
            STEP_2 => {
                if frame & 1 != 0 && frame <= last {
                    (frame >> 1) as usize + 1
                } else if frame & 1 != 0 {
                    ((last >> 1) + 1) as usize
                } else {
                    (frame >> 1) as usize
                }
            }
            STEP_4 => {
                if frame & 3 != 0 && frame <= last {
                    (frame >> 2) as usize + 1
                } else if frame & 3 != 0 {
                    ((last >> 2) + (frame & 3)) as usize
                } else {
                    (frame >> 2) as usize
                }
            }
            _ => return Err(EidosNsbtaError::InvalidCurve),
        };
        largest = largest.max(index);
    }
    let count = largest
        .checked_add(1)
        .ok_or(EidosNsbtaError::ResourceLimit)?;
    if count == 0 || count > MAX_SAMPLES {
        return Err(EidosNsbtaError::ResourceLimit);
    }
    Ok(count)
}

fn sample_vector_curve(info: u32, values: &[i32], frame: u32) -> Result<i32, EidosNsbtaError> {
    let last = info & LAST_INTERP_MASK;
    match info & STEP_MASK {
        0 => sample_at(values, frame as usize),
        STEP_2 => {
            if frame & 1 != 0 {
                if frame > last {
                    sample_at(values, ((last >> 1) + 1) as usize)
                } else {
                    let index = (frame >> 1) as usize;
                    average(sample_at(values, index)?, sample_at(values, index + 1)?)
                }
            } else {
                sample_at(values, (frame >> 1) as usize)
            }
        }
        STEP_4 => {
            if frame & 3 != 0 {
                if frame > last {
                    sample_at(values, ((last >> 2) + (frame & 3)) as usize)
                } else if frame & 1 != 0 {
                    let index = (frame >> 2) as usize;
                    if frame & 2 != 0 {
                        weighted_three_to_one(
                            sample_at(values, index + 1)?,
                            sample_at(values, index)?,
                        )
                    } else {
                        weighted_three_to_one(
                            sample_at(values, index)?,
                            sample_at(values, index + 1)?,
                        )
                    }
                } else {
                    let index = (frame >> 2) as usize;
                    average(sample_at(values, index)?, sample_at(values, index + 1)?)
                }
            } else {
                sample_at(values, (frame >> 2) as usize)
            }
        }
        _ => Err(EidosNsbtaError::InvalidCurve),
    }
}

fn sample_rotation_curve(
    info: u32,
    values: &[(i16, i16)],
    frame: u32,
) -> Result<(i16, i16), EidosNsbtaError> {
    if info & FX16 != 0 {
        return Err(EidosNsbtaError::InvalidCurve);
    }
    let last = info & LAST_INTERP_MASK;
    let sample = |index: usize| {
        values
            .get(index)
            .copied()
            .ok_or(EidosNsbtaError::InvalidCurve)
    };
    match info & STEP_MASK {
        0 => sample(frame as usize),
        STEP_2 => {
            if frame & 1 != 0 {
                if frame > last {
                    sample(((last >> 1) + 1) as usize)
                } else {
                    let index = (frame >> 1) as usize;
                    average_rotation(sample(index)?, sample(index + 1)?)
                }
            } else {
                sample((frame >> 1) as usize)
            }
        }
        STEP_4 => {
            if frame & 3 != 0 {
                if frame > last {
                    sample(((last >> 2) + (frame & 3)) as usize)
                } else if frame & 1 != 0 {
                    let index = (frame >> 2) as usize;
                    if frame & 2 != 0 {
                        weighted_three_to_one_rotation(sample(index + 1)?, sample(index)?)
                    } else {
                        weighted_three_to_one_rotation(sample(index)?, sample(index + 1)?)
                    }
                } else {
                    average_rotation(
                        sample((frame >> 2) as usize)?,
                        sample((frame >> 2) as usize + 1)?,
                    )
                }
            } else {
                sample((frame >> 2) as usize)
            }
        }
        _ => Err(EidosNsbtaError::InvalidCurve),
    }
}

fn sample_at(values: &[i32], index: usize) -> Result<i32, EidosNsbtaError> {
    values
        .get(index)
        .copied()
        .ok_or(EidosNsbtaError::InvalidCurve)
}

fn average(left: i32, right: i32) -> Result<i32, EidosNsbtaError> {
    i32::try_from((i64::from(left) + i64::from(right)) >> 1)
        .map_err(|_| EidosNsbtaError::SampleOverflow)
}

fn weighted_three_to_one(left: i32, right: i32) -> Result<i32, EidosNsbtaError> {
    i32::try_from((i64::from(left) * 3 + i64::from(right)) >> 2)
        .map_err(|_| EidosNsbtaError::SampleOverflow)
}

fn average_rotation(left: (i16, i16), right: (i16, i16)) -> Result<(i16, i16), EidosNsbtaError> {
    let sine = (i32::from(left.0) + i32::from(right.0)) >> 1;
    let cosine = (i32::from(left.1) + i32::from(right.1)) >> 1;
    Ok((
        i16::try_from(sine).map_err(|_| EidosNsbtaError::SampleOverflow)?,
        i16::try_from(cosine).map_err(|_| EidosNsbtaError::SampleOverflow)?,
    ))
}

fn weighted_three_to_one_rotation(
    left: (i16, i16),
    right: (i16, i16),
) -> Result<(i16, i16), EidosNsbtaError> {
    let sine = (i32::from(left.0) * 3 + i32::from(right.0)) >> 2;
    let cosine = (i32::from(left.1) * 3 + i32::from(right.1)) >> 2;
    Ok((
        i16::try_from(sine).map_err(|_| EidosNsbtaError::SampleOverflow)?,
        i16::try_from(cosine).map_err(|_| EidosNsbtaError::SampleOverflow)?,
    ))
}

fn unpack_sincos(value: u32) -> (i16, i16) {
    ((value & 0xFFFF) as u16 as i16, (value >> 16) as u16 as i16)
}

fn parse_dictionary(
    bytes: &[u8],
    dictionary_start: usize,
    owner_end: usize,
    minimum_record_size: usize,
) -> Result<NitroDictionary, EidosNsbtaError> {
    checked_range(bytes, dictionary_start, 8, owner_end)?;
    let revision = read_u8(bytes, dictionary_start, owner_end)?;
    let count = usize::from(read_u8(bytes, dictionary_start + 1, owner_end)?);
    let dictionary_size = usize::from(read_u16(bytes, dictionary_start + 2, owner_end)?);
    let dummy = read_u16(bytes, dictionary_start + 4, owner_end)?;
    let entries_offset = usize::from(read_u16(bytes, dictionary_start + 6, owner_end)?);
    if revision != 0 || dummy != 8 || dictionary_size < 8 {
        return Err(EidosNsbtaError::InvalidStructure(
            "cabeçalho do dicionário inválido",
        ));
    }
    let dictionary_end = dictionary_start
        .checked_add(dictionary_size)
        .ok_or(EidosNsbtaError::ResourceLimit)?;
    checked_range(bytes, dictionary_start, dictionary_size, owner_end)?;
    let expected_entries_offset = 8_usize
        .checked_add(
            (count + 1)
                .checked_mul(4)
                .ok_or(EidosNsbtaError::ResourceLimit)?,
        )
        .ok_or(EidosNsbtaError::ResourceLimit)?;
    if entries_offset != expected_entries_offset
        || entries_offset > dictionary_size.saturating_sub(4)
    {
        return Err(EidosNsbtaError::InvalidStructure(
            "offset do dicionário inválido",
        ));
    }
    let entry_header = dictionary_start + entries_offset;
    let record_size = usize::from(read_u16(bytes, entry_header, dictionary_end)?);
    let names_offset_relative = usize::from(read_u16(bytes, entry_header + 2, dictionary_end)?);
    let records_bytes = count
        .checked_mul(record_size)
        .ok_or(EidosNsbtaError::ResourceLimit)?;
    let minimum_names_offset = 4_usize
        .checked_add(records_bytes)
        .ok_or(EidosNsbtaError::ResourceLimit)?;
    if record_size < minimum_record_size || names_offset_relative < minimum_names_offset {
        return Err(EidosNsbtaError::InvalidStructure(
            "tamanho dos registros Nitro inválido",
        ));
    }
    let records_start = entry_header + 4;
    checked_range(bytes, records_start, records_bytes, dictionary_end)?;
    let names_start = entry_header
        .checked_add(names_offset_relative)
        .ok_or(EidosNsbtaError::ResourceLimit)?;
    checked_range(
        bytes,
        names_start,
        count
            .checked_mul(16)
            .ok_or(EidosNsbtaError::ResourceLimit)?,
        dictionary_end,
    )?;

    let mut records = Vec::new();
    let mut names = Vec::new();
    records
        .try_reserve_exact(count)
        .map_err(|_| EidosNsbtaError::AllocationFailed)?;
    names
        .try_reserve_exact(count)
        .map_err(|_| EidosNsbtaError::AllocationFailed)?;
    for index in 0..count {
        let record_start = records_start + index * record_size;
        records.push(bytes[record_start..record_start + record_size].to_vec());
        let name_start = names_start + index * 16;
        names.push(decode_name(&bytes[name_start..name_start + 16], index)?);
    }
    Ok(NitroDictionary { records, names })
}

fn dictionary_size(
    bytes: &[u8],
    dictionary_start: usize,
    owner_end: usize,
) -> Result<usize, EidosNsbtaError> {
    let size = usize::from(read_u16(bytes, dictionary_start + 2, owner_end)?);
    checked_range(bytes, dictionary_start, size, owner_end)?;
    Ok(size)
}

fn decode_name(bytes: &[u8], index: usize) -> Result<String, EidosNsbtaError> {
    let length = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    if bytes[..length].iter().any(|byte| !byte.is_ascii()) {
        return Err(EidosNsbtaError::InvalidName { index });
    }
    String::from_utf8(bytes[..length].to_vec()).map_err(|_| EidosNsbtaError::InvalidName { index })
}

fn read_u8(bytes: &[u8], offset: usize, limit: usize) -> Result<u8, EidosNsbtaError> {
    checked_range(bytes, offset, 1, limit)?;
    Ok(bytes[offset])
}

fn read_u16(bytes: &[u8], offset: usize, limit: usize) -> Result<u16, EidosNsbtaError> {
    checked_range(bytes, offset, 2, limit)?;
    Ok(u16::from_le_bytes([bytes[offset], bytes[offset + 1]]))
}

fn read_i32(bytes: &[u8], offset: usize, limit: usize) -> Result<i32, EidosNsbtaError> {
    checked_range(bytes, offset, 4, limit)?;
    Ok(i32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ]))
}

fn read_u32(bytes: &[u8], offset: usize, limit: usize) -> Result<u32, EidosNsbtaError> {
    checked_range(bytes, offset, 4, limit)?;
    Ok(u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ]))
}

fn checked_range(
    bytes: &[u8],
    offset: usize,
    length: usize,
    limit: usize,
) -> Result<&[u8], EidosNsbtaError> {
    let end = offset
        .checked_add(length)
        .ok_or(EidosNsbtaError::ResourceLimit)?;
    if limit > bytes.len() || end > limit {
        return Err(EidosNsbtaError::Truncated { offset, length });
    }
    Ok(&bytes[offset..end])
}

#[cfg(test)]
mod tests {
    use super::{
        CONST, EidosNsbtaArchive, EidosNsbtaError, FX16, FX32_ONE, STEP_2, STEP_4,
        sample_rotation_curve, sample_vector_curve,
    };

    fn minimal_bta(scale_s_info: u32, scale_s_data: u32, curve_data: &[u8]) -> Vec<u8> {
        const FILE_HEADER: usize = 16;
        const SECTION_START: usize = 20;
        const SET_DICT_START: usize = SECTION_START + 8;
        const SET_DICT_SIZE: usize = 40;
        const ANIMATION_START: usize = SECTION_START + 8 + SET_DICT_SIZE;
        const MATERIAL_DICT_START: usize = ANIMATION_START + 8;
        const MATERIAL_DICT_SIZE: usize = 76;
        const CURVE_DATA_START: usize = MATERIAL_DICT_START + MATERIAL_DICT_SIZE;

        let section_size = 8 + SET_DICT_SIZE + 8 + MATERIAL_DICT_SIZE + curve_data.len();
        let file_size = FILE_HEADER + 4 + section_size;
        let mut bytes = vec![0_u8; file_size];
        bytes[0..4].copy_from_slice(b"BTA0");
        bytes[4..6].copy_from_slice(&0xFEFF_u16.to_le_bytes());
        bytes[6..8].copy_from_slice(&0x0100_u16.to_le_bytes());
        bytes[8..12].copy_from_slice(&(file_size as u32).to_le_bytes());
        bytes[12..14].copy_from_slice(&16_u16.to_le_bytes());
        bytes[14..16].copy_from_slice(&1_u16.to_le_bytes());
        bytes[16..20].copy_from_slice(&(SECTION_START as u32).to_le_bytes());

        bytes[SECTION_START..SECTION_START + 4].copy_from_slice(b"SRT0");
        bytes[SECTION_START + 4..SECTION_START + 8]
            .copy_from_slice(&(section_size as u32).to_le_bytes());

        write_dictionary_header(&mut bytes, SET_DICT_START, SET_DICT_SIZE, 4, 8);
        let animation_offset = (ANIMATION_START - SECTION_START) as u32;
        bytes[SET_DICT_START + 20..SET_DICT_START + 24]
            .copy_from_slice(&animation_offset.to_le_bytes());
        bytes[SET_DICT_START + 24..SET_DICT_START + 29].copy_from_slice(b"Intro");

        bytes[ANIMATION_START..ANIMATION_START + 4].copy_from_slice(b"M\0TA");
        bytes[ANIMATION_START + 4..ANIMATION_START + 6].copy_from_slice(&4_u16.to_le_bytes());
        bytes[ANIMATION_START + 6] = 0;
        bytes[ANIMATION_START + 7] = 0;

        write_dictionary_header(&mut bytes, MATERIAL_DICT_START, MATERIAL_DICT_SIZE, 40, 44);
        let channels = [
            scale_s_info,
            scale_s_data,
            CONST,
            FX32_ONE as u32,
            CONST,
            (FX32_ONE as u32) << 16,
            CONST,
            0,
            CONST,
            0,
        ];
        for (index, value) in channels.into_iter().enumerate() {
            let start = MATERIAL_DICT_START + 20 + index * 4;
            bytes[start..start + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[MATERIAL_DICT_START + 60..MATERIAL_DICT_START + 65].copy_from_slice(b"Layer");

        if !curve_data.is_empty() {
            let relative_offset = (CURVE_DATA_START - ANIMATION_START) as u32;
            bytes[MATERIAL_DICT_START + 24..MATERIAL_DICT_START + 28]
                .copy_from_slice(&relative_offset.to_le_bytes());
            bytes[CURVE_DATA_START..CURVE_DATA_START + curve_data.len()]
                .copy_from_slice(curve_data);
        }
        bytes
    }

    fn write_dictionary_header(
        bytes: &mut [u8],
        start: usize,
        size: usize,
        record_size: u16,
        names_offset: u16,
    ) {
        bytes[start] = 0;
        bytes[start + 1] = 1;
        bytes[start + 2..start + 4].copy_from_slice(&(size as u16).to_le_bytes());
        bytes[start + 4..start + 6].copy_from_slice(&8_u16.to_le_bytes());
        bytes[start + 6..start + 8].copy_from_slice(&16_u16.to_le_bytes());
        bytes[start + 16..start + 18].copy_from_slice(&record_size.to_le_bytes());
        bytes[start + 18..start + 20].copy_from_slice(&names_offset.to_le_bytes());
    }

    #[test]
    fn parses_srt0_animation_and_constant_identity_material() {
        let bytes = minimal_bta(CONST, FX32_ONE as u32, &[]);
        let archive = EidosNsbtaArchive::parse(&bytes).expect("valid BTA");
        assert_eq!(archive.animation_count(), 1);
        let animation = archive.animation_named("Intro").expect("named SRT");
        assert_eq!(animation.frame_count, 4);
        assert_eq!(animation.texture_matrix_mode, 0);
        assert_eq!(animation.material_count(), 1);
        assert_eq!(animation.material_names().next(), Some("Layer"));
        let sample = animation
            .sample_material_named("Layer", 3)
            .unwrap()
            .unwrap();
        assert!(sample.scale_one);
        assert!(sample.rotation_zero);
        assert!(sample.translation_zero);
        assert_eq!(sample.scale_s, None);
        assert_eq!(sample.sin_r, None);
    }

    #[test]
    fn parses_and_samples_dynamic_scale_curve_from_srt0() {
        let samples = [0_i32, 1000, 2000]
            .into_iter()
            .flat_map(i32::to_le_bytes)
            .collect::<Vec<_>>();
        let bytes = minimal_bta(STEP_2 | 2, 0, &samples);
        let archive = EidosNsbtaArchive::parse(&bytes).expect("valid dynamic BTA");
        let animation = archive.animation_named("Intro").expect("named SRT");

        let middle = animation
            .sample_material_named("Layer", 1)
            .unwrap()
            .unwrap();
        assert_eq!(middle.scale_s, Some(500));
        assert_eq!(middle.scale_t, Some(FX32_ONE));
        assert!(!middle.scale_one);

        let after_interpolation = animation
            .sample_material_named("Layer", 3)
            .unwrap()
            .unwrap();
        assert_eq!(after_interpolation.scale_s, Some(2000));
    }

    #[test]
    fn samples_step_two_and_step_four_with_nitro_weighting() {
        assert_eq!(
            sample_vector_curve(STEP_2 | 2, &[0, 1000, 2000], 1).unwrap(),
            500
        );
        assert_eq!(
            sample_vector_curve(STEP_2 | 2, &[0, 1000, 2000], 3).unwrap(),
            2000
        );
        assert_eq!(sample_vector_curve(STEP_4 | 4, &[0, 400], 1).unwrap(), 100);
        assert_eq!(sample_vector_curve(STEP_4 | 4, &[0, 400], 2).unwrap(), 200);
        assert_eq!(sample_vector_curve(STEP_4 | 4, &[0, 400], 3).unwrap(), 300);
        assert_eq!(sample_vector_curve(STEP_4 | 4, &[0, 400], 4).unwrap(), 400);
    }

    #[test]
    fn samples_rotation_pairs_at_step_four() {
        let curve = [(0_i16, 4096_i16), (400, 3696)];
        assert_eq!(
            sample_rotation_curve(STEP_4 | 4, &curve, 1).unwrap(),
            (100, 3996)
        );
        assert_eq!(
            sample_rotation_curve(STEP_4 | 4, &curve, 3).unwrap(),
            (300, 3796)
        );
    }

    #[test]
    fn rejects_rotation_curves_marked_fx16() {
        assert_eq!(
            sample_rotation_curve(STEP_2 | FX16, &[], 0),
            Err(EidosNsbtaError::InvalidCurve)
        );
    }
}
