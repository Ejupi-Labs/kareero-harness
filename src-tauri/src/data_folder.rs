//! The application's local data folder. Stores require that only its owner can write to it.
use std::{fs, io, path::Path};

/// Make the folder ready before anything else creates it with the session's default
/// permissions. A folder which cannot be prepared stays as it is and is still refused.
pub(crate) fn prepare(path: &Path) {
    let _ = create(path);
    #[cfg(unix)]
    let _ = withdraw_shared_write(path);
}

/// Create a missing data folder, and any missing parent, for this user only.
/// On Windows a new folder takes the permissions which its parent passes on.
pub(crate) fn create(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

/// Make this user's own folder private again when its group or others can write to it.
/// A link, a path which is not a folder and another account's folder stay as they are.
#[cfg(unix)]
fn withdraw_shared_write(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    let folder = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY | libc::O_NONBLOCK)
        .open(path)?;
    let metadata = folder.metadata()?;
    if metadata.uid() == unsafe { libc::geteuid() } && metadata.mode() & 0o022 != 0 {
        folder.set_permissions(fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
#[path = "data_folder_tests.rs"]
mod tests;
