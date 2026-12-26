//! Consent-bound discovery and source evidence for the Swiss vacancy index.
pub const INDEX_NAME: &str = "Panta";
mod error_diagnostic;
pub use error_diagnostic::{
    BodyState as ErrorBodyState, ErrorCode as ProviderErrorCode, ErrorDiagnostic, ErrorParameter,
};
mod access;
mod budget;
mod budget_file;
mod retained_search;
pub use retained_search::{
    ChargedSearchStart, CollectionSelection, CurrentRetainedGoal, RetainedSearchHeader,
    RetainedSearches, RetainedShelfOrigin, ReviewedSearchStart, validate_collection_lengths,
};
#[cfg(target_os = "linux")]
pub use retained_search::{
    FirstSend, HandoffDecision, RetainedDispatchStatus, RetainedEligibility, RetainedEntryStamp,
    RetainedFirstFailure, RetainedFirstOutcome, RetainedFirstResult, RetainedFirstWait,
    RetainedFirstWitness, RetainedForgetReview, RetainedForgetStatus, RetainedNextCandidate,
};
/// Database definitions for constructing an offline, synthetic past collection in a fixture.
/// This exposes no writer or admission to a compiled application.
#[cfg(feature = "fixture-responses")]
pub fn fixture_budget_schemas() -> [&'static str; 2] {
    [budget::SCHEMA, retained_search::RETAINED_SCHEMA]
}
mod evidence;
mod request;
mod response;
mod transport;

pub use access::{
    AccessError, AttemptKind, OperationKind, PageRead, PantaAccess, ReadData, ReadFailure,
    ReadOperation, ReadPreview, ReadReceipt,
};
pub use evidence::{
    Availability, CantonEvidence, CountryEvidence, JobDetail, JobLead, LocationClass,
    PostingEvidence, SourceLink, UnresolvedReason,
};
pub use request::{BriefError, ReviewedBrief, SwissLocation};
pub use response::{
    PageDisposition, ProviderFailure, Response, RetryDelay, SearchPage, UnresolvedLead,
};
