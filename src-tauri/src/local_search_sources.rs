use crate::vacancy_store::VacancyStore;
use listing_inbox::Inbox;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalObservation {
    pub key: String,
    pub revision: String,
    pub title: String,
    pub source: String,
    pub original_url: Option<String>,
    pub observed_at: String,
}

fn digest(value: &impl Serialize) -> Result<String, &'static str> {
    let bytes = serde_json::to_vec(value).map_err(|_| "source_unavailable")?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

pub fn matching(
    dir: &Path,
    goal_id: &str,
    terms: &str,
) -> Result<Vec<LocalObservation>, &'static str> {
    let words: Vec<_> = terms.split_whitespace().map(str::to_lowercase).collect();
    let matches = |s: &str| {
        let title = s.to_lowercase();
        words.iter().all(|word| title.contains(word))
    };
    let mut found = Vec::new();
    for saved in VacancyStore::new(dir)
        .list(goal_id)
        .map_err(|_| "source_unavailable")?
    {
        let lead = saved.lead;
        if !matches(&lead.title) {
            continue;
        }
        let source = lead.sources.first();
        let original_url = source
            .and_then(|s| s.source_url.clone())
            .or_else(|| lead.job_url.clone());
        let provider_source = source
            .and_then(|s| s.source_name.as_deref())
            .map_or_else(|| "Panta".to_string(), |s| format!("Panta · {s}"));
        // Pure read timestamps and transport failures are not changes to the listing.
        let public_sources: Vec<_> = lead
            .sources
            .iter()
            .map(|s| {
                (
                    &s.source_id,
                    &s.posting_id,
                    &s.source_url,
                    &s.availability,
                    &s.active,
                )
            })
            .collect();
        let revision = digest(&(
            &lead.title,
            &lead.employer,
            &lead.location_class,
            &lead.location_text,
            &lead.employment_type,
            &lead.active_in_index,
            &original_url,
            public_sources,
        ))?;
        found.push(LocalObservation {
            key: format!("panta:{}", lead.listing_id),
            revision,
            title: lead.title,
            source: provider_source,
            original_url,
            observed_at: saved.observed_at,
        });
    }
    for saved in Inbox::new(dir)
        .for_goal(goal_id)
        .map_err(|_| "source_unavailable")?
    {
        let item = saved.payload;
        if !matches(&item.title) {
            continue;
        }
        let source = &item.source;
        let key = digest(&(&source.kind, &source.origin, &source.listing_id))?;
        let revision = digest(&(
            &item.title,
            &item.employer,
            &item.excerpt,
            &source.original_url,
        ))?;
        found.push(LocalObservation {
            key: format!("browser:{key}"),
            revision,
            title: item.title,
            source: format!("Browser listing · {}", source.origin),
            original_url: Some(source.original_url.clone()),
            observed_at: item.observed_at,
        });
    }
    Ok(found)
}
