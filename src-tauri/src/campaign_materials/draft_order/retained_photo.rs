//! One photo belongs to an exact saved draft. Only a confirmed edit may
//! change Materials. A chooser owns a short-lived native capture, never a path.
use super::{Error, graphical_file, layout_preview, read_with_store, require_current_authority};
use crate::{
    campaign_materials::{Reviews, required_option, valid_id},
    store_file::Witness,
};
use cv_photo::Asset;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};
use uuid::Uuid;

mod journal;
mod recipe;
mod unused_pages;
use journal::Snapshot;
pub(super) use recipe::{Decision, Evidence};
use recipe::{Mode, Photo, Square, StoredPhoto};
#[cfg(test)]
pub(crate) use unused_pages::answer_free_room;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    Use {
        token: Uuid,
        mode: Mode,
        crop: Square,
    },
    Remove,
    Undo,
    Clear,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    Choose,
    Edit,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    Open,
    Stage {
        #[serde(deserialize_with = "required_option")]
        generation: Option<Uuid>,
        source: Source,
    },
    Change {
        #[serde(deserialize_with = "required_option")]
        generation: Option<Uuid>,
        request_id: Uuid,
        change: Change,
    },
    Check {
        #[serde(deserialize_with = "required_option")]
        generation: Option<Uuid>,
        request_id: Uuid,
    },
    Cancel {
        token: Uuid,
    },
    Retire,
    /// The page which said what is still kept after this removal was left.
    Finish {
        generation: Uuid,
    },
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Input {
    editor_id: Uuid,
    composition: layout_preview::Input,
    action: Action,
}
impl Input {
    pub(crate) fn parse(value: &Value) -> Result<Self, Error> {
        if serde_json::to_vec(value)
            .map_err(|_| Error::InvalidRequest)?
            .len()
            > 128 * 1024
        {
            return Err(Error::InvalidRequest);
        }
        let input = Self::deserialize(value).map_err(|_| Error::InvalidRequest)?;
        if serde_json::to_value(&input).map_err(|_| Error::InvalidRequest)? != *value
            || !valid_id(input.editor_id)
        {
            return Err(Error::InvalidRequest);
        }
        input.composition.validate()?;
        let valid = match input.action {
            Action::Open | Action::Retire => true,
            Action::Cancel { token } => valid_id(token),
            Action::Finish { generation } => valid_id(generation),
            Action::Stage { generation, .. } => generation.is_none_or(valid_id),
            Action::Check {
                generation,
                request_id,
            } => generation.is_none_or(valid_id) && valid_id(request_id),
            Action::Change {
                generation,
                request_id,
                change,
            } => {
                generation.is_none_or(valid_id)
                    && valid_id(request_id)
                    && match change {
                        Change::Use { token, .. } => valid_id(token),
                        _ => true,
                    }
            }
        };
        if !valid {
            return Err(Error::InvalidRequest);
        }
        Ok(input)
    }
    pub(crate) fn chooses_file(&self) -> bool {
        matches!(
            self.action,
            Action::Stage {
                source: Source::Choose,
                ..
            }
        )
    }
    pub(crate) fn reply(&self, result: Value) -> Value {
        json!({"editorId":self.editor_id,"composition":self.composition,"action":self.action,"result":result})
    }
}

struct Pending {
    generation: Option<Uuid>,
    token: Uuid,
    photo: Photo,
    capture: Option<Asset>,
}
impl Pending {
    fn present(&self, asset: &Asset) -> Result<Value, Error> {
        Ok(json!({"token":self.token,"photo":self.photo,"previewPng":recipe::preview(asset)?}))
    }
}
struct Editor {
    id: Uuid,
    path: PathBuf,
    owner: Witness,
    input: layout_preview::Input,
    choosing: Option<Uuid>,
    pending: Option<Pending>,
}
impl Editor {
    fn matches(&self, path: &Path, input: &Input) -> bool {
        self.id == input.editor_id && self.path == path && self.input == input.composition
    }
}
#[derive(Default)]
struct Desk {
    editor: Option<Editor>,
    retired: VecDeque<Uuid>,
}
impl Desk {
    fn retire(&mut self, id: Uuid) {
        if self.editor.as_ref().is_some_and(|e| e.id == id) {
            self.editor = None
        }
        if self.retired.len() == 128 {
            self.retired.pop_front();
        }
        self.retired.push_back(id);
    }
    fn exact(&mut self, path: &Path, input: &Input) -> Result<&mut Editor, Error> {
        self.editor
            .as_mut()
            .filter(|e| e.matches(path, input))
            .ok_or(Error::StaleParent)
    }
}
#[derive(Default)]
pub(crate) struct PhotoEditor {
    desk: Mutex<Desk>,
    page: AtomicU64,
    /// Only one filling of unused pages runs at a time.
    filling: Mutex<()>,
    /// A change was refused, and what it may have left is not filled yet.
    refused: AtomicBool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Page(u64);

impl PhotoEditor {
    /// Capture before dispatch. An old Open can still be queued when a new
    /// document replaces the page and creates its own editor.
    pub(crate) fn page(&self) -> Page {
        Page(self.page.load(Ordering::Acquire))
    }

    pub(crate) fn require_page(&self, page: Page) -> Result<(), Error> {
        if self.page() != page {
            return Err(Error::StaleParent);
        }
        Ok(())
    }

    fn current_desk(&self, page: Page) -> Result<MutexGuard<'_, Desk>, Error> {
        let desk = self.desk.lock().map_err(|_| Error::StoreUnavailable)?;
        self.require_page(page)?;
        Ok(desk)
    }

    pub(crate) fn page_replaced(&self) {
        let mut desk = self
            .desk
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.page.fetch_add(1, Ordering::Release);
        if let Some(editor) = desk.editor.take() {
            desk.retire(editor.id);
        }
    }
}

/// A public preview may contain only the metadata-free bounded derivative.
/// A missing buffer blocks both Review and Save, not the retained source text.
fn state(
    db: &Connection,
    input: &layout_preview::Input,
    mut composition: layout_preview::Composition,
    snapshot: &Snapshot,
) -> Result<Value, Error> {
    let generation = snapshot.generation();
    let mut preview = None;
    if let Some(choice) = snapshot.choice() {
        let Some(pixels) = journal::asset(db, input, choice)? else {
            return Ok(json!({"outcome":"missing","generation":generation,"canUndo":false}));
        };
        recipe::compose(input, &mut composition, choice, &pixels)?;
        preview = Some(recipe::preview(&pixels)?);
    }
    let can_undo = match snapshot.previous() {
        Ok(Some(previous)) => journal::asset(db, input, previous)?.is_some(),
        Ok(None) => true,
        Err(_) => false,
    };
    Ok(
        json!({"outcome":"ready","generation":generation,"photo":snapshot.choice().map(|s|s.photo),
        "previewPng":preview,"canUndo":can_undo,"contentDigest":composition.content_digest,
        "byteLength":composition.byte_length}),
    )
}

fn inspect<T>(
    root: &Path,
    input: &layout_preview::Input,
    expected: Option<Witness>,
    read: impl FnOnce(&Connection, Witness, layout_preview::Composition, Snapshot) -> Result<T, Error>,
) -> Result<T, Error> {
    layout_preview::with_current(root, input, |selected, expiry| {
        let result = read_with_store(root, |db, store| {
            let owner = store.witness().map_err(|_| Error::StoreUnavailable)?;
            if expected.is_some_and(|old| old != owner) {
                return Err(Error::StaleParent);
            }
            let current = layout_preview::compose_current(root, db, input, selected)?;
            let snapshot = journal::load(db, input)?;
            read(db, owner, current, snapshot)
        })?
        .ok_or(Error::ReviewUnavailable)?;
        require_current_authority(expiry, crate::campaign::now())?;
        Ok(result)
    })
}

/// Check the active generation and pixels again inside the review or fresh
/// claim transaction. An already claimed file never passes through this path.
pub(super) fn include_confirmed(
    db: &Connection,
    input: &layout_preview::Input,
    decision: Decision,
    current: &mut layout_preview::Composition,
) -> Result<Option<Evidence>, Error> {
    let snapshot = journal::load(db, input)?;
    if snapshot.decision() != decision {
        return Err(Error::StaleRevision);
    }
    let Some(choice) = snapshot.choice() else {
        return Ok(None);
    };
    let asset = journal::asset(db, input, choice)?.ok_or(Error::ReviewUnavailable)?;
    recipe::compose(input, current, choice, &asset).map(Some)
}

#[derive(Clone)]
pub(crate) struct Ticket {
    page: Page,
    request: Input,
    attempt: Uuid,
    generation: Option<Uuid>,
}
impl Ticket {
    pub(crate) fn current(&self, reviews: &Reviews, path: &Path) -> bool {
        reviews.photo_editor.desk.try_lock().is_ok_and(|desk| {
            reviews.photo_editor.page() == self.page
                && desk.editor.as_ref().is_some_and(|e| {
                    e.matches(path, &self.request) && e.choosing == Some(self.attempt)
                })
        })
    }
}

pub(crate) fn begin_choice(
    reviews: &Reviews,
    root: &Path,
    input: Input,
    page: Page,
) -> Result<Ticket, Error> {
    let Action::Stage {
        source: Source::Choose,
        generation,
    } = input.action
    else {
        return Err(Error::InvalidRequest);
    };
    let mut desk = reviews.photo_editor.current_desk(page)?;
    let editor = desk.exact(root, &input)?;
    if editor.pending.is_some() || editor.choosing.is_some() {
        return Err(Error::RequestConflict);
    }
    inspect(
        root,
        &input.composition,
        Some(editor.owner),
        |_, _, _, snapshot| snapshot.expect(generation),
    )?;
    let attempt = Uuid::new_v4();
    editor.choosing = Some(attempt);
    Ok(Ticket {
        page,
        request: input,
        attempt,
        generation,
    })
}

pub(crate) fn finish_choice(
    reviews: &Reviews,
    root: &Path,
    ticket: Ticket,
    asset: Option<Asset>,
) -> Result<Value, Error> {
    let mut desk = reviews.photo_editor.current_desk(ticket.page)?;
    let editor = desk.exact(root, &ticket.request)?;
    if editor.choosing != Some(ticket.attempt) {
        return Err(Error::StaleParent);
    }
    editor.choosing = None;
    let Some(asset) = asset else {
        return Ok(Value::Null);
    };
    let stage = Pending {
        generation: ticket.generation,
        token: Uuid::new_v4(),
        photo: Photo::captured(&asset),
        capture: Some(asset),
    };
    let result = inspect(
        root,
        &editor.input,
        Some(editor.owner),
        |_, _, _, snapshot| {
            snapshot.expect(ticket.generation)?;
            stage.present(stage.capture.as_ref().ok_or(Error::StoreUnavailable)?)
        },
    )?;
    editor.pending = Some(stage);
    Ok(result)
}

fn change(
    root: &Path,
    editor: &mut Editor,
    generation: Option<Uuid>,
    request: Uuid,
    change: Change,
) -> Result<Value, Error> {
    let input = &editor.input;
    let result = layout_preview::with_current(root, input, |selected, expiry| {
        graphical_file::write(root, |db, owner| {
            if owner != editor.owner {
                return Err(Error::StaleParent);
            }
            let current = layout_preview::compose_current(root, db, input, selected)?;
            let previous = journal::load(db, input)?;
            previous.expect(generation)?;
            let old = previous.choice();
            let missing = match old {
                Some(photo) => journal::asset(db, input, photo)?.is_none(),
                None => false,
            };
            let (choice, capture, allow_undo) = match change {
                Change::Use { token, mode, crop } => {
                    let pending = editor
                        .pending
                        .as_ref()
                        .filter(|p| p.token == token && p.generation == generation)
                        .ok_or(Error::StaleRevision)?;
                    let mut image = pending.photo;
                    image.mode = mode;
                    image.crop = crop;
                    image.validate()?;
                    let choice = if let Some(source) = pending.capture.as_ref() {
                        StoredPhoto::new(image, source)
                    } else {
                        let prior = old
                            .filter(|p| p.photo == pending.photo && !missing)
                            .ok_or(Error::StaleRevision)?;
                        prior.reframed(image)
                    };
                    (Some(choice), pending.capture.as_ref(), !missing)
                }
                Change::Undo if editor.pending.is_none() && !missing => {
                    let restored = previous.previous()?;
                    if let Some(photo) = restored
                        && journal::asset(db, input, photo)?.is_none()
                    {
                        return Err(Error::ReviewUnavailable);
                    }
                    (restored, None, false)
                }
                Change::Remove if editor.pending.is_none() && old.is_some() && !missing => {
                    (None, None, true)
                }
                Change::Clear if editor.pending.is_none() && missing => (None, None, false),
                _ => return Err(Error::ReviewUnavailable),
            };
            let accepted = journal::Accepted {
                request,
                change,
                choice,
                capture,
                allow_undo,
            };
            let next = previous.commit(db, owner, input, accepted)?;
            graphical_file::unsaved::remove_earlier(db, input, None)?;
            let answer = state(db, input, current, &next)?;
            if answer["outcome"] != "ready" {
                return Err(Error::StoreUnavailable);
            }
            Ok((answer, Some(expiry)))
        })
    })?;
    editor.pending = None;
    Ok(result)
}

/// Each kept picture leaves in a save of its own, and unused pages are filled
/// in portions. Another process waits for this store for a limited time only,
/// so it gets a turn between two such saves.
const BETWEEN_SAVES: Duration = Duration::from_millis(150);

/// One small save of its own, which tells what its caller asks about it.
fn in_one_save(
    root: &Path,
    save: impl FnOnce(&Connection) -> Result<bool, Error>,
) -> Result<bool, Error> {
    graphical_file::write(root, |db, _| Ok((save(db)?, None)))
}

/// Fill with zeros what a refused or stopped change left in unused pages, and
/// take the rows which did it out again. It writes only when there is
/// something to fill or to take out.
fn fill_unused_pages(reviews: &Reviews, root: &Path) -> Result<(), Error> {
    let _only = reviews
        .photo_editor
        .filling
        .lock()
        .map_err(|_| Error::StoreUnavailable)?;
    if read_with_store(root, |db, _| unused_pages::wanted(db))? != Some(true) {
        return Ok(());
    }
    // The rows which were added leave again, also when no more could be.
    let filled = save_until_done(root, |db| unused_pages::fill(db, root));
    save_until_done(root, unused_pages::remove_one)?;
    filled
}

/// Saves of the same kind, until one tells that no other follows.
fn save_until_done(
    root: &Path,
    step: impl Fn(&Connection) -> Result<bool, Error>,
) -> Result<(), Error> {
    let result = loop {
        match in_one_save(root, &step) {
            Ok(true) => std::thread::sleep(BETWEEN_SAVES),
            other => break other.map(drop),
        }
    };
    std::thread::sleep(BETWEEN_SAVES);
    result
}

/// Fill what a refused change or review left, until that once succeeds.
pub(super) fn fill_after_refusal(reviews: &Reviews, root: &Path, refused_now: bool) {
    let refused = &reviews.photo_editor.refused;
    if refused_now {
        refused.store(true, Ordering::Release);
    }
    if refused.load(Ordering::Acquire) && fill_unused_pages(reviews, root).is_ok() {
        refused.store(false, Ordering::Release);
    }
}

/// Delete what is kept for a removal, and the files of reviews which were never
/// saved and hold a photo. Without this, Undo keeps working and the next visit
/// says again what is kept.
fn finish_removal(
    reviews: &Reviews,
    root: &Path,
    request: &Input,
    generation: Uuid,
) -> Result<(), Error> {
    let input = &request.composition;
    // A visit without a removal or a picture to delete writes nothing.
    let removal = read_with_store(root, |db, _| {
        Ok(journal::load(db, input)?.is_removal(generation))
    })?;
    if removal != Some(true) {
        return Ok(());
    }
    loop {
        {
            let desk = reviews
                .photo_editor
                .desk
                .lock()
                .map_err(|_| Error::StoreUnavailable)?;
            // Someone who has already come back keeps what is left for now.
            let returned = desk.editor.as_ref().is_some_and(|e| {
                e.id != request.editor_id && e.input.draft_id() == input.draft_id()
            });
            let one_more = |db: &Connection| {
                Ok(journal::delete_removed(db, input, generation)?
                    || journal::load(db, input)?.is_removal(generation)
                        && graphical_file::unsaved::remove_one_with_photo(db, input)?)
            };
            if returned || !in_one_save(root, one_more)? {
                return Ok(());
            }
        }
        // An editor can open here, as the lock is free.
        std::thread::sleep(BETWEEN_SAVES);
    }
}

/// Delete the pictures which earlier versions left and nothing can read again,
/// then fill what a stopped change left behind. Whatever cannot be read or
/// saved now is tried again at a later start.
pub(crate) fn clear_leftovers(reviews: &Reviews, root: &Path) {
    let found = read_with_store(root, |db, _| journal::leftovers(db));
    for leftover in found.ok().flatten().unwrap_or_default() {
        loop {
            let deleted = {
                let Ok(desk) = reviews.photo_editor.desk.lock() else {
                    return;
                };
                if desk
                    .editor
                    .as_ref()
                    .is_some_and(|e| e.input.draft_id() == leftover.draft)
                {
                    false
                } else {
                    in_one_save(root, |db| journal::delete_leftover(db, &leftover)).unwrap_or(false)
                }
            };
            if !deleted {
                break;
            }
            std::thread::sleep(BETWEEN_SAVES);
        }
    }
    remove_unsaved_files(reviews, root);
    // A full disk or a busy store refuses no start: a later one tries again.
    let _ = fill_unused_pages(reviews, root);
}

/// Empty the Word files of reviews which were never saved, one in each save.
fn remove_unsaved_files(reviews: &Reviews, root: &Path) {
    let found = read_with_store(root, |db, _| graphical_file::unsaved::files(db, None));
    for file in found.ok().flatten().unwrap_or_default() {
        let removed = {
            let Ok(desk) = reviews.photo_editor.desk.lock() else {
                return;
            };
            let open = desk
                .editor
                .as_ref()
                .is_some_and(|e| e.input.draft_id() == file.draft);
            !open
                && !reviews.graphical_presented.shows(file.operation)
                && in_one_save(root, |db| {
                    graphical_file::unsaved::remove(db, file.operation)
                })
                .unwrap_or(false)
        };
        if removed {
            std::thread::sleep(BETWEEN_SAVES);
        }
    }
}

pub(crate) fn handle(
    reviews: &Reviews,
    root: &Path,
    input: Input,
    page: Page,
) -> Result<Value, Error> {
    let mut desk = reviews.photo_editor.current_desk(page)?;
    let composition = &input.composition;
    match input.action {
        Action::Open => {
            if desk.retired.contains(&input.editor_id) {
                return Err(Error::StaleParent);
            }
            let (owner, answer) =
                inspect(root, composition, None, |db, owner, current, snapshot| {
                    Ok((owner, state(db, composition, current, &snapshot)?))
                })?;
            if let Some(previous) = desk.editor.take()
                && previous.id != input.editor_id
            {
                desk.retire(previous.id);
            }
            desk.editor = Some(Editor {
                id: input.editor_id,
                path: root.to_path_buf(),
                owner,
                input: input.composition,
                choosing: None,
                pending: None,
            });
            Ok(answer)
        }
        Action::Retire => {
            if desk
                .editor
                .as_ref()
                .is_some_and(|e| e.id == input.editor_id && !e.matches(root, &input))
            {
                return Err(Error::StaleParent);
            }
            desk.retire(input.editor_id);
            Ok(Value::Null)
        }
        Action::Finish { generation } => {
            // The deletion takes the lock for one picture at a time.
            drop(desk);
            finish_removal(reviews, root, &input, generation)?;
            Ok(Value::Null)
        }
        Action::Change {
            generation,
            request_id,
            change: edit,
        } => {
            let editor = desk.exact(root, &input)?;
            if editor.choosing.is_some() {
                return Err(Error::RequestConflict);
            }
            let result = change(root, editor, generation, request_id, edit);
            // The filling needs no editor, and holds the store by itself.
            drop(desk);
            fill_after_refusal(reviews, root, result.is_err());
            result
        }
        action => {
            let editor = desk.exact(root, &input)?;
            if editor.choosing.is_some() {
                return Err(Error::RequestConflict);
            }
            match action {
                Action::Stage {
                    source: Source::Edit,
                    generation,
                } if editor.pending.is_none() => {
                    let (stage, answer) = inspect(
                        root,
                        composition,
                        Some(editor.owner),
                        |db, _, _, snapshot| {
                            snapshot.expect(generation)?;
                            let photo = snapshot.choice().ok_or(Error::ReviewUnavailable)?;
                            let asset = journal::asset(db, composition, photo)?
                                .ok_or(Error::ReviewUnavailable)?;
                            let stage = Pending {
                                generation,
                                token: Uuid::new_v4(),
                                photo: photo.photo,
                                capture: None,
                            };
                            let answer = stage.present(&asset)?;
                            Ok((stage, answer))
                        },
                    )?;
                    editor.pending = Some(stage);
                    Ok(answer)
                }
                Action::Cancel { token }
                    if editor.pending.as_ref().is_some_and(|p| p.token == token) =>
                {
                    editor.pending = None;
                    Ok(Value::Null)
                }
                Action::Check {
                    generation,
                    request_id,
                } => {
                    let result = inspect(
                        root,
                        composition,
                        Some(editor.owner),
                        |db, _, current, snapshot| {
                            if !snapshot.checked(db, composition, request_id, generation)? {
                                return Ok(Value::Null);
                            }
                            state(db, composition, current, &snapshot)
                        },
                    )?;
                    if !result.is_null() {
                        editor.pending = None
                    }
                    Ok(result)
                }
                _ => Err(Error::InvalidRequest),
            }
        }
    }
}
