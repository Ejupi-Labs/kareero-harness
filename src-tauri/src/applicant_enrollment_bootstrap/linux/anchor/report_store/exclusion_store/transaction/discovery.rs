//! Read the current original decision policy without granting a decision action.
use super::*;
use prepared::PolicyLedger;
pub(crate) use prepared::{ApplicationDecision, ApplicationStamp, ProposalEmployer};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub(crate) struct DiscoveryPolicy {
    pub(crate) binding: [u8; 32],
    pub(crate) excluded: BTreeSet<Uuid>,
}

/// A synchronous comparison over one qualified passive history. Construction
/// stays in this reader, which independently proves settlement or unused custody.
pub(crate) struct ApplicationPolicy<'a> {
    account: &'a Account,
    history: Option<PolicyLedger<'a>>,
    current: &'a dyn Fn() -> bool,
}

impl ApplicationPolicy<'_> {
    /// The delivery owner admits a genuinely new exact approval before asking
    /// for a stamp. This comparison alone conveys no authority to send.
    pub(crate) fn stamp(
        &self,
        employer: ProposalEmployer,
        application: Uuid,
        mandate: Uuid,
    ) -> Result<ApplicationStamp, Unconfirmed> {
        prepared::stamp_application(self, employer, application, mandate).map_err(|_| Unconfirmed)
    }

    pub(crate) fn check(
        &self,
        employer: ProposalEmployer,
        application: Uuid,
        mandate: Uuid,
        stamp: Option<&ApplicationStamp>,
    ) -> ApplicationDecision {
        prepared::check_application(self, employer, application, mandate, stamp)
    }

    pub(crate) fn evidence(&self) -> Option<(Account, Option<PolicyLedger<'_>>)> {
        (self.current)().then_some((*self.account, self.history))
    }
}

pub(crate) fn with_discovery_policy<T>(
    owner: &HeldWritingOwner<'_>,
    entry: Entry,
    live: &dyn Fn() -> bool,
    employers: impl IntoIterator<Item = Uuid>,
    visit: impl FnOnce(
        DiscoveryPolicy,
        &ApplicationPolicy<'_>,
        &dyn Fn() -> bool,
    ) -> Result<T, Unconfirmed>,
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
        let history = match (snapshot.as_ref(), held.requests) {
            (None, None) if account.availability == StoreAvailability::Fresh => {
                digest.update(b"unused");
                None
            }
            (Some((_, ledger, Recovery::Settled)), Some(requests))
                if account.availability == StoreAvailability::Established
                    && ledger.history().head.operations > 0 =>
            {
                let history = ledger.policy().ok_or(Unconfirmed)?;
                let revision = history.revision().map_err(|_| Unconfirmed)?;
                digest.update(b"established");
                digest.update(revision.to_be_bytes());
                digest.update(ledger.history().head.digest);
                digest.update(requests.discovery_binding());
                for company in employers {
                    if history
                        .excludes(account, company)
                        .map_err(|_| Unconfirmed)?
                    {
                        excluded.insert(company);
                    }
                }
                Some(history)
            }
            _ => return Err(Unconfirmed),
        };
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
            &ApplicationPolicy {
                account: &account,
                history,
                current: &current,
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
