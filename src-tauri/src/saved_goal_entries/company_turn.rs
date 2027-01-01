//! The private stores of the company page are held without waiting, so a
//! command which ran beside another one was refused and closed the page. Each
//! command takes a turn instead, in the order in which its task first runs.
use super::*;
use std::time::Duration;

/// Shorter than the time for which the page waits for a reply.
const WAIT: Duration = Duration::from_secs(10);

/// Held by one command of the company page at a time.
#[derive(Default)]
pub(super) struct CompanyTurn {
    lock: Arc<tauri::async_runtime::Mutex<()>>,
    #[cfg(test)]
    wait: Mutex<Option<Duration>>,
}

pub(super) type Turn = tokio::sync::OwnedMutexGuard<()>;

impl Entries {
    /// Wait for the turn. A command which gets none in time is not run.
    pub(super) async fn company_turn(&self) -> Result<Turn, Unavailable> {
        let wait = WAIT;
        #[cfg(test)]
        let wait = self.2.wait.lock().map_err(|_| Unavailable)?.unwrap_or(wait);
        self.turn_within(wait).await
    }

    async fn turn_within(&self, wait: Duration) -> Result<Turn, Unavailable> {
        tokio::time::timeout(wait, Arc::clone(&self.2.lock).lock_owned())
            .await
            .map_err(|_| Unavailable)
    }

    /// End the wait of later commands sooner, so that a test can reach it.
    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn wait_for_the_turn_at_most(&self, wait: Duration) {
        *self.2.wait.lock().unwrap() = Some(wait);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_waits_for_the_one_before_it_and_not_for_ever() {
        tauri::async_runtime::block_on(async {
            let entries = Arc::new(Entries::default());
            let first = entries.company_turn().await.unwrap();
            let waiting = tauri::async_runtime::spawn({
                let entries = Arc::clone(&entries);
                async move { entries.company_turn().await.is_ok() }
            });
            let short = Duration::from_millis(20);
            assert!(entries.turn_within(short).await.is_err());
            drop(first);
            assert!(waiting.await.unwrap());
        });
    }
}
