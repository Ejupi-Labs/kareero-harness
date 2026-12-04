use super::*;

const DESCRIPTION_BYTES: usize = 4096;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Locator {
    TextSpan {
        block: usize,
        start: usize,
        end: usize,
    },
    SemanticField {
        field: SemanticField,
    },
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum SemanticField {
    Description,
    Qualifications,
    Skills,
    EducationRequirements,
    ExperienceRequirements,
    JobLocation,
    Identifier,
    HiringOrganization,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Field {
    value: String,
    source: Locator,
}

impl Locator {
    fn wire(self) -> Value {
        match self {
            Self::TextSpan { block, start, end } => json!(["text_span", block, start, end]),
            Self::SemanticField { field } => json!(["semantic_field", field]),
        }
    }

    fn valid(self, value: &str, blocks: &[String], semantics: &[SemanticField]) -> bool {
        match self {
            Self::TextSpan { block, start, end } => blocks
                .get(block)
                .is_some_and(|text| start == 0 && end == text.len() && value == text),
            Self::SemanticField { field } => {
                semantics.contains(&field) && blocks.iter().any(|text| text == value)
            }
        }
    }
}

impl Field {
    fn wire(&self) -> Value {
        json!([self.value, self.source.wire()])
    }

    fn valid(&self, blocks: &[String], max: usize, semantics: &[SemanticField]) -> bool {
        self.value.len() <= max
            && bounded_text(&self.value, max)
            && self.source.valid(&self.value, blocks, semantics)
    }
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum ChannelKind {
    ApplicationLink,
    ApplicationControl,
    ContactHint,
}

fn nullable<'de, D, T>(input: D) -> std::result::Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(input)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Channel {
    kind: ChannelKind,
    label: String,
    #[serde(deserialize_with = "nullable")]
    url: Option<String>,
    source: Locator,
}

fn safe_address(value: &str) -> bool {
    value.len() <= 1024
        && reqwest::Url::parse(value).is_ok_and(|url| {
            url.scheme() == "https"
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && url.as_str() == value
        })
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Identity {
    #[serde(deserialize_with = "nullable")]
    organization: Option<Field>,
    #[serde(deserialize_with = "nullable")]
    posting_id: Option<Field>,
}

impl Identity {
    fn wire(&self) -> Value {
        json!([
            self.organization.as_ref().map(Field::wire),
            self.posting_id.as_ref().map(Field::wire)
        ])
    }

    fn valid(&self, blocks: &[String]) -> bool {
        (self.organization.is_some() || self.posting_id.is_some())
            && self
                .organization
                .as_ref()
                .is_none_or(|field| field.valid(blocks, 200, &[SemanticField::HiringOrganization]))
            && self
                .posting_id
                .as_ref()
                .is_none_or(|field| field.valid(blocks, 200, &[SemanticField::Identifier]))
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Publication {
    blocks: Vec<String>,
    title: Field,
    description: Field,
    complete: bool,
    requirements: Vec<Field>,
    #[serde(deserialize_with = "nullable")]
    location: Option<Field>,
    #[serde(deserialize_with = "nullable")]
    identity: Option<Identity>,
    channels: Vec<Channel>,
}

pub(super) fn digest(
    read_id: Uuid,
    goal_id: Uuid,
    grant_revision: u32,
    selection: &str,
    url: &str,
    source: &Publication,
) -> Result<String> {
    let sequence = json!([
        read_id,
        goal_id,
        grant_revision,
        selection,
        url,
        source.blocks,
        source.title.wire(),
        source.description.wire(),
        source.complete,
        source
            .requirements
            .iter()
            .map(Field::wire)
            .collect::<Vec<_>>(),
        source.location.as_ref().map(Field::wire),
        source.identity.as_ref().map(Identity::wire),
        source
            .channels
            .iter()
            .map(|channel| json!([
                channel.kind,
                channel.label,
                channel.url,
                channel.source.wire()
            ]))
            .collect::<Vec<_>>()
    ]);
    let mut hash = Sha256::new();
    hash.update(b"kareero-rendered-publication-v1\0");
    hash.update(wire(&sequence)?.as_bytes());
    Ok(format!("{:x}", hash.finalize()))
}

impl Publication {
    pub(super) fn valid(&self) -> bool {
        use SemanticField::*;
        let blocks = &self.blocks;
        (2..=24).contains(&blocks.len())
            && blocks.iter().all(|block| {
                block.len() <= DESCRIPTION_BYTES && bounded_text(block, DESCRIPTION_BYTES)
            })
            && self.title.valid(blocks, 200, &[])
            && self.description.value.len() <= DESCRIPTION_BYTES
            && self
                .description
                .valid(blocks, DESCRIPTION_BYTES, &[Description])
            && self.requirements.len() <= 4
            && self.requirements.iter().all(|field| {
                field.valid(
                    blocks,
                    400,
                    &[
                        Qualifications,
                        Skills,
                        EducationRequirements,
                        ExperienceRequirements,
                    ],
                )
            })
            && self
                .location
                .as_ref()
                .is_none_or(|field| field.valid(blocks, 200, &[JobLocation]))
            && self
                .identity
                .as_ref()
                .is_none_or(|identity| identity.valid(blocks))
            && self.channels.len() <= 4
            && self.channels.iter().all(|channel| {
                channel.label.len() <= 150
                    && bounded_text(&channel.label, 150)
                    && channel.source.valid(&channel.label, blocks, &[])
                    && match channel.kind {
                        ChannelKind::ApplicationLink => {
                            channel.url.as_deref().is_some_and(safe_address)
                        }
                        ChannelKind::ContactHint | ChannelKind::ApplicationControl => {
                            channel.url.is_none()
                        }
                    }
            })
    }

    pub(super) fn title(&self) -> &str {
        &self.title.value
    }
    pub(super) fn text(&self) -> String {
        // Keep the original retained blocks and their locators in the receipt.
        // A separate plain-text projection is used as input to advisory matching.
        let mut lines = Vec::new();
        for value in std::iter::once(&self.description.value)
            .chain(self.requirements.iter().map(|item| &item.value))
        {
            if !lines.contains(&value.as_str()) {
                lines.push(value.as_str());
            }
        }
        lines.join("\n")
    }
    pub(super) fn location(&self) -> Option<&str> {
        self.location.as_ref().map(|field| field.value.as_str())
    }
    pub(super) fn complete(&self) -> bool {
        self.complete
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn publication_digest_matches_the_utf8_companion_vector() {
        let raw = json!({"blocks":["Pâtissier","Genève","Expérience du fournil."],
            "title":{"value":"Pâtissier","source":{"kind":"text_span","block":0,"start":0,"end":10}},
            "description":{"value":"Expérience du fournil.","source":{"kind":"semantic_field","field":"description"}},
            "complete":true,"requirements":[],"location":{"value":"Genève","source":{"kind":"text_span","block":1,"start":0,"end":7}},
            "identity":null,"channels":[]});
        let check = |value| serde_json::from_value::<Publication>(value).unwrap();
        let candidate = check(raw.clone());
        assert!(candidate.valid());
        let make_digest = |candidate| {
            digest(
                Uuid::parse_str("11111111-1111-4111-8111-111111111111").unwrap(),
                Uuid::parse_str("22222222-2222-4222-8222-222222222222").unwrap(),
                3,
                &"a".repeat(64),
                "https://workshop.example/jobs/42",
                candidate,
            )
            .unwrap()
        };
        let expected = make_digest(&candidate);
        assert_eq!(
            expected,
            "3fff8c7ba5f95d87c0bb57a42d6d31fa3b60c57613c85bf9399957735e9517f6"
        );
        let mut wrong = raw;
        wrong["location"]["source"]["end"] = json!(6);
        let changed = check(wrong);
        assert!(!changed.valid());
        assert_ne!(make_digest(&changed), expected);
    }

    #[test]
    fn companion_vector_covers_identity_and_three_distinct_channel_types() {
        let wire = r#"{
            "blocks": [
                "Pâtissier",
                "Expérience du fournil.",
                "Maîtrise du levain",
                "Genève",
                "Équipe du Rhône",
                "POST-42",
                "Candidater",
                "Déposer",
                "Contact général"
            ],
            "title": {
                "value": "Pâtissier",
                "source": {
                    "kind": "text_span",
                    "block": 0,
                    "start": 0,
                    "end": 10
                }
            },
            "description": {
                "value": "Expérience du fournil.",
                "source": {
                    "kind": "semantic_field",
                    "field": "description"
                }
            },
            "complete": true,
            "requirements": [
                {
                    "value": "Maîtrise du levain",
                    "source": {
                        "kind": "semantic_field",
                        "field": "qualifications"
                    }
                }
            ],
            "location": {
                "value": "Genève",
                "source": {
                    "kind": "text_span",
                    "block": 3,
                    "start": 0,
                    "end": 7
                }
            },
            "identity": {
                "organization": {
                    "value": "Équipe du Rhône",
                    "source": {
                        "kind": "semantic_field",
                        "field": "hiringOrganization"
                    }
                },
                "postingId": {
                    "value": "POST-42",
                    "source": {
                        "kind": "semantic_field",
                        "field": "identifier"
                    }
                }
            },
            "channels": [
                {
                    "kind": "application_link",
                    "label": "Candidater",
                    "url": "https://workshop.example/apply/42",
                    "source": {
                        "kind": "text_span",
                        "block": 6,
                        "start": 0,
                        "end": 10
                    }
                },
                {
                    "kind": "application_control",
                    "label": "Déposer",
                    "url": null,
                    "source": {
                        "kind": "text_span",
                        "block": 7,
                        "start": 0,
                        "end": 8
                    }
                },
                {
                    "kind": "contact_hint",
                    "label": "Contact général",
                    "url": null,
                    "source": {
                        "kind": "text_span",
                        "block": 8,
                        "start": 0,
                        "end": 17
                    }
                }
            ]
        }"#;
        let candidate: Publication = stored(wire).unwrap();
        assert!(candidate.valid());
        assert_eq!(
            digest(
                Uuid::parse_str("11111111-1111-4111-8111-111111111111").unwrap(),
                Uuid::parse_str("22222222-2222-4222-8222-222222222222").unwrap(),
                3,
                &"a".repeat(64),
                "https://workshop.example/jobs/42",
                &candidate,
            )
            .unwrap(),
            "e766eb6500fe778bd1b69fa6a137ecaa61a871438ea0de8658bd1b523b7e16e5"
        );
        let value: Value = stored(wire).unwrap();
        for (path, replacement) in [
            ("/identity", json!({"organization":null,"postingId":null})),
            (
                "/channels/1/url",
                json!("https://workshop.example/apply/42"),
            ),
            ("/channels/2/source/end", json!(1)),
            (
                "/description/source",
                json!({"kind":"text_span","block":1,"start":1,"end":23}),
            ),
        ] {
            let mut altered = value.clone();
            *altered.pointer_mut(path).unwrap() = replacement;
            let evidence: Publication = serde_json::from_value(altered).unwrap();
            assert!(!evidence.valid(), "{path}");
        }
        let mut structural = value.clone();
        let description_end = structural["description"]["value"].as_str().unwrap().len();
        structural["description"]["source"] = json!({
            "kind":"text_span","block":1,"start":0,"end":description_end
        });
        structural["identity"] = Value::Null;
        structural["channels"] = json!([]);
        let complete_without_identity: Publication = serde_json::from_value(structural).unwrap();
        assert!(complete_without_identity.valid());
        assert!(complete_without_identity.complete());

        let mut oversized_title = value.clone();
        let title = "é".repeat(101);
        oversized_title["title"]["value"] = json!(title);
        oversized_title["title"]["source"]["end"] = json!(title.len());
        oversized_title["blocks"][0] = json!(title);
        let invalid: Publication = serde_json::from_value(oversized_title).unwrap();
        assert!(!invalid.valid());

        let mut complete = value;
        let description = "é".repeat(2048);
        complete["description"]["value"] = json!(description);
        complete["blocks"][1] = json!(description);
        let at_limit: Publication = serde_json::from_value(complete.clone()).unwrap();
        assert!(at_limit.valid());
        let description = "é".repeat(2049);
        complete["description"]["value"] = json!(description);
        complete["blocks"][1] = json!(description);
        let oversized: Publication = serde_json::from_value(complete).unwrap();
        assert!(!oversized.valid());
    }
}
