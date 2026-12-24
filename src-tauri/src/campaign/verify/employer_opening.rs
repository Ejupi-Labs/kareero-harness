//! A positive reverse page belongs to one admitted and settled Campaign receipt.
use super::*;
use provider_connections::greenhouse::{canonical_company_page, canonical_job};
use serde_json::value::to_raw_value;

const VERSION: u8 = 1;
const MAX_COMPANY_URL: usize = 2048;

#[derive(Clone, Copy, Serialize)]
pub(super) struct ProducerSlot {
    pub(super) campaign: Uuid,
    pub(super) operation: Uuid,
    pub(super) revision: i64,
    pub(super) position: usize,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReversePage {
    version: u8,
    company_url: String,
    settlement_digest: String,
}

/// This request-independent readback is evidence of only the Campaign direction.
#[cfg(any(test, target_os = "linux"))]
pub(super) struct CheckedReversePage(String);

#[cfg(any(test, target_os = "linux"))]
impl CheckedReversePage {
    #[allow(
        dead_code,
        reason = "The later protected employer join consumes this native fact"
    )]
    pub(super) fn company_url(&self) -> &str {
        &self.0
    }
}

impl ReversePage {
    fn new(
        slot: ProducerSlot,
        producer: &PublicationProducer,
        receipt: &Receipt,
        company_url: &str,
    ) -> Result<Option<Self>> {
        let Some(observation) = receipt.complete_greenhouse_observation() else {
            return Ok(None);
        };
        if company_url.len() > MAX_COMPANY_URL
            || !canonical_company_page(company_url)
            || !canonical_job(&receipt.source_url)
            || !producer.matches_receipt(
                slot.campaign,
                slot.operation,
                receipt,
                ProducerRoute::Greenhouse,
            )?
            || !greenhouse_approval_matches(&receipt.source_url, &receipt.approval)?
        {
            return Ok(None);
        }
        let settlement_digest = digest(&(
            "campaign-reported-employer-page-v1",
            slot,
            &producer.admission_digest,
            company_url,
            observation,
        ))?;
        Ok(Some(Self {
            version: VERSION,
            company_url: company_url.to_owned(),
            settlement_digest,
        }))
    }
}

pub(super) fn settle(
    tx: &Transaction<'_>,
    slot: ProducerSlot,
    mut producer: PublicationProducer,
    receipt: &Receipt,
    company_url: &str,
) -> Result<()> {
    if producer.employer_opening.is_some() {
        return Err(Error::StoreUnavailable);
    }
    let before = wire(&producer)?;
    let fact =
        ReversePage::new(slot, &producer, receipt, company_url)?.ok_or(Error::StoreUnavailable)?;
    producer.employer_opening = Some(to_raw_value(&fact).map_err(|_| Error::StoreUnavailable)?);
    let after = wire(&producer)?;
    if after.len() as i64 > MAX_PRODUCER_BYTES
        || tx
            .execute(
                "UPDATE requests SET receipt=?4 WHERE id=?1 AND digest=?2 AND receipt=?3",
                params![
                    producer_key(slot.operation, slot.position),
                    producer.admission_digest,
                    before,
                    after,
                ],
            )
            .map_err(database_error)?
            != 1
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(())
}

#[cfg(any(test, target_os = "linux"))]
pub(super) fn checked(
    slot: ProducerSlot,
    producer: &PublicationProducer,
    receipt: &Receipt,
) -> Option<CheckedReversePage> {
    let saved: ReversePage = stored(producer.employer_opening.as_ref()?.get()).ok()?;
    let expected = ReversePage::new(slot, producer, receipt, &saved.company_url).ok()??;
    (saved.version == VERSION && saved.settlement_digest == expected.settlement_digest)
        .then_some(CheckedReversePage(saved.company_url))
}
