//! Closed-account fixture for the ordinary installed Draft and Private note visit.
use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::anchor::read_returning,
    applicant_enrollment_commands::EnrollmentReceipt,
    career_documents::{DocumentMember, DocumentOrigin, DocumentStore, inspect},
    saved_goal_entries::Entries,
};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    collections::BTreeMap,
    ffi::{CStr, OsStr},
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
};

mod history;
mod priorities;
mod tests;

const MODULE: &str = module_path!();
const SEED: &str = "seed_installed_open_application_companies";
const READ: &str = "verify_installed_open_application_drafts";
const BIND_DRAFTS: &str = "bind_installed_open_application_drafts";
const HISTORY_READ: &str = "verify_installed_open_application_history";
const PRIORITIES_READ: &str = "verify_installed_company_priorities";
const ACCOUNT: &[u8] = b"kareero-company-draft";
const APPLICATION: &str = "com.ejupilabs.kareero";
const GOAL: &str = "Synthetic company writer goal";
const FILENAME: &str = "CV.pdf";
const PDFS: [&[u8]; 2] = [
    b"%PDF-1.7\nSynthetic CV for shipment tracking\n%%EOF\n",
    b"%PDF-1.7\nSynthetic CV for warehouse coordination\n%%EOF\n",
];
const NOTE: &str = "I spoke with the workshop team.";
const INTRODUCTIONS: [&str; 2] = [
    "I can help with shipment tracking.",
    "I can coordinate a warehouse team.",
];
const PEER_REASON: &str = "I want to learn about the other workshop.";
const PEER_PAGE: &str = "https://other-alder.example/works";
const MAX_INPUT: usize = 4096;
const MAX_RECORDS: usize = 128;
const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Applicant {
    applicant_id: Uuid,
    enrollment_generation: Uuid,
    selection_generation: Uuid,
}

impl From<&EnrollmentReceipt> for Applicant {
    fn from(receipt: &EnrollmentReceipt) -> Self {
        Self {
            applicant_id: receipt.applicant_id,
            enrollment_generation: receipt.enrollment_generation,
            selection_generation: receipt.selection_generation,
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Company {
    request: Uuid,
    company: Uuid,
    association: Uuid,
    observation: Uuid,
}

impl From<FollowReceipt> for Company {
    fn from(value: FollowReceipt) -> Self {
        assert!(value.outcome == FollowOutcome::Saved);
        Self {
            request: value.request,
            company: value.company,
            association: value.association,
            observation: value.observation,
        }
    }
}

impl Company {
    fn receipt(self, goal: Uuid) -> FollowReceipt {
        FollowReceipt {
            request: self.request,
            goal,
            company: self.company,
            association: self.association,
            observation: self.observation,
            outcome: FollowOutcome::Saved,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Document {
    filename: String,
    file_version_id: Uuid,
    content_digest: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Evidence {
    goal: Uuid,
    applicant: Applicant,
    companies: [Company; 2],
    documents: [Document; 2],
    original_digest: String,
}

fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn decode(bytes: &[u8]) -> Option<Evidence> {
    if bytes.len() > MAX_INPUT {
        return None;
    }
    let bytes = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    let evidence: Evidence = serde_json::from_slice(bytes).ok()?;
    let mut ids = std::collections::BTreeSet::new();
    let all = [
        evidence.goal,
        evidence.applicant.applicant_id,
        evidence.applicant.enrollment_generation,
        evidence.applicant.selection_generation,
    ]
    .into_iter()
    .chain(
        evidence
            .companies
            .iter()
            .flat_map(|row| [row.request, row.company, row.association, row.observation]),
    )
    .chain(
        evidence
            .documents
            .iter()
            .map(|document| document.file_version_id),
    );
    (serde_json::to_vec(&evidence).ok()?.as_slice() == bytes
        && all.into_iter().all(|id| {
            id.get_version_num() == 4
                && id.get_variant() == uuid::Variant::RFC4122
                && ids.insert(id)
        })
        && is_digest(&evidence.original_digest)
        && evidence
            .documents
            .iter()
            .zip(PDFS)
            .all(|(document, bytes)| {
                document.filename == FILENAME
                    && document.content_digest == hex(&Sha256::digest(bytes))
            }))
    .then_some(evidence)
}

fn exact_role<'a>(args: impl IntoIterator<Item = &'a OsStr>, selector: &str) -> bool {
    let arguments: Vec<_> = args.into_iter().collect();
    let expected = [
        selector,
        "--exact",
        "--ignored",
        "--show-output",
        "--test-threads=1",
    ];
    arguments.len() == expected.len()
        && expected
            .iter()
            .all(|item| arguments.contains(&OsStr::new(item)))
}

fn fixture_home(home: &Path) -> bool {
    let Some(value) = home
        .to_str()
        .and_then(|path| path.strip_prefix("/var/lib/kareero-draft."))
        .and_then(|path| path.strip_suffix("/home"))
    else {
        return false;
    };
    value.len() == 10 && value.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

struct Account {
    profile: PathBuf,
    config: PathBuf,
    uid: u32,
    gid: u32,
}

impl Account {
    fn open(role: &str) -> Self {
        Self::require_role(role);
        Self::open_registered()
    }

    fn require_role(role: &str) {
        let short_module = MODULE.split_once("::").expect("fixture module path").1;
        let selector = format!("{short_module}::{role}");
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        assert!(
            exact_role(args.iter().map(|value| value.as_os_str()), &selector),
            "exact installed actor invocation required"
        );
    }

    fn open_registered() -> Self {
        let uid = unsafe { libc::geteuid() };
        let gid = unsafe { libc::getegid() };
        assert!(uid != 0 && uid == unsafe { libc::getuid() } && gid == unsafe { libc::getgid() });
        let home = PathBuf::from(std::env::var_os("HOME").expect("registered fixture home"));
        assert!(fixture_home(&home) && fs::canonicalize(&home).is_ok_and(|path| path == home));
        let mut storage = [0; 16 * 1024];
        let mut principal = std::mem::MaybeUninit::<libc::passwd>::uninit();
        let mut result = std::ptr::null_mut();
        let status = unsafe {
            libc::getpwuid_r(
                uid,
                principal.as_mut_ptr(),
                storage.as_mut_ptr(),
                storage.len(),
                &mut result,
            )
        };
        assert!(
            status == 0 && result == principal.as_mut_ptr(),
            "registered disposable login required"
        );
        let principal = unsafe { principal.assume_init() };
        assert!(!principal.pw_name.is_null() && !principal.pw_dir.is_null());
        assert!(
            principal.pw_gid == gid
                && unsafe { CStr::from_ptr(principal.pw_name) }.to_bytes() == ACCOUNT
                && unsafe { CStr::from_ptr(principal.pw_dir) }.to_bytes()
                    == home.as_os_str().as_encoded_bytes()
        );
        let config_parent = home.join("config");
        let data_parent = home.join(".local/share");
        for (variable, expected) in [
            ("XDG_CONFIG_HOME", &config_parent),
            ("XDG_DATA_HOME", &data_parent),
        ] {
            assert!(std::env::var_os(variable).as_deref() == Some(expected.as_os_str()));
        }
        let account = Self {
            profile: data_parent.join(APPLICATION),
            config: config_parent.join(APPLICATION),
            uid,
            gid,
        };
        for parent in home.ancestors().skip(1) {
            let info = fs::symlink_metadata(parent).expect("check original fixture ancestry");
            assert!(info.is_dir() && info.uid() == 0 && info.mode() & 0o022 == 0);
        }
        for path in [
            &home,
            &config_parent,
            &home.join(".local"),
            &data_parent,
            &account.config,
            &account.profile,
        ] {
            account.owned_directory(path);
        }
        account.closed();
        account
    }

    fn owned_directory(&self, path: &Path) -> fs::Metadata {
        assert!(fs::canonicalize(path).is_ok_and(|actual| actual == path));
        let metadata = fs::symlink_metadata(path).expect("owned fixture directory");
        assert!(
            metadata.is_dir()
                && metadata.uid() == self.uid
                && metadata.gid() == self.gid
                && metadata.mode() & 0o077 == 0
        );
        metadata
    }

    fn closed(&self) {
        for process in fs::read_dir("/proc")
            .expect("observe fixture executable retirement")
            .flatten()
        {
            if !process
                .file_name()
                .as_encoded_bytes()
                .iter()
                .all(u8::is_ascii_digit)
            {
                continue;
            }
            let path = process.path();
            if !fs::metadata(&path).is_ok_and(|metadata| metadata.uid() == self.uid) {
                continue;
            }
            if let Ok(image) = fs::read_link(path.join("exe")) {
                assert!(
                    !image.file_name().is_some_and(|name| matches!(
                        name.as_encoded_bytes(),
                        b"kareero" | b"kareero (deleted)"
                    )),
                    "the ordinary application must be closed"
                );
            }
        }
    }

    fn receipts(&self) -> EnrollmentReceipt {
        let snapshot = read_returning(&self.config, &self.profile, |snapshot| snapshot)
            .expect("read the real settled enrollment");
        assert!(
            snapshot.active == snapshot.original,
            "retain the first active applicant"
        );
        with_protected_writing(&self.config, &self.profile, WritingAccess::Read, |owner| {
            assert!(
                owner.current() && owner.receipt == &snapshot.original,
                "retain the original writing owner"
            );
            Ok(())
        })
        .expect("prove the original writing directory");
        snapshot.original
    }
}

struct Stores {
    registry: PathBuf,
    writing: PathBuf,
    controls: PathBuf,
    frame: Frame,
}

impl Stores {
    fn open(account: &Account) -> Self {
        let frame = start_frame(&account.config, &account.profile);
        let registry = reserved_child(&account.config, &account.profile);
        let writing = registry.join(format!("applicant-writing-{}", frame.writing_child));
        let controls = account.config.join("applicant-enrollment");
        account.owned_directory(&registry);
        let found = account.owned_directory(&writing);
        account.owned_directory(&controls);
        with_protected_writing(
            &account.config,
            &account.profile,
            WritingAccess::Read,
            |owner| {
                let held = owner
                    .directory
                    .metadata()
                    .map_err(|_| crate::applicant_enrollment_bootstrap::linux::Unconfirmed)?;
                assert!(
                    owner.current() && (held.dev(), held.ino()) == (found.dev(), found.ino()),
                    "the writing directory belongs to the original owner"
                );
                Ok(())
            },
        )
        .expect("retain the original writing store");
        Self {
            registry,
            writing,
            controls,
            frame,
        }
    }

    fn shelf(&self, account: &Account) -> PathBuf {
        let mut shelves = fs::read_dir(&self.writing)
            .unwrap()
            .map(|entry| entry.unwrap())
            .filter(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .and_then(|name| name.strip_prefix("followed-companies-"))
                    .is_some_and(|id| {
                        Uuid::parse_str(id).is_ok_and(|uuid| uuid.simple().to_string() == id)
                    })
            });
        let shelf = shelves
            .next()
            .expect("one original company namespace")
            .path();
        assert!(shelves.next().is_none());
        account.owned_directory(&shelf);
        shelf
    }
}

#[derive(Clone, Eq, PartialEq, Serialize)]
struct Stamp {
    identity: (u64, u64, u32, u32, u32),
    content: Option<([u8; 32], FileVersion)>,
}

type Inventory = BTreeMap<String, Stamp>;
type FileVersion = (u64, i64, i64, i64, i64);

fn identity(metadata: &fs::Metadata) -> (u64, u64, u32, u32, u32) {
    (
        metadata.dev(),
        metadata.ino(),
        metadata.mode(),
        metadata.uid(),
        metadata.gid(),
    )
}

fn version(metadata: &fs::Metadata) -> FileVersion {
    (
        metadata.len(),
        metadata.mtime(),
        metadata.mtime_nsec(),
        metadata.ctime(),
        metadata.ctime_nsec(),
    )
}

fn inventory(account: &Account, stores: &Stores) -> Inventory {
    fn visit(
        account: &Account,
        path: &Path,
        key: String,
        depth: usize,
        total: &mut u64,
        records: &mut Inventory,
    ) {
        assert!(
            depth <= 8 && records.len() < MAX_RECORDS,
            "bounded original inventory required"
        );
        let start = fs::symlink_metadata(path).expect("observe a controlled native object");
        assert!(
            start.uid() == account.uid && start.gid() == account.gid && start.mode() & 0o077 == 0
        );
        let stamp = if start.is_dir() {
            Stamp {
                identity: identity(&start),
                content: None,
            }
        } else {
            assert!(
                start.is_file() && start.nlink() == 1,
                "private original file required"
            );
            *total = total
                .checked_add(start.len())
                .expect("bounded native bytes");
            assert!(*total <= MAX_BYTES);
            let file = fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(path)
                .expect("open original without links");
            let current = file.metadata().unwrap();
            assert!(identity(&start) == identity(&current) && version(&start) == version(&current));
            let mut reader = (&file).take(start.len() + 1);
            let mut hash = Sha256::new();
            let mut buffer = [0; 8192];
            let mut size = 0;
            loop {
                let count = reader.read(&mut buffer).unwrap();
                if count == 0 {
                    break;
                }
                size += count as u64;
                hash.update(&buffer[..count]);
            }
            let after = file.metadata().unwrap();
            let observed = version(&start);
            assert!(
                size == observed.0
                    && identity(&start) == identity(&after)
                    && observed == version(&after)
            );
            Stamp {
                identity: identity(&start),
                content: Some((hash.finalize().into(), observed)),
            }
        };
        assert!(records.insert(key.clone(), stamp).is_none());
        if start.is_dir() {
            for entry in fs::read_dir(path).unwrap() {
                let entry = entry.unwrap();
                let name = entry.file_name();
                let name = name.to_str().expect("controlled native object name");
                visit(
                    account,
                    &entry.path(),
                    format!("{key}/{name}"),
                    depth + 1,
                    total,
                    records,
                );
            }
        }
    }

    let mut records = Inventory::new();
    let mut total = 0;
    for (key, path) in [
        ("control", &stores.controls),
        ("registry", &stores.registry),
    ] {
        visit(account, path, key.into(), 0, &mut total, &mut records);
    }
    // Include every native database and sidecar alongside the registry. GUI
    // caches and logs under the same app directory are not original records.
    for entry in fs::read_dir(&account.profile).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if let Some(name) = name.to_str().filter(|name| name.contains(".sqlite3")) {
            visit(
                account,
                &entry.path(),
                format!("profile/{name}"),
                0,
                &mut total,
                &mut records,
            );
        }
    }
    assert!(records.contains_key("profile/goals.sqlite3"));
    assert!(records.contains_key(&format!("profile/{}", crate::career_documents::FILE)));
    records
}

fn original_digest(
    mut records: Inventory,
    stores: &Stores,
    shelf: &Path,
    visible: &[Value; 2],
) -> String {
    let writing = format!(
        "registry/{}",
        stores.writing.file_name().unwrap().to_str().unwrap()
    );
    let company = format!("{writing}/{}", shelf.file_name().unwrap().to_str().unwrap());
    for key in [
        "control/private-employer-experiences.owner",
        "control/private-employer-experiences.spent",
    ] {
        records.remove(key);
    }
    for name in [
        "private-employer-experiences.sqlite3",
        "private-employer-experiences.sqlite3-journal",
    ] {
        records.remove(&format!("{writing}/{name}"));
    }
    for name in [
        "followed-companies.sqlite3",
        "followed-companies.sqlite3-journal",
    ] {
        records
            .get_mut(&format!("{company}/{name}"))
            .expect("original company pair")
            .content = None;
    }
    let sources = visible
        .each_ref()
        .map(|row| (&row["reason"], &row["source"]));
    hex(&Sha256::digest(
        serde_json::to_vec(&(records, sources)).unwrap(),
    ))
}

fn imported_cv(store: &DocumentStore, bytes: &[u8]) -> Document {
    let inspected = inspect(FILENAME, bytes.to_vec()).expect("inspect the synthetic provided CV");
    let meta = inspected.metadata();
    let saved = store
        .import(
            &inspected,
            &meta.token,
            &meta.content_digest,
            "document",
            None,
            &Uuid::new_v4().to_string(),
        )
        .expect("import a provided CV version");
    assert!(
        saved.filename == FILENAME
            && saved.format == "pdf"
            && saved.parent_version_id.is_none()
            && saved.duplicate_of.is_none()
    );
    Document {
        filename: saved.filename,
        file_version_id: Uuid::parse_str(&saved.file_version_id).unwrap(),
        content_digest: saved.content_digest,
    }
}

fn verify_documents(account: &Account, documents: &[Document; 2]) {
    let store = DocumentStore::new(&account.profile);
    let listed = store
        .list_documents(None)
        .expect("read all original provided versions");
    assert!(listed.next_before.is_none() && listed.documents.len() == 2);
    let bindings = documents.each_ref().map(|document| DocumentMember {
        file_version_id: document.file_version_id.to_string(),
        filename: document.filename.clone(),
        content_digest: document.content_digest.clone(),
    });
    let verified = store
        .read_verified_members(&bindings)
        .expect("verify the two imported originals");
    assert!(verified.len() == bindings.len());
    for (((file, bound), bytes), listed) in verified
        .iter()
        .zip(bindings)
        .zip(PDFS)
        .zip(listed.documents.iter().rev())
    {
        assert!(
            file.member == bound
                && file.bytes == bytes
                && matches!(file.origin, DocumentOrigin::Provided)
        );
        assert!(
            listed.document.file_version_id == bound.file_version_id
                && listed.document.format == "pdf"
                && listed.document.interpretation == "document"
        );
    }
}

fn draft_document(document: &Document) -> Value {
    json!({"filename":document.filename,"fileVersionId":document.file_version_id,
           "contentDigest":document.content_digest,"format":"pdf"})
}

fn drafts_match(value: &Value, source: &Value, documents: &[Document; 2]) -> bool {
    let Some([later, earlier]) = value.as_array().map(Vec::as_slice) else {
        return false;
    };
    let ordered = [earlier, later];
    ordered.into_iter().enumerate().all(|(index, row)| {
        row.as_object().is_some_and(|body| body.len() == 5)
            && row["revision"] == index + 1
            && row["savedAt"].as_i64().is_some_and(|at| at > 0)
            && row["source"] == *source
            && row["document"] == draft_document(&documents[index])
            && row["introduction"] == INTRODUCTIONS[index]
    }) && later["savedAt"].as_i64() >= earlier["savedAt"].as_i64()
}

fn visit_matches([original, peer]: &[Value; 2], documents: &[Document; 2]) -> bool {
    original["note"] == NOTE
        && peer["note"].is_null()
        && peer["drafts"] == json!([])
        && drafts_match(&original["drafts"], &original["source"], documents)
}

fn assert_companies(visible: &[Value; 2]) {
    for (row, domain, page, reason) in [
        (&visible[0], "alder.example", URL, REASON),
        (&visible[1], "other-alder.example", PEER_PAGE, PEER_REASON),
    ] {
        assert!(
            row["reason"] == reason
                && row["source"]["name"] == "Alder Works"
                && row["source"]["officialDomain"] == domain
                && row["source"]["qualifier"] == "/works"
                && row["source"]["publisher"] == "Alder Works"
                && row["source"]["sourceUrl"] == page
                && row["source"]["finalUrl"] == page
                && row["source"]["observedAt"] == DATE
        );
    }
    assert!(
        visible[0]["source"]["channel"]
            == json!({"destination":"jobs@alder.example", "scope":"Unsolicited applications",
        "instructions":"Send your CV to jobs@alder.example.", "excerpt":"We welcome unsolicited applications. Send your CV to jobs@alder.example."})
            && visible[1]["source"]["channel"].is_null()
    );
}

fn immutable(path: &Path) -> rusqlite::Connection {
    assert!(path.is_file() && fs::canonicalize(path).is_ok_and(|actual| actual == path));
    let uri = format!("file:{}?mode=ro&immutable=1", path.to_str().unwrap());
    rusqlite::Connection::open_with_flags(
        uri,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .unwrap()
}

fn count(path: &Path, statement: &str) -> u32 {
    immutable(path)
        .query_row(statement, [], |row| row.get(0))
        .unwrap()
}

fn draft_only(database: &rusqlite::Connection) -> bool {
    database
        .query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM sqlite_schema WHERE name IN
            ('followed_company_priority_events','followed_company_priority_head',
              'followed_company_application_events','followed_company_application_head',
              'followed_company_application_format'))",
            [],
            |row| row.get(0),
        )
        .expect("check the ordinary company layout")
}

fn preparation_observed(stage: &str) {
    println!("KAREERO_COMPANY_PREPARATION {stage}");
}

fn company_inputs(frame: &Frame, goal: Uuid) -> [FollowInput; 2] {
    use provider_connections::company_source::CompanyIdentityProof;
    let mut first = input(frame, goal);
    let mut peer = input(frame, goal);
    peer.reason = PEER_REASON.into();
    peer.observation.source_url = PEER_PAGE.into();
    peer.observation.final_url = PEER_PAGE.into();
    peer.observation.source_body_digest = [73; 32];
    peer.observation.channel = None;
    for (record, domain) in [
        (&mut first, "alder.example"),
        (&mut peer, "other-alder.example"),
    ] {
        let source = &mut record.observation;
        let proof = CompanyIdentityProof {
            version: 1,
            name: source.publisher.clone(),
            official_domain: domain.into(),
            qualifier: Some("/works".into()),
            publisher: source.publisher.clone(),
            source_authority: source.source_url.clone(),
            jurisdiction: None,
            organization_identifier: None,
            corroboration: "Alder Works official company information".into(),
        };
        // Use the ordinary source field order for both same-named employers.
        source.source_proof = serde_json::to_string(&proof).unwrap();
    }
    [first, peer]
}

fn seed_company_follow(
    config: &Path,
    profile: &Path,
    expected_goal: Uuid,
    mut input: FollowInput,
    first: bool,
    observe: impl Fn(&'static str),
) -> Result<FollowReceipt, crate::applicant_enrollment_bootstrap::linux::Unconfirmed> {
    use crate::applicant_enrollment_bootstrap::linux::Unconfirmed;

    with_original_company_writer(config, profile, |writer| {
        observe("writer");
        let selection = writer.selection();
        let held_owner = writer.owner();
        if held_owner != &input.owner
            || input.goal != expected_goal
            || selection.applicant_id != input.owner.applicant
            || selection.enrollment_generation != input.owner.enrollment
            || selection.selection_generation != input.owner.selection
        {
            return Err(Unconfirmed);
        }
        let goals = GoalStore::new(profile)
            .list_saved_goals(None)
            .map_err(|_| Unconfirmed)?;
        if goals.next_goal_id.is_some()
            || goals.goals.len() != 1
            || goals.goals[0].id != expected_goal.to_string()
            || goals.goals[0].title != GOAL
        {
            return Err(Unconfirmed);
        }
        input.owner = held_owner.clone();
        let frozen = input.freeze()?;
        observe("proof");
        let saved = Cell::new(false);
        let confirmations = Cell::new(0_u8);
        let receipt = writer.write_company_follow(
            &frozen,
            &|current, goal| current == &selection && goal == expected_goal,
            |rows, ready, fresh| {
                if fresh != first || saved.get() {
                    return Err(PrivateStoreUnavailable);
                }
                follow::save(rows, ready, &frozen, fresh)?;
                saved.set(true);
                observe("save");
                Ok(())
            },
            |rows, ready, fresh| {
                if fresh != first || !saved.get() {
                    return Err(PrivateStoreUnavailable);
                }
                let receipt = if fresh {
                    follow::confirm_first(rows, ready, &frozen)?
                } else {
                    follow::confirm(rows, ready, &frozen)?
                };
                if receipt.outcome != FollowOutcome::Saved
                    || receipt.request != frozen.request()
                    || receipt.goal != expected_goal
                {
                    return Err(PrivateStoreUnavailable);
                }
                // The first confirmation is inside the write transaction.
                // Only the subsequent cold read can report confirmation.
                let count = confirmations.get();
                confirmations.set(count + 1);
                if count == 1 {
                    observe("confirmation");
                }
                Ok(receipt)
            },
        )?;
        let expected_confirmations = if first { 3 } else { 2 };
        if confirmations.get() != expected_confirmations {
            return Err(Unconfirmed);
        }
        observe("follow");
        Ok(receipt)
    })
}

#[test]
#[ignore = "requires the closed, registered installed company-draft account"]
fn seed_installed_open_application_companies() {
    Account::require_role(SEED);
    assert!(
        io::stdin().read(&mut [0]).unwrap() == 0,
        "seed accepts no input"
    );
    preparation_observed("invocation");
    let account = Account::open_registered();
    preparation_observed("account");
    let enrolled = account.receipts();
    let stores = Stores::open(&account);
    preparation_observed("owner");
    let before = GoalStore::new(&account.profile)
        .list_saved_goals(None)
        .unwrap();
    assert!(
        before.goals.is_empty()
            && before.next_goal_id.is_none()
            && !account.profile.join(crate::career_documents::FILE).exists(),
        "fixture is already occupied"
    );
    assert!(!fs::read_dir(&stores.writing).unwrap().any(|entry| {
        let entry = entry.unwrap();
        let name = entry.file_name();
        name.as_encoded_bytes().starts_with(b"followed-companies-")
            || name
                .as_encoded_bytes()
                .starts_with(b"private-employer-experiences.")
            || name.as_encoded_bytes().starts_with(b"employer-exclusions.")
    }));
    for name in ["private-employer-experiences", "employer-exclusions"] {
        let owner: Value = serde_json::from_slice(
            &fs::read(stores.controls.join(format!("{name}.owner"))).unwrap(),
        )
        .unwrap();
        assert!(
            owner["phase"]["state"] == "unused"
                && !stores.controls.join(format!("{name}.spent")).exists()
        );
    }
    assert!(
        !stores
            .controls
            .join("employer-exclusions.requests")
            .exists()
    );
    preparation_observed("unused");

    let goal = goal(&account.profile);
    preparation_observed("goal");
    let [first, peer] = company_inputs(&stores.frame, goal);
    let follows = [(first, "original", true), (peer, "peer", false)].map(|(input, name, first)| {
        seed_company_follow(
            &account.config,
            &account.profile,
            goal,
            input,
            first,
            |stage| {
                preparation_observed(&format!("{name}-{stage}"));
            },
        )
        .expect("save the real scoped Follow in the original shelf")
    });
    let library = DocumentStore::new(&account.profile);
    let documents = PDFS.map(|bytes| imported_cv(&library, bytes));
    preparation_observed("documents");
    let shelf = stores.shelf(&account);
    let fixed = inventory(&account, &stores);
    verify_documents(&account, &documents);
    let issuer = FirstApplicantAuthority::new(account.config.clone());
    let visible = Entries::read_installed_company_drafts(&account.profile, &issuer, goal, follows);
    assert_companies(&visible);
    preparation_observed("originals");
    assert!(
        visible
            .iter()
            .all(|row| row["note"].is_null() && row["drafts"] == json!([]))
    );
    preparation_observed("empty-histories");
    assert!(inventory(&account, &stores) == fixed && enrolled == account.receipts());
    account.closed();
    let evidence = Evidence {
        goal,
        applicant: Applicant::from(&enrolled),
        companies: follows.map(Company::from),
        documents,
        original_digest: original_digest(fixed, &stores, &shelf, &visible),
    };
    let encoded = serde_json::to_string(&evidence).unwrap();
    assert!(decode(encoded.as_bytes()).is_some());
    preparation_observed("handoff");
    println!("KAREERO_COMPANY_FIXTURE {encoded}");
}

#[test]
#[ignore = "requires the exact closed installed company-draft account and its private seed handoff"]
fn verify_installed_open_application_drafts() {
    assert!(verify_visit(READ).is_none());
    println!("KAREERO_COMPANY_DRAFTS_CONFIRMED");
}

#[test]
#[ignore = "requires the exact closed installed company-priorities account and its private seed handoff"]
fn verify_installed_company_priorities() {
    assert!(verify_visit(PRIORITIES_READ).is_none());
    println!("KAREERO_COMPANY_PRIORITIES_CONFIRMED");
}

#[test]
#[ignore = "requires the exact closed installed company account before application reports"]
fn bind_installed_open_application_drafts() {
    let binding = verify_visit(BIND_DRAFTS).expect("exact original draft binding");
    println!("KAREERO_COMPANY_ORIGINAL_DRAFTS {binding}");
}

#[test]
#[ignore = "requires the exact closed installed history account and original draft binding"]
fn verify_installed_open_application_history() {
    assert!(verify_visit(HISTORY_READ).is_none());
    println!("KAREERO_COMPANY_HISTORY_CONFIRMED");
}

fn verify_visit(role: &str) -> Option<String> {
    let account = Account::open(role);
    let mut raw = Vec::new();
    let limit = if role == HISTORY_READ {
        MAX_INPUT + 65
    } else {
        MAX_INPUT
    };
    assert!(
        io::stdin()
            .take((limit + 1) as u64)
            .read_to_end(&mut raw)
            .is_ok(),
        "read the private handoff"
    );
    assert!(raw.len() <= limit, "bounded private handoff");
    let (seed, claimed) = match role {
        HISTORY_READ => {
            let (seed, marker) = history::parse_handoff(&raw).expect("exact history handoff");
            (seed, Some(marker))
        }
        BIND_DRAFTS => {
            assert!(!raw.contains(&b'\n'), "canonical original seed");
            (raw.as_slice(), None)
        }
        _ => (raw.as_slice(), None),
    };
    let evidence = decode(seed).expect("exact private fixture handoff");
    let enrolled = account.receipts();
    assert!(
        Applicant::from(&enrolled) == evidence.applicant,
        "use the same enrolled applicant"
    );
    let stores = Stores::open(&account);
    let shelf = stores.shelf(&account);
    let before = inventory(&account, &stores);
    let goals = GoalStore::new(&account.profile)
        .list_saved_goals(None)
        .unwrap();
    let [goal] = goals.goals.as_slice() else {
        panic!("expected the one original goal");
    };
    assert!(
        goal.title == GOAL && goal.id == evidence.goal.to_string() && goals.next_goal_id.is_none()
    );
    verify_documents(&account, &evidence.documents);
    let issuer = FirstApplicantAuthority::new(account.config.clone());
    let visible = Entries::read_installed_company_drafts(
        &account.profile,
        &issuer,
        evidence.goal,
        evidence
            .companies
            .map(|company| company.receipt(evidence.goal)),
    );
    assert_companies(&visible);
    assert!(
        visit_matches(&visible, &evidence.documents),
        "the exact private note and two original draft revisions"
    );
    assert!(
        count(
            &stores.writing.join("private-employer-experiences.sqlite3"),
            "SELECT count(*) FROM private_experience_current"
        ) == 1
    );
    assert!(
        count(
            &shelf.join("followed-companies.sqlite3"),
            "SELECT (SELECT count(*) FROM followed_company_open_applications) = 2
                 AND (SELECT count(*) FROM followed_company_identities) = 2
                 AND (SELECT count(*) FROM followed_company_follows) = 2
                 AND (SELECT count(*) FROM followed_company_observations) = 2
                 AND (SELECT count(*) FROM followed_company_follow_outcomes) = 2
                 AND NOT EXISTS (SELECT 1 FROM sqlite_schema WHERE name='followed_company_openings')"
        ) == 1,
        "no extra company, source, application or vacancy records"
    );
    let database = shelf.join("followed-companies.sqlite3");
    let binding = match role {
        PRIORITIES_READ => {
            let last_draft = visible[0]["drafts"][0]["savedAt"]
                .as_i64()
                .expect("exact last draft time");
            priorities::verify(&account, &issuer, &evidence, &database, last_draft);
            None
        }
        HISTORY_READ => {
            history::verify(
                &account,
                &issuer,
                &evidence,
                &database,
                seed,
                claimed.expect("draft binding"),
            );
            None
        }
        _ => {
            let db = immutable(&database);
            assert!(
                draft_only(&db),
                "the ordinary draft visit must not record a comparison or application"
            );
            (role == BIND_DRAFTS).then(|| history::bind(&db, &evidence, seed))
        }
    };
    assert!(
        inventory(&account, &stores) == before && account.receipts() == enrolled,
        "verification must not mutate the original owners or records"
    );
    assert!(
        original_digest(before, &stores, &shelf, &visible) == evidence.original_digest,
        "the original immutable fixture changed"
    );
    account.closed();
    binding
}
