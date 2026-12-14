#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ExclusionAccess {
    Unavailable,
    EmployerIdentityUnconfirmed,
    AuthorityConfirmed,
}

impl ExclusionAccess {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Unavailable => "unavailable",
            Self::EmployerIdentityUnconfirmed => "employer_identity_unconfirmed",
            Self::AuthorityConfirmed => "authority_confirmed",
        }
    }
}

/// Project availability while the native owner holds its exact enrolled
/// applicant, original profile and current saved-goal entry. The employer
/// owner resolves against that same borrowed entry. It returns an error
/// when unavailable and None when the inspected identity is unresolved.
/// This status does not authorize a protected action.
pub(crate) fn check_access<'entry, Held, Verified>(
    entry: Option<&'entry Held>,
    resolve_employer: impl FnOnce(&'entry Held) -> Result<Option<Verified>, ()>,
    check_current: impl FnOnce(&'entry Held) -> bool,
) -> ExclusionAccess {
    let Some(held) = entry else {
        return ExclusionAccess::Unavailable;
    };
    let Ok(employer) = resolve_employer(held) else {
        return ExclusionAccess::Unavailable;
    };
    if !check_current(held) {
        return ExclusionAccess::Unavailable;
    }

    if employer.is_some() {
        ExclusionAccess::AuthorityConfirmed
    } else {
        ExclusionAccess::EmployerIdentityUnconfirmed
    }
}

#[cfg(test)]
mod tests;
