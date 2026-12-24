//! Read the current original decision policy without granting a decision action.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub(crate) struct DiscoveryPolicy {
    pub(crate) binding: [u8; 32],
    pub(crate) excluded: BTreeSet<Uuid>,
}

pub(crate) fn with_discovery_policy<T>(
    owner: &HeldWritingOwner<'_>,
    entry: Entry,
    live: &dyn Fn() -> bool,
    employers: impl IntoIterator<Item = Uuid>,
    visit: impl FnOnce(DiscoveryPolicy, &dyn Fn() -> bool) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    if !matches!(owner.access, WritingAccess::Read) {
        return Err(Unconfirmed);
    }
    with_policy_history(owner, entry, live, |snapshot, held| {
        let account = held.current().ok_or(Unconfirmed)?;
        let mut digest = Sha256::new()
            .chain_update(b"original employer discovery policy v1\0")
            .chain_update(account.workspace.as_bytes())
            .chain_update(account.lineage.as_bytes());
        let mut excluded = BTreeSet::new();
        match (snapshot, held.requests) {
            (None, None) if account.availability == StoreAvailability::Fresh => {
                digest.update(b"unused");
            }
            (Some((_, history, Recovery::Settled)), Some(requests))
                if account.availability == StoreAvailability::Established
                    && history.head.operations > 0 =>
            {
                let revision = history.discovery_revision().map_err(|_| Unconfirmed)?;
                digest.update(b"established");
                digest.update(revision.to_be_bytes());
                digest.update(history.head.digest);
                digest.update(requests.discovery_binding());
                for company in employers {
                    if history
                        .discovery_excludes(account, company)
                        .map_err(|_| Unconfirmed)?
                    {
                        excluded.insert(company);
                    }
                }
            }
            _ => return Err(Unconfirmed),
        }
        let current = || {
            held.custody.inner.discovery_current()
                && held.requests.is_none_or(Requests::discovery_current)
        };
        if !current() {
            return Err(Unconfirmed);
        }
        let result = visit(
            DiscoveryPolicy {
                binding: digest.finalize().into(),
                excluded,
            },
            &current,
        )?;
        if !current() {
            return Err(Unconfirmed);
        }
        held.current()
            .filter(|current| *current == account)
            .ok_or(Unconfirmed)?;
        Ok(result)
    })
}
