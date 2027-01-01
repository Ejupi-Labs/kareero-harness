//! Publish only a closed SQLite sibling on the same filesystem.
use crate::vacancies::VacancyError;
use ordinary_store::publication::PublicationError;
pub(super) use ordinary_store::publication::{Stage, absent, bind, settled_files, witness};

impl From<PublicationError> for VacancyError {
    fn from(_: PublicationError) -> Self {
        Self::store()
    }
}

#[cfg(test)]
pub(super) fn interrupt(stage: &str) {
    if std::env::var("KAREERO_PACKET_TEST_INTERRUPTION").as_deref() == Ok(stage) {
        use std::io::Write;
        println!("packet publication interruption reached");
        std::io::stdout().flush().unwrap();
        loop {
            std::thread::park();
        }
    }
}
#[cfg(not(test))]
pub(super) fn interrupt(_: &str) {}
