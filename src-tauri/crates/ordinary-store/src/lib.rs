//! The files of Kareero's ordinary stores: the checks before SQLite opens one,
//! the end of a save which a stopped process left behind, and the publication of
//! a new store.

#[cfg(feature = "test-support")]
pub mod pause;
pub mod publication;
pub mod sqlite_header;
pub mod stopped_save;
#[cfg_attr(unix, path = "store_file_unix.rs")]
pub mod store_file;
