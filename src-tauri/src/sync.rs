//! A Mutex that outlives a panic. std's refuses everyone after a thread panicked while holding it, so
//! one bad file would stop every part that shares the lock. What's inside is small, replaceable state:
//! carrying on with it is better than stopping. `.lock().unwrap()` stays as it is everywhere, and
//! can't fail.

use std::convert::Infallible;
pub use std::sync::MutexGuard;

#[derive(Default, Debug)]
pub struct Mutex<T: ?Sized>(std::sync::Mutex<T>);

impl<T> Mutex<T> {
    pub const fn new(t: T) -> Self {
        Mutex(std::sync::Mutex::new(t))
    }
}

impl<T: ?Sized> Mutex<T> {
    pub fn lock(&self) -> Result<MutexGuard<'_, T>, Infallible> {
        Ok(self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
    /// None: someone has it right now.
    pub fn try_lock(&self) -> Option<MutexGuard<'_, T>> {
        match self.0.try_lock() {
            Ok(g) => Some(g),
            Err(std::sync::TryLockError::Poisoned(e)) => Some(e.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_with_the_lock_held_stops_nobody_else() {
        static M: Mutex<i32> = Mutex::new(1);
        let r = std::thread::spawn(|| {
            let mut g = M.lock().unwrap();
            *g = 2;
            panic!("on purpose");
        })
        .join();
        assert!(r.is_err());
        assert_eq!(*M.lock().unwrap(), 2);
        assert_eq!(M.try_lock().map(|g| *g), Some(2));
        let _g = M.lock().unwrap();
        assert!(M.try_lock().is_none());
    }
}
