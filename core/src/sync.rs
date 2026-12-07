//! Locking that survives a poisoned mutex.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Locks `mutex`, recovering the data if an earlier holder panicked.
///
/// Every JNI call runs inside `catch_unwind`, so one panic must not leave the
/// core unusable for the rest of the process.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
