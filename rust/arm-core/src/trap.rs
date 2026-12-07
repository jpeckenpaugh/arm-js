/*!
 * Architectural traps surfaced by the core.
 *
 * The core never performs I/O and never aborts the process.  Anything that
 * would stop the JS emulator (undefined instruction, memory fault) is returned
 * to the caller as a value.  Delivering the guest's exception vector (CP15
 * VBAR + 0x04/0x0c/0x10) is a later slice; B16 only reports the trap.
 */

/// A reason an instruction could not retire normally.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trap {
    /// The instruction word is not in the implemented A32 subset.
    Undefined,
    /// Fetching the instruction word failed.
    PrefetchAbort,
    /// A load or store failed.
    DataAbort,
    /// A breakpoint was requested by the host.
    Breakpoint,
    /// A word access was not word-aligned and alignment checking is enabled.
    Unaligned,
    /// `SVC #imm` was executed.  No architectural state is committed, so the
    /// host can service the call and resume at `PC + 4`; the payload is the
    /// 24-bit SVC immediate.
    Syscall(u32),
}

impl Trap {
    /// Stable lower-case name used by the JSON trace.
    pub const fn name(self) -> &'static str {
        match self {
            Trap::Undefined => "undefined",
            Trap::PrefetchAbort => "prefetch_abort",
            Trap::DataAbort => "data_abort",
            Trap::Breakpoint => "breakpoint",
            Trap::Unaligned => "unaligned",
            Trap::Syscall(_) => "syscall",
        }
    }
}
