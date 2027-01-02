//! The person's name and contact details, kept in one file of their own.
//!
//! A save writes beside the file and renames over it, under a lock on a separate
//! file, so a stop leaves the old or the new details and two processes cannot
//! both replace the same revision. Reading takes no lock and creates nothing.

use crate::{
    data_folder,
    profile_facts::{ProfileField, validate_uuid},
};
use icu_properties::{CodePointSetData, props::DefaultIgnorableCodePoint};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read, Write},
    path::Path,
    time::{Duration, Instant},
};
use tauri::Manager;
use time::{OffsetDateTime, format_description::FormatItem, macros::format_description};

const FILE: &str = "contact-details.json";
const UNFINISHED: &str = "contact-details.json.new";
const LOCK: &str = "contact-details.lock";
/// Far more than the longest record which the limits below allow.
const LARGEST_FILE: u64 = 64 * 1024;
const LOCK_WAIT: Duration = Duration::from_secs(2);
const TIMESTAMP: &[FormatItem<'_>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z");

const NAME_LIMIT: usize = 150;
const EMAIL_LIMIT: usize = 254;
const PHONE_LIMIT: usize = 60;
const PLACE_LIMIT: usize = 150;
const LINE_LIMIT: usize = 200;
const FREE_LINES: usize = 3;
/// Email, phone, place and free lines, with one line break between each two.
const CONTACT_LIMIT: usize = 600;

/// The saved values. An absent value has no member.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Details {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    pub lines: Vec<String>,
}

/// The details as one document holds them, in a closed and versioned form: the
/// member `contactDetails` of a saved draft. A document without details has no
/// such member, so an empty block is refused, as is a value which a save of the
/// details would not have written.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "VersionedDetails", into = "VersionedDetails")]
pub(crate) struct DocumentDetails(Details);

#[derive(Deserialize, Serialize)]
#[serde(tag = "version")]
enum VersionedDetails {
    #[serde(rename = "1")]
    One(Details),
}

impl TryFrom<VersionedDetails> for DocumentDetails {
    type Error = &'static str;

    fn try_from(VersionedDetails::One(details): VersionedDetails) -> Result<Self, Self::Error> {
        if !as_saved(&details) || details == Details::default() {
            return Err("contact details which no save would have written");
        }
        Ok(Self(details))
    }
}

impl From<DocumentDetails> for VersionedDetails {
    fn from(block: DocumentDetails) -> Self {
        Self::One(block.0)
    }
}

impl DocumentDetails {
    /// The block for saved details, and none when nothing is saved.
    pub(crate) fn of(details: &Details) -> Option<Self> {
        Self::try_from(VersionedDetails::One(details.clone())).ok()
    }

    pub(crate) fn details(&self) -> &Details {
        &self.0
    }
}

/// Whether a saved record holds a block of a version which this Kareero does not
/// read. `draft` is the pointer to the draft in the record, empty for the record
/// itself. Such a record is not damaged, and the person is told apart from that.
pub(crate) fn from_later_version(record: &str, draft: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(record).is_ok_and(|record| {
        record
            .pointer(&format!("{draft}/contactDetails/version"))
            .and_then(serde_json::Value::as_str)
            .is_some_and(|version| version != "1")
    })
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Record {
    version: String,
    pub revision: String,
    saved_at: String,
    pub details: Details,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum Stored {
    None,
    Saved {
        #[serde(flatten)]
        record: Record,
    },
    /// `replaces` names the damaged bytes. Without it the file could not be
    /// opened, and `cause` says why where the system tells.
    Unreadable {
        replaces: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        cause: Option<Cause>,
    },
}

/// What stands between Kareero and the file, where the system tells it apart.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Cause {
    DiskFull,
    NoPermission,
    /// Something which is not a file stands where a file belongs.
    InTheWay,
}

fn cause_of(error: &io::Error) -> Option<Cause> {
    match error.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Some(Cause::DiskFull),
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => Some(Cause::NoPermission),
        ErrorKind::IsADirectory | ErrorKind::NotADirectory | ErrorKind::AlreadyExists => {
            Some(Cause::InTheWay)
        }
        _ => None,
    }
}

/// A folder or a link under a name which a save writes to.
fn in_the_way(folder: &Path) -> bool {
    [FILE, UNFINISHED, LOCK]
        .iter()
        .any(|name| fs::symlink_metadata(folder.join(name)).is_ok_and(|found| !found.is_file()))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Code {
    Validation,
    Changed,
    NotWritten,
    OutcomeUnknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Field {
    RequestId,
    Name,
    Email,
    Phone,
    Place,
    Line1,
    Line2,
    Line3,
    Together,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct Refusal {
    pub code: Code,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<Field>,
    /// Why nothing was written, where the system tells.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cause: Option<Cause>,
}

impl Refusal {
    fn code(code: Code) -> Self {
        Self {
            code,
            field: None,
            cause: None,
        }
    }
    fn field(field: Field) -> Self {
        Self {
            field: Some(field),
            ..Self::code(Code::Validation)
        }
    }
    fn not_written(cause: Option<Cause>) -> Self {
        Self {
            cause,
            ..Self::code(Code::NotWritten)
        }
    }
    fn io(error: io::Error) -> Self {
        Self::not_written(cause_of(&error))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TypedDetails {
    pub name: String,
    pub email: String,
    pub phone: String,
    pub place: String,
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct SaveInput {
    /// Also the revision which this save makes.
    pub request_id: String,
    /// Nothing, a saved revision, or the name of a damaged file.
    #[serde(deserialize_with = "stated")]
    pub replaces: Option<String>,
    pub details: TypedDetails,
}

fn stated<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(deserializer)
}

fn refused_character(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{2028}'
                | '\u{2029}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
                | '\u{fffe}'
                | '\u{ffff}'
        )
}

/// Whether a reader would see any of it. White space, the characters which are
/// ignored by default, such as joiners and direction marks, and the blank
/// braille pattern show nothing.
fn visible(value: &str) -> bool {
    let ignored = CodePointSetData::new::<DefaultIgnorableCodePoint>();
    value.chars().any(|character| {
        !character.is_whitespace() && !ignored.contains(character) && character != '\u{2800}'
    })
}

/// One line, trimmed at its ends and otherwise exactly as typed. A value without
/// any visible character is not filled in.
fn value(typed: &str, limit: usize, field: Field) -> Result<Option<String>, Refusal> {
    let value = typed.trim();
    if value.chars().count() > limit || value.chars().any(refused_character) {
        return Err(Refusal::field(field));
    }
    Ok(visible(value).then(|| value.to_owned()))
}

fn normalize(typed: &TypedDetails) -> Result<Details, Refusal> {
    let name = value(&typed.name, NAME_LIMIT, Field::Name)?;
    let email = value(&typed.email, EMAIL_LIMIT, Field::Email)?;
    let phone = value(&typed.phone, PHONE_LIMIT, Field::Phone)?;
    let place = value(&typed.place, PLACE_LIMIT, Field::Place)?;
    if typed.lines.len() > FREE_LINES {
        return Err(Refusal::field(Field::Line3));
    }
    let mut lines = Vec::new();
    for (line, field) in typed
        .lines
        .iter()
        .zip([Field::Line1, Field::Line2, Field::Line3])
    {
        lines.extend(value(line, LINE_LIMIT, field)?);
    }
    let contact: Vec<_> = [&email, &phone, &place]
        .into_iter()
        .flatten()
        .chain(&lines)
        .collect();
    let together = contact
        .iter()
        .map(|line| line.chars().count())
        .sum::<usize>()
        + contact.len().saturating_sub(1);
    if together > CONTACT_LIMIT {
        return Err(Refusal::field(Field::Together));
    }
    Ok(Details {
        name,
        email,
        phone,
        place,
        lines,
    })
}

/// Whether a save could have written these values.
fn as_saved(details: &Details) -> bool {
    let typed = TypedDetails {
        name: details.name.clone().unwrap_or_default(),
        email: details.email.clone().unwrap_or_default(),
        phone: details.phone.clone().unwrap_or_default(),
        place: details.place.clone().unwrap_or_default(),
        lines: details.lines.clone(),
    };
    normalize(&typed).as_ref() == Ok(details)
}

/// The record which these bytes hold, only if a save could have written it.
fn decode(bytes: &[u8]) -> Option<Record> {
    let raw: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let record: Record = serde_json::from_slice(bytes).ok()?;
    (record.version == "1"
        && validate_uuid(&record.revision, ProfileField::RequestId).is_ok()
        && OffsetDateTime::parse(
            &record.saved_at,
            &time::format_description::well_known::Rfc3339,
        )
        .is_ok()
        && as_saved(&record.details)
        && serde_json::to_value(&record).ok()? == raw)
        .then_some(record)
}

fn unopened(cause: Option<Cause>) -> Stored {
    Stored::Unreadable {
        replaces: None,
        cause,
    }
}

pub(crate) fn read(folder: &Path) -> Stored {
    let path = folder.join(FILE);
    match fs::symlink_metadata(&path) {
        Ok(found) if found.is_file() => {}
        Ok(_) => return unopened(Some(Cause::InTheWay)),
        Err(error) if error.kind() == ErrorKind::NotFound => return Stored::None,
        Err(error) => return unopened(cause_of(&error)),
    }
    let mut bytes = Vec::new();
    if let Err(error) =
        File::open(&path).and_then(|file| file.take(LARGEST_FILE + 1).read_to_end(&mut bytes))
    {
        return unopened(cause_of(&error));
    }
    match decode(&bytes) {
        Some(record) if bytes.len() as u64 <= LARGEST_FILE => Stored::Saved { record },
        _ => Stored::Unreadable {
            replaces: Some(format!("unreadable:{:x}", Sha256::digest(&bytes))),
            cause: None,
        },
    }
}

fn private_file() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    options
}

/// Held until the returned file is closed.
fn lock(folder: &Path) -> Result<File, Refusal> {
    let file = private_file()
        .create(true)
        .truncate(false)
        .open(folder.join(LOCK))
        .map_err(Refusal::io)?;
    let deadline = Instant::now() + LOCK_WAIT;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(fs::TryLockError::WouldBlock) => return Err(Refusal::not_written(None)),
            Err(fs::TryLockError::Error(error)) => return Err(Refusal::io(error)),
        }
    }
}

pub(crate) fn save(folder: &Path, input: &SaveInput) -> Result<Stored, Refusal> {
    save_pausing(folder, input, || {})
}

/// `before_replacing` runs after the new file is complete and before it takes the
/// old one's place, which is where a stop or a second writer must do no harm.
fn save_pausing(
    folder: &Path,
    input: &SaveInput,
    before_replacing: impl FnOnce(),
) -> Result<Stored, Refusal> {
    validate_uuid(&input.request_id, ProfileField::RequestId)
        .map_err(|_| Refusal::field(Field::RequestId))?;
    let details = normalize(&input.details)?;
    let not_written = Refusal::code(Code::NotWritten);
    data_folder::create(folder).map_err(Refusal::io)?;
    if in_the_way(folder) {
        return Err(Refusal::not_written(Some(Cause::InTheWay)));
    }
    let _lock = lock(folder)?;
    let replaces = input.replaces.as_deref();
    match read(folder) {
        // A repeated request whose first answer was lost.
        Stored::Saved { record }
            if record.revision == input.request_id && record.details == details =>
        {
            return Ok(Stored::Saved { record });
        }
        Stored::None if replaces.is_none() => {}
        Stored::Saved { record } if replaces == Some(record.revision.as_str()) => {}
        Stored::Unreadable {
            replaces: Some(damaged),
            ..
        } if replaces == Some(damaged.as_str()) => {}
        Stored::Unreadable {
            replaces: None,
            cause,
        } => return Err(Refusal::not_written(cause)),
        _ => return Err(Refusal::code(Code::Changed)),
    }
    let record = Record {
        version: "1".into(),
        revision: input.request_id.clone(),
        saved_at: OffsetDateTime::now_utc()
            .format(TIMESTAMP)
            .map_err(|_| not_written)?,
        details,
    };
    let bytes = serde_json::to_vec(&record).map_err(|_| not_written)?;
    let unfinished = folder.join(UNFINISHED);
    // Only the holder of the lock writes this name, so one left by a stop is stale.
    match fs::remove_file(&unfinished) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(Refusal::io(error)),
        _ => {}
    }
    let replaced = private_file()
        .create_new(true)
        .open(&unfinished)
        .and_then(|mut file| {
            file.write_all(&bytes)?;
            file.sync_all()
        })
        .and_then(|()| {
            before_replacing();
            fs::rename(&unfinished, folder.join(FILE))
        });
    if let Err(error) = replaced {
        let _ = fs::remove_file(&unfinished);
        return Err(Refusal::io(error));
    }
    #[cfg(unix)]
    File::open(folder)
        .and_then(|folder| folder.sync_all())
        .map_err(|_| Refusal::code(Code::OutcomeUnknown))?;
    Ok(Stored::Saved { record })
}

#[tauri::command]
pub(crate) async fn read_contact_details(app: tauri::AppHandle) -> Result<Stored, Refusal> {
    let Ok(folder) = app.path().app_local_data_dir() else {
        return Ok(unopened(None));
    };
    Ok(tauri::async_runtime::spawn_blocking(move || read(&folder))
        .await
        .unwrap_or(unopened(None)))
}

#[tauri::command]
pub(crate) async fn save_contact_details(
    app: tauri::AppHandle,
    input: serde_json::Value,
) -> Result<Stored, Refusal> {
    let input: SaveInput =
        serde_json::from_value(input).map_err(|_| Refusal::code(Code::NotWritten))?;
    let folder = app
        .path()
        .app_local_data_dir()
        .map_err(|_| Refusal::code(Code::NotWritten))?;
    tauri::async_runtime::spawn_blocking(move || save(&folder, &input))
        .await
        .map_err(|_| Refusal::code(Code::OutcomeUnknown))?
}

/// Unusual words saved as the person's details, which the tests that capture a
/// request must not find in it.
#[cfg(test)]
pub(crate) mod marker {
    use super::*;

    const WORD: &str = "qzmarker";

    fn details() -> TypedDetails {
        TypedDetails {
            name: "Qzmarker Placeholder".into(),
            email: "qzmarker@example.invalid".into(),
            phone: "+00 975 318 642".into(),
            place: "Qzmarker Town".into(),
            lines: vec!["example.invalid/qzmarker".into()],
        }
    }

    pub(crate) fn save(root: &Path) {
        if matches!(read(root), Stored::Saved { .. }) {
            return;
        }
        let input = SaveInput {
            request_id: uuid::Uuid::new_v4().to_string(),
            replaces: None,
            details: details(),
        };
        super::save(root, &input).unwrap();
    }

    fn held(request: &str) -> bool {
        let request = request.to_lowercase();
        request.contains(WORD) || request.contains("975 318 642")
    }

    /// The request holds none of the details, and would not pass if it did.
    pub(crate) fn assert_absent(request: &str) {
        assert!(!request.is_empty(), "nothing was captured");
        assert!(!held(request), "a request holds contact details");
        let added = serde_json::to_string(&DocumentDetails::of(&saved())).unwrap();
        assert!(held(&format!("{request}{added}")));
    }

    fn saved() -> Details {
        let typed = details();
        Details {
            name: Some(typed.name),
            email: Some(typed.email),
            phone: Some(typed.phone),
            place: Some(typed.place),
            lines: typed.lines,
        }
    }
}

#[cfg(test)]
#[path = "contact_details_tests.rs"]
mod tests;
