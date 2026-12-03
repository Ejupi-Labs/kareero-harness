use crate::{
    goal_store::GoalStore,
    goals::{ErrorCode, Goal, validate_id},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::Mutex,
};

pub type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LocalModel {
    pub port: u16,
    pub name: String,
    pub identity: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub field: Field,
    pub text: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Title,
    Aim,
}
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub goal_id: String,
    pub review_id: String,
    pub model: LocalModel,
    pub fields: Vec<Evidence>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Phrase {
    pub field: Field,
    pub quote: String,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub goal_id: String,
    pub review_id: String,
    pub terms: String,
    pub phrases: Vec<Phrase>,
}

pub fn goal(dir: &Path, id: &str) -> Result<Goal> {
    GoalStore::new(dir)
        .get_existing_goal(id)
        .map_err(|e| match e.code {
            ErrorCode::GoalNotFound | ErrorCode::Validation => "goal_not_found",
            _ => "store_unavailable",
        })
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Preference {
    version: u8,
    goal_id: String,
    model: LocalModel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    selection_generation: Option<String>,
}

fn preference_path(dir: &Path, id: &str) -> Result<std::path::PathBuf> {
    validate_id(id).map_err(|_| "goal_not_found")?;
    Ok(dir.join(format!("model-choice-{id}.json")))
}
pub fn preference(dir: &Path, id: &str) -> Result<Option<LocalModel>> {
    Ok(preference_selection(dir, id)?.map(|(model, _)| model))
}

pub(crate) fn preference_selection(dir: &Path, id: &str) -> Result<Option<(LocalModel, String)>> {
    let path = preference_path(dir, id)?;
    let file_meta = match fs::symlink_metadata(&path) {
        Ok(value) if value.is_file() && value.len() <= 4096 => value,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        _ => return Err("store_unavailable"),
    };
    let mut bytes = Vec::with_capacity(file_meta.len() as usize);
    fs::File::open(path)
        .map_err(|_| "store_unavailable")?
        .take(4097)
        .read_to_end(&mut bytes)
        .map_err(|_| "store_unavailable")?;
    let value: Preference = serde_json::from_slice(&bytes).map_err(|_| "store_unavailable")?;
    if bytes.len() > 4096
        || value.goal_id != id
        || value.model.port == 0
        || value.model.name.is_empty()
        || value.model.name.len() > 256
        || value.model.identity.len() != 64
    {
        return Err("store_unavailable");
    }
    let generation = match (value.version, value.selection_generation) {
        (1, None) => format!("local:legacy:{}:{}", value.model.port, value.model.identity),
        (2, Some(id)) if validate_id(&id).is_ok() => format!("local:{id}"),
        _ => return Err("store_unavailable"),
    };
    Ok(Some((value.model, generation)))
}
pub fn store_choice(dir: &Path, id: &str, model: LocalModel) -> Result<()> {
    goal(dir, id)?;
    let _ = preference(dir, id)?;
    let path = preference_path(dir, id)?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| "store_unavailable")?;
    let pref = Preference {
        version: 2,
        goal_id: id.into(),
        model,
        selection_generation: Some(uuid::Uuid::new_v4().to_string()),
    };
    serde_json::to_writer(&mut file, &pref).map_err(|_| "store_unavailable")?;
    file.flush()
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| "store_unavailable")?;
    file.persist(path).map_err(|_| "store_unavailable")?;
    #[cfg(unix)]
    fs::File::open(dir)
        .and_then(|d| d.sync_all())
        .map_err(|_| "store_unavailable")?;
    Ok(())
}
fn fields(goal: Goal, include_aim: bool) -> Vec<Evidence> {
    let mut fields = vec![Evidence {
        field: Field::Title,
        text: goal.title,
    }];
    if include_aim && let Some(text) = goal.aim {
        fields.push(Evidence {
            field: Field::Aim,
            text,
        });
    }
    fields
}

#[derive(Default)]
pub struct ModelReviews(Mutex<Option<Review>>);
impl ModelReviews {
    pub fn prepare(&self, dir: &Path, id: &str, include_aim: bool) -> Result<Review> {
        let fields = fields(goal(dir, id)?, include_aim);
        let model = preference(dir, id)?.ok_or("model_not_selected")?;
        let review = Review {
            goal_id: id.into(),
            review_id: uuid::Uuid::new_v4().to_string(),
            model,
            fields,
        };
        *self.0.lock().map_err(|_| "unavailable")? = Some(review.clone());
        Ok(review)
    }
    pub fn take(&self, goal_id: &str, review_id: &str) -> Result<Review> {
        let mut current = self.0.lock().map_err(|_| "unavailable")?;
        if current
            .as_ref()
            .is_some_and(|r| r.goal_id == goal_id && r.review_id == review_id)
        {
            return current.take().ok_or("stale_review");
        }
        Err("stale_review")
    }
}
pub fn verify_review(dir: &Path, review: &Review) -> Result<()> {
    let goal = goal(dir, &review.goal_id)?;
    let include = review.fields.iter().any(|e| e.field == Field::Aim);
    if fields(goal, include) != review.fields
        || preference(dir, &review.goal_id)?.as_ref() != Some(&review.model)
    {
        return Err("stale_review");
    }
    Ok(())
}
pub fn grounded(review: &Review, phrases: Vec<Phrase>) -> Result<Proposal> {
    if !(1..=4).contains(&phrases.len()) {
        return Err("unusable_output");
    }
    for (i, p) in phrases.iter().enumerate() {
        let q = &p.quote;
        let independent = |c: char| !c.is_alphanumeric() && c != '_';
        let cited = review
            .fields
            .iter()
            .filter(|e| e.field == p.field)
            .any(|e| {
                e.text.match_indices(q).any(|(pos, _)| {
                    e.text[..pos].chars().next_back().is_none_or(independent)
                        && e.text[pos + q.len()..]
                            .chars()
                            .next()
                            .is_none_or(independent)
                })
            });
        if q.is_empty()
            || q.len() > 200
            || q.trim() != q
            || !q.chars().any(char::is_alphabetic)
            || !q
                .chars()
                .all(|c| c.is_alphanumeric() || " +#-'’".contains(c))
            || phrases[..i]
                .iter()
                .any(|other| other.quote.to_lowercase() == q.to_lowercase())
            || !cited
        {
            return Err("unusable_output");
        }
    }
    let terms = phrases
        .iter()
        .map(|p| p.quote.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    if terms.len() > 200 || terms.split_whitespace().count() > 12 {
        return Err("unusable_output");
    }
    Ok(Proposal {
        goal_id: review.goal_id.clone(),
        review_id: review.review_id.clone(),
        terms,
        phrases,
    })
}
