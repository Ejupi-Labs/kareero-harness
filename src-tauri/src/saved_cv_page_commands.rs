//! Passive page access is scoped to one Check inside one current goal entry.
use super::{
    Entries, InspectionOwner, Offers, Reason, Reply, SavedBinding, Selected, Uuid, Value,
    confirmation_uuid, inspection, spawn_blocking,
};
use crate::saved_cv_inspection::contract::{sha256, valid_hash};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

// Only cancellation identifiers survive retirement, never a document or page.
// Fail closed on a flooded document instead of evicting an earlier cancellation.
const MAX_REQUESTS: usize = 8192;
const QUERY_BYTES: usize = 256 * 1024;

#[derive(Default)]
struct Slots {
    seen: HashSet<Uuid>,
    active: Option<Arc<Visit>>,
}

impl Slots {
    fn clear(&mut self) {
        if let Some(view) = self.active.take() {
            view.live.store(false, Ordering::Release);
        }
    }
}

#[derive(Default)]
pub(super) struct Views(Mutex<Slots>);

struct Proof {
    id: Uuid,
    binding: String,
    reservation: String,
}

struct Visit {
    request: Uuid,
    owner: InspectionOwner,
    reference: String,
    proof: OnceLock<Proof>,
    live: AtomicBool,
    busy: AtomicBool,
}

impl Visit {
    fn current(&self, entries: &Entries) -> bool {
        self.live.load(Ordering::Acquire)
            && self.owner.current(entries)
            && self.live.load(Ordering::Acquire)
    }

    fn confirm(&self, binding: &SavedBinding, reservation: &str) -> Option<Uuid> {
        if !self.live.load(Ordering::Acquire) || !valid_hash(reservation) {
            return None;
        }
        let id = Uuid::new_v4();
        self.proof
            .set(Proof {
                id,
                binding: sha256(&serde_json::to_vec(binding).ok()?),
                reservation: reservation.to_owned(),
            })
            .ok()?;
        self.live.load(Ordering::Acquire).then_some(id)
    }

    fn matches(&self, query: &Value, answer: &Value) -> bool {
        let Some(proof) = self.proof.get() else {
            return false;
        };
        let Some(raw) = query.get("binding") else {
            return false;
        };
        let Ok(binding) = serde_json::from_value::<SavedBinding>(raw.clone()) else {
            return false;
        };
        answer.get("binding") == Some(raw)
            && answer.get("reservationDigest").and_then(Value::as_str)
                == Some(proof.reservation.as_str())
            && serde_json::to_vec(&binding).is_ok_and(|bytes| sha256(&bytes) == proof.binding)
    }
}

struct Read {
    visit: Arc<Visit>,
}

impl Drop for Read {
    fn drop(&mut self) {
        self.visit.busy.store(false, Ordering::Release);
    }
}

impl Views {
    fn begin(
        &self,
        request: Uuid,
        entries: &Entries,
        owner: InspectionOwner,
        reference: String,
    ) -> Option<Arc<Visit>> {
        let mut slots = self.0.lock().ok()?;
        if !owner.current(entries)
            || slots.seen.len() >= MAX_REQUESTS
            || !slots.seen.insert(request)
        {
            return None;
        }
        slots.clear();
        let visit = Arc::new(Visit {
            request,
            owner,
            reference,
            proof: OnceLock::new(),
            live: AtomicBool::new(true),
            busy: AtomicBool::new(false),
        });
        slots.active = Some(Arc::clone(&visit));
        Some(visit)
    }

    fn acquire(&self, id: Uuid, owner: &InspectionOwner, reference: &str) -> Option<Read> {
        let slots = self.0.lock().ok()?;
        let visit = slots.active.as_ref()?;
        if visit.proof.get()?.id != id
            || &visit.owner != owner
            || visit.reference != reference
            || !visit.live.load(Ordering::Acquire)
            || visit.busy.swap(true, Ordering::AcqRel)
        {
            return None;
        }
        Some(Read {
            visit: Arc::clone(visit),
        })
    }

    fn cancel(&self, request: Uuid) {
        if let Ok(mut slots) = self.0.lock() {
            // A cancellation can reach the bridge before its Check.
            if slots.seen.len() < MAX_REQUESTS {
                slots.seen.insert(request);
            }
            if slots
                .active
                .as_ref()
                .is_some_and(|visit| visit.request == request)
            {
                slots.clear();
            }
        }
    }

    pub(super) fn clear_current(&self, entries: &Entries, owner: &InspectionOwner) {
        if let Ok(mut slots) = self.0.lock()
            && owner.current(entries)
        {
            slots.clear();
        }
    }

    pub(super) fn retire(&self) {
        if let Ok(mut slots) = self.0.lock() {
            slots.clear();
            slots.seen.clear();
        }
    }
}

fn bounded(value: &Value) -> bool {
    let mut buffer = vec![0_u8; QUERY_BYTES];
    serde_json::to_writer(buffer.as_mut_slice(), value).is_ok()
}

fn eligible(reference: &Value) -> bool {
    matches!(
        reference.get("kind").and_then(Value::as_str),
        Some("draft_receipt" | "history")
    )
}

pub(super) fn parse_check(value: &Value) -> Option<(Uuid, &Value)> {
    let object = value.as_object()?;
    let reference = object.get("reference")?;
    if object.len() != 3
        || object.get("action")?.as_str()? != "check_pages"
        || !eligible(reference)
        || !bounded(reference)
    {
        return None;
    }
    Some((confirmation_uuid(object.get("requestId")?)?, reference))
}

enum Action<'a> {
    Retire(Uuid),
    Read(Uuid, &'a Value),
}

fn parse(input: &Value) -> Option<Action<'_>> {
    let envelope = input.as_object()?;
    if envelope.len() != 2 {
        return None;
    }
    if envelope.get("action").and_then(Value::as_str) == Some("retire") {
        return Some(Action::Retire(confirmation_uuid(
            envelope.get("requestId")?,
        )?));
    }
    let id = confirmation_uuid(envelope.get("viewId")?)?;
    let query = envelope.get("query")?;
    let fields = query.as_object()?;
    if !bounded(query) || !eligible(fields.get("reference")?) || !fields.get("binding")?.is_object()
    {
        return None;
    }
    match (fields.get("kind")?.as_str()?, fields.len()) {
        ("metadata", 3) => {}
        ("page", 6)
            if fields.get("evidence")?.is_object()
                && fields.get("page")?.is_object()
                && valid_hash(fields.get("reservationDigest")?.as_str()?) => {}
        _ => return None,
    }
    Some(Action::Read(id, query))
}

fn has_pages(seal: &inspection::ParentSeal) -> Result<bool, Reason> {
    #[cfg(target_arch = "aarch64")]
    {
        inspection::passages::has_saved_pages(seal).map_err(|_| Reason::Inspection)
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        let _ = seal;
        Ok(false)
    }
}

fn installed(selected: &Selected, query: &Value, current: &dyn Fn() -> bool) -> Option<Value> {
    #[cfg(target_arch = "aarch64")]
    {
        inspection::passages::read_installed_page(
            &selected.workspace,
            &selected.lookup,
            query,
            current,
        )
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        let _ = (selected, query, current);
        None
    }
}

// The entry and original native reference stay independent of the selected page.
// No caller-supplied key or reservation can serve as authority to find another file.
async fn verified(
    selected: Arc<Selected>,
    visit: Arc<Visit>,
    query: Value,
    page: Option<Read>,
) -> Option<Value> {
    let entry = Arc::clone(&selected);
    let active = Arc::clone(&visit);
    let result = spawn_blocking(move || {
        let current = || active.current(&entry.entries) && entry.live();
        if !current() || !bounded(&query) {
            return None;
        }
        entry.verify().ok()?;
        let answer = installed(&entry, &query, &current)?;
        if !current()
            || answer.get("reference")? != query.get("reference")?
            || answer.get("binding")? != query.get("binding")?
            || !valid_hash(answer.get("reservationDigest")?.as_str()?)
            || page.is_some() && !active.matches(&query, &answer)
        {
            return None;
        }
        entry.verify().ok()?;
        current().then_some((answer, page))
    })
    .await
    .ok()??;
    (visit.current(&selected.entries) && selected.live()).then_some(result.0)
}

pub(super) async fn discover(
    selected: Arc<Selected>,
    views: &Views,
    request: Uuid,
    reference: &Value,
) -> Result<Reply, Reason> {
    let key = selected
        .lookup
        .reference_identity()
        .map_err(|_| Reason::Reference)?;
    let visit = views
        .begin(request, &selected.entries, selected.owner.clone(), key)
        .ok_or(Reason::Inspection)?;
    let result = async {
        let record = selected.read(None).await?;
        if !visit.current(&selected.entries) {
            return Err(Reason::Workspace);
        }
        if record.state != inspection::Status::Recorded {
            return selected.report(record);
        }
        let entry = Arc::clone(&selected);
        let pending = Arc::clone(&visit);
        let (record, available) = spawn_blocking(move || {
            if !pending.current(&entry.entries) {
                return Err(Reason::Workspace);
            }
            entry.verify()?;
            let available = has_pages(&record.seal)?;
            entry.verify()?;
            Ok::<_, Reason>((record, available))
        })
        .await
        .map_err(|_| Reason::Inspection)??;
        selected.release(&record)?;
        if !visit.current(&selected.entries) {
            return Err(Reason::Workspace);
        }
        if !available {
            return selected.report(record);
        }
        let query = serde_json::json!({
            "kind":"metadata", "reference":reference, "binding":record.binding,
        });
        let metadata = verified(Arc::clone(&selected), Arc::clone(&visit), query, None)
            .await
            .ok_or(Reason::Inspection)?;
        selected.release(&record)?;
        let digest = metadata
            .get("reservationDigest")
            .and_then(Value::as_str)
            .ok_or(Reason::Inspection)?;
        let id = visit
            .confirm(&record.binding, digest)
            .ok_or(Reason::Inspection)?;
        if !visit.current(&selected.entries) {
            return Err(Reason::Workspace);
        }
        Ok(Reply::PagesAvailable {
            binding: Box::new(record.binding),
            view_id: id,
            reservation_digest: digest.to_owned(),
        })
    }
    .await;
    if !matches!(&result, Ok(Reply::PagesAvailable { .. })) {
        views.cancel(request);
    }
    result
}

pub(crate) async fn request(
    workspace: impl FnOnce() -> Option<PathBuf>,
    window: &str,
    entries: &Arc<Entries>,
    offers: &Arc<Offers>,
    input: &Value,
) -> Option<Value> {
    if window != "main" {
        return None;
    }
    match parse(input)? {
        Action::Retire(request) => {
            offers.pages.cancel(request);
            None
        }
        Action::Read(id, query) => {
            let selected = Arc::new(
                Selected::open(workspace()?, window, entries, query.get("reference")?).ok()?,
            );
            let key = selected.lookup.reference_identity().ok()?;
            let read = offers.pages.acquire(id, &selected.owner, &key)?;
            let visit = Arc::clone(&read.visit);
            verified(selected, visit, query.clone(), Some(read)).await
        }
    }
}

#[cfg(test)]
#[path = "saved_cv_page_command_tests.rs"]
mod tests;
