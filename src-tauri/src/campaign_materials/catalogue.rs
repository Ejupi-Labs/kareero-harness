//! Goal-scoped discovery keeps an unavailable section revision in its original slot.
//! Only complete reviews can leave this module through the strict reader.
use super::*;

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
                CatalogueItem::Unavailable { .. } => Err(Error::ReviewUnavailable),
            })
            .collect::<Result<_, _>>()?;
        Ok(ReviewPage {
            reviews,
            next_before: self.next_before,
        })
    }
}

struct Snapshot {
    goal: Uuid,
    selected: Vec<(Operation, Stored, Option<Operation>)>,
    next_before: Option<Uuid>,
    witness: crate::store_file::StoreFile,
}

impl Reviews {
    pub(crate) fn catalogue(
        &self,
        root: &Path,
        goal: Uuid,
        before: Option<Uuid>,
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
        Snapshot::read(bound, goal, before)?.project(root)
    }
}

impl Snapshot {
    fn read(mut bound: BoundDatabase, goal: Uuid, before: Option<Uuid>) -> Result<Self, Error> {
        // Read the cursor, positions, immutable rows and any missing dependencies from
        // one snapshot. A failed read or a replaced store cannot become a held item.
        let tx = bound
            .db
            .transaction()
            .map_err(|_| Error::StoreUnavailable)?;
        if let Some(cursor) = before
            && operation_in_goal(&tx, &goal.to_string(), cursor)?.is_none()
        {
            return Err(Error::ReviewUnavailable);
        }
        let rows = tx
            .prepare(
                "SELECT CASE WHEN length(CAST(operation AS BLOB))=36 THEN operation END,
                    CASE WHEN length(CAST(review_digest AS BLOB))=64 THEN review_digest END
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
                                row.get::<_, Option<String>>(1)?,
                            ))
                        },
                    )?
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(|_| Error::StoreUnavailable)?;
        let more = rows.len() > 20;
        let mut last = before;
        let mut selected = Vec::new();
        for row in rows.into_iter().take(20) {
            let (Some(id), Some(review_digest)) = row else {
                return Err(Error::StoreUnavailable);
            };
            let operation_id = Uuid::parse_str(&id).map_err(|_| Error::StoreUnavailable)?;
            if operation_id.to_string() != id
                || last.is_some_and(|previous| previous <= operation_id)
            {
                return Err(Error::StoreUnavailable);
            }
            let operation = Operation {
                operation_id,
                review_digest,
            };
            let stored = lookup_review_row(&tx, &operation)?.ok_or(Error::StoreUnavailable)?;
            if stored.draft.request.selection.goal_id != goal.to_string() {
                return Err(Error::StoreUnavailable);
            }
            let gap = match &stored.draft.section_membership {
                Some(membership) => membership.unavailable_root(&tx, &operation, &stored)?,
                None => {
                    verify_ordinary(&tx, &operation, &stored)?;
                    None
                }
            };
            selected.push((operation, stored, gap));
            last = Some(operation_id);
        }
        tx.commit().map_err(|_| Error::StoreUnavailable)?;
        bound.recheck().map_err(|_| Error::StoreUnavailable)?;

        Ok(Self {
            goal,
            selected,
            witness: bound.witness,
            next_before: if more { last } else { None },
        })
    }

    // Release the Materials connection and guard before reading any confirmed file.
    fn project(self, root: &Path) -> Result<CataloguePage, Error> {
        let reviews = self
            .selected
            .into_iter()
            .map(|(operation, stored, gap)| match gap {
                Some(original) => CatalogueItem::Unavailable {
                    state: "section_unavailable",
                    goal_id: self.goal,
                    operation,
                    content_digest: stored.digest,
                    root: original,
                },
                None => CatalogueItem::Review(Box::new(history_view(root, operation, stored))),
            })
            .collect();
        career_document_db::check_binding(&self.witness, root, FILE)
            .map_err(|_| Error::StoreUnavailable)?;
        Ok(CataloguePage {
            reviews,
            next_before: self.next_before,
        })
    }
}

#[cfg(all(test, unix))]
#[test]
fn catalogue_refuses_replacement_even_with_the_same_bytes_before_publication() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let snapshot =
        Snapshot::read(store(root, true).unwrap().unwrap(), Uuid::new_v4(), None).unwrap();
    let current = root.join(FILE);
    let copy = root.join("replacement.sqlite3");
    std::fs::copy(&current, &copy).unwrap();
    std::fs::rename(copy, &current).unwrap();
    assert!(matches!(
        snapshot.project(root),
        Err(Error::StoreUnavailable)
    ));
}

#[cfg(all(test, target_os = "linux"))]
#[path = "catalogue/local_letter_access.rs"]
mod local_letter_access;
