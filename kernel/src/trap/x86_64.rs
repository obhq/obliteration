use crate::context::{current_thread, handle_interrupt};
use config::BootEnv;
use krt::boot_env;

/// Main entry point for interrupt.
///
/// See `trap` function on the Orbis for a reference.
///
/// # Safety
/// This function can only be called by interrupt's entry point.
///
/// # Reference offsets
/// | Version | Offset |
/// |---------|--------|
/// |PS4 11.00|0x3C59D0|
pub unsafe extern "C" fn interrupt_handler(frame: &mut TrapFrame) {
    let cx = unsafe { handle_interrupt() };

    match frame.num {
        TrapNo::Breakpoint => match boot_env() {
            BootEnv::Vm(vm) => super::vm::interrupt_handler(vm, frame),
        },
    }

    drop(cx);
}

/// Main entry point for `syscall` instruction.
///
/// This will be called by an inline assembly.
///
/// See `amd64_syscall` function on the PS4 for a reference.
///
/// # Safety
/// This function can only be called by syscall's entry point.
pub unsafe extern "C" fn syscall_handler() {
    // TODO: Implement pc_cnt.v_syscall increment.
    let td = current_thread().unwrap();

    td.profiling_ticks().set(0);

    // We merge sv_fetch_syscall_args and the code to invoke each syscall handler together.
    td.proc().abi().syscall_handler();

    todo!()
}

/// Predefined interrupt vector number.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrapNo {
    Breakpoint = 3, // T_BPTFLT
}

/// Contains states of the interupted program.
#[repr(C)]
pub struct TrapFrame {
    pub rdi: usize,  // tf_rdi
    pub rsi: usize,  // tf_rsi
    pub rdx: usize,  // tf_rdx
    pub rcx: usize,  // tf_rcx
    pub r8: usize,   // tf_r8
    pub r9: usize,   // tf_r9
    pub rax: usize,  // tf_rax
    pub rbx: usize,  // tf_rbx
    pub rbp: usize,  // tf_rbp
    pub r10: usize,  // tf_r10
    pub r11: usize,  // tf_r11
    pub r12: usize,  // tf_r12
    pub r13: usize,  // tf_r13
    pub r14: usize,  // tf_r14
    pub r15: usize,  // tf_r15
    pub num: TrapNo, // tf_trapno
    pub fs: u16,     // tf_fs
    pub gs: u16,     // tf_gs
}

const _: () = assert!(core::mem::needs_drop::<TrapFrame>() == false);
