use super::{ProcAbi, ProcEvents, Thread};
use crate::event::EventSet;
use crate::lock::Mutex;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicUsize, Ordering};
use hashbrown::HashSet;
use rustc_hash::FxBuildHasher;

/// Implementation of `proc` structure.
pub struct Proc {
    abi: Arc<dyn ProcAbi>, // p_sysent
    pager: AtomicUsize,
    state: Mutex<ProcState>,
}

impl Proc {
    /// See `proc_init` and `proc_ctor` on the Orbis for a reference.
    ///
    /// # Reference offsets
    /// | Version | Offset              |
    /// |---------|---------------------|
    /// |PS4 11.00|0x375970 and 0x3755D0|
    pub fn new(abi: Arc<dyn ProcAbi>, events: &Arc<EventSet<ProcEvents>>) -> Arc<Self> {
        let mut p = Self::new_bare(abi);

        // Trigger process_init event.
        let mut et = events.trigger();

        for h in et.select(|s| &s.process_init) {
            h(&mut p);
        }

        // Create main thread. The Orbis do this in fork1 but we do it before process_ctor.
        let s = p.state.get_mut();

        if s.threads.is_empty() {
            let td = Thread::new();

            p.linkup(td);
        }

        // Trigger process_ctor event.
        let p = Arc::new(p);
        let w = Arc::downgrade(&p);

        for h in et.select(|s| &s.process_ctor) {
            h(&w);
        }

        drop(et);

        p
    }

    /// This function does not do anything except initialize the struct memory. It is the caller
    /// responsibility to configure the process after this so it have a proper states and trigger
    /// necessary events.
    ///
    /// # Context safety
    /// This function does not require a CPU context.
    pub fn new_bare(abi: Arc<dyn ProcAbi>) -> Self {
        Self {
            abi,
            pager: AtomicUsize::new(0),
            state: Mutex::new(ProcState {
                threads: Default::default(),
            }),
        }
    }

    pub fn abi(&self) -> &Arc<dyn ProcAbi> {
        &self.abi
    }

    pub fn pager(&self) -> usize {
        self.pager.load(Ordering::Relaxed)
    }

    /// See `proc_linkup` on the Orbis for a reference.
    ///
    /// # Context safety
    /// This function does not require a CPU context.
    ///
    /// # Reference offsets
    /// | Version | Offset |
    /// |---------|--------|
    /// |PS4 11.00|0x20C900|
    pub fn linkup(&mut self, main: Arc<Thread>) {
        let s = self.state.get_mut();

        // TODO: Invoke sigqueue_init on p_sigqueue.
        // TODO: Invoke ksiginfo_alloc.
        // TODO: Invoke sigqueue_init on td_sigqueue.
        // TODO: Invoke callout_init.
        assert!(s.threads.insert(main));
    }
}

/// Contains mutable data for [Proc].
pub struct ProcState {
    threads: HashSet<Arc<Thread>, FxBuildHasher>, // p_threads
}
