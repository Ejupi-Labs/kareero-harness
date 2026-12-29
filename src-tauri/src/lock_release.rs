//! Another test which starts a child process gives that child a copy of every
//! open file until it runs its program. A `flock` belongs to the open file, so
//! it can stay held for an instant after its holder is dropped here.

use std::path::Path;

/// Wait until nothing holds a `flock` on this file or folder. Call it after the
/// holder is dropped and before expecting the lock to be free.
///
/// The copy was measured for well under a millisecond. Two seconds leave room
/// for a loaded machine, and a lock released later than that is a real fault.
#[track_caller]
pub(crate) fn wait_for_lock_release(path: &Path) {
    // Only Unix hands the lock itself to a child being started.
    #[cfg(unix)]
    {
        use std::{
            fs::{File, TryLockError},
            time::{Duration, Instant},
        };

        let probe = File::open(path).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match probe.try_lock() {
                // Unlocking releases the lock even if a child now holds a copy.
                Ok(()) => return probe.unlock().unwrap(),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(error) => panic!("lock on {} was not released: {error:?}", path.display()),
            }
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}
