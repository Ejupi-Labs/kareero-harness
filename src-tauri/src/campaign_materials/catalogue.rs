//! Goal-scoped discovery keeps an unavailable revision in its original slot.
//! Only complete legacy reviews can leave this module through the strict reader.
use super::draft_order::graphical_file::{self, GraphicalReview};
use super::*;

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum GraphicalUnavailableReason {
    Collision,
    Unsupported,
    Unavailable,
}

#[derive(Serialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub(crate) enum CatalogueItem {
    Review(Box<Review>),
    Unavailable {
        state: &'static str,
        goal_id: Uuid,
        operation: Operation,
        content_digest: String,
        root: Operation,
    },
    Graphical {
        state: &'static str,
        review: Box<GraphicalReview>,
    },
    GraphicalUnavailable {
        state: &'static str,
        goal_id: Uuid,
        operation_id: Uuid,
        reason: GraphicalUnavailableReason,
    },
    LocalLetterUnavailable {
        state: &'static str,
        goal_id: Uuid,
        operation: Operation,
        content_digest: String,
    },
    Unreadable {
        state: &'static str,
        goal_id: Uuid,
        operation_id: Uuid,
        kind: Option<Kind>,
        reason: UnreadableReason,
    },
}

pub(crate) type CataloguePage = ReviewPage<CatalogueItem>;

impl From<ReviewPage> for CataloguePage {
    fn from(page: ReviewPage) -> Self {
        Self {
            reviews: page
                .reviews
                .into_iter()
                .map(|row| CatalogueItem::Review(Box::new(row)))
                .collect(),
            next_before: page.next_before,
        }
    }
}

impl CataloguePage {
    pub(super) fn complete(self) -> Result<ReviewPage, Error> {
        let reviews = self
            .reviews
            .into_iter()
            .map(|item| match item {
                CatalogueItem::Review(review) => Ok(*review),
                _ => Err(Error::ReviewUnavailable),
            })
            .collect::<Result<_, _>>()?;
        Ok(ReviewPage {
            reviews,
            next_before: self.next_before,
        })
    }
}

mod mixed;
mod unreadable;
use unreadable::UnreadableReason;
#[cfg(test)]
pub(in crate::campaign_materials) use unreadable::forget_known_fields;

struct Snapshot {
    goal: Uuid,
    selected: Vec<Position>,
    next_before: Option<Uuid>,
    witness: crate::store_file::StoreFile,
    graphical: bool,
}

enum Position {
    Legacy {
        operation: Operation,
        stored: Box<Stored>,
        gap: Option<Operation>,
    },
    /// A personal letter is only named here. It is read again under its applicant.
    Personal {
        operation: Operation,
        content_digest: String,
    },
    Graphical {
        operation: Operation,
        /// Looked at only if the review cannot be read, to choose the words.
        record: Option<Vec<u8>>,
    },
    Held(Uuid, GraphicalUnavailableReason),
    /// A CV or letter review whose record cannot be read.
    Unreadable {
        operation_id: Uuid,
        kind: Option<Kind>,
        reason: UnreadableReason,
    },
}

impl Reviews {
    #[cfg(test)]
    pub(crate) fn catalogue(
        &self,
        root: &Path,
        goal: Uuid,
        before: Option<Uuid>,
    ) -> Result<CataloguePage, Error> {
        self.catalogue_with_applicant(None, root, goal, before)
    }

    pub(crate) fn catalogue_with_applicant(
        &self,
        config: Option<&Path>,
        root: &Path,
        goal: Uuid,
        before: Option<Uuid>,
    ) -> Result<CataloguePage, Error> {
        read_catalogue(config, root, goal, before, false)
    }

    pub(crate) fn mixed_catalogue(
        &self,
        config: Option<&Path>,
        root: &Path,
        goal: Uuid,
        before: Option<Uuid>,
    ) -> Result<CataloguePage, Error> {
        read_catalogue(config, root, goal, before, true)
    }
}

fn read_catalogue(
    config: Option<&Path>,
    root: &Path,
    goal: Uuid,
    before: Option<Uuid>,
    mixed: bool,
) -> Result<CataloguePage, Error> {
    if !valid_id(goal) || before.is_some_and(|id| !valid_id(id)) {
        return Err(Error::ReviewUnavailable);
    }
    let Some(bound) = store(root, false)? else {
        return if before.is_none() {
            Ok(CataloguePage {
                reviews: Vec::new(),
                next_before: None,
            })
        } else {
            Err(Error::ReviewUnavailable)
        };
    };
    Snapshot::read(bound, goal, before, mixed)?.project(config, root)
}

impl Snapshot {
    fn read(
        mut bound: BoundDatabase,
        goal: Uuid,
        before: Option<Uuid>,
        mixed: bool,
    ) -> Result<Self, Error> {
        // Read cursor, positions, immutable rows and dependencies from one snapshot.
        // One unreadable record is a held item. A store that cannot be read, or a
        // replaced store, fails the page.
        let tx = bound
            .db
            .transaction()
            .map_err(|_| Error::StoreUnavailable)?;
        let graphical = storage_schema::recognize(&tx)?.has_graphical_cvs();
        let (selected, next_before) = if mixed && graphical {
            mixed::positions(&tx, goal, before)?
        } else {
            legacy_positions(&tx, goal, before, graphical)?
        };
        tx.commit().map_err(|_| Error::StoreUnavailable)?;
        bound.recheck().map_err(|_| Error::StoreUnavailable)?;

        Ok(Self {
            goal,
            selected,
            witness: bound.witness,
            next_before,
            graphical: mixed && graphical,
        })
    }

    // Release the Materials connection and guard before reading any confirmed file.
    fn project(self, config: Option<&Path>, root: &Path) -> Result<CataloguePage, Error> {
        let reviews = self
            .selected
            .into_iter()
            .map(|position| match position {
                Position::Legacy {
                    operation,
                    stored,
                    gap,
                } => match gap {
                    Some(original) => CatalogueItem::Unavailable {
                        state: "section_unavailable",
                        goal_id: self.goal,
                        operation,
                        content_digest: stored.digest,
                        root: original,
                    },
                    None => CatalogueItem::Review(Box::new(history_view(root, operation, *stored))),
                },
                Position::Graphical { operation, record } => {
                    mixed::project(root, self.goal, operation, record.as_deref())
                }
                Position::Held(id, reason) => mixed::unavailable(self.goal, id, reason),
                Position::Unreadable {
                    operation_id,
                    kind,
                    reason,
                } => CatalogueItem::Unreadable {
                    state: "unreadable_review",
                    goal_id: self.goal,
                    operation_id,
                    kind,
                    reason,
                },
                Position::Personal {
                    operation,
                    content_digest,
                } => project_personal(config, root, self.goal, operation, content_digest),
            })
            .collect();
        career_document_db::check_binding(&self.witness, root, FILE)
            .map_err(|_| Error::StoreUnavailable)?;
        if self.graphical {
            // A damaged record is a held item. A failed store binding or catalogue is
            // a failure of the page, including a change during confirmed-file reads.
            let bound = store(root, false)?.ok_or(Error::StoreUnavailable)?;
            if !storage_schema::recognize(&bound.db)?.has_graphical_cvs() {
                return Err(Error::StoreUnavailable);
            }
            career_document_db::check_binding(&self.witness, root, FILE)
                .map_err(|_| Error::StoreUnavailable)?;
        }
        Ok(CataloguePage {
            reviews,
            next_before: self.next_before,
        })
    }
}

fn legacy_positions(
    db: &rusqlite::Connection,
    goal: Uuid,
    before: Option<Uuid>,
    graphical: bool,
) -> Result<(Vec<Position>, Option<Uuid>), Error> {
    if let Some(cursor) = before {
        // A held record still keeps its place as a cursor.
        let present: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM material_reviews WHERE goal=?1 AND operation=?2)",
                params![goal.to_string(), cursor.to_string()],
                |row| row.get(0),
            )
            .map_err(|_| Error::StoreUnavailable)?;
        if !present {
            return Err(Error::ReviewUnavailable);
        }
        if graphical {
            storage_schema::require_no_graphical_review(db, cursor)?;
        }
    }
    let rows = db
        .prepare(
            "SELECT CASE WHEN length(CAST(operation AS BLOB))=36 THEN operation END,
                CASE WHEN length(CAST(review_digest AS BLOB))=64 THEN CAST(review_digest AS BLOB) END
         FROM material_reviews WHERE goal=?1 AND (?2 IS NULL OR operation<?2)
         ORDER BY operation DESC LIMIT 21",
        )
        .and_then(|mut query| {
            query
                .query_map(
                    params![goal.to_string(), before.map(|v| v.to_string())],
                    |row| {
                        Ok((
                            row.get::<_, Option<String>>(0)?,
                            row.get::<_, Option<Vec<u8>>>(1)?,
                        ))
                    },
                )?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(|_| Error::StoreUnavailable)?;
    let more = rows.len() > 20;
    let mut last = before;
    let mut selected = Vec::new();
    for (id, digest) in rows.into_iter().take(20) {
        let operation_id = ordered_identity(id, last)?;
        selected.push(review_position(db, goal, operation_id, digest)?);
        last = Some(operation_id);
    }
    Ok((selected, if more { last } else { None }))
}

fn ordered_identity(id: Option<String>, last: Option<Uuid>) -> Result<Uuid, Error> {
    let id = id.ok_or(Error::StoreUnavailable)?;
    let operation = Uuid::parse_str(&id).map_err(|_| Error::StoreUnavailable)?;
    if operation.to_string() != id
        || !valid_id(operation)
        || last.is_some_and(|previous| previous <= operation)
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(operation)
}

/// Read one CV or letter position. What cannot be read about this record alone
/// holds its place and leaves the rest of the page as it is.
fn review_position(
    db: &rusqlite::Connection,
    goal: Uuid,
    operation_id: Uuid,
    review_digest: Option<Vec<u8>>,
) -> Result<Position, Error> {
    let Some(review_digest) = review_digest.and_then(|bytes| String::from_utf8(bytes).ok()) else {
        return unreadable::position(db, goal, operation_id);
    };
    let operation = Operation {
        operation_id,
        review_digest,
    };
    match legacy_position(db, goal, operation) {
        Ok(position) => Ok(position),
        // These refuse the request or what the whole page needs, not one record.
        // A wrong goal or cursor is also refused before any record is read.
        Err(
            refusal @ (Error::GoalUnavailable
            | Error::OpenUnavailable
            | Error::ConnectionUnavailable
            | Error::WriteOutcomeUnknown),
        ) => Err(refusal),
        // Every other refusal is about this record. A broken store can answer the
        // same way; reading the raw record back tells the two apart.
        Err(_) => unreadable::position(db, goal, operation_id),
    }
}

fn legacy_position(
    db: &rusqlite::Connection,
    goal: Uuid,
    operation: Operation,
) -> Result<Position, Error> {
    validate_operation(&operation)?;
    if prepared_letter::is_local(db, &operation)? {
        // Its applicant cannot be asked about a letter this version cannot read.
        if !prepared_letter::record_reads(db, &operation) {
            let held = unreadable::position(db, goal, operation.operation_id)?;
            if matches!(
                held,
                Position::Unreadable {
                    reason: UnreadableReason::Newer,
                    ..
                }
            ) {
                return Ok(held);
            }
        }
        let content_digest: Option<String> = db
            .query_row(
                "SELECT CASE WHEN length(CAST(content_digest AS BLOB))=64 THEN content_digest END
                 FROM material_reviews WHERE goal=?1 AND operation=?2",
                params![goal.to_string(), operation.operation_id.to_string()],
                |row| row.get(0),
            )
            .map_err(|_| Error::StoreUnavailable)?;
        let content_digest = content_digest
            .filter(|digest| {
                digest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
            .ok_or(Error::StoreUnavailable)?;
        return Ok(Position::Personal {
            operation,
            content_digest,
        });
    }
    let stored = lookup_review_row(db, &operation)?.ok_or(Error::StoreUnavailable)?;
    if stored.draft.request.selection.goal_id != goal.to_string() {
        return Err(Error::StoreUnavailable);
    }
    let gap = match &stored.draft.section_membership {
        Some(membership) => membership.unavailable_root(db, &operation, &stored)?,
        None => {
            verify_ordinary(db, &operation, &stored)?;
            None
        }
    };
    Ok(Position::Legacy {
        operation,
        stored: Box::new(stored),
        gap,
    })
}

fn project_personal(
    config: Option<&Path>,
    root: &Path,
    goal: Uuid,
    operation: Operation,
    content_digest: String,
) -> CatalogueItem {
    let qualified = config.and_then(|config| {
        prepared_letter::with_original(Some(config), root, &operation, |access| {
            let stored = access
                .lookup(root, &operation)?
                .ok_or(Error::ReviewUnavailable)?;
            if stored.draft.request.kind != Kind::Letter
                || stored.draft.request.selection.goal_id != goal.to_string()
                || stored.digest != content_digest
                || stored.local_letter.is_none()
            {
                return Err(Error::ReviewUnavailable);
            }
            let review = history_view(root, operation.clone(), stored);
            access.recheck()?;
            Ok(review)
        })
        .ok()
    });
    match qualified {
        Some(review) => CatalogueItem::Review(Box::new(review)),
        None => CatalogueItem::LocalLetterUnavailable {
            state: "local_letter_unavailable",
            goal_id: goal,
            operation,
            content_digest,
        },
    }
}

#[cfg(all(test, unix))]
#[test]
fn catalogue_refuses_replacement_even_with_the_same_bytes_before_publication() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let snapshot = Snapshot::read(
        store(root, true).unwrap().unwrap(),
        Uuid::new_v4(),
        None,
        false,
    )
    .unwrap();
    let current = root.join(FILE);
    let copy = root.join("replacement.sqlite3");
    std::fs::copy(&current, &copy).unwrap();
    std::fs::rename(copy, &current).unwrap();
    assert!(matches!(
        snapshot.project(None, root),
        Err(Error::StoreUnavailable)
    ));
}

#[cfg(all(test, target_os = "linux"))]
#[path = "catalogue/local_letter_access.rs"]
mod local_letter_access;
#[cfg(test)]
mod mixed_tests;
