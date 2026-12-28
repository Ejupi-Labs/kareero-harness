//! Required occurrences and the authority behind their selection.
use super::contract::{ReviewKey, Reviewer};
use serde::Serialize;
use std::ops::Range;

#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize)]
pub enum Role {
    ApprovedName,
    ApprovedContact,
    EssentialSection(String),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub enum ApprovedSpan {
    Occurrences(Range<usize>),
    #[cfg(test)]
    Omitted {
        approved_passage: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RoleMapping {
    pub role: Role,
    pub span: ApprovedSpan,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub enum RoleAuthority {
    #[cfg(test)]
    IdentifiedSource,
    ExplicitConfirmation(Reviewer),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RoleEvidence {
    pub review: ReviewKey,
    /// The bound source or explicit confirmation vouches for the complete required set.
    pub authority: RoleAuthority,
    pub roles: Vec<RoleMapping>,
}
