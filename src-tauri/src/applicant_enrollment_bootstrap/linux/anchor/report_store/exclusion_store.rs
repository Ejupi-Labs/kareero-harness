//! Separate object types keep a prepared exclusion pair out of the report API.
//! The caller lends a current account and goal for a single synchronous use.
use super::*;

mod requests;
pub(crate) mod transaction;
pub(crate) use requests::Requests;

pub(crate) fn issue_unused(
    config: &Path,
    profile: &Path,
    setup: &FreshWritingSetup,
) -> Result<(), Unconfirmed> {
    issue_for(&EXCLUSIONS, config, profile, setup)
}

pub(crate) struct Pair<'a>(ReportPair<'a>);

impl Pair<'_> {
    pub(crate) fn read(&self) -> PreparedPair<'_> {
        self.0.read()
    }
    pub(crate) fn write(&self) -> Result<PreparedPair<'_>, Unconfirmed> {
        self.0.write()
    }
}

pub(crate) struct Custody<'a> {
    inner: &'a ReportCustody<'a>,
    identity: ExclusionIdentity,
    first: bool,
}

impl<'a> Custody<'a> {
    fn new(inner: &'a ReportCustody<'a>, first: bool) -> Result<Self, Unconfirmed> {
        let identity = inner.record.identity.exclusions.ok_or(Unconfirmed)?;
        if !inner.current() {
            return Err(Unconfirmed);
        }
        Ok(Self {
            inner,
            identity,
            first,
        })
    }

    pub(crate) fn identity(&self) -> ExclusionIdentity {
        self.identity
    }

    pub(crate) fn current(&self) -> bool {
        self.inner.current()
    }

    pub(crate) fn open_requests(&self) -> Result<Requests<'_>, Unconfirmed> {
        Requests::open(self.inner, self.identity, self.first)
    }
}

impl PreparedPairCustody for Custody<'_> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        self.inner.originals_current(at)
    }
    fn admit_content_writes(&self) -> bool {
        self.inner.admit_content_writes()
    }
}

pub(crate) fn with_existing<T>(
    owner: &HeldWritingOwner<'_>,
    live: &dyn Fn() -> bool,
    visit: impl FnOnce(Option<Pair<'_>>, &Custody<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    with_store(owner, &EXCLUSIONS, live, |pair, guard| {
        visit(pair.map(Pair), &Custody::new(guard, false)?)
    })
}

pub(crate) fn prepare_first_then<T>(
    owner: &HeldWritingOwner<'_>,
    live: &dyn Fn() -> bool,
    visit: impl FnOnce(Pair<'_>, &Custody<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    prepare_store(owner, &EXCLUSIONS, live, |pair, guard| {
        visit(Pair(pair), &Custody::new(guard, true)?)
    })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod transaction_tests;
