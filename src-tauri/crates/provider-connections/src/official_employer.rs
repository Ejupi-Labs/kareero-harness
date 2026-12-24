//! Match two already authorized reads. No network access or contact authority.
use crate::{
    company_source::{CompanyJob, CompanyObservation, checked_url},
    greenhouse::{PostingObservation, ReportedPage, canonical_job},
};

#[cfg(test)]
mod tests;

/// The page and the API identified one opening in these exact observations.
/// A native owner still has to re-establish its current company and publication.
pub struct EmployerOpening<'a> {
    company: &'a CompanyObservation,
    posting: &'a PostingObservation,
}

impl EmployerOpening<'_> {
    pub fn company_body_digest(&self) -> &[u8; 32] {
        &self.company.source_body_digest
    }

    pub fn posting_response_digest(&self) -> &str {
        &self.posting.response_sha256
    }

    pub fn observed_at(&self) -> i64 {
        self.company.observed_at
    }

    pub fn employer_page(&self) -> &str {
        &self.company.final_url
    }

    pub fn posting_source(&self) -> &str {
        &self.posting.source_url
    }
}

/// A narrower spelling than the set of pages one may explicitly choose to read.
/// Require the literal public address. Never accept a URL obtained by resolving
/// an alias or stripping a query, fragment, escape or explicit port.
pub(crate) fn canonical_page(input: &str) -> bool {
    checked_url(input).is_some_and(|url| {
        url.as_str() == input
            && url.query().is_none()
            && url.fragment().is_none()
            && !url.path().contains("//")
            && url.path().bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~')
            })
    })
}

/// Neither a board tenant nor a matching display name supplies employer identity.
/// The publisher names this exact job and the API points back to its specific page.
pub fn identify<'a>(
    company: &'a CompanyObservation,
    job: &CompanyJob,
    posting: &'a PostingObservation,
    page: &ReportedPage,
) -> Option<EmployerOpening<'a>> {
    if !job.matches(company)
        || !page.matches(posting)
        || company.source_url != company.final_url
        || !canonical_page(&company.final_url)
        || !canonical_job(&posting.source_url)
        || job.board_url() != posting.source_url
        || posting.reported_posting_url.as_deref() != Some(company.final_url.as_str())
        || job.title() != posting.title
        || company.publisher != company.source_proof.name
        || posting.company_name.as_deref() != Some(company.publisher.as_str())
    {
        return None;
    }
    Some(EmployerOpening { company, posting })
}
