//! Leitor BCA0/JNT0 para animações esqueléticas NSBCA.
//!
//! A estrutura binária segue a documentação pública NSBCA e foi cruzada com
//! o parser 0BSD Apicula. A interpolação linear entre amostras é uma política
//! explícita deste adaptador; o formato documenta as chaves, mas não fixa por
//! completo o comportamento entre amostras em todos os runtimes Nitro.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::eidos_native::{EidosMatrix4, EidosModelNode};

const MAX_NSBCA_BYTES: usize = 64 * 1024 * 1024;
const MAX_SECTIONS: usize = 64;
const MAX_ANIMATIONS: usize = 1024;
const MAX_TRACKS: usize = 256;
const MAX_SAMPLES: usize = 65_536;
const FX32_ONE: i128 = 4096;

/// Erro de validação ou decodificação de um recurso NSBCA.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EidosNsbcaError {
    /// A leitura ultrapassaria o fim do recurso ou da seção atual.
    Truncated {
        /// Offset do primeiro byte que não pôde ser lido.
        offset: usize,
        /// Número de bytes solicitados.
        length: usize,
    },
    /// O cabeçalho BCA0/JNT0 ou seu NameList é inválido.
    InvalidStructure(&'static str),
    /// Nenhuma seção JNT0 foi encontrada.
    MissingJointSection,
    /// O nome de uma animação não é ASCII Nitro válido.
    InvalidName {
        /// Índice da animação na lista do JNT0.
        index: usize,
    },
    /// Uma animação ou trilha aponta para um offset fora da seção.
    InvalidOffset {
        /// Offset relativo ou absoluto rejeitado.
        offset: usize,
    },
    /// O número de quadros, trilhas ou amostras excede os limites aceitos.
    ResourceLimit,
    /// Uma curva tem intervalo, taxa ou largura de amostra inválidos.
    InvalidCurve,
    /// Uma referência de matriz de rotação está fora da tabela JAC0.
    InvalidRotationReference {
        /// Palavra compactada com a referência pivot/basis.
        reference: u16,
    },
    /// Uma trilha referencia um índice que não existe no modelo.
    TargetNodeOutOfRange {
        /// Índice do bone alvo na trilha.
        target: u8,
        /// Número de nodes existentes no modelo.
        node_count: u32,
    },
    /// Uma multiplicação excedeu o intervalo fx32.
    MatrixOverflow,
    /// Não foi possível reservar memória para os registros decodificados.
    AllocationFailed,
}

impl Display for EidosNsbcaError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated { offset, length } => {
                write!(
                    formatter,
                    "NSBCA truncado em {offset:#x} ao ler {length} bytes"
                )
            }
            Self::InvalidStructure(reason) => {
                write!(formatter, "estrutura NSBCA inválida: {reason}")
            }
            Self::MissingJointSection => formatter.write_str("NSBCA não contém seção JNT0"),
            Self::InvalidName { index } => {
                write!(formatter, "nome Nitro inválido no índice {index}")
            }
            Self::InvalidOffset { offset } => {
                write!(formatter, "offset NSBCA inválido: {offset:#x}")
            }
            Self::ResourceLimit => {
                formatter.write_str("NSBCA excede os limites de recursos aceitos")
            }
            Self::InvalidCurve => formatter.write_str("curva NSBCA inválida"),
            Self::InvalidRotationReference { reference } => {
                write!(
                    formatter,
                    "referência de rotação NSBCA inválida: {reference:#06x}"
                )
            }
            Self::TargetNodeOutOfRange { target, node_count } => write!(
                formatter,
                "trilha NSBCA aponta para o node {target}, mas o modelo tem {node_count} nodes"
            ),
            Self::MatrixOverflow => formatter.write_str("matriz NSBCA excedeu o intervalo fx32"),
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar memória NSBCA")
            }
        }
    }
}

impl Error for EidosNsbcaError {}

/// Componentes TRS amostrados de uma trilha, em fx32 20.12.
///
/// Um canal None não é fornecido pela trilha e conserva o componente original
/// do node NSBMD ao compor a matriz local.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EidosNsbcaTrs {
    /// Índice do bone/node alvo na hierarquia NSBMD.
    pub target_index: u8,
    /// Translação X/Y/Z.
    pub translation: [Option<i32>; 3],
    /// Matriz de rotação 3x3 row-major.
    pub rotation: Option<[i32; 9]>,
    /// Escala X/Y/Z.
    pub scale: [Option<i32>; 3],
}

/// Uma animação esquelética extraída de um JAC0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EidosNsbcaAnimation {
    /// Nome Nitro da animação, sem padding NUL.
    pub name: String,
    /// Número de quadros declarado pelo JAC0.
    pub frame_count: u16,
    tracks: Vec<AnimationTrack>,
}

impl EidosNsbcaAnimation {
    /// Número de trilhas do JAC0.
    #[must_use]
    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    /// Índices dos nodes referenciados pelas trilhas, na ordem do arquivo.
    pub fn target_indices(&self) -> impl Iterator<Item = u8> + '_ {
        self.tracks.iter().map(|track| track.target_index)
    }

    /// Amostra uma trilha por posição ordinal no JAC0.
    pub fn sample_track(
        &self,
        track_index: usize,
        frame: u16,
    ) -> Result<Option<EidosNsbcaTrs>, EidosNsbcaError> {
        self.sample_track_fx32(track_index, u32::from(frame) * 4096)
    }

    /// Amostra uma trilha usando o relógio fx32 20.12 do NitroSystem.
    pub fn sample_track_fx32(
        &self,
        track_index: usize,
        frame_fx32: u32,
    ) -> Result<Option<EidosNsbcaTrs>, EidosNsbcaError> {
        let Some(track) = self.tracks.get(track_index) else {
            return Ok(None);
        };
        let last_frame = u32::from(self.frame_count - 1) * 4096;
        track.sample(frame_fx32.min(last_frame)).map(Some)
    }

    /// Localiza a trilha de um node e amostra seus canais.
    pub fn sample_target(
        &self,
        target_index: u8,
        frame: u16,
    ) -> Result<Option<EidosNsbcaTrs>, EidosNsbcaError> {
        self.sample_target_fx32(target_index, u32::from(frame) * 4096)
    }

    /// Localiza a trilha de um node e amostra seus canais no relógio fx32 20.12.
    pub fn sample_target_fx32(
        &self,
        target_index: u8,
        frame_fx32: u32,
    ) -> Result<Option<EidosNsbcaTrs>, EidosNsbcaError> {
        let Some(track) = self
            .tracks
            .iter()
            .find(|track| track.target_index == target_index)
        else {
            return Ok(None);
        };
        let last_frame = u32::from(self.frame_count - 1) * 4096;
        track.sample(frame_fx32.min(last_frame)).map(Some)
    }

    /// Compõe uma matriz local fx32 usando os canais e o pose base do node.
    ///
    /// Componentes ausentes conservam os valores já decodificados no NSBMD.
    pub fn sample_local_matrix(
        &self,
        node: &EidosModelNode,
        frame: u16,
    ) -> Result<Option<EidosMatrix4>, EidosNsbcaError> {
        self.sample_local_matrix_fx32(node, u32::from(frame) * 4096)
    }

    /// Compõe a matriz local em um instante fx32 20.12, preservando subquadros.
    pub fn sample_local_matrix_fx32(
        &self,
        node: &EidosModelNode,
        frame_fx32: u32,
    ) -> Result<Option<EidosMatrix4>, EidosNsbcaError> {
        let Ok(target_index) = u8::try_from(node.index) else {
            return Ok(None);
        };
        let Some(trs) = self.sample_target_fx32(target_index, frame_fx32)? else {
            return Ok(None);
        };
        if trs.translation.iter().all(Option::is_none)
            && trs.rotation.is_none()
            && trs.scale.iter().all(Option::is_none)
        {
            return Ok(None);
        }

        let mut translation = node.translation;
        let mut scale = node.scale;
        for axis in 0..3 {
            if let Some(value) = trs.translation[axis] {
                translation[axis] = value;
            }
            if let Some(value) = trs.scale[axis] {
                scale[axis] = value;
            }
        }

        let mut rotation = node.rotation.elements;
        if let Some(matrix) = trs.rotation {
            rotation[0] = matrix[0];
            rotation[1] = matrix[1];
            rotation[2] = matrix[2];
            rotation[4] = matrix[3];
            rotation[5] = matrix[4];
            rotation[6] = matrix[5];
            rotation[8] = matrix[6];
            rotation[9] = matrix[7];
            rotation[10] = matrix[8];
        }
        compose_local_matrix(translation, scale, rotation).map(Some)
    }
}

/// Modo de reprodução de uma animação esquelética NSBCA.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EidosNsbcaPlaybackMode {
    /// Recomeça no início ao ultrapassar qualquer extremidade.
    Loop,
    /// Sem loop, com limites iguais a Easy3DAnim_Update.
    Once,
    /// Sem loop, com limites iguais a Simple3D_UpdateAnim.
    Simple3DOnce,
}

/// Relógio de reprodução NSBCA compatível com deltas fx32 do Easy3D/Simple3D.
///
/// O frame é mantido em fx32 20.12, incluindo frações. A amostragem converte
/// o relógio para a curva correspondente sem descartar o subquadro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EidosNsbcaPlayback {
    frame_fx32: i32,
    frame_count: u16,
    mode: EidosNsbcaPlaybackMode,
    reached_end: bool,
}

impl EidosNsbcaPlayback {
    /// Cria um relógio posicionado no primeiro frame da animação.
    #[must_use]
    pub fn new(animation: &EidosNsbcaAnimation, mode: EidosNsbcaPlaybackMode) -> Self {
        Self {
            frame_fx32: 0,
            frame_count: animation.frame_count,
            mode,
            reached_end: false,
        }
    }

    /// Modo atual: loop ou execução única.
    #[must_use]
    pub const fn mode(&self) -> EidosNsbcaPlaybackMode {
        self.mode
    }

    /// Posição atual no relógio fx32 20.12.
    #[must_use]
    pub const fn frame_fx32(&self) -> i32 {
        self.frame_fx32
    }

    /// Parte inteira do frame atual.
    #[must_use]
    pub fn frame(&self) -> u16 {
        (self.frame_fx32.max(0) as u32 / 4096) as u16
    }

    /// Indica se a última atualização alcançou o fim sem loop.
    #[must_use]
    pub const fn has_reached_end(&self) -> bool {
        self.reached_end
    }

    /// Define uma posição, aplicando wrap no loop ou clamp na execução única.
    pub fn set_frame_fx32(&mut self, frame_fx32: i32) {
        let duration = i64::from(self.frame_count) * i64::from(4096);
        let frame = i64::from(frame_fx32);
        self.reached_end = false;
        self.frame_fx32 = match self.mode {
            EidosNsbcaPlaybackMode::Loop => frame.rem_euclid(duration) as i32,
            EidosNsbcaPlaybackMode::Once | EidosNsbcaPlaybackMode::Simple3DOnce => {
                frame.clamp(0, duration) as i32
            }
        };
    }

    /// Avança ou retrocede a reprodução por um delta fx32.
    ///
    /// A semântica de Once corresponde ao Easy3D: cruza a extremidade,
    /// fixa a posição em zero ou no número total de frames e informa término.
    /// Loop aceita deltas positivos e negativos maiores que várias durações.
    pub fn advance(&mut self, frame_delta_fx32: i32) -> bool {
        self.reached_end = false;
        if frame_delta_fx32 == 0 {
            return false;
        }
        let duration = i64::from(self.frame_count) * i64::from(4096);
        let next = i64::from(self.frame_fx32) + i64::from(frame_delta_fx32);
        match self.mode {
            EidosNsbcaPlaybackMode::Loop => {
                self.reached_end = if frame_delta_fx32 > 0 {
                    next >= duration
                } else {
                    next <= 0
                };
                self.frame_fx32 = next.rem_euclid(duration) as i32;
            }
            EidosNsbcaPlaybackMode::Once => {
                if frame_delta_fx32 > 0 && next >= duration {
                    self.frame_fx32 = duration as i32;
                    self.reached_end = true;
                } else if frame_delta_fx32 < 0 && next < 0 {
                    self.frame_fx32 = 0;
                    self.reached_end = true;
                } else {
                    self.frame_fx32 = next as i32;
                }
            }
            EidosNsbcaPlaybackMode::Simple3DOnce => {
                if frame_delta_fx32 > 0 && next >= duration {
                    self.frame_fx32 = duration as i32;
                    self.reached_end = true;
                } else if frame_delta_fx32 < 0 && next <= 0 {
                    self.frame_fx32 = 0;
                    self.reached_end = true;
                } else {
                    self.frame_fx32 = next as i32;
                }
            }
        }
        self.reached_end
    }

    /// Retorna a posição válida para amostrar curvas do arquivo.
    ///
    /// O frame terminal frame_count do Easy3D é um estado de término, não
    /// uma chave adicional; a curva amostra o último frame armazenado.
    #[must_use]
    pub fn sampling_frame_fx32(&self) -> u32 {
        let last = u32::from(self.frame_count - 1) * 4096;
        (self.frame_fx32.max(0) as u32).min(last)
    }
}

/// Arquivo BCA0 que contém animações nomeadas em uma ou mais seções JNT0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EidosNsbcaArchive {
    animations: Vec<EidosNsbcaAnimation>,
}

impl EidosNsbcaArchive {
    /// Decodifica um membro NSBCA extraído de NARC.
    pub fn parse(bytes: &[u8]) -> Result<Self, EidosNsbcaError> {
        if bytes.len() < 16 || &bytes[0..4] != b"BCA0" {
            return Err(EidosNsbcaError::InvalidStructure("magic BCA0 ausente"));
        }
        if read_u16(bytes, 4, bytes.len())? != 0xFEFF {
            return Err(EidosNsbcaError::InvalidStructure(
                "BOM não é little-endian Nitro",
            ));
        }
        let file_size = read_u32(bytes, 8, bytes.len())? as usize;
        let header_size = read_u16(bytes, 12, bytes.len())?;
        let section_count = usize::from(read_u16(bytes, 14, bytes.len())?);
        if header_size != 16 || file_size < 16 || file_size > bytes.len() {
            return Err(EidosNsbcaError::InvalidStructure(
                "tamanho do contêiner inválido",
            ));
        }
        if file_size > MAX_NSBCA_BYTES {
            return Err(EidosNsbcaError::ResourceLimit);
        }
        if section_count > MAX_SECTIONS {
            return Err(EidosNsbcaError::ResourceLimit);
        }
        checked_range(
            bytes,
            16,
            section_count
                .checked_mul(4)
                .ok_or(EidosNsbcaError::ResourceLimit)?,
            file_size,
        )?;

        let mut animations = Vec::new();
        for index in 0..section_count {
            let section_offset = read_u32(bytes, 16 + index * 4, file_size)? as usize;
            checked_range(bytes, section_offset, 8, file_size)?;
            if checked_range(bytes, section_offset, 4, file_size)? != b"JNT0" {
                continue;
            }
            let section_size = read_u32(bytes, section_offset + 4, file_size)? as usize;
            if section_size < 8 {
                return Err(EidosNsbcaError::InvalidStructure(
                    "JNT0 menor que o cabeçalho",
                ));
            }
            let section_end =
                section_offset
                    .checked_add(section_size)
                    .ok_or(EidosNsbcaError::InvalidOffset {
                        offset: section_offset,
                    })?;
            checked_range(bytes, section_offset, section_size, file_size)?;
            let parsed = parse_joint_section(bytes, section_offset, section_end)?;
            if animations.len() + parsed.len() > MAX_ANIMATIONS {
                return Err(EidosNsbcaError::ResourceLimit);
            }
            animations
                .try_reserve(parsed.len())
                .map_err(|_| EidosNsbcaError::AllocationFailed)?;
            animations.extend(parsed);
        }
        if animations.is_empty() {
            return Err(EidosNsbcaError::MissingJointSection);
        }
        Ok(Self { animations })
    }

    /// Quantidade de animações nomeadas no contêiner.
    #[must_use]
    pub fn animation_count(&self) -> usize {
        self.animations.len()
    }

    /// Obtém uma animação pelo índice no NameList JNT0.
    #[must_use]
    pub fn animation(&self, index: usize) -> Option<&EidosNsbcaAnimation> {
        self.animations.get(index)
    }

    /// Obtém uma animação pelo nome Nitro.
    #[must_use]
    pub fn animation_named(&self, name: &str) -> Option<&EidosNsbcaAnimation> {
        self.animations
            .iter()
            .find(|animation| animation.name == name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AnimationTrack {
    target_index: u8,
    translation: [Option<Curve<i32>>; 3],
    rotation: Option<Curve<[i32; 9]>>,
    scale: [Option<Curve<i32>>; 3],
}

impl AnimationTrack {
    fn sample(&self, frame_fx32: u32) -> Result<EidosNsbcaTrs, EidosNsbcaError> {
        let mut translation = [None; 3];
        let mut scale = [None; 3];
        for (axis, curve) in self.translation.iter().enumerate() {
            if let Some(curve) = curve {
                translation[axis] = Some(curve.sample_fx32(frame_fx32)?);
            }
        }
        for (axis, curve) in self.scale.iter().enumerate() {
            if let Some(curve) = curve {
                scale[axis] = Some(curve.sample_fx32(frame_fx32)?);
            }
        }
        let rotation = self
            .rotation
            .as_ref()
            .map(|curve| curve.sample_fx32(frame_fx32))
            .transpose()?;
        Ok(EidosNsbcaTrs {
            target_index: self.target_index,
            translation,
            rotation,
            scale,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Curve<T> {
    Constant(T),
    Samples {
        start_frame: u16,
        end_frame: u16,
        step: u16,
        values: Vec<T>,
    },
}

trait Interpolate: Copy {
    fn interpolate(
        left: Self,
        right: Self,
        numerator: u32,
        denominator: u32,
    ) -> Result<Self, EidosNsbcaError>;
}

impl Interpolate for i32 {
    fn interpolate(
        left: Self,
        right: Self,
        numerator: u32,
        denominator: u32,
    ) -> Result<Self, EidosNsbcaError> {
        let delta = i128::from(right) - i128::from(left);
        let value = i128::from(left) + delta * i128::from(numerator) / i128::from(denominator);
        i32::try_from(value).map_err(|_| EidosNsbcaError::MatrixOverflow)
    }
}

impl Interpolate for [i32; 9] {
    fn interpolate(
        left: Self,
        right: Self,
        numerator: u32,
        denominator: u32,
    ) -> Result<Self, EidosNsbcaError> {
        let mut output = [0_i32; 9];
        for index in 0..9 {
            output[index] = i32::interpolate(left[index], right[index], numerator, denominator)?;
        }
        Ok(output)
    }
}

impl<T: Interpolate> Curve<T> {
    fn sample_fx32(&self, frame_fx32: u32) -> Result<T, EidosNsbcaError> {
        match self {
            Self::Constant(value) => Ok(*value),
            Self::Samples {
                start_frame,
                end_frame,
                step,
                values,
            } => {
                let first = *values.first().ok_or(EidosNsbcaError::InvalidCurve)?;
                let last = *values.last().ok_or(EidosNsbcaError::InvalidCurve)?;
                if values.len() == 1 {
                    return Ok(first);
                }
                let start_fx32 = u32::from(*start_frame) * 4096;
                if frame_fx32 <= start_fx32 {
                    return Ok(first);
                }
                let step_fx32 = u32::from(*step) * 4096;
                let last_fx32 = u32::from(end_frame.saturating_sub(*step)) * 4096;
                if frame_fx32 >= last_fx32 {
                    return Ok(last);
                }
                let elapsed = frame_fx32 - start_fx32;
                let sample_index = usize::try_from(elapsed / step_fx32)
                    .map_err(|_| EidosNsbcaError::ResourceLimit)?;
                let remainder = elapsed % step_fx32;
                if remainder == 0 {
                    return values
                        .get(sample_index)
                        .copied()
                        .ok_or(EidosNsbcaError::InvalidCurve);
                }
                let left = values
                    .get(sample_index)
                    .copied()
                    .ok_or(EidosNsbcaError::InvalidCurve)?;
                let right = values
                    .get(sample_index + 1)
                    .copied()
                    .ok_or(EidosNsbcaError::InvalidCurve)?;
                T::interpolate(left, right, remainder, step_fx32)
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct CurveInfo {
    start_frame: u16,
    end_frame: u16,
    step: u16,
    width: u8,
    sample_count: usize,
}

impl CurveInfo {
    fn parse(value: u32) -> Result<Self, EidosNsbcaError> {
        let start_frame = (value & 0xFFFF) as u16;
        let end_frame = ((value >> 16) & 0x0FFF) as u16;
        let width = ((value >> 28) & 3) as u8;
        let log_rate = ((value >> 30) & 3) as u8;
        let step = 1_u16 << log_rate;
        if end_frame <= start_frame {
            return Err(EidosNsbcaError::InvalidCurve);
        }
        let distance = end_frame - start_frame;
        if !distance.is_multiple_of(step) {
            return Err(EidosNsbcaError::InvalidCurve);
        }
        let sample_count = usize::from(distance / step);
        if sample_count == 0 || sample_count > MAX_SAMPLES {
            return Err(EidosNsbcaError::ResourceLimit);
        }
        Ok(Self {
            start_frame,
            end_frame,
            step,
            width,
            sample_count,
        })
    }
}

fn parse_joint_section(
    bytes: &[u8],
    section_start: usize,
    section_end: usize,
) -> Result<Vec<EidosNsbcaAnimation>, EidosNsbcaError> {
    let info_start = section_start
        .checked_add(8)
        .ok_or(EidosNsbcaError::ResourceLimit)?;
    checked_range(bytes, info_start, 16, section_end)?;
    if read_u8(bytes, info_start, section_end)? != 0 {
        return Err(EidosNsbcaError::InvalidStructure(
            "byte reservado do JNT0 NameList não é zero",
        ));
    }
    let count = usize::from(read_u8(bytes, info_start + 1, section_end)?);
    if count > MAX_ANIMATIONS {
        return Err(EidosNsbcaError::ResourceLimit);
    }
    let unknown_bytes = count.checked_mul(4).ok_or(EidosNsbcaError::ResourceLimit)?;
    let info_length = 16_usize
        .checked_add(
            count
                .checked_mul(24)
                .ok_or(EidosNsbcaError::ResourceLimit)?,
        )
        .ok_or(EidosNsbcaError::ResourceLimit)?;
    checked_range(bytes, info_start, info_length, section_end)?;
    let element_size_offset = info_start + 12 + unknown_bytes;
    if read_u16(bytes, element_size_offset, section_end)? != 4 {
        return Err(EidosNsbcaError::InvalidStructure(
            "JNT0 NameList não contém offsets u32",
        ));
    }
    let entries_start = info_start + 16 + unknown_bytes;
    let names_start = entries_start
        .checked_add(count * 4)
        .ok_or(EidosNsbcaError::ResourceLimit)?;

    let mut animations = Vec::new();
    animations
        .try_reserve_exact(count)
        .map_err(|_| EidosNsbcaError::AllocationFailed)?;
    for index in 0..count {
        let animation_offset = read_u32(bytes, entries_start + index * 4, section_end)? as usize;
        let name_bytes = checked_range(bytes, names_start + index * 16, 16, section_end)?;
        let name = decode_name(name_bytes, index)?;
        let animation_start =
            section_start
                .checked_add(animation_offset)
                .ok_or(EidosNsbcaError::InvalidOffset {
                    offset: animation_offset,
                })?;
        animations.push(parse_animation(bytes, section_end, animation_start, name)?);
    }
    Ok(animations)
}

fn decode_name(bytes: &[u8], index: usize) -> Result<String, EidosNsbcaError> {
    let length = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    if bytes[..length].iter().any(|byte| !byte.is_ascii()) {
        return Err(EidosNsbcaError::InvalidName { index });
    }
    String::from_utf8(bytes[..length].to_vec()).map_err(|_| EidosNsbcaError::InvalidName { index })
}

fn parse_animation(
    bytes: &[u8],
    section_end: usize,
    animation_start: usize,
    name: String,
) -> Result<EidosNsbcaAnimation, EidosNsbcaError> {
    checked_range(bytes, animation_start, 20, section_end)?;
    if checked_range(bytes, animation_start, 4, section_end)? != b"J\0AC" {
        return Err(EidosNsbcaError::InvalidStructure("stamp J\\0AC ausente"));
    }
    let frame_count = read_u16(bytes, animation_start + 4, section_end)?;
    let track_count = usize::from(read_u16(bytes, animation_start + 6, section_end)?);
    if frame_count == 0 || track_count > MAX_TRACKS {
        return Err(EidosNsbcaError::ResourceLimit);
    }
    let pivot_offset = read_u32(bytes, animation_start + 12, section_end)? as usize;
    let basis_offset = read_u32(bytes, animation_start + 16, section_end)? as usize;
    let offset_table = animation_start + 20;
    checked_range(bytes, offset_table, track_count * 2, section_end)?;

    let mut tracks = Vec::new();
    tracks
        .try_reserve_exact(track_count)
        .map_err(|_| EidosNsbcaError::AllocationFailed)?;
    for index in 0..track_count {
        let offset = usize::from(read_u16(bytes, offset_table + index * 2, section_end)?);
        let track_start = animation_start
            .checked_add(offset)
            .ok_or(EidosNsbcaError::InvalidOffset { offset })?;
        tracks.push(parse_track(
            bytes,
            section_end,
            animation_start,
            track_start,
            pivot_offset,
            basis_offset,
        )?);
    }
    Ok(EidosNsbcaAnimation {
        name,
        frame_count,
        tracks,
    })
}

fn parse_track(
    bytes: &[u8],
    section_end: usize,
    animation_start: usize,
    track_start: usize,
    pivot_offset: usize,
    basis_offset: usize,
) -> Result<AnimationTrack, EidosNsbcaError> {
    checked_range(bytes, track_start, 4, section_end)?;
    let flags = read_u16(bytes, track_start, section_end)?;
    let target_index = read_u8(bytes, track_start + 3, section_end)?;
    let mut cursor = track_start + 4;
    let mut translation = [None, None, None];
    let mut scale = [None, None, None];
    let mut rotation = None;

    if flags & 1 == 0 {
        if (flags >> 1) & 3 == 0 {
            for (axis, channel) in translation.iter_mut().enumerate() {
                let constant = ((flags >> (3 + axis)) & 1) != 0;
                *channel = Some(read_scalar_curve(
                    bytes,
                    section_end,
                    animation_start,
                    &mut cursor,
                    constant,
                )?);
            }
        }
        if (flags >> 6) & 3 == 0 {
            let constant = ((flags >> 8) & 1) != 0;
            rotation = Some(read_rotation_curve(
                bytes,
                section_end,
                animation_start,
                pivot_offset,
                basis_offset,
                &mut cursor,
                constant,
            )?);
        }
        if (flags >> 9) & 3 == 0 {
            for (axis, channel) in scale.iter_mut().enumerate() {
                let constant = ((flags >> (11 + axis)) & 1) != 0;
                *channel = Some(read_scale_curve(
                    bytes,
                    section_end,
                    animation_start,
                    &mut cursor,
                    constant,
                )?);
            }
        }
    }
    Ok(AnimationTrack {
        target_index,
        translation,
        rotation,
        scale,
    })
}

fn read_scalar_curve(
    bytes: &[u8],
    end: usize,
    animation_start: usize,
    cursor: &mut usize,
    constant: bool,
) -> Result<Curve<i32>, EidosNsbcaError> {
    if constant {
        let value = read_u32(bytes, *cursor, end)? as i32;
        *cursor = cursor
            .checked_add(4)
            .ok_or(EidosNsbcaError::ResourceLimit)?;
        return Ok(Curve::Constant(value));
    }
    checked_range(bytes, *cursor, 8, end)?;
    let info = CurveInfo::parse(read_u32(bytes, *cursor, end)?)?;
    let offset = read_u32(bytes, *cursor + 4, end)? as usize;
    *cursor = cursor
        .checked_add(8)
        .ok_or(EidosNsbcaError::ResourceLimit)?;
    let start = animation_start
        .checked_add(offset)
        .ok_or(EidosNsbcaError::InvalidOffset { offset })?;
    let width = if info.width == 0 { 4 } else { 2 };
    checked_range(
        bytes,
        start,
        info.sample_count
            .checked_mul(width)
            .ok_or(EidosNsbcaError::ResourceLimit)?,
        end,
    )?;
    let mut values = Vec::new();
    values
        .try_reserve_exact(info.sample_count)
        .map_err(|_| EidosNsbcaError::AllocationFailed)?;
    for index in 0..info.sample_count {
        let position = start + index * width;
        let value = if info.width == 0 {
            read_u32(bytes, position, end)? as i32
        } else {
            read_u16(bytes, position, end)? as i16 as i32
        };
        values.push(value);
    }
    Ok(Curve::Samples {
        start_frame: info.start_frame,
        end_frame: info.end_frame,
        step: info.step,
        values,
    })
}

fn read_scale_curve(
    bytes: &[u8],
    end: usize,
    animation_start: usize,
    cursor: &mut usize,
    constant: bool,
) -> Result<Curve<i32>, EidosNsbcaError> {
    if constant {
        let value = read_u32(bytes, *cursor, end)? as i32;
        checked_range(bytes, *cursor, 8, end)?;
        *cursor = cursor
            .checked_add(8)
            .ok_or(EidosNsbcaError::ResourceLimit)?;
        return Ok(Curve::Constant(value));
    }
    checked_range(bytes, *cursor, 8, end)?;
    let info = CurveInfo::parse(read_u32(bytes, *cursor, end)?)?;
    let offset = read_u32(bytes, *cursor + 4, end)? as usize;
    *cursor = cursor
        .checked_add(8)
        .ok_or(EidosNsbcaError::ResourceLimit)?;
    let start = animation_start
        .checked_add(offset)
        .ok_or(EidosNsbcaError::InvalidOffset { offset })?;
    let pair_size = if info.width == 0 { 8 } else { 4 };
    checked_range(
        bytes,
        start,
        info.sample_count
            .checked_mul(pair_size)
            .ok_or(EidosNsbcaError::ResourceLimit)?,
        end,
    )?;
    let mut values = Vec::new();
    values
        .try_reserve_exact(info.sample_count)
        .map_err(|_| EidosNsbcaError::AllocationFailed)?;
    for index in 0..info.sample_count {
        let position = start + index * pair_size;
        let value = if info.width == 0 {
            read_u32(bytes, position, end)? as i32
        } else {
            read_u16(bytes, position, end)? as i16 as i32
        };
        values.push(value);
    }
    Ok(Curve::Samples {
        start_frame: info.start_frame,
        end_frame: info.end_frame,
        step: info.step,
        values,
    })
}

fn read_rotation_curve(
    bytes: &[u8],
    end: usize,
    animation_start: usize,
    pivot_offset: usize,
    basis_offset: usize,
    cursor: &mut usize,
    constant: bool,
) -> Result<Curve<[i32; 9]>, EidosNsbcaError> {
    if constant {
        let reference = read_u16(bytes, *cursor, end)?;
        checked_range(bytes, *cursor, 4, end)?;
        *cursor = cursor
            .checked_add(4)
            .ok_or(EidosNsbcaError::ResourceLimit)?;
        return Ok(Curve::Constant(decode_rotation_reference(
            bytes,
            end,
            animation_start,
            pivot_offset,
            basis_offset,
            reference,
        )?));
    }
    checked_range(bytes, *cursor, 8, end)?;
    let info = CurveInfo::parse(read_u32(bytes, *cursor, end)?)?;
    let offset = read_u32(bytes, *cursor + 4, end)? as usize;
    *cursor = cursor
        .checked_add(8)
        .ok_or(EidosNsbcaError::ResourceLimit)?;
    let start = animation_start
        .checked_add(offset)
        .ok_or(EidosNsbcaError::InvalidOffset { offset })?;
    checked_range(
        bytes,
        start,
        info.sample_count
            .checked_mul(2)
            .ok_or(EidosNsbcaError::ResourceLimit)?,
        end,
    )?;
    let mut values = Vec::new();
    values
        .try_reserve_exact(info.sample_count)
        .map_err(|_| EidosNsbcaError::AllocationFailed)?;
    for index in 0..info.sample_count {
        let reference = read_u16(bytes, start + index * 2, end)?;
        values.push(decode_rotation_reference(
            bytes,
            end,
            animation_start,
            pivot_offset,
            basis_offset,
            reference,
        )?);
    }
    Ok(Curve::Samples {
        start_frame: info.start_frame,
        end_frame: info.end_frame,
        step: info.step,
        values,
    })
}

fn decode_rotation_reference(
    bytes: &[u8],
    end: usize,
    animation_start: usize,
    pivot_offset: usize,
    basis_offset: usize,
    reference: u16,
) -> Result<[i32; 9], EidosNsbcaError> {
    let index = usize::from(reference & 0x7FFF);
    if reference & 0x8000 != 0 {
        let start = animation_start
            .checked_add(pivot_offset)
            .and_then(|value| value.checked_add(index * 6))
            .ok_or(EidosNsbcaError::InvalidRotationReference { reference })?;
        let data = checked_range(bytes, start, 6, end)?;
        let flags = u16::from_le_bytes([data[0], data[1]]);
        let a = i32::from(i16::from_le_bytes([data[2], data[3]]));
        let b = i32::from(i16::from_le_bytes([data[4], data[5]]));
        pivot_matrix(flags, a, b)
    } else {
        let start = animation_start
            .checked_add(basis_offset)
            .and_then(|value| value.checked_add(index * 10))
            .ok_or(EidosNsbcaError::InvalidRotationReference { reference })?;
        let data = checked_range(bytes, start, 10, end)?;
        let mut words = [0_u16; 5];
        for index in 0..5 {
            words[index] = u16::from_le_bytes([data[index * 2], data[index * 2 + 1]]);
        }
        basis_matrix(words)
    }
}

fn pivot_matrix(flags: u16, a: i32, b: i32) -> Result<[i32; 9], EidosNsbcaError> {
    let one = if flags & 0x10 == 0 { 4096 } else { -4096 };
    // Nitro's compact pivot stores the two coefficients in the order
    // used by the reference decoder: c is signed b, d is signed a.
    let c = if flags & 0x20 == 0 { b } else { -b };
    let d = if flags & 0x40 == 0 { a } else { -a };
    let matrix = match flags & 0xF {
        0 => [one, 0, 0, 0, a, c, 0, b, d],
        1 => [0, a, c, one, 0, 0, 0, b, d],
        2 => [0, a, c, 0, b, d, one, 0, 0],
        3 => [0, one, 0, a, 0, c, b, 0, d],
        4 => [a, 0, c, 0, one, 0, b, 0, d],
        5 => [a, 0, c, b, 0, d, 0, one, 0],
        6 => [0, 0, one, a, c, 0, b, d, 0],
        7 => [a, c, 0, 0, 0, one, b, d, 0],
        8 => [a, c, 0, b, d, 0, 0, 0, one],
        _ => return Err(EidosNsbcaError::InvalidRotationReference { reference: flags }),
    };
    Ok(matrix)
}

fn basis_matrix(words: [u16; 5]) -> Result<[i32; 9], EidosNsbcaError> {
    let reordered = [words[4], words[0], words[1], words[2], words[3]];
    let mut z = [0_i32; 6];
    for index in 0..5 {
        z[index] = sign_extend_13(u32::from(reordered[index] >> 3));
        z[5] = (z[5] << 3) | i32::from(reordered[index] & 7);
    }
    z[5] = sign_extend_13(z[5] as u32);
    let a = [z[1], z[2], z[3]];
    let b = [z[4], z[0], z[5]];
    let cross = [
        product_difference(a[1], b[2], a[2], b[1])?,
        product_difference(a[2], b[0], a[0], b[2])?,
        product_difference(a[0], b[1], a[1], b[0])?,
    ];
    Ok([
        a[0], b[0], cross[0], a[1], b[1], cross[1], a[2], b[2], cross[2],
    ])
}

fn sign_extend_13(value: u32) -> i32 {
    let value = (value & 0x1FFF) as i32;
    if value & 0x1000 != 0 {
        value - 0x2000
    } else {
        value
    }
}

fn product_difference(a: i32, b: i32, c: i32, d: i32) -> Result<i32, EidosNsbcaError> {
    let value = (i128::from(a) * i128::from(b) - i128::from(c) * i128::from(d)) / FX32_ONE;
    i32::try_from(value).map_err(|_| EidosNsbcaError::MatrixOverflow)
}

fn compose_local_matrix(
    translation: [i32; 3],
    scale: [i32; 3],
    rotation: [i32; 16],
) -> Result<EidosMatrix4, EidosNsbcaError> {
    let mut scale_matrix = identity();
    scale_matrix[0] = scale[0];
    scale_matrix[5] = scale[1];
    scale_matrix[10] = scale[2];
    let mut translation_matrix = identity();
    translation_matrix[3] = translation[0];
    translation_matrix[7] = translation[1];
    translation_matrix[11] = translation[2];
    let local = multiply_matrix(multiply_matrix(scale_matrix, rotation)?, translation_matrix)?;
    Ok(EidosMatrix4 { elements: local })
}

fn identity() -> [i32; 16] {
    let one = FX32_ONE as i32;
    [one, 0, 0, 0, 0, one, 0, 0, 0, 0, one, 0, 0, 0, 0, one]
}

fn multiply_matrix(a: [i32; 16], b: [i32; 16]) -> Result<[i32; 16], EidosNsbcaError> {
    let mut out = [0_i32; 16];
    for row in 0..4 {
        for col in 0..4 {
            let mut sum = 0_i128;
            for inner in 0..4 {
                sum += i128::from(a[row * 4 + inner]) * i128::from(b[inner * 4 + col]);
            }
            out[row * 4 + col] =
                i32::try_from(sum / FX32_ONE).map_err(|_| EidosNsbcaError::MatrixOverflow)?;
        }
    }
    Ok(out)
}

fn checked_range(
    bytes: &[u8],
    offset: usize,
    length: usize,
    end: usize,
) -> Result<&[u8], EidosNsbcaError> {
    let finish = offset
        .checked_add(length)
        .ok_or(EidosNsbcaError::InvalidOffset { offset })?;
    if finish > end || finish > bytes.len() {
        return Err(EidosNsbcaError::Truncated { offset, length });
    }
    Ok(&bytes[offset..finish])
}

fn read_u8(bytes: &[u8], offset: usize, end: usize) -> Result<u8, EidosNsbcaError> {
    Ok(checked_range(bytes, offset, 1, end)?[0])
}

fn read_u16(bytes: &[u8], offset: usize, end: usize) -> Result<u16, EidosNsbcaError> {
    let bytes = checked_range(bytes, offset, 2, end)?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn read_u32(bytes: &[u8], offset: usize, end: usize) -> Result<u32, EidosNsbcaError> {
    let bytes = checked_range(bytes, offset, 4, end)?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

#[cfg(test)]
mod tests {
    use super::{EidosNsbcaArchive, EidosNsbcaError};

    fn minimal_bca(track_flags: u16, track_data: &[u8]) -> Vec<u8> {
        let section_start = 20_u32;
        let jnt_header_and_list = 8_u32 + 40;
        let animation_offset = jnt_header_and_list;
        let track_offset = 22_u16;
        let animation_start = section_start + animation_offset;
        let jnt_size = jnt_header_and_list + 22 + 4 + u32::try_from(track_data.len()).unwrap();
        let file_size = section_start + jnt_size;
        let mut bytes = vec![0_u8; file_size as usize];

        bytes[0..4].copy_from_slice(b"BCA0");
        bytes[4..6].copy_from_slice(&0xFEFF_u16.to_le_bytes());
        bytes[6..8].copy_from_slice(&0x0100_u16.to_le_bytes());
        bytes[8..12].copy_from_slice(&file_size.to_le_bytes());
        bytes[12..14].copy_from_slice(&16_u16.to_le_bytes());
        bytes[14..16].copy_from_slice(&1_u16.to_le_bytes());
        bytes[16..20].copy_from_slice(&section_start.to_le_bytes());

        let jnt = section_start as usize;
        bytes[jnt..jnt + 4].copy_from_slice(b"JNT0");
        bytes[jnt + 4..jnt + 8].copy_from_slice(&jnt_size.to_le_bytes());

        let name_list = jnt + 8;
        bytes[name_list + 1] = 1;
        bytes[name_list + 2..name_list + 4].copy_from_slice(&40_u16.to_le_bytes());
        bytes[name_list + 16..name_list + 18].copy_from_slice(&4_u16.to_le_bytes());
        bytes[name_list + 18..name_list + 20].copy_from_slice(&4_u16.to_le_bytes());
        bytes[name_list + 20..name_list + 24].copy_from_slice(&animation_offset.to_le_bytes());
        bytes[name_list + 24..name_list + 28].copy_from_slice(b"Idle");

        let animation = animation_start as usize;
        bytes[animation..animation + 4].copy_from_slice(b"J\0AC");
        bytes[animation + 4..animation + 6].copy_from_slice(&2_u16.to_le_bytes());
        bytes[animation + 6..animation + 8].copy_from_slice(&1_u16.to_le_bytes());
        bytes[animation + 20..animation + 22].copy_from_slice(&track_offset.to_le_bytes());

        let track = animation + usize::from(track_offset);
        bytes[track..track + 2].copy_from_slice(&track_flags.to_le_bytes());
        bytes[track + 3] = 0;
        bytes[track + 4..track + 4 + track_data.len()].copy_from_slice(track_data);
        bytes
    }

    #[test]
    fn parses_constant_translation_track_from_nsbca_member() {
        let flags = 0x06F8_u16;
        let mut data = Vec::new();
        for value in [4096_i32, 2048, -1024] {
            data.extend_from_slice(&value.to_le_bytes());
        }
        let archive = EidosNsbcaArchive::parse(&minimal_bca(flags, &data)).unwrap();
        assert_eq!(archive.animation_count(), 1);
        let animation = archive.animation_named("Idle").unwrap();
        assert_eq!(animation.frame_count, 2);
        assert_eq!(
            animation.sample_track(0, 1).unwrap().unwrap().translation,
            [Some(4096), Some(2048), Some(-1024)]
        );
    }

    #[test]
    fn decodes_compact_pivot_rotation_matrices_like_nitro() {
        assert_eq!(
            super::pivot_matrix(0, 4096, 8192).unwrap(),
            [4096, 0, 0, 0, 4096, 8192, 0, 8192, 4096]
        );
        assert_eq!(
            super::pivot_matrix(0x21, 4096, 8192).unwrap(),
            [0, 4096, -8192, 4096, 0, 0, 0, 8192, 4096]
        );
    }

    #[test]
    fn decodes_compact_basis_rotation_matrix() {
        assert_eq!(
            // +1.0 is not representable in signed 1.0.12; use its
            // largest positive value (4095 / 4096) for both basis axes.
            super::basis_matrix([0x7FF8, 0, 0, 0, 0x7FF8]).unwrap(),
            [4095, 0, 0, 0, 4095, 0, 0, 0, 4094]
        );
    }

    #[test]
    fn samples_compressed_curves_at_their_frame_rate() {
        let curve = super::Curve::Samples {
            start_frame: 2,
            end_frame: 6,
            step: 2,
            values: vec![0_i32, 20],
        };
        assert_eq!(curve.sample_fx32(2 * 4096).unwrap(), 0);
        assert_eq!(curve.sample_fx32(3 * 4096).unwrap(), 10);
        assert_eq!(curve.sample_fx32(4 * 4096).unwrap(), 20);
        assert_eq!(curve.sample_fx32(5 * 4096).unwrap(), 20);
    }

    #[test]
    fn single_sample_curve_holds_its_value_for_the_full_interval() {
        let curve = super::Curve::Samples {
            start_frame: 3,
            end_frame: 11,
            step: 8,
            values: vec![7_i32],
        };
        assert_eq!(curve.sample_fx32(3 * 4096).unwrap(), 7);
        assert_eq!(curve.sample_fx32(7 * 4096).unwrap(), 7);
        assert_eq!(curve.sample_fx32(10 * 4096).unwrap(), 7);
    }

    #[test]
    fn playback_matches_easy3d_loop_and_once_boundaries_with_fx32_deltas() {
        let archive = EidosNsbcaArchive {
            animations: vec![super::EidosNsbcaAnimation {
                name: "Walk".to_owned(),
                frame_count: 10,
                tracks: Vec::new(),
            }],
        };
        let animation = archive.animation(0).unwrap();

        let mut looped =
            super::EidosNsbcaPlayback::new(animation, super::EidosNsbcaPlaybackMode::Loop);
        assert!(!looped.advance(3 * 4096 + 2048));
        assert_eq!(looped.frame_fx32(), 3 * 4096 + 2048);
        assert!(looped.advance(8 * 4096));
        assert_eq!(looped.frame_fx32(), 4096 + 2048);
        assert!(looped.advance(-2 * 4096));
        assert_eq!(looped.frame_fx32(), 9 * 4096 + 2048);
        assert!(looped.has_reached_end());

        let mut once =
            super::EidosNsbcaPlayback::new(animation, super::EidosNsbcaPlaybackMode::Once);
        assert!(!once.advance(9 * 4096 + 2048));
        assert!(once.advance(4096));
        assert_eq!(once.frame_fx32(), 10 * 4096);
        assert!(once.has_reached_end());
        assert_eq!(once.sampling_frame_fx32(), 9 * 4096);
    }

    #[test]
    fn easy3d_and_simple3d_once_modes_keep_their_distinct_zero_boundary() {
        let archive = EidosNsbcaArchive {
            animations: vec![super::EidosNsbcaAnimation {
                name: "Walk".to_owned(),
                frame_count: 10,
                tracks: Vec::new(),
            }],
        };
        let animation = archive.animation(0).unwrap();

        let mut easy3d = super::EidosNsbcaPlayback::new(
            animation,
            super::EidosNsbcaPlaybackMode::Once,
        );
        easy3d.set_frame_fx32(4096);
        assert!(!easy3d.advance(-4096));
        assert_eq!(easy3d.frame_fx32(), 0);

        let mut simple3d = super::EidosNsbcaPlayback::new(
            animation,
            super::EidosNsbcaPlaybackMode::Simple3DOnce,
        );
        simple3d.set_frame_fx32(4096);
        assert!(simple3d.advance(-4096));
        assert_eq!(simple3d.frame_fx32(), 0);
    }

    #[test]
    fn curves_interpolate_subframes_in_fx32() {
        let curve = super::Curve::Samples {
            start_frame: 2,
            end_frame: 4,
            step: 1,
            values: vec![0_i32, 4096],
        };
        assert_eq!(curve.sample_fx32(2 * 4096 + 2048).unwrap(), 2048);
    }

    #[test]
    fn rejects_truncated_and_non_bca_inputs() {
        assert!(matches!(
            EidosNsbcaArchive::parse(b"BCA0"),
            Err(EidosNsbcaError::InvalidStructure(_))
        ));
        assert!(matches!(
            EidosNsbcaArchive::parse(&[0; 16]),
            Err(EidosNsbcaError::InvalidStructure(_))
        ));
    }
}
