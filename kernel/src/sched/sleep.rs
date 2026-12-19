use crate::context::current_thread;

/// See `_sleep` on the Orbis for a reference.
///
/// # Panics
/// If called from interrupt handler.
///
/// # Reference offsets
/// | Version | Offset |
/// |---------|--------|
/// |PS4 11.00|0x365F50|
pub fn sleep() {
    // Remove current thread from sleep queue.
    let td = current_thread().unwrap();
    let addr = td.sleeping().get();

    if addr != 0 {
        todo!()
    }

    todo!()
}
