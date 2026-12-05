//! Consent-bound discovery and source evidence for the Swiss vacancy index.
pub const INDEX_NAME: &str = "Panta";
mod error_diagnostic;
pub use error_diagnostic::{
    BodyState as ErrorBodyState, ErrorCode as ProviderErrorCode, ErrorDiagnostic, ErrorParameter,
};
mod access;
mod budget;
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
