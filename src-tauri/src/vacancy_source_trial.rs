//! Compare a data-only vacancy source against explicitly pasted sample pages.
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{MapAccess, Visitor},
};
use serde_json::{Value, value::RawValue};
use std::{collections::BTreeMap, fmt};
use tauri::{
    Runtime, WebviewWindow,
    ipc::{InvokeBody, Request},
};

#[path = "vacancy_source_trial/library.rs"]
pub(crate) mod library;

const DEFINITION_BYTES: usize = 4_096;
const PAGES_BYTES: usize = 65_536;
const PAGE_LIMIT: usize = 8;
const ITEM_LIMIT: usize = 12;
const CAPABILITY: &str = "preview_examples";
const SCHEMA: u8 = 1;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Supplied,
    Create,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Target {
    Definition,
    Name,
    Pages,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Reason {
    InvalidJson,
    DuplicateKey,
    DefinitionTooLarge,
    DefinitionShape,
    DefinitionMissingField,
    DefinitionExtraField,
    DefinitionValue,
    UnsupportedSchema,
    UnsupportedCapability,
    MappingShape,
    MappingValue,
    RepeatedMapping,
    SourceName,
    PagesTooLarge,
    PagesShape,
    PageCount,
    PageShape,
    PageState,
    ItemCount,
    PageUnavailable,
    UnavailableItems,
    TerminalTail,
    MorePages,
    ExampleNeeded,
    ItemShape,
    ItemMissingField,
    ItemExtraField,
    ItemValue,
    MissingAlias,
    AmbiguousField,
}

#[derive(Serialize)]
struct Diagnostic {
    target: Target,
    reason: Reason,
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    page: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    item: Option<usize>,
}

impl Diagnostic {
    fn new(target: Target, reason: Reason) -> Self {
        Self {
            target,
            reason,
            field: None,
            page: None,
            item: None,
        }
    }

    fn field(mut self, field: &'static str) -> Self {
        self.field = Some(field);
        self
    }

    fn page(reason: Reason, page: usize) -> Self {
        Self {
            page: Some(page),
            ..Self::new(Target::Pages, reason)
        }
    }

    fn item(mut self, item: usize) -> Self {
        self.item = Some(item);
        self
    }
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Outcome {
    Invalid {
        mode: Mode,
        diagnostic: Diagnostic,
    },
    Preview {
        mode: Mode,
        #[serde(flatten)]
        result: Box<Preview>,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Preview {
    #[serde(skip_serializing_if = "Option::is_none")]
    definition: Option<Definition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    generated_definition: Option<String>,
    coverage: Coverage,
    counts: Counts,
    openings: Vec<Opening>,
    #[serde(skip_serializing_if = "Option::is_none")]
    diagnostic: Option<Diagnostic>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Coverage {
    Complete,
    Partial,
    Unavailable,
}

#[derive(PartialEq, Eq, Serialize)]
struct Definition {
    schema: u8,
    name: String,
    publisher: String,
    platform: String,
    version: u16,
    capability: &'static str,
    fields: Fields,
}

#[derive(PartialEq, Eq, Serialize)]
struct Fields {
    id: String,
    title: String,
    employer: String,
    location: String,
    status: String,
}

impl From<[String; ROLES.len()]> for Fields {
    fn from([id, title, employer, location, status]: [String; ROLES.len()]) -> Self {
        Self {
            id,
            title,
            employer,
            location,
            status,
        }
    }
}

impl Fields {
    fn names(&self) -> [&str; ROLES.len()] {
        [
            &self.id,
            &self.title,
            &self.employer,
            &self.location,
            &self.status,
        ]
    }
}

const ROLES: [(&str, &[&str]); 5] = [
    ("id", &["id", "jobKey", "postingId"]),
    ("title", &["title", "position", "role"]),
    ("employer", &["employer", "organization", "company"]),
    ("location", &["location", "workplace", "site"]),
    ("status", &["status", "state"]),
];

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Counts {
    checked_pages: usize,
    openings: usize,
    repeats: usize,
    conflicts: usize,
    closed: usize,
}

#[derive(Serialize)]
struct Opening {
    id: String,
    observations: Vec<Observation>,
}

#[derive(Serialize)]
struct Observation {
    #[serde(flatten)]
    values: Values,
    positions: Vec<Position>,
}

#[derive(PartialEq, Serialize)]
struct Values {
    title: String,
    employer: String,
    location: String,
    status: String,
}

#[derive(Serialize)]
struct Position {
    page: usize,
    item: usize,
}

#[derive(Default)]
struct CheckedPages {
    pages: usize,
    openings: Vec<Opening>,
}

impl CheckedPages {
    fn accept(&mut self, page: Vec<(String, Values)>) {
        self.pages += 1;
        for (index, (id, values)) in page.into_iter().enumerate() {
            let position = Position {
                page: self.pages,
                item: index + 1,
            };
            if let Some(opening) = self.openings.iter_mut().find(|opening| opening.id == id) {
                if let Some(observation) = opening
                    .observations
                    .iter_mut()
                    .find(|entry| entry.values == values)
                {
                    observation.positions.push(position);
                } else {
                    opening.observations.push(Observation {
                        values,
                        positions: vec![position],
                    });
                }
            } else {
                self.openings.push(Opening {
                    id,
                    observations: vec![Observation {
                        values,
                        positions: vec![position],
                    }],
                });
            }
        }
    }

    fn counts(&self) -> Counts {
        let mut counts = Counts {
            checked_pages: self.pages,
            openings: self.openings.len(),
            ..Counts::default()
        };
        for opening in &self.openings {
            match opening.observations.as_slice() {
                [observation] if observation.values.status == "closed" => counts.closed += 1,
                observations if observations.len() > 1 => counts.conflicts += 1,
                _ => {}
            }
            counts.repeats += opening
                .observations
                .iter()
                .map(|entry| entry.positions.len() - 1)
                .sum::<usize>();
        }
        counts
    }
}

/// Keep each raw value separate until its owning definition, page or item is checked.
/// Unlike a JSON map, this records duplicate keys after JSON escape decoding.
struct Object<'a> {
    properties: BTreeMap<String, &'a RawValue>,
    duplicate: bool,
}

impl<'de> Deserialize<'de> for Object<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectVisitor;
        impl<'de> Visitor<'de> for ObjectVisitor {
            type Value = Object<'de>;

            fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
                out.write_str("a JSON object")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut properties = BTreeMap::new();
                let mut duplicate = false;
                while let Some((key, value)) = map.next_entry::<String, &RawValue>()? {
                    duplicate |= properties.insert(key, value).is_some();
                }
                Ok(Object {
                    properties,
                    duplicate,
                })
            }
        }
        deserializer.deserialize_map(ObjectVisitor)
    }
}

impl<'a> Object<'a> {
    fn read(value: &'a RawValue, shape: Reason) -> Result<Self, Reason> {
        let object: Self = serde_json::from_str(value.get()).map_err(|_| shape)?;
        if object.duplicate {
            return Err(Reason::DuplicateKey);
        }
        Ok(object)
    }

    fn get<T: Deserialize<'a>>(&self, key: &str) -> Option<T> {
        serde_json::from_str(self.properties.get(key)?.get()).ok()
    }
}

fn text_valid(text: &str, max: usize) -> bool {
    text.len() <= max * 4
        && !text.is_empty()
        && text.trim() == text
        && text.chars().count() <= max
        && !text.chars().any(char::is_control)
}

fn field_name_valid(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 40
        && bytes.next().is_some_and(|byte| byte.is_ascii_alphabetic())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn definition(text: &str) -> Result<Definition, Diagnostic> {
    const KEYS: [&str; 7] = [
        "schema",
        "name",
        "publisher",
        "platform",
        "version",
        "capability",
        "fields",
    ];
    let bad = |reason| Diagnostic::new(Target::Definition, reason);
    if text.len() > DEFINITION_BYTES {
        return Err(bad(Reason::DefinitionTooLarge));
    }
    let raw = serde_json::from_str::<&RawValue>(text).map_err(|_| bad(Reason::InvalidJson))?;
    let object = Object::read(raw, Reason::DefinitionShape).map_err(bad)?;
    for key in KEYS {
        if !object.properties.contains_key(key) {
            return Err(bad(Reason::DefinitionMissingField).field(key));
        }
    }
    if object.properties.len() != KEYS.len() {
        return Err(bad(Reason::DefinitionExtraField));
    }
    if object.get::<u8>("schema") != Some(SCHEMA) {
        return Err(bad(Reason::UnsupportedSchema).field("schema"));
    }
    if object.get::<String>("capability").as_deref() != Some(CAPABILITY) {
        return Err(bad(Reason::UnsupportedCapability).field("capability"));
    }
    let meta = |key| {
        object
            .get::<String>(key)
            .filter(|text| text_valid(text, 80))
            .ok_or_else(|| bad(Reason::DefinitionValue).field(key))
    };
    let name = meta("name")?;
    let publisher = meta("publisher")?;
    let platform = meta("platform")?;
    let version = object
        .get::<u16>("version")
        .filter(|&value| value != 0)
        .ok_or_else(|| bad(Reason::DefinitionValue).field("version"))?;
    let fields = Object::read(object.properties["fields"], Reason::MappingShape)
        .map_err(|reason| bad(reason).field("fields"))?;
    let mut names = std::array::from_fn(|_| String::new());
    for ((role, _), name) in ROLES.iter().zip(&mut names) {
        if !fields.properties.contains_key(*role) {
            return Err(bad(Reason::DefinitionMissingField).field(role));
        }
        *name = fields
            .get::<String>(role)
            .filter(|value| field_name_valid(value))
            .ok_or_else(|| bad(Reason::MappingValue).field(role))?;
    }
    if fields.properties.len() != ROLES.len() {
        return Err(bad(Reason::DefinitionExtraField).field("fields"));
    }
    for (index, name) in names.iter().enumerate() {
        if names[..index].contains(name) {
            return Err(bad(Reason::RepeatedMapping).field(ROLES[index].0));
        }
    }
    Ok(Definition {
        schema: SCHEMA,
        name,
        publisher,
        platform,
        version,
        capability: CAPABILITY,
        fields: names.into(),
    })
}

fn pages(text: &str) -> Result<Vec<&RawValue>, Diagnostic> {
    let bad = |reason| Diagnostic::new(Target::Pages, reason);
    let raw = serde_json::from_str::<&RawValue>(text).map_err(|_| bad(Reason::InvalidJson))?;
    let object = Object::read(raw, Reason::PagesShape).map_err(bad)?;
    if object.properties.len() != 1 {
        return Err(bad(Reason::PagesShape));
    }
    let pages: Vec<&RawValue> = object.get("pages").ok_or_else(|| bad(Reason::PagesShape))?;
    if !(1..=PAGE_LIMIT).contains(&pages.len()) {
        return Err(bad(Reason::PageCount));
    }
    Ok(pages)
}

#[derive(PartialEq)]
enum PageState {
    More,
    Complete,
    Unavailable,
}

fn page(raw: &RawValue, number: usize) -> Result<(PageState, Vec<&RawValue>), Diagnostic> {
    let bad = |reason| Diagnostic::page(reason, number);
    let object = Object::read(raw, Reason::PageShape).map_err(bad)?;
    if object.properties.len() > 2 {
        return Err(bad(Reason::PageShape));
    }
    let state = match object.get::<String>("state").as_deref() {
        Some("more") => PageState::More,
        Some("complete") => PageState::Complete,
        Some("unavailable") => PageState::Unavailable,
        _ => return Err(bad(Reason::PageState).field("state")),
    };
    let items: Vec<&RawValue> = object
        .get("items")
        .ok_or_else(|| bad(Reason::PageShape).field("items"))?;
    if items.len() > ITEM_LIMIT {
        return Err(bad(Reason::ItemCount));
    }
    if state == PageState::Unavailable && !items.is_empty() {
        return Err(bad(Reason::UnavailableItems));
    }
    Ok((state, items))
}

fn infer(name: &str, items: &[&RawValue]) -> Result<Definition, Diagnostic> {
    let raw = items
        .first()
        .ok_or_else(|| Diagnostic::page(Reason::ExampleNeeded, 1))?;
    let bad = |reason| Diagnostic::page(reason, 1).item(1);
    let first = Object::read(raw, Reason::ItemShape).map_err(bad)?;
    let mut names = std::array::from_fn(|_| String::new());
    for ((role, aliases), name) in ROLES.iter().zip(&mut names) {
        let mut candidates = aliases
            .iter()
            .filter(|&&key| first.properties.contains_key(key));
        let selected = candidates
            .next()
            .ok_or_else(|| bad(Reason::MissingAlias).field(role))?;
        if candidates.next().is_some() {
            return Err(bad(Reason::AmbiguousField).field(role));
        }
        *name = (*selected).into();
    }
    Ok(Definition {
        schema: SCHEMA,
        name: name.into(),
        publisher: "Kareero".into(),
        platform: name.into(),
        version: 1,
        capability: CAPABILITY,
        fields: names.into(),
    })
}

fn page_values(
    items: &[&RawValue],
    page: usize,
    fields: &Fields,
) -> Result<Vec<(String, Values)>, Diagnostic> {
    items
        .iter()
        .enumerate()
        .map(|(index, raw)| {
            let bad = |reason| Diagnostic::page(reason, page).item(index + 1);
            let object = Object::read(raw, Reason::ItemShape).map_err(bad)?;
            let mut values = std::array::from_fn(|_| String::new());
            for (((role, _), key), value) in ROLES.iter().zip(fields.names()).zip(&mut values) {
                if !object.properties.contains_key(key) {
                    return Err(bad(Reason::ItemMissingField).field(role));
                }
                *value = object
                    .get::<String>(key)
                    .filter(|text| match *role {
                        "id" => text_valid(text, 80),
                        "status" => matches!(text.as_str(), "open" | "closed"),
                        _ => text_valid(text, 200),
                    })
                    .ok_or_else(|| bad(Reason::ItemValue).field(role))?;
            }
            if object.properties.len() != ROLES.len() {
                return Err(bad(Reason::ItemExtraField));
            }
            let [id, title, employer, location, status] = values;
            Ok((
                id,
                Values {
                    title,
                    employer,
                    location,
                    status,
                },
            ))
        })
        .collect()
}

enum TrialSource<'a> {
    Supplied(Definition),
    Create {
        name: &'a str,
        proposal: Option<Definition>,
    },
}

impl TrialSource<'_> {
    fn accept_page(
        &mut self,
        checked: &mut CheckedPages,
        items: &[&RawValue],
        number: usize,
    ) -> Result<(), Diagnostic> {
        match self {
            Self::Supplied(source)
            | Self::Create {
                proposal: Some(source),
                ..
            } => {
                checked.accept(page_values(items, number, &source.fields)?);
            }
            Self::Create { name, proposal } => {
                let source = infer(name, items)?;
                checked.accept(page_values(items, number, &source.fields)?);
                *proposal = Some(source);
            }
        }
        Ok(())
    }
}

fn check_pages(mode: Mode, mut source: TrialSource<'_>, pages: &[&RawValue]) -> Outcome {
    let mut checked = CheckedPages::default();
    let mut compare = || -> Result<(), Diagnostic> {
        for (index, raw) in pages.iter().enumerate() {
            let number = index + 1;
            let (state, items) = page(raw, number)?;
            let tail = number < pages.len();
            if state == PageState::Unavailable {
                return Err(if tail {
                    Diagnostic::page(Reason::TerminalTail, number + 1)
                } else {
                    Diagnostic::page(Reason::PageUnavailable, number)
                });
            }
            source.accept_page(&mut checked, &items, number)?;
            match state {
                PageState::Complete if tail => {
                    return Err(Diagnostic::page(Reason::TerminalTail, number + 1));
                }
                PageState::Complete => return Ok(()),
                PageState::More if !tail => {
                    return Err(Diagnostic::page(Reason::MorePages, number + 1));
                }
                _ => {}
            }
        }
        unreachable!("page count and terminal state are checked")
    };
    let diagnostic = compare().err();
    let definition = match source {
        TrialSource::Supplied(definition) => Some(definition),
        TrialSource::Create { proposal, .. } => proposal,
    };
    let diagnostic = match diagnostic {
        Some(problem)
            if definition.is_none()
                && !matches!(
                    problem.reason,
                    Reason::PageUnavailable | Reason::TerminalTail
                ) =>
        {
            return Outcome::Invalid {
                mode,
                diagnostic: problem,
            };
        }
        problem => problem,
    };
    let coverage = match (&diagnostic, checked.pages) {
        (None, _) => Coverage::Complete,
        (Some(_), 0) => Coverage::Unavailable,
        (Some(_), _) => Coverage::Partial,
    };
    let generated_definition = match (&definition, mode) {
        (Some(proposal), Mode::Create) => {
            Some(serde_json::to_string_pretty(proposal).expect("data-only definition serializes"))
        }
        _ => None,
    };
    Outcome::Preview {
        mode,
        result: Box::new(Preview {
            definition,
            generated_definition,
            coverage,
            counts: checked.counts(),
            openings: checked.openings,
            diagnostic,
        }),
    }
}

const INVALID_REQUEST: &str = "invalid_source_trial_request";

#[cfg(test)]
type TrialWorkBarrier = Box<dyn FnOnce() + Send>;

#[cfg(test)]
pub(crate) static TRIAL_WORK_BARRIER: std::sync::Mutex<Option<TrialWorkBarrier>> =
    std::sync::Mutex::new(None);

#[cfg(test)]
fn hold_test_trial(source: &str) {
    if source == "Worker responsiveness probe" {
        let hook = TRIAL_WORK_BARRIER.lock().unwrap().take();
        if let Some(hook) = hook {
            hook();
        }
    }
}

struct TrialInput<'a> {
    mode: Mode,
    source: &'a str,
    pages: &'a str,
}

enum Admission<'a> {
    Ready(TrialInput<'a>),
    Invalid(Outcome),
}

fn admit<'a>(window_label: &str, body: &'a InvokeBody) -> Result<Admission<'a>, &'static str> {
    let InvokeBody::Json(envelope) = body else {
        return Err(INVALID_REQUEST);
    };
    if window_label != "main" {
        return Err(INVALID_REQUEST);
    }
    let envelope = envelope
        .as_object()
        .filter(|object| object.len() == 1)
        .ok_or(INVALID_REQUEST)?;
    let input = envelope
        .get("input")
        .and_then(Value::as_object)
        .filter(|object| object.len() == 3)
        .ok_or(INVALID_REQUEST)?;
    let string = |key| {
        input
            .get(key)
            .and_then(Value::as_str)
            .ok_or(INVALID_REQUEST)
    };
    let (mode, source) = match string("mode")? {
        "supplied" => (Mode::Supplied, string("definition")?),
        "create" => (Mode::Create, string("name")?),
        _ => return Err(INVALID_REQUEST),
    };
    let pages = string("pages")?;
    let invalid = |target, reason| {
        Ok(Admission::Invalid(Outcome::Invalid {
            mode,
            diagnostic: Diagnostic::new(target, reason),
        }))
    };
    if pages.len() > PAGES_BYTES {
        return invalid(Target::Pages, Reason::PagesTooLarge);
    }
    match mode {
        Mode::Supplied if source.len() > DEFINITION_BYTES => {
            return invalid(Target::Definition, Reason::DefinitionTooLarge);
        }
        Mode::Create if !text_valid(source, 80) => {
            return invalid(Target::Name, Reason::SourceName);
        }
        _ => {}
    }
    Ok(Admission::Ready(TrialInput {
        mode,
        source,
        pages,
    }))
}

fn interpret(input: TrialInput<'_>) -> Outcome {
    let TrialInput {
        mode,
        source,
        pages: page_text,
    } = input;
    #[cfg(test)]
    hold_test_trial(source);
    let invalid = |diagnostic| Outcome::Invalid { mode, diagnostic };
    let source = match mode {
        Mode::Supplied => match definition(source) {
            Ok(value) => TrialSource::Supplied(value),
            Err(problem) => return invalid(problem),
        },
        Mode::Create => TrialSource::Create {
            name: source,
            proposal: None,
        },
    };
    match pages(page_text) {
        Ok(pages) => check_pages(mode, source, &pages),
        Err(problem) => invalid(problem),
    }
}

fn serialize(outcome: Outcome) -> Result<Value, &'static str> {
    serde_json::to_value(outcome).map_err(|_| INVALID_REQUEST)
}

#[cfg(test)]
pub(crate) fn dispatch(window_label: &str, body: &InvokeBody) -> Result<Value, &'static str> {
    match admit(window_label, body)? {
        Admission::Ready(input) => serialize(interpret(input)),
        Admission::Invalid(outcome) => serialize(outcome),
    }
}

static TRIAL_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
struct TrialWork;

impl TrialWork {
    fn try_start() -> Result<Self, &'static str> {
        use std::sync::atomic::Ordering;
        TRIAL_ACTIVE
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self)
            .map_err(|_| INVALID_REQUEST)
    }
}

impl Drop for TrialWork {
    fn drop(&mut self) {
        TRIAL_ACTIVE.store(false, std::sync::atomic::Ordering::Release);
    }
}

#[tauri::command]
pub(crate) async fn preview_vacancy_source<R: Runtime>(
    window: WebviewWindow<R>,
    request: Request<'_>,
) -> Result<Value, &'static str> {
    let input = match admit(window.label(), request.body())? {
        Admission::Invalid(outcome) => return serialize(outcome),
        Admission::Ready(input) => input,
    };
    let slot = TrialWork::try_start()?;
    let TrialInput {
        mode,
        source,
        pages,
    } = input;
    let source = source.to_owned();
    let pages = pages.to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let _slot = slot;
        serialize(interpret(TrialInput {
            mode,
            source: &source,
            pages: &pages,
        }))
    })
    .await
    .map_err(|_| INVALID_REQUEST)?
}
