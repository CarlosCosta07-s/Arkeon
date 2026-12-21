//! Mapeamento seguro entre endereços virtuais guest de 32 bits e backing host.
//!
//! O mapa trabalha somente com fatias emprestadas e offsets validados. Ele não
//! converte endereços guest em ponteiros host nem permite acesso que atravesse
//! regiões registradas. O proprietário do backing continua responsável pelo
//! ciclo de vida e pela sincronização da memória.
//!
//! Esta camada é a base para a futura borda C de FSArchive/FSFile. A sessão
//! também despacha o registrador IPCSYNC de 16 bits para o periférico host
//! compartilhado entre ARM9 e ARM7; isso ainda não conecta loads/stores C do
//! jogo nem configura automaticamente as demais regiões e registradores Nitro.

use arkeon_ds_services::geometry_fifo::{
    DsGeometryFifo, DsGeometryFifoEntry, DsGeometryFifoError, GX_3D_CONTROL_REGISTERS_BYTES,
    GX_COMMAND_PORTS_ADDRESS_BASE, GX_COMMAND_PORTS_ADDRESS_END, GX_GXFIFO_ADDRESS_BASE,
    GX_GXFIFO_ADDRESS_END, GX_POSITION_TEST_RESULT_ADDRESS, GX_STATUS_ADDRESS,
    GX_VECTOR_TEST_RESULT_ADDRESS,
};

use arkeon_ds_services::{
    DsDisplayMemory, DsDisplayMemorySnapshot, DsDisplayTimingError, DsDisplayTimingEvents,
    DsDmaRegisterFile, DsInputDevice, DsInputError, DsInputSnapshot, DsInputState, DsSharedWram,
    DsTouchCalibration, DsTouchPoint, DsVramExclusiveLocks, DsVramMemory, DsVramMemorySnapshot,
    DsVramView, HW_BUTTON_XY_BUFFER_ADDRESS, HW_KEYINPUT_REGISTER_ADDRESS,
    HW_LOCK_ID_FLAG_MAIN_ADDRESS, HW_MAIN_MEM_SYSTEM_ADDRESS, HW_PXI_HANDLE_CHECKER_MAIN_ADDRESS,
    HW_PXI_HANDLE_CHECKER_SUB_ADDRESS, HW_SHARED_LOCK_BUFFER_END, HostRtcClock,
    MI_EXMEMCNT_GUEST_ADDRESS, MiExMemcntRegister, MiProcessor, OS_SYSTEM_WORK_SIZE,
    OsInitLockPairError, OsInitLockPairReport, OsPxiEndpoint, OsSystemWork, OsThreadHostRuntime,
    OsThreadSchedulerError, PLATINUM_ARM9_MAIN_RAM_BASE, PLATINUM_ARM9_MAIN_RAM_END,
    PXI_FIFO_DEPTH, PXI_INTF_GUEST_ADDRESS, PXI_IPCFIFOCNT_GUEST_ADDRESS, PXI_MAX_FIFO_TAGS,
    PXI_RECV_FIFO_GUEST_ADDRESS, PXI_SEND_FIFO_GUEST_ADDRESS, PmArm7Device, PmArm7Response,
    PxiArm7StartupPeer, PxiCReceiveCallback, PxiCallbackEntry, PxiCallbackTable,
    PxiDispatchOutcome, PxiIpcSyncLink, PxiMessage, PxiMessageError, PxiProcessor,
    PxiReceiveCallback, PxiTransport, PxiTransportError, RTC_PXI_FIFO_TAG,
    RTC_PXI_RESULT_FATAL_ERROR, RtcArm7Device, SHARED_WRAM_GUEST_BASE, SHARED_WRAM_WINDOW_BYTES,
    SharedMemoryBacking, TouchPanelArm7Device, VAlarmInitState, VRAM_CONTROL_REGISTER_BYTES,
    VRAM_CPU_ADDRESS_BASE, VRAM_CPU_WINDOW_BYTES, VRAMCNT_REGISTER_BASE,
    run_host_os_init_lock_peer_pair,
};
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

use crate::guest_memory_storage::GuestMemoryStorage;
use arkeon_ds_services::os_thread::{OsThreadBindingGuard, OsThreadId, OsThreadQueueId};

const GUEST_ADDRESS_SPACE_END: u64 = 1_u64 << 32;

fn mi_processor(domain: GuestMemoryDomain) -> MiProcessor {
    match domain {
        GuestMemoryDomain::Arm9 => MiProcessor::Arm9,
        GuestMemoryDomain::Arm7 => MiProcessor::Arm7,
    }
}

fn pxi_processor(domain: GuestMemoryDomain) -> PxiProcessor {
    match domain {
        GuestMemoryDomain::Arm9 => PxiProcessor::Arm9,
        GuestMemoryDomain::Arm7 => PxiProcessor::Arm7,
    }
}

fn pxi_callback_index(domain: GuestMemoryDomain) -> usize {
    match domain {
        GuestMemoryDomain::Arm9 => 0,
        GuestMemoryDomain::Arm7 => 1,
    }
}

fn pxi_system_work_endpoint(domain: GuestMemoryDomain) -> OsPxiEndpoint {
    match domain {
        GuestMemoryDomain::Arm9 => OsPxiEndpoint::Arm9,
        GuestMemoryDomain::Arm7 => OsPxiEndpoint::Arm7,
    }
}

/// Handle clonável do dispositivo de entrada de uma sessão guest.
///
/// O estado e a calibração ficam na GuestMemorySession; o GameRuntime recebe
/// apenas este handle compartilhado para publicar os sinais no limite de frame.
#[derive(Clone, Debug)]
pub struct DsInputService {
    device: Arc<Mutex<DsInputDevice>>,
}

impl DsInputService {
    /// Atualiza o estado host pendente; ele será visível na próxima publicação.
    pub fn set_state(&self, state: DsInputState) -> Result<(), DsInputError> {
        self.device
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .set_state(state)
    }

    /// Atualiza somente a posição do stylus, preservando botões e tampa.
    pub fn set_touch_point(&self, point: Option<DsTouchPoint>) -> Result<(), DsInputError> {
        self.device
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .set_touch_point(point)
    }

    /// Atualiza a calibração usada pelas próximas amostras do stylus.
    pub fn set_calibration(&self, calibration: DsTouchCalibration) -> Result<(), DsInputError> {
        self.device
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .set_calibration(calibration)
    }

    /// Publica a entrada com o número de frame do GameRuntime.
    pub fn publish_frame(&self, frame_number: u64) -> DsInputSnapshot {
        self.device
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .publish_frame_at(frame_number)
    }

    /// Estado de entrada host pendente, antes da próxima publicação.
    #[must_use]
    pub fn pending_state(&self) -> DsInputState {
        self.device
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pending_state()
    }

    /// Snapshot dos sinais atualmente visíveis para o jogo.
    #[must_use]
    pub fn snapshot(&self) -> DsInputSnapshot {
        self.device
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .snapshot()
    }
}

/// Resultado da amostragem automática do Touch Panel em um frame.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TouchPanelFrameReport {
    /// Quantidade de conversões ADC realizadas pelo dispositivo ARM7.
    pub samples: usize,
    /// Notificações PXI aceitas pela FIFO ARM7→ARM9.
    pub notifications_queued: usize,
    /// Notificações descartadas por indisponibilidade ou FIFO cheia.
    pub notifications_dropped: usize,
}

/// Handle clonável do serviço PXI pertencente a uma sessão guest.
///
/// Ele compartilha somente o transporte FIFO e as tabelas de callbacks. Isso
/// permite ao GameRuntime manter o serviço vivo no ponto IRQ18 sem ponteiros
/// crus ou dependência do tempo de vida da struct GuestMemorySession.
#[derive(Clone)]
pub struct PxiReceiveService {
    transport: Arc<Mutex<PxiTransport>>,
    callbacks: Arc<Mutex<[PxiCallbackTable; 2]>>,
    system_work: Arc<OsSystemWork>,
    ipc_sync: PxiIpcSyncLink,
    initialized: Arc<Mutex<[bool; 2]>>,
    rtc_device: Arc<Mutex<Option<RtcArm7Device>>>,
    pm_device: Arc<Mutex<PmArm7Device>>,
    touch_panel_device: Arc<Mutex<TouchPanelArm7Device>>,
    input_device: Arc<Mutex<DsInputDevice>>,
}

impl fmt::Debug for PxiReceiveService {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PxiReceiveService")
            .finish_non_exhaustive()
    }
}

impl PxiReceiveService {
    /// Configura o relógio civil do responder RTC ARM7 antes de PXI_InitFifo.
    /// O offset UTC local deve ser informado pelo adaptador da plataforma.
    pub fn configure_rtc_clock(&self, clock: HostRtcClock) {
        let mut rtc_device = self
            .rtc_device
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match rtc_device.as_mut() {
            Some(device) => device.set_clock(clock),
            None => *rtc_device = Some(RtcArm7Device::new(clock)),
        }
    }

    /// Informa se o responder RTC está configurado para esta sessão.
    #[must_use]
    pub fn has_rtc_device(&self) -> bool {
        self.rtc_device
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }

    /// Executa um comando RTC no dispositivo ARM7 quando configurado.
    pub fn process_rtc_command(&self, command: u8) -> Option<u8> {
        let mut device = self
            .rtc_device
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        device
            .as_mut()
            .map(|rtc| rtc.process_command(command, &self.system_work))
    }

    /// Lê os registradores RTC compartilhados atualizados pelo responder ARM7.
    pub fn read_rtc_register_bytes(&self, offset: usize, destination: &mut [u8]) -> bool {
        self.system_work
            .read_rtc_register_bytes(offset, destination)
    }

    /// Processa uma palavra do protocolo PXI do Touch Panel usando a entrada desta sessão.
    pub fn process_touch_panel_word(&self, data: u32) -> Option<u32> {
        let mut touch_panel = self
            .touch_panel_device
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut input = self
            .input_device
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        touch_panel.process_word(data, &mut input)
    }

    /// Avança a amostragem automática do Touch Panel e notifica o ARM9 por PXI.
    ///
    /// Cada identificador de frame é processado no máximo uma vez pelo dispositivo.
    /// As conversões ADC acontecem mesmo quando a FIFO ARM9 está cheia; somente
    /// as notificações que não puderem ser enfileiradas são contabilizadas como
    /// descartadas. O método não executa callbacks ARM9: a entrega permanece no
    /// dispatcher IRQ18 do runtime.
    pub fn advance_touch_panel_frame(&self, frame_number: u64) -> TouchPanelFrameReport {
        let notifications = {
            let mut touch_panel = self
                .touch_panel_device
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut input = self
                .input_device
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            touch_panel.advance_frame(frame_number, &mut input)
        };

        let mut report = TouchPanelFrameReport {
            samples: notifications.len(),
            ..TouchPanelFrameReport::default()
        };
        for data in notifications {
            let Ok(message) =
                PxiMessage::new(arkeon_ds_services::TOUCH_PANEL_PXI_FIFO_TAG, data, false)
            else {
                report.notifications_dropped += 1;
                continue;
            };

            if self.send_word(GuestMemoryDomain::Arm7, message).is_ok() {
                report.notifications_queued += 1;
            } else {
                report.notifications_dropped += 1;
            }
        }
        report
    }

    /// Consome uma palavra do protocolo de pacotes PM e devolve as respostas concluídas.
    pub fn process_pm_word(&self, data: u32) -> PmArm7Response {
        self.pm_device
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .process_word(data)
    }

    /// Inicializa uma das vistas IPC FIFO segundo o estado one-shot do NitroSDK.
    ///
    /// Cada endpoint limpa apenas sua própria tabela de callbacks/checker,
    /// ativa FIFO + receive IRQ e limpa sua fila de envio. A inicialização é
    /// serializada com o registro de callbacks para evitar uma corrida parcial.
    /// Retorna false quando o endpoint já havia sido inicializado.
    pub fn initialize_endpoint(&self, domain: GuestMemoryDomain) -> bool {
        let index = pxi_callback_index(domain);
        let mut initialized = self
            .initialized
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if initialized[index] {
            return false;
        }

        {
            let mut callbacks = self
                .callbacks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            callbacks[index] = PxiCallbackTable::default();
        }
        self.system_work
            .set_pxi_callback_checker(pxi_system_work_endpoint(domain), 0);

        self.transport
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .initialize_for(pxi_processor(domain));

        initialized[index] = true;
        true
    }

    /// Informa se o endpoint PXI do processador já passou pela inicialização one-shot.
    #[must_use]
    pub fn is_endpoint_initialized(&self, domain: GuestMemoryDomain) -> bool {
        self.initialized
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)[pxi_callback_index(domain)]
    }

    /// Devolve o link IPCSYNC desta sessão para a preparação do peer ARM7 host.
    #[must_use]
    pub fn ipc_sync_link(&self) -> PxiIpcSyncLink {
        self.ipc_sync.clone()
    }

    /// Reconhece um erro sticky no endpoint antes da seção crítica de envio Nitro.
    pub fn acknowledge_send_error(&self, domain: GuestMemoryDomain) -> bool {
        let mut transport = self
            .transport
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let processor = pxi_processor(domain);
        if transport.status_for(processor).error {
            transport.acknowledge_error_for(processor);
            true
        } else {
            false
        }
    }

    /// Envia uma palavra pelo endpoint vinculado, usando o contrato não bloqueante do NitroSDK.
    pub fn send_word(
        &self,
        domain: GuestMemoryDomain,
        message: PxiMessage,
    ) -> Result<(), PxiTransportError> {
        let result = {
            let mut transport = self
                .transport
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match domain {
                GuestMemoryDomain::Arm9 => transport.try_send_from_arm9(message),
                GuestMemoryDomain::Arm7 => transport.try_send_from_arm7(message),
            }
        };

        // ARM7 envia para a FIFO de recepção ARM9. A IRQ só é solicitada
        // após a palavra entrar na fila e quando o endpoint ARM9 pediu IRQ.
        if result.is_ok() && domain == GuestMemoryDomain::Arm7 {
            let should_raise = self
                .transport
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .receive_irq_requested_for(PxiProcessor::Arm9);
            if should_raise {
                super::os_irq_ffi::raise_host_irq_request(arkeon_ds_services::IrqMask::new(
                    super::os_irq_ffi::OS_IE_FIFO_RECV,
                ));
            }
        }
        result
    }

    /// Registra ou remove um callback e publica o bit Nitro em OSSystemWork.
    ///
    /// O checker pertence ao bloco compartilhado da sessão, enquanto a tabela
    /// de function pointers permanece no serviço host. A validação da tag é
    /// feita antes de qualquer deslocamento de bits.
    pub fn set_callback(
        &self,
        domain: GuestMemoryDomain,
        tag: u8,
        callback: Option<PxiReceiveCallback>,
    ) -> Result<(), PxiMessageError> {
        let _initialized = self
            .initialized
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let index = pxi_callback_index(domain);
        let mut callbacks = self
            .callbacks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        callbacks[index].set(tag, callback)?;

        let endpoint = pxi_system_work_endpoint(domain);
        let bit = 1_u32 << tag;
        let current = self.system_work.pxi_callback_checker(endpoint);
        let next = if callback.is_some() {
            current | bit
        } else {
            current & !bit
        };
        self.system_work.set_pxi_callback_checker(endpoint, next);
        Ok(())
    }

    /// Registra callback com a convenção C exata de PXIFifoCallback do NitroSDK.
    pub fn set_c_callback(
        &self,
        domain: GuestMemoryDomain,
        tag: u8,
        callback: Option<PxiCReceiveCallback>,
    ) -> Result<(), PxiMessageError> {
        let _initialized = self
            .initialized
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let index = pxi_callback_index(domain);
        let mut callbacks = self
            .callbacks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        callbacks[index].set_c(tag, callback)?;
        let endpoint = pxi_system_work_endpoint(domain);
        let bit = 1_u32 << tag;
        let current = self.system_work.pxi_callback_checker(endpoint);
        let next = if callback.is_some() {
            current | bit
        } else {
            current & !bit
        };
        self.system_work.set_pxi_callback_checker(endpoint, next);
        Ok(())
    }

    /// Consulta o bit publicado em OSSystemWork, conforme PXI_IsCallbackReady.
    pub fn is_callback_ready(
        &self,
        domain: GuestMemoryDomain,
        tag: u8,
    ) -> Result<bool, PxiMessageError> {
        if tag >= PXI_MAX_FIFO_TAGS {
            return Err(PxiMessageError::InvalidTag(tag));
        }
        let mask = self
            .system_work
            .pxi_callback_checker(pxi_system_work_endpoint(domain));
        Ok((mask & (1_u32 << tag)) != 0)
    }

    /// Retorna a máscara completa publicada para o processador indicado.
    #[must_use]
    pub fn callback_ready_mask(&self, domain: GuestMemoryDomain) -> u32 {
        self.system_work
            .pxi_callback_checker(pxi_system_work_endpoint(domain))
    }

    /// Processa uma palavra da FIFO de recepção do endpoint indicado.
    pub fn dispatch_one(
        &self,
        domain: GuestMemoryDomain,
    ) -> Result<PxiDispatchOutcome, GuestMemoryError> {
        dispatch_one_pxi_message(
            &self.transport,
            &self.callbacks,
            domain,
            &self.rtc_device,
            &self.system_work,
        )
    }

    /// Drena no máximo os 16 slots físicos da FIFO de recepção.
    pub fn dispatch_pending(
        &self,
        domain: GuestMemoryDomain,
    ) -> Result<Vec<PxiDispatchOutcome>, GuestMemoryError> {
        let mut outcomes = Vec::new();
        outcomes
            .try_reserve_exact(PXI_FIFO_DEPTH)
            .map_err(|_| GuestMemoryError::AllocationFailed)?;

        while outcomes.len() < PXI_FIFO_DEPTH {
            match self.dispatch_one(domain) {
                Ok(outcome) => outcomes.push(outcome),
                Err(GuestMemoryError::PxiTransport(PxiTransportError::Empty)) => break,
                // A sticky ERR acknowledgement is not a received FIFO word:
                // retry without consuming one of the 16 message slots.
                Err(GuestMemoryError::PxiTransport(PxiTransportError::StickyError)) => continue,
                Err(error) => return Err(error),
            }
        }

        Ok(outcomes)
    }
}

/// Implementa a regra Nitro por mensagem sem executar callback sob lock.
///
/// A remoção da mensagem, a consulta da tabela e o enfileiramento da resposta
/// ocorrem em seções críticas distintas. O function pointer é copiado e ambos
/// os Mutex são liberados antes da chamada externa.
fn dispatch_one_pxi_message(
    transport: &Mutex<PxiTransport>,
    callbacks: &Mutex<[PxiCallbackTable; 2]>,
    domain: GuestMemoryDomain,
    rtc_device: &Mutex<Option<RtcArm7Device>>,
    system_work: &OsSystemWork,
) -> Result<PxiDispatchOutcome, GuestMemoryError> {
    let message = {
        let mut transport = transport
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match domain {
            GuestMemoryDomain::Arm9 => transport.receive_for_arm9(),
            GuestMemoryDomain::Arm7 => transport.receive_for_arm7(),
        }
        .map_err(GuestMemoryError::PxiTransport)?
    };

    if message.tag() == 0 {
        return Ok(PxiDispatchOutcome::IgnoredReservedTag);
    }

    if domain == GuestMemoryDomain::Arm7 && message.tag() == RTC_PXI_FIFO_TAG {
        if message.is_error() {
            return Ok(PxiDispatchOutcome::IgnoredErrorWithoutCallback { tag: message.tag() });
        }

        // O protocolo RTC usa o comando nos bits 8–14 do payload PXI.
        let command = ((message.data() & 0x7F00) >> 8) as u8;
        let result = rtc_device
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_mut()
            .map_or(RTC_PXI_RESULT_FATAL_ERROR, |rtc| {
                rtc.process_command(command, system_work)
            });
        let response_data = (u32::from(command) << 8) | u32::from(result);
        let response = PxiMessage::new(RTC_PXI_FIFO_TAG, response_data, false)
            .expect("comando RTC cabe no payload PXI de 26 bits");

        {
            let mut transport = transport
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            transport
                .try_send_from_arm7(response)
                .map_err(GuestMemoryError::PxiTransport)?;

            if transport.receive_irq_requested_for(PxiProcessor::Arm9) {
                super::os_irq_ffi::raise_host_irq_request(arkeon_ds_services::IrqMask::new(
                    super::os_irq_ffi::OS_IE_FIFO_RECV,
                ));
            }
        }

        return Ok(PxiDispatchOutcome::RtcCommandProcessed {
            tag: RTC_PXI_FIFO_TAG,
            command,
            result,
        });
    }

    let callback = {
        let callbacks = callbacks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        callbacks[pxi_callback_index(domain)]
            .callback_entry_for(message.tag())
            .expect("tag obtida de uma palavra PXI válida")
    };

    if let Some(callback) = callback {
        match callback {
            PxiCallbackEntry::Rust(callback) => {
                callback(message.tag(), message.data(), message.is_error())
            }
            PxiCallbackEntry::C(callback) => callback(
                core::ffi::c_int::from(message.tag()),
                message.data(),
                if message.is_error() { 1 } else { 0 },
            ),
        }
        return Ok(PxiDispatchOutcome::CallbackInvoked { tag: message.tag() });
    }

    if message.is_error() {
        return Ok(PxiDispatchOutcome::IgnoredErrorWithoutCallback { tag: message.tag() });
    }

    let error_response = PxiMessage::new(message.tag(), message.data(), true)
        .expect("tag e payload vieram de uma mensagem PXI de 32 bits");
    {
        let mut transport = transport
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match domain {
            GuestMemoryDomain::Arm9 => transport.send_from_arm9(error_response),
            GuestMemoryDomain::Arm7 => transport.send_from_arm7(error_response),
        }
        .map_err(GuestMemoryError::PxiTransport)?;

        if domain == GuestMemoryDomain::Arm7
            && transport.receive_irq_requested_for(PxiProcessor::Arm9)
        {
            super::os_irq_ffi::raise_host_irq_request(arkeon_ds_services::IrqMask::new(
                super::os_irq_ffi::OS_IE_FIFO_RECV,
            ));
        }
    }

    Ok(PxiDispatchOutcome::ErrorResponseQueued { tag: message.tag() })
}

/// Endereço virtual no espaço de 32 bits do Nintendo DS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GuestAddress(u32);

impl GuestAddress {
    /// Cria um endereço guest sem presumir que ele esteja mapeado.
    #[must_use]
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// Retorna o valor wire de 32 bits.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Intervalo guest semiaberto, com limite final em u64 para representar 2^32.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestAddressRange {
    start: GuestAddress,
    end_exclusive: u64,
}

impl GuestAddressRange {
    /// Cria um intervalo e rejeita qualquer extensão além do espaço guest.
    pub fn new(start: GuestAddress, length: usize) -> Result<Self, GuestMemoryError> {
        let length = u64::try_from(length).map_err(|_| GuestMemoryError::AddressRangeOverflow {
            start,
            length: u64::MAX,
        })?;
        let end_exclusive = u64::from(start.get())
            .checked_add(length)
            .filter(|end| *end <= GUEST_ADDRESS_SPACE_END)
            .ok_or(GuestMemoryError::AddressRangeOverflow { start, length })?;

        Ok(Self {
            start,
            end_exclusive,
        })
    }

    /// Endereço inicial incluído no intervalo.
    #[must_use]
    pub const fn start(self) -> GuestAddress {
        self.start
    }

    /// Endereço final excluído; pode ser exatamente 2^32.
    #[must_use]
    pub const fn end_exclusive(self) -> u64 {
        self.end_exclusive
    }

    /// Comprimento do intervalo em bytes.
    #[must_use]
    pub fn len(self) -> u64 {
        self.end_exclusive - u64::from(self.start.0)
    }

    /// Informa se o intervalo não contém bytes.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.end_exclusive == u64::from(self.start.0)
    }

    fn overlaps(self, other: Self) -> bool {
        u64::from(self.start.get()) < other.end_exclusive
            && u64::from(other.start.get()) < self.end_exclusive
    }

    fn contains(self, other: Self) -> bool {
        u64::from(other.start.get()) >= u64::from(self.start.get())
            && other.end_exclusive <= self.end_exclusive
    }
}

impl Display for GuestAddressRange {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "[{:#010x}, {:#x})",
            self.start.get(),
            self.end_exclusive
        )
    }
}

/// Identidade monotônica de uma região guest registrada no mapa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GuestMemoryRegionId(u64);

impl GuestMemoryRegionId {
    /// Número estável desta região enquanto ela estiver mapeada.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Espaço de endereços do processador que possui uma região guest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GuestMemoryDomain {
    /// Espaço de endereços do ARM9.
    Arm9,
    /// Espaço de endereços do ARM7.
    Arm7,
}

/// Erros de validação e acesso ao espaço de endereços guest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestMemoryError {
    /// Regiões de backing vazias não podem ser registradas.
    EmptyRegion,
    /// A resolução de ponteiro não aceita acessos de tamanho zero.
    EmptyPointerAccess,
    /// A exigência de alinhamento do ponteiro precisa ser uma potência de dois.
    InvalidPointerAlignment(usize),
    /// O endereço guest ou o backing host não satisfaz o alinhamento solicitado.
    UnalignedPointer {
        /// Endereço guest solicitado.
        address: GuestAddress,
        /// Alinhamento exigido pelo tipo acessado no host.
        alignment: usize,
    },
    /// O intervalo solicitado ultrapassa o espaço guest de 32 bits.
    AddressRangeOverflow {
        /// Início do intervalo solicitado.
        start: GuestAddress,
        /// Comprimento solicitado.
        length: u64,
    },
    /// O intervalo solicitado sobrepõe uma região já registrada.
    OverlappingRegions {
        /// Região já presente no mapa.
        existing: GuestAddressRange,
        /// Nova região solicitada.
        requested: GuestAddressRange,
    },
    /// Não foi possível reservar espaço para registrar a região ou seu backing.
    AllocationFailed,
    /// O lock do backing de memória compartilhado foi envenenado por panic.
    SharedBackingPoisoned,
    /// A região solicitada excede o limite por-região da sessão.
    RegionTooLarge {
        /// Quantidade de bytes solicitada.
        requested: usize,
        /// Limite máximo para uma única região.
        maximum: usize,
    },
    /// A sessão não possui capacidade livre suficiente.
    SessionCapacityExceeded {
        /// Quantidade de bytes da nova região.
        requested: usize,
        /// Quantidade de bytes já alocada.
        allocated: usize,
        /// Capacidade total da sessão.
        maximum: usize,
    },
    /// O identificador de região não existe nesta memória.
    UnknownRegionId {
        /// Identificador que não foi encontrado.
        region_id: u64,
    },
    /// A região existe, mas seu backing não pertence ao mapa.
    RegionNotOwned {
        /// Identificador da região com backing emprestado.
        region_id: u64,
    },
    /// O identificador monotônico de regiões se esgotou.
    RegionIdExhausted,
    /// O endereço/intervalo não pertence a nenhuma região mapeada.
    UnmappedRange {
        /// Início do acesso.
        start: GuestAddress,
        /// Comprimento do acesso.
        length: u64,
    },
    /// O ponteiro host não corresponde a um intervalo válido em uma região guest.
    UnmappedHostPointer {
        /// Endereço numérico do ponteiro no processo host.
        pointer: usize,
        /// Tamanho do acesso que precisa caber no backing.
        access_size: usize,
    },
    /// O acesso começa ou termina fora dos limites de uma única região.
    CrossesRegionBoundary {
        /// Início do acesso.
        start: GuestAddress,
        /// Comprimento do acesso.
        length: u64,
    },
    /// O acesso toca um registrador MMIO conhecido, mas não usa sua largura/endereço exatos.
    UnsupportedMmioAccess {
        /// Início do acesso.
        address: GuestAddress,
        /// Comprimento solicitado.
        length: u64,
    },
    /// O acesso à FIFO GX encontrou o estado indicado pela Geometry Engine.
    GeometryFifo(DsGeometryFifoError),
    /// O acesso ao transporte FIFO PXI encontrou o estado indicado pelo NitroSDK.
    PxiTransport(PxiTransportError),
}

impl Display for GuestMemoryError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyRegion => formatter.write_str("região guest vazia não pode ser mapeada"),
            Self::EmptyPointerAccess => {
                formatter.write_str("resolução de ponteiro guest exige tamanho maior que zero")
            }
            Self::InvalidPointerAlignment(alignment) => {
                write!(formatter, "alinhamento de ponteiro inválido: {alignment}")
            }
            Self::UnalignedPointer { address, alignment } => write!(
                formatter,
                "ponteiro guest {:#010x} não satisfaz alinhamento host de {alignment} bytes",
                address.get()
            ),
            Self::AddressRangeOverflow { start, length } => write!(
                formatter,
                "intervalo guest iniciado em {:#010x} com {length} bytes excede 32 bits",
                start.get()
            ),
            Self::OverlappingRegions {
                existing,
                requested,
            } => write!(
                formatter,
                "região guest {requested} sobrepõe região já mapeada {existing}"
            ),
            Self::AllocationFailed => {
                formatter.write_str("não foi possível reservar memória guest")
            }
            Self::SharedBackingPoisoned => formatter
                .write_str("backing de memória guest compartilhado está bloqueado por panic"),
            Self::RegionTooLarge { requested, maximum } => write!(
                formatter,
                "região guest solicita {requested} bytes; limite por região {maximum}"
            ),
            Self::SessionCapacityExceeded {
                requested,
                allocated,
                maximum,
            } => write!(
                formatter,
                "sessão guest solicita mais {requested} bytes com {allocated}/{maximum} já alocados"
            ),
            Self::UnknownRegionId { region_id } => {
                write!(formatter, "ID de região guest desconhecido: {region_id}")
            }
            Self::RegionNotOwned { region_id } => write!(
                formatter,
                "região guest {region_id} não possui backing de propriedade do mapa"
            ),
            Self::RegionIdExhausted => {
                formatter.write_str("identificadores de regiões guest esgotados")
            }
            Self::UnmappedRange { start, length } => write!(
                formatter,
                "acesso guest não mapeado: {:#010x} ({length} bytes)",
                start.get()
            ),
            Self::UnmappedHostPointer {
                pointer,
                access_size,
            } => write!(
                formatter,
                "ponteiro host {pointer:#x} ({access_size} bytes) não pertence a uma região guest mapeada"
            ),
            Self::CrossesRegionBoundary { start, length } => write!(
                formatter,
                "acesso guest em {:#010x} ({length} bytes) cruza o limite de uma região",
                start.get()
            ),
            Self::UnsupportedMmioAccess { address, length } => write!(
                formatter,
                "acesso MMIO não suportado em {:#010x} ({length} bytes)",
                address.get()
            ),
            Self::GeometryFifo(error) => write!(formatter, "falha na Geometry FIFO: {error}"),
            Self::PxiTransport(error) => {
                write!(formatter, "falha no transporte PXI FIFO: {error}")
            }
        }
    }
}

impl Error for GuestMemoryError {}

enum GuestMemoryBacking<'a> {
    Borrowed(&'a mut [u8]),
    Owned(GuestMemoryStorage),
}

impl GuestMemoryBacking<'_> {
    fn with_bytes<R>(&self, operation: impl FnOnce(&[u8]) -> R) -> Result<R, GuestMemoryError> {
        match self {
            Self::Borrowed(bytes) => Ok(operation(bytes)),
            Self::Owned(bytes) => bytes
                .with_bytes(operation)
                .map_err(|_| GuestMemoryError::SharedBackingPoisoned),
        }
    }

    fn with_bytes_mut<R>(
        &mut self,
        operation: impl FnOnce(&mut [u8]) -> R,
    ) -> Result<R, GuestMemoryError> {
        match self {
            Self::Borrowed(bytes) => Ok(operation(bytes)),
            Self::Owned(bytes) => bytes
                .with_bytes_mut(operation)
                .map_err(|_| GuestMemoryError::SharedBackingPoisoned),
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::Borrowed(bytes) => bytes.len(),
            Self::Owned(bytes) => bytes.len(),
        }
    }

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn as_mut_ptr(&mut self) -> Result<*mut u8, GuestMemoryError> {
        match self {
            Self::Borrowed(bytes) => Ok(bytes.as_mut_ptr()),
            Self::Owned(bytes) => bytes
                .as_mut_ptr()
                .map_err(|_| GuestMemoryError::SharedBackingPoisoned),
        }
    }

    fn shared_backing(&self) -> Option<SharedMemoryBacking> {
        match self {
            Self::Borrowed(_) => None,
            Self::Owned(bytes) => Some(bytes.shared_backing()),
        }
    }

    fn base_pointer(&self) -> Result<NonNull<u8>, GuestMemoryError> {
        match self {
            Self::Borrowed(bytes) => {
                NonNull::new(bytes.as_ptr().cast_mut()).ok_or(GuestMemoryError::AllocationFailed)
            }
            Self::Owned(bytes) => bytes
                .shared_backing()
                .base_pointer()
                .map_err(|_| GuestMemoryError::SharedBackingPoisoned),
        }
    }
}

struct GuestMemoryRegion<'a> {
    id: GuestMemoryRegionId,
    range: GuestAddressRange,
    bytes: GuestMemoryBacking<'a>,
}

/// Mapa de endereços guest com backings emprestados ou de propriedade do mapa.
///
/// As regiões não assumem uma disposição fixa de RAM, VRAM ou arenas. O
/// bootstrap registra somente as regiões realmente pertencentes ao processo
/// guest atual. A mesma região não pode ser registrada duas vezes nem
/// sobrepor outra; cada acesso precisa caber integralmente em uma região.
pub struct GuestMemoryMap<'a> {
    regions: Vec<GuestMemoryRegion<'a>>,
    next_region_id: u64,
}

impl<'a> Default for GuestMemoryMap<'a> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> GuestMemoryMap<'a> {
    /// Cria um mapa sem regiões registradas.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            regions: Vec::new(),
            next_region_id: 1,
        }
    }

    /// Associa um intervalo guest a uma fatia host emprestada.
    ///
    /// O backing permanece emprestado enquanto o mapa existir. Nenhum ponteiro
    /// é exposto, e o chamador não consegue acessar a fatia original enquanto
    /// ela estiver registrada neste mapa.
    pub fn map_region(
        &mut self,
        guest_start: GuestAddress,
        backing: &'a mut [u8],
    ) -> Result<GuestMemoryRegionId, GuestMemoryError> {
        self.insert_region(guest_start, GuestMemoryBacking::Borrowed(backing))
    }

    /// Associa uma região cujo armazenamento pertence ao próprio mapa.
    ///
    /// A região permanece alocada até unmap_owned_region ou o descarte do mapa.
    /// O vetor é mantido como dados, sem expor ponteiros nativos ao chamador.
    pub fn map_owned_region(
        &mut self,
        guest_start: GuestAddress,
        backing: Vec<u8>,
    ) -> Result<GuestMemoryRegionId, GuestMemoryError> {
        if backing.is_empty() {
            return Err(GuestMemoryError::EmptyRegion);
        }
        let backing =
            GuestMemoryStorage::from_vec(backing).ok_or(GuestMemoryError::AllocationFailed)?;
        self.insert_region(guest_start, GuestMemoryBacking::Owned(backing))
    }

    /// Aloca uma região própria zerada no endereço guest informado.
    pub fn allocate_owned_region(
        &mut self,
        guest_start: GuestAddress,
        length: usize,
    ) -> Result<GuestMemoryRegionId, GuestMemoryError> {
        if length == 0 {
            return Err(GuestMemoryError::EmptyRegion);
        }
        let _ = GuestAddressRange::new(guest_start, length)?;
        let backing =
            GuestMemoryStorage::try_new(length).ok_or(GuestMemoryError::AllocationFailed)?;
        self.insert_region(guest_start, GuestMemoryBacking::Owned(backing))
    }

    /// Remove uma região emprestada e devolve o backing ao proprietário.
    ///
    /// Retorna None se o ID não existir ou identificar uma região própria.
    pub fn unmap_region(&mut self, id: GuestMemoryRegionId) -> Option<&'a mut [u8]> {
        let index = self.regions.iter().position(|region| region.id == id)?;
        if !matches!(&self.regions[index].bytes, GuestMemoryBacking::Borrowed(_)) {
            return None;
        }
        match self.regions.remove(index).bytes {
            GuestMemoryBacking::Borrowed(bytes) => Some(bytes),
            GuestMemoryBacking::Owned(_) => None,
        }
    }

    /// Remove uma região própria e devolve seu vetor ao proprietário.
    ///
    /// Retorna None se o ID não existir ou identificar uma região emprestada.
    pub fn unmap_owned_region(&mut self, id: GuestMemoryRegionId) -> Option<Vec<u8>> {
        let index = self.regions.iter().position(|region| region.id == id)?;
        if !matches!(&self.regions[index].bytes, GuestMemoryBacking::Owned(_)) {
            return None;
        }
        match self.regions.remove(index).bytes {
            GuestMemoryBacking::Owned(bytes) => bytes.to_vec(),
            GuestMemoryBacking::Borrowed(_) => None,
        }
    }

    /// Substitui o backing de uma região própria sem alterar sua identidade.
    ///
    /// O intervalo novo é validado contra todas as demais regiões antes da
    /// substituição. Em caso de erro, o backing e o intervalo anteriores ficam
    /// intactos. O mapa não executa os bytes substituídos.
    pub fn replace_owned_region(
        &mut self,
        id: GuestMemoryRegionId,
        guest_start: GuestAddress,
        backing: Vec<u8>,
    ) -> Result<Vec<u8>, GuestMemoryError> {
        if backing.is_empty() {
            return Err(GuestMemoryError::EmptyRegion);
        }
        let backing =
            GuestMemoryStorage::from_vec(backing).ok_or(GuestMemoryError::AllocationFailed)?;
        let range = GuestAddressRange::new(guest_start, backing.len())?;
        let index = self
            .regions
            .iter()
            .position(|region| region.id == id)
            .ok_or(GuestMemoryError::UnknownRegionId {
                region_id: id.get(),
            })?;
        if !matches!(&self.regions[index].bytes, GuestMemoryBacking::Owned(_)) {
            return Err(GuestMemoryError::RegionNotOwned {
                region_id: id.get(),
            });
        }
        for (other_index, region) in self.regions.iter().enumerate() {
            if other_index != index && range.overlaps(region.range) {
                return Err(GuestMemoryError::OverlappingRegions {
                    existing: region.range,
                    requested: range,
                });
            }
        }

        let previous = std::mem::replace(
            &mut self.regions[index].bytes,
            GuestMemoryBacking::Owned(backing),
        );
        self.regions[index].range = range;
        self.regions
            .sort_unstable_by_key(|region| region.range.start);
        match previous {
            GuestMemoryBacking::Owned(bytes) => bytes
                .to_vec()
                .ok_or(GuestMemoryError::SharedBackingPoisoned),
            GuestMemoryBacking::Borrowed(_) => unreachable!("ownership validada antes da troca"),
        }
    }

    fn insert_region(
        &mut self,
        guest_start: GuestAddress,
        backing: GuestMemoryBacking<'a>,
    ) -> Result<GuestMemoryRegionId, GuestMemoryError> {
        if backing.is_empty() {
            return Err(GuestMemoryError::EmptyRegion);
        }

        let range = GuestAddressRange::new(guest_start, backing.len())?;
        for region in &self.regions {
            if range.overlaps(region.range) {
                return Err(GuestMemoryError::OverlappingRegions {
                    existing: region.range,
                    requested: range,
                });
            }
        }

        let id = self.next_region_id;
        let next_region_id = id
            .checked_add(1)
            .ok_or(GuestMemoryError::RegionIdExhausted)?;
        self.regions
            .try_reserve(1)
            .map_err(|_| GuestMemoryError::AllocationFailed)?;
        self.next_region_id = next_region_id;

        let region = GuestMemoryRegion {
            id: GuestMemoryRegionId(id),
            range,
            bytes: backing,
        };
        let insertion = self
            .regions
            .partition_point(|existing| existing.range.start < guest_start);
        self.regions.insert(insertion, region);
        Ok(GuestMemoryRegionId(id))
    }
    /// Quantidade de regiões atualmente mapeadas.
    #[must_use]
    pub fn region_count(&self) -> usize {
        self.regions.len()
    }

    /// Retorna o intervalo guest associado à identidade informada.
    #[must_use]
    pub fn region_range(&self, id: GuestMemoryRegionId) -> Option<GuestAddressRange> {
        self.regions
            .iter()
            .find(|region| region.id == id)
            .map(|region| region.range)
    }

    /// Returns a cloneable handle to the exact storage behind an owned region.
    /// Borrowed regions intentionally cannot be shared beyond their lifetime.
    #[must_use]
    pub fn shared_backing(&self, id: GuestMemoryRegionId) -> Option<SharedMemoryBacking> {
        self.regions
            .iter()
            .find(|region| region.id == id)?
            .bytes
            .shared_backing()
    }

    /// Converte um ponteiro host obtido de Arkeon_DsPtr de volta ao endereço guest.
    ///
    /// A conversão só considera regiões atualmente mapeadas no mapa deste
    /// processador. O intervalo inteiro precisa caber numa região; o endereço
    /// guest e o ponteiro host precisam satisfazer o alinhamento solicitado.
    /// Ponteiros em MMIO, VRAM especializada, dados estáticos do host ou
    /// backings já liberados são rejeitados.
    ///
    /// A consulta compara somente os endereços numéricos dos backings e não
    /// desreferencia o ponteiro fornecido. O chamador ainda precisa manter a
    /// sessão e o backing vivos e possuir o run-token antes de usar o endereço.
    pub fn resolve_guest_address(
        &self,
        host_pointer: *const u8,
        access_size: usize,
        required_alignment: usize,
    ) -> Result<GuestAddress, GuestMemoryError> {
        if access_size == 0 {
            return Err(GuestMemoryError::EmptyPointerAccess);
        }
        if !required_alignment.is_power_of_two() {
            return Err(GuestMemoryError::InvalidPointerAlignment(
                required_alignment,
            ));
        }

        let pointer_value = host_pointer as usize;
        if pointer_value == 0 || !pointer_value.is_multiple_of(required_alignment) {
            return Err(GuestMemoryError::UnmappedHostPointer {
                pointer: pointer_value,
                access_size,
            });
        }

        for region in &self.regions {
            let base_pointer = region.bytes.base_pointer()?;
            let base_value = base_pointer.as_ptr() as usize;
            let Some(offset) = pointer_value.checked_sub(base_value) else {
                continue;
            };
            let Some(end_offset) = offset.checked_add(access_size) else {
                continue;
            };
            if end_offset > region.bytes.len() {
                continue;
            }

            let guest_value = u64::from(region.range.start.get())
                .checked_add(u64::try_from(offset).map_err(|_| {
                    GuestMemoryError::UnmappedHostPointer {
                        pointer: pointer_value,
                        access_size,
                    }
                })?)
                .filter(|value| *value <= u64::from(u32::MAX))
                .ok_or(GuestMemoryError::UnmappedHostPointer {
                    pointer: pointer_value,
                    access_size,
                })?;
            let guest_address = GuestAddress::new(guest_value as u32);
            if !(guest_address.get() as usize).is_multiple_of(required_alignment) {
                return Err(GuestMemoryError::UnalignedPointer {
                    address: guest_address,
                    alignment: required_alignment,
                });
            }
            return Ok(guest_address);
        }

        Err(GuestMemoryError::UnmappedHostPointer {
            pointer: pointer_value,
            access_size,
        })
    }

    /// Resolve um intervalo guest para o endereço do backing no processo host.
    ///
    /// O tamanho inteiro do acesso é validado contra uma única região. O
    /// alinhamento do endereço guest e do ponteiro host também é conferido,
    /// evitando entregar a uma carga/armazenamento C um ponteiro host desalinhado.
    ///
    /// **Contrato de uso:** o ponteiro retornado é válido somente enquanto a
    /// região permanecer mapeada e seu backing não for substituído. Durante o
    /// uso do ponteiro, o chamador deve possuir exclusividade lógica do espaço
    /// guest (run-token do processador), sem acessos Rust concorrentes aos mesmos
    /// bytes. Desmapear, substituir ou descartar o mapa invalida o ponteiro.
    ///
    /// Esta API resolve apenas backings de dados registrados neste mapa. Ela
    /// não traduz registradores MMIO, VRAM especializada, DMA ou endereços ainda
    /// não mapeados; a camada de sessão/host deve despachar esses intervalos
    /// antes de chamar este método.
    pub fn resolve_host_pointer(
        &mut self,
        guest_address: GuestAddress,
        access_size: usize,
        required_alignment: usize,
    ) -> Result<NonNull<u8>, GuestMemoryError> {
        if access_size == 0 {
            return Err(GuestMemoryError::EmptyPointerAccess);
        }
        if !required_alignment.is_power_of_two() {
            return Err(GuestMemoryError::InvalidPointerAlignment(
                required_alignment,
            ));
        }

        let range = GuestAddressRange::new(guest_address, access_size)?;
        let region_index = self.resolve_region(range)?;
        let region = &mut self.regions[region_index];
        let offset =
            usize::try_from(u64::from(guest_address.get()) - u64::from(region.range.start.get()))
                .map_err(|_| GuestMemoryError::AddressRangeOverflow {
                start: guest_address,
                length: range.len(),
            })?;
        let pointer = region.bytes.as_mut_ptr()?.wrapping_add(offset);

        if !(guest_address.get() as usize).is_multiple_of(required_alignment)
            || !(pointer as usize).is_multiple_of(required_alignment)
        {
            return Err(GuestMemoryError::UnalignedPointer {
                address: guest_address,
                alignment: required_alignment,
            });
        }

        NonNull::new(pointer).ok_or(GuestMemoryError::AllocationFailed)
    }

    /// Copia bytes do backing host para o buffer do chamador.
    pub fn read(
        &self,
        guest_address: GuestAddress,
        destination: &mut [u8],
    ) -> Result<(), GuestMemoryError> {
        let range = GuestAddressRange::new(guest_address, destination.len())?;
        let region_index = self.resolve_region(range)?;
        let region = &self.regions[region_index];
        let offset =
            usize::try_from(u64::from(guest_address.get()) - u64::from(region.range.start.get()))
                .map_err(|_| GuestMemoryError::AddressRangeOverflow {
                start: guest_address,
                length: range.len(),
            })?;
        let end = offset.checked_add(destination.len()).ok_or(
            GuestMemoryError::AddressRangeOverflow {
                start: guest_address,
                length: range.len(),
            },
        )?;
        region.bytes.with_bytes(|bytes| {
            destination.copy_from_slice(&bytes[offset..end]);
        })?;
        Ok(())
    }

    /// Lê uma palavra u16 little-endian do espaço guest.
    pub fn read_u16_le(&self, guest_address: GuestAddress) -> Result<u16, GuestMemoryError> {
        let mut bytes = [0_u8; 2];
        self.read(guest_address, &mut bytes)?;
        Ok(u16::from_le_bytes(bytes))
    }

    /// Lê uma palavra u32 little-endian do espaço guest.
    pub fn read_u32_le(&self, guest_address: GuestAddress) -> Result<u32, GuestMemoryError> {
        let mut bytes = [0_u8; 4];
        self.read(guest_address, &mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }

    /// Escreve uma palavra u16 little-endian no espaço guest.
    pub fn write_u16_le(
        &mut self,
        guest_address: GuestAddress,
        value: u16,
    ) -> Result<(), GuestMemoryError> {
        self.write(guest_address, &value.to_le_bytes())
    }

    /// Escreve uma palavra u32 little-endian no espaço guest.
    pub fn write_u32_le(
        &mut self,
        guest_address: GuestAddress,
        value: u32,
    ) -> Result<(), GuestMemoryError> {
        self.write(guest_address, &value.to_le_bytes())
    }

    /// Copia bytes do chamador para o backing host da região guest.
    pub fn write(
        &mut self,
        guest_address: GuestAddress,
        source: &[u8],
    ) -> Result<(), GuestMemoryError> {
        let range = GuestAddressRange::new(guest_address, source.len())?;
        let region_index = self.resolve_region(range)?;
        let region = &mut self.regions[region_index];
        let offset =
            usize::try_from(u64::from(guest_address.get()) - u64::from(region.range.start.get()))
                .map_err(|_| GuestMemoryError::AddressRangeOverflow {
                start: guest_address,
                length: range.len(),
            })?;
        let end =
            offset
                .checked_add(source.len())
                .ok_or(GuestMemoryError::AddressRangeOverflow {
                    start: guest_address,
                    length: range.len(),
                })?;
        region.bytes.with_bytes_mut(|bytes| {
            bytes[offset..end].copy_from_slice(source);
        })?;
        Ok(())
    }

    /// Resolve um intervalo sem permitir que o acesso atravesse regiões.
    fn resolve_region(&self, requested: GuestAddressRange) -> Result<usize, GuestMemoryError> {
        if let Some(index) = self
            .regions
            .iter()
            .position(|region| region.range.contains(requested))
        {
            return Ok(index);
        }

        let overlaps_any = self
            .regions
            .iter()
            .any(|region| requested.overlaps(region.range));
        if overlaps_any {
            Err(GuestMemoryError::CrossesRegionBoundary {
                start: requested.start,
                length: requested.len(),
            })
        } else {
            Err(GuestMemoryError::UnmappedRange {
                start: requested.start,
                length: requested.len(),
            })
        }
    }
}

/// Limites explícitos de uma memória guest pertencente a uma sessão.
pub struct GuestMemorySession {
    arm9_memory: GuestMemoryMap<'static>,
    arm7_memory: GuestMemoryMap<'static>,
    pxi_ipc_sync: PxiIpcSyncLink,
    pxi_transport: Arc<Mutex<PxiTransport>>,
    pxi_receive_callbacks: Arc<Mutex<[PxiCallbackTable; 2]>>,
    pxi_initialized: Arc<Mutex<[bool; 2]>>,
    pxi_rtc_device: Arc<Mutex<Option<RtcArm7Device>>>,
    pxi_pm_device: Arc<Mutex<PmArm7Device>>,
    pxi_touch_panel_device: Arc<Mutex<TouchPanelArm7Device>>,
    input_device: Arc<Mutex<DsInputDevice>>,
    system_work: Arc<OsSystemWork>,
    irq_stack_warning_offset: u32,
    mi_exmemcnt: MiExMemcntRegister,
    shared_wram: DsSharedWram,
    dma_registers: [DsDmaRegisterFile; 2],
    vram_memory: DsVramMemory,
    gfd_vram_allocator: crate::gfd_vram_allocator::GfdVramAllocator,
    vram_exclusive_locks: DsVramExclusiveLocks,
    v_alarm_state: VAlarmInitState,
    os_thread_runtime: Option<OsThreadHostRuntime>,
    os_irq_wait_queue: Option<OsThreadQueueId>,
    os_exception_initialized: bool,
    os_exception_debugger_handler: Option<u32>,
    os_exception_report: Option<crate::os_exception_ffi::OsExceptionInitReport>,
    os_exception_user_handler: Option<crate::os_exception_ffi::OsExceptionHandler>,
    os_exception_user_handler_arg: usize,
    os_exception_debugger_hook_requested: bool,
    display_memory: DsDisplayMemory,
    geometry_fifo: DsGeometryFifo,
    os_init_lock_pair_attempted: bool,
    os_init_lock_pair_complete: bool,
    allocated_bytes: usize,
    maximum_total_bytes: usize,
    maximum_region_bytes: usize,
}

impl GuestMemorySession {
    /// Cria uma sessão vazia com limites totais e por região definidos pelo host.
    ///
    /// Os limites são obrigatórios para que uma imagem de cartucho ou metadado
    /// malformado não possa provocar alocação sem teto. Main RAM ARM9 pode ser
    /// alocada explicitamente por `allocate_arm9_main_ram`; ela não é reservada
    /// automaticamente. MainEx, VRAM e os demais registradores ainda exigem
    /// serviços próprios.
    #[must_use]
    pub fn new(maximum_total_bytes: usize, maximum_region_bytes: usize) -> Self {
        Self {
            arm9_memory: GuestMemoryMap::new(),
            arm7_memory: GuestMemoryMap::new(),
            pxi_ipc_sync: PxiIpcSyncLink::new(),
            pxi_transport: Arc::new(Mutex::new(PxiTransport::default())),
            pxi_receive_callbacks: Arc::new(Mutex::new([
                PxiCallbackTable::default(),
                PxiCallbackTable::default(),
            ])),
            pxi_initialized: Arc::new(Mutex::new([false; 2])),
            pxi_rtc_device: Arc::new(Mutex::new(None)),
            pxi_pm_device: Arc::new(Mutex::new(PmArm7Device::new())),
            pxi_touch_panel_device: Arc::new(Mutex::new(TouchPanelArm7Device::new())),
            input_device: Arc::new(Mutex::new(DsInputDevice::new())),
            system_work: Arc::new(OsSystemWork::new()),
            irq_stack_warning_offset: 0,
            mi_exmemcnt: MiExMemcntRegister::default(),
            shared_wram: DsSharedWram::new(),
            dma_registers: [DsDmaRegisterFile::new(), DsDmaRegisterFile::new()],
            vram_memory: DsVramMemory::new(),
            gfd_vram_allocator: crate::gfd_vram_allocator::GfdVramAllocator::default(),
            vram_exclusive_locks: DsVramExclusiveLocks::new(),
            v_alarm_state: VAlarmInitState::new(),
            os_thread_runtime: None,
            os_irq_wait_queue: None,
            os_exception_initialized: false,
            os_exception_debugger_handler: None,
            os_exception_report: None,
            os_exception_user_handler: None,
            os_exception_user_handler_arg: 0,
            os_exception_debugger_hook_requested: false,
            display_memory: DsDisplayMemory::new(),
            geometry_fifo: DsGeometryFifo::new(),
            os_init_lock_pair_attempted: false,
            os_init_lock_pair_complete: false,
            allocated_bytes: 0,
            maximum_total_bytes,
            maximum_region_bytes,
        }
    }

    /// Aloca a janela física de 4 MiB da Main RAM do ARM9 para esta sessão.
    ///
    /// A memória começa zerada e respeita os limites total e por-região
    /// informados em `GuestMemorySession::new`. A reserva é explícita para que
    /// testes e leitores de metadados não precisem alocar 4 MiB. O intervalo
    /// termina em `0x02400000`; MainEx e o OSSystemWork em `0x027FFC00` são
    /// áreas separadas, tratadas por serviços próprios.
    pub fn allocate_arm9_main_ram(&mut self) -> Result<GuestMemoryRegionId, GuestMemoryError> {
        let length = usize::try_from(PLATINUM_ARM9_MAIN_RAM_END - PLATINUM_ARM9_MAIN_RAM_BASE)
            .expect("a janela DS Main RAM cabe em usize");
        self.allocate_region(
            GuestMemoryDomain::Arm9,
            GuestAddress::new(PLATINUM_ARM9_MAIN_RAM_BASE),
            length,
        )
    }

    /// Aloca uma região guest própria, zerada e pertencente a esta sessão.
    pub fn allocate_region(
        &mut self,
        domain: GuestMemoryDomain,
        guest_start: GuestAddress,
        length: usize,
    ) -> Result<GuestMemoryRegionId, GuestMemoryError> {
        if length == 0 {
            return Err(GuestMemoryError::EmptyRegion);
        }
        if length > self.maximum_region_bytes {
            return Err(GuestMemoryError::RegionTooLarge {
                requested: length,
                maximum: self.maximum_region_bytes,
            });
        }
        let next_total = self.allocated_bytes.checked_add(length).ok_or(
            GuestMemoryError::SessionCapacityExceeded {
                requested: length,
                allocated: self.allocated_bytes,
                maximum: self.maximum_total_bytes,
            },
        )?;
        if next_total > self.maximum_total_bytes {
            return Err(GuestMemoryError::SessionCapacityExceeded {
                requested: length,
                allocated: self.allocated_bytes,
                maximum: self.maximum_total_bytes,
            });
        }

        let region_id = self
            .memory_for_domain_mut(domain)
            .allocate_owned_region(guest_start, length)?;
        self.allocated_bytes = next_total;
        Ok(region_id)
    }

    /// Remove uma região pertencente à sessão e devolve seu armazenamento.
    pub fn release_region(
        &mut self,
        domain: GuestMemoryDomain,
        region_id: GuestMemoryRegionId,
    ) -> Result<Vec<u8>, GuestMemoryError> {
        let range = self
            .memory_for_domain(domain)
            .region_range(region_id)
            .ok_or(GuestMemoryError::UnknownRegionId {
                region_id: region_id.get(),
            })?;
        let size =
            usize::try_from(range.len()).map_err(|_| GuestMemoryError::AddressRangeOverflow {
                start: range.start(),
                length: range.len(),
            })?;
        let backing = self
            .memory_for_domain_mut(domain)
            .unmap_owned_region(region_id)
            .ok_or(GuestMemoryError::UnknownRegionId {
                region_id: region_id.get(),
            })?;
        debug_assert!(self.allocated_bytes >= size);
        self.allocated_bytes -= size;
        Ok(backing)
    }

    /// Substitui o backing de uma região da sessão sem liberar sua identidade.
    ///
    /// Os limites de memória, o novo intervalo e possíveis sobreposições são
    /// verificados antes de alterar os bytes residentes. Falhas preservam a
    /// região e o conteúdo antigos.
    pub fn replace_region(
        &mut self,
        domain: GuestMemoryDomain,
        region_id: GuestMemoryRegionId,
        guest_start: GuestAddress,
        source: &[u8],
    ) -> Result<(), GuestMemoryError> {
        if source.is_empty() {
            return Err(GuestMemoryError::EmptyRegion);
        }
        if source.len() > self.maximum_region_bytes {
            return Err(GuestMemoryError::RegionTooLarge {
                requested: source.len(),
                maximum: self.maximum_region_bytes,
            });
        }
        let old_range = self
            .memory_for_domain(domain)
            .region_range(region_id)
            .ok_or(GuestMemoryError::UnknownRegionId {
                region_id: region_id.get(),
            })?;
        let old_size = usize::try_from(old_range.len()).map_err(|_| {
            GuestMemoryError::AddressRangeOverflow {
                start: old_range.start(),
                length: old_range.len(),
            }
        })?;
        let allocated_without_old = self
            .allocated_bytes
            .checked_sub(old_size)
            .ok_or(GuestMemoryError::AllocationFailed)?;
        let next_total = allocated_without_old.checked_add(source.len()).ok_or(
            GuestMemoryError::SessionCapacityExceeded {
                requested: source.len(),
                allocated: allocated_without_old,
                maximum: self.maximum_total_bytes,
            },
        )?;
        if next_total > self.maximum_total_bytes {
            return Err(GuestMemoryError::SessionCapacityExceeded {
                requested: source.len(),
                allocated: allocated_without_old,
                maximum: self.maximum_total_bytes,
            });
        }

        let mut replacement = Vec::new();
        replacement
            .try_reserve_exact(source.len())
            .map_err(|_| GuestMemoryError::AllocationFailed)?;
        replacement.extend_from_slice(source);

        let previous = self.memory_for_domain_mut(domain).replace_owned_region(
            region_id,
            guest_start,
            replacement,
        )?;
        drop(previous);
        self.allocated_bytes = next_total;
        Ok(())
    }

    /// Copia bytes de uma região guest da sessão para o chamador.
    pub fn read(
        &self,
        domain: GuestMemoryDomain,
        guest_address: GuestAddress,
        destination: &mut [u8],
    ) -> Result<(), GuestMemoryError> {
        if self.read_mmio(domain, guest_address, destination)? {
            return Ok(());
        }
        self.memory_for_domain(domain)
            .read(guest_address, destination)
    }

    /// Copia bytes do chamador para uma região guest da sessão.
    pub fn write(
        &mut self,
        domain: GuestMemoryDomain,
        guest_address: GuestAddress,
        source: &[u8],
    ) -> Result<(), GuestMemoryError> {
        if self.write_mmio(domain, guest_address, source)? {
            return Ok(());
        }
        self.memory_for_domain_mut(domain)
            .write(guest_address, source)
    }

    /// Resolve endereços de dados da sessão para um ponteiro host alinhado.
    ///
    /// A resolução passa primeiro pelo classificador de backings especializados:
    /// registradores e entrada compartilhada continuam no dispatcher MMIO.
    /// Palette/OAM e LCDC podem produzir ponteiros somente quando o backing
    /// físico contíguo está comprovadamente disponível para o intervalo pedido.
    ///
    /// O ponteiro tem o mesmo contrato de validade e exclusividade de
    /// GuestMemoryMap::resolve_host_pointer: mantenha a sessão viva, não remapeie
    /// a região durante o uso e execute sob o run-token exclusivo do processador.
    pub fn resolve_host_pointer(
        &mut self,
        domain: GuestMemoryDomain,
        guest_address: GuestAddress,
        access_size: usize,
        required_alignment: usize,
    ) -> Result<NonNull<u8>, GuestMemoryError> {
        if access_size == 0 {
            return Err(GuestMemoryError::EmptyPointerAccess);
        }

        let wram_control = self.vram_memory.control_registers().wram_control();
        if let Some(pointer) = self.shared_wram.resolve_guest_host_pointer(
            wram_control,
            mi_processor(domain),
            guest_address.get(),
            access_size,
            required_alignment,
        ) {
            return Ok(pointer);
        }

        if domain == GuestMemoryDomain::Arm9 {
            if let Some(pointer) = self.display_memory.resolve_data_host_pointer(
                guest_address.get(),
                access_size,
                required_alignment,
            ) {
                return Ok(pointer);
            }

            if let Some(pointer) = self.vram_memory.resolve_guest_host_pointer(
                guest_address.get(),
                access_size,
                required_alignment,
            ) {
                return Ok(pointer);
            }
        }

        if self.overlaps_specialized_guest_backing(guest_address, access_size)? {
            return Err(GuestMemoryError::UnsupportedMmioAccess {
                address: guest_address,
                length: access_size as u64,
            });
        }

        self.memory_for_domain_mut(domain).resolve_host_pointer(
            guest_address,
            access_size,
            required_alignment,
        )
    }

    /// Lê uma palavra little-endian de 16 bits.
    pub fn read_u16_le(
        &self,
        domain: GuestMemoryDomain,
        guest_address: GuestAddress,
    ) -> Result<u16, GuestMemoryError> {
        let mut bytes = [0_u8; 2];
        self.read(domain, guest_address, &mut bytes)?;
        Ok(u16::from_le_bytes(bytes))
    }

    /// Lê uma palavra little-endian de 32 bits.
    pub fn read_u32_le(
        &self,
        domain: GuestMemoryDomain,
        guest_address: GuestAddress,
    ) -> Result<u32, GuestMemoryError> {
        let mut bytes = [0_u8; 4];
        self.read(domain, guest_address, &mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }

    /// Escreve uma palavra little-endian de 16 bits.
    pub fn write_u16_le(
        &mut self,
        domain: GuestMemoryDomain,
        guest_address: GuestAddress,
        value: u16,
    ) -> Result<(), GuestMemoryError> {
        self.write(domain, guest_address, &value.to_le_bytes())
    }

    /// Escreve uma palavra little-endian de 32 bits.
    pub fn write_u32_le(
        &mut self,
        domain: GuestMemoryDomain,
        guest_address: GuestAddress,
        value: u32,
    ) -> Result<(), GuestMemoryError> {
        self.write(domain, guest_address, &value.to_le_bytes())
    }

    /// Converte ponteiro host de uma sessão para endereço guest do mesmo domínio.
    ///
    /// Útil para validar argumentos pointer-like recebidos por uma ABI C depois
    /// de Arkeon_DsPtr. Somente backings atualmente mapeados são aceitos.
    pub fn resolve_guest_address(
        &self,
        domain: GuestMemoryDomain,
        host_pointer: *const u8,
        access_size: usize,
        required_alignment: usize,
    ) -> Result<GuestAddress, GuestMemoryError> {
        self.memory_for_domain(domain).resolve_guest_address(
            host_pointer,
            access_size,
            required_alignment,
        )
    }

    /// Retorna o intervalo guest da região informada.
    #[must_use]
    pub fn region_range(
        &self,
        domain: GuestMemoryDomain,
        region_id: GuestMemoryRegionId,
    ) -> Option<GuestAddressRange> {
        self.memory_for_domain(domain).region_range(region_id)
    }

    /// Retorna um handle compartilhado do backing de uma região própria.
    /// O clone referencia os mesmos bytes e mantém a alocação viva.
    #[must_use]
    pub fn shared_backing(
        &self,
        domain: GuestMemoryDomain,
        region_id: GuestMemoryRegionId,
    ) -> Option<SharedMemoryBacking> {
        self.memory_for_domain(domain).shared_backing(region_id)
    }

    /// Move os bancos indicados para a janela LCDC e reconstrói o mapa de páginas.
    ///
    /// A máscara segue GXVRamLCDC: bit 0=A até bit 8=I. Retorna false para
    /// bits inexistentes; bancos não selecionados permanecem inalterados.
    pub fn set_vram_lcdc_bank_mask(&mut self, bank_mask: u16) -> bool {
        self.vram_memory.set_lcdc_bank_mask(bank_mask)
    }

    /// Desabilita os bancos atualmente em LCDC e retorna a máscara removida.
    pub fn disable_vram_lcdc_bank_mask(&mut self) -> u16 {
        self.vram_memory.disable_lcdc_bank_mask()
    }

    /// Verifica se um intervalo inteiro da vista de textura 3D está mapeado.
    ///
    /// A API é usada pelo upload GFD host e não confunde memória de textura
    /// visível apenas ao motor 3D com a janela CPU VRAM de 0x06000000.
    #[must_use]
    pub fn is_3d_texture_vram_range_mapped(&self, offset: usize, length: usize) -> bool {
        self.vram_memory
            .is_view_range_mapped(DsVramView::TextureData, offset, length)
    }

    /// Copia dados para a vista 3D de textura somente quando todas as páginas
    /// do intervalo estão conectadas a bancos VRAM ativos.
    pub fn write_3d_texture_vram(&mut self, offset: usize, source: &[u8]) -> bool {
        self.vram_memory
            .write_view_mapped(DsVramView::TextureData, offset, source)
    }

    /// Verifica se um intervalo inteiro da vista 3D de paletas está mapeado.
    #[must_use]
    pub fn is_3d_texture_palette_vram_range_mapped(&self, offset: usize, length: usize) -> bool {
        self.vram_memory
            .is_view_range_mapped(DsVramView::TexturePalette, offset, length)
    }

    /// Copia paletas para a vista 3D somente quando todas as páginas estão
    /// conectadas a bancos E/G de paleta de textura.
    pub fn write_3d_texture_palette_vram(&mut self, offset: usize, source: &[u8]) -> bool {
        self.vram_memory
            .write_view_mapped(DsVramView::TexturePalette, offset, source)
    }

    /// Configura os limites da janela GFD da pipeline Nitro para esta sessão.
    ///
    /// A configuração só pode ser alterada antes de existirem chaves GFD ativas.
    pub(crate) fn gfd_configure_vram_limits(
        &mut self,
        texture_bytes: u32,
        palette_bytes: u32,
    ) -> bool {
        self.gfd_vram_allocator
            .configure_limits(Some(texture_bytes), Some(palette_bytes))
    }

    /// Aloca textura 3D com chave GFD dentro da VRAM mapeada desta sessão.
    pub(crate) fn gfd_alloc_texture_vram(
        &mut self,
        size_bytes: u32,
        compressed_4x4: bool,
    ) -> Option<u32> {
        let memory = &self.vram_memory;
        self.gfd_vram_allocator
            .allocate_texture(size_bytes, compressed_4x4, |offset, length| {
                memory.is_view_range_mapped(
                    DsVramView::TextureData,
                    offset as usize,
                    length as usize,
                )
            })
    }

    /// Libera uma chave de textura GFD pertencente a esta sessão.
    pub(crate) fn gfd_free_texture_vram(&mut self, key: u32) -> bool {
        self.gfd_vram_allocator.free_texture(key)
    }

    /// Aloca paleta 3D com chave GFD dentro da VRAM mapeada desta sessão.
    pub(crate) fn gfd_alloc_palette_vram(
        &mut self,
        size_bytes: u32,
        four_colour: bool,
    ) -> Option<u32> {
        let memory = &self.vram_memory;
        self.gfd_vram_allocator
            .allocate_palette(size_bytes, four_colour, |offset, length| {
                memory.is_view_range_mapped(
                    DsVramView::TexturePalette,
                    offset as usize,
                    length as usize,
                )
            })
    }

    /// Libera uma chave de paleta GFD pertencente a esta sessão.
    pub(crate) fn gfd_free_palette_vram(&mut self, key: u32) -> bool {
        self.gfd_vram_allocator.free_palette(key)
    }

    /// Inicializa as identidades scheduler Nitro launcher/idle uma única vez.
    ///
    /// O runtime mantém o modelo de prioridade e o run-token. A thread host
    /// idle só é iniciada depois, quando o host conecta o produtor de frame/IRQ.
    /// Executa a adaptação host de OS_InitException sobre as janelas guest
    /// Main RAM e DTCM já instaladas.
    ///
    /// O endereço guest espelhado 0x027FFD9C é resolvido para o backing físico
    /// 0x023FFD9C da Main RAM de 4 MiB. O vetor NitroSDK fica em
    /// 0x027E3FDC, no bloco reservado do DTCM ARM9.
    pub(crate) fn initialize_os_exception_service(
        &mut self,
    ) -> Result<crate::os_exception_ffi::OsExceptionInitReport, GuestMemoryError> {
        use crate::os_exception_ffi::{
            OS_EXCEPTION_DEBUGGER_HANDLER_END, OS_EXCEPTION_DEBUGGER_HANDLER_START,
            OS_EXCEPTION_DEBUGGER_VECTOR_PHYSICAL_ADDRESS, OS_EXCEPTION_DTCM_VECTOR_ADDRESS,
            host_exception_handler_guest_token,
        };

        let debugger_address = GuestAddress::new(OS_EXCEPTION_DEBUGGER_VECTOR_PHYSICAL_ADDRESS);
        let vector_address = GuestAddress::new(OS_EXCEPTION_DTCM_VECTOR_ADDRESS);
        let mut debugger_bytes = [0_u8; 4];
        let mut vector_bytes = [0_u8; 4];

        // Ler ambos os locais antes de escrever em qualquer um evita estado parcial
        // quando Main RAM ou DTCM ainda não estão mapeadas.
        self.read(
            GuestMemoryDomain::Arm9,
            debugger_address,
            &mut debugger_bytes,
        )?;
        self.read(GuestMemoryDomain::Arm9, vector_address, &mut vector_bytes)?;

        let debugger_value = u32::from_le_bytes(debugger_bytes);
        let debugger_handler = (OS_EXCEPTION_DEBUGGER_HANDLER_START
            ..OS_EXCEPTION_DEBUGGER_HANDLER_END)
            .contains(&debugger_value)
            .then_some(debugger_value);
        let host_handler_token = host_exception_handler_guest_token();

        if debugger_handler.is_none() {
            let token_bytes = host_handler_token.to_le_bytes();
            self.write(GuestMemoryDomain::Arm9, vector_address, &token_bytes)?;
            self.write(GuestMemoryDomain::Arm9, debugger_address, &token_bytes)?;
            vector_bytes = token_bytes;
            debugger_bytes = token_bytes;
        }

        self.os_exception_initialized = true;
        self.os_exception_debugger_handler = debugger_handler;
        self.os_exception_user_handler = None;
        self.os_exception_user_handler_arg = 0;
        self.os_exception_debugger_hook_requested = false;

        let report = crate::os_exception_ffi::OsExceptionInitReport {
            debugger_handler_preserved: debugger_handler.is_some(),
            debugger_handler,
            exception_vector_value: u32::from_le_bytes(vector_bytes),
            debugger_vector_value: u32::from_le_bytes(debugger_bytes),
            host_exception_handler_token: host_handler_token,
        };
        self.os_exception_report = Some(report);
        Ok(report)
    }

    /// Informa se OS_InitException foi concluído para esta sessão.
    #[must_use]
    pub const fn os_exception_is_initialized(&self) -> bool {
        self.os_exception_initialized
    }

    /// Relatório retido da última inicialização do serviço de exceção.
    #[must_use]
    pub const fn os_exception_report(
        &self,
    ) -> Option<crate::os_exception_ffi::OsExceptionInitReport> {
        self.os_exception_report
    }

    /// Handler de debugger preservado pelo NitroSDK, se havia um ponteiro válido.
    #[must_use]
    pub const fn os_exception_debugger_handler(&self) -> Option<u32> {
        self.os_exception_debugger_handler
    }

    /// Registra o callback OS_SetUserExceptionHandler para futura integração host.
    pub(crate) fn set_os_user_exception_handler(
        &mut self,
        handler: Option<crate::os_exception_ffi::OsExceptionHandler>,
        argument: usize,
    ) {
        self.os_exception_user_handler = handler;
        self.os_exception_user_handler_arg = argument;
    }

    /// Marca o pedido de habilitação do hook debugger somente quando há debugger válido.
    pub(crate) fn request_os_user_exception_debugger_hook(&mut self) {
        if self.os_exception_debugger_handler.is_some() {
            self.os_exception_debugger_hook_requested = true;
        }
    }

    /// Informa se existe handler de usuário registrado nesta sessão.
    #[must_use]
    pub const fn os_user_exception_handler_registered(&self) -> bool {
        self.os_exception_user_handler.is_some()
    }

    /// Argumento opaco registrado por OS_SetUserExceptionHandler.
    #[must_use]
    pub const fn os_user_exception_handler_argument(&self) -> usize {
        self.os_exception_user_handler_arg
    }

    /// Indica se o jogo solicitou habilitar o hook host-only para debugger.
    #[must_use]
    pub const fn os_exception_debugger_hook_requested(&self) -> bool {
        self.os_exception_debugger_hook_requested
    }

    pub(crate) fn initialize_os_thread_runtime_once(
        &mut self,
    ) -> Result<bool, OsThreadSchedulerError> {
        if self.os_thread_runtime.is_some() {
            return Ok(false);
        }

        let runtime = OsThreadHostRuntime::new()?;
        let (launcher, _) = runtime
            .system_threads()
            .ok_or(OsThreadSchedulerError::NotInitialized)?;
        let irq_wait_queue = runtime.create_wait_queue(launcher)?;

        self.os_irq_wait_queue = Some(irq_wait_queue);
        self.os_thread_runtime = Some(runtime);
        Ok(true)
    }

    /// Retorna a fila de espera IRQ host compartilhada pelas threads desta sessão.
    #[must_use]
    pub fn os_irq_wait_queue(&self) -> Option<OsThreadQueueId> {
        self.os_irq_wait_queue
    }

    /// Vincula a thread host atual à identidade Nitro e à fila IRQ persistente da sessão.
    ///
    /// O guarda precisa permanecer vivo durante toda a execução da thread C/Rust
    /// correspondente. Assim, OS_WaitIrq dorme no mesmo scheduler que o idle pump.
    pub fn bind_os_thread_execution(
        &self,
        thread_id: OsThreadId,
    ) -> Result<OsThreadBindingGuard, OsThreadSchedulerError> {
        let runtime = self
            .os_thread_runtime
            .as_ref()
            .ok_or(OsThreadSchedulerError::NotInitialized)?;
        let wait_queue = self
            .os_irq_wait_queue
            .ok_or(OsThreadSchedulerError::NotInitialized)?;
        runtime.bind_current_thread(thread_id, wait_queue)
    }

    /// Retorna uma cópia compartilhada do runtime de threads, se inicializado.
    #[must_use]
    pub fn os_thread_host_runtime(&self) -> Option<OsThreadHostRuntime> {
        self.os_thread_runtime.clone()
    }

    /// Executa a transição inicial do subsistema VAlarm e retorna se foi a primeira chamada.
    pub(crate) fn initialize_v_alarm_once(&mut self) -> bool {
        self.v_alarm_state.initialize_once()
    }

    /// Consulta a disponibilidade do subsistema VAlarm desta sessão.
    #[must_use]
    pub fn v_alarm_is_available(&self) -> bool {
        self.v_alarm_state.is_available()
    }

    /// Snapshot do estado inicial VAlarm, incluindo frame e VCount observados.
    #[must_use]
    pub fn v_alarm_state(&self) -> VAlarmInitState {
        self.v_alarm_state
    }

    /// Inicializa os locks exclusivos dos nove bancos VRAM.
    pub(crate) fn initialize_vram_exclusive_locks(&mut self) {
        self.vram_exclusive_locks.initialize();
    }

    /// Tenta adquirir atomicamente os bancos VRAM solicitados.
    pub(crate) fn try_lock_vram_banks(&mut self, bank_mask: u16, lock_id: u16) -> bool {
        self.vram_exclusive_locks.try_lock(bank_mask, lock_id)
    }

    /// Libera os bancos que pertencem ao lock ID informado.
    pub(crate) fn unlock_vram_banks(&mut self, bank_mask: u16, lock_id: u16) {
        self.vram_exclusive_locks.unlock(bank_mask, lock_id);
    }

    /// Snapshot do bitmap de exclusividade VRAM e dos nove proprietários.
    #[must_use]
    pub fn vram_exclusive_locks(&self) -> DsVramExclusiveLocks {
        self.vram_exclusive_locks
    }

    /// Snapshot dos registradores VRAMCNT_A–I e WRAMCNT desta sessão.
    #[must_use]
    pub const fn vram_control_registers(&self) -> arkeon_ds_services::VramControlRegisters {
        self.vram_memory.control_registers()
    }

    /// Snapshot independente dos bytes físicos VRAM e dos registradores.
    #[must_use]
    pub fn vram_memory_snapshot(&self) -> DsVramMemorySnapshot {
        self.vram_memory.snapshot()
    }

    /// Atualiza um snapshot VRAM existente sem realocar seus buffers.
    pub fn refresh_vram_memory_snapshot(&self, snapshot: &mut DsVramMemorySnapshot) {
        self.vram_memory.snapshot_into(snapshot);
    }

    /// Snapshot dos registradores 2D, palette RAM e OAM desta sessão.
    #[must_use]
    pub const fn display_memory_snapshot(&self) -> DsDisplayMemorySnapshot {
        self.display_memory.snapshot()
    }

    /// Atualiza DISPSTAT/VCOUNT com a posição temporal do display principal.
    ///
    /// O retorno informa quais bordas ocorreram e quais IRQs foram habilitadas
    /// no próprio DISPSTAT. O chamador entrega as IRQs ao dispatcher do runtime;
    /// esta operação não executa handlers C sob o borrow da memória guest.
    pub fn update_display_timing(
        &mut self,
        frame: u64,
        line: u16,
        cycle_in_line: u16,
    ) -> Result<DsDisplayTimingEvents, DsDisplayTimingError> {
        let events =
            self.display_memory
                .update_scanline_timing_at_cycle(frame, line, cycle_in_line)?;

        // OS_InitVAlarm owns a per-session frame/VCOUNT snapshot. Keep it in
        // sync with the same validated hardware position that was just
        // published to DISPSTAT/VCOUNT; do not mutate it before initialization.
        if self.v_alarm_state.is_available() {
            let frame_count = i32::try_from(frame).unwrap_or(i32::MAX);
            self.v_alarm_state
                .publish_v_count(frame_count, i32::from(line));
        }

        Ok(events)
    }

    /// Snapshot dos registradores de controle 3D (0x04000330..0x040003FF).
    #[must_use]
    pub const fn geometry_hardware_registers_snapshot(
        &self,
    ) -> &[u8; GX_3D_CONTROL_REGISTERS_BYTES] {
        self.geometry_fifo.hardware_registers_snapshot()
    }

    /// Bits 30-31 do GXSTAT configurados pelo software guest.
    #[must_use]
    pub const fn geometry_fifo_irq_mode(&self) -> u8 {
        self.geometry_fifo.fifo_irq_mode()
    }

    /// Retira uma entrada do PIPE GX para o consumidor host da Geometry Engine.
    pub fn take_geometry_fifo_pipe_entry(&mut self) -> Option<DsGeometryFifoEntry> {
        self.geometry_fifo.take_pipe_entry()
    }

    /// Publica os resultados mais recentes dos testes de transformação GX.
    pub fn set_geometry_test_results(
        &mut self,
        position: [i32; 4],
        vector: [i16; 3],
        box_intersects: bool,
    ) {
        self.geometry_fifo.set_geometry_test_results(
            position.map(|value| value as u32),
            vector.map(|value| value as u16),
            box_intersects,
        );
    }

    /// Publica o estado parcial das pilhas matriciais calculado pelo executor GX.
    pub fn set_geometry_matrix_status(
        &mut self,
        position_stack_pointer: u8,
        projection_stack_pointer: u8,
        stack_busy: bool,
        stack_error: bool,
    ) {
        self.geometry_fifo.set_matrix_status(
            position_stack_pointer,
            projection_stack_pointer,
            stack_busy,
            stack_error,
        );
    }

    /// Publica RAM_COUNT e as matrizes de resultado produzidas pelo motor 3D.
    pub fn set_geometry_hardware_results(
        &mut self,
        ram_count: u32,
        clip_matrix: [u32; 16],
        vector_matrix: [u32; 9],
    ) {
        self.geometry_fifo
            .set_hardware_results(ram_count, clip_matrix, vector_matrix);
    }

    /// Publica se o interpretador host está executando uma entrada retirada do PIPE.
    pub fn set_geometry_engine_busy(&mut self, busy: bool) {
        self.geometry_fifo.set_engine_busy(busy);
    }

    /// Consulta a condição de IRQ FIFO; a entrega ao IF ainda é feita pelo host.
    #[must_use]
    pub fn geometry_fifo_irq_asserted(&self) -> bool {
        self.geometry_fifo.fifo_irq_asserted()
    }

    /// Consome o pedido de reset de pilhas emitido ao reconhecer GXSTAT bit 15.
    pub fn take_geometry_matrix_stack_reset_request(&mut self) -> bool {
        self.geometry_fifo.take_matrix_stack_reset_request()
    }

    /// Devolve um handle compartilhado para o peer ARM7 usado pelo runtime.
    ///
    /// O handle compartilha somente os dois nibbles IPCSYNC. O agendamento do
    /// peer continua pertencendo ao runtime e não é executado por uma leitura MMIO.
    #[must_use]
    pub fn pxi_ipc_sync_link(&self) -> PxiIpcSyncLink {
        self.pxi_ipc_sync.clone()
    }

    /// Substitui a entrada física pendente fornecida pelo adaptador host.
    /// Os sinais só aparecem nos registradores DS ao publicar um novo frame.
    pub fn set_input_state(&self, state: DsInputState) -> Result<(), DsInputError> {
        self.ds_input_service().set_state(state)
    }

    /// Substitui somente o ponto do stylus que será publicado no ciclo ARM7.
    ///
    /// Botões e estado da tampa permanecem iguais. A amostra ADC continua sendo
    /// gerada pelo serviço Touch Panel no ciclo de entrada original.
    pub fn set_touch_point(&self, point: Option<DsTouchPoint>) -> Result<(), DsInputError> {
        self.ds_input_service().set_touch_point(point)
    }

    /// Substitui a calibração ADC do stylus para as próximas amostras.
    pub fn set_touch_calibration(
        &self,
        calibration: DsTouchCalibration,
    ) -> Result<(), DsInputError> {
        self.ds_input_service().set_calibration(calibration)
    }

    /// Publica KEYINPUT e os buffers ARM7 X/Y/touch de um novo frame.
    pub fn publish_input_frame(&self) -> DsInputSnapshot {
        self.input_device
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .publish_frame()
    }

    /// Publica usando o contador de frames compartilhado pelo GameRuntime.
    pub fn publish_input_frame_at(&self, frame_number: u64) -> DsInputSnapshot {
        self.ds_input_service().publish_frame(frame_number)
    }

    /// Cria um handle clonável do dispositivo de entrada desta sessão.
    #[must_use]
    pub fn ds_input_service(&self) -> DsInputService {
        DsInputService {
            device: Arc::clone(&self.input_device),
        }
    }

    /// Retorna os sinais de entrada atualmente visíveis para o jogo.
    #[must_use]
    pub fn input_snapshot(&self) -> DsInputSnapshot {
        self.ds_input_service().snapshot()
    }

    /// Devolve o backing OSSystemWork compartilhado por ARM9 e ARM7.
    ///
    /// O handle preserva a identidade do mesmo bloco para serviços como OS_InitLock
    /// e PXI; não é uma cópia independente do conteúdo guest.
    #[must_use]
    pub fn os_system_work(&self) -> Arc<OsSystemWork> {
        Arc::clone(&self.system_work)
    }

    /// Cria um handle compartilhado para o dispatcher de recepção PXI.
    #[must_use]
    pub fn pxi_receive_service(&self) -> PxiReceiveService {
        PxiReceiveService {
            transport: Arc::clone(&self.pxi_transport),
            callbacks: Arc::clone(&self.pxi_receive_callbacks),
            system_work: Arc::clone(&self.system_work),
            ipc_sync: self.pxi_ipc_sync.clone(),
            initialized: Arc::clone(&self.pxi_initialized),
            rtc_device: Arc::clone(&self.pxi_rtc_device),
            pm_device: Arc::clone(&self.pxi_pm_device),
            touch_panel_device: Arc::clone(&self.pxi_touch_panel_device),
            input_device: Arc::clone(&self.input_device),
        }
    }

    /// Vincula os símbolos C de PXI ao estado desta sessão durante uma chamada nativa.
    ///
    /// O guarda deve permanecer vivo por toda a chamada C que possa registrar ou
    /// consultar callbacks PXI. A vinculação é local à thread e suporta escopos
    /// aninhados; ela não transforma a sessão em estado global do processo.
    #[must_use = "mantenha o guarda vivo enquanto o código C original puder chamar PXI"]
    pub fn bind_pxi_c_api(&self, domain: GuestMemoryDomain) -> crate::pxi_ffi::PxiApiBindingGuard {
        crate::pxi_ffi::bind_pxi_api(self.pxi_receive_service(), domain)
    }

    /// Executa uma chamada C síncrona com os símbolos PXI vinculados a esta sessão.
    ///
    /// O guarda é removido ao sair da closure, inclusive em retorno antecipado ou
    /// panic. Para executar código de jogo que pode chamar PXI ao longo de vários
    /// frames, mantenha `bind_pxi_c_api` vivo durante todo esse intervalo.
    pub fn with_pxi_c_api<R>(&self, domain: GuestMemoryDomain, operation: impl FnOnce() -> R) -> R {
        let _binding = self.bind_pxi_c_api(domain);
        operation()
    }

    /// Vincula a tradução C de endereços guest à memória desta sessão.
    ///
    /// O guarda mantém o borrow exclusivo da sessão e é local à thread. O C
    /// deve usar Arkeon_DsPtr somente enquanto o guarda estiver vivo e passar
    /// tamanho/alinhamento do tipo acessado; ponteiros retornados não podem
    /// escapar do escopo nem ser guardados por serviços assíncronos.
    #[must_use = "mantenha o guarda vivo durante o código C que traduz endereços guest"]
    pub fn bind_ds_address_c_api(
        &mut self,
        domain: GuestMemoryDomain,
    ) -> crate::ds_address_ffi::DsAddressApiBindingGuard<'_> {
        crate::ds_address_ffi::bind_ds_address_api(self, domain)
    }

    /// Vincula OS_InitException e as APIs C de handler de exceção à sessão guest.
    #[must_use = "mantenha o binding vivo durante as chamadas C de exceção"]
    pub fn bind_os_exception_c_api(
        &mut self,
    ) -> crate::os_exception_ffi::OsExceptionApiBindingGuard<'_> {
        crate::os_exception_ffi::bind_os_exception_api(self)
    }

    /// Executa uma chamada C síncrona com o serviço de exceção desta sessão vinculado.
    pub fn with_os_exception_c_api<R>(&mut self, operation: impl FnOnce() -> R) -> R {
        let _binding = self.bind_os_exception_c_api();
        operation()
    }

    /// Vincula OS_InitThread e OS_IsThreadAvailable à sessão guest atual.
    #[must_use = "mantenha o binding vivo durante as chamadas C de thread"]
    pub fn bind_os_thread_c_api(&mut self) -> crate::os_thread_ffi::OsThreadApiBindingGuard<'_> {
        crate::os_thread_ffi::bind_os_thread_api(self)
    }

    /// Executa uma operação enquanto o scheduler desta sessão está vinculado.
    pub fn with_os_thread_c_api<R>(&mut self, operation: impl FnOnce() -> R) -> R {
        let _binding = self.bind_os_thread_c_api();
        operation()
    }

    /// Vincula os símbolos C OS_InitVAlarm e OS_IsVAlarmAvailable à sessão.
    #[must_use = "mantenha o binding vivo durante as chamadas C VAlarm"]
    pub fn bind_v_alarm_c_api(&mut self) -> crate::v_alarm_ffi::VAlarmApiBindingGuard<'_> {
        crate::v_alarm_ffi::bind_v_alarm_api(self)
    }

    /// Executa uma operação enquanto o estado VAlarm desta sessão está vinculado.
    pub fn with_v_alarm_c_api<R>(&mut self, operation: impl FnOnce() -> R) -> R {
        let _binding = self.bind_v_alarm_c_api();
        operation()
    }

    /// Vincula os símbolos C OSi_* de exclusividade VRAM à sessão atual.
    #[must_use = "mantenha o binding vivo durante as chamadas OSi_*"]
    pub fn bind_vram_exclusive_c_api(
        &mut self,
    ) -> crate::vram_exclusive_ffi::VramExclusiveApiBindingGuard<'_> {
        crate::vram_exclusive_ffi::bind_vram_exclusive_api(self)
    }

    /// Executa uma operação C/Rust enquanto os locks VRAM desta sessão estão vinculados.
    pub fn with_vram_exclusive_c_api<R>(&mut self, operation: impl FnOnce() -> R) -> R {
        let _binding = self.bind_vram_exclusive_c_api();
        operation()
    }

    /// Vincula a ABI C de MI_Init ao estado MMIO desta sessão ARM9.
    ///
    /// O guarda mantém o borrow mutável exclusivo enquanto o serviço lê e
    /// atualiza WRAMCNT e DMA0CNT. O símbolo MI_Init não executa DMA.
    #[must_use = "mantenha o binding vivo durante a chamada C MI_Init"]
    pub fn bind_mi_c_api(&mut self) -> crate::mi_ffi::MiApiBindingGuard<'_> {
        crate::mi_ffi::bind_mi_api(self)
    }

    /// Executa MI_Init com o MMIO guest desta sessão vinculado.
    pub fn with_mi_c_api<R>(&mut self, operation: impl FnOnce() -> R) -> R {
        let _binding = self.bind_mi_c_api();
        operation()
    }

    /// Vincula os símbolos C do checker IRQ à memória guest desta sessão.
    ///
    /// O borrow mutável impede acessos concorrentes pelo host durante a chamada
    /// C; o guarda é local à thread e não pode sobreviver à sessão emprestada.
    #[must_use = "mantenha o guarda vivo enquanto o código C original puder consultar a pilha IRQ"]
    pub fn bind_platinum_irq_stack_c_api(
        &mut self,
    ) -> crate::platinum_irq_stack_ffi::PlatinumIrqStackApiBindingGuard<'_> {
        crate::platinum_irq_stack_ffi::bind_platinum_irq_stack_api(self)
    }

    /// Executa uma chamada C síncrona com os símbolos do checker IRQ vinculados.
    ///
    /// Esta forma é apropriada para uma chamada de inicialização ou de frame que
    /// possa chamar OS_SetIrqStackChecker, OS_SetIrqStackWarningOffset ou
    /// OS_GetIrqStackStatus. O vínculo é removido inclusive em panic.
    pub fn with_platinum_irq_stack_c_api<R>(&mut self, operation: impl FnOnce() -> R) -> R {
        let _binding = self.bind_platinum_irq_stack_c_api();
        operation()
    }

    /// Instala no scheduler o peer ARM7 que compartilha o IPCSYNC desta sessão.
    ///
    /// Depois da instalação, o símbolo C OS_RestoreInterrupts pode entregar
    /// um passo ao peer somente quando a thread host atual estiver vinculada
    /// ao mesmo OsThreadHostRuntime e possuir o run-token.
    pub fn install_arm7_startup_peer(
        &self,
        runtime: &OsThreadHostRuntime,
    ) -> Result<(), OsThreadSchedulerError> {
        runtime.install_arm7_peer(PxiArm7StartupPeer::new(self.pxi_ipc_sync.clone()))
    }

    /// Registra ou remove o callback de recepção PXI deste endpoint.
    ///
    /// O estado é separado por processador, como a tabela estática do SDK.
    /// O método atualiza o bit correspondente no OSSystemWork compartilhado.
    pub fn set_pxi_receive_callback(
        &self,
        domain: GuestMemoryDomain,
        tag: u8,
        callback: Option<PxiReceiveCallback>,
    ) -> Result<(), PxiMessageError> {
        self.pxi_receive_service()
            .set_callback(domain, tag, callback)
    }

    /// Consulta se o endpoint possui callback registrado para a tag informada.
    pub fn pxi_is_callback_ready(
        &self,
        domain: GuestMemoryDomain,
        tag: u8,
    ) -> Result<bool, PxiMessageError> {
        self.pxi_receive_service().is_callback_ready(domain, tag)
    }

    /// Máscara de callbacks registrados para o endpoint selecionado.
    #[must_use]
    pub fn pxi_callback_ready_mask(&self, domain: GuestMemoryDomain) -> u32 {
        self.pxi_receive_service().callback_ready_mask(domain)
    }

    /// Retira e trata uma mensagem da FIFO de recepção deste processador.
    pub fn dispatch_one_pxi_message(
        &self,
        domain: GuestMemoryDomain,
    ) -> Result<PxiDispatchOutcome, GuestMemoryError> {
        self.pxi_receive_service().dispatch_one(domain)
    }

    /// Drena até a profundidade física da FIFO, como o handler PXI do NitroSDK.
    pub fn dispatch_pending_pxi_messages(
        &self,
        domain: GuestMemoryDomain,
    ) -> Result<Vec<PxiDispatchOutcome>, GuestMemoryError> {
        self.pxi_receive_service().dispatch_pending(domain)
    }

    /// Executa uma única vez o handshake OS_InitLock com os backings desta sessão.
    ///
    /// Usa o mesmo OSSystemWork e MI_EXMEMCNT observados pelos acessos MMIO
    /// guest. O peer ARM7 atende somente o protocolo de inicialização; esta
    /// chamada não executa firmware nem o código original de NitroMain.
    pub fn initialize_os_lock_pair_with_host_peer(
        &mut self,
        step_limit: u32,
    ) -> Result<OsInitLockPairReport, OsInitLockPairError> {
        if self.os_init_lock_pair_attempted {
            return Err(OsInitLockPairError::AlreadyAttempted);
        }
        self.os_init_lock_pair_attempted = true;
        let report =
            run_host_os_init_lock_peer_pair(&self.system_work, &mut self.mi_exmemcnt, step_limit)?;
        self.os_init_lock_pair_complete = true;
        Ok(report)
    }

    /// Informa se o handshake de lock dos dois processadores terminou.
    #[must_use]
    pub const fn os_init_lock_pair_complete(&self) -> bool {
        self.os_init_lock_pair_complete
    }

    /// Permite que o estado cooperativo de OS_InitLock use o registrador da
    /// sessão em vez de um adapter independente. ARM9 e ARM7 leem/escrevem o
    /// Retorna o deslocamento de aviso configurado para a pilha IRQ desta sessão.
    ///
    /// Zero mantém o marcador intermediário desabilitado, como no estado inicial Nitro.
    #[must_use]
    pub(crate) const fn irq_stack_warning_offset(&self) -> u32 {
        self.irq_stack_warning_offset
    }

    /// Atualiza o deslocamento de aviso depois que o marcador guest foi gravado.
    pub(crate) fn set_irq_stack_warning_offset(&mut self, offset: u32) {
        self.irq_stack_warning_offset = offset;
    }

    /// mesmo backing de 16 bits pelo endereço guest 0x04000204.
    pub fn mi_exmemcnt_register_mut(&mut self) -> &mut MiExMemcntRegister {
        &mut self.mi_exmemcnt
    }

    /// Quantidade total de regiões ARM9 e ARM7 alocadas nesta sessão.
    #[must_use]
    pub fn region_count(&self) -> usize {
        self.arm9_memory.region_count() + self.arm7_memory.region_count()
    }

    fn overlaps_specialized_guest_backing(
        &self,
        guest_address: GuestAddress,
        access_size: usize,
    ) -> Result<bool, GuestMemoryError> {
        let requested = GuestAddressRange::new(guest_address, access_size)?;

        if self
            .display_memory
            .overlaps_guest_access(guest_address.get(), access_size)
        {
            return Ok(true);
        }

        // Toda a janela 0x04xxxxxx é I/O, não backing de RAM. Os demais
        // intervalos são dispositivos/serviços que têm armazenamento próprio.
        let specialized_ranges = [
            (0x0400_0000, 0x0100_0000),
            (SHARED_WRAM_GUEST_BASE, SHARED_WRAM_WINDOW_BYTES),
            (VRAM_CPU_ADDRESS_BASE, VRAM_CPU_WINDOW_BYTES),
            (HW_BUTTON_XY_BUFFER_ADDRESS, 6),
            (HW_MAIN_MEM_SYSTEM_ADDRESS, OS_SYSTEM_WORK_SIZE),
            (
                HW_LOCK_ID_FLAG_MAIN_ADDRESS,
                (HW_SHARED_LOCK_BUFFER_END - HW_LOCK_ID_FLAG_MAIN_ADDRESS) as usize,
            ),
        ];

        for (start, length) in specialized_ranges {
            let device_range = GuestAddressRange::new(GuestAddress::new(start), length)?;
            if requested.overlaps(device_range) {
                return Ok(true);
            }
        }

        Ok(false)
    }

    fn read_mmio(
        &self,
        domain: GuestMemoryDomain,
        guest_address: GuestAddress,
        destination: &mut [u8],
    ) -> Result<bool, GuestMemoryError> {
        let requested = GuestAddressRange::new(guest_address, destination.len())?;

        if self
            .geometry_fifo
            .overlaps_hardware_mmio(guest_address.get(), destination.len())
        {
            if domain != GuestMemoryDomain::Arm9
                || !self
                    .geometry_fifo
                    .read_hardware_mmio(guest_address.get(), destination)
            {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }

        let shared_wram_range = GuestAddressRange::new(
            GuestAddress::new(SHARED_WRAM_GUEST_BASE),
            SHARED_WRAM_WINDOW_BYTES,
        )?;
        if requested.overlaps(shared_wram_range) {
            let wram_control = self.vram_memory.control_registers().wram_control();
            if !shared_wram_range.contains(requested)
                || !self.shared_wram.read_guest(
                    wram_control,
                    mi_processor(domain),
                    guest_address.get(),
                    destination,
                )
            {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }

        let dma_range = GuestAddressRange::new(
            GuestAddress::new(arkeon_ds_services::DMA_REGISTER_BASE),
            arkeon_ds_services::DMA_REGISTER_BYTES,
        )?;
        if requested.overlaps(dma_range) {
            let registers = match domain {
                GuestMemoryDomain::Arm9 => &self.dma_registers[0],
                GuestMemoryDomain::Arm7 => &self.dma_registers[1],
            };
            if !dma_range.contains(requested)
                || !registers.read_guest(guest_address.get(), destination)
            {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }

        let gxfifo_range = GuestAddressRange::new(
            GuestAddress::new(GX_GXFIFO_ADDRESS_BASE),
            (GX_GXFIFO_ADDRESS_END - GX_GXFIFO_ADDRESS_BASE) as usize,
        )?;
        let command_ports_range = GuestAddressRange::new(
            GuestAddress::new(GX_COMMAND_PORTS_ADDRESS_BASE),
            (GX_COMMAND_PORTS_ADDRESS_END - GX_COMMAND_PORTS_ADDRESS_BASE) as usize,
        )?;
        if requested.overlaps(gxfifo_range) || requested.overlaps(command_ports_range) {
            return Err(GuestMemoryError::UnsupportedMmioAccess {
                address: guest_address,
                length: requested.len(),
            });
        }
        let position_result_range =
            GuestAddressRange::new(GuestAddress::new(GX_POSITION_TEST_RESULT_ADDRESS), 16)?;
        if requested.overlaps(position_result_range) {
            if domain != GuestMemoryDomain::Arm9 || !position_result_range.contains(requested) {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            let words = self.geometry_fifo.position_test_result();
            let mut bytes = [0_u8; 16];
            for (index, word) in words.into_iter().enumerate() {
                bytes[index * 4..index * 4 + 4].copy_from_slice(&word.to_le_bytes());
            }
            let offset = (guest_address.get() - GX_POSITION_TEST_RESULT_ADDRESS) as usize;
            destination.copy_from_slice(&bytes[offset..offset + destination.len()]);
            return Ok(true);
        }

        let vector_result_range =
            GuestAddressRange::new(GuestAddress::new(GX_VECTOR_TEST_RESULT_ADDRESS), 6)?;
        if requested.overlaps(vector_result_range) {
            if domain != GuestMemoryDomain::Arm9 || !vector_result_range.contains(requested) {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            let words = self.geometry_fifo.vector_test_result();
            let mut bytes = [0_u8; 6];
            for (index, word) in words.into_iter().enumerate() {
                bytes[index * 2..index * 2 + 2].copy_from_slice(&word.to_le_bytes());
            }
            let offset = (guest_address.get() - GX_VECTOR_TEST_RESULT_ADDRESS) as usize;
            destination.copy_from_slice(&bytes[offset..offset + destination.len()]);
            return Ok(true);
        }

        let gx_status_range = GuestAddressRange::new(GuestAddress::new(GX_STATUS_ADDRESS), 4)?;
        if requested.overlaps(gx_status_range) {
            if domain != GuestMemoryDomain::Arm9 || requested != gx_status_range {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            destination.copy_from_slice(&self.geometry_fifo.gx_status().to_le_bytes());
            return Ok(true);
        }

        if self
            .display_memory
            .overlaps_guest_access(guest_address.get(), destination.len())
        {
            if !self
                .display_memory
                .read_guest(guest_address.get(), destination)
            {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }

        let vram_cpu_range = GuestAddressRange::new(
            GuestAddress::new(VRAM_CPU_ADDRESS_BASE),
            VRAM_CPU_WINDOW_BYTES,
        )?;
        if requested.overlaps(vram_cpu_range) {
            if !vram_cpu_range.contains(requested)
                || !self
                    .vram_memory
                    .read_guest(guest_address.get(), destination)
            {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }

        let vram_control_range = GuestAddressRange::new(
            GuestAddress::new(VRAMCNT_REGISTER_BASE),
            VRAM_CONTROL_REGISTER_BYTES,
        )?;
        if requested.overlaps(vram_control_range) {
            if !vram_control_range.contains(requested) {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            let offset = (guest_address.get() - VRAMCNT_REGISTER_BASE) as usize;
            if !self.vram_memory.read_control_bytes(offset, destination) {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }

        let keyinput_range = GuestAddressRange::new(
            GuestAddress::new(HW_KEYINPUT_REGISTER_ADDRESS),
            std::mem::size_of::<u16>(),
        )?;
        if requested.overlaps(keyinput_range) {
            if !keyinput_range.contains(requested) {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            let snapshot = self
                .input_device
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .snapshot();
            let bytes = snapshot.keyinput.to_le_bytes();
            let offset = (guest_address.get() - HW_KEYINPUT_REGISTER_ADDRESS) as usize;
            destination.copy_from_slice(&bytes[offset..offset + destination.len()]);
            return Ok(true);
        }

        let input_buffer =
            GuestAddressRange::new(GuestAddress::new(HW_BUTTON_XY_BUFFER_ADDRESS), 6)?;
        if requested.overlaps(input_buffer) {
            if !input_buffer.contains(requested) {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            let snapshot = self
                .input_device
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .snapshot();
            let image = snapshot.shared_buffer_bytes();
            let offset = (guest_address.get() - HW_BUTTON_XY_BUFFER_ADDRESS) as usize;
            destination.copy_from_slice(&image[offset..offset + destination.len()]);
            return Ok(true);
        }
        let system_work = GuestAddressRange::new(
            GuestAddress::new(HW_MAIN_MEM_SYSTEM_ADDRESS),
            OS_SYSTEM_WORK_SIZE,
        )?;
        let lock_storage = GuestAddressRange::new(
            GuestAddress::new(HW_LOCK_ID_FLAG_MAIN_ADDRESS),
            (HW_SHARED_LOCK_BUFFER_END - HW_LOCK_ID_FLAG_MAIN_ADDRESS) as usize,
        )?;
        let has_specialized_system_work_access = requested.overlaps(lock_storage)
            || [
                HW_PXI_HANDLE_CHECKER_MAIN_ADDRESS,
                HW_PXI_HANDLE_CHECKER_SUB_ADDRESS,
            ]
            .iter()
            .any(|address| {
                GuestAddressRange::new(GuestAddress::new(*address), std::mem::size_of::<u32>())
                    .is_ok_and(|range| requested.overlaps(range))
            });
        if requested.overlaps(system_work) && !has_specialized_system_work_access {
            if !self
                .system_work
                .read_guest_memory(guest_address.get(), destination)
            {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }
        if requested.overlaps(lock_storage) {
            if !self
                .system_work
                .read_guest_lock_storage(guest_address.get(), destination)
            {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }

        for (endpoint, address) in [
            (OsPxiEndpoint::Arm9, HW_PXI_HANDLE_CHECKER_MAIN_ADDRESS),
            (OsPxiEndpoint::Arm7, HW_PXI_HANDLE_CHECKER_SUB_ADDRESS),
        ] {
            let checker =
                GuestAddressRange::new(GuestAddress::new(address), std::mem::size_of::<u32>())?;
            if requested.overlaps(checker) {
                if requested != checker {
                    return Err(GuestMemoryError::UnsupportedMmioAccess {
                        address: guest_address,
                        length: requested.len(),
                    });
                }
                destination.copy_from_slice(
                    &self
                        .system_work
                        .pxi_callback_checker(endpoint)
                        .to_le_bytes(),
                );
                return Ok(true);
            }
        }

        let pxi_sync = GuestAddressRange::new(
            GuestAddress::new(PXI_INTF_GUEST_ADDRESS),
            std::mem::size_of::<u16>(),
        )?;
        if requested.overlaps(pxi_sync) {
            if requested != pxi_sync {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            let value = match domain {
                GuestMemoryDomain::Arm9 => self.pxi_ipc_sync.read_arm9_subpintf(),
                GuestMemoryDomain::Arm7 => self.pxi_ipc_sync.read_arm7_mainpintf(),
            };
            destination.copy_from_slice(&value.to_le_bytes());
            return Ok(true);
        }

        let pxi_control = GuestAddressRange::new(
            GuestAddress::new(PXI_IPCFIFOCNT_GUEST_ADDRESS),
            std::mem::size_of::<u16>(),
        )?;
        if requested.overlaps(pxi_control) {
            if requested != pxi_control {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            let processor = pxi_processor(domain);
            let transport = self
                .pxi_transport
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            destination.copy_from_slice(
                &transport
                    .status_for(processor)
                    .register_value()
                    .to_le_bytes(),
            );
            return Ok(true);
        }

        let pxi_send = GuestAddressRange::new(
            GuestAddress::new(PXI_SEND_FIFO_GUEST_ADDRESS),
            std::mem::size_of::<u32>(),
        )?;
        if requested.overlaps(pxi_send) {
            if requested != pxi_send {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            // Nitro's send register is write-triggered and is consumed by the
            // FIFO device; the host register window reads back as zero.
            destination.copy_from_slice(&0_u32.to_le_bytes());
            return Ok(true);
        }

        let pxi_receive = GuestAddressRange::new(
            GuestAddress::new(PXI_RECV_FIFO_GUEST_ADDRESS),
            std::mem::size_of::<u32>(),
        )?;
        if requested.overlaps(pxi_receive) {
            if requested != pxi_receive {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }

            let processor = pxi_processor(domain);
            let mut transport = self
                .pxi_transport
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let message = match domain {
                GuestMemoryDomain::Arm9 => transport.receive_for_arm9(),
                GuestMemoryDomain::Arm7 => transport.receive_for_arm7(),
            }
            .map_err(GuestMemoryError::PxiTransport)?;
            destination.copy_from_slice(&message.encode().to_le_bytes());

            // When ARM7 consumes the last ARM9 word, a requested send-empty
            // interrupt belongs to the ARM9's local interrupt controller.
            if processor == PxiProcessor::Arm7
                && transport.send_irq_requested_for(PxiProcessor::Arm9)
            {
                super::os_irq_ffi::raise_host_irq_request(arkeon_ds_services::IrqMask::new(
                    super::os_irq_ffi::OS_IE_FIFO_SEND,
                ));
            }
            return Ok(true);
        }

        let mi_exmemcnt_register = GuestAddressRange::new(
            GuestAddress::new(MI_EXMEMCNT_GUEST_ADDRESS),
            std::mem::size_of::<u16>(),
        )?;
        if requested.overlaps(mi_exmemcnt_register) {
            if requested != mi_exmemcnt_register {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }

            destination.copy_from_slice(&self.mi_exmemcnt.read().to_le_bytes());
            return Ok(true);
        }

        Ok(false)
    }

    fn write_mmio(
        &mut self,
        domain: GuestMemoryDomain,
        guest_address: GuestAddress,
        source: &[u8],
    ) -> Result<bool, GuestMemoryError> {
        let requested = GuestAddressRange::new(guest_address, source.len())?;

        if self
            .geometry_fifo
            .overlaps_hardware_mmio(guest_address.get(), source.len())
        {
            if domain != GuestMemoryDomain::Arm9
                || !self
                    .geometry_fifo
                    .write_hardware_mmio(guest_address.get(), source)
            {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }

        let shared_wram_range = GuestAddressRange::new(
            GuestAddress::new(SHARED_WRAM_GUEST_BASE),
            SHARED_WRAM_WINDOW_BYTES,
        )?;
        if requested.overlaps(shared_wram_range) {
            let wram_control = self.vram_memory.control_registers().wram_control();
            if !shared_wram_range.contains(requested)
                || !self.shared_wram.write_guest(
                    wram_control,
                    mi_processor(domain),
                    guest_address.get(),
                    source,
                )
            {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }

        let dma_range = GuestAddressRange::new(
            GuestAddress::new(arkeon_ds_services::DMA_REGISTER_BASE),
            arkeon_ds_services::DMA_REGISTER_BYTES,
        )?;
        if requested.overlaps(dma_range) {
            let registers = match domain {
                GuestMemoryDomain::Arm9 => &mut self.dma_registers[0],
                GuestMemoryDomain::Arm7 => &mut self.dma_registers[1],
            };
            if !dma_range.contains(requested) || !registers.write_guest(guest_address.get(), source)
            {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }

        let gxfifo_range = GuestAddressRange::new(
            GuestAddress::new(GX_GXFIFO_ADDRESS_BASE),
            (GX_GXFIFO_ADDRESS_END - GX_GXFIFO_ADDRESS_BASE) as usize,
        )?;
        if requested.overlaps(gxfifo_range) {
            if domain != GuestMemoryDomain::Arm9
                || !gxfifo_range.contains(requested)
                || source.len() != 4
                || guest_address.get() & 3 != 0
            {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            let value = u32::from_le_bytes([source[0], source[1], source[2], source[3]]);
            self.geometry_fifo
                .write_direct_word(value)
                .map_err(GuestMemoryError::GeometryFifo)?;
            return Ok(true);
        }

        let command_ports_range = GuestAddressRange::new(
            GuestAddress::new(GX_COMMAND_PORTS_ADDRESS_BASE),
            (GX_COMMAND_PORTS_ADDRESS_END - GX_COMMAND_PORTS_ADDRESS_BASE) as usize,
        )?;
        if requested.overlaps(command_ports_range) {
            if domain != GuestMemoryDomain::Arm9
                || !command_ports_range.contains(requested)
                || source.len() != 4
                || guest_address.get() & 3 != 0
            {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            let value = u32::from_le_bytes([source[0], source[1], source[2], source[3]]);
            let opcode = ((guest_address.get() - GX_COMMAND_PORTS_ADDRESS_BASE) / 4) as u8 + 0x10;
            self.geometry_fifo
                .write_command_port(opcode, value)
                .map_err(GuestMemoryError::GeometryFifo)?;
            return Ok(true);
        }

        let position_result_range =
            GuestAddressRange::new(GuestAddress::new(GX_POSITION_TEST_RESULT_ADDRESS), 16)?;
        let vector_result_range =
            GuestAddressRange::new(GuestAddress::new(GX_VECTOR_TEST_RESULT_ADDRESS), 6)?;
        if requested.overlaps(position_result_range) || requested.overlaps(vector_result_range) {
            return Err(GuestMemoryError::UnsupportedMmioAccess {
                address: guest_address,
                length: requested.len(),
            });
        }

        let gx_status_range = GuestAddressRange::new(GuestAddress::new(GX_STATUS_ADDRESS), 4)?;
        if requested.overlaps(gx_status_range) {
            if domain != GuestMemoryDomain::Arm9 || requested != gx_status_range {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            let value = u32::from_le_bytes([source[0], source[1], source[2], source[3]]);
            self.geometry_fifo.write_gx_status(value);
            return Ok(true);
        }

        if self
            .display_memory
            .overlaps_guest_access(guest_address.get(), source.len())
        {
            if !self.display_memory.write_guest(guest_address.get(), source) {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }

        let vram_cpu_range = GuestAddressRange::new(
            GuestAddress::new(VRAM_CPU_ADDRESS_BASE),
            VRAM_CPU_WINDOW_BYTES,
        )?;
        if requested.overlaps(vram_cpu_range) {
            if !vram_cpu_range.contains(requested)
                || !self.vram_memory.write_guest(guest_address.get(), source)
            {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }

        let vram_control_range = GuestAddressRange::new(
            GuestAddress::new(VRAMCNT_REGISTER_BASE),
            VRAM_CONTROL_REGISTER_BYTES,
        )?;
        if requested.overlaps(vram_control_range) {
            if !vram_control_range.contains(requested) {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            let offset = (guest_address.get() - VRAMCNT_REGISTER_BASE) as usize;
            if !self.vram_memory.write_control_bytes(offset, source) {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }

        let keyinput_range = GuestAddressRange::new(
            GuestAddress::new(HW_KEYINPUT_REGISTER_ADDRESS),
            std::mem::size_of::<u16>(),
        )?;
        if requested.overlaps(keyinput_range) {
            if !keyinput_range.contains(requested) {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }
        let system_work = GuestAddressRange::new(
            GuestAddress::new(HW_MAIN_MEM_SYSTEM_ADDRESS),
            OS_SYSTEM_WORK_SIZE,
        )?;
        let lock_storage = GuestAddressRange::new(
            GuestAddress::new(HW_LOCK_ID_FLAG_MAIN_ADDRESS),
            (HW_SHARED_LOCK_BUFFER_END - HW_LOCK_ID_FLAG_MAIN_ADDRESS) as usize,
        )?;
        let has_specialized_system_work_access = requested.overlaps(lock_storage)
            || [
                HW_PXI_HANDLE_CHECKER_MAIN_ADDRESS,
                HW_PXI_HANDLE_CHECKER_SUB_ADDRESS,
            ]
            .iter()
            .any(|address| {
                GuestAddressRange::new(GuestAddress::new(*address), std::mem::size_of::<u32>())
                    .is_ok_and(|range| requested.overlaps(range))
            });
        if requested.overlaps(system_work) && !has_specialized_system_work_access {
            if !self
                .system_work
                .write_guest_memory(guest_address.get(), source)
            {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }
        if requested.overlaps(lock_storage) {
            if !self
                .system_work
                .write_guest_lock_storage(guest_address.get(), source)
            {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            return Ok(true);
        }

        for (endpoint, address) in [
            (OsPxiEndpoint::Arm9, HW_PXI_HANDLE_CHECKER_MAIN_ADDRESS),
            (OsPxiEndpoint::Arm7, HW_PXI_HANDLE_CHECKER_SUB_ADDRESS),
        ] {
            let checker =
                GuestAddressRange::new(GuestAddress::new(address), std::mem::size_of::<u32>())?;
            if requested.overlaps(checker) {
                if requested != checker {
                    return Err(GuestMemoryError::UnsupportedMmioAccess {
                        address: guest_address,
                        length: requested.len(),
                    });
                }
                let value = u32::from_le_bytes([source[0], source[1], source[2], source[3]]);
                self.system_work.set_pxi_callback_checker(endpoint, value);
                return Ok(true);
            }
        }

        let pxi_sync = GuestAddressRange::new(
            GuestAddress::new(PXI_INTF_GUEST_ADDRESS),
            std::mem::size_of::<u16>(),
        )?;
        if requested.overlaps(pxi_sync) {
            if requested != pxi_sync {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            let value = u16::from_le_bytes([source[0], source[1]]);
            match domain {
                GuestMemoryDomain::Arm9 => self.pxi_ipc_sync.write_arm9_subpintf(value),
                GuestMemoryDomain::Arm7 => self.pxi_ipc_sync.write_arm7_mainpintf(value),
            }
            return Ok(true);
        }

        let pxi_control = GuestAddressRange::new(
            GuestAddress::new(PXI_IPCFIFOCNT_GUEST_ADDRESS),
            std::mem::size_of::<u16>(),
        )?;
        if requested.overlaps(pxi_control) {
            if requested != pxi_control {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            let processor = pxi_processor(domain);
            let value = u16::from_le_bytes([source[0], source[1]]);
            let mut transport = self
                .pxi_transport
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            transport.write_control(processor, value);
            if domain == GuestMemoryDomain::Arm9
                && transport.receive_irq_requested_for(PxiProcessor::Arm9)
            {
                super::os_irq_ffi::raise_host_irq_request(arkeon_ds_services::IrqMask::new(
                    super::os_irq_ffi::OS_IE_FIFO_RECV,
                ));
            }
            return Ok(true);
        }

        let pxi_send = GuestAddressRange::new(
            GuestAddress::new(PXI_SEND_FIFO_GUEST_ADDRESS),
            std::mem::size_of::<u32>(),
        )?;
        if requested.overlaps(pxi_send) {
            if requested != pxi_send {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            let processor = pxi_processor(domain);
            let message = PxiMessage::decode(u32::from_le_bytes([
                source[0], source[1], source[2], source[3],
            ]));
            let mut transport = self
                .pxi_transport
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match domain {
                GuestMemoryDomain::Arm9 => transport.send_from_arm9(message),
                GuestMemoryDomain::Arm7 => transport.send_from_arm7(message),
            }
            .map_err(GuestMemoryError::PxiTransport)?;
            if processor == PxiProcessor::Arm7
                && transport.receive_irq_requested_for(PxiProcessor::Arm9)
            {
                // Match Nitro/Eidos behavior: latch IRQ 18 only. The host IRQ
                // dispatcher delivers the registered callback at its normal
                // interrupt boundary, never from inside the FIFO MMIO store.
                super::os_irq_ffi::raise_host_irq_request(arkeon_ds_services::IrqMask::new(
                    super::os_irq_ffi::OS_IE_FIFO_RECV,
                ));
            }
            return Ok(true);
        }

        let pxi_receive = GuestAddressRange::new(
            GuestAddress::new(PXI_RECV_FIFO_GUEST_ADDRESS),
            std::mem::size_of::<u32>(),
        )?;
        if requested.overlaps(pxi_receive) {
            return Err(GuestMemoryError::UnsupportedMmioAccess {
                address: guest_address,
                length: requested.len(),
            });
        }

        let mi_exmemcnt_register = GuestAddressRange::new(
            GuestAddress::new(MI_EXMEMCNT_GUEST_ADDRESS),
            std::mem::size_of::<u16>(),
        )?;
        if requested.overlaps(mi_exmemcnt_register) {
            if requested != mi_exmemcnt_register {
                return Err(GuestMemoryError::UnsupportedMmioAccess {
                    address: guest_address,
                    length: requested.len(),
                });
            }
            self.mi_exmemcnt
                .write(u16::from_le_bytes([source[0], source[1]]));
            return Ok(true);
        }

        Ok(false)
    }

    fn memory_for_domain(&self, domain: GuestMemoryDomain) -> &GuestMemoryMap<'static> {
        match domain {
            GuestMemoryDomain::Arm9 => &self.arm9_memory,
            GuestMemoryDomain::Arm7 => &self.arm7_memory,
        }
    }

    fn memory_for_domain_mut(&mut self, domain: GuestMemoryDomain) -> &mut GuestMemoryMap<'static> {
        match domain {
            GuestMemoryDomain::Arm9 => &mut self.arm9_memory,
            GuestMemoryDomain::Arm7 => &mut self.arm7_memory,
        }
    }

    /// Quantidade atual de bytes reservados pela sessão.
    #[must_use]
    pub const fn allocated_bytes(&self) -> usize {
        self.allocated_bytes
    }

    /// Capacidade total configurada para a sessão.
    #[must_use]
    pub const fn maximum_total_bytes(&self) -> usize {
        self.maximum_total_bytes
    }

    /// Capacidade máxima configurada para uma única região.
    #[must_use]
    pub const fn maximum_region_bytes(&self) -> usize {
        self.maximum_region_bytes
    }
}

#[cfg(test)]
mod tests {
    use arkeon_ds_services::{
        HW_INIT_LOCK_BUFFER_ADDRESS, IrqMask, MiProcessor, PXI_FIFO_DEPTH, PxiArm7StartupPeer,
        PxiDispatchOutcome, PxiHandshakePeer, PxiMessage, PxiTransportError,
    };

    use super::{
        GuestAddress, GuestAddressRange, GuestMemoryDomain, GuestMemoryError, GuestMemoryMap,
        GuestMemoryRegionId, GuestMemorySession, HW_LOCK_ID_FLAG_MAIN_ADDRESS,
        HW_MAIN_MEM_SYSTEM_ADDRESS, HW_PXI_HANDLE_CHECKER_MAIN_ADDRESS,
        HW_PXI_HANDLE_CHECKER_SUB_ADDRESS, HW_SHARED_LOCK_BUFFER_END, MI_EXMEMCNT_GUEST_ADDRESS,
        PLATINUM_ARM9_MAIN_RAM_BASE, PLATINUM_ARM9_MAIN_RAM_END, PXI_INTF_GUEST_ADDRESS,
        PXI_IPCFIFOCNT_GUEST_ADDRESS, PXI_RECV_FIFO_GUEST_ADDRESS, PXI_SEND_FIFO_GUEST_ADDRESS,
        VRAMCNT_REGISTER_BASE,
    };
    use crate::os_irq_ffi::{
        OS_IE_FIFO_RECV, OS_IE_FIFO_SEND, clear_host_irq_requests, pending_host_irq_requests,
    };

    #[test]
    fn shared_backing_handle_aliases_the_guest_main_ram_region() {
        let main_ram_bytes = (PLATINUM_ARM9_MAIN_RAM_END - PLATINUM_ARM9_MAIN_RAM_BASE) as usize;
        let mut session = GuestMemorySession::new(main_ram_bytes, main_ram_bytes);
        let region = session
            .allocate_arm9_main_ram()
            .expect("alocar Main RAM para o alias compartilhado");
        let shared = session
            .shared_backing(GuestMemoryDomain::Arm9, region)
            .expect("obter handle do backing da região guest");
        let arena_view = shared
            .subrange(0x200, 0x100)
            .expect("criar subfaixa da mesma Main RAM");

        arena_view
            .with_bytes_mut(|bytes| bytes[0x25] = 0xD7)
            .expect("escrever pela vista da arena");

        let mut guest_probe = [0_u8; 1];
        session
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(PLATINUM_ARM9_MAIN_RAM_BASE + 0x225),
                &mut guest_probe,
            )
            .expect("ler o mesmo byte pelo mapa guest");
        assert_eq!(guest_probe, [0xD7]);
    }

    #[test]
    fn session_allocates_zeroed_arm9_main_ram_across_the_full_four_megabyte_window() {
        let main_ram_bytes = (PLATINUM_ARM9_MAIN_RAM_END - PLATINUM_ARM9_MAIN_RAM_BASE) as usize;
        let mut session = GuestMemorySession::new(main_ram_bytes, main_ram_bytes);
        session
            .allocate_arm9_main_ram()
            .expect("alocar os 4 MiB de Main RAM ARM9");

        let base = GuestAddress::new(PLATINUM_ARM9_MAIN_RAM_BASE);
        let last = GuestAddress::new(PLATINUM_ARM9_MAIN_RAM_END - 1);
        let mut first_word = [0xFF; 4];
        session
            .read(GuestMemoryDomain::Arm9, base, &mut first_word)
            .expect("ler o início da Main RAM");
        assert_eq!(first_word, [0; 4]);

        let mut last_byte = [0xFF; 1];
        session
            .read(GuestMemoryDomain::Arm9, last, &mut last_byte)
            .expect("ler o último byte da Main RAM");
        assert_eq!(last_byte, [0]);

        session
            .write(GuestMemoryDomain::Arm9, base, &[0x12, 0x34, 0x56, 0x78])
            .expect("escrever início da Main RAM");
        session
            .write(GuestMemoryDomain::Arm9, last, &[0xA5])
            .expect("escrever último byte da Main RAM");
        session
            .read(GuestMemoryDomain::Arm9, base, &mut first_word)
            .expect("ler início após escrita");
        session
            .read(GuestMemoryDomain::Arm9, last, &mut last_byte)
            .expect("ler último byte após escrita");
        assert_eq!(first_word, [0x12, 0x34, 0x56, 0x78]);
        assert_eq!(last_byte, [0xA5]);
    }

    #[test]
    fn arm9_main_ram_is_isolated_per_guest_session() {
        let main_ram_bytes = (PLATINUM_ARM9_MAIN_RAM_END - PLATINUM_ARM9_MAIN_RAM_BASE) as usize;
        let mut first = GuestMemorySession::new(main_ram_bytes, main_ram_bytes);
        let mut second = GuestMemorySession::new(main_ram_bytes, main_ram_bytes);
        first.allocate_arm9_main_ram().unwrap();
        second.allocate_arm9_main_ram().unwrap();

        let address = GuestAddress::new(PLATINUM_ARM9_MAIN_RAM_BASE + 0x100);
        first
            .write(GuestMemoryDomain::Arm9, address, &[0xCA, 0xFE])
            .unwrap();

        let mut from_first = [0; 2];
        let mut from_second = [0xFF; 2];
        first
            .read(GuestMemoryDomain::Arm9, address, &mut from_first)
            .unwrap();
        second
            .read(GuestMemoryDomain::Arm9, address, &mut from_second)
            .unwrap();
        assert_eq!(from_first, [0xCA, 0xFE]);
        assert_eq!(from_second, [0, 0]);
    }

    #[test]
    fn arm9_main_ram_allocation_obeys_session_and_region_budgets() {
        let main_ram_bytes = (PLATINUM_ARM9_MAIN_RAM_END - PLATINUM_ARM9_MAIN_RAM_BASE) as usize;

        let mut region_limited = GuestMemorySession::new(main_ram_bytes, main_ram_bytes - 1);
        assert!(matches!(
            region_limited.allocate_arm9_main_ram(),
            Err(GuestMemoryError::RegionTooLarge {
                requested,
                maximum
            }) if requested == main_ram_bytes && maximum == main_ram_bytes - 1
        ));
        let mut byte = [0xFF; 1];
        assert!(matches!(
            region_limited.read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(PLATINUM_ARM9_MAIN_RAM_BASE),
                &mut byte
            ),
            Err(GuestMemoryError::UnmappedRange { .. })
        ));

        let mut session_limited = GuestMemorySession::new(main_ram_bytes - 1, main_ram_bytes);
        assert!(matches!(
            session_limited.allocate_arm9_main_ram(),
            Err(GuestMemoryError::SessionCapacityExceeded {
                requested,
                allocated: 0,
                maximum
            }) if requested == main_ram_bytes && maximum == main_ram_bytes - 1
        ));
    }

    #[test]
    fn arm9_main_ram_allocation_rejects_overlapping_guest_regions() {
        let main_ram_bytes = (PLATINUM_ARM9_MAIN_RAM_END - PLATINUM_ARM9_MAIN_RAM_BASE) as usize;
        let mut session = GuestMemorySession::new(main_ram_bytes + 0x100, main_ram_bytes);
        let overlapping_start = GuestAddress::new(PLATINUM_ARM9_MAIN_RAM_BASE + 0x1000);
        session
            .allocate_region(GuestMemoryDomain::Arm9, overlapping_start, 0x100)
            .expect("registrar a região que ocupa parte da Main RAM");
        assert!(matches!(
            session.allocate_arm9_main_ram(),
            Err(GuestMemoryError::OverlappingRegions { .. })
        ));

        let mut preserved = [0xFF; 4];
        session
            .read(GuestMemoryDomain::Arm9, overlapping_start, &mut preserved)
            .expect("a região preexistente deve continuar mapeada");
        assert_eq!(preserved, [0; 4]);
    }

    #[test]
    fn session_dispatches_vramcnt_and_wramcnt_registers() {
        use arkeon_ds_services::DsVramBank;

        let mut session = GuestMemorySession::new(32, 16);
        let base = GuestAddress::new(VRAMCNT_REGISTER_BASE);

        assert_eq!(
            session.read(GuestMemoryDomain::Arm9, base, &mut [0; 10]),
            Ok(())
        );
        session
            .write(
                GuestMemoryDomain::Arm9,
                base,
                &[0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0xA5, 0x88, 0x89],
            )
            .expect("escrever VRAMCNT/WRAMCNT");
        let registers = session.vram_control_registers();
        assert_eq!(
            registers.bank_controls(),
            [0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89]
        );
        assert_eq!(registers.bank_control(DsVramBank::H), 0x88);
        assert_eq!(registers.bank_control(DsVramBank::I), 0x89);
        assert_eq!(registers.wram_control(), 0xA5);

        let mut readback = [0; 10];
        session
            .read(GuestMemoryDomain::Arm7, base, &mut readback)
            .expect("ler VRAMCNT/WRAMCNT");
        assert_eq!(
            readback,
            [0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0xA5, 0x88, 0x89]
        );
    }

    #[test]
    fn session_routes_shared_wram_banks_according_to_wramcnt_for_both_processors() {
        let mut session = GuestMemorySession::new(64, 32);
        let wram = GuestAddress::new(arkeon_ds_services::SHARED_WRAM_GUEST_BASE);
        let low_probe = GuestAddress::new(wram.get() + 0x20);
        let high_probe = GuestAddress::new(wram.get() + 0x4020);
        let arm9_only_probe = GuestAddress::new(wram.get() + 0x80);
        let wramcnt = GuestAddress::new(VRAMCNT_REGISTER_BASE + 7);

        // Mode 0: all 32 KiB belong to ARM9.
        session
            .write(GuestMemoryDomain::Arm9, arm9_only_probe, &[0xA0])
            .expect("ARM9 escreve WRAM no modo exclusivo");
        let mut hidden_from_arm7 = [0xFF];
        session
            .read(
                GuestMemoryDomain::Arm7,
                arm9_only_probe,
                &mut hidden_from_arm7,
            )
            .expect("ARM7 lê janela sem WRAM atribuída");
        assert_eq!(hidden_from_arm7, [0]);

        // Mode 1: metade superior para ARM9, metade inferior para ARM7.
        session
            .write(GuestMemoryDomain::Arm9, wramcnt, &[1])
            .expect("atribuir metade de WRAM a cada processador");
        session
            .write(GuestMemoryDomain::Arm9, low_probe, &[0x91])
            .expect("ARM9 escreve na metade superior física");
        session
            .write(GuestMemoryDomain::Arm7, low_probe, &[0x72])
            .expect("ARM7 escreve na metade inferior física");

        // Mode 2 inverte as metades visíveis, provando que ambos veem o mesmo backing.
        session
            .write(GuestMemoryDomain::Arm9, wramcnt, &[2])
            .expect("inverter a atribuição das metades");
        let mut arm9_view = [0];
        let mut arm7_view = [0];
        session
            .read(GuestMemoryDomain::Arm9, low_probe, &mut arm9_view)
            .expect("ARM9 lê a metade inferior");
        session
            .read(GuestMemoryDomain::Arm7, low_probe, &mut arm7_view)
            .expect("ARM7 lê a metade superior");
        assert_eq!(arm9_view, [0x72]);
        assert_eq!(arm7_view, [0x91]);

        // Mode 3: ARM7 enxerga o banco físico completo e ARM9 deixa de acessá-lo.
        session
            .write(GuestMemoryDomain::Arm9, wramcnt, &[3])
            .expect("atribuir toda a WRAM ao ARM7");
        let mut arm7_full = [0; 3];
        session
            .read(GuestMemoryDomain::Arm7, wram, &mut arm7_full)
            .expect("ARM7 lê a base e o conteúdo preservado da primeira metade");
        assert_eq!(arm7_full[0], 0);
        session
            .read(
                GuestMemoryDomain::Arm7,
                arm9_only_probe,
                &mut arm7_full[1..2],
            )
            .expect("ARM7 lê conteúdo escrito antes da mudança de atribuição");
        session
            .read(GuestMemoryDomain::Arm7, high_probe, &mut arm7_full[2..3])
            .expect("ARM7 lê conteúdo escrito pelo antigo mapa ARM9");
        assert_eq!(arm7_full, [0, 0xA0, 0x91]);

        let mut arm9_unmapped = [0xFF];
        session
            .read(GuestMemoryDomain::Arm9, low_probe, &mut arm9_unmapped)
            .expect("ARM9 lê janela sem WRAM atribuída");
        assert_eq!(arm9_unmapped, [0]);
    }

    #[test]
    fn shared_wram_pointer_requires_a_mapped_contiguous_range() {
        let mut session = GuestMemorySession::new(64, 32);
        let base = GuestAddress::new(arkeon_ds_services::SHARED_WRAM_GUEST_BASE);
        let pointer = session
            .resolve_host_pointer(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(base.get() + 0x100),
                4,
                4,
            )
            .expect("resolver ponteiro alinhado da WRAM ARM9");
        assert_eq!((pointer.as_ptr() as usize) & 3, 0);

        let mirrored_boundary = GuestAddress::new(base.get() + 0x7FFF);
        assert!(matches!(
            session.resolve_host_pointer(GuestMemoryDomain::Arm9, mirrored_boundary, 2, 1),
            Err(GuestMemoryError::UnsupportedMmioAccess { .. })
        ));

        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(VRAMCNT_REGISTER_BASE + 7),
                &[arkeon_ds_services::WRAMCNT_ARM7_ALL],
            )
            .expect("transferir a WRAM ao ARM7");
        assert!(matches!(
            session.resolve_host_pointer(GuestMemoryDomain::Arm9, base, 4, 4),
            Err(GuestMemoryError::UnsupportedMmioAccess { .. })
        ));
        assert!(
            session
                .resolve_host_pointer(GuestMemoryDomain::Arm7, base, 4, 4)
                .is_ok()
        );
    }

    #[test]
    fn session_routes_vram_cpu_window_accesses_to_physical_banks() {
        use arkeon_ds_services::VRAM_CPU_ADDRESS_BASE;

        let mut session = GuestMemorySession::new(32, 16);
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(VRAMCNT_REGISTER_BASE),
                &[0x81],
            )
            .expect("mapear banco A em Main BG");
        let main_bg = GuestAddress::new(VRAM_CPU_ADDRESS_BASE);
        session
            .write(GuestMemoryDomain::Arm9, main_bg, &[0x11, 0x22, 0x33, 0x44])
            .expect("escrever pela janela Main BG");

        let snapshot = session.vram_memory_snapshot();
        assert_eq!(&snapshot.physical_bytes()[..4], &[0x11, 0x22, 0x33, 0x44]);

        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(VRAMCNT_REGISTER_BASE),
                &[0x82],
            )
            .expect("remapear banco A em Main OBJ");

        let mut old_window = [0xFF; 4];
        let mut new_window = [0; 4];
        session
            .read(GuestMemoryDomain::Arm9, main_bg, &mut old_window)
            .expect("ler antiga janela desmapeada");
        session
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(VRAM_CPU_ADDRESS_BASE + 0x0040_0000),
                &mut new_window,
            )
            .expect("ler Main OBJ");
        assert_eq!(old_window, [0; 4]);
        assert_eq!(new_window, [0x11, 0x22, 0x33, 0x44]);
    }

    #[test]
    fn session_keeps_dma_register_windows_separate_for_arm9_and_arm7() {
        let mut session = GuestMemorySession::new(32, 16);
        let dma0_control = GuestAddress::new(arkeon_ds_services::DMA0_CONTROL_HIGH_ADDRESS);

        session
            .write_u16_le(GuestMemoryDomain::Arm9, dma0_control, 0xFFFF)
            .expect("ARM9 escreve DMA0CNT high");
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm9, dma0_control),
            Ok(0xFFFF)
        );
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm7, dma0_control),
            Ok(0),
            "o estado DMA é local a cada endpoint"
        );

        session
            .write_u16_le(GuestMemoryDomain::Arm7, dma0_control, 0x1234)
            .expect("ARM7 escreve seu DMA0CNT");
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm9, dma0_control),
            Ok(0xFFFF)
        );
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm7, dma0_control),
            Ok(0x1234)
        );
    }

    #[test]
    fn session_rejects_dma_mmio_accesses_crossing_the_register_window() {
        let mut session = GuestMemorySession::new(32, 16);
        let address = GuestAddress::new(arkeon_ds_services::DMA_REGISTER_BASE + 47);
        assert_eq!(
            session.write(GuestMemoryDomain::Arm9, address, &[1, 2]),
            Err(GuestMemoryError::UnsupportedMmioAccess { address, length: 2 })
        );
    }

    #[test]
    fn session_reads_zero_and_drops_writes_for_unmapped_vram_pages() {
        use arkeon_ds_services::VRAM_CPU_ADDRESS_BASE;

        let mut session = GuestMemorySession::new(32, 16);
        let address = GuestAddress::new(VRAM_CPU_ADDRESS_BASE + 0x0020_0000);
        session
            .write(GuestMemoryDomain::Arm9, address, &[0xFE])
            .expect("escrita sem banco mapeado é descartada");
        let mut readback = [0xAA];
        session
            .read(GuestMemoryDomain::Arm9, address, &mut readback)
            .expect("leitura sem banco mapeado retorna zero");
        assert_eq!(readback, [0]);
        assert_eq!(session.vram_memory_snapshot().physical_bytes()[0], 0);
    }

    #[test]
    fn session_rejects_vram_control_mmio_accesses_crossing_register_window() {
        let mut session = GuestMemorySession::new(32, 16);
        let address = GuestAddress::new(VRAMCNT_REGISTER_BASE + 9);
        assert_eq!(
            session.write(GuestMemoryDomain::Arm9, address, &[0x80, 0x00]),
            Err(GuestMemoryError::UnsupportedMmioAccess { address, length: 2 })
        );
    }

    #[test]
    fn session_dispatches_the_shared_pxi_ipc_sync_register_for_both_processors() {
        let mut session = GuestMemorySession::new(32, 16);
        let address = GuestAddress::new(PXI_INTF_GUEST_ADDRESS);
        let mut arm7_peer = PxiArm7StartupPeer::new(session.pxi_ipc_sync_link());

        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm9, address),
            Ok(0x0008)
        );
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm7, address),
            Ok(0x0800)
        );

        session
            .write_u16_le(GuestMemoryDomain::Arm9, address, 0x1800)
            .expect("ARM9 publica o eco IPCSYNC pelo MMIO guest");
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm9, address),
            Ok(0x0808)
        );
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm7, address),
            Ok(0x0808)
        );

        arm7_peer.step();
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm9, address),
            Ok(0x0807)
        );
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm7, address),
            Ok(0x0708)
        );

        session
            .write_u16_le(GuestMemoryDomain::Arm7, address, 0x1F00)
            .expect("ARM7 publica seu nibble pela mesma janela MMIO");
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm9, address),
            Ok(0x080F)
        );
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm7, address),
            Ok(0x0F08)
        );
        assert_eq!(session.allocated_bytes(), 0);
        assert_eq!(session.region_count(), 0);
    }

    #[test]
    fn session_dispatches_bidirectional_pxi_fifo_registers_and_latches_irq18() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(32, 16);
        let control = GuestAddress::new(PXI_IPCFIFOCNT_GUEST_ADDRESS);
        let send = GuestAddress::new(PXI_SEND_FIFO_GUEST_ADDRESS);
        let receive = GuestAddress::new(PXI_RECV_FIFO_GUEST_ADDRESS);
        let pxi_irqs = IrqMask::new(OS_IE_FIFO_SEND | OS_IE_FIFO_RECV);
        clear_host_irq_requests(pxi_irqs);

        // Nitro PXI_InitFifo control write: enable, acknowledge error,
        // receive-not-empty IRQ, and clear this endpoint's outgoing FIFO.
        let init_control = 0xC408;
        session
            .write_u16_le(GuestMemoryDomain::Arm9, control, init_control)
            .expect("inicializar endpoint PXI ARM9");
        session
            .write_u16_le(GuestMemoryDomain::Arm7, control, init_control)
            .expect("inicializar endpoint PXI ARM7");
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm9, control),
            Ok(0x8501)
        );
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm7, control),
            Ok(0x8501),
            "o IPCFIFOCNT do ARM7 deve inverter os FIFOs locais"
        );

        // ARM7 -> ARM9: store to SEND_FIFO, latch IRQ 18, then read RECV_FIFO.
        let arm7_message = PxiMessage::new(7, 0x0012_3456, false).unwrap();
        let arm7_word = arm7_message.encode();
        session
            .write_u32_le(GuestMemoryDomain::Arm7, send, arm7_word)
            .expect("ARM7 envia uma palavra tagged");
        assert_eq!(
            pending_host_irq_requests().bits() & OS_IE_FIFO_RECV,
            OS_IE_FIFO_RECV,
            "a resposta ARM7 deve solicitar IRQ 18 sem executar o handler no store"
        );
        assert_eq!(
            session
                .read_u16_le(GuestMemoryDomain::Arm9, control)
                .unwrap()
                & 0x0100,
            0,
            "ARM9 observa RECV_EMPTY desativado"
        );
        assert_eq!(
            session
                .read_u16_le(GuestMemoryDomain::Arm7, control)
                .unwrap()
                & 0x0001,
            0,
            "ARM7 observa SEND_EMPTY desativado na sua direção local"
        );
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm9, receive),
            Ok(arm7_word)
        );
        assert_ne!(
            session
                .read_u16_le(GuestMemoryDomain::Arm9, control)
                .unwrap()
                & 0x0100,
            0,
            "ARM9 volta a observar RECV_EMPTY depois de consumir o word"
        );
        clear_host_irq_requests(pxi_irqs);

        // ARM9 -> ARM7: enable SEND_TI, enqueue a word, and receive it from
        // the opposite processor's RECV_FIFO view. Draining the last word
        // latches the send-empty IRQ 17 for ARM9.
        session
            .write_u16_le(GuestMemoryDomain::Arm9, control, 0x8404)
            .expect("habilitar send-empty e manter FIFO ARM9");
        let arm9_message = PxiMessage::new(12, 0x002A_BCDE, true).unwrap();
        let arm9_word = arm9_message.encode();
        session
            .write_u32_le(GuestMemoryDomain::Arm9, send, arm9_word)
            .expect("ARM9 envia uma palavra tagged");
        assert_eq!(
            session
                .read_u16_le(GuestMemoryDomain::Arm7, control)
                .unwrap()
                & 0x0100,
            0,
            "ARM7 observa sua recepção não vazia"
        );
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm7, receive),
            Ok(arm9_word)
        );
        assert_eq!(
            pending_host_irq_requests().bits() & OS_IE_FIFO_SEND,
            OS_IE_FIFO_SEND,
            "consumir o último word solicita IRQ 17 se SEND_TI estiver habilitado"
        );

        // The 16-word hardware depth is enforced and sets the sender's sticky
        // error bit. SEND_CLEAR and ERR are write-one commands.
        let normal = PxiMessage::new(4, 0x55, false).unwrap().encode();
        for _ in 0..16 {
            session
                .write_u32_le(GuestMemoryDomain::Arm9, send, normal)
                .expect("preencher um slot do FIFO ARM9->ARM7");
        }
        let full_status = session
            .read_u16_le(GuestMemoryDomain::Arm9, control)
            .unwrap();
        assert_ne!(full_status & 0x0002, 0, "SEND_FULL deve ficar ativo");
        assert_eq!(
            session.write_u32_le(GuestMemoryDomain::Arm9, send, normal),
            Err(GuestMemoryError::PxiTransport(PxiTransportError::Full))
        );
        let error_status = session
            .read_u16_le(GuestMemoryDomain::Arm9, control)
            .unwrap();
        assert_ne!(error_status & 0x4000, 0, "ERR é sticky até reconhecimento");

        assert_eq!(
            session.write_u32_le(GuestMemoryDomain::Arm9, send, normal),
            Err(GuestMemoryError::PxiTransport(
                PxiTransportError::StickyError
            )),
            "o acesso seguinte reconhece o erro e falha sem repetir a transferência"
        );
        assert_eq!(
            session
                .read_u16_le(GuestMemoryDomain::Arm9, control)
                .unwrap()
                & 0x4000,
            0,
            "o acesso com ERR pendente reconhece o erro sticky"
        );
        assert_eq!(
            session.write_u32_le(GuestMemoryDomain::Arm9, send, normal),
            Err(GuestMemoryError::PxiTransport(PxiTransportError::Full)),
            "só depois do reconhecimento o estado FIFO é consultado novamente"
        );

        session
            .write_u16_le(GuestMemoryDomain::Arm9, control, 0xC408)
            .expect("limpar erro e FIFO de envio com comandos write-one");
        let cleared_status = session
            .read_u16_le(GuestMemoryDomain::Arm9, control)
            .unwrap();
        assert_eq!(cleared_status & (0x4000 | 0x0002), 0);
        assert_ne!(cleared_status & 0x0001, 0);
        clear_host_irq_requests(pxi_irqs);
    }

    static PXI_CALLBACK_CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    static PXI_CALLBACK_LAST_TAG: std::sync::atomic::AtomicU32 =
        std::sync::atomic::AtomicU32::new(0);
    static PXI_CALLBACK_LAST_DATA: std::sync::atomic::AtomicU32 =
        std::sync::atomic::AtomicU32::new(0);
    static PXI_CALLBACK_LAST_ERROR: std::sync::atomic::AtomicU32 =
        std::sync::atomic::AtomicU32::new(0);

    fn record_pxi_receive_callback(tag: u8, data: u32, error: bool) {
        PXI_CALLBACK_CALLS.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        PXI_CALLBACK_LAST_TAG.store(u32::from(tag), std::sync::atomic::Ordering::Release);
        PXI_CALLBACK_LAST_DATA.store(data, std::sync::atomic::Ordering::Release);
        PXI_CALLBACK_LAST_ERROR.store(u32::from(error), std::sync::atomic::Ordering::Release);
    }

    #[test]
    fn session_registers_endpoint_callbacks_and_drains_received_messages() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        use std::sync::atomic::Ordering;

        let mut session = GuestMemorySession::new(32, 16);
        let control = GuestAddress::new(PXI_IPCFIFOCNT_GUEST_ADDRESS);
        let send = GuestAddress::new(PXI_SEND_FIFO_GUEST_ADDRESS);
        clear_host_irq_requests(IrqMask::new(OS_IE_FIFO_RECV | OS_IE_FIFO_SEND));

        session
            .write_u16_le(GuestMemoryDomain::Arm9, control, 0xC408)
            .expect("habilitar recepção ARM9");
        session
            .write_u16_le(GuestMemoryDomain::Arm7, control, 0xC408)
            .expect("habilitar envio ARM7");

        PXI_CALLBACK_CALLS.store(0, Ordering::Release);
        PXI_CALLBACK_LAST_TAG.store(0, Ordering::Release);
        PXI_CALLBACK_LAST_DATA.store(0, Ordering::Release);
        PXI_CALLBACK_LAST_ERROR.store(0, Ordering::Release);

        session
            .set_pxi_receive_callback(
                GuestMemoryDomain::Arm9,
                7,
                Some(record_pxi_receive_callback),
            )
            .expect("registrar callback da tag 7");
        assert_eq!(
            session.pxi_is_callback_ready(GuestMemoryDomain::Arm9, 7),
            Ok(true)
        );
        assert_eq!(
            session.pxi_is_callback_ready(GuestMemoryDomain::Arm7, 7),
            Ok(false),
            "as tabelas de recepção pertencem a endpoints distintos"
        );
        assert_eq!(
            session.pxi_callback_ready_mask(GuestMemoryDomain::Arm9),
            1 << 7
        );
        session
            .set_pxi_receive_callback(GuestMemoryDomain::Arm9, 7, None)
            .expect("remover callback");
        assert_eq!(
            session.pxi_is_callback_ready(GuestMemoryDomain::Arm9, 7),
            Ok(false)
        );
        session
            .set_pxi_receive_callback(
                GuestMemoryDomain::Arm9,
                7,
                Some(record_pxi_receive_callback),
            )
            .expect("registrar callback novamente");

        for message in [
            PxiMessage::new(7, 0x0123_4567, false).unwrap(),
            PxiMessage::new(0, 0x11, false).unwrap(),
            PxiMessage::new(9, 0x22, true).unwrap(),
        ] {
            session
                .write_u32_le(GuestMemoryDomain::Arm7, send, message.encode())
                .expect("ARM7 envia uma mensagem para ARM9");
        }

        let outcomes = session
            .dispatch_pending_pxi_messages(GuestMemoryDomain::Arm9)
            .expect("drenar a fila no ponto de serviço PXI");
        assert_eq!(
            outcomes,
            [
                PxiDispatchOutcome::CallbackInvoked { tag: 7 },
                PxiDispatchOutcome::IgnoredReservedTag,
                PxiDispatchOutcome::IgnoredErrorWithoutCallback { tag: 9 },
            ]
        );
        assert_eq!(PXI_CALLBACK_CALLS.load(Ordering::Acquire), 1);
        assert_eq!(PXI_CALLBACK_LAST_TAG.load(Ordering::Acquire), 7);
        assert_eq!(PXI_CALLBACK_LAST_DATA.load(Ordering::Acquire), 0x0123_4567);
        assert_eq!(PXI_CALLBACK_LAST_ERROR.load(Ordering::Acquire), 0);
        assert_eq!(
            session.dispatch_one_pxi_message(GuestMemoryDomain::Arm9),
            Err(GuestMemoryError::PxiTransport(PxiTransportError::Empty))
        );
        clear_host_irq_requests(IrqMask::new(OS_IE_FIFO_RECV | OS_IE_FIFO_SEND));
    }

    #[test]
    fn pxi_receive_dispatch_drains_all_sixteen_words_after_acknowledging_sticky_error() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        use std::sync::atomic::Ordering;

        let mut session = GuestMemorySession::new(32, 16);
        let control = GuestAddress::new(PXI_IPCFIFOCNT_GUEST_ADDRESS);
        let send = GuestAddress::new(PXI_SEND_FIFO_GUEST_ADDRESS);
        let irq_mask = IrqMask::new(OS_IE_FIFO_RECV | OS_IE_FIFO_SEND);
        clear_host_irq_requests(irq_mask);

        session
            .write_u16_le(GuestMemoryDomain::Arm9, control, 0xC408)
            .expect("habilitar endpoint ARM9");
        session
            .write_u16_le(GuestMemoryDomain::Arm7, control, 0xC408)
            .expect("habilitar endpoint ARM7");
        session
            .set_pxi_receive_callback(
                GuestMemoryDomain::Arm9,
                7,
                Some(record_pxi_receive_callback),
            )
            .expect("registrar callback PXI ARM9");
        PXI_CALLBACK_CALLS.store(0, Ordering::Release);

        let message = PxiMessage::new(7, 0x55, false).unwrap();

        // Fill the ARM9 send FIFO and raise a sticky ERR on that endpoint.
        for _ in 0..PXI_FIFO_DEPTH {
            session
                .write_u32_le(GuestMemoryDomain::Arm9, send, message.encode())
                .expect("preencher slot ARM9->ARM7");
        }
        assert_eq!(
            session.write_u32_le(GuestMemoryDomain::Arm9, send, message.encode()),
            Err(GuestMemoryError::PxiTransport(PxiTransportError::Full))
        );

        // ARM7 fills the opposite FIFO with all 16 words to be received.
        for _ in 0..PXI_FIFO_DEPTH {
            session
                .write_u32_le(GuestMemoryDomain::Arm7, send, message.encode())
                .expect("preencher slot ARM7->ARM9");
        }

        let outcomes = session
            .dispatch_pending_pxi_messages(GuestMemoryDomain::Arm9)
            .expect("reconhecer ERR e drenar todos os words recebidos");
        assert_eq!(outcomes.len(), PXI_FIFO_DEPTH);
        assert!(
            outcomes
                .iter()
                .all(|outcome| *outcome == PxiDispatchOutcome::CallbackInvoked { tag: 7 })
        );
        assert_eq!(
            PXI_CALLBACK_CALLS.load(Ordering::Acquire),
            PXI_FIFO_DEPTH as u32
        );
        assert_eq!(
            session
                .read_u16_le(GuestMemoryDomain::Arm9, control)
                .unwrap()
                & 0x4000,
            0,
            "o primeiro passo reconhece ERR sticky sem perder um word"
        );
        assert_eq!(
            session.read_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(PXI_RECV_FIFO_GUEST_ADDRESS),
            ),
            Err(GuestMemoryError::PxiTransport(PxiTransportError::Empty)),
            "a FIFO ARM7->ARM9 precisa estar completamente drenada"
        );
        clear_host_irq_requests(irq_mask);
    }
    #[test]
    fn session_pxi_dispatch_returns_unhandled_requests_with_error_bit() {
        let _irq_guard = crate::os_irq_ffi::IRQ_CONTROL_TEST_LOCK.lock().unwrap();
        let mut session = GuestMemorySession::new(32, 16);
        let control = GuestAddress::new(PXI_IPCFIFOCNT_GUEST_ADDRESS);
        let send = GuestAddress::new(PXI_SEND_FIFO_GUEST_ADDRESS);
        let receive = GuestAddress::new(PXI_RECV_FIFO_GUEST_ADDRESS);

        session
            .write_u16_le(GuestMemoryDomain::Arm9, control, 0xC408)
            .expect("habilitar recepção ARM9");
        session
            .write_u16_le(GuestMemoryDomain::Arm7, control, 0xC408)
            .expect("habilitar recepção ARM7");

        let request = PxiMessage::new(5, 0x02AB_CDEF, false).unwrap();
        session
            .write_u32_le(GuestMemoryDomain::Arm7, send, request.encode())
            .expect("ARM7 envia uma requisição sem callback");
        assert_eq!(
            session.dispatch_one_pxi_message(GuestMemoryDomain::Arm9),
            Ok(PxiDispatchOutcome::ErrorResponseQueued { tag: 5 })
        );
        let response = PxiMessage::decode(
            session
                .read_u32_le(GuestMemoryDomain::Arm7, receive)
                .expect("ARM7 consome resposta"),
        );
        assert_eq!(response.tag(), request.tag());
        assert_eq!(response.data(), request.data());
        assert!(response.is_error());

        let error_response = PxiMessage::new(6, 0x33, true).unwrap();
        session
            .write_u32_le(GuestMemoryDomain::Arm7, send, error_response.encode())
            .expect("ARM7 envia resposta já marcada como erro");
        assert_eq!(
            session.dispatch_one_pxi_message(GuestMemoryDomain::Arm9),
            Ok(PxiDispatchOutcome::IgnoredErrorWithoutCallback { tag: 6 })
        );
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm9, receive),
            Err(GuestMemoryError::PxiTransport(PxiTransportError::Empty)),
            "uma resposta de erro sem callback não deve gerar outro erro"
        );
    }

    #[test]
    fn pxi_services_keep_callbacks_and_system_work_isolated_between_sessions() {
        let first = GuestMemorySession::new(32, 16);
        let second = GuestMemorySession::new(32, 16);

        first
            .set_pxi_receive_callback(
                GuestMemoryDomain::Arm9,
                11,
                Some(record_pxi_receive_callback),
            )
            .expect("registrar callback na primeira sessão");

        assert_eq!(
            first.pxi_is_callback_ready(GuestMemoryDomain::Arm9, 11),
            Ok(true)
        );
        assert_eq!(
            second.pxi_is_callback_ready(GuestMemoryDomain::Arm9, 11),
            Ok(false),
            "a tabela da primeira sessão não pode vazar para a segunda"
        );
        assert_eq!(
            first.pxi_callback_ready_mask(GuestMemoryDomain::Arm9),
            1 << 11
        );
        assert_eq!(
            second.pxi_callback_ready_mask(GuestMemoryDomain::Arm9),
            0,
            "OSSystemWork também precisa pertencer à mesma sessão do serviço"
        );

        let first_service = first.pxi_receive_service();
        let second_service = second.pxi_receive_service();
        assert_eq!(
            first_service.callback_ready_mask(GuestMemoryDomain::Arm9),
            1 << 11
        );
        assert_eq!(
            second_service.callback_ready_mask(GuestMemoryDomain::Arm9),
            0
        );
    }

    #[test]
    fn session_maps_both_os_system_work_pxi_callback_checker_words() {
        let mut session = GuestMemorySession::new(32, 16);
        let arm9_checker = GuestAddress::new(HW_PXI_HANDLE_CHECKER_MAIN_ADDRESS);
        let arm7_checker = GuestAddress::new(HW_PXI_HANDLE_CHECKER_SUB_ADDRESS);

        session
            .set_pxi_receive_callback(
                GuestMemoryDomain::Arm9,
                7,
                Some(record_pxi_receive_callback),
            )
            .expect("registrar callback ARM9");
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm7, arm9_checker),
            Ok(1 << 7),
            "ambos processadores observam a mesma palavra OSSystemWork do ARM9"
        );
        assert_eq!(
            session.pxi_is_callback_ready(GuestMemoryDomain::Arm9, 7),
            Ok(true)
        );
        assert_eq!(
            session.pxi_is_callback_ready(GuestMemoryDomain::Arm7, 7),
            Ok(false)
        );

        // Uma escrita guest em OSSystemWork atualiza o backing atômico comum.
        session
            .write_u32_le(GuestMemoryDomain::Arm7, arm7_checker, 1 << 19)
            .expect("ARM7 publica seu callback checker");
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm9, arm7_checker),
            Ok(1 << 19)
        );
        assert_eq!(
            session.pxi_is_callback_ready(GuestMemoryDomain::Arm7, 19),
            Ok(true)
        );

        session
            .set_pxi_receive_callback(GuestMemoryDomain::Arm9, 7, None)
            .expect("remover callback ARM9");
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm9, arm9_checker),
            Ok(0)
        );
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm9, arm9_checker),
            Err(GuestMemoryError::UnsupportedMmioAccess {
                address: arm9_checker,
                length: 2,
            }),
            "o checker Nitro é uma palavra alinhada de 32 bits"
        );
    }

    #[test]
    fn session_keeps_os_system_work_lock_storage_live_and_preserves_its_boundary() {
        let mut session = GuestMemorySession::new(32, 16);
        let lock_flags = GuestAddress::new(HW_LOCK_ID_FLAG_MAIN_ADDRESS);
        let init_lock_owner = GuestAddress::new(HW_INIT_LOCK_BUFFER_ADDRESS + 4);

        session
            .write_u32_le(GuestMemoryDomain::Arm9, lock_flags, 0x1234_5678)
            .expect("ARM9 escreve o mapa de IDs no backing compartilhado");
        assert_eq!(session.os_system_work().lock_id_masks().0[0], 0x1234_5678);

        session
            .write_u16_le(GuestMemoryDomain::Arm7, init_lock_owner, 0xCAFE)
            .expect("ARM7 escreve o ownerID do lock INIT");
        assert_eq!(
            session.os_system_work().lock_word_snapshots()[6].owner_id,
            0xCAFE
        );
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm9, init_lock_owner),
            Ok(0xCAFE),
            "ARM9 observa o mesmo ownerID que ARM7 escreveu"
        );

        let masks_before_regular_write = session.os_system_work().lock_id_masks();
        let locks_before_regular_write = session.os_system_work().lock_word_snapshots();
        let reset_parameter = GuestAddress::new(HW_MAIN_MEM_SYSTEM_ADDRESS + 0x20);
        session
            .write_u32_le(GuestMemoryDomain::Arm9, reset_parameter, 0xAABB_CCDD)
            .expect("escrever campo comum de OSSystemWork");
        assert_eq!(
            session.os_system_work().lock_id_masks(),
            masks_before_regular_write,
            "uma escrita comum não pode substituir as máscaras atômicas"
        );
        assert_eq!(
            session.os_system_work().lock_word_snapshots(),
            locks_before_regular_write,
            "uma escrita comum não pode substituir os lock words"
        );
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm7, reset_parameter),
            Ok(0xAABB_CCDD)
        );

        let first_common_word_after_locks = GuestAddress::new(HW_SHARED_LOCK_BUFFER_END);
        session
            .write_u32_le(
                GuestMemoryDomain::Arm9,
                first_common_word_after_locks,
                0x1122_3344,
            )
            .expect("escrever imediatamente após o intervalo especializado de locks");
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm7, first_common_word_after_locks),
            Ok(0x1122_3344),
            "o intervalo comum retoma no limite exclusivo dos lock words"
        );
    }

    #[test]
    fn session_rejects_partial_and_wrong_direction_pxi_fifo_mmio_accesses() {
        let mut session = GuestMemorySession::new(32, 16);
        let control = GuestAddress::new(PXI_IPCFIFOCNT_GUEST_ADDRESS);
        let send = GuestAddress::new(PXI_SEND_FIFO_GUEST_ADDRESS);
        let receive = GuestAddress::new(PXI_RECV_FIFO_GUEST_ADDRESS);

        assert!(matches!(
            session.read_u32_le(GuestMemoryDomain::Arm9, control),
            Err(GuestMemoryError::UnsupportedMmioAccess { .. })
        ));
        assert!(matches!(
            session.read_u16_le(GuestMemoryDomain::Arm9, send),
            Err(GuestMemoryError::UnsupportedMmioAccess { .. })
        ));
        assert!(matches!(
            session.write_u32_le(GuestMemoryDomain::Arm9, control, 0),
            Err(GuestMemoryError::UnsupportedMmioAccess { .. })
        ));
        assert!(matches!(
            session.write_u32_le(GuestMemoryDomain::Arm9, receive, 0),
            Err(GuestMemoryError::UnsupportedMmioAccess { .. })
        ));
    }

    #[test]
    fn session_dispatches_the_shared_mi_exmemcnt_register_for_both_processors() {
        let mut session = GuestMemorySession::new(32, 16);
        let address = GuestAddress::new(MI_EXMEMCNT_GUEST_ADDRESS);

        assert_eq!(session.read_u16_le(GuestMemoryDomain::Arm9, address), Ok(0));
        assert_eq!(session.read_u16_le(GuestMemoryDomain::Arm7, address), Ok(0));

        session
            .write_u16_le(GuestMemoryDomain::Arm9, address, 0xA55A)
            .expect("ARM9 escreve os 16 bits do MI_EXMEMCNT");
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm7, address),
            Ok(0xA55A)
        );

        session
            .mi_exmemcnt_register_mut()
            .set_card_processor(MiProcessor::Arm7);
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm9, address),
            Ok(0xAD5A)
        );
        session
            .mi_exmemcnt_register_mut()
            .set_cartridge_processor(MiProcessor::Arm7);
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm7, address),
            Ok(0xADDA)
        );

        session
            .write_u16_le(GuestMemoryDomain::Arm7, address, 0x1234)
            .expect("ARM7 escreve no mesmo registrador compartilhado");
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm9, address),
            Ok(0x1234)
        );
        assert_eq!(session.allocated_bytes(), 0);
        assert_eq!(session.region_count(), 0);
    }

    #[test]
    fn guest_session_mmio_drives_its_registered_arm7_peer_via_os_restore_interrupts() {
        use crate::os_irq_ffi::{OS_DisableInterrupts, OS_RestoreInterrupts};
        use arkeon_ds_services::OsThreadHostRuntime;

        let mut session = GuestMemorySession::new(32, 16);
        let runtime = OsThreadHostRuntime::new().expect("criar scheduler guest");
        let (launcher, _) = runtime.system_threads().expect("threads Nitro");
        let queue = runtime
            .create_wait_queue(launcher)
            .expect("fila para vínculo da thread guest");
        session
            .install_arm7_startup_peer(&runtime)
            .expect("conectar o peer ao IPCSYNC desta sessão");

        let ipc_sync = GuestAddress::new(PXI_INTF_GUEST_ADDRESS);
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm7, ipc_sync),
            Ok(0x0800),
            "o peer da sessão publica o nibble inicial 8"
        );

        let _binding = runtime
            .bind_current_thread(launcher, queue)
            .expect("vincular launcher ao run-token");
        assert_eq!(OS_DisableInterrupts(), 0);

        session
            .write_u16_le(GuestMemoryDomain::Arm9, ipc_sync, 0x0800)
            .expect("ARM9 ecoa o nibble pelo MMIO guest");
        assert_eq!(OS_RestoreInterrupts(0), 0x80);

        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm7, ipc_sync),
            Ok(0x0708),
            "o retorno C avança o peer real anexado à sessão e o ARM7 vê o eco ARM9"
        );
        assert_eq!(OS_DisableInterrupts(), 0);
        session
            .write_u16_le(GuestMemoryDomain::Arm9, ipc_sync, 0x0700)
            .expect("ARM9 ecoa o segundo nibble");
        assert_eq!(OS_RestoreInterrupts(0), 0x80);
        assert_eq!(
            session.read_u16_le(GuestMemoryDomain::Arm7, ipc_sync),
            Ok(0x0607)
        );
    }

    #[test]
    fn session_rejects_partial_and_wide_accesses_to_the_pxi_register() {
        let mut session = GuestMemorySession::new(32, 16);
        let address = GuestAddress::new(PXI_INTF_GUEST_ADDRESS);
        let mut byte = [0_u8; 1];

        assert_eq!(
            session.read(GuestMemoryDomain::Arm9, address, &mut byte),
            Err(GuestMemoryError::UnsupportedMmioAccess { address, length: 1 })
        );
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm9, address),
            Err(GuestMemoryError::UnsupportedMmioAccess { address, length: 4 })
        );
        assert_eq!(
            session.write(
                GuestMemoryDomain::Arm7,
                GuestAddress::new(PXI_INTF_GUEST_ADDRESS + 1),
                &[0xFF]
            ),
            Err(GuestMemoryError::UnsupportedMmioAccess {
                address: GuestAddress::new(PXI_INTF_GUEST_ADDRESS + 1),
                length: 1,
            })
        );
        let mi_address = GuestAddress::new(MI_EXMEMCNT_GUEST_ADDRESS);
        assert_eq!(
            session.read(GuestMemoryDomain::Arm7, mi_address, &mut byte),
            Err(GuestMemoryError::UnsupportedMmioAccess {
                address: mi_address,
                length: 1,
            })
        );
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm9, mi_address),
            Err(GuestMemoryError::UnsupportedMmioAccess {
                address: mi_address,
                length: 4,
            })
        );
        assert_eq!(session.allocated_bytes(), 0);
        assert_eq!(session.region_count(), 0);
    }

    #[test]
    fn session_owns_zeroed_regions_and_tracks_release_capacity() {
        let mut session = GuestMemorySession::new(32, 16);
        let id = session
            .allocate_region(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_3000), 12)
            .expect("alocar região própria");

        assert_eq!(session.region_count(), 1);
        assert_eq!(session.allocated_bytes(), 12);
        assert_eq!(
            session
                .region_range(GuestMemoryDomain::Arm9, id)
                .map(GuestAddressRange::len),
            Some(12)
        );

        let mut zeroed = [0xFF_u8; 12];
        session
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_3000),
                &mut zeroed,
            )
            .expect("ler região zerada");
        assert_eq!(zeroed, [0; 12]);

        session
            .write_u32_le(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_3004),
                0xA1B2_C3D4,
            )
            .expect("escrever palavra na sessão");
        assert_eq!(
            session.read_u32_le(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_3004)),
            Ok(0xA1B2_C3D4)
        );

        let backing = session
            .release_region(GuestMemoryDomain::Arm9, id)
            .expect("liberar região");
        assert_eq!(backing.len(), 12);
        assert_eq!(&backing[4..8], &[0xD4, 0xC3, 0xB2, 0xA1]);
        assert_eq!(session.region_count(), 0);
        assert_eq!(session.allocated_bytes(), 0);
    }

    #[test]
    fn session_replaces_owned_region_without_changing_its_identity() {
        let mut session = GuestMemorySession::new(32, 16);
        let id = session
            .allocate_region(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_1000), 8)
            .expect("alocar região original");
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_1000),
                &[0x11; 8],
            )
            .expect("preencher região original");

        session
            .replace_region(
                GuestMemoryDomain::Arm9,
                id,
                GuestAddress::new(0x0200_1000),
                &[0x22; 12],
            )
            .expect("substituir backing na mesma janela");

        assert_eq!(session.region_count(), 1);
        assert_eq!(session.allocated_bytes(), 12);
        assert_eq!(
            session
                .region_range(GuestMemoryDomain::Arm9, id)
                .map(GuestAddressRange::len),
            Some(12)
        );
        let mut bytes = [0_u8; 12];
        session
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_1000),
                &mut bytes,
            )
            .expect("ler novo backing");
        assert_eq!(bytes, [0x22; 12]);
    }

    #[test]
    fn failed_region_replacement_preserves_the_resident_mapping_and_bytes() {
        let mut session = GuestMemorySession::new(32, 16);
        let resident = session
            .allocate_region(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_1000), 8)
            .expect("alocar overlay residente");
        let _neighbor = session
            .allocate_region(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_2000), 8)
            .expect("alocar região vizinha");
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_1000),
                &[0x11; 8],
            )
            .expect("preencher overlay residente");

        assert!(matches!(
            session.replace_region(
                GuestMemoryDomain::Arm9,
                resident,
                GuestAddress::new(0x0200_1FFC),
                &[0x22; 8],
            ),
            Err(GuestMemoryError::OverlappingRegions { .. })
        ));
        assert_eq!(
            session
                .region_range(GuestMemoryDomain::Arm9, resident)
                .map(GuestAddressRange::len),
            Some(8)
        );
        assert_eq!(session.allocated_bytes(), 16);
        let mut bytes = [0_u8; 8];
        session
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_1000),
                &mut bytes,
            )
            .expect("overlay anterior continua residente");
        assert_eq!(bytes, [0x11; 8]);
    }

    #[test]
    fn session_pointer_resolution_uses_ram_and_graphics_backings_but_refuses_unmapped_devices() {
        let mut session = GuestMemorySession::new(4096, 1024);
        session
            .allocate_region(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_8000), 64)
            .expect("alocar RAM guest");

        let pointer = session
            .resolve_host_pointer(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_8008),
                8,
                8,
            )
            .expect("resolver ponteiro para RAM comum");
        assert_eq!((pointer.as_ptr() as usize) % 8, 0);

        let palette = session
            .resolve_host_pointer(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0500_0000),
                4,
                4,
            )
            .expect("resolver backing físico da palette ARM9");
        assert_eq!((palette.as_ptr() as usize) % 4, 0);

        let oam = session
            .resolve_host_pointer(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0700_0000),
                4,
                4,
            )
            .expect("resolver backing físico da OAM ARM9");
        assert_eq!((oam.as_ptr() as usize) % 4, 0);
        assert_ne!(palette, oam);

        for address in [
            0x0400_0000,
            0x0400_0130,
            0x0400_0180,
            0x0400_0240,
            0x0600_0000,
            super::HW_BUTTON_XY_BUFFER_ADDRESS,
            super::HW_MAIN_MEM_SYSTEM_ADDRESS,
            super::HW_LOCK_ID_FLAG_MAIN_ADDRESS,
        ] {
            assert!(
                matches!(
                    session.resolve_host_pointer(
                        GuestMemoryDomain::Arm9,
                        GuestAddress::new(address),
                        4,
                        4,
                    ),
                    Err(GuestMemoryError::UnsupportedMmioAccess { .. })
                ),
                "dispositivo {address:#010x} sem backing contíguo não pode virar ponteiro"
            );
        }

        for address in [0x0500_0000, 0x0700_0000] {
            assert!(
                matches!(
                    session.resolve_host_pointer(
                        GuestMemoryDomain::Arm7,
                        GuestAddress::new(address),
                        4,
                        4,
                    ),
                    Err(GuestMemoryError::UnsupportedMmioAccess { .. })
                ),
                "dispositivo gráfico {address:#010x} não deve ser exposto ao ARM7"
            );
        }
    }

    #[test]
    fn session_enforces_per_region_and_total_memory_limits() {
        let mut session = GuestMemorySession::new(12, 8);
        assert_eq!(
            session.allocate_region(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_4000), 9),
            Err(GuestMemoryError::RegionTooLarge {
                requested: 9,
                maximum: 8,
            })
        );

        let _first = session
            .allocate_region(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_4000), 8)
            .expect("alocar dentro do limite");
        assert_eq!(
            session.allocate_region(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_4010), 8),
            Err(GuestMemoryError::SessionCapacityExceeded {
                requested: 8,
                allocated: 8,
                maximum: 12,
            })
        );
        assert_eq!(session.allocated_bytes(), 8);
        assert_eq!(session.region_count(), 1);
    }

    #[test]
    fn session_rejects_overlap_and_unknown_release_without_changing_accounting() {
        let mut session = GuestMemorySession::new(32, 16);
        let id = session
            .allocate_region(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_5000), 8)
            .expect("alocar primeira região");
        assert!(matches!(
            session.allocate_region(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_5004), 8),
            Err(GuestMemoryError::OverlappingRegions { .. })
        ));
        assert_eq!(
            session.release_region(GuestMemoryDomain::Arm9, GuestMemoryRegionId(u64::MAX)),
            Err(GuestMemoryError::UnknownRegionId {
                region_id: u64::MAX
            })
        );
        assert_eq!(session.allocated_bytes(), 8);
        assert_eq!(session.region_count(), 1);
        let _ = session
            .release_region(GuestMemoryDomain::Arm9, id)
            .expect("liberar região conhecida");
    }

    #[test]
    fn arm9_and_arm7_keep_identical_numeric_addresses_in_separate_spaces() {
        let mut session = GuestMemorySession::new(32, 16);
        let arm9_id = session
            .allocate_region(GuestMemoryDomain::Arm9, GuestAddress::new(0x0200_0000), 4)
            .expect("alocar região ARM9");
        let arm7_id = session
            .allocate_region(GuestMemoryDomain::Arm7, GuestAddress::new(0x0200_0000), 4)
            .expect("alocar região ARM7");

        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_0000),
                &[0xA9; 4],
            )
            .expect("escrever no espaço ARM9");
        session
            .write(
                GuestMemoryDomain::Arm7,
                GuestAddress::new(0x0200_0000),
                &[0xA7; 4],
            )
            .expect("escrever no espaço ARM7");

        let mut arm9 = [0_u8; 4];
        let mut arm7 = [0_u8; 4];
        session
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(0x0200_0000),
                &mut arm9,
            )
            .expect("ler espaço ARM9");
        session
            .read(
                GuestMemoryDomain::Arm7,
                GuestAddress::new(0x0200_0000),
                &mut arm7,
            )
            .expect("ler espaço ARM7");

        assert_eq!(arm9, [0xA9; 4]);
        assert_eq!(arm7, [0xA7; 4]);
        assert_eq!(session.allocated_bytes(), 8);
        assert_eq!(session.region_count(), 2);
        assert_eq!(
            session
                .region_range(GuestMemoryDomain::Arm9, arm9_id)
                .map(GuestAddressRange::len),
            Some(4)
        );
        assert_eq!(
            session
                .region_range(GuestMemoryDomain::Arm7, arm7_id)
                .map(GuestAddressRange::len),
            Some(4)
        );
    }

    #[test]
    fn reads_and_writes_only_inside_registered_guest_region() {
        let mut backing = [0_u8; 16];
        let mut memory = GuestMemoryMap::new();
        let id = memory
            .map_region(GuestAddress::new(0x0200_1000), &mut backing)
            .expect("mapear Main RAM sintética");

        assert_eq!(memory.region_count(), 1);
        assert_eq!(
            memory.region_range(id),
            Some(
                GuestAddressRange::new(GuestAddress::new(0x0200_1000), 16)
                    .expect("intervalo válido")
            )
        );

        memory
            .write(GuestAddress::new(0x0200_1004), &[0x11, 0x22, 0x33, 0x44])
            .expect("escrever bytes guest");
        let mut output = [0_u8; 4];
        memory
            .read(GuestAddress::new(0x0200_1004), &mut output)
            .expect("ler bytes guest");

        assert_eq!(output, [0x11, 0x22, 0x33, 0x44]);
    }

    #[test]
    fn host_pointer_resolution_checks_range_alignment_and_stable_backing() {
        let mut memory = GuestMemoryMap::new();
        let first_start = GuestAddress::new(0x0200_8000);
        memory
            .allocate_owned_region(first_start, 64)
            .expect("alocar backing host alinhado");

        let address = GuestAddress::new(first_start.get() + 8);
        let first_pointer = memory
            .resolve_host_pointer(address, 8, 8)
            .expect("resolver ponteiro alinhado");
        assert_eq!((first_pointer.as_ptr() as usize) % 8, 0);

        memory
            .allocate_owned_region(GuestAddress::new(0x0200_4000), 32)
            .expect("adicionar outra região e reordenar o mapa");
        let second_pointer = memory
            .resolve_host_pointer(address, 8, 8)
            .expect("resolver o mesmo backing após crescimento do mapa");
        assert_eq!(first_pointer, second_pointer);

        assert_eq!(
            memory.resolve_host_pointer(address, 0, 1),
            Err(GuestMemoryError::EmptyPointerAccess)
        );
        assert_eq!(
            memory.resolve_host_pointer(address, 4, 3),
            Err(GuestMemoryError::InvalidPointerAlignment(3))
        );
        assert!(matches!(
            memory.resolve_host_pointer(GuestAddress::new(address.get() + 1), 4, 4),
            Err(GuestMemoryError::UnalignedPointer {
                address: GuestAddress(0x0200_8009),
                alignment: 4,
            })
        ));
        assert!(matches!(
            memory.resolve_host_pointer(GuestAddress::new(0x0300_0000), 4, 4),
            Err(GuestMemoryError::UnmappedRange { .. })
        ));
        assert!(matches!(
            memory.resolve_host_pointer(GuestAddress::new(0x0200_803C), 8, 4),
            Err(GuestMemoryError::CrossesRegionBoundary { .. })
        ));
    }

    #[test]
    fn reverse_host_pointer_resolution_returns_only_the_mapped_guest_range() {
        let mut memory = GuestMemoryMap::new();
        let guest_start = GuestAddress::new(0x0200_8000);
        memory
            .allocate_owned_region(guest_start, 64)
            .expect("alocar backing host próprio");

        let guest_address = GuestAddress::new(guest_start.get() + 16);
        let host_pointer = memory
            .resolve_host_pointer(guest_address, 16, 8)
            .expect("resolver o intervalo guest para host");
        assert_eq!(
            memory.resolve_guest_address(host_pointer.as_ptr(), 16, 8),
            Ok(guest_address)
        );

        let last_byte = memory
            .resolve_host_pointer(GuestAddress::new(guest_start.get() + 63), 1, 1)
            .expect("resolver último byte");
        assert!(matches!(
            memory.resolve_guest_address(last_byte.as_ptr(), 2, 1),
            Err(GuestMemoryError::UnmappedHostPointer { access_size: 2, .. })
        ));
        assert!(matches!(
            memory.resolve_guest_address(std::ptr::null(), 4, 4),
            Err(GuestMemoryError::UnmappedHostPointer { .. })
        ));
        assert_eq!(
            memory.resolve_guest_address(host_pointer.as_ptr(), 0, 1),
            Err(GuestMemoryError::EmptyPointerAccess)
        );
        assert_eq!(
            memory.resolve_guest_address(host_pointer.as_ptr(), 4, 3),
            Err(GuestMemoryError::InvalidPointerAlignment(3))
        );
        assert!(matches!(
            memory.resolve_guest_address(0x1234usize as *const u8, 4, 4),
            Err(GuestMemoryError::UnmappedHostPointer { .. })
        ));
    }

    #[test]
    fn reverse_host_pointer_resolution_rejects_borrowed_backings() {
        let mut bytes = [0_u8; 32];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(GuestAddress::new(0x0200_A000), &mut bytes)
            .expect("mapear backing emprestado");
        let pointer = memory
            .resolve_host_pointer(GuestAddress::new(0x0200_A008), 4, 4)
            .expect("resolver ponteiro do backing emprestado");
        assert_eq!(
            memory.resolve_guest_address(pointer.as_ptr(), 4, 4),
            Ok(GuestAddress::new(0x0200_A008))
        );
    }

    #[test]
    fn reads_and_writes_little_endian_wire_words() {
        let mut backing = [0_u8; 8];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(GuestAddress::new(0x0200_2000), &mut backing)
            .expect("mapear região wire");

        memory
            .write_u16_le(GuestAddress::new(0x0200_2000), 0x1234)
            .expect("escrever u16 wire");
        memory
            .write_u32_le(GuestAddress::new(0x0200_2002), 0xA1B2_C3D4)
            .expect("escrever u32 wire");

        assert_eq!(
            memory.read_u16_le(GuestAddress::new(0x0200_2000)),
            Ok(0x1234)
        );
        assert_eq!(
            memory.read_u32_le(GuestAddress::new(0x0200_2002)),
            Ok(0xA1B2_C3D4)
        );

        let mut bytes = [0_u8; 4];
        memory
            .read(GuestAddress::new(0x0200_2002), &mut bytes)
            .expect("ler representação little-endian");
        assert_eq!(bytes, [0xD4, 0xC3, 0xB2, 0xA1]);
    }

    #[test]
    fn rejects_overlapping_regions_without_changing_existing_mapping() {
        let mut first = [0_u8; 16];
        let mut overlapping = [0_u8; 8];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(GuestAddress::new(0x0200_0000), &mut first)
            .expect("mapear primeira região");

        assert!(matches!(
            memory.map_region(GuestAddress::new(0x0200_0008), &mut overlapping),
            Err(GuestMemoryError::OverlappingRegions { .. })
        ));
        assert_eq!(memory.region_count(), 1);
    }

    #[test]
    fn rejects_unmapped_accesses_and_ranges_crossing_a_region_boundary() {
        let mut first = [0_u8; 8];
        let mut second = [0_u8; 8];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(GuestAddress::new(0x0200_0000), &mut first)
            .expect("primeira região");
        memory
            .map_region(GuestAddress::new(0x0200_0010), &mut second)
            .expect("segunda região");

        let mut output = [0_u8; 4];
        assert!(matches!(
            memory.read(GuestAddress::new(0x0300_0000), &mut output),
            Err(GuestMemoryError::UnmappedRange { .. })
        ));
        assert!(matches!(
            memory.read(GuestAddress::new(0x0200_0006), &mut output),
            Err(GuestMemoryError::CrossesRegionBoundary { .. })
        ));
        assert!(matches!(
            memory.read(GuestAddress::new(0x0200_000C), &mut output),
            Err(GuestMemoryError::UnmappedRange { .. })
        ));
    }

    #[test]
    fn rejects_access_that_crosses_two_adjacent_mapped_regions() {
        let mut first = [0x11_u8; 8];
        let mut second = [0x22_u8; 8];
        let mut memory = GuestMemoryMap::new();
        memory
            .map_region(GuestAddress::new(0x0200_0000), &mut first)
            .expect("mapear primeira metade");
        memory
            .map_region(GuestAddress::new(0x0200_0008), &mut second)
            .expect("mapear segunda metade adjacente");

        let mut output = [0_u8; 4];
        assert!(matches!(
            memory.read(GuestAddress::new(0x0200_0006), &mut output),
            Err(GuestMemoryError::CrossesRegionBoundary { .. })
        ));
        assert_eq!(
            memory.read(GuestAddress::new(0x0200_0008), &mut output),
            Ok(())
        );
        assert_eq!(output, [0x22; 4]);

        assert!(matches!(
            memory.write(GuestAddress::new(0x0200_0006), &[0xFF; 4]),
            Err(GuestMemoryError::CrossesRegionBoundary { .. })
        ));
    }

    #[test]
    fn rejects_guest_address_overflow_but_allows_the_last_byte_of_u32_space() {
        let mut memory = GuestMemoryMap::new();
        let mut last_bytes = [0_u8; 4];
        memory
            .map_region(GuestAddress::new(0xFFFF_FFFC), &mut last_bytes)
            .expect("região até o fim do espaço guest");

        memory
            .write(GuestAddress::new(0xFFFF_FFFF), &[0x7A])
            .expect("último byte guest");
        let mut last = [0_u8; 1];
        memory
            .read(GuestAddress::new(0xFFFF_FFFF), &mut last)
            .expect("ler último byte guest");
        assert_eq!(last, [0x7A]);

        assert!(matches!(
            GuestAddressRange::new(GuestAddress::new(0xFFFF_FFFF), 2),
            Err(GuestMemoryError::AddressRangeOverflow { .. })
        ));
    }

    #[test]
    fn rejects_empty_regions_and_preserves_zero_length_access_validation() {
        let mut empty = [];
        let mut backing = [1_u8, 2, 3, 4];
        let mut memory = GuestMemoryMap::new();

        assert_eq!(
            memory.map_region(GuestAddress::new(0x0200_0000), &mut empty),
            Err(GuestMemoryError::EmptyRegion)
        );
        memory
            .map_region(GuestAddress::new(0x0200_0000), &mut backing)
            .expect("região válida");

        memory
            .read(GuestAddress::new(0x0200_0004), &mut [])
            .expect("zero bytes no limite exclusivo");
        assert!(matches!(
            memory.read(GuestAddress::new(0x0300_0000), &mut []),
            Err(GuestMemoryError::UnmappedRange { .. })
        ));
    }
    #[test]
    fn session_publishes_input_registers_and_buffers_per_session() {
        use arkeon_ds_services::{
            DS_KEY_A, DS_KEY_DEBUG, DS_KEY_X, DsInputState, DsTouchPoint,
            HW_BUTTON_XY_BUFFER_ADDRESS, HW_KEYINPUT_REGISTER_ADDRESS,
            HW_TOUCHPANEL_BUFFER_ADDRESS,
        };

        let session = GuestMemorySession::new(16 * 1024, 16 * 1024);
        session
            .set_input_state(DsInputState {
                buttons: DS_KEY_A | DS_KEY_X | DS_KEY_DEBUG,
                touch: Some(DsTouchPoint::new(32, 32).unwrap()),
                lid_closed: false,
            })
            .unwrap();

        assert_eq!(session.input_snapshot().keyinput, 0x03FF);
        let snapshot = session.publish_input_frame();
        assert_eq!(snapshot.frame_number, 0);
        assert_eq!(snapshot.keyinput, 0x03FE);
        assert_eq!(snapshot.button_xy, 0x0800);
        // O frame publica os sinais digitais; a leitura ADC ocorre via PXI tag 6.
        assert_eq!(snapshot.touch_sample, 0);

        let mut keyinput = [0_u8; 2];
        session
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(HW_KEYINPUT_REGISTER_ADDRESS),
                &mut keyinput,
            )
            .unwrap();
        assert_eq!(u16::from_le_bytes(keyinput), 0x03FE);

        let mut xy = [0_u8; 2];
        session
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(HW_BUTTON_XY_BUFFER_ADDRESS),
                &mut xy,
            )
            .unwrap();
        assert_eq!(u16::from_le_bytes(xy), 0x0800);

        let mut touch = [0_u8; 4];
        session
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(HW_TOUCHPANEL_BUFFER_ADDRESS),
                &mut touch,
            )
            .unwrap();
        // A publicação do frame atualiza KEYINPUT e XY; o ADC do stylus só
        // altera HW_TOUCHPANEL_BUF após um comando de amostragem do Touch Panel.
        assert_eq!(u32::from_le_bytes(touch), 0);

        let untouched_session = GuestMemorySession::new(16 * 1024, 16 * 1024);
        assert_eq!(untouched_session.input_snapshot().keyinput, 0x03FF);
        assert_eq!(untouched_session.input_snapshot().button_xy, 0x2C00);
        assert_eq!(untouched_session.input_snapshot().touch_sample, 0);
    }

    #[test]
    fn session_input_lid_close_suppresses_touch_and_appears_in_xy_buffer() {
        use arkeon_ds_services::{DsInputState, DsTouchPoint, HW_BUTTON_XY_BUFFER_ADDRESS};

        let session = GuestMemorySession::new(16 * 1024, 16 * 1024);
        session
            .set_input_state(DsInputState {
                buttons: 0,
                touch: Some(DsTouchPoint::new(100, 70).unwrap()),
                lid_closed: true,
            })
            .unwrap();
        let snapshot = session.publish_input_frame();

        assert_eq!(snapshot.button_xy, 0xAC00);
        assert_eq!(snapshot.touch_sample, 0);

        let mut xy = [0_u8; 2];
        session
            .read(
                GuestMemoryDomain::Arm7,
                GuestAddress::new(HW_BUTTON_XY_BUFFER_ADDRESS),
                &mut xy,
            )
            .unwrap();
        assert_eq!(u16::from_le_bytes(xy), 0xAC00);
    }

    static RTC_PXI_RESPONSE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    fn record_rtc_response(tag: u8, data: u32, error: bool) {
        if tag == arkeon_ds_services::RTC_PXI_FIFO_TAG && !error {
            RTC_PXI_RESPONSE.store(data, std::sync::atomic::Ordering::Release);
        }
    }

    #[test]
    fn rtc_tag_is_served_by_arm7_and_replies_through_the_reverse_fifo() {
        use arkeon_ds_services::{
            HostRtcClock, RTC_PXI_FIFO_TAG, RTC_PXI_RESULT_SUCCESS, RtcDateTime,
        };

        let session = GuestMemorySession::new(16 * 1024, 16 * 1024);
        let service = session.pxi_receive_service();
        assert!(service.initialize_endpoint(GuestMemoryDomain::Arm9));
        assert!(service.initialize_endpoint(GuestMemoryDomain::Arm7));

        let mut clock = HostRtcClock::new(-180).expect("offset civil válido");
        clock.set_fixed_time(RtcDateTime::new(2026, 12, 7, 12, 34, 56).expect("data RTC válida"));
        service.configure_rtc_clock(clock);
        service
            .set_callback(
                GuestMemoryDomain::Arm9,
                RTC_PXI_FIFO_TAG,
                Some(record_rtc_response),
            )
            .expect("registrar callback para inspecionar resposta");

        let command = 0x10_u8;
        let request = PxiMessage::new(RTC_PXI_FIFO_TAG, u32::from(command) << 8, false)
            .expect("mensagem RTC válida");
        service
            .send_word(GuestMemoryDomain::Arm9, request)
            .expect("enviar comando RTC ARM9→ARM7");

        assert_eq!(
            service
                .dispatch_one(GuestMemoryDomain::Arm7)
                .expect("processar comando RTC ARM7"),
            PxiDispatchOutcome::RtcCommandProcessed {
                tag: RTC_PXI_FIFO_TAG,
                command,
                result: RTC_PXI_RESULT_SUCCESS,
            }
        );

        let mut date = [0_u8; 4];
        let mut time = [0_u8; 4];
        assert!(
            session
                .os_system_work()
                .read_rtc_register_bytes(0, &mut date)
        );
        assert!(
            session
                .os_system_work()
                .read_rtc_register_bytes(4, &mut time)
        );
        assert_ne!(u32::from_le_bytes(date), 0);
        assert_ne!(u32::from_le_bytes(time), 0);

        assert_eq!(
            service
                .dispatch_one(GuestMemoryDomain::Arm9)
                .expect("receber resposta RTC ARM7→ARM9"),
            PxiDispatchOutcome::CallbackInvoked {
                tag: RTC_PXI_FIFO_TAG,
            }
        );
        assert_eq!(
            RTC_PXI_RESPONSE.load(std::sync::atomic::Ordering::Acquire),
            (u32::from(command) << 8) | u32::from(RTC_PXI_RESULT_SUCCESS)
        );
    }

    #[test]
    fn session_routes_display_registers_palette_ram_and_oam_to_graphics_snapshot() {
        use arkeon_ds_services::{
            DISPLAY_MAIN_REGISTERS_BASE, DISPLAY_SUB_REGISTERS_BASE, DS_OAM_BASE,
            DS_PALETTE_RAM_BASE,
        };

        let mut session = GuestMemorySession::new(32, 16);
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(DISPLAY_MAIN_REGISTERS_BASE),
                &[0x01, 0x02, 0x03, 0x04],
            )
            .expect("escrever registradores do engine principal");
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(DISPLAY_SUB_REGISTERS_BASE),
                &[0x11, 0x12, 0x13, 0x14],
            )
            .expect("escrever registradores do engine secundário");
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(DS_PALETTE_RAM_BASE + 0x10),
                &[0x21, 0x22],
            )
            .expect("escrever palette RAM");
        session
            .write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(DS_OAM_BASE + 0x20),
                &[0x31, 0x32, 0x33, 0x34],
            )
            .expect("escrever OAM");

        let snapshot = session.display_memory_snapshot();
        assert_eq!(&snapshot.main_registers()[..4], &[0x01, 0x02, 0x03, 0x04]);
        assert_eq!(&snapshot.sub_registers()[..4], &[0x11, 0x12, 0x13, 0x14]);
        assert_eq!(&snapshot.palette_ram()[0x10..0x12], &[0x21, 0x22]);
        assert_eq!(&snapshot.oam()[0x20..0x24], &[0x31, 0x32, 0x33, 0x34]);
        assert!(snapshot.generation() >= 4);
    }

    #[test]
    fn session_publishes_dispstat_vcount_and_enabled_scanline_irq_edges() {
        use arkeon_ds_services::{
            DISPSTAT_HBLANK_IRQ_ENABLE, DISPSTAT_VBLANK_IRQ_ENABLE, DISPSTAT_VCOUNT_IRQ_ENABLE,
        };

        const DISPSTAT: u32 = 0x0400_0004;
        const VCOUNT: u32 = 0x0400_0006;
        let mut session = GuestMemorySession::new(32, 16);
        let compare_line = 42_u16;
        let config = (compare_line << 8)
            | DISPSTAT_HBLANK_IRQ_ENABLE
            | DISPSTAT_VBLANK_IRQ_ENABLE
            | DISPSTAT_VCOUNT_IRQ_ENABLE;
        session
            .write_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(DISPSTAT), config)
            .expect("configurar DISPSTAT por MMIO");

        let before_hblank = session
            .update_display_timing(0, 41, 1_605)
            .expect("publicar posição visível");
        assert!(!before_hblank.hblank_irq_requested);
        assert_eq!(
            session
                .read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(VCOUNT))
                .unwrap(),
            41
        );

        let hblank = session
            .update_display_timing(0, 41, 1_606)
            .expect("iniciar HBlank");
        assert!(hblank.hblank_irq_requested);
        assert_eq!(
            session
                .read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(DISPSTAT))
                .unwrap()
                & 0x0002,
            0x0002
        );

        let vcount = session
            .update_display_timing(0, 42, 0)
            .expect("comparar VCOUNT/LYC");
        assert!(vcount.vcount_irq_requested);
        assert_eq!(
            session
                .read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(VCOUNT))
                .unwrap(),
            compare_line
        );

        let vblank = session
            .update_display_timing(0, 192, 0)
            .expect("iniciar VBlank");
        assert!(vblank.vblank_irq_requested);
        assert_eq!(
            session
                .read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(DISPSTAT))
                .unwrap()
                & 0x0001,
            0x0001
        );

        session
            .update_display_timing(0, 262, 0)
            .expect("encerrar VBlank");
        assert_eq!(
            session
                .read_u16_le(GuestMemoryDomain::Arm9, GuestAddress::new(DISPSTAT))
                .unwrap()
                & 0x0001,
            0
        );
    }

    #[test]
    fn session_publishes_scanline_position_to_initialized_v_alarm_state() {
        let mut session = GuestMemorySession::new(32, 16);

        // Display timing may advance before OS_InitVAlarm, but an unavailable
        // VAlarm subsystem must keep its power-on snapshot untouched.
        session
            .update_display_timing(3, 27, 0)
            .expect("publicar scanline antes de inicializar VAlarm");
        assert!(!session.v_alarm_is_available());
        assert_eq!(session.v_alarm_state().frame_count(), 0);
        assert_eq!(session.v_alarm_state().previous_v_count(), 0);

        assert!(session.initialize_v_alarm_once());
        session
            .update_display_timing(3, 27, 0)
            .expect("publicar frame/VCOUNT após inicializar VAlarm");
        assert_eq!(session.v_alarm_state().frame_count(), 3);
        assert_eq!(session.v_alarm_state().previous_v_count(), 27);

        session
            .update_display_timing(4, 192, 0)
            .expect("publicar entrada em VBlank");
        assert_eq!(session.v_alarm_state().frame_count(), 4);
        assert_eq!(session.v_alarm_state().previous_v_count(), 192);
    }

    #[test]
    fn session_dispatches_direct_gx_fifo_and_exposes_pipe_busy_state() {
        use arkeon_ds_services::geometry_fifo::{GX_GXFIFO_ADDRESS_BASE, GX_STATUS_ADDRESS};

        let mut session = GuestMemorySession::new(32, 16);
        let fifo = GuestAddress::new(GX_GXFIFO_ADDRESS_BASE);
        let status = GuestAddress::new(GX_STATUS_ADDRESS);
        session
            .write_u32_le(GuestMemoryDomain::Arm9, fifo, 0x15)
            .expect("enfileirar IDENTITY pelo GXFIFO");

        let status_word = session
            .read_u32_le(GuestMemoryDomain::Arm9, status)
            .expect("ler GXSTAT");
        assert_eq!(status_word & (1 << 26), 1 << 26);
        assert_ne!(status_word & (1 << 27), 0);

        session
            .write_u32_le(GuestMemoryDomain::Arm9, fifo, 0)
            .expect("consumir dummy zero exigido");
        let entry = session
            .take_geometry_fifo_pipe_entry()
            .expect("retirar IDENTITY do PIPE");
        assert_eq!(entry.opcode, 0x15);
        assert_eq!(
            session
                .read_u32_le(GuestMemoryDomain::Arm9, status)
                .unwrap()
                & (1 << 27),
            0
        );
    }

    #[test]
    fn session_exposes_gx_position_vector_and_box_test_results() {
        use arkeon_ds_services::geometry_fifo::{
            GX_POSITION_TEST_RESULT_ADDRESS, GX_STATUS_ADDRESS, GX_VECTOR_TEST_RESULT_ADDRESS,
        };

        let mut session = GuestMemorySession::new(32, 16);
        session.set_geometry_test_results(
            [0x1000, 0x2000, 0x3000, 0x1000],
            [0x0200, -0x0200, 0x0400],
            true,
        );
        assert_eq!(
            session
                .read_u32_le(
                    GuestMemoryDomain::Arm9,
                    GuestAddress::new(GX_POSITION_TEST_RESULT_ADDRESS),
                )
                .unwrap(),
            0x1000
        );
        let mut vector_x = [0_u8; 2];
        session
            .read(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(GX_VECTOR_TEST_RESULT_ADDRESS),
                &mut vector_x,
            )
            .unwrap();
        assert_eq!(i16::from_le_bytes(vector_x), 0x0200);
        assert_ne!(
            session
                .read_u32_le(
                    GuestMemoryDomain::Arm9,
                    GuestAddress::new(GX_STATUS_ADDRESS)
                )
                .unwrap()
                & (1 << 1),
            0
        );
        assert!(matches!(
            session.write(
                GuestMemoryDomain::Arm9,
                GuestAddress::new(GX_POSITION_TEST_RESULT_ADDRESS),
                &[0; 4],
            ),
            Err(GuestMemoryError::UnsupportedMmioAccess { .. })
        ));
    }

    #[test]
    fn session_dispatches_indirect_gx_ports_and_rejects_wrong_width() {
        use arkeon_ds_services::geometry_fifo::{GX_COMMAND_PORTS_ADDRESS_BASE, GX_STATUS_ADDRESS};

        let mut session = GuestMemorySession::new(32, 16);
        let port = GuestAddress::new(GX_COMMAND_PORTS_ADDRESS_BASE);
        let status = GuestAddress::new(GX_STATUS_ADDRESS);
        session
            .write_u32_le(GuestMemoryDomain::Arm9, port, 2)
            .expect("enviar MTX_MODE pela porta indireta");
        let status_word = session
            .read_u32_le(GuestMemoryDomain::Arm9, status)
            .unwrap();
        assert_ne!(status_word & (1 << 27), 0);

        let entry = session.take_geometry_fifo_pipe_entry().unwrap();
        assert_eq!(entry.opcode, 0x10);
        assert_eq!(entry.parameter, 2);
        assert_eq!(
            session.write(GuestMemoryDomain::Arm9, port, &[1, 0]),
            Err(GuestMemoryError::UnsupportedMmioAccess {
                address: port,
                length: 2
            })
        );
    }

    #[test]
    fn session_maps_last_indirect_ports_to_box_position_and_vector_tests() {
        use arkeon_ds_services::geometry_fifo::GX_COMMAND_PORTS_ADDRESS_BASE;

        let mut session = GuestMemorySession::new(32, 16);
        let box_port = GuestAddress::new(GX_COMMAND_PORTS_ADDRESS_BASE + 0x60 * 4);
        let position_port = GuestAddress::new(GX_COMMAND_PORTS_ADDRESS_BASE + 0x61 * 4);
        let vector_port = GuestAddress::new(GX_COMMAND_PORTS_ADDRESS_BASE + 0x62 * 4);

        session
            .write_u32_le(GuestMemoryDomain::Arm9, box_port, 1)
            .unwrap();
        session
            .write_u32_le(GuestMemoryDomain::Arm9, box_port, 2)
            .unwrap();
        assert_eq!(session.take_geometry_fifo_pipe_entry(), None);
        session
            .write_u32_le(GuestMemoryDomain::Arm9, box_port, 3)
            .unwrap();
        for expected in [1, 2, 3] {
            let entry = session.take_geometry_fifo_pipe_entry().unwrap();
            assert_eq!(entry.opcode, 0x70);
            assert_eq!(entry.parameter, expected);
        }

        for expected in [4, 5] {
            session
                .write_u32_le(GuestMemoryDomain::Arm9, position_port, expected)
                .unwrap();
        }
        session
            .write_u32_le(GuestMemoryDomain::Arm9, vector_port, 6)
            .unwrap();
        let entries = [
            session.take_geometry_fifo_pipe_entry().unwrap(),
            session.take_geometry_fifo_pipe_entry().unwrap(),
            session.take_geometry_fifo_pipe_entry().unwrap(),
        ];
        assert_eq!(entries[0].opcode, 0x71);
        assert_eq!(entries[1].opcode, 0x71);
        assert_eq!(entries[2].opcode, 0x72);
    }
}
