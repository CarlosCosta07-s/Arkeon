//! Estado de inicialização do subsistema Nitro VAlarm ARM9.
//!
//! Este módulo cobre o prefixo de OS_InitVAlarm: fila vazia, contador de
//! frames zerado e último VCount inicializado em zero. O agendador de alarmes
//! por scanline é um serviço separado e ainda depende de eventos VCount reais.

/// Snapshot do estado inicial do subsistema VAlarm.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct VAlarmInitState {
    available: bool,
    frame_count: i32,
    previous_v_count: i32,
}

impl VAlarmInitState {
    /// Cria o subsistema indisponível e sem frames observados.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            available: false,
            frame_count: 0,
            previous_v_count: 0,
        }
    }

    /// Executa a inicialização Nitro uma única vez.
    ///
    /// Retorna true somente na primeira chamada; chamadas seguintes são no-op.
    pub fn initialize_once(&mut self) -> bool {
        if self.available {
            return false;
        }

        self.available = true;
        self.frame_count = 0;
        self.previous_v_count = 0;
        true
    }

    /// Indica se OS_InitVAlarm já foi executado para esta sessão.
    #[must_use]
    pub const fn is_available(&self) -> bool {
        self.available
    }

    /// Retorna o contador de frames VAlarm mantido pelo serviço.
    #[must_use]
    pub const fn frame_count(&self) -> i32 {
        self.frame_count
    }

    /// Retorna o último VCount observado.
    #[must_use]
    pub const fn previous_v_count(&self) -> i32 {
        self.previous_v_count
    }

    /// Publica o novo estado de scanline/frame observado pelo host.
    ///
    /// O loop de apresentação deverá chamar este método somente quando a
    /// plataforma disponibilizar eventos VCount reais.
    pub fn publish_v_count(&mut self, frame_count: i32, v_count: i32) {
        self.frame_count = frame_count;
        self.previous_v_count = v_count;
    }
}

#[cfg(test)]
mod tests {
    use super::VAlarmInitState;

    #[test]
    fn initialize_once_resets_counters_and_is_idempotent() {
        let mut state = VAlarmInitState::new();
        assert!(!state.is_available());
        assert!(state.initialize_once());
        assert!(state.is_available());
        assert_eq!(state.frame_count(), 0);
        assert_eq!(state.previous_v_count(), 0);

        state.publish_v_count(4, 126);
        assert!(!state.initialize_once());
        assert_eq!(state.frame_count(), 4);
        assert_eq!(state.previous_v_count(), 126);
    }
}
