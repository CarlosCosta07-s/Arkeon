//! Acumulador racional de samples de áudio por VBlank do Nintendo DS.
//!
//! O mixer Platinum/Eidos usa 32.768 Hz. Um frame DS consome exatamente
//! 560.190 ciclos de um clock de 33.513.982 Hz, então a quantidade média de
//! samples por VBlank não é inteira. Este acumulador distribui blocos de 547
//! e 548 frames sem deixar deriva entre áudio e vídeo.

/// Taxa nominal do mixer de áudio DS/Platinum.
pub const PLATINUM_AUDIO_SAMPLE_RATE_HZ: u32 = 32_768;

/// Ciclos do clock do sistema por frame DS.
pub const PLATINUM_CLOCKS_PER_VBLANK: u64 = 560_190;

/// Frequência do clock do sistema DS.
pub const PLATINUM_SYSTEM_CLOCK_HZ: u64 = 33_513_982;

/// Acumulador que calcula o tamanho exato do bloco PCM correspondente a cada VBlank.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlatinumAudioFrameClock {
    frame_count: u64,
    rendered_sample_frames: u64,
    sample_remainder: u64,
}

impl PlatinumAudioFrameClock {
    /// Cria um acumulador no início de uma sessão de vídeo/áudio.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            frame_count: 0,
            rendered_sample_frames: 0,
            sample_remainder: 0,
        }
    }

    /// Avança um VBlank e retorna quantos frames estéreo devem ser produzidos.
    ///
    /// A soma usa a fração exata
    /// `sample_rate * clocks_per_vblank / system_clock_hz`; o resto é carregado
    /// para o próximo VBlank em vez de arredondar cada quadro isoladamente.
    pub fn advance_vblank(&mut self) -> usize {
        let numerator = u64::from(PLATINUM_AUDIO_SAMPLE_RATE_HZ)
            * PLATINUM_CLOCKS_PER_VBLANK;
        let accumulated = self.sample_remainder + numerator;
        let frames = accumulated / PLATINUM_SYSTEM_CLOCK_HZ;
        self.sample_remainder = accumulated % PLATINUM_SYSTEM_CLOCK_HZ;
        self.frame_count = self.frame_count.saturating_add(1);
        self.rendered_sample_frames = self.rendered_sample_frames.saturating_add(frames);
        usize::try_from(frames).expect("um VBlank DS sempre cabe em usize")
    }

    /// Quantidade de VBlanks processados pelo acumulador.
    #[must_use]
    pub const fn frame_count(&self) -> u64 {
        self.frame_count
    }

    /// Quantidade cumulativa de frames PCM estéreo atribuídos aos VBlanks.
    #[must_use]
    pub const fn rendered_sample_frames(&self) -> u64 {
        self.rendered_sample_frames
    }

    /// Resto racional mantido para o próximo VBlank.
    #[must_use]
    pub const fn sample_remainder(&self) -> u64 {
        self.sample_remainder
    }
}

impl Default for PlatinumAudioFrameClock {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PLATINUM_AUDIO_SAMPLE_RATE_HZ, PLATINUM_CLOCKS_PER_VBLANK,
        PLATINUM_SYSTEM_CLOCK_HZ, PlatinumAudioFrameClock,
    };

    #[test]
    fn distributes_only_547_or_548_samples_per_vblank() {
        let mut clock = PlatinumAudioFrameClock::new();
        let mut saw_547 = false;
        let mut saw_548 = false;

        for _ in 0..1_000 {
            match clock.advance_vblank() {
                547 => saw_547 = true,
                548 => saw_548 = true,
                other => panic!("bloco PCM inesperado por VBlank: {other}"),
            }
        }

        assert!(saw_547);
        assert!(saw_548);
        assert_eq!(clock.frame_count(), 1_000);
    }

    #[test]
    fn sixty_vblanks_produce_the_exact_rational_sample_count() {
        let mut clock = PlatinumAudioFrameClock::new();
        for _ in 0..60 {
            clock.advance_vblank();
        }

        let expected = u64::from(PLATINUM_AUDIO_SAMPLE_RATE_HZ)
            * 60
            * PLATINUM_CLOCKS_PER_VBLANK
            / PLATINUM_SYSTEM_CLOCK_HZ;
        assert_eq!(clock.rendered_sample_frames(), expected);
        assert_eq!(expected, 32_863);
    }

    #[test]
    fn one_hour_of_frames_has_no_per_vblank_rounding_drift() {
        let frame_count = 3_600_u64 * PLATINUM_SYSTEM_CLOCK_HZ
            / PLATINUM_CLOCKS_PER_VBLANK;
        let mut clock = PlatinumAudioFrameClock::new();

        for _ in 0..frame_count {
            clock.advance_vblank();
        }

        let expected = u64::from(PLATINUM_AUDIO_SAMPLE_RATE_HZ)
            * frame_count
            * PLATINUM_CLOCKS_PER_VBLANK
            / PLATINUM_SYSTEM_CLOCK_HZ;
        assert_eq!(clock.frame_count(), frame_count);
        assert_eq!(clock.rendered_sample_frames(), expected);
        assert!(clock.sample_remainder() < PLATINUM_SYSTEM_CLOCK_HZ);
    }
}
