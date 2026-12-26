use super::Proc;
use alloc::sync::Arc;
use core::cell::Cell;
use core::hash::{Hash, Hasher};
use core::num::NonZero;
use core::sync::atomic::AtomicU8;

/// We subtitute `TDP_NOSLEEPING` with [None] from
/// [current_thread()](crate::context::current_thread()) since it is the only cases the thread
/// should not allowed to sleep.
pub struct Thread {
    id: ThreadId,          // td_tid
    active_pins: AtomicU8, // td_critnest
}

impl Thread {
    /// See `thread_alloc` on the Orbis for a reference.
    ///
    /// # Reference offsets
    /// | Version | Offset |
    /// |---------|--------|
    /// |PS4 11.00|0x20D290|
    pub fn new() -> Arc<Self> {
        // The Orbis also call thread_reap here but we do it somewhere else instead.
        todo!()
    }

    /// This function does not do anything except initialize the struct memory. It is the caller
    /// responsibility to configure the thread after this so it have a proper states and trigger
    /// necessary events.
    ///
    /// # Context safety
    /// This function does not require a CPU context.
    pub fn new_bare(id: ThreadId) -> Self {
        // td_critnest on the PS4 started with 1 but this does not work in our case because we use
        // RAII to increase and decrease it.
        Self {
            id,
            active_pins: AtomicU8::new(0),
        }
    }

    /// See [`crate::context::pin_cpu()`] for a safe wrapper.
    ///
    /// # Safety
    /// Once this value is zero this thread can switch to a different CPU. The code after this value
    /// decrement must not depend on a specific CPU.
    ///
    /// This value must not modified by the other thread.
    pub unsafe fn active_pins(&self) -> &AtomicU8 {
        &self.active_pins
    }
}

impl PartialEq for Thread {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Thread {}

impl Hash for Thread {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

/// Implementation of `thread` structure.
///
/// Unlike Orbis, this struct does not implement [Sync] by design; which mean it cannot be accessed
/// from outside. It also cannot be accessed from interrupt handler.
///
/// All thread **must** run to completion once execution has been started otherwise resource will be
/// leak since this struct can only drop at the end of execution.
pub struct LocalState {
    proc: Arc<Proc>,            // td_proc
    mutexes: Cell<u16>,         // td_locks
    sleeping: Cell<usize>,      // td_wchan
    profiling_ticks: Cell<u32>, // td_pticks
    heap_disabled: Cell<bool>,
    thread: Arc<Thread>,
}

impl LocalState {
    /// # Context safety
    /// This function does not require a CPU context.
    pub fn new(proc: Arc<Proc>, thread: Arc<Thread>) -> Self {
        Self {
            proc,
            mutexes: Cell::new(0),
            sleeping: Cell::new(0),
            profiling_ticks: Cell::new(0),
            heap_disabled: Cell::new(false),
            thread,
        }
    }

    pub fn proc(&self) -> &Arc<Proc> {
        &self.proc
    }

    pub fn mutexes(&self) -> &Cell<u16> {
        &self.mutexes
    }

    /// Sleeping address. Zero if this thread is not in a sleep queue.
    pub fn sleeping(&self) -> &Cell<usize> {
        &self.sleeping
    }

    pub fn profiling_ticks(&self) -> &Cell<u32> {
        &self.profiling_ticks
    }

    pub fn thread(&self) -> &Arc<Thread> {
        &self.thread
    }

    pub fn lock_vm_heap(&self) -> Option<HeapGuard<'_>> {
        if self.heap_disabled.replace(true) {
            return None;
        }

        Some(HeapGuard(&self.heap_disabled))
    }
}

/// Identifier of [Thread].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ThreadId(NonZero<u32>);

impl ThreadId {
    pub fn new(v: u32) -> Option<Self> {
        // TODO: Check maximum value.
        NonZero::new(v).map(Self)
    }
}

/// RAII struct to disable VM heap for the thread.
pub struct HeapGuard<'a>(&'a Cell<bool>);

impl Drop for HeapGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}
