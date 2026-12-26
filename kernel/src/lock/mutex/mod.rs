use super::MTX_UNOWNED;
use crate::context::current_thread;
use crate::proc::LocalState;
use core::cell::UnsafeCell;
use core::mem::ManuallyDrop;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicUsize, Ordering};

/// Implementation of `mtx` structure.
pub struct Mutex<T> {
    data: UnsafeCell<T>,
    owning: AtomicUsize, // mtx_lock
}

impl<T> Mutex<T> {
    /// See `mtx_init` on the Orbis for a reference.
    ///
    /// # Context safety
    /// This function does not require a CPU context.
    ///
    /// # Reference offsets
    /// | Version | Offset |
    /// |---------|--------|
    /// |PS4 11.00|0x10F110|
    pub const fn new(data: T) -> Self {
        Self {
            data: UnsafeCell::new(data),
            owning: AtomicUsize::new(MTX_UNOWNED),
        }
    }

    /// Returns a mutable reference to the underlying data.
    ///
    /// # Context safety
    /// This function does not require a CPU context.
    pub fn get_mut(&mut self) -> &mut T {
        self.data.get_mut()
    }

    /// See `_mtx_lock_flags` on the Orbis for a reference.
    ///
    /// # Panics
    /// - If the mutex already locked by the calling thread.
    /// - If called from interrupt handler.
    ///
    /// # Reference offsets
    /// | Version | Offset |
    /// |---------|--------|
    /// |PS4 11.00|0x10E6A0|
    pub fn lock(&self) -> MutexGuard<'_, T> {
        // Take ownership.
        let td = current_thread().unwrap();
        let new_owner = td as *const LocalState as usize;

        if let Err(p) = self.owning.compare_exchange(
            MTX_UNOWNED,
            new_owner,
            Ordering::Acquire,
            Ordering::Relaxed,
        ) {
            if p == new_owner {
                panic!("attempt to recursive lock on a mutex");
            }

            todo!()
        }

        td.mutexes().update(|v| v.strict_add(1));

        MutexGuard {
            td,
            data: self.data.get(),
            lock: &self.owning,
        }
    }
}

impl<T: Default> Default for Mutex<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

unsafe impl<T: Send> Send for Mutex<T> {}
unsafe impl<T: Send> Sync for Mutex<T> {}

/// An RAII implementation of a "scoped lock" of a mutex. When this structure is dropped (falls out
/// of scope), the lock will be unlocked.
pub struct MutexGuard<'a, T> {
    td: &'static LocalState,
    data: *mut T,
    lock: &'a AtomicUsize,
}

impl<'a, T: 'a> MutexGuard<'a, T> {
    pub fn map<O, F>(this: Self, f: F) -> MappedMutex<'a, O>
    where
        F: FnOnce(&'a mut T) -> O + 'a,
    {
        let mut this = ManuallyDrop::new(this);
        let this = this.deref_mut();
        let data = unsafe { f(&mut *this.data) };

        MappedMutex {
            td: this.td,
            data,
            lock: this.lock,
        }
    }
}

impl<T> Drop for MutexGuard<'_, T> {
    fn drop(&mut self) {
        unlock(self.td, self.lock);
    }
}

impl<T> Deref for MutexGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        unsafe { &*self.data }
    }
}

impl<T> DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        unsafe { &mut *self.data }
    }
}

/// An RAII mutex guard returned by [MutexGuard::map()].
pub struct MappedMutex<'a, T> {
    td: &'static LocalState,
    data: T,
    lock: &'a AtomicUsize,
}

impl<T> Drop for MappedMutex<'_, T> {
    fn drop(&mut self) {
        unlock(self.td, self.lock);
    }
}

impl<T> Deref for MappedMutex<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.data
    }
}

impl<T> DerefMut for MappedMutex<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.data
    }
}

/// See `_mtx_unlock_flags` on the Orbis for a reference.
///
/// # Panics
/// If `td` does not own `lock`.
///
/// # Reference offsets
/// | Version | Offset |
/// |---------|--------|
/// |PS4 11.00|0x10E950|
fn unlock(td: &'static LocalState, lock: &AtomicUsize) {
    td.mutexes().update(|v| v - 1);

    // TODO: Check why Orbis allow unlock from non-owning thread.
    let owner = td as *const LocalState as usize;

    if lock
        .compare_exchange(owner, MTX_UNOWNED, Ordering::Release, Ordering::Relaxed)
        .is_err()
    {
        panic!("attempt to unlock a mutex from non-owning thread");
    }
}
