//! A folder stays native and can only be used with the same original selection.
use super::{
    FrozenScope, Observation, Original, Reference, Role, StoreFile, check_sources, input,
    packet_saved_cv, valid_id,
};
use crate::campaign_document_packet::word_copy_folder::{Folder, Outcome, Refused};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

const CHOICE_LIFETIME: Duration = Duration::from_secs(120);

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ReviewInput {
    reference: Reference,
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Save,
    Check,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Selection {
    reference: Reference,
    letter_index: Option<usize>,
    action: Action,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Finish {
    reference: Reference,
    letter_index: Option<usize>,
    action: Action,
    ticket: Uuid,
}

fn unavailable() -> Value {
    json!({"state":"unavailable"})
}

// Only a unique, separately generated letter can be offered. Never substitute
// a similarly named attachment, or infer the content from today's draft.
fn letter(root: &Path, reference: &Reference) -> Option<(usize, Original)> {
    let binding = &reference.packet.binding;
    let mut letters = binding
        .members
        .iter()
        .enumerate()
        .filter(|(_, member)| member.role == Role::CoverLetter);
    let (index, member) = letters.next()?;
    if letters.next().is_some() {
        return None;
    }
    let scope = FrozenScope {
        campaign_id: reference.entry.campaign_id,
        assessment_id: binding.assessment_id,
        selection: &binding.selection,
        eligibility: &binding.eligibility,
        source: &binding.source,
        permits_edited_cv: false,
    };
    Some((
        index,
        packet_saved_cv::read_letter(root, scope, member).ok()?,
    ))
}

struct Sources {
    root: PathBuf,
    witnesses: Vec<StoreFile>,
    reference: Reference,
    cv: Original,
    letter: Option<(usize, Original)>,
}

impl Sources {
    fn open(root: &Path, reference: Reference, include_letter: bool) -> Result<Self, ()> {
        reference.validate().map_err(|_| ())?;
        let observed = Observation::new(root, reference).map_err(|_| ())?;
        let selected = if include_letter {
            letter(root, &observed.reference)
        } else {
            None
        };
        let sources = Self {
            root: root.to_owned(),
            witnesses: observed.sources,
            reference: observed.reference,
            cv: observed.original,
            letter: selected,
        };
        sources.current().then_some(sources).ok_or(())
    }

    fn letter_index(&self) -> Option<usize> {
        self.letter.as_ref().map(|(index, _)| *index)
    }

    fn current(&self) -> bool {
        check_sources(&self.root, &self.witnesses).is_ok()
            && self
                .reference
                .resolve(&self.root)
                .is_ok_and(|cv| self.cv.same(&cv))
            && self.letter.as_ref().is_none_or(|(index, original)| {
                letter(&self.root, &self.reference)
                    .is_some_and(|(current, held)| current == *index && original.same(&held))
            })
            && check_sources(&self.root, &self.witnesses).is_ok()
    }

    fn packet(&self) -> Uuid {
        self.reference.packet.operation.packet_version_id
    }
}

#[derive(Clone, Default)]
pub(crate) struct Owner(Arc<Mutex<Slot>>);

#[derive(Default)]
enum Slot {
    #[default]
    Idle,
    Active(Uuid),
    Chosen(Box<Choice>),
}

struct Choice {
    ticket: Uuid,
    chosen_at: Instant,
    action: Action,
    originals: Sources,
    folder: Folder,
}

// This guard belongs to only one active chooser or finish operation. A late
// callback from a retired page cannot release the newer page's slot.
struct Visit {
    owner: Owner,
    id: Uuid,
}

impl Visit {
    fn current(&self) -> bool {
        self.owner
            .0
            .lock()
            .is_ok_and(|slot| matches!(*slot,Slot::Active(id) if id==self.id))
    }
}

impl Drop for Visit {
    fn drop(&mut self) {
        if let Ok(mut slot) = self.owner.0.lock()
            && matches!(*slot,Slot::Active(id) if id==self.id)
        {
            *slot = Slot::Idle;
        }
    }
}

pub(crate) struct Pending {
    visit: Visit,
    action: Action,
    originals: Sources,
}

impl Pending {
    pub(crate) fn current(&self) -> bool {
        self.visit.current()
    }

    pub(crate) fn accept_label(&self) -> &'static str {
        match self.action {
            Action::Save => "Save here",
            Action::Check => "Check here",
        }
    }

    pub(crate) fn title(&self) -> String {
        let action = match self.action {
            Action::Save => "Save",
            Action::Check => "Check",
        };
        let files = if self.originals.letter.is_some() {
            "CV variant.docx and Cover letter.docx"
        } else {
            "CV variant.docx"
        };
        format!(
            "{action} {files} in Kareero application {}",
            self.originals.packet()
        )
    }

    pub(crate) fn choose(self, folder: Option<&Path>) -> Value {
        if !self.current() {
            return unavailable();
        }
        let Some(path) = folder else {
            return json!({"state":"cancelled"});
        };
        let folder = match Folder::open(&self.originals.root, path) {
            Ok(folder) => folder,
            // Dropping this visit frees the slot for another choice.
            Err(Refused::Shared) => return json!({"state":"shared"}),
            Err(Refused::Unverified) => return unavailable(),
        };
        if !self.originals.current() {
            return unavailable();
        }
        let ticket = Uuid::new_v4();
        let reply = json!({
            "state":"chosen","reference":self.originals.reference,
            "letterIndex":self.originals.letter_index(),"action":self.action,"ticket":ticket,
        });
        let Ok(mut slot) = self.visit.owner.0.lock() else {
            return unavailable();
        };
        if !matches!(*slot,Slot::Active(id) if id==self.visit.id) {
            return unavailable();
        }
        *slot = Slot::Chosen(Box::new(Choice {
            ticket,
            chosen_at: Instant::now(),
            action: self.action,
            originals: self.originals,
            folder,
        }));
        reply
    }
}

impl Owner {
    #[cfg(test)]
    pub(crate) fn expire_for_test(&self) {
        let mut slot = self.0.lock().unwrap();
        let Slot::Chosen(choice) = &mut *slot else {
            panic!("expected a live folder choice")
        };
        choice.chosen_at -= CHOICE_LIFETIME;
    }

    pub(crate) fn retire(&self) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Slot::Idle;
        }
    }

    pub(crate) fn review(window: &str, root: &Path, envelope: &Value) -> Value {
        let Ok(request) = input::<ReviewInput>(window, envelope) else {
            return unavailable();
        };
        let Ok(sources) = Sources::open(root, request.reference, true) else {
            return unavailable();
        };
        json!({"state":"ready","reference":sources.reference,"letterIndex":sources.letter_index()})
    }

    pub(crate) fn begin(&self, window: &str, root: &Path, envelope: &Value) -> Result<Pending, ()> {
        let request: Selection = input(window, envelope).map_err(|_| ())?;
        let visit = {
            let mut slot = self.0.lock().map_err(|_| ())?;
            if matches!(*slot, Slot::Active(_)) {
                return Err(());
            }
            let id = Uuid::new_v4();
            *slot = Slot::Active(id);
            Visit {
                owner: self.clone(),
                id,
            }
        };
        let originals = Sources::open(root, request.reference, request.letter_index.is_some())?;
        if originals.letter_index() != request.letter_index || !visit.current() {
            return Err(());
        }
        Ok(Pending {
            visit,
            originals,
            action: request.action,
        })
    }

    fn take(&self, root: &Path, request: &Finish) -> Option<(Visit, Box<Choice>)> {
        let mut slot = self.0.lock().ok()?;
        let Slot::Chosen(choice) = &*slot else {
            return None;
        };
        if choice.chosen_at.elapsed() >= CHOICE_LIFETIME {
            *slot = Slot::Idle;
            return None;
        }
        if choice.ticket != request.ticket || !valid_id(request.ticket) {
            return None;
        }
        // Consume before any further reads, even if the caller changed the
        // action, the private root or a member of this particular choice.
        let id = Uuid::new_v4();
        let Slot::Chosen(choice) = std::mem::replace(&mut *slot, Slot::Active(id)) else {
            unreachable!()
        };
        drop(slot);
        let visit = Visit {
            owner: self.clone(),
            id,
        };
        if choice.action != request.action
            || choice.originals.root != root
            || choice.originals.reference != request.reference
            || choice.originals.letter_index() != request.letter_index
        {
            return None;
        }
        Some((visit, choice))
    }

    pub(crate) fn finish(&self, window: &str, root: &Path, envelope: &Value) -> Value {
        let Ok(request) = input::<Finish>(window, envelope) else {
            return unavailable();
        };
        let Some((visit, choice)) = self.take(root, &request) else {
            return unavailable();
        };
        let sources = &choice.originals;
        let current = || visit.current() && sources.current() && visit.current();
        if !current() {
            return unavailable();
        }
        let cv = &sources.cv.bytes;
        let letter = sources
            .letter
            .as_ref()
            .map(|(_, original)| original.bytes.as_slice());
        let outcome = match choice.action {
            Action::Save => choice.folder.save(sources.packet(), cv, letter, current),
            Action::Check => choice.folder.check(sources.packet(), cv, letter),
        };
        let state = if current() {
            match (choice.action, outcome) {
                (Action::Save, Outcome::Saved) => "saved",
                (Action::Save, Outcome::Exists) => "exists",
                (Action::Check, Outcome::Matches) => "matches",
                (Action::Check, Outcome::Missing) => "missing",
                (Action::Check, Outcome::Different) => "different",
                _ => "unconfirmed",
            }
        } else {
            "unconfirmed"
        };
        json!({"state":state,"reference":request.reference,"letterIndex":request.letter_index,"action":request.action})
    }
}
