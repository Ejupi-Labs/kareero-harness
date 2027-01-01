pub mod host;
#[cfg(target_os = "linux")]
mod mozilla_registration;
mod protocol;
mod store;
pub use protocol::{
    CurrentSlot, Listing, Outcome, ProtocolError, Request, Response, SlotState, Source,
};
pub use store::{Inbox, InboxError, SavedListing};
mod database_file;
#[cfg(unix)]
use ordinary_store::sqlite_header;
