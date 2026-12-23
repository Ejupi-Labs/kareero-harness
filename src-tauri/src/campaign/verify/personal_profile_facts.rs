#[cfg(test)]
mod tests {
    use super::*;
    use crate::{profile_fact_store::ProfileFactStore, profile_facts::ConfirmationInput};
    use std::{cell::Cell, fs};
    use uuid::Uuid;

    fn workspace() -> (tempfile::TempDir, PathBuf, File) {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("profile");
        fs::create_dir(&profile).unwrap();
        for path in [temp.path(), &profile] {
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let directory = File::open(&profile).unwrap();
        (temp, profile, directory)
    }

    fn contribution() -> ConfirmationInput {
        ConfirmationInput {
            request_id: Uuid::new_v4().to_string(),
            fact_id: None,
            expected_revision: None,
            kind: "project".into(),
            contribution: "Validated embedded software for four years.".into(),
            source: "Project review".into(),
        }
    }

    #[test]
    fn unavailable_profile_is_not_an_empty_choice_and_never_initialized() {
        let (_temp, path, original) = workspace();
        let result = read(
            &path,
            &original,
            || Ok(()),
            |_, _, _| -> Result<()> { panic!("a missing store reached personal selection") },
        );
        assert!(result.is_err());
        assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
    }

    #[test]
    fn choices_match_the_current_profile_and_expire_after_an_edit() {
        let (_temp, path, original) = workspace();
        let store = ProfileFactStore::new(&path);
        store.confirm(contribution()).unwrap();
        store.confirm(contribution()).unwrap();
        let profile = store.list().unwrap();
        assert_eq!(profile.len(), 2);
        let before = fs::read(path.join(FILE)).unwrap();
        let continuity = read(
            &path,
            &original,
            || Ok(()),
            |choices, check, continuity| {
                assert_eq!(choices, profile);
                assert_ne!(choices[0].id, choices[1].id);
                check()?;
                Ok(continuity)
            },
        )
        .unwrap();
        assert_eq!(before, fs::read(path.join(FILE)).unwrap());
        assert!(continuity.current());
        assert_eq!(store.list().unwrap(), profile);
        assert!(
            continuity.current(),
            "rereading an unchanged profile lost the offered choices"
        );
        store
            .confirm(ConfirmationInput {
                fact_id: Some(profile[0].id.clone()),
                expected_revision: Some(profile[0].revision.clone()),
                contribution: "Validated embedded software for five years.".into(),
                ..contribution()
            })
            .unwrap();
        assert!(!continuity.current());
        let next = read(
            &path,
            &original,
            || Ok(()),
            |facts, _, _| Ok(facts.to_vec()),
        )
        .unwrap();
        assert_eq!(next, store.list().unwrap());
        assert_ne!(next, profile);
    }

    #[test]
    fn losing_the_original_or_the_entry_withholds_selected_evidence() {
        let (_temp, path, original) = workspace();
        ProfileFactStore::new(&path)
            .confirm(contribution())
            .unwrap();
        let active = Cell::new(true);
        assert!(
            read(
                &path,
                &original,
                || active.get().then_some(()).ok_or(Unavailable),
                |_, check, _| {
                    active.set(false);
                    assert!(check().is_err());
                    Ok(())
                }
            )
            .is_err()
        );

        let saved = path.join(FILE);
        let parked = path.join("original");
        let monitor = read(&path, &original, || Ok(()), |_, _, live| Ok(live)).unwrap();
        fs::rename(&saved, &parked).unwrap();
        fs::copy(&parked, &saved).unwrap();
        fs::rename(&parked, &saved).unwrap();
        assert!(!monitor.current());
    }

    #[test]
    fn a_rewritten_contribution_with_an_unchanged_receipt_is_not_evidence() {
        let (_temp, path, original) = workspace();
        ProfileFactStore::new(&path)
            .confirm(contribution())
            .unwrap();
        rusqlite::Connection::open(path.join(FILE))
            .unwrap()
            .execute(
                "UPDATE profile_facts SET contribution='A different project'",
                [],
            )
            .unwrap();
        let result = read(
            &path,
            &original,
            || Ok(()),
            |_, _, _| -> Result<()> { panic!("a corrupted profile reached selection") },
        );
        assert!(result.is_err());
    }
}
