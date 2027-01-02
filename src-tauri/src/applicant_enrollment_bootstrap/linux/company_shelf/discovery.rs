//! Keep the original company store current through the decision and Campaign read.
use super::{follow::DiscoveryCompany, *};
use sha2::{Digest, Sha256};
use std::os::unix::fs::MetadataExt;

pub(crate) struct DiscoveryCompanies {
    pub(crate) rows: Vec<DiscoveryCompany>,
    pub(crate) binding: [u8; 32],
}

pub(crate) fn with_discovery_companies<T>(
    root: &CompanyWritingRoot<'_>,
    goal: Uuid,
    owner_current: &dyn Fn() -> Result<(), Unavailable>,
    visit: impl FnOnce(DiscoveryCompanies, &dyn Fn() -> bool) -> Result<T, Unavailable>,
) -> Result<T, Unavailable> {
    if goal.is_nil() {
        return Err(Unavailable);
    }
    let owner_current = || {
        owner_current()?;
        root.review_continuity
            .current()
            .then_some(())
            .ok_or(Unavailable)
    };
    owner_current()?;
    let mut stamp = Sha256::new().chain_update(b"original employer discovery company shelf v1\0");
    match &root.attestation {
        ShelfAttestation::Unavailable => Err(Unavailable),
        ShelfAttestation::Unextended | ShelfAttestation::NeverUsed { .. } => {
            let (_, continuity) = PendingCompanyRead::read_original(root, goal, &owner_current)
                .map_err(|_| Unavailable)?;
            let names =
                NamespaceContinuity::observe_all(root.directory).map_err(|_| Unavailable)?;
            let held_current =
                || owner_current().is_ok() && continuity.current() && names.current();
            let current = || {
                only_abandoned_company_namespaces(root.directory, &root.attestation)
                    .is_ok_and(|unused| unused)
                    && held_current()
            };
            if !current() {
                return Err(Unavailable);
            }
            if let ShelfAttestation::NeverUsed {
                namespace,
                migration_operation,
                migration_intent,
                ..
            } = &root.attestation
            {
                stamp.update(b"never used");
                stamp.update(namespace.as_bytes());
                stamp.update(migration_operation.as_bytes());
                stamp.update(migration_intent);
            } else {
                stamp.update(b"unextended");
            }
            let answer = visit(
                DiscoveryCompanies {
                    rows: Vec::new(),
                    binding: stamp.finalize().into(),
                },
                &held_current,
            )?;
            current().then_some(answer).ok_or(Unavailable)
        }
        ShelfAttestation::Ready(ready) => {
            let original =
                CompanyPair::open(root, ready, &owner_current).map_err(|_| Unavailable)?;
            let changes = |file: &File| -> Result<[i64; 4], Unavailable> {
                let metadata = file.metadata().map_err(|_| Unavailable)?;
                // Include changes whose eventual observation can look identical,
                // such as a failed Check followed by a fresh confirmation.
                Ok([
                    metadata.mtime(),
                    metadata.mtime_nsec(),
                    metadata.ctime(),
                    metadata.ctime_nsec(),
                ])
            };
            let main = changes(&original.main)?;
            let journal = changes(&original.journal)?;
            let (rows, openings) = read_prepared_pair(
                original.prepared().map_err(|_| Unavailable)?,
                &original,
                |rows| {
                    Ok((
                        follow::read_discovery_companies(rows, ready, goal)?,
                        stores_openings(rows)?,
                    ))
                },
            )?;
            let held_current = || {
                owner_current().is_ok()
                    && original.continuity.current()
                    && changes(&original.main).is_ok_and(|actual| actual == main)
                    && changes(&original.journal).is_ok_and(|actual| actual == journal)
            };
            let current = || original.current() && held_current();
            if !current() {
                return Err(Unavailable);
            }
            stamp.update(b"ready");
            stamp.update(ready.scope);
            stamp.update([u8::from(openings)]);
            for value in main.into_iter().chain(journal) {
                stamp.update(value.to_be_bytes());
            }
            for row in &rows {
                stamp.update(row.binding());
            }
            let answer = visit(
                DiscoveryCompanies {
                    rows,
                    binding: stamp.finalize().into(),
                },
                &held_current,
            )?;
            current().then_some(answer).ok_or(Unavailable)
        }
    }
}
