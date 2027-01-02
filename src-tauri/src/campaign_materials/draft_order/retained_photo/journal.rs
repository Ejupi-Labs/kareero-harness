//! One photo edit journal per exact saved CV. All reads run in the caller's
//! Materials snapshot. The head, the edit, the optional new RGB and the removal
//! of the picture which this edit replaces share one commit.
use super::{
    Change, Error, layout_preview,
    recipe::{Decision, Legacy, StoredPhoto},
};
use crate::{
    campaign_materials::{evidence_digest, storage_schema, valid_id},
    store_file::Witness,
};
use cv_photo::Asset;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const LIMIT: usize = 256 * 1024;
type Composition = layout_preview::Input;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Edit {
    version: u8,
    /// Kept in the digest as written; see `graphical_file::Frozen::materials`.
    owner: Witness,
    composition: Composition,
    request: Uuid,
    ordinal: i64,
    predecessor: Option<Uuid>,
    generation: Uuid,
    change: Change,
    choice: Option<StoredPhoto>,
    previous: Option<StoredPhoto>,
    can_undo: bool,
}

impl Edit {
    fn digest(&self) -> Result<String, Error> {
        evidence_digest(&("retained-cv-photo-v1", self)).map_err(|_| Error::StoreUnavailable)
    }
    fn verify(&self) -> Result<(), Error> {
        self.composition
            .validate()
            .map_err(|_| Error::StoreUnavailable)?;
        if self.version != 1
            || !valid_id(self.request)
            || !valid_id(self.generation)
            || self.ordinal < 1
            || self.predecessor.is_none() != (self.ordinal == 1)
            || self
                .predecessor
                .is_some_and(|id| !valid_id(id) || id == self.generation)
            || (!self.can_undo && self.previous.is_some())
        {
            return Err(Error::StoreUnavailable);
        }
        if let Some(value) = self.choice {
            value.info()?;
        }
        if let Some(value) = self.previous {
            value.info()?;
        }
        match &self.change {
            Change::Use { token, mode, crop }
                if valid_id(*token)
                    && self
                        .choice
                        .is_some_and(|v| v.photo.mode == *mode && v.photo.crop == *crop) => {}
            Change::Remove if self.choice.is_none() && self.previous.is_some() && self.can_undo => {
            }
            Change::Clear if self.choice.is_none() && !self.can_undo => (),
            Change::Undo if !self.can_undo => (),
            _ => return Err(Error::StoreUnavailable),
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Snapshot {
    last: Option<Edit>,
}
impl Snapshot {
    pub fn generation(&self) -> Option<Uuid> {
        self.last.as_ref().map(|e| e.generation)
    }
    pub fn choice(&self) -> Option<StoredPhoto> {
        self.last.as_ref().and_then(|e| e.choice)
    }
    pub fn previous(&self) -> Result<Option<StoredPhoto>, Error> {
        self.last
            .as_ref()
            .filter(|e| e.can_undo)
            .map(|e| e.previous)
            .ok_or(Error::ReviewUnavailable)
    }
    /// Whether the latest edit is still this removal of the picture.
    pub fn is_removal(&self, generation: Uuid) -> bool {
        self.last
            .as_ref()
            .is_some_and(|e| e.generation == generation && e.change == Change::Remove)
    }
    /// The picture of the latest edit and the one Undo returns to.
    fn readable(&self) -> [Option<StoredPhoto>; 2] {
        let choice = self.choice();
        [choice, self.previous().ok().flatten()]
    }
    pub fn decision(&self) -> Decision {
        match self.generation() {
            None => Decision::Original(Legacy::Off),
            Some(generation) => Decision::Edited {
                generation,
                choice: self.choice().map(|v| v.photo),
            },
        }
    }
    pub fn expect(&self, expected: Option<Uuid>) -> Result<(), Error> {
        if self.generation() == expected {
            Ok(())
        } else {
            Err(Error::StaleRevision)
        }
    }
    /// A missing original is distinct from a request owned by a different
    /// change, an older generation or a different CV.
    pub fn checked(
        &self,
        db: &Connection,
        input: &Composition,
        request: Uuid,
        expected: Option<Uuid>,
    ) -> Result<bool, Error> {
        if let Some(edit) = self.last.as_ref().filter(|e| e.request == request) {
            return if edit.composition == *input && edit.predecessor == expected {
                Ok(true)
            } else {
                Err(Error::RequestConflict)
            };
        }
        self.expect(expected)?;
        vacant(db, request)?;
        Ok(false)
    }
}

pub(super) fn vacant(db: &Connection, id: Uuid) -> Result<(), Error> {
    storage_schema::require_no_graphical_review(db, id)?;
    storage_schema::require_no_other_graphical_owner(db, id)
}

pub(super) fn load(db: &Connection, input: &Composition) -> Result<Snapshot, Error> {
    if !storage_schema::recognize(db)?.has_photo_choices() {
        return Ok(Snapshot::default());
    }
    let snapshot = latest(db, &input.draft_id().to_string())?;
    if snapshot
        .last
        .as_ref()
        .is_some_and(|e| e.composition.document() != input.document())
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(snapshot)
}

/// The verified latest edit of one CV, read from a store which holds photo choices.
fn latest(db: &Connection, id: &str) -> Result<Snapshot, Error> {
    let head:Option<(i64,String,String)>=db.query_row(
        "SELECT ordinal,CASE WHEN length(request)=36 THEN request END,CASE WHEN length(digest)=64 THEN digest END
        FROM cv_photo_heads WHERE draft=?",[&id],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?)))
        .optional().map_err(|_|Error::StoreUnavailable)?;
    let limit = i64::try_from(LIMIT).map_err(|_| Error::StoreUnavailable)?;
    let latest:Option<(i64,String,String,String,String)>=db.query_row(
        "SELECT ordinal,CASE WHEN length(request)=36 THEN request END,CASE WHEN length(digest)=64 THEN digest END,
        CASE WHEN length(generation)=36 THEN generation END,CASE WHEN length(CAST(record AS BLOB))<=?2 THEN record END
        FROM cv_photo_edits WHERE draft=?1 ORDER BY ordinal DESC LIMIT 1",params![id,limit],
        |row|Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?))).optional().map_err(|_|Error::StoreUnavailable)?;
    let Some((ordinal, request, digest, generation, raw)) = latest else {
        return if head.is_none() {
            Ok(Snapshot::default())
        } else {
            Err(Error::StoreUnavailable)
        };
    };
    let edit: Edit = serde_json::from_str(&raw).map_err(|_| Error::StoreUnavailable)?;
    edit.verify()?;
    if edit.composition.draft_id().to_string() != id
        || serde_json::to_string(&edit).map_err(|_| Error::StoreUnavailable)? != raw
        || edit.request.to_string() != request
        || edit.ordinal != ordinal
        || edit.generation.to_string() != generation
        || edit.digest()? != digest
        || head != Some((ordinal, request, digest))
    {
        return Err(Error::StoreUnavailable);
    }
    if let Some(parent) = edit.predecessor {
        let linked:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM cv_photo_edits WHERE draft=?1 AND ordinal=?2 AND generation=?3)",
            params![id,ordinal-1,parent.to_string()],|row|row.get(0)).map_err(|_|Error::StoreUnavailable)?;
        if !linked {
            return Err(Error::StoreUnavailable);
        }
    }
    Ok(Snapshot { last: Some(edit) })
}

/// An absent or damaged RGB buffer is a recoverable loss. Broken document or
/// database identity remains an error and never unlocks the clear action.
pub(super) fn asset(
    db: &Connection,
    input: &Composition,
    choice: StoredPhoto,
) -> Result<Option<Asset>, Error> {
    let info = choice.info()?;
    let size =
        i64::from(info.oriented_dimensions.width) * i64::from(info.oriented_dimensions.height) * 3;
    let row:Option<(String,Option<Vec<u8>>)>=db.query_row(
        "SELECT CASE WHEN length(draft)=36 THEN draft END, CASE WHEN length(rgb)=?2 THEN rgb END FROM cv_photo_assets WHERE asset=?1",
        params![choice.photo.asset_id.to_string(),size],|row|Ok((row.get(0)?,row.get(1)?)))
        .optional().map_err(|_|Error::StoreUnavailable)?;
    let Some((draft, rgb)) = row else {
        return Ok(None);
    };
    if draft != input.draft_id().to_string() {
        return Err(Error::StoreUnavailable);
    }
    Ok(rgb.and_then(|rgb| Asset::restore(info, rgb).ok()))
}

/// Delete what this change replaces: a picture which the edit before could
/// show and this one cannot. A new crop keeps the identity of its picture.
/// Older pictures of earlier versions are left for the clean-up, one by one.
fn delete_replaced(
    db: &Connection,
    draft: &str,
    before: [Option<StoredPhoto>; 2],
    kept: [Option<StoredPhoto>; 2],
) -> Result<(), Error> {
    for old in before.into_iter().flatten() {
        let asset = old.photo.asset_id;
        if kept.iter().flatten().all(|p| p.photo.asset_id != asset) {
            db.execute(
                "DELETE FROM cv_photo_assets WHERE draft=?1 AND asset=?2",
                params![draft, asset.to_string()],
            )
            .map_err(|_| Error::StoreUnavailable)?;
        }
    }
    Ok(())
}

/// A CV which holds a picture that nothing can read again, and its latest edit.
pub(super) struct Leftover {
    pub draft: Uuid,
    generation: Uuid,
}

/// Every CV with such a picture. A CV whose record cannot be read is not one of them.
pub(super) fn leftovers(db: &Connection) -> Result<Vec<Leftover>, Error> {
    if !storage_schema::recognize(db)?.has_photo_choices() {
        return Ok(Vec::new());
    }
    let drafts: Vec<String> = db
        .prepare("SELECT DISTINCT draft FROM cv_photo_assets WHERE length(draft)=36")
        .and_then(|mut rows| rows.query_map([], |row| row.get(0))?.collect())
        .map_err(|_| Error::StoreUnavailable)?;
    let mut found = Vec::new();
    for id in drafts {
        let (Ok(draft), Ok(snapshot)) = (Uuid::parse_str(&id), latest(db, &id)) else {
            continue;
        };
        let Some(generation) = snapshot.generation() else {
            continue;
        };
        let [choice, undo] = snapshot
            .readable()
            .map(|photo| photo.map(|p| p.photo.asset_id.to_string()));
        let unused: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM cv_photo_assets WHERE draft=?1 AND asset IS NOT ?2 AND asset IS NOT ?3)",
                params![id, choice, undo],
                |row| row.get(0),
            )
            .map_err(|_| Error::StoreUnavailable)?;
        if unused {
            found.push(Leftover { draft, generation });
        }
    }
    Ok(found)
}

/// Delete one unused picture, if the CV's latest edit is still the one which was found.
pub(super) fn delete_leftover(db: &Connection, leftover: &Leftover) -> Result<bool, Error> {
    let id = leftover.draft.to_string();
    let snapshot = latest(db, &id)?;
    if snapshot.generation() != Some(leftover.generation) {
        return Ok(false);
    }
    delete_one(db, &id, snapshot.readable(), None)
}

/// Delete one picture of a CV whose latest edit is still this removal. The one
/// which Undo returns to leaves last.
pub(super) fn delete_removed(
    db: &Connection,
    input: &Composition,
    generation: Uuid,
) -> Result<bool, Error> {
    let snapshot = load(db, input)?;
    if !snapshot.is_removal(generation) {
        return Ok(false);
    }
    let last = snapshot.previous()?;
    delete_one(db, &input.draft_id().to_string(), [None, None], last)
}

fn delete_one(
    db: &Connection,
    draft: &str,
    kept: [Option<StoredPhoto>; 2],
    last: Option<StoredPhoto>,
) -> Result<bool, Error> {
    let [choice, undo] = kept.map(|photo| photo.map(|p| p.photo.asset_id.to_string()));
    let last = last.map(|p| p.photo.asset_id.to_string());
    let deleted = db
        .execute(
            "DELETE FROM cv_photo_assets WHERE asset=(SELECT asset FROM cv_photo_assets
             WHERE draft=?1 AND asset IS NOT ?2 AND asset IS NOT ?3 ORDER BY asset IS ?4 LIMIT 1)",
            params![draft, choice, undo, last],
        )
        .map_err(|_| Error::StoreUnavailable)?;
    Ok(deleted == 1)
}

pub(super) struct Accepted<'a> {
    pub request: Uuid,
    pub change: Change,
    pub choice: Option<StoredPhoto>,
    pub capture: Option<&'a Asset>,
    pub allow_undo: bool,
}
impl Snapshot {
    pub fn commit(
        self,
        db: &Connection,
        owner: Witness,
        input: &Composition,
        accepted: Accepted<'_>,
    ) -> Result<Self, Error> {
        let Accepted {
            request,
            change,
            choice,
            capture,
            allow_undo,
        } = accepted;
        vacant(db, request)?;
        let ordinal = self
            .last
            .as_ref()
            .map_or(0, |e| e.ordinal)
            .checked_add(1)
            .ok_or(Error::StoreUnavailable)?;
        let edit = Edit {
            version: 1,
            owner,
            composition: input.clone(),
            request,
            ordinal,
            predecessor: self.generation(),
            generation: Uuid::new_v4(),
            change,
            choice,
            previous: self.choice().filter(|_| allow_undo),
            can_undo: allow_undo,
        };
        edit.verify()?;
        let raw = serde_json::to_string(&edit).map_err(|_| Error::StoreUnavailable)?;
        if raw.len() > LIMIT {
            return Err(Error::InvalidRequest);
        }
        let digest = edit.digest()?;
        let id = input.draft_id().to_string();
        storage_schema::enable_photo_choices(db)?;
        delete_replaced(db, &id, self.readable(), [edit.choice, edit.previous])?;
        if let Some(pixels) = capture {
            let retained = choice.ok_or(Error::ReviewUnavailable)?;
            if *pixels.info() != retained.info()? {
                return Err(Error::StoreUnavailable);
            }
            db.execute(
                "INSERT INTO cv_photo_assets(asset,draft,rgb) VALUES(?,?,?)",
                params![retained.photo.asset_id.to_string(), id, pixels.rgb()],
            )
            .map_err(|_| Error::StoreUnavailable)?;
        }
        db.execute("INSERT INTO cv_photo_edits(request,draft,ordinal,generation,digest,record) VALUES(?,?,?,?,?,?)",
            params![request.to_string(),id,ordinal,edit.generation.to_string(),digest,raw]).map_err(|_|Error::StoreUnavailable)?;
        let changed=if let Some(previous)=self.last{
            db.execute("UPDATE cv_photo_heads SET ordinal=?1,request=?2,digest=?3 WHERE draft=?4 AND ordinal=?5 AND request=?6 AND digest=?7",
                params![ordinal,request.to_string(),digest,id,previous.ordinal,previous.request.to_string(),previous.digest()?])
        }else{
            db.execute("INSERT INTO cv_photo_heads(draft,ordinal,request,digest) VALUES(?,?,?,?)",params![id,ordinal,request.to_string(),digest])
        }.map_err(|_|Error::StoreUnavailable)?;
        if changed != 1 {
            return Err(Error::StaleRevision);
        }
        let result = load(db, input)?;
        if result.last.as_ref() != Some(&edit) {
            return Err(Error::StoreUnavailable);
        }
        Ok(result)
    }
}
