//! Words for a history position whose record this version cannot read. A record
//! is looked at here only after its ordinary read has failed, so a record which
//! reads well is never judged by these lists. Nothing here verifies or grants
//! anything: the position stays held either way.
use super::*;

/// A larger record is never parsed; it is reported as damaged.
const RECORD_HEADER_LIMIT: u32 = 1024 * 1024;

// The fields this version writes. A field outside them was added by a later
// version, so a new record field must be named here when it is introduced.
const DRAFT_FIELDS: &[&str] = &[
    "request",
    "eligibility",
    "source",
    "facts",
    "paragraphs",
    "authoredWording",
    "sectionMembership",
    "contactDetails",
];
// A field added to a draft stops the build here. Name it in DRAFT_FIELDS, and in
// draft_is_newer if it is versioned, so that a damaged record which holds it is
// not said to be from a later version.
const _: fn(&Draft) = |draft| {
    let Draft {
        request: _,
        eligibility: _,
        source: _,
        facts: _,
        paragraphs: _,
        authored_wording: _,
        section_membership: _,
        contact_details: _,
    } = draft;
};
const GRAPHICAL_FIELDS: &[&str] = &[
    "version",
    "requestId",
    "composition",
    "photo",
    "picture",
    "draft",
    "parent",
    "materials",
    "token",
    "filename",
    "byteLength",
    "contentDigest",
];
const PERSONAL_LETTER_FIELDS: &[&str] = &["localLetterRecord", "sourceDraft", "proof"];
const REVISION_FIELDS: &[&str] = &[
    "operation",
    "parent",
    "ordinal",
    "author",
    "savedAt",
    "order",
    "authoredWordingDigest",
    "sectionMembershipDigest",
    "contactDetailsFrom",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum UnreadableReason {
    Damaged,
    Newer,
}

/// Hold one position whose review could not be read or verified. Reading its raw
/// record back must work: otherwise the store itself cannot be read.
pub(super) fn position(db: &rusqlite::Connection, goal: Uuid, id: Uuid) -> Result<Position, Error> {
    let record = parsed(
        db.query_row(
            "SELECT CASE WHEN length(CAST(record AS BLOB))<=?3 THEN CAST(record AS BLOB) END
             FROM material_reviews WHERE goal=?1 AND operation=?2",
            params![goal.to_string(), id.to_string(), RECORD_HEADER_LIMIT],
            |row| row.get(0),
        )
        .map_err(|_| Error::StoreUnavailable)?,
    );
    let newer =
        record.as_ref().is_some_and(review_is_newer) || revision_is_newer(db, &id.to_string())?;
    let draft = record
        .as_ref()
        .map(|record| record.get("sourceDraft").unwrap_or(record));
    let kind = draft
        .and_then(|draft| draft.get("request")?.get("kind"))
        .and_then(|kind| Kind::deserialize(kind).ok());
    Ok(Position::Unreadable {
        operation_id: id,
        kind,
        reason: if newer {
            UnreadableReason::Newer
        } else {
            UnreadableReason::Damaged
        },
    })
}

fn parsed(record: Option<Vec<u8>>) -> Option<Value> {
    serde_json::from_slice(&record?).ok()
}

fn has_other_field(record: &Value, known: &[&str]) -> bool {
    #[cfg(test)]
    let known = if NO_KNOWN_FIELDS.get() { &[] } else { known };
    record.as_object().is_some_and(|fields| {
        fields.keys().any(|key| {
            #[cfg(test)]
            if WITHOUT_CONTACT_DETAILS.get() && key.starts_with("contactDetails") {
                return true;
            }
            !known.contains(&key.as_str())
        })
    })
}

#[cfg(test)]
thread_local! {
    static NO_KNOWN_FIELDS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    static WITHOUT_CONTACT_DETAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Judges a record as a version did which had no contact details, on this
/// thread while the returned value lives.
#[cfg(test)]
pub(in crate::campaign_materials) fn forget_contact_fields() -> impl Drop {
    struct Remember;
    impl Drop for Remember {
        fn drop(&mut self) {
            WITHOUT_CONTACT_DETAILS.set(false);
        }
    }
    WITHOUT_CONTACT_DETAILS.set(true);
    Remember
}

/// Treats every field as unknown on this thread while the returned value lives.
/// A history row which changes under it was judged by the lists above.
#[cfg(test)]
pub(in crate::campaign_materials) fn forget_known_fields() -> impl Drop {
    struct Remember;
    impl Drop for Remember {
        fn drop(&mut self) {
            NO_KNOWN_FIELDS.set(false);
        }
    }
    NO_KNOWN_FIELDS.set(true);
    Remember
}

/// Versioned parts write their version as a number or a string, such as `"v1"`.
fn above(version: Option<&Value>, known: u64) -> bool {
    version
        .and_then(|version| {
            version
                .as_u64()
                .or_else(|| version.as_str()?.trim_start_matches('v').parse().ok())
        })
        .is_some_and(|version| version > known)
}

fn draft_is_newer(draft: &Value) -> bool {
    has_other_field(draft, DRAFT_FIELDS)
        || ["authoredWording", "sectionMembership", "contactDetails"]
            .iter()
            .any(|part| above(draft.get(part).and_then(|part| part.get("version")), 1))
}

fn review_is_newer(record: &Value) -> bool {
    match record.get("localLetterRecord") {
        Some(version) => {
            above(Some(version), 1)
                || has_other_field(record, PERSONAL_LETTER_FIELDS)
                || record.get("sourceDraft").is_some_and(draft_is_newer)
        }
        None => draft_is_newer(record),
    }
}

/// A two-column record of a known version number can still hold newer content.
pub(super) fn graphical_is_newer(record: &Value) -> bool {
    has_other_field(record, GRAPHICAL_FIELDS) || record.get("draft").is_some_and(draft_is_newer)
}

/// An edited CV also has a revision record, which can be the only newer one.
fn revision_is_newer(db: &rusqlite::Connection, id: &str) -> Result<bool, Error> {
    if !storage_schema::recognize(db)?.has_cv_drafts() {
        return Ok(false);
    }
    let record: Option<Option<Vec<u8>>> = db
        .query_row(
            "SELECT CASE WHEN length(CAST(record AS BLOB))<=?2 THEN CAST(record AS BLOB) END
             FROM cv_draft_revisions WHERE operation=?1",
            params![id, RECORD_HEADER_LIMIT],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| Error::StoreUnavailable)?;
    Ok(parsed(record.flatten()).is_some_and(|record| has_other_field(&record, REVISION_FIELDS)))
}
