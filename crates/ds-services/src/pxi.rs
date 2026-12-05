//! PXI startup-handshake contract for the ARM9/ARM7 FIFO link.
//!
//! This module models only the IPCSYNC nibble handshake used by
//! PXI_InitFifo. It is a protocol primitive, not an ARM7 CPU or firmware
//! emulator, and it does not implement FIFO message responders.

use std::error::Error;
use std::fmt::{self, Display, Formatter};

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
        PXI_SYNC_NIBBLE_CYCLE, PXI_SYNC_WAIT_POLLS, PxiHandshakeError, PxiHandshakePeer,
        run_pxi_startup_handshake,
    };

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
