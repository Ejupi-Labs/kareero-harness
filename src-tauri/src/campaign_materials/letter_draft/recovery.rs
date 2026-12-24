//! Passive recovery and deliberate continuation of an already admitted draft save.
use super::*;

const PAGE_SIZE: usize = 10;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct History {
    pub goal: Uuid,
    pub original: Operation,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub before: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub goal: Uuid,
    pub original: Operation,
    pub request_id: Uuid,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub expected_parent: Option<Uuid>,
    pub wording: Wording,
}

impl History {
    pub(crate) fn original_operation(&self) -> &Operation {
        &self.original
    }
}

impl Request {
    pub(crate) fn original_operation(&self) -> &Operation {
        &self.original
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Page {
    original: Operation,
    goal: Uuid,
    saves: Vec<SaveResult>,
    next_before: Option<String>,
}

#[derive(Serialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Check {
    Unobserved,
    Recorded {
        save: Box<SaveResult>,
        can_continue: bool,
    },
}

fn scoped_original(
    root: &Path,
    goal: Uuid,
    original: &Operation,
    access: OriginalAccess<'_>,
) -> Result<Stored, Error> {
    validate_operation(original)?;
    let retained = access
        .lookup(root, original)?
        .ok_or(Error::ReviewUnavailable)?;
    if retained.draft.request.kind != Kind::Letter
        || retained.draft.request.selection.goal_id != goal.to_string()
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(retained)
}

fn retained_input(
    db: &Connection,
    original: &Operation,
    draft: &Draft,
    id: Uuid,
) -> Result<Option<SaveInput>, Error> {
    if !storage_schema::recognize(db)?.has_letter_drafts() {
        return Ok(None);
    }
    let raw: Option<(Option<String>, Option<String>)> = db
        .query_row(
            "SELECT CASE WHEN length(CAST(original AS BLOB))=36 THEN original END,
                CASE WHEN length(CAST(intent AS BLOB))<=60000 THEN intent END
         FROM letter_draft_saves WHERE request=?",
            [id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| Error::StoreUnavailable)?;
    let Some((stored_original, raw)) = raw else {
        return Ok(None);
    };
    if stored_original.as_deref().ok_or(Error::StoreUnavailable)?
        != original.operation_id.to_string()
    {
        return Err(Error::ReviewUnavailable);
    }
    let input: SaveInput = serde_json::from_str(raw.as_deref().ok_or(Error::StoreUnavailable)?)
        .map_err(|_| Error::StoreUnavailable)?;
    if input.request_id != id
        || !valid_id(id)
        || input.anchor.original != *original
        || !input.anchor.matches(draft)
        || !input.wording.valid()
        || input
            .expected_parent
            .is_some_and(|parent| !valid_id(parent))
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(Some(input))
}

#[cfg(all(test, target_os = "linux"))]
pub(crate) fn history(root: &Path, query: History) -> Result<Page, Error> {
    history_with_access(root, query, OriginalAccess::plain())
}

pub(crate) fn history_with_access(
    root: &Path,
    query: History,
    access: OriginalAccess<'_>,
) -> Result<Page, Error> {
    let retained = scoped_original(root, query.goal, &query.original, access)?;
    let before = query
        .before
        .map(|value| {
            value
                .parse::<i64>()
                .ok()
                .filter(|n| *n > 0 && n.to_string() == value)
                .ok_or(Error::InvalidRequest)
        })
        .transpose()?;
    let (saves, next_before) = super::super::draft_order::read(root, |db| {
        recheck_retained_in(db, &query.original, &retained, access)?;
        if !storage_schema::recognize(db)?.has_letter_drafts() { return Ok((Vec::new(), None)); }
        let mut stmt = db.prepare("SELECT admission,CASE WHEN length(CAST(request AS BLOB))=36 THEN request END
            FROM letter_draft_saves WHERE original=?1 AND (?2 IS NULL OR admission<?2) ORDER BY admission DESC LIMIT ?3")
            .map_err(|_| Error::StoreUnavailable)?;
        let rows = stmt.query_map(params![query.original.operation_id.to_string(), before, PAGE_SIZE as i64 + 1],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))).map_err(|_| Error::StoreUnavailable)?;
        let mut saves = Vec::new();
        let mut last = None;
        for row in rows {
            let (admission, request) = row.map_err(|_| Error::StoreUnavailable)?;
            if admission <= 0 { return Err(Error::StoreUnavailable); }
            if saves.len() == PAGE_SIZE { return Ok((saves, last)); }
            let id = Uuid::parse_str(&request).map_err(|_| Error::StoreUnavailable)?;
            let input = retained_input(db, &query.original, &retained.draft, id)?.ok_or(Error::StoreUnavailable)?;
            let status = recorded_status(db, &input, access)?.ok_or(Error::StoreUnavailable)?;
            saves.push(result(db, &input, &status)?);
            last = Some(admission.to_string());
        }
        Ok((saves, None))
    })?.unwrap_or_default();
    access.recheck()?;
    Ok(Page {
        original: query.original,
        goal: query.goal,
        saves,
        next_before,
    })
}

fn exact(
    db: &Connection,
    query: &Request,
    retained: &Stored,
    access: OriginalAccess<'_>,
) -> Result<Option<(SaveInput, Status)>, Error> {
    recheck_retained_in(db, &query.original, retained, access)?;
    let Some(input) = retained_input(db, &query.original, &retained.draft, query.request_id)?
    else {
        return Ok(None);
    };
    if input.expected_parent != query.expected_parent || input.wording != query.wording {
        return Err(Error::RequestConflict);
    }
    let status = recorded_status(db, &input, access)?.ok_or(Error::StoreUnavailable)?;
    Ok(Some((input, status)))
}

fn current_parent(db: &Connection, input: &SaveInput) -> Result<bool, Error> {
    Ok(
        read_revision(db, &input.anchor.original, None)?.map(|revision| revision.id)
            == input.expected_parent,
    )
}

fn passive(
    root: &Path,
    query: &Request,
    retained: &Stored,
    prove: bool,
    access: OriginalAccess<'_>,
) -> Result<Check, Error> {
    let result = super::super::draft_order::read(root, |db| {
        let Some((input, status)) = exact(db, query, retained, access)? else {
            return Ok(Check::Unobserved);
        };
        let can_continue =
            prove && matches!(status, Status::Pending) && current_parent(db, &input)?;
        Ok(Check::Recorded {
            save: Box::new(result(db, &input, &status)?),
            can_continue,
        })
    })?
    .unwrap_or(Check::Unobserved);
    access.recheck()?;
    Ok(result)
}

fn original_for_request(
    root: &Path,
    query: &Request,
    access: OriginalAccess<'_>,
) -> Result<Stored, Error> {
    if !valid_id(query.request_id)
        || query.expected_parent.is_some_and(|id| !valid_id(id))
        || !query.wording.valid()
    {
        return Err(Error::InvalidRequest);
    }
    scoped_original(root, query.goal, &query.original, access)
}

#[derive(Serialize)]
pub(crate) struct Reply {
    input: Request,
    result: Check,
}

#[cfg(all(test, target_os = "linux"))]
pub(crate) fn check(root: &Path, query: Request) -> Result<Reply, Error> {
    check_with_access(root, query, OriginalAccess::plain())
}

pub(crate) fn check_with_access(
    root: &Path,
    query: Request,
    access: OriginalAccess<'_>,
) -> Result<Reply, Error> {
    let retained = original_for_request(root, &query, access)?;
    let result = with_current(root, &retained.draft, |expires_at| {
        let reply = passive(root, &query, &retained, true, access)?;
        if expires_at <= crate::campaign::now() {
            return Err(Error::StaleEvidence);
        }
        Ok(reply)
    })
    .or_else(|_| passive(root, &query, &retained, false, access))?;
    Ok(Reply {
        input: query,
        result,
    })
}

#[cfg(all(test, target_os = "linux"))]
pub(crate) fn continue_save(root: &Path, query: Request) -> Result<Reply, Error> {
    continue_save_with_access(root, query, OriginalAccess::plain())
}

pub(crate) fn continue_save_with_access(
    root: &Path,
    query: Request,
    access: OriginalAccess<'_>,
) -> Result<Reply, Error> {
    let retained = original_for_request(root, &query, access)?;
    let pending = super::super::draft_order::read(root, |db| {
        Ok(exact(db, &query, &retained, access)?
            .and_then(|(input, status)| matches!(status, Status::Pending).then_some(input)))
    })?
    .flatten();
    let Some(input) = pending else {
        let result = passive(root, &query, &retained, false, access)?;
        return Ok(Reply {
            input: query,
            result,
        });
    };
    let attempt = with_admitted_original(
        root,
        &input,
        &retained,
        |db| {
            let (retained, status) =
                exact(db, &query, &retained, access)?.ok_or(Error::StoreUnavailable)?;
            if retained != input {
                return Err(Error::RequestConflict);
            }
            let save = if matches!(status, Status::Pending) && current_parent(db, &input)? {
                append(db, &input, access)?
            } else {
                result(db, &input, &status)?
            };
            Ok(Check::Recorded {
                save: Box::new(save),
                can_continue: false,
            })
        },
        crate::campaign::now,
        access,
    );
    let result = attempt.or_else(|_| passive(root, &query, &retained, false, access))?;
    Ok(Reply {
        input: query,
        result,
    })
}
