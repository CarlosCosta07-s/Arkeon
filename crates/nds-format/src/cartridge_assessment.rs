//! Classificação de imagens Platinum por estrutura e fingerprint SHA-1.
//! Não incorpora ROMs nem presume hashes oficiais não auditados.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{self, Read, Seek, SeekFrom};

use crate::{HeaderError, NDS_HEADER_LENGTH, NdsHeader, PlatinumIdentity};

const BLOCK: usize = 64;
const READ_BUFFER: usize = 8192;

/// Resultado da avaliação do cartucho.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CartridgeVerdict {
    /// O digest corresponde a um fingerprint catalogado para código/revisão.
    Verified,
    /// Platinum passou nas validações, mas o digest não está catalogado.
    /// Pode ser original ainda não catalogado ou uma imagem modificada.
    ModifiedOrUnknown,
    /// Cabeçalho, tamanho ou estrutura obrigatória inválida.
    Damaged,
    /// Código de jogo não suportado pelo Arkeon.
    Unsupported,
}

/// SHA-1 da sequência física de bytes da imagem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Sha1Digest([u8; 20]);

impl Sha1Digest {
    /// Constrói um digest a partir de vinte bytes.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 20]) -> Self {
        Self(bytes)
    }

    /// Retorna os vinte bytes do digest.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 20] {
        &self.0
    }

    /// Decodifica exatamente quarenta dígitos hexadecimais.
    #[must_use]
    pub fn from_hex(value: &str) -> Option<Self> {
        if value.len() != 40 {
            return None;
        }
        let mut bytes = [0_u8; 20];
        let (pairs, remainder) = value.as_bytes().as_chunks::<2>();
        if !remainder.is_empty() {
            return None;
        }
        for (index, pair) in pairs.iter().enumerate() {
            let high = hex_nibble(pair[0])?;
            let low = hex_nibble(pair[1])?;
            bytes[index] = (high << 4) | low;
        }
        Some(Self(bytes))
    }

    /// Retorna a representação hexadecimal minúscula.
    #[must_use]
    pub fn to_hex(self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut output = String::with_capacity(40);
        for byte in self.0 {
            output.push(char::from(HEX[usize::from(byte >> 4)]));
            output.push(char::from(HEX[usize::from(byte & 0x0F)]));
        }
        output
    }
}

impl Display for Sha1Digest {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&(*self).to_hex())
    }
}

/// Fingerprint aprovado para um código e uma revisão específicos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownImageFingerprint {
    game_code: [u8; 4],
    revision: u8,
    digest: Sha1Digest,
}

impl KnownImageFingerprint {
    /// Cria uma entrada; a procedência do hash deve ser verificada pelo chamador.
    #[must_use]
    pub const fn new(game_code: [u8; 4], revision: u8, digest: Sha1Digest) -> Self {
        Self {
            game_code,
            revision,
            digest,
        }
    }

    /// Código de jogo associado à entrada.
    #[must_use]
    pub const fn game_code(&self) -> [u8; 4] {
        self.game_code
    }

    /// Revisão associada à entrada.
    #[must_use]
    pub const fn revision(&self) -> u8 {
        self.revision
    }

    /// Digest associado à entrada.
    #[must_use]
    pub const fn digest(&self) -> Sha1Digest {
        self.digest
    }
}

/// Informações produzidas pela avaliação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CartridgeAssessment {
    verdict: CartridgeVerdict,
    image_length: u64,
    header: Option<NdsHeader>,
    identity: Option<PlatinumIdentity>,
    digest: Option<Sha1Digest>,
    problem: Option<HeaderError>,
}

impl CartridgeAssessment {
    fn new(
        verdict: CartridgeVerdict,
        image_length: u64,
        header: Option<NdsHeader>,
        identity: Option<PlatinumIdentity>,
        digest: Option<Sha1Digest>,
        problem: Option<HeaderError>,
    ) -> Self {
        Self {
            verdict,
            image_length,
            header,
            identity,
            digest,
            problem,
        }
    }

    /// Classificação final.
    #[must_use]
    pub const fn verdict(&self) -> CartridgeVerdict {
        self.verdict
    }

    /// Comprimento físico da imagem.
    #[must_use]
    pub const fn image_length(&self) -> u64 {
        self.image_length
    }

    /// Cabeçalho interpretado, quando disponível.
    #[must_use]
    pub const fn header(&self) -> Option<&NdsHeader> {
        self.header.as_ref()
    }

    /// Identidade Platinum, quando suportada.
    #[must_use]
    pub const fn identity(&self) -> Option<PlatinumIdentity> {
        self.identity
    }

    /// Digest da imagem Platinum estruturalmente válida.
    #[must_use]
    pub const fn digest(&self) -> Option<Sha1Digest> {
        self.digest
    }

    /// Motivo de rejeição estrutural, quando aplicável.
    #[must_use]
    pub const fn problem(&self) -> Option<&HeaderError> {
        self.problem.as_ref()
    }
}

/// Erro de leitura ou posicionamento durante a avaliação.
#[derive(Debug)]
pub struct CartridgeAssessmentError {
    source: io::Error,
}

impl Display for CartridgeAssessmentError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "não foi possível avaliar a imagem do cartucho: {}",
            self.source
        )
    }
}

impl Error for CartridgeAssessmentError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.source)
    }
}

impl From<io::Error> for CartridgeAssessmentError {
    fn from(source: io::Error) -> Self {
        Self { source }
    }
}

/// Avalia uma imagem Platinum em fluxo e preserva a posição original do leitor.
///
/// A comparação só retorna Verified quando código, revisão e digest físico
/// correspondem a uma entrada fornecida pelo aplicativo. Fingerprints ausentes
/// nunca são tratados como prova de adulteração.
pub fn assess_platinum_image<R: Read + Seek>(
    reader: &mut R,
    known_images: &[KnownImageFingerprint],
) -> Result<CartridgeAssessment, CartridgeAssessmentError> {
    let original = reader.stream_position()?;
    let result = assess_from_start(reader, known_images);
    let restored = reader.seek(SeekFrom::Start(original));
    match (result, restored) {
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error.into()),
        (Ok(value), Ok(_)) => Ok(value),
    }
}

fn assess_from_start<R: Read + Seek>(
    reader: &mut R,
    known_images: &[KnownImageFingerprint],
) -> Result<CartridgeAssessment, CartridgeAssessmentError> {
    let length = reader.seek(SeekFrom::End(0))?;
    reader.seek(SeekFrom::Start(0))?;

    if length < NDS_HEADER_LENGTH as u64 {
        return Ok(CartridgeAssessment::new(
            CartridgeVerdict::Damaged,
            length,
            None,
            None,
            None,
            Some(HeaderError::TooShort {
                actual: usize::try_from(length).unwrap_or(usize::MAX),
                required: NDS_HEADER_LENGTH,
            }),
        ));
    }

    let mut bytes = [0_u8; NDS_HEADER_LENGTH];
    reader.read_exact(&mut bytes)?;
    let header = match NdsHeader::parse(&bytes) {
        Ok(header) => header,
        Err(problem) => {
            return Ok(CartridgeAssessment::new(
                CartridgeVerdict::Damaged,
                length,
                None,
                None,
                None,
                Some(problem),
            ));
        }
    };

    let identity = match header.validate_platinum_image_layout(length) {
        Ok(identity) => identity,
        Err(problem @ HeaderError::UnsupportedGameCode(_)) => {
            return Ok(CartridgeAssessment::new(
                CartridgeVerdict::Unsupported,
                length,
                Some(header),
                None,
                None,
                Some(problem),
            ));
        }
        Err(problem) => {
            return Ok(CartridgeAssessment::new(
                CartridgeVerdict::Damaged,
                length,
                Some(header),
                None,
                None,
                Some(problem),
            ));
        }
    };

    let digest = sha1_reader(reader, length)?;
    let code = header.game_code_text();
    let recognized = known_images.iter().any(|known| {
        known.game_code.as_slice() == code.as_bytes()
            && known.revision == identity.revision
            && known.digest == digest
    });
    let verdict = if recognized {
        CartridgeVerdict::Verified
    } else {
        CartridgeVerdict::ModifiedOrUnknown
    };

    Ok(CartridgeAssessment::new(
        verdict,
        length,
        Some(header),
        Some(identity),
        Some(digest),
        None,
    ))
}

fn sha1_reader<R: Read + Seek>(
    reader: &mut R,
    length: u64,
) -> Result<Sha1Digest, CartridgeAssessmentError> {
    reader.seek(SeekFrom::Start(0))?;
    let mut state = Sha1Hasher::new();
    let mut buffer = [0_u8; READ_BUFFER];
    let mut remaining = length;

    while remaining > 0 {
        let count = usize::try_from(remaining.min(READ_BUFFER as u64)).unwrap_or(READ_BUFFER);
        let read = reader.read(&mut buffer[..count])?;
        if read == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "a imagem terminou antes do comprimento informado",
            )
            .into());
        }
        state.update(&buffer[..read]);
        remaining -= read as u64;
    }
    Ok(state.finish())
}

/// Hasher SHA-1 incremental para leitura e verificação em fluxo.
///
/// SHA-1 é mantido como identificador legado de imagens e arquivos; não deve
/// ser usado como autenticação resistente a colisões.
#[derive(Debug)]
pub struct Sha1Hasher {
    state: [u32; 5],
    buffer: [u8; BLOCK],
    buffered: usize,
    length: u64,
}

impl Default for Sha1Hasher {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha1Hasher {
    /// Cria um estado SHA-1 vazio.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0],
            buffer: [0; BLOCK],
            buffered: 0,
            length: 0,
        }
    }

    /// Incorpora bytes ao digest sem manter uma cópia do conteúdo.
    pub fn update(&mut self, mut input: &[u8]) {
        self.length = self.length.wrapping_add(input.len() as u64);
        if self.buffered > 0 {
            let amount = (BLOCK - self.buffered).min(input.len());
            self.buffer[self.buffered..self.buffered + amount].copy_from_slice(&input[..amount]);
            self.buffered += amount;
            input = &input[amount..];
            if self.buffered == BLOCK {
                compress(&mut self.state, &self.buffer);
                self.buffered = 0;
            }
        }
        while input.len() >= BLOCK {
            let mut block = [0_u8; BLOCK];
            block.copy_from_slice(&input[..BLOCK]);
            compress(&mut self.state, &block);
            input = &input[BLOCK..];
        }
        if !input.is_empty() {
            self.buffer[..input.len()].copy_from_slice(input);
            self.buffered = input.len();
        }
    }

    /// Finaliza o digest e retorna seus vinte bytes.
    #[must_use]
    pub fn finish(mut self) -> Sha1Digest {
        let bit_length = self.length.wrapping_mul(8);
        self.buffer[self.buffered] = 0x80;
        self.buffered += 1;
        if self.buffered > 56 {
            self.buffer[self.buffered..].fill(0);
            compress(&mut self.state, &self.buffer);
            self.buffer = [0; BLOCK];
            self.buffered = 0;
        }
        self.buffer[self.buffered..56].fill(0);
        self.buffer[56..].copy_from_slice(&bit_length.to_be_bytes());
        compress(&mut self.state, &self.buffer);

        let mut digest = [0_u8; 20];
        for (index, word) in self.state.iter().enumerate() {
            digest[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        Sha1Digest::from_bytes(digest)
    }
}

fn hex_nibble(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn compress(state: &mut [u32; 5], block: &[u8; BLOCK]) {
    let mut words = [0_u32; 80];
    let (chunks, remainder) = block.as_chunks::<4>();
    debug_assert!(remainder.is_empty());
    for (index, chunk) in chunks.iter().enumerate() {
        words[index] = u32::from_be_bytes(*chunk);
    }
    for index in 16..80 {
        words[index] =
            (words[index - 3] ^ words[index - 8] ^ words[index - 14] ^ words[index - 16])
                .rotate_left(1);
    }

    let [mut a, mut b, mut c, mut d, mut e] = *state;
    for (index, word) in words.iter().copied().enumerate() {
        let (f, k) = match index {
            0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
            20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
            40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
            _ => (b ^ c ^ d, 0xCA62C1D6),
        };
        let t = a
            .rotate_left(5)
            .wrapping_add(f)
            .wrapping_add(e)
            .wrapping_add(k)
            .wrapping_add(word);
        e = d;
        d = c;
        c = b.rotate_left(30);
        b = a;
        a = t;
    }
    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::{
        CartridgeVerdict, KnownImageFingerprint, Sha1Digest, Sha1Hasher, assess_platinum_image,
    };
    use crate::{NDS_HEADER_LENGTH, crc16_nintendo_ds};

    fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn synthetic_rom(code: &[u8; 4]) -> Vec<u8> {
        let mut image = vec![0_u8; 0x400];
        image[..10].copy_from_slice(b"POKEMON PL");
        image[0x0C..0x10].copy_from_slice(code);
        image[0x10..0x12].copy_from_slice(b"01");
        image[0x14] = 10;
        image[0x1E] = 1;
        write_u32(&mut image, 0x20, 0x160);
        write_u32(&mut image, 0x24, 0x0200_0000);
        write_u32(&mut image, 0x28, 0x0200_0000);
        write_u32(&mut image, 0x2C, 0x20);
        write_u32(&mut image, 0x30, 0x180);
        write_u32(&mut image, 0x34, 0x0238_0000);
        write_u32(&mut image, 0x38, 0x0238_0000);
        write_u32(&mut image, 0x3C, 0x20);
        write_u32(&mut image, 0x40, 0x200);
        write_u32(&mut image, 0x44, 0x10);
        write_u32(&mut image, 0x48, 0x210);
        write_u32(&mut image, 0x4C, 8);
        write_u32(&mut image, 0x80, 0x400);
        let crc = crc16_nintendo_ds(&image[..0x15E]);
        image[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
        image
    }

    fn digest(bytes: &[u8]) -> Sha1Digest {
        let mut sha = Sha1Hasher::new();
        sha.update(bytes);
        sha.finish()
    }

    #[test]
    fn sha1_digest_hex_codec_is_strict_and_case_insensitive() {
        let expected = "a9993e364706816aba3e25717850c26c9cd0d89d";
        assert_eq!(Sha1Digest::from_hex(expected), Some(digest(b"abc")));
        assert_eq!(
            Sha1Digest::from_hex(&expected.to_ascii_uppercase()),
            Some(digest(b"abc"))
        );
        assert_eq!(Sha1Digest::from_hex("abc"), None);
        assert_eq!(
            Sha1Digest::from_hex("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"),
            None
        );
    }

    #[test]
    fn sha1_matches_standard_test_vectors() {
        assert_eq!(
            digest(b"").to_hex(),
            "da39a3ee5e6b4b0d3255bfef95601890afd80709"
        );
        assert_eq!(
            digest(b"abc").to_hex(),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
    }

    #[test]
    fn sha1_matches_standard_multiblock_test_vector() {
        let input = vec![b'a'; 1_000_000];
        assert_eq!(
            digest(&input).to_hex(),
            "34aa973cd4c4daa4f61eeb2bdbad27316534016f"
        );
    }

    #[test]
    fn recognizes_a_known_fingerprint_for_the_exact_revision() {
        let image = synthetic_rom(b"CPUE");
        let known = KnownImageFingerprint::new(*b"CPUE", 1, digest(&image));
        let mut reader = Cursor::new(image);
        let result = assess_platinum_image(&mut reader, &[known]).expect("avaliação");
        assert_eq!(result.verdict(), CartridgeVerdict::Verified);
        assert_eq!(result.identity().map(|id| id.revision), Some(1));
    }

    #[test]
    fn leaves_valid_uncatalogued_images_unverified() {
        let mut reader = Cursor::new(synthetic_rom(b"CPUE"));
        let result = assess_platinum_image(&mut reader, &[]).expect("avaliação");
        assert_eq!(result.verdict(), CartridgeVerdict::ModifiedOrUnknown);
        assert!(result.digest().is_some());
        assert!(result.problem().is_none());
    }

    #[test]
    fn distinguishes_unsupported_from_damaged_images() {
        let mut reader = Cursor::new(synthetic_rom(b"ABCD"));
        let result = assess_platinum_image(&mut reader, &[]).expect("avaliação");
        assert_eq!(result.verdict(), CartridgeVerdict::Unsupported);
    }

    #[test]
    fn rejects_corrupted_headers_and_truncated_images() {
        let mut corrupted = synthetic_rom(b"CPUE");
        corrupted[0x30] ^= 0x40;
        let mut reader = Cursor::new(corrupted);
        assert_eq!(
            assess_platinum_image(&mut reader, &[])
                .expect("avaliação")
                .verdict(),
            CartridgeVerdict::Damaged
        );

        let mut truncated = synthetic_rom(b"CPUE");
        truncated.truncate(0x300);
        let mut reader = Cursor::new(truncated);
        assert_eq!(
            assess_platinum_image(&mut reader, &[])
                .expect("avaliação")
                .verdict(),
            CartridgeVerdict::Damaged
        );
    }

    #[test]
    fn preserves_the_original_reader_position() {
        let mut reader = Cursor::new(synthetic_rom(b"CPUE"));
        reader.set_position(0x123);
        let _ = assess_platinum_image(&mut reader, &[]).expect("avaliação");
        assert_eq!(reader.position(), 0x123);
    }

    #[test]
    fn a_fingerprint_for_another_revision_does_not_match() {
        let image = synthetic_rom(b"CPUE");
        let known = KnownImageFingerprint::new(*b"CPUE", 0, digest(&image));
        let mut reader = Cursor::new(image);
        let result = assess_platinum_image(&mut reader, &[known]).expect("avaliação");
        assert_eq!(result.verdict(), CartridgeVerdict::ModifiedOrUnknown);
    }

    #[test]
    fn reports_short_headers_as_damaged() {
        let mut reader = Cursor::new(vec![0_u8; NDS_HEADER_LENGTH - 1]);
        let result = assess_platinum_image(&mut reader, &[]).expect("avaliação");
        assert_eq!(result.verdict(), CartridgeVerdict::Damaged);
    }
}
