//! Deliberate desktop handoff from one saved search result set.
use super::*;
use serde::de::{Error as _, MapAccess, Visitor, value::MapAccessDeserializer};

fn id<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Uuid, D::Error> {
    let raw = String::deserialize(d)?;
    let value = Uuid::parse_str(&raw).map_err(D::Error::custom)?;
    if !activity::canonical_id(value) || value.to_string() != raw {
        return Err(D::Error::custom("invalid recorded candidate identity"));
    }
    Ok(value)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Wire {
    version: u8,
    #[serde(deserialize_with = "id")]
    campaign_id: Uuid,
    expected_revision: i64,
    #[serde(deserialize_with = "id")]
    operation_id: Uuid,
    record_key: String,
    step: String,
    #[serde(default, deserialize_with = "present_digest")]
    review_digest: Option<String>,
}

// Absence is allowed on reads. An explicitly supplied null is never valid.
fn present_digest<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

pub(crate) struct Request {
    scope: Occurrence,
    key: String,
    review: bool,
    approval: Option<String>,
}

// Serde can also decode tagged variants and structs from positional sequences.
// Require named fields at both levels and forward duplicates to the derived checks.
fn named<'de, D: serde::Deserializer<'de>, T: DeserializeOwned>(
    d: D,
) -> std::result::Result<T, D::Error> {
    struct Named<T>(std::marker::PhantomData<T>);

    impl<'input, T: DeserializeOwned> Visitor<'input> for Named<T> {
        type Value = T;

        fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            out.write_str("a recorded candidate object")
        }

        fn visit_map<M: MapAccess<'input>>(self, map: M) -> std::result::Result<T, M::Error> {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }

    d.deserialize_map(Named::<T>(std::marker::PhantomData))
}

pub(in crate::campaign) fn envelope<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<(Uuid, Request), D::Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Fields {
        #[serde(deserialize_with = "id")]
        goal_id: Uuid,
        request: Request,
    }
    let fields: Fields = named(d)?;
    Ok((fields.goal_id, fields.request))
}

impl<'de> Deserialize<'de> for Request {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let wire: Wire = named(d)?;
        Self::try_from(wire).map_err(D::Error::custom)
    }
}

impl TryFrom<Wire> for Request {
    type Error = &'static str;

    fn try_from(input: Wire) -> std::result::Result<Self, Self::Error> {
        if input.version != 1
            || !activity::valid_revision(input.expected_revision)
            || !activity::valid_record_key(&input.record_key)
        {
            return Err("invalid recorded candidate request");
        }
        let review = match (input.step.as_str(), input.review_digest.as_deref()) {
            ("candidate_status", None) => false,
            ("review_candidates", None) => true,
            ("advance_candidates", Some(digest)) if activity::valid_record_key(digest) => false,
            _ => return Err("invalid recorded candidate step"),
        };
        Ok(Self {
            scope: Occurrence {
                version: input.version,
                campaign_id: input.campaign_id,
                expected_revision: input.expected_revision,
                operation_id: input.operation_id,
            },
            key: input.record_key,
            review,
            approval: input.review_digest,
        })
    }
}

pub(in crate::campaign) async fn execute<F>(
    root: &Path,
    goal: Uuid,
    request: Request,
    clock: impl Fn() -> i64,
    reader: impl FnOnce(verify::RouteRequest) -> F,
) -> Result<Value>
where
    F: Future<Output = verify::RouteOutcome>,
{
    let first = snapshot(
        root,
        goal,
        request.scope,
        clock(),
        request.approval.as_deref(),
        request.review,
        Origin::Recorded(request.key),
    )?;
    if request.approval.is_none() {
        return Ok(first.reply);
    }
    act(root, first, clock, reader).await
}
