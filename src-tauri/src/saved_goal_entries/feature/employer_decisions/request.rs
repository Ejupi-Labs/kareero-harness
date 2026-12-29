//! The renderer may choose a scoped action on live native selectors only.
use super::{ApplicantPurpose, Uuid, WritingAccess, selectors::*};
use serde::{Deserialize, Deserializer, de::DeserializeOwned};

fn parse<T: DeserializeOwned, E: serde::de::Error>(raw: String) -> Result<T, E> {
    let id = Uuid::parse_str(&raw).map_err(|_| E::custom("invalid selection"))?;
    if id.get_version_num() != 4
        || id.get_variant() != uuid::Variant::RFC4122
        || id.to_string() != raw
    {
        return Err(E::custom("invalid selection"));
    }
    serde_json::from_value(serde_json::Value::String(raw))
        .map_err(|_| E::custom("invalid selection"))
}

pub(super) fn opaque<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    data: D,
) -> Result<T, D::Error> {
    parse(String::deserialize(data)?)
}

fn after<'de, D: Deserializer<'de>>(data: D) -> Result<Option<ShelfPageKey>, D::Error> {
    Option::<String>::deserialize(data)?.map(parse).transpose()
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum Action {
    Identify {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        evidence: Uuid,
    },
    ReviewExclusion {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        evidence: Uuid,
    },
    ConfirmExclusion {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        review: ExclusionReviewKey,
        scope: Scope,
    },
    LeaveExclusion {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        review: ExclusionReviewKey,
    },
    Shelf {
        #[serde(deserialize_with = "after")]
        after: Option<ShelfPageKey>,
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
    },
    #[cfg(feature = "protected-employer-discovery")]
    EarlierApplication {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        history: ApplicationHistoryKey,
    },
    ReviewReinstatement {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        decision: DecisionRowKey,
    },
    ConfirmReinstatement {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        review: ReinstatementReviewKey,
    },
    LeaveReinstatement {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        review: ReinstatementReviewKey,
    },
    Check {
        #[serde(deserialize_with = "opaque")]
        entry: Uuid,
        #[serde(deserialize_with = "opaque")]
        original: OriginalKey,
    },
}

impl Action {
    pub(super) fn entry(&self) -> Uuid {
        match self {
            #[cfg(feature = "protected-employer-discovery")]
            Self::EarlierApplication { entry, .. } => *entry,
            Self::Identify { entry, .. }
            | Self::ReviewExclusion { entry, .. }
            | Self::ConfirmExclusion { entry, .. }
            | Self::LeaveExclusion { entry, .. }
            | Self::Shelf { entry, .. }
            | Self::ReviewReinstatement { entry, .. }
            | Self::ConfirmReinstatement { entry, .. }
            | Self::LeaveReinstatement { entry, .. }
            | Self::Check { entry, .. } => *entry,
        }
    }

    pub(super) fn evidence(&self) -> Option<Uuid> {
        match self {
            Self::Identify { evidence, .. } | Self::ReviewExclusion { evidence, .. } => {
                Some(*evidence)
            }
            _ => None,
        }
    }

    pub(super) fn purpose(&self) -> ApplicantPurpose {
        match self {
            Self::Identify { .. }
            | Self::ReviewExclusion { .. }
            | Self::ConfirmExclusion { .. } => ApplicantPurpose::SavedEmployerDecision,
            #[cfg(feature = "protected-employer-discovery")]
            Self::EarlierApplication { .. } => ApplicantPurpose::EmployerApplicationHistory,
            _ => ApplicantPurpose::EmployerDecisionHistory,
        }
    }

    pub(super) fn on_company(&self) -> bool {
        matches!(
            self,
            Self::Identify { .. }
                | Self::ReviewExclusion { .. }
                | Self::ConfirmExclusion { .. }
                | Self::LeaveExclusion { .. }
        )
    }

    pub(super) fn access(&self) -> WritingAccess {
        match self {
            Self::ConfirmExclusion { .. } | Self::ConfirmReinstatement { .. } => {
                WritingAccess::Write
            }
            _ => WritingAccess::Read,
        }
    }
}
