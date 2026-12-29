//! Only a completed conversion can construct the consumable publication view.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::inspection::ParentSeal;
use crate::saved_cv_inspection::installed_toolchain::Selection;
use std::os::unix::fs::PermissionsExt;

pub(crate) struct InstalledOutput<'a> {
    selection: &'a Selection,
    staging: &'a File,
    attempt: &'a File,
    verified: &'a VerifiedHandoff,
}

impl InstalledOutput<'_> {
    pub(crate) fn selection(&self) -> &Selection {
        self.selection
    }

    pub(crate) fn publication(&self) -> PagePublication<'_> {
        PagePublication {
            staging: self.staging,
            attempt: self.attempt,
            text: &self.verified.text,
            pages: &self.verified.pages,
            retained: &self.verified.retained,
        }
    }
}

// Use the already verified data parent. The worker sees only its scratch
// directory. Its durable output moves into the separate private attempt.
struct PrivateDirectory {
    path: PathBuf,
    held: File,
}

pub(super) fn still_named(held: &File, path: &Path) -> bool {
    let identity = |file: &File| file.metadata().map(|m| (m.dev(), m.ino()));
    RetainedEvidence::open_directory(path)
        .is_ok_and(|named| identity(&named).is_ok_and(|id| identity(held).ok() == Some(id)))
}

impl PrivateDirectory {
    fn create(parent: &Path, device: u64) -> Result<Self, Failure> {
        let directory = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir_in(parent)?;
        let held = RetainedEvidence::open_directory(directory.path())?;
        if held.metadata()?.dev() != device || directory.path().read_dir()?.next().is_some() {
            return Err(Failure::custody());
        }
        Ok(Self {
            path: directory.keep(),
            held,
        })
    }

    fn current(&self) -> bool {
        still_named(&self.held, &self.path)
    }

    fn retire(self, empty: bool) -> Result<(), Failure> {
        if !self.current() {
            return Err(Failure::custody());
        }
        if empty {
            std::fs::remove_dir(&self.path)?;
        } else {
            std::fs::remove_dir_all(&self.path)?;
        }
        Ok(())
    }
}

impl Drop for PrivateDirectory {
    fn drop(&mut self) {
        // Never remove a replacement at a retired name.
        if self.current() {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

#[cfg(not(test))]
pub(crate) fn render_installed(
    permit: LaunchPermit,
    root: &Path,
    lookup: &Lookup,
    interrupted: &AtomicBool,
    current: &dyn Fn() -> bool,
) -> Result<PageSet, Failure> {
    run(permit, root, lookup, interrupted, current)
}

#[cfg(test)]
pub(crate) fn render_installed_observed(
    permit: LaunchPermit,
    root: &Path,
    lookup: &Lookup,
    interrupted: &AtomicBool,
    current: &dyn Fn() -> bool,
    observer: Observer<'_>,
) -> Result<PageSet, Failure> {
    run(permit, root, lookup, interrupted, current, Some(observer))
}

fn release_current(
    deadline: Instant,
    interrupted: &AtomicBool,
    current: &dyn Fn() -> bool,
) -> Result<(), Failure> {
    check_active(deadline, interrupted)?;
    if !current() {
        return Err(Failure::custody());
    }
    check_active(deadline, interrupted)
}

fn run(
    permit: LaunchPermit,
    root: &Path,
    lookup: &Lookup,
    interrupted: &AtomicBool,
    current: &dyn Fn() -> bool,
    #[cfg(test)] observer: Option<Observer<'_>>,
) -> Result<PageSet, Failure> {
    let live = || !interrupted.load(Ordering::Acquire) && current();
    if !live() || !permit.current() {
        return Err(Failure::custody());
    }
    let selection = permit.installed().ok_or_else(Failure::custody)?;
    let runtime = process::Runtime::Installed(selection.worker().map_err(|_| Failure::custody())?);
    let expected = permit
        .reservation()
        .continuation()
        .map_err(|_| Failure::custody())?;
    let passages = permit
        .installed_passages()
        .map_err(|_| Failure::custody())?;
    let original = permit
        .installed_source(root, lookup, &live)
        .map_err(|_| Failure::custody())?;
    let input = original.installed_input().ok_or_else(Failure::custody)?;

    let parent = root.parent().ok_or_else(Failure::custody)?;
    let device = RetainedEvidence::open_directory(root)?.metadata()?.dev();
    let scratch = PrivateDirectory::create(parent, device)?;
    let staging = PrivateDirectory::create(parent, device)?;
    let attempt_path = staging.path.join("attempt");
    DirBuilder::new().mode(0o700).create(&attempt_path)?;
    let attempt = RetainedEvidence::open_directory(&attempt_path)?;
    attempt.sync_all()?;
    staging.held.sync_all()?;
    let ready = Conversion {
        artifacts: &Artifacts {
            root: &scratch.path,
        },
        root,
        lookup,
        interrupted,
        current: &|| live() && scratch.current() && staging.current(),
        #[cfg(test)]
        observer,
        attempt_directory: &attempt,
    }
    .run(
        &permit,
        &expected,
        input,
        &passages,
        runtime,
        #[cfg(test)]
        None,
    )?;

    // Conversion has released the PDF lease, font watches and all worker
    // descriptors. Never move a result after a failed scratch retirement.
    drop(original);
    scratch.retire(false)?;
    let within_budget = || release_current(ready.deadline, interrupted, current);
    let selected = || {
        within_budget()?;
        if selection
            .verified_configuration()
            .map_err(|_| Failure::custody())?
            != ready.pages.render.configuration_digest
        {
            return Err(Failure::custody());
        }
        within_budget()
    };
    selected()?;
    if !permit.current() || !staging.current() {
        return Err(Failure::custody());
    }
    let output = InstalledOutput {
        selection: &selection,
        staging: &staging.held,
        attempt: &attempt,
        verified: &ready,
    };
    let confirmed = permit
        .commit_installed(root, lookup, output, &|| {
            staging.current() && within_budget().is_ok()
        })
        .map_err(|_| Failure::custody())?;
    drop(attempt);
    finish_publication(
        staging,
        ReleaseSeal::Publication(&confirmed),
        selected,
        &within_budget,
        #[cfg(test)]
        observer,
    )?;
    Ok(ready.pages)
}

// Only the new post-commit seal can authorize this reply. The earlier seal
// was deliberately retired by the ledger write.
enum ReleaseSeal<'a> {
    Publication(&'a ParentSeal),
    #[cfg(test)]
    Directory(&'a PrivateDirectory),
}

fn finish_publication(
    staging: PrivateDirectory,
    confirmed: ReleaseSeal<'_>,
    selected: impl FnOnce() -> Result<(), Failure>,
    within_budget: &dyn Fn() -> Result<(), Failure>,
    #[cfg(test)] observer: Option<Observer<'_>>,
) -> Result<(), Failure> {
    within_budget()?;
    #[cfg(test)]
    if let Some(observer) = observer {
        observer(&staging.path, Observation::InstalledPublished);
    }
    staging.retire(true)?;
    selected()?;
    let current = match confirmed {
        ReleaseSeal::Publication(seal) => seal.current(),
        #[cfg(test)]
        ReleaseSeal::Directory(directory) => directory.current(),
    };
    if !current {
        return Err(Failure::custody());
    }
    within_budget()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn published_result_must_remain_current_through_retirement_and_final_tool_check() {
        use std::cell::Cell;

        for cut in [
            "intact",
            "removed",
            "replaced",
            "during-verification",
            "revoked",
        ] {
            let parent = tempfile::tempdir().unwrap();
            let device = parent.path().metadata().unwrap().dev();
            let staging = PrivateDirectory::create(parent.path(), device).unwrap();
            let path = staging.path.clone();
            let result = PrivateDirectory::create(parent.path(), device).unwrap();
            let observed = Cell::new(false);
            let verified = Cell::new(false);
            let replace = || {
                fs::rename(&result.path, parent.path().join("retired")).unwrap();
                DirBuilder::new().mode(0o700).create(&result.path).unwrap();
            };
            let deadline = Instant::now() + Limits::STAGE;
            let interrupted = AtomicBool::new(false);
            let answer = finish_publication(
                staging,
                ReleaseSeal::Directory(&result),
                || {
                    assert!(observed.get() && !path.try_exists().unwrap());
                    assert!(!verified.replace(true));
                    if cut == "during-verification" {
                        replace();
                    }
                    Ok(())
                },
                &|| {
                    release_current(deadline, &interrupted, &|| {
                        cut != "revoked" || !verified.get()
                    })
                },
                Some(&|directory, event| {
                    assert!(matches!(event, Observation::InstalledPublished));
                    assert_eq!(directory, path.as_path());
                    assert!(directory.is_dir() && !observed.replace(true));
                    match cut {
                        "removed" => fs::remove_dir(&result.path).unwrap(),
                        "replaced" => replace(),
                        _ => {}
                    }
                }),
            );
            assert!(verified.get());
            if cut == "intact" {
                assert!(answer.is_ok());
            } else {
                assert_eq!(answer, Err(Failure::custody()));
            }
            assert_eq!(result.path.exists(), cut != "removed");
        }
    }

    #[test]
    fn unchanged_authority_cannot_outlive_interruption_or_the_deadline() {
        let interrupt = AtomicBool::new(false);
        let deadline = Instant::now() + Limits::STAGE;
        assert!(release_current(deadline, &interrupt, &|| true).is_ok());
        assert_eq!(
            release_current(Instant::now(), &interrupt, &|| panic!("expired owner read")),
            Err(Failure::exited(EndReason::TimedOut)),
        );
        assert_eq!(
            release_current(deadline, &interrupt, &|| false),
            Err(Failure::custody())
        );
        assert_eq!(
            release_current(deadline, &interrupt, &|| {
                interrupt.store(true, Ordering::Release);
                true
            }),
            Err(Failure::exited(EndReason::Interrupted)),
        );
    }

    #[test]
    fn only_a_fresh_private_same_device_directory_can_hold_an_attempt() {
        let parent = tempfile::tempdir().unwrap();
        let device = parent.path().metadata().unwrap().dev();
        assert!(PrivateDirectory::create(parent.path(), device ^ 1).is_err());
        let scratch = PrivateDirectory::create(parent.path(), device).unwrap();
        let staging = PrivateDirectory::create(parent.path(), device).unwrap();
        assert_ne!(scratch.path, staging.path);
        assert!(scratch.current() && staging.current());
        assert_eq!(scratch.held.metadata().unwrap().mode() & 0o7777, 0o700);
        fs::create_dir(staging.path.join("attempt")).unwrap();
        // A left-behind attempt cannot count as a successful move.
        assert!(staging.retire(true).is_err());
        scratch.retire(false).unwrap();
        assert_eq!(parent.path().read_dir().unwrap().count(), 0);
    }

    #[test]
    fn retirement_never_removes_a_replacement_at_the_same_name() {
        let parent = tempfile::tempdir().unwrap();
        let device = parent.path().metadata().unwrap().dev();
        let stage = PrivateDirectory::create(parent.path(), device).unwrap();
        let name = stage.path.clone();
        fs::rename(&name, parent.path().join("moved")).unwrap();
        DirBuilder::new().mode(0o700).create(&name).unwrap();
        fs::write(name.join("other"), b"unrelated").unwrap();
        assert!(!stage.current());
        assert!(stage.retire(false).is_err());
        assert_eq!(fs::read(name.join("other")).unwrap(), b"unrelated");
    }

    #[test]
    fn a_recreated_worker_directory_cannot_be_mounted_or_released() {
        let private = tempfile::tempdir().unwrap();
        let work = Work::create(private.path(), &Uuid::new_v4().to_string()).unwrap();
        assert!(work.directory().is_ok());
        fs::rename(&work.path, private.path().join("prior")).unwrap();
        DirBuilder::new().mode(0o700).create(&work.path).unwrap();
        assert!(work.directory().is_err());
    }
}
