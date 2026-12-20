//! PXI startup-handshake contract for the ARM9/ARM7 FIFO link.
//!
//! This module models only the IPCSYNC nibble handshake used by
//! PXI_InitFifo. It is a protocol primitive, not an ARM7 CPU or firmware
//! emulator, and it does not implement FIFO message responders.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// Hardware IPC FIFO depth on Nintendo DS.
pub const PXI_FIFO_DEPTH: usize = 16;
/// Shared guest address of ARM9 SUBPINTF / ARM7 MAINPINTF.
pub const PXI_INTF_GUEST_ADDRESS: u32 = 0x0400_0180;
/// Guest MMIO address of IPCFIFOCNT (ARM9/ARM7 local FIFO view).
pub const PXI_IPCFIFOCNT_GUEST_ADDRESS: u32 = 0x0400_0184;
/// Guest MMIO address of the processor-local IPC send register.
pub const PXI_SEND_FIFO_GUEST_ADDRESS: u32 = 0x0400_0188;
/// Guest MMIO address of the processor-local IPC receive register.
pub const PXI_RECV_FIFO_GUEST_ADDRESS: u32 = 0x0410_0000;
/// Four-bit processor status field written in bits 8-11 of PXI_INTF.
pub const PXI_INTF_SYNC_OUTPUT_MASK: u16 = 0x0F00;
/// Four-bit peer status field observed in bits 0-3 of PXI_INTF.
pub const PXI_INTF_SYNC_INPUT_MASK: u16 = 0x000F;
/// Number of callback tags representable by a PXI message.
pub const PXI_MAX_FIFO_TAGS: u8 = 32;
/// Maximum payload carried by one PXIFifoMessage.
pub const PXI_MAX_MESSAGE_DATA: u32 = (1 << 26) - 1;

const IPCFIFOCNT_SEND_EMPTY: u16 = 0x0001;
const IPCFIFOCNT_SEND_FULL: u16 = 0x0002;
const IPCFIFOCNT_SEND_IRQ: u16 = 0x0004;
/// Write-one command bit that clears the ARM9-to-ARM7 send FIFO.
pub const PXI_IPCFIFOCNT_SEND_CLEAR: u16 = 0x0008;
const IPCFIFOCNT_RECV_EMPTY: u16 = 0x0100;
const IPCFIFOCNT_RECV_FULL: u16 = 0x0200;
const IPCFIFOCNT_RECV_IRQ: u16 = 0x0400;
const IPCFIFOCNT_ERROR: u16 = 0x4000;
const IPCFIFOCNT_ENABLE: u16 = 0x8000;

/// One tagged message exchanged through the DS IPC FIFO.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PxiMessage {
    tag: u8,
    error: bool,
    data: u32,
}

impl PxiMessage {
    /// Creates a message after validating its five-bit tag and 26-bit payload.
    pub fn new(tag: u8, data: u32, error: bool) -> Result<Self, PxiMessageError> {
        if tag >= PXI_MAX_FIFO_TAGS {
            return Err(PxiMessageError::InvalidTag(tag));
        }
        if data > PXI_MAX_MESSAGE_DATA {
            return Err(PxiMessageError::DataOutOfRange(data));
        }
        Ok(Self { tag, error, data })
    }

    /// Decodes the Nitro PXIFifoMessage bit layout.
    #[must_use]
    pub const fn decode(word: u32) -> Self {
        Self {
            tag: (word & 0x1F) as u8,
            error: ((word >> 5) & 1) != 0,
            data: word >> 6,
        }
    }

    /// Encodes tag in bits 0-4, error in bit 5 and data in bits 6-31.
    #[must_use]
    pub const fn encode(self) -> u32 {
        (self.tag as u32) | ((self.error as u32) << 5) | (self.data << 6)
    }

    /// Returns the five-bit PXI tag.
    #[must_use]
    pub const fn tag(self) -> u8 {
        self.tag
    }

    /// Returns whether the sender marked the message as an error response.
    #[must_use]
    pub const fn is_error(self) -> bool {
        self.error
    }

    /// Returns the 26-bit message payload.
    #[must_use]
    pub const fn data(self) -> u32 {
        self.data
    }
}

/// Invalid fields when constructing a PXI wire message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PxiMessageError {
    /// The tag is outside the five-bit PXI range.
    InvalidTag(u8),
    /// The payload does not fit the 26 data bits.
    DataOutOfRange(u32),
}

impl Display for PxiMessageError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTag(tag) => write!(formatter, "PXI tag {tag} is outside 0..32"),
            Self::DataOutOfRange(data) => write!(
                formatter,
                "PXI payload {data:#x} does not fit the 26-bit message field"
            ),
        }
    }
}

impl Error for PxiMessageError {}

/// Errors returned by the two-direction host representation of IPC FIFO.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PxiTransportError {
    /// FIFO operations are unavailable before PXI_InitFifo enables them.
    Disabled,
    /// The hardware FIFO's 16-word capacity is exhausted.
    Full,
    /// No word is waiting in the selected receive FIFO.
    Empty,
    /// The endpoint had a sticky FIFO error; the failed operation acknowledged it.
    StickyError,
}

impl Display for PxiTransportError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disabled => formatter.write_str("PXI FIFO is not enabled"),
            Self::Full => formatter.write_str("PXI FIFO is full"),
            Self::Empty => formatter.write_str("PXI FIFO is empty"),
            Self::StickyError => {
                formatter.write_str("PXI FIFO sticky error was acknowledged; retry the operation")
            }
        }
    }
}

impl Error for PxiTransportError {}

/// Read-only state of the IPCFIFOCNT register as observed by the ARM9.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PxiFifoStatus {
    /// Whether the ARM9-to-ARM7 send FIFO contains no words.
    pub send_empty: bool,
    /// Whether the ARM9-to-ARM7 send FIFO has reached capacity.
    pub send_full: bool,
    /// Whether the ARM7-to-ARM9 receive FIFO contains no words.
    pub receive_empty: bool,
    /// Whether the ARM7-to-ARM9 receive FIFO has reached capacity.
    pub receive_full: bool,
    /// Sticky hardware FIFO error bit.
    pub error: bool,
    /// Whether both FIFO directions are enabled.
    pub enabled: bool,
    /// Whether send-empty interrupts are enabled.
    pub send_irq_enabled: bool,
    /// Whether receive-not-empty interrupts are enabled.
    pub receive_irq_enabled: bool,
}

impl PxiFifoStatus {
    /// Packs status flags into NitroSDK's IPCFIFOCNT bit positions.
    #[must_use]
    pub const fn register_value(self) -> u16 {
        let mut value = 0_u16;
        if self.send_empty {
            value |= IPCFIFOCNT_SEND_EMPTY;
        }
        if self.send_full {
            value |= IPCFIFOCNT_SEND_FULL;
        }
        if self.send_irq_enabled {
            value |= IPCFIFOCNT_SEND_IRQ;
        }
        if self.receive_empty {
            value |= IPCFIFOCNT_RECV_EMPTY;
        }
        if self.receive_full {
            value |= IPCFIFOCNT_RECV_FULL;
        }
        if self.receive_irq_enabled {
            value |= IPCFIFOCNT_RECV_IRQ;
        }
        if self.error {
            value |= IPCFIFOCNT_ERROR;
        }
        if self.enabled {
            value |= IPCFIFOCNT_ENABLE;
        }
        value
    }
}

/// Nitro-shaped receive callback used by one PXI endpoint.
pub type PxiReceiveCallback = fn(tag: u8, data: u32, error: bool);

/// NitroSDK PXIFifoCallback ABI: int tag, u32 data, BOOL err.
pub type PxiCReceiveCallback =
    extern "C" fn(tag: core::ffi::c_int, data: u32, error: core::ffi::c_int);

/// One callback entry, preserving its native Rust or Nitro C calling convention.
#[derive(Debug, Clone, Copy)]
pub enum PxiCallbackEntry {
    /// Callback implemented as a native Rust function.
    Rust(PxiReceiveCallback),
    /// Callback using the NitroSDK C ABI.
    C(PxiCReceiveCallback),
}

/// Callback table for one processor's PXI endpoint.
///
/// The ready mask mirrors the 32-bit callback-present indicator used by the
/// SDK's PXI_IsCallbackReady path. This value is host state only; publishing
/// it into guest OSSystemWork memory remains a separate runtime integration.
#[derive(Debug, Clone, Copy)]
pub struct PxiCallbackTable {
    callbacks: [Option<PxiCallbackEntry>; PXI_MAX_FIFO_TAGS as usize],
    ready_mask: u32,
}

impl Default for PxiCallbackTable {
    fn default() -> Self {
        Self {
            callbacks: [None; PXI_MAX_FIFO_TAGS as usize],
            ready_mask: 0,
        }
    }
}

impl PxiCallbackTable {
    /// Installs or removes a callback for a valid five-bit PXI tag.
    pub fn set(
        &mut self,
        tag: u8,
        callback: Option<PxiReceiveCallback>,
    ) -> Result<(), PxiMessageError> {
        if tag >= PXI_MAX_FIFO_TAGS {
            return Err(PxiMessageError::InvalidTag(tag));
        }
        self.callbacks[usize::from(tag)] = callback.map(PxiCallbackEntry::Rust);
        let mask = 1_u32 << tag;
        if callback.is_some() {
            self.ready_mask |= mask;
        } else {
            self.ready_mask &= !mask;
        }
        Ok(())
    }

    /// Installs or removes a callback with the exact NitroSDK C ABI.
    pub fn set_c(
        &mut self,
        tag: u8,
        callback: Option<PxiCReceiveCallback>,
    ) -> Result<(), PxiMessageError> {
        if tag >= PXI_MAX_FIFO_TAGS {
            return Err(PxiMessageError::InvalidTag(tag));
        }
        self.callbacks[usize::from(tag)] = callback.map(PxiCallbackEntry::C);
        let mask = 1_u32 << tag;
        if callback.is_some() {
            self.ready_mask |= mask;
        } else {
            self.ready_mask &= !mask;
        }
        Ok(())
    }

    /// Returns the callback-presence bit used by PXI_IsCallbackReady.
    pub fn is_ready(&self, tag: u8) -> Result<bool, PxiMessageError> {
        if tag >= PXI_MAX_FIFO_TAGS {
            return Err(PxiMessageError::InvalidTag(tag));
        }
        Ok((self.ready_mask & (1_u32 << tag)) != 0)
    }

    /// Returns the registered callback for a valid five-bit PXI tag.
    ///
    /// The function pointer is copied out so callers can release any table lock
    /// before invoking game or platform callback code.
    pub fn callback_for(&self, tag: u8) -> Result<Option<PxiReceiveCallback>, PxiMessageError> {
        if tag >= PXI_MAX_FIFO_TAGS {
            return Err(PxiMessageError::InvalidTag(tag));
        }
        Ok(match self.callbacks[usize::from(tag)] {
            Some(PxiCallbackEntry::Rust(callback)) => Some(callback),
            _ => None,
        })
    }

    /// Returns the full callback-presence mask for this processor endpoint.
    #[must_use]
    pub const fn ready_mask(&self) -> u32 {
        self.ready_mask
    }

    /// Returns a copied callback entry so callers can release locks before invocation.
    pub fn callback_entry_for(&self, tag: u8) -> Result<Option<PxiCallbackEntry>, PxiMessageError> {
        if tag >= PXI_MAX_FIFO_TAGS {
            return Err(PxiMessageError::InvalidTag(tag));
        }
        Ok(self.callbacks[usize::from(tag)])
    }

    fn callback(&self, tag: u8) -> Option<PxiCallbackEntry> {
        self.callbacks[usize::from(tag)]
    }
}

fn invoke_pxi_callback(callback: PxiCallbackEntry, tag: u8, data: u32, error: bool) {
    match callback {
        PxiCallbackEntry::Rust(callback) => callback(tag, data, error),
        PxiCallbackEntry::C(callback) => {
            callback(core::ffi::c_int::from(tag), data, if error { 1 } else { 0 })
        }
    }
}

/// Result of handling one message in the ARM7-to-ARM9 receive direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PxiDispatchOutcome {
    /// Tag zero is reserved and the message was ignored.
    IgnoredReservedTag,
    /// A registered callback received the message.
    CallbackInvoked {
        /// PXI tag passed to the callback.
        tag: u8,
    },
    /// A message without a callback was returned to the sender with error set.
    ErrorResponseQueued {
        /// PXI tag returned to the sender.
        tag: u8,
    },
    /// A message already marked as an error was dropped because no callback exists.
    IgnoredErrorWithoutCallback {
        /// PXI tag of the dropped error response.
        tag: u8,
    },
    /// O responder RTC ARM7 executou um comando e enfileirou a resposta PXI.
    RtcCommandProcessed {
        /// Tag RTC reservada pelo NitroSDK.
        tag: u8,
        /// Comando RTC retirado dos bits 8–14 da palavra PXI.
        command: u8,
        /// Código de resultado devolvido pelo dispositivo RTC.
        result: u8,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PxiFifo {
    words: [u32; PXI_FIFO_DEPTH],
    head: usize,
    length: usize,
}

impl Default for PxiFifo {
    fn default() -> Self {
        Self {
            words: [0; PXI_FIFO_DEPTH],
            head: 0,
            length: 0,
        }
    }
}

impl PxiFifo {
    fn push(&mut self, message: PxiMessage) -> Result<(), PxiTransportError> {
        if self.length == PXI_FIFO_DEPTH {
            return Err(PxiTransportError::Full);
        }
        let tail = (self.head + self.length) % PXI_FIFO_DEPTH;
        self.words[tail] = message.encode();
        self.length += 1;
        Ok(())
    }

    fn pop(&mut self) -> Result<PxiMessage, PxiTransportError> {
        if self.length == 0 {
            return Err(PxiTransportError::Empty);
        }
        let word = self.words[self.head];
        self.head = (self.head + 1) % PXI_FIFO_DEPTH;
        self.length -= 1;
        Ok(PxiMessage::decode(word))
    }

    const fn is_empty(self) -> bool {
        self.length == 0
    }

    const fn is_full(self) -> bool {
        self.length == PXI_FIFO_DEPTH
    }
}

/// Processor-local view of the bidirectional PXI FIFO controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PxiProcessor {
    /// Main processor (ARM9).
    Arm9,
    /// Sub processor (ARM7).
    Arm7,
}

impl PxiProcessor {
    const fn index(self) -> usize {
        match self {
            Self::Arm9 => 0,
            Self::Arm7 => 1,
        }
    }
}

/// Two independent 16-word FIFO directions with processor-local Nitro IPCFIFOCNT views.
///
/// Each processor's SEND FIFO is the other processor's RECV FIFO. Control bits
/// (enable, send-empty IRQ, receive-not-empty IRQ and error acknowledgement)
/// are stored independently for ARM9 and ARM7, while the two data queues are
/// shared between both views.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PxiTransport {
    arm9_to_arm7: PxiFifo,
    arm7_to_arm9: PxiFifo,
    enabled: [bool; 2],
    error: [bool; 2],
    send_irq_enabled: [bool; 2],
    receive_irq_enabled: [bool; 2],
}

impl PxiTransport {
    /// Initializes both processor endpoints for deterministic service tests.
    ///
    /// A native session should prefer `initialize_for` or the guest IPCFIFOCNT
    /// write path, so each processor initializes its own endpoint as NitroSDK does.
    pub fn initialize(&mut self) {
        self.initialize_for(PxiProcessor::Arm9);
        self.initialize_for(PxiProcessor::Arm7);
    }

    /// Performs one endpoint's PXI_InitFifo control write.
    ///
    /// NitroSDK enables that endpoint, enables receive-not-empty IRQ, clears
    /// its outgoing FIFO and acknowledges a previous FIFO error.
    pub fn initialize_for(&mut self, processor: PxiProcessor) {
        let index = processor.index();
        self.enabled[index] = true;
        self.error[index] = false;
        self.send_irq_enabled[index] = false;
        self.receive_irq_enabled[index] = true;
        self.clear_send_fifo_for(processor);
    }

    /// Applies a guest write to this processor's IPCFIFOCNT control bits.
    ///
    /// The state/full/empty fields are read-only. SEND_CLEAR and ERR are
    /// write-one commands; the remaining control bits reflect the written value.
    pub fn write_control(&mut self, processor: PxiProcessor, value: u16) {
        let index = processor.index();
        self.enabled[index] = value & IPCFIFOCNT_ENABLE != 0;
        self.send_irq_enabled[index] = value & IPCFIFOCNT_SEND_IRQ != 0;
        self.receive_irq_enabled[index] = value & IPCFIFOCNT_RECV_IRQ != 0;
        if value & PXI_IPCFIFOCNT_SEND_CLEAR != 0 {
            self.clear_send_fifo_for(processor);
        }
        if value & IPCFIFOCNT_ERROR != 0 {
            self.error[index] = false;
        }
    }

    /// Sends one ARM9 word to the ARM9-to-ARM7 FIFO.
    pub fn send_from_arm9(&mut self, message: PxiMessage) -> Result<(), PxiTransportError> {
        self.ensure_enabled(PxiProcessor::Arm9)?;
        if self.acknowledge_sticky_error(PxiProcessor::Arm9) {
            return Err(PxiTransportError::StickyError);
        }
        match self.arm9_to_arm7.push(message) {
            Ok(()) => Ok(()),
            Err(error) => {
                self.error[PxiProcessor::Arm9.index()] = true;
                Err(error)
            }
        }
    }

    /// Sends one ARM9 word using the non-blocking NitroSDK API contract.
    ///
    /// Unlike a raw send-register store, PXI_SendWordByFifo checks SEND_FULL
    /// before writing. A full FIFO returns Full without latching a hardware
    /// FIFO error; a previously latched error is acknowledged and returned
    /// once as StickyError.
    pub fn try_send_from_arm9(&mut self, message: PxiMessage) -> Result<(), PxiTransportError> {
        self.ensure_enabled(PxiProcessor::Arm9)?;
        if self.acknowledge_sticky_error(PxiProcessor::Arm9) {
            return Err(PxiTransportError::StickyError);
        }
        if self.arm9_to_arm7.is_full() {
            return Err(PxiTransportError::Full);
        }
        self.arm9_to_arm7.push(message)
    }

    /// Receives one word from the ARM9-to-ARM7 FIFO.
    pub fn receive_for_arm7(&mut self) -> Result<PxiMessage, PxiTransportError> {
        self.ensure_enabled(PxiProcessor::Arm7)?;
        if self.acknowledge_sticky_error(PxiProcessor::Arm7) {
            return Err(PxiTransportError::StickyError);
        }
        self.arm9_to_arm7.pop()
    }

    /// Sends one ARM7 word to the ARM7-to-ARM9 FIFO.
    pub fn send_from_arm7(&mut self, message: PxiMessage) -> Result<(), PxiTransportError> {
        self.ensure_enabled(PxiProcessor::Arm7)?;
        if self.acknowledge_sticky_error(PxiProcessor::Arm7) {
            return Err(PxiTransportError::StickyError);
        }
        match self.arm7_to_arm9.push(message) {
            Ok(()) => Ok(()),
            Err(error) => {
                self.error[PxiProcessor::Arm7.index()] = true;
                Err(error)
            }
        }
    }

    /// Sends one ARM7 word using the non-blocking NitroSDK API contract.
    ///
    /// A full FIFO is reported to the caller without setting IPCFIFOCNT.ERR,
    /// matching PXIi_SetToFifo's pre-write SEND_FULL check.
    pub fn try_send_from_arm7(&mut self, message: PxiMessage) -> Result<(), PxiTransportError> {
        self.ensure_enabled(PxiProcessor::Arm7)?;
        if self.acknowledge_sticky_error(PxiProcessor::Arm7) {
            return Err(PxiTransportError::StickyError);
        }
        if self.arm7_to_arm9.is_full() {
            return Err(PxiTransportError::Full);
        }
        self.arm7_to_arm9.push(message)
    }

    /// Receives one word from the ARM7-to-ARM9 FIFO.
    pub fn receive_for_arm9(&mut self) -> Result<PxiMessage, PxiTransportError> {
        self.ensure_enabled(PxiProcessor::Arm9)?;
        if self.acknowledge_sticky_error(PxiProcessor::Arm9) {
            return Err(PxiTransportError::StickyError);
        }
        self.arm7_to_arm9.pop()
    }

    /// Drops the ARM9-to-ARM7 send FIFO.
    pub fn clear_send_fifo(&mut self) {
        self.clear_send_fifo_for(PxiProcessor::Arm9);
    }

    /// Acknowledges the ARM9 endpoint's sticky IPCFIFOCNT error bit.
    pub fn acknowledge_error(&mut self) {
        self.acknowledge_error_for(PxiProcessor::Arm9);
    }

    /// Acknowledges one endpoint's sticky IPCFIFOCNT error bit.
    pub fn acknowledge_error_for(&mut self, processor: PxiProcessor) {
        self.error[processor.index()] = false;
    }

    /// Enables or disables the ARM9 send-empty interrupt request.
    pub fn set_send_irq_enabled(&mut self, enabled: bool) {
        self.set_send_irq_enabled_for(PxiProcessor::Arm9, enabled);
    }

    /// Enables or disables one processor's send-empty interrupt request.
    pub fn set_send_irq_enabled_for(&mut self, processor: PxiProcessor, enabled: bool) {
        self.send_irq_enabled[processor.index()] = enabled;
    }

    /// Enables or disables the ARM9 receive-not-empty interrupt request.
    pub fn set_receive_irq_enabled(&mut self, enabled: bool) {
        self.set_receive_irq_enabled_for(PxiProcessor::Arm9, enabled);
    }

    /// Enables or disables one processor's receive-not-empty interrupt request.
    pub fn set_receive_irq_enabled_for(&mut self, processor: PxiProcessor, enabled: bool) {
        self.receive_irq_enabled[processor.index()] = enabled;
    }

    /// Returns ARM9's IPCFIFOCNT register fields.
    #[must_use]
    pub const fn status(&self) -> PxiFifoStatus {
        self.status_for(PxiProcessor::Arm9)
    }

    /// Returns the processor-local IPCFIFOCNT register fields.
    #[must_use]
    pub const fn status_for(&self, processor: PxiProcessor) -> PxiFifoStatus {
        let index = processor.index();
        let (send, receive) = match processor {
            PxiProcessor::Arm9 => (self.arm9_to_arm7, self.arm7_to_arm9),
            PxiProcessor::Arm7 => (self.arm7_to_arm9, self.arm9_to_arm7),
        };
        PxiFifoStatus {
            send_empty: send.is_empty(),
            send_full: send.is_full(),
            receive_empty: receive.is_empty(),
            receive_full: receive.is_full(),
            error: self.error[index],
            enabled: self.enabled[index],
            send_irq_enabled: self.send_irq_enabled[index],
            receive_irq_enabled: self.receive_irq_enabled[index],
        }
    }

    /// Whether this endpoint should request its send-empty interrupt.
    #[must_use]
    pub const fn send_irq_requested(&self) -> bool {
        self.send_irq_requested_for(PxiProcessor::Arm9)
    }

    /// Whether one endpoint's enabled send-empty interrupt should be requested.
    #[must_use]
    pub const fn send_irq_requested_for(&self, processor: PxiProcessor) -> bool {
        let index = processor.index();
        let empty = match processor {
            PxiProcessor::Arm9 => self.arm9_to_arm7.is_empty(),
            PxiProcessor::Arm7 => self.arm7_to_arm9.is_empty(),
        };
        self.enabled[index] && self.send_irq_enabled[index] && empty
    }

    /// Whether ARM9's receive-not-empty interrupt should be requested.
    #[must_use]
    pub const fn receive_irq_requested(&self) -> bool {
        self.receive_irq_requested_for(PxiProcessor::Arm9)
    }

    /// Whether one endpoint's receive-not-empty interrupt should be requested.
    #[must_use]
    pub const fn receive_irq_requested_for(&self, processor: PxiProcessor) -> bool {
        let index = processor.index();
        let not_empty = match processor {
            PxiProcessor::Arm9 => !self.arm7_to_arm9.is_empty(),
            PxiProcessor::Arm7 => !self.arm9_to_arm7.is_empty(),
        };
        self.enabled[index] && self.receive_irq_enabled[index] && not_empty
    }

    /// Handles one ARM9-to-ARM7 message using the SDK callback/no-callback rule.
    ///
    /// A platform-owned ARM7 service must call this from its normal service step.
    /// This does not emulate ARM7 firmware or schedule the peer automatically.
    pub fn dispatch_one_for_arm7(
        &mut self,
        callbacks: &PxiCallbackTable,
    ) -> Result<PxiDispatchOutcome, PxiTransportError> {
        let message = self.receive_for_arm7()?;
        if message.tag() == 0 {
            return Ok(PxiDispatchOutcome::IgnoredReservedTag);
        }
        if let Some(callback) = callbacks.callback(message.tag()) {
            invoke_pxi_callback(callback, message.tag(), message.data(), message.is_error());
            return Ok(PxiDispatchOutcome::CallbackInvoked { tag: message.tag() });
        }
        if message.is_error() {
            return Ok(PxiDispatchOutcome::IgnoredErrorWithoutCallback { tag: message.tag() });
        }

        let response = PxiMessage {
            tag: message.tag(),
            error: true,
            data: message.data(),
        };
        self.send_from_arm7(response)?;
        Ok(PxiDispatchOutcome::ErrorResponseQueued { tag: message.tag() })
    }

    /// Handles one ARM7-to-ARM9 message using the Nitro callback/no-callback rule.
    ///
    /// This method dispatches synchronously. It does not request or deliver IRQ 18;
    /// the runtime must invoke it from its actual IRQ handler/run-token path.
    pub fn dispatch_one_for_arm9(
        &mut self,
        callbacks: &PxiCallbackTable,
    ) -> Result<PxiDispatchOutcome, PxiTransportError> {
        let message = self.receive_for_arm9()?;
        if message.tag() == 0 {
            return Ok(PxiDispatchOutcome::IgnoredReservedTag);
        }
        if let Some(callback) = callbacks.callback(message.tag()) {
            invoke_pxi_callback(callback, message.tag(), message.data(), message.is_error());
            return Ok(PxiDispatchOutcome::CallbackInvoked { tag: message.tag() });
        }
        if message.is_error() {
            return Ok(PxiDispatchOutcome::IgnoredErrorWithoutCallback { tag: message.tag() });
        }

        let response = PxiMessage {
            tag: message.tag(),
            error: true,
            data: message.data(),
        };
        self.send_from_arm9(response)?;
        Ok(PxiDispatchOutcome::ErrorResponseQueued { tag: message.tag() })
    }

    fn clear_send_fifo_for(&mut self, processor: PxiProcessor) {
        match processor {
            PxiProcessor::Arm9 => self.arm9_to_arm7 = PxiFifo::default(),
            PxiProcessor::Arm7 => self.arm7_to_arm9 = PxiFifo::default(),
        }
    }

    /// NitroSDK's next FIFO access after ERR acknowledges the sticky flag
    /// and returns a failure instead of silently retrying the transfer.
    fn acknowledge_sticky_error(&mut self, processor: PxiProcessor) -> bool {
        let index = processor.index();
        if !self.error[index] {
            return false;
        }
        self.error[index] = false;
        true
    }

    fn ensure_enabled(&self, processor: PxiProcessor) -> Result<(), PxiTransportError> {
        if self.enabled[processor.index()] {
            Ok(())
        } else {
            Err(PxiTransportError::Disabled)
        }
    }
}

/// Number of polls NitroSDK performs while waiting for the ARM7 sync nibble.
pub const PXI_SYNC_WAIT_POLLS: u16 = 1000;
/// Number of handshake nibbles in one complete IPCSYNC wrap.
pub const PXI_SYNC_NIBBLE_CYCLE: u8 = 16;

/// Endpoint capable of observing and advancing the peer side of IPCSYNC.
///
/// A platform adapter should advance the ARM7 service only at its normal
/// scheduling points. The host must not advance an ARM7 peer from an
/// unrelated callback or from a second simulation loop.
pub trait PxiHandshakePeer {
    /// Reads the four-bit sync nibble presented by the peer.
    fn read_sync_nibble(&self) -> u8;

    /// Echoes the peer nibble to the ARM9-to-ARM7 IPCSYNC output.
    fn write_sync_echo(&mut self, nibble: u8);

    /// Gives the peer one protocol step, if it has work to perform.
    fn step(&mut self);
}

/// Shared host representation of the two directional IPCSYNC nibbles.
///
/// Each processor writes its own output nibble and observes the other
/// processor's output as its input nibble. This is protocol state only; it is
/// not yet wired to the guest MMIO register at 0x04000180.
#[derive(Debug, Default)]
struct PxiIpcSyncRegisters {
    arm9_output: AtomicU8,
    arm7_output: AtomicU8,
}

/// Shared IPCSYNC link used by one ARM9 initializer and its ARM7 peer.
#[derive(Debug, Clone, Default)]
pub struct PxiIpcSyncLink {
    registers: Arc<PxiIpcSyncRegisters>,
}

impl PxiIpcSyncLink {
    /// Creates a link with both output nibbles initially zero.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the ARM7 output nibble as observed by ARM9.
    #[must_use]
    pub fn arm7_sync_nibble(&self) -> u8 {
        self.registers.arm7_output.load(Ordering::Acquire) & 0x0F
    }

    /// Returns the ARM9 echo nibble as observed by ARM7.
    #[must_use]
    pub fn arm9_echo_nibble(&self) -> u8 {
        self.registers.arm9_output.load(Ordering::Acquire) & 0x0F
    }

    /// Reads the ARM9 view of REG_PXI_SUBPINTF at 0x04000180.
    ///
    /// A9STATUS occupies bits 8-11 and the ARM7-produced A7STATUS occupies
    /// bits 0-3. Other register fields are outside this handshake view.
    #[must_use]
    pub fn read_arm9_subpintf(&self) -> u16 {
        (u16::from(self.registers.arm9_output.load(Ordering::Acquire) & 0x0F) << 8)
            | u16::from(self.arm7_sync_nibble())
    }

    /// Writes only the ARM9 A9STATUS nibble from bits 8-11.
    pub fn write_arm9_subpintf(&self, value: u16) {
        self.publish_arm9_echo(((value & PXI_INTF_SYNC_OUTPUT_MASK) >> 8) as u8);
    }

    /// Reads the ARM7 view of REG_PXI_MAINPINTF at 0x04000180.
    ///
    /// A7STATUS occupies bits 8-11 and the ARM9-produced A9STATUS occupies
    /// bits 0-3. Other register fields are outside this handshake view.
    #[must_use]
    pub fn read_arm7_mainpintf(&self) -> u16 {
        (u16::from(self.registers.arm7_output.load(Ordering::Acquire) & 0x0F) << 8)
            | u16::from(self.arm9_echo_nibble())
    }

    /// Writes only the ARM7 A7STATUS nibble from bits 8-11.
    pub fn write_arm7_mainpintf(&self, value: u16) {
        self.publish_arm7_sync_nibble(((value & PXI_INTF_SYNC_OUTPUT_MASK) >> 8) as u8);
    }

    fn publish_arm9_echo(&self, nibble: u8) {
        self.registers
            .arm9_output
            .store(nibble & 0x0F, Ordering::Release);
    }

    fn publish_arm7_sync_nibble(&self, nibble: u8) {
        self.registers
            .arm7_output
            .store(nibble & 0x0F, Ordering::Release);
    }
}

/// Deterministic ARM7-side peer for the PXI_InitFifo IPCSYNC startup exchange.
///
/// The peer publishes 8, then advances toward 0 only after ARM9 echoes the
/// currently published nibble. It models this narrow SDK handshake and does
/// not execute ARM7 code, service FIFO messages, or deliver interrupts.
#[derive(Debug, Clone)]
pub struct PxiArm7StartupPeer {
    link: PxiIpcSyncLink,
    current_nibble: u8,
    complete: bool,
}

impl PxiArm7StartupPeer {
    /// Starts the ARM7 startup sequence by publishing nibble 8.
    #[must_use]
    pub fn new(link: PxiIpcSyncLink) -> Self {
        link.publish_arm7_sync_nibble(8);
        Self {
            link,
            current_nibble: 8,
            complete: false,
        }
    }

    /// Returns whether the peer has observed ARM9's final echo of nibble zero.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.complete
    }

    /// Returns the nibble currently being announced by the peer.
    #[must_use]
    pub const fn current_sync_nibble(&self) -> u8 {
        self.current_nibble
    }
}

impl PxiHandshakePeer for PxiArm7StartupPeer {
    fn read_sync_nibble(&self) -> u8 {
        self.link.arm7_sync_nibble()
    }

    fn write_sync_echo(&mut self, nibble: u8) {
        self.link.publish_arm9_echo(nibble);
    }

    fn step(&mut self) {
        if self.complete || self.link.arm9_echo_nibble() != self.current_nibble {
            return;
        }

        if self.current_nibble == 0 {
            self.complete = true;
            return;
        }

        self.current_nibble -= 1;
        self.link.publish_arm7_sync_nibble(self.current_nibble);
    }
}

/// Errors while executing the bounded PXI_InitFifo startup handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PxiHandshakeError {
    /// The peer returned a value outside the four-bit IPCSYNC field.
    InvalidSyncNibble(u8),
    /// The peer did not change its nibble within NitroSDK's polling window.
    PeerDidNotAdvance {
        /// Number of complete polling windows that elapsed without progress.
        retries: u32,
    },
    /// The configured retry limit was zero.
    InvalidRetryLimit,
}

impl Display for PxiHandshakeError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSyncNibble(value) => write!(
                formatter,
                "PXI IPCSYNC peer returned invalid nibble {value:#04x}"
            ),
            Self::PeerDidNotAdvance { retries } => write!(
                formatter,
                "PXI ARM7 peer did not advance its IPCSYNC nibble after {retries} polling windows"
            ),
            Self::InvalidRetryLimit => {
                formatter.write_str("PXI handshake retry limit must be greater than zero")
            }
        }
    }
}

impl Error for PxiHandshakeError {}

/// Result of one completed PXI_InitFifo handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PxiHandshakeReport {
    /// Number of sync echoes accepted before the terminal zero nibble.
    pub echoed_nibbles: u32,
    /// Number of peer steps requested while waiting for progress.
    pub peer_steps: u64,
    /// Number of polling windows that had to be retried.
    pub retries: u32,
}

/// Runs NitroSDK's IPCSYNC startup handshake against a platform-owned peer.
///
/// The ARM9 echoes each peer nibble and waits for it to change. Initialization
/// ends when the peer presents zero after at least five prior iterations,
/// matching the SDK's wraparound guard. `max_retries` bounds a peer that has
/// not started, so a host bootstrap cannot hang forever in a polling loop.
///
/// The caller owns peer scheduling. This routine calls `step` only while
/// waiting for the peer to change its nibble; it does not run a CPU or service
/// unrelated ARM7 events.
pub fn run_pxi_startup_handshake<P: PxiHandshakePeer>(
    peer: &mut P,
    max_retries: u32,
) -> Result<PxiHandshakeReport, PxiHandshakeError> {
    if max_retries == 0 {
        return Err(PxiHandshakeError::InvalidRetryLimit);
    }

    let mut iteration = 0_u32;
    let mut echoed_nibbles = 0_u32;
    let mut peer_steps = 0_u64;
    let mut retries = 0_u32;

    loop {
        let nibble = peer.read_sync_nibble();
        if nibble >= PXI_SYNC_NIBBLE_CYCLE {
            return Err(PxiHandshakeError::InvalidSyncNibble(nibble));
        }

        peer.write_sync_echo(nibble);
        if nibble == 0 && iteration > 4 {
            return Ok(PxiHandshakeReport {
                echoed_nibbles,
                peer_steps,
                retries,
            });
        }

        let mut advanced = false;
        for _ in 0..PXI_SYNC_WAIT_POLLS {
            peer.step();
            peer_steps = peer_steps.saturating_add(1);
            let next = peer.read_sync_nibble();
            if next >= PXI_SYNC_NIBBLE_CYCLE {
                return Err(PxiHandshakeError::InvalidSyncNibble(next));
            }
            if next != nibble {
                advanced = true;
                break;
            }
        }

        if advanced {
            iteration = iteration.saturating_add(1);
            echoed_nibbles = echoed_nibbles.saturating_add(1);
        } else {
            retries = retries.saturating_add(1);
            // The original NitroSDK for-loop resets i to zero in the
            // timeout branch and then performs its loop increment.
            iteration = 1;
            if retries >= max_retries {
                return Err(PxiHandshakeError::PeerDidNotAdvance { retries });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        IPCFIFOCNT_ENABLE, PXI_FIFO_DEPTH, PXI_INTF_GUEST_ADDRESS, PXI_INTF_SYNC_INPUT_MASK,
        PXI_INTF_SYNC_OUTPUT_MASK, PXI_MAX_MESSAGE_DATA, PXI_SYNC_NIBBLE_CYCLE,
        PXI_SYNC_WAIT_POLLS, PxiArm7StartupPeer, PxiCallbackTable, PxiDispatchOutcome,
        PxiHandshakeError, PxiHandshakePeer, PxiIpcSyncLink, PxiMessage, PxiMessageError,
        PxiProcessor, PxiTransport, PxiTransportError, run_pxi_startup_handshake,
    };

    fn pxi_test_callback(_tag: u8, _data: u32, _error: bool) {}

    static C_CALLBACK_TAG: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
    static C_CALLBACK_DATA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    static C_CALLBACK_ERROR: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

    extern "C" fn pxi_test_c_callback(tag: core::ffi::c_int, data: u32, error: core::ffi::c_int) {
        C_CALLBACK_TAG.store(tag, std::sync::atomic::Ordering::Release);
        C_CALLBACK_DATA.store(data, std::sync::atomic::Ordering::Release);
        C_CALLBACK_ERROR.store(error, std::sync::atomic::Ordering::Release);
    }

    #[test]
    fn receive_dispatch_preserves_the_nitro_c_callback_abi() {
        let mut transport = PxiTransport::default();
        let mut callbacks = PxiCallbackTable::default();
        let message = PxiMessage::new(21, 0x0234_5678, true).unwrap();
        transport.initialize();
        callbacks.set_c(21, Some(pxi_test_c_callback)).unwrap();
        transport.send_from_arm7(message).unwrap();

        C_CALLBACK_TAG.store(-1, std::sync::atomic::Ordering::Release);
        C_CALLBACK_DATA.store(0, std::sync::atomic::Ordering::Release);
        C_CALLBACK_ERROR.store(-1, std::sync::atomic::Ordering::Release);

        assert_eq!(
            transport.dispatch_one_for_arm9(&callbacks),
            Ok(PxiDispatchOutcome::CallbackInvoked { tag: 21 })
        );
        assert_eq!(
            C_CALLBACK_TAG.load(std::sync::atomic::Ordering::Acquire),
            21
        );
        assert_eq!(
            C_CALLBACK_DATA.load(std::sync::atomic::Ordering::Acquire),
            0x0234_5678
        );
        assert_eq!(
            C_CALLBACK_ERROR.load(std::sync::atomic::Ordering::Acquire),
            1
        );
    }

    #[test]
    fn callback_table_tracks_the_sdk_ready_mask_and_removal() {
        let mut callbacks = PxiCallbackTable::default();
        assert_eq!(callbacks.ready_mask(), 0);
        assert!(!callbacks.is_ready(7).unwrap());

        callbacks.set(7, Some(pxi_test_callback)).unwrap();
        callbacks.set(14, Some(pxi_test_callback)).unwrap();
        assert!(callbacks.is_ready(7).unwrap());
        assert!(callbacks.is_ready(14).unwrap());
        assert_eq!(callbacks.ready_mask(), (1_u32 << 7) | (1_u32 << 14));

        callbacks.set(7, None).unwrap();
        assert!(!callbacks.is_ready(7).unwrap());
        assert!(callbacks.is_ready(14).unwrap());
        assert_eq!(callbacks.ready_mask(), 1_u32 << 14);
        assert!(matches!(
            callbacks.set(32, None),
            Err(PxiMessageError::InvalidTag(32))
        ));
    }

    #[test]
    fn receive_dispatch_calls_registered_callbacks() {
        let mut transport = PxiTransport::default();
        let mut callbacks = PxiCallbackTable::default();
        let message = PxiMessage::new(7, 0x12345, false).unwrap();
        transport.initialize();
        callbacks.set(7, Some(pxi_test_callback)).unwrap();
        transport.send_from_arm7(message).unwrap();

        assert_eq!(
            transport.dispatch_one_for_arm9(&callbacks),
            Ok(PxiDispatchOutcome::CallbackInvoked { tag: 7 })
        );
        assert!(transport.status().send_empty);
    }

    #[test]
    fn receive_dispatch_returns_unknown_messages_once_with_error_bit() {
        let mut transport = PxiTransport::default();
        let callbacks = PxiCallbackTable::default();
        let message = PxiMessage::new(11, 0x23456, false).unwrap();
        transport.initialize();
        transport.send_from_arm7(message).unwrap();

        assert_eq!(
            transport.dispatch_one_for_arm9(&callbacks),
            Ok(PxiDispatchOutcome::ErrorResponseQueued { tag: 11 })
        );
        let response = transport.receive_for_arm7().unwrap();
        assert_eq!(response.tag(), 11);
        assert_eq!(response.data(), 0x23456);
        assert!(response.is_error());

        transport.send_from_arm7(response).unwrap();
        assert_eq!(
            transport.dispatch_one_for_arm9(&callbacks),
            Ok(PxiDispatchOutcome::IgnoredErrorWithoutCallback { tag: 11 })
        );
        assert!(transport.status().send_empty);
    }

    #[test]
    fn arm7_peer_dispatch_uses_its_own_callbacks_and_error_fifo() {
        let mut transport = PxiTransport::default();
        let mut callbacks = PxiCallbackTable::default();
        let message = PxiMessage::new(19, 0x34567, false).unwrap();
        transport.initialize();
        transport.send_from_arm9(message).unwrap();

        assert_eq!(
            transport.dispatch_one_for_arm7(&callbacks),
            Ok(PxiDispatchOutcome::ErrorResponseQueued { tag: 19 })
        );
        let response = transport.receive_for_arm9().unwrap();
        assert_eq!(response.tag(), 19);
        assert_eq!(response.data(), 0x34567);
        assert!(response.is_error());

        callbacks.set(19, Some(pxi_test_callback)).unwrap();
        transport.send_from_arm9(message).unwrap();
        assert_eq!(
            transport.dispatch_one_for_arm7(&callbacks),
            Ok(PxiDispatchOutcome::CallbackInvoked { tag: 19 })
        );
        assert!(transport.status().receive_empty);
    }

    #[test]
    fn receive_dispatch_ignores_the_reserved_zero_tag() {
        let mut transport = PxiTransport::default();
        let callbacks = PxiCallbackTable::default();
        let message = PxiMessage::new(0, 0x123, false).unwrap();
        transport.initialize();
        transport.send_from_arm7(message).unwrap();

        assert_eq!(
            transport.dispatch_one_for_arm9(&callbacks),
            Ok(PxiDispatchOutcome::IgnoredReservedTag)
        );
        assert!(transport.status().send_empty);
    }

    #[test]
    fn pxi_message_wire_format_preserves_tag_error_and_26_bit_payload() {
        let message = PxiMessage::new(14, 0x02AB_CDEF, true).unwrap();
        let word = message.encode();

        assert_eq!(word & 0x1F, 14);
        assert_eq!((word >> 5) & 1, 1);
        assert_eq!(PxiMessage::decode(word), message);
        assert_eq!(message.tag(), 14);
        assert!(message.is_error());
        assert_eq!(message.data(), 0x02AB_CDEF);
    }

    #[test]
    fn pxi_message_rejects_values_outside_the_hardware_fields() {
        assert_eq!(
            PxiMessage::new(32, 0, false),
            Err(PxiMessageError::InvalidTag(32))
        );
        assert_eq!(
            PxiMessage::new(1, PXI_MAX_MESSAGE_DATA + 1, false),
            Err(PxiMessageError::DataOutOfRange(PXI_MAX_MESSAGE_DATA + 1))
        );
    }

    #[test]
    fn pxi_transport_enforces_two_independent_16_word_fifos() {
        let mut transport = PxiTransport::default();
        let message = PxiMessage::new(7, 0x1234, false).unwrap();

        assert_eq!(
            transport.send_from_arm9(message),
            Err(PxiTransportError::Disabled)
        );
        transport.initialize();

        assert_eq!(
            transport.status().register_value() & IPCFIFOCNT_ENABLE,
            IPCFIFOCNT_ENABLE
        );
        assert!(transport.status().receive_irq_enabled);
        assert!(transport.status().send_empty);
        assert!(transport.status().receive_empty);

        for _ in 0..PXI_FIFO_DEPTH {
            transport.send_from_arm9(message).unwrap();
        }
        assert!(transport.status().send_full);
        assert_eq!(
            transport.send_from_arm9(message),
            Err(PxiTransportError::Full)
        );
        assert!(transport.status().error);
        assert!(!transport.status().receive_full);

        for _ in 0..PXI_FIFO_DEPTH {
            assert_eq!(transport.receive_for_arm7().unwrap(), message);
        }
        assert!(transport.status().send_empty);
        assert_eq!(transport.receive_for_arm7(), Err(PxiTransportError::Empty));

        transport.acknowledge_error();
        assert!(!transport.status().error);
    }

    #[test]
    fn pxi_transport_requires_acknowledgement_after_a_sticky_fifo_error() {
        let mut transport = PxiTransport::default();
        let message = PxiMessage::new(7, 0x1234, false).unwrap();
        transport.initialize_for(PxiProcessor::Arm9);
        transport.initialize_for(PxiProcessor::Arm7);

        for _ in 0..PXI_FIFO_DEPTH {
            transport.send_from_arm9(message).unwrap();
        }
        assert_eq!(
            transport.send_from_arm9(message),
            Err(PxiTransportError::Full)
        );
        assert!(transport.status_for(PxiProcessor::Arm9).error);

        // Nitro's next access observes ERR, acknowledges it, and returns
        // a distinct error instead of silently retrying the queue operation.
        assert_eq!(
            transport.send_from_arm9(message),
            Err(PxiTransportError::StickyError)
        );
        assert!(!transport.status_for(PxiProcessor::Arm9).error);
        assert_eq!(
            transport.send_from_arm9(message),
            Err(PxiTransportError::Full),
            "the full queue is now checked again after the sticky error is acknowledged"
        );
        assert!(transport.status_for(PxiProcessor::Arm9).error);

        // The guest's write-one ERR acknowledgement works without clearing
        // the queue; SEND_CLEAR is a separate command.
        transport.write_control(PxiProcessor::Arm9, 0xC400);
        assert!(!transport.status_for(PxiProcessor::Arm9).error);
        assert!(transport.status_for(PxiProcessor::Arm9).send_full);
        transport.write_control(PxiProcessor::Arm9, 0x8008);
        assert!(transport.status_for(PxiProcessor::Arm9).send_empty);
    }

    #[test]
    fn pxi_transport_ring_buffer_reuses_slots_after_partial_reads() {
        let mut transport = PxiTransport::default();
        transport.initialize();

        for tag in 0..PXI_FIFO_DEPTH as u8 {
            let message = PxiMessage::new(tag, u32::from(tag), false).unwrap();
            transport.send_from_arm9(message).unwrap();
        }
        for tag in 0..8_u8 {
            assert_eq!(
                transport.receive_for_arm7().unwrap(),
                PxiMessage::new(tag, u32::from(tag), false).unwrap()
            );
        }
        for tag in 16..24_u8 {
            transport
                .send_from_arm9(PxiMessage::new(tag, u32::from(tag), false).unwrap())
                .unwrap();
        }
        assert!(transport.status().send_full);

        for tag in 8..24_u8 {
            assert_eq!(
                transport.receive_for_arm7().unwrap(),
                PxiMessage::new(tag, u32::from(tag), false).unwrap()
            );
        }
        assert!(transport.status().send_empty);
    }

    #[test]
    fn pxi_transport_requests_receive_irq_and_clears_send_fifo() {
        let mut transport = PxiTransport::default();
        let message = PxiMessage::new(5, 0x2345, false).unwrap();
        transport.initialize();

        assert!(!transport.receive_irq_requested());
        transport.send_from_arm7(message).unwrap();
        assert!(transport.receive_irq_requested());
        assert_eq!(transport.receive_for_arm9().unwrap(), message);
        assert!(!transport.receive_irq_requested());

        transport.send_from_arm9(message).unwrap();
        assert!(!transport.status().send_empty);
        transport.clear_send_fifo();
        assert!(transport.status().send_empty);
        assert_eq!(transport.receive_for_arm7(), Err(PxiTransportError::Empty));

        transport.set_receive_irq_enabled(false);
        transport.send_from_arm7(message).unwrap();
        assert!(!transport.receive_irq_requested());
        transport.set_send_irq_enabled(true);
        transport.clear_send_fifo();
        assert!(transport.send_irq_requested());
    }

    #[derive(Debug, Default)]
    struct CyclingPeer {
        sync: u8,
        echo: Option<u8>,
        steps_per_advance: u8,
        step_count: u8,
    }

    impl PxiHandshakePeer for CyclingPeer {
        fn read_sync_nibble(&self) -> u8 {
            self.sync
        }

        fn write_sync_echo(&mut self, nibble: u8) {
            self.echo = Some(nibble);
        }

        fn step(&mut self) {
            self.step_count = self.step_count.saturating_add(1);
            let delay = self.steps_per_advance.max(1);
            if self.step_count >= delay {
                self.step_count = 0;
                if self.echo == Some(self.sync) {
                    self.sync = (self.sync + 1) % PXI_SYNC_NIBBLE_CYCLE;
                }
            }
        }
    }

    #[derive(Debug, Default)]
    struct FirstWindowStallPeer {
        sync: u8,
        echo: Option<u8>,
        steps: u64,
    }

    impl PxiHandshakePeer for FirstWindowStallPeer {
        fn read_sync_nibble(&self) -> u8 {
            self.sync
        }

        fn write_sync_echo(&mut self, nibble: u8) {
            self.echo = Some(nibble);
        }

        fn step(&mut self) {
            self.steps += 1;
            if self.steps > u64::from(PXI_SYNC_WAIT_POLLS) && self.echo == Some(self.sync) {
                self.sync = (self.sync + 1) % PXI_SYNC_NIBBLE_CYCLE;
            }
        }
    }

    #[derive(Debug, Default)]
    struct StalledPeer {
        sync: u8,
    }

    impl PxiHandshakePeer for StalledPeer {
        fn read_sync_nibble(&self) -> u8 {
            self.sync
        }

        fn write_sync_echo(&mut self, _nibble: u8) {}

        fn step(&mut self) {}
    }

    #[derive(Debug)]
    struct InvalidPeer;

    impl PxiHandshakePeer for InvalidPeer {
        fn read_sync_nibble(&self) -> u8 {
            PXI_SYNC_NIBBLE_CYCLE
        }

        fn write_sync_echo(&mut self, _nibble: u8) {}

        fn step(&mut self) {}
    }

    #[test]
    fn ipc_sync_link_exposes_complementary_arm9_and_arm7_register_views() {
        assert_eq!(PXI_INTF_GUEST_ADDRESS, 0x0400_0180);
        assert_eq!(PXI_INTF_SYNC_OUTPUT_MASK, 0x0F00);
        assert_eq!(PXI_INTF_SYNC_INPUT_MASK, 0x000F);

        let link = PxiIpcSyncLink::new();
        let mut peer = PxiArm7StartupPeer::new(link.clone());

        assert_eq!(link.read_arm9_subpintf(), 0x0008);
        assert_eq!(link.read_arm7_mainpintf(), 0x0800);

        // ARM9 writes its A9STATUS nibble in bits 8-11.
        link.write_arm9_subpintf(0x1800);
        assert_eq!(link.read_arm9_subpintf(), 0x0808);
        assert_eq!(link.read_arm7_mainpintf(), 0x0808);

        // ARM7 consumes the echo and publishes the next A7STATUS nibble.
        peer.step();
        assert_eq!(link.read_arm9_subpintf(), 0x0807);
        assert_eq!(link.read_arm7_mainpintf(), 0x0708);

        // ARM7 writes its own output nibble; ARM9 observes it in bits 0-3.
        link.write_arm7_mainpintf(0x1F00);
        assert_eq!(link.read_arm9_subpintf(), 0x080F);
        assert_eq!(link.read_arm7_mainpintf(), 0x0F08);
    }

    #[test]
    fn nitro_arm7_startup_peer_echoes_the_arm9_sync_sequence_from_eight_to_zero() {
        let link = PxiIpcSyncLink::new();
        let mut peer = PxiArm7StartupPeer::new(link.clone());

        assert_eq!(link.arm7_sync_nibble(), 8);
        peer.step();
        assert_eq!(peer.current_sync_nibble(), 8);

        let report = run_pxi_startup_handshake(&mut peer, 2).unwrap();
        assert_eq!(report.echoed_nibbles, 8);
        assert_eq!(report.retries, 0);
        assert_eq!(report.peer_steps, 8);
        assert_eq!(link.arm9_echo_nibble(), 0);
        assert_eq!(link.arm7_sync_nibble(), 0);
        assert_eq!(peer.current_sync_nibble(), 0);
        assert!(!peer.is_complete());

        // ARM7 finishes after observing the ARM9 echo of the terminal zero.
        peer.step();
        assert!(peer.is_complete());
        assert_eq!(link.arm7_sync_nibble(), 0);
    }

    #[test]
    fn startup_handshake_waits_for_a_full_sync_nibble_wrap() {
        let mut peer = CyclingPeer::default();
        let report = run_pxi_startup_handshake(&mut peer, 2).unwrap();

        assert_eq!(report.echoed_nibbles, 16);
        assert_eq!(report.retries, 0);
        assert_eq!(report.peer_steps, 16);
        assert_eq!(peer.sync, 0);
    }

    #[test]
    fn handshake_allows_peer_scheduling_latency_within_the_sdk_poll_window() {
        let mut peer = CyclingPeer {
            steps_per_advance: 3,
            ..CyclingPeer::default()
        };
        let report = run_pxi_startup_handshake(&mut peer, 2).unwrap();

        assert_eq!(report.echoed_nibbles, 16);
        assert_eq!(report.retries, 0);
        assert_eq!(report.peer_steps, 48);
    }

    #[test]
    fn a_recovered_peer_resumes_after_the_sdk_timeout_loop_increment() {
        let mut peer = FirstWindowStallPeer::default();
        let report = run_pxi_startup_handshake(&mut peer, 2).unwrap();

        assert_eq!(report.echoed_nibbles, 16);
        assert_eq!(report.retries, 1);
        assert_eq!(report.peer_steps, 1016);
    }

    #[test]
    fn stalled_arm7_peer_fails_instead_of_hanging_the_host() {
        let mut peer = StalledPeer::default();
        assert_eq!(
            run_pxi_startup_handshake(&mut peer, 2),
            Err(PxiHandshakeError::PeerDidNotAdvance { retries: 2 })
        );
        assert_eq!(PXI_SYNC_WAIT_POLLS, 1000);
    }

    #[test]
    fn handshake_rejects_invalid_sync_nibbles_and_unbounded_retry_configuration() {
        let mut peer = InvalidPeer;
        assert_eq!(
            run_pxi_startup_handshake(&mut peer, 2),
            Err(PxiHandshakeError::InvalidSyncNibble(16))
        );
        let mut peer = CyclingPeer::default();
        assert_eq!(
            run_pxi_startup_handshake(&mut peer, 0),
            Err(PxiHandshakeError::InvalidRetryLimit)
        );
    }
}
