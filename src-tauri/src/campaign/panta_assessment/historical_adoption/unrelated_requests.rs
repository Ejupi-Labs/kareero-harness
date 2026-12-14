//! Positive classifications for existing requests that cannot be Panta adoption episodes.
use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct CheckedCampaignReviews {
    reviews: BTreeMap<(Uuid, i64), Vec<(String, Plan)>>,
    authorized: BTreeMap<(Uuid, i64), Plan>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CampaignPlanReview {
    version: u8,
    status: String,
    campaign_id: Uuid,
    revision: i64,
    review_digest: String,
    plan: Plan,
    effective_search_budget: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CampaignPlanAuthorization {
    version: u8,
    status: String,
    campaign_id: Uuid,
    revision: i64,
    #[serde(rename = "nextDue")]
    _next_due: i64,
}

impl CheckedCampaignReviews {
    pub(super) fn prove_unrelated(
        &mut self,
        tx: &Transaction<'_>,
        id: Uuid,
        hash: &str,
        raw: &str,
        value: &Value,
    ) -> Result<bool> {
        let kind = value["kind"].as_str().unwrap_or_default();
        let typed = match kind {
            REVIEW => read_review(tx, id).map(|_| true),
            ADOPTION_REVIEW => read_adoption_review(tx, id).map(|_| true),
            ASSESSMENT => {
                let saved: AssessmentReceipt = stored(raw)?;
                load(tx, saved.assessment.binding.goal_id, id).map(|_| true)
            }
            "" if value.get("kind").is_none() => match value["status"].as_str() {
                Some("control_updated") => {
                    worker::prove_historical_control(id, hash, raw, &self.authorized)
                }
                _ => self.prove_campaign_plan(hash, raw, value),
            },
            _ => Ok(false),
        }?;
        Ok(typed
            || advance::prove_historical_request(tx, id, hash, kind, raw, &self.authorized)?
            || retained_browser::prove_historical_request(tx, id, hash, kind, &self.authorized)?
            || verify::application_channel::prove_historical_request(
                tx,
                id,
                hash,
                kind,
                &self.authorized,
            )?
            || local_context::verify_historical_request(tx, id, hash, kind, raw)?
            || panta_intake::verify_historical_request(tx, id, kind, raw)?
            || panta_official::verify_historical_request(tx, id, kind, raw)?
            || matching::verify_historical_assessment(tx, id, hash, kind, raw)?
            || matching::retained::verify_historical_request(tx, id, hash, kind)?
            || matching::retained::adoption::verify_historical_review(tx, id, hash, kind)?
            || matching::retained::adoption::verify_campaign_adoption(tx, id, hash, value)?)
    }

    fn prove_campaign_plan(&mut self, hash: &str, raw: &str, value: &Value) -> Result<bool> {
        match value["status"].as_str() {
            Some("review") => {
                let review: CampaignPlanReview = stored(raw)?;
                ids(review.version, &[review.campaign_id, review.plan.goal_id])?;
                let expected =
                    digest(&("review", review.campaign_id, review.revision, &review.plan))?;
                if hash != expected
                    || review.review_digest != expected
                    || review.status != "review"
                    || review.revision < 0
                    || review.effective_search_budget
                        != json!(review.plan.effective_search_budget())
                {
                    return Err(Error::StoreUnavailable);
                }
                self.reviews
                    .entry((review.campaign_id, review.revision))
                    .or_default()
                    .push((review.review_digest, review.plan));
                Ok(true)
            }
            Some("authorized") => {
                let saved: CampaignPlanAuthorization = stored(raw)?;
                ids(saved.version, &[saved.campaign_id])?;
                if saved.status != "authorized" || saved.revision < 1 {
                    return Err(Error::StoreUnavailable);
                }
                let expected_revision = saved.revision - 1;
                let Some(reviews) = self.reviews.get(&(saved.campaign_id, expected_revision))
                else {
                    return Ok(false);
                };
                for (review, plan) in reviews {
                    let input = ("authorize", saved.campaign_id, expected_revision, review);
                    if hash == digest(&input)? || hash == digest(&(input, plan.goal_id))? {
                        let key = (saved.campaign_id, saved.revision);
                        if self
                            .authorized
                            .get(&key)
                            .is_some_and(|earlier| earlier != plan)
                        {
                            return Err(Error::StoreUnavailable);
                        }
                        self.authorized.insert(key, plan.clone());
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }
}
