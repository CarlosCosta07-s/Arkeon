//! C/Rust contract probe for OS_InitTick, OS_IsTickAvailable and OS_GetTick.
//!
//! The fixture calls the host exports by their documented C names. It verifies
//! fixed-width return values and initialization order, not DS timer registers.

/// Result captured by the C test fixture.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct OsTickAbiProbeResult {
    /// Availability before OS_InitTick; may already be one if another host fixture initialized the process-wide clock.
    pub available_before: i32,
    /// Availability immediately after OS_InitTick; expected to be one.
    pub available_after: i32,
    /// First OSTick value read from C.
    pub first_tick: u64,
    /// Second OSTick value read from C.
    pub second_tick: u64,
    /// Lower 16 bits returned by OS_GetTickLo.
    pub low_tick: u16,
}

/// Result captured by the C test fixture for OS IRQ mask and IME controls.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OsIrqMaskAbiProbeResult {
    /// IE mask observed before any mutation.
    pub initial_mask: u32,
    /// IE mask returned by OS_DisableIrqMask.
    pub previous_mask_on_disable: u32,
    /// IE mask read after the requested bits were disabled.
    pub mask_after_disable: u32,
    /// IE mask returned by OS_EnableIrqMask.
    pub previous_mask_on_enable: u32,
    /// IE mask read after the requested bits were enabled.
    pub mask_after_enable: u32,
    /// IE mask returned by OS_SetIrqMask when restoring the initial value.
    pub previous_mask_on_set: u32,
    /// IE mask read after restoring the initial value.
    pub final_mask: u32,
    /// IME state returned by the initial OS_DisableIrq call.
    pub initial_master_enabled: i32,
    /// IME state returned by OS_EnableIrq after the explicit disable.
    pub previous_master_on_enable: i32,
    /// IME state returned by OS_RestoreIrq while restoring the initial state.
    pub previous_master_on_restore: i32,
}

#[allow(unsafe_code)]
mod ffi {
    use super::OsTickAbiProbeResult;

    unsafe extern "C" {
        fn arkeon_os_tick_probe_read(result: *mut OsTickAbiProbeResult) -> i32;
        fn arkeon_os_irq_probe_signal(mask: u32);
        fn arkeon_os_irq_probe_wait(clear: i32, mask: u32);
        fn arkeon_os_irq_probe_wait_vblank();
        #[cfg(test)]
        fn arkeon_os_irq_probe_get_vblank_count() -> u32;
        fn arkeon_os_irq_probe_get() -> u32;
        fn arkeon_os_irq_probe_clear(mask: u32);
        fn arkeon_os_irq_probe_handler_roundtrip(mask: u32) -> i32;
        fn arkeon_os_irq_probe_init_table(mask: u32) -> i32;
        fn arkeon_os_irq_probe_get_mask() -> u32;
        fn arkeon_os_irq_probe_set_mask(mask: u32) -> u32;
        fn arkeon_os_irq_probe_enable_mask(mask: u32) -> u32;
        fn arkeon_os_irq_probe_disable_mask(mask: u32) -> u32;
        fn arkeon_os_irq_probe_enable_master() -> i32;
        fn arkeon_os_irq_probe_disable_master() -> i32;
        fn arkeon_os_irq_probe_restore_master(enable: i32) -> i32;
        fn arkeon_os_irq_probe_restore_interrupts(state: u32) -> u32;
    }

    pub(super) fn read(result: &mut OsTickAbiProbeResult) -> i32 {
        // SAFETY: the C fixture checks the output pointer and writes only the
        // repr(C) fixed-width result structure passed by this wrapper.
        unsafe { arkeon_os_tick_probe_read(std::ptr::from_mut(result)) }
    }

    pub(super) fn signal_irq(mask: u32) {
        // SAFETY: the fixture forwards the fixed-width opaque mask to the
        // OS_SetIrqCheckFlag C export and does not retain pointers.
        unsafe { arkeon_os_irq_probe_signal(mask) }
    }

    pub(super) fn wait_irq(clear: i32, mask: u32) {
        // SAFETY: both arguments match the documented fixed-width host ABI;
        // the fixture calls OS_WaitIrq and retains no references.
        unsafe { arkeon_os_irq_probe_wait(clear, mask) }
    }

    pub(super) fn wait_vblank() {
        // SAFETY: this zero-argument wrapper calls the matching C export.
        unsafe { arkeon_os_irq_probe_wait_vblank() }
    }

    #[cfg(test)]
    pub(super) fn get_vblank_count() -> u32 {
        // SAFETY: the C fixture returns the u32 OS_GetVBlankCount value.
        unsafe { arkeon_os_irq_probe_get_vblank_count() }
    }

    pub(super) fn get_irq_flags() -> u32 {
        // SAFETY: the C fixture returns only the fixed-width OSIrqMask value.
        unsafe { arkeon_os_irq_probe_get() }
    }

    pub(super) fn clear_irq_flags(mask: u32) {
        // SAFETY: the C fixture forwards one fixed-width mask to the C export.
        unsafe { arkeon_os_irq_probe_clear(mask) }
    }

    pub(super) fn handler_roundtrip(mask: u32) -> i32 {
        // SAFETY: the C fixture passes a fixed-width mask and compares function
        // pointers without invoking or retaining the callback.
        unsafe { arkeon_os_irq_probe_handler_roundtrip(mask) }
    }

    pub(super) fn init_irq_table(mask: u32) -> i32 {
        // SAFETY: the C fixture calls OS_InitIrqTable and inspects only the
        // resulting handler pointer and fixed-width VBlank counter.
        unsafe { arkeon_os_irq_probe_init_table(mask) }
    }

    pub(super) fn get_irq_mask() -> u32 {
        // SAFETY: the C fixture returns the u32 OS_GetIrqMask value.
        unsafe { arkeon_os_irq_probe_get_mask() }
    }

    pub(super) fn set_irq_mask(mask: u32) -> u32 {
        // SAFETY: the C fixture forwards and returns the fixed-width IRQ mask.
        unsafe { arkeon_os_irq_probe_set_mask(mask) }
    }

    pub(super) fn enable_irq_mask(mask: u32) -> u32 {
        // SAFETY: the C fixture forwards and returns the fixed-width IRQ mask.
        unsafe { arkeon_os_irq_probe_enable_mask(mask) }
    }

    pub(super) fn disable_irq_mask(mask: u32) -> u32 {
        // SAFETY: the C fixture forwards and returns the fixed-width IRQ mask.
        unsafe { arkeon_os_irq_probe_disable_mask(mask) }
    }

    pub(super) fn enable_master_irq() -> i32 {
        // SAFETY: the C fixture returns the BOOL result from OS_EnableIrq.
        unsafe { arkeon_os_irq_probe_enable_master() }
    }

    pub(super) fn disable_master_irq() -> i32 {
        // SAFETY: the C fixture returns the BOOL result from OS_DisableIrq.
        unsafe { arkeon_os_irq_probe_disable_master() }
    }

    pub(super) fn restore_master_irq(enable: i32) -> i32 {
        // SAFETY: the C fixture forwards and returns a 32-bit BOOL.
        unsafe { arkeon_os_irq_probe_restore_master(enable) }
    }

    pub(super) fn restore_interrupts(state: u32) -> u32 {
        // SAFETY: the C fixture forwards and returns NitroSDK's fixed-width
        // OSIntrMode value (u32), and retains no pointer or guest state.
        unsafe { arkeon_os_irq_probe_restore_interrupts(state) }
    }
}

/// Calls OS_RestoreInterrupts through the compiled C fixture.
pub fn run_os_restore_interrupts_c_probe(state: u32) -> u32 {
    ffi::restore_interrupts(state)
}

/// Runs the C fixture and returns its captured results.
///
/// A nonzero status is propagated unchanged so a failed C precondition or
/// monotonicity assertion remains visible to the Rust caller.
pub fn run_os_tick_c_probe() -> Result<OsTickAbiProbeResult, i32> {
    let mut result = OsTickAbiProbeResult::default();
    let status = ffi::read(&mut result);
    if status == 0 { Ok(result) } else { Err(status) }
}

/// Runs C wrappers that call OS_SetIrqCheckFlag and OS_WaitIrq.
///
/// The mask is opaque test data; this probe validates symbol linkage and
/// argument widths, not the numeric assignments of Nintendo DS IRQ sources.
pub fn run_os_irq_c_probe(mask: u32) -> u32 {
    ffi::signal_irq(mask);
    ffi::wait_irq(0, mask);
    ffi::get_irq_flags()
}

/// Clears the requested flags by calling OS_ClearIrqCheckFlag from C.
pub fn clear_os_irq_c_probe(mask: u32) {
    ffi::clear_irq_flags(mask);
}

/// Stores a C callback and checks that OS_GetIrqFunction returns the same pointer.
pub fn run_os_irq_handler_c_probe(mask: u32) -> bool {
    ffi::handler_roundtrip(mask) != 0
}

/// Calls the C initializer and checks handler retention and the ARM9 VBlank count.
pub fn run_os_irq_init_table_c_probe(mask: u32) -> bool {
    ffi::init_irq_table(mask) != 0
}

/// Runs the mask and IME controls through the C fixture and records prior values.
pub fn run_os_irq_mask_c_probe(mask: u32) -> OsIrqMaskAbiProbeResult {
    let initial_mask = ffi::get_irq_mask();
    let previous_mask_on_disable = ffi::disable_irq_mask(mask);
    let mask_after_disable = ffi::get_irq_mask();
    let previous_mask_on_enable = ffi::enable_irq_mask(mask);
    let mask_after_enable = ffi::get_irq_mask();
    let previous_mask_on_set = ffi::set_irq_mask(initial_mask);
    let final_mask = ffi::get_irq_mask();

    let initial_master_enabled = ffi::disable_master_irq();
    let previous_master_on_enable = ffi::enable_master_irq();
    let previous_master_on_restore = ffi::restore_master_irq(initial_master_enabled);

    OsIrqMaskAbiProbeResult {
        initial_mask,
        previous_mask_on_disable,
        mask_after_disable,
        previous_mask_on_enable,
        mask_after_enable,
        previous_mask_on_set,
        final_mask,
        initial_master_enabled,
        previous_master_on_enable,
        previous_master_on_restore,
    }
}

/// Executes the C OS_WaitIrq wrapper with the requested clear behavior.
pub fn run_os_irq_c_wait_probe(clear: bool, mask: u32) {
    ffi::wait_irq(if clear { 1 } else { 0 }, mask);
}

/// Calls the zero-argument OS_WaitVBlankIntr export through the C fixture.
pub fn run_os_vblank_c_probe() {
    ffi::wait_vblank();
}

#[cfg(test)]
mod tests {
    use super::{clear_os_irq_c_probe, run_os_irq_c_probe, run_os_tick_c_probe};
    use arkeon_ds_services::IrqMask;
    use arkeon_engine::GameRuntime;
    use arkeon_engine::os_irq_ffi::{
        OS_IE_V_BLANK, clear_host_irq_check_flags, host_irq_clear_wait_call_count,
        pending_host_irq_check_flags, signal_host_irq_check_flag,
    };
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    #[test]
    fn c_calls_os_restore_interrupts_and_yields_one_arm7_peer_step() {
        use arkeon_ds_services::{OsThreadHostRuntime, PxiArm7StartupPeer, PxiIpcSyncLink};
        use arkeon_engine::os_irq_ffi::{OS_DisableInterrupts, OS_EnableInterrupts};

        let _guard = crate::HOST_IRQ_ABI_TEST_LOCK.lock().unwrap();
        let runtime = OsThreadHostRuntime::new().unwrap();
        let (launcher, _) = runtime.system_threads().unwrap();
        let queue = runtime.create_wait_queue(launcher).unwrap();
        let link = PxiIpcSyncLink::new();
        runtime
            .install_arm7_peer(PxiArm7StartupPeer::new(link.clone()))
            .expect("instalar peer ARM7 para fixture ABI");
        let _binding = runtime.bind_current_thread(launcher, queue).unwrap();

        assert_eq!(OS_DisableInterrupts(), 0);
        link.write_arm9_subpintf(0x0800);
        assert_eq!(
            super::run_os_restore_interrupts_c_probe(0),
            0x80,
            "C deve receber o CPSR I-bit anterior"
        );
        assert_eq!(link.arm7_sync_nibble(), 7);
        assert_eq!(OS_EnableInterrupts(), 0);
    }

    #[test]
    fn c_calls_the_host_os_tick_symbols_with_the_documented_contract() {
        let result = run_os_tick_c_probe().expect("fixture C do OS Tick");

        assert!(matches!(result.available_before, 0 | 1));
        assert_eq!(result.available_after, 1);
        assert!(result.first_tick <= result.second_tick);
        assert_eq!(std::mem::size_of_val(&result.low_tick), 2);
        assert_eq!(
            std::mem::offset_of!(super::OsTickAbiProbeResult, low_tick),
            24
        );
    }

    #[test]
    fn c_mask_and_master_enable_exports_preserve_previous_values() {
        let _guard = crate::HOST_IRQ_ABI_TEST_LOCK.lock().unwrap();
        let marker = 1 << 31;
        let result = super::run_os_irq_mask_c_probe(marker);

        assert_eq!(result.previous_mask_on_disable, result.initial_mask);
        assert_eq!(result.mask_after_disable, result.initial_mask & !marker);
        assert_eq!(result.previous_mask_on_enable, result.mask_after_disable);
        assert_eq!(result.mask_after_enable, result.mask_after_disable | marker);
        assert_eq!(result.previous_mask_on_set, result.mask_after_enable);
        assert_eq!(result.final_mask, result.initial_mask);

        assert_eq!(result.previous_master_on_enable, 0);
        assert_eq!(result.previous_master_on_restore, 1);
    }

    #[test]
    fn c_calls_the_os_irq_exports_and_preserves_the_check_flag() {
        let mask = IrqMask::new(1 << 28);
        let _ = clear_host_irq_check_flags(mask);

        let flags_read_from_c = run_os_irq_c_probe(mask.bits());
        assert_ne!(flags_read_from_c & mask.bits(), 0);
        assert!(pending_host_irq_check_flags().intersects(mask));

        clear_os_irq_c_probe(mask.bits());
        assert!(!pending_host_irq_check_flags().intersects(mask));
    }

    #[test]
    fn c_handler_table_roundtrips_and_os_init_irq_table_preserves_vblank_state() {
        let _guard = crate::HOST_IRQ_ABI_TEST_LOCK.lock().unwrap();
        let mask = 1 << 22;
        assert!(super::run_os_irq_handler_c_probe(mask));

        let previous_mask = super::ffi::enable_irq_mask(OS_IE_V_BLANK);
        let previous_ime = super::ffi::enable_master_irq();
        let runtime = GameRuntime::new();
        runtime
            .signal_vblank(IrqMask::new(1 << 27))
            .expect("sinal VBlank pré-inicialização");
        let vblank_before_init = super::ffi::get_vblank_count();
        assert!(vblank_before_init > 0);

        assert!(super::run_os_irq_init_table_c_probe(mask));
        assert_eq!(super::ffi::get_vblank_count(), vblank_before_init);

        runtime
            .clear_irq_check_flags(IrqMask::new(OS_IE_V_BLANK | (1 << 27)))
            .unwrap();
        super::ffi::restore_master_irq(previous_ime);
        super::ffi::set_irq_mask(previous_mask);
    }

    #[test]
    fn runtime_vblank_signal_releases_only_one_c_waiter_per_frame() {
        let _guard = crate::HOST_IRQ_ABI_TEST_LOCK.lock().unwrap();
        let vblank = IrqMask::new(OS_IE_V_BLANK);
        let extra = IrqMask::new(1 << 27);
        assert!(super::run_os_irq_init_table_c_probe(1 << 22));
        let previous_mask = super::ffi::enable_irq_mask(OS_IE_V_BLANK);
        let previous_ime = super::ffi::enable_master_irq();
        let _ = clear_host_irq_check_flags(vblank | extra);
        signal_host_irq_check_flag(vblank).expect("VBlank anterior");
        let previous_waits = host_irq_clear_wait_call_count(vblank);

        let (sender, receiver) = mpsc::channel();
        let first_sender = sender.clone();
        let first_waiter = thread::spawn(move || {
            super::run_os_vblank_c_probe();
            first_sender.send(1).unwrap();
        });
        let second_sender = sender.clone();
        let second_waiter = thread::spawn(move || {
            super::run_os_vblank_c_probe();
            second_sender.send(2).unwrap();
        });
        drop(sender);

        let deadline = Instant::now() + Duration::from_secs(2);
        while host_irq_clear_wait_call_count(vblank) < previous_waits + 2 {
            assert!(
                Instant::now() < deadline,
                "waiters C de VBlank não iniciaram"
            );
            thread::yield_now();
        }

        assert!(!pending_host_irq_check_flags().intersects(vblank));
        let before = super::ffi::get_vblank_count();
        let runtime = GameRuntime::new();
        runtime
            .signal_vblank(extra)
            .expect("primeiro sinal VBlank do runtime");
        let after_first = super::ffi::get_vblank_count();
        assert!(after_first.wrapping_sub(before) >= 1);

        let first_returned = receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("um waiter C deve consumir o primeiro VBlank");
        assert!(
            receiver.recv_timeout(Duration::from_millis(40)).is_err(),
            "um único VBlank não pode liberar dois waiters"
        );
        assert!(!pending_host_irq_check_flags().intersects(vblank));

        runtime
            .signal_vblank(extra)
            .expect("segundo sinal VBlank do runtime");
        let after_second = super::ffi::get_vblank_count();
        assert!(after_second.wrapping_sub(after_first) >= 1);
        let second_returned = receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("o waiter restante deve consumir o segundo VBlank");

        assert_ne!(first_returned, second_returned);
        first_waiter.join().expect("primeiro waiter C");
        second_waiter.join().expect("segundo waiter C");
        assert!(!pending_host_irq_check_flags().intersects(vblank));
        runtime.clear_irq_check_flags(vblank | extra).unwrap();
        super::ffi::restore_master_irq(previous_ime);
        super::ffi::set_irq_mask(previous_mask);
    }

    #[test]
    fn c_wait_irq_clear_true_discards_old_flag_and_keeps_new_one() {
        let mask = IrqMask::new(1 << 26);
        let _ = clear_host_irq_check_flags(mask);
        signal_host_irq_check_flag(mask).expect("flag anterior");
        let previous_waits = host_irq_clear_wait_call_count(mask);

        let waiter = thread::spawn(move || {
            super::run_os_irq_c_wait_probe(true, mask.bits());
        });

        let deadline = Instant::now() + Duration::from_secs(2);
        while host_irq_clear_wait_call_count(mask) == previous_waits {
            assert!(Instant::now() < deadline, "OS_WaitIrq C não iniciou");
            thread::yield_now();
        }

        assert!(!pending_host_irq_check_flags().intersects(mask));
        signal_host_irq_check_flag(mask).expect("nova flag");
        waiter.join().expect("waiter C");
        assert!(pending_host_irq_check_flags().intersects(mask));

        clear_host_irq_check_flags(mask).expect("limpeza final");
    }
}
