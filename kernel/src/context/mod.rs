pub use self::arc::*;
pub use self::arch::*;
pub use self::local::*;

use crate::arch::ArchConfig;
use crate::config::Config;
use crate::proc::LocalState;
use alloc::sync::Arc;
use core::mem::offset_of;
use core::pin::pin;
use core::ptr::null;
use core::sync::atomic::Ordering;

mod arc;
#[cfg_attr(target_arch = "aarch64", path = "aarch64.rs")]
#[cfg_attr(target_arch = "x86_64", path = "x86_64.rs")]
mod arch;
mod local;

/// See `pcpu_init` on the Orbis for a reference.
///
/// # Safety
/// - This function can be called only once per CPU.
/// - `config` must be the same object for all context.
/// - `arch` must be the same object for all context.
/// - `cpu` must be unique and valid.
///
/// # Reference offsets
/// | Version | Offset |
/// |---------|--------|
/// |PS4 11.00|0x08DA70|
pub unsafe fn run_with_context(
    config: Arc<Config>,
    arch: Arc<ArchConfig>,
    cpu: usize,
    td: LocalState,
    main: impl FnOnce() -> !,
) -> ! {
    // We use a different mechanism here. The Orbis put all of pcpu at a global level but we put it
    // on each CPU stack instead.
    let mut cx = pin!(Context::new(
        Base {
            config: Arc::into_raw(config),
            arch: Arc::into_raw(arch.clone()),
            cpu,
            thread: &td,
        },
        &arch,
    ));

    unsafe { cx.as_mut().activate() };

    // Prevent re-order of execution on any code to cross this line.
    core::sync::atomic::fence(Ordering::AcqRel);

    main()
}

/// # Interrupt safety
/// This function can be called from interrupt handler.
pub fn config() -> BorrowedArc<Config> {
    // It does not matter if we are on a different CPU after we load the Context::arch because it is
    // always the same for all CPU.
    unsafe {
        BorrowedArc::from_non_null(Context::load_static_ptr::<{ offset_of!(Base, config) }, _>())
    }
}

/// # Interrupt safety
/// This function can be called from interrupt handler.
pub fn arch() -> BorrowedArc<ArchConfig> {
    // It does not matter if we are on a different CPU after we load the Context::arch because it is
    // always the same for all CPU.
    unsafe {
        BorrowedArc::from_non_null(Context::load_static_ptr::<{ offset_of!(Base, arch) }, _>())
    }
}

/// Returns [LocalState] for calling thread or [None] if called from interrupt handler.
///
/// Although the returned reference has `'static` lifetime but it cannot escape from the calling
/// thread since [LocalState] does not implement [Sync].
pub fn current_thread() -> Option<&'static LocalState> {
    // It does not matter if we are on a different CPU after we load the Context::thread because it
    // is going to be the same one since it represent the current thread.
    unsafe { Context::load_volatile_ptr::<{ current_thread_offset() }, LocalState>().as_ref() }
}

pub const fn current_thread_offset() -> usize {
    offset_of!(Base, thread)
}

/// Pin the calling thread to one CPU.
///
/// The calling thread will never switch to a different CPU until the returned [PinnedContext] is
/// dropped.
///
/// See `critical_enter` on the Orbis for a reference.
///
/// # Panics
/// If called from interrupt handler.
///
/// # Reference offsets
/// | Version | Offset |
/// |---------|--------|
/// |PS4 11.00|0x38D170|
pub fn pin_cpu() -> PinnedContext {
    let td = current_thread().unwrap();

    // Prevent all operations after this to get executed before this line. See
    // https://github.com/rust-lang/rust/issues/130655#issuecomment-2365189317 for the explanation.
    unsafe { td.thread().active_pins().fetch_add(1, Ordering::Acquire) };

    PinnedContext(td)
}

/// # Safety
/// - This function can only be called from interrupt handler while the interrupt is disabled.
/// - There can be only one active [InterruptGuard] per CPU.
pub unsafe fn handle_interrupt() -> InterruptGuard {
    let td = unsafe { Context::load_volatile_ptr::<{ current_thread_offset() }, LocalState>() };

    unsafe { Context::write_ptr::<{ current_thread_offset() }, LocalState>(null()) };

    InterruptGuard { td }
}

/// Implementation of `pcpu` structure.
///
/// Access to this structure must be done by **atomic reading or writing its field directly**. It is
/// not safe to have a temporary a pointer or reference to this struct or its field because the CPU
/// might get interrupted, which mean it is possible for the next instruction to get executed on
/// a different CPU if the interrupt cause the CPU to switch the task.
///
/// The activation of this struct is a minimum requirements for a new CPU to call most of the other
/// functions. The new CPU should call [`run_with_context()`] as soon as possible. We don't make the
/// functions that require this context as `unsafe` nor make it check for the context because it
/// will be (almost) all of it. So we impose this requirement on a function that setup a CPU
/// instead.
///
/// Beware for any type that implement [`Drop`] because it may access the CPU context. For maximum
/// safety the CPU setup function **must not cause any value of the kernel type to drop before
/// context is activated**. It is safe to drop values of Rust core type (e.g. `String`) **only on a
/// main CPU** because the only kernel functions it can call into is either stage 1 allocator or
/// panic handler, both of them does not require a CPU context.
#[repr(C)]
struct Base {
    config: *const Config,
    arch: *const ArchConfig,
    cpu: usize,                // pc_cpuid
    thread: *const LocalState, // pc_curthread
}

const _: () = assert!(core::mem::needs_drop::<Context>() == false);

/// RAII struct to pin the current thread to a CPU.
///
/// This struct must not implement [Send] and [Sync].
pub struct PinnedContext(&'static LocalState);

impl PinnedContext {
    /// See [`CpuLocal`] for a safe alternative if you want to store per-CPU value.
    ///
    /// # Safety
    /// Anything that derive from the returned value will invalid when this [`PinnedContext`]
    /// dropped.
    pub unsafe fn cpu(&self) -> usize {
        unsafe { Context::load_volatile_usize::<{ offset_of!(Base, cpu) }>() }
    }
}

impl Drop for PinnedContext {
    /// See `critical_exit` on the Orbis for a reference.
    ///
    /// # Reference offsets
    /// | Version | Offset |
    /// |---------|--------|
    /// |PS4 11.00|0x38D190|
    fn drop(&mut self) {
        // Prevent all operations before this to get executed after this line. See
        // https://github.com/rust-lang/rust/issues/130655#issuecomment-2365189317 for the explanation.
        let td = self.0;

        unsafe { td.thread().active_pins().fetch_sub(1, Ordering::Release) };

        // TODO: Implement td_owepreempt.
    }
}

/// RAII struct to handle interrupt.
pub struct InterruptGuard {
    td: *const LocalState, // This MUST not be exposed.
}

impl Drop for InterruptGuard {
    fn drop(&mut self) {
        unsafe { Context::write_ptr::<{ current_thread_offset() }, LocalState>(self.td) };
    }
}
