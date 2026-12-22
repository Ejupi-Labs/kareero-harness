//! Controlled durable admission and recovery; this module is compiled only for tests.
use super::*;
use crate::{
    campaign_document_packet::Scope,
    campaign_materials::local_letter_disclosure::ApplicantBinding,
    career_document_db::{self, StoreKind},
    store_file::{StoreFile, Witness},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{future::Future, path::PathBuf, process::Child};

const LEAF: &str = "controlled-letter-attempts.sqlite3";
const APPLICATION: i64 = 0x4b4c4154;
const INTENT_BYTES: usize = 64 * 1024;
const OWNER_SCHEMA: &str =
    "CREATE TABLE letter_owner(id INTEGER PRIMARY KEY CHECK(id=1),binding BLOB NOT NULL) STRICT";
const ATTEMPT_SCHEMA: &str = "CREATE TABLE letter_attempts(operation TEXT PRIMARY KEY NOT NULL,confirmation TEXT NOT NULL UNIQUE,executor TEXT NOT NULL UNIQUE,intent BLOB NOT NULL,intent_digest BLOB NOT NULL,claim TEXT UNIQUE,state TEXT NOT NULL CHECK(state IN ('admitted','claimed','unused','received')),response BLOB,response_digest BLOB,CHECK((state='admitted' AND claim IS NULL) OR state='unused' OR (state IN ('claimed','received') AND claim IS NOT NULL)),CHECK((state='received' AND response IS NOT NULL AND response_digest IS NOT NULL) OR (state!='received' AND response IS NULL AND response_digest IS NULL))) STRICT";

#[derive(Debug, PartialEq, Eq)]
enum AttemptError {
    Unavailable,
    Conflict,
    Authority,
    Disputed,
}

impl From<rusqlite::Error> for AttemptError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Unavailable
    }
}

type Result<T> = std::result::Result<T, AttemptError>;

fn hash(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|_| AttemptError::Unavailable)
}

fn sql_limit(bytes: usize) -> Result<i64> {
    i64::try_from(bytes).map_err(|_| AttemptError::Unavailable)
}

fn valid_id(id: Uuid) -> bool {
    id.get_version_num() == 4 && id.get_variant() == uuid::Variant::RFC4122
}

fn parse_id(text: &str) -> Result<Uuid> {
    let id = Uuid::parse_str(text).map_err(|_| AttemptError::Unavailable)?;
    if !valid_id(id) || id.to_string() != text {
        return Err(AttemptError::Unavailable);
    }
    Ok(id)
}

/// The independently retained original physical profile and leaf, issued only
/// by explicit synthetic setup. A history row cannot produce this authority.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LedgerIdentity {
    root: PathBuf,
    principal: String,
    enrollment: Uuid,
    witness: Witness,
    store: Uuid,
}

#[derive(Clone)]
struct Ledger {
    identity: LedgerIdentity,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
enum AttemptStatus {
    Unclaimed,
    Unconfirmed,
    Unused,
    Received { bytes: Vec<u8>, digest: [u8; 32] },
}

fn recognize(db: &Connection) -> Result<()> {
    let app: i64 = db.pragma_query_value(None, "application_id", |row| row.get(0))?;
    let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let count: i64 = db.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE sql IS NOT NULL",
        [],
        |row| row.get(0),
    )?;
    if (app, version, count) != (APPLICATION, 1, 2) {
        return Err(AttemptError::Unavailable);
    }
    for (name, expected) in [
        ("letter_owner", OWNER_SCHEMA),
        ("letter_attempts", ATTEMPT_SCHEMA),
    ] {
        let actual: String = db.query_row(
            "SELECT sql FROM sqlite_schema WHERE type='table' AND name=? AND tbl_name=?",
            params![name, name],
            |row| row.get(0),
        )?;
        if actual != expected {
            return Err(AttemptError::Unavailable);
        }
    }
    Ok(())
}

impl Ledger {
    fn provision(applicant: &ApplicantBinding) -> Result<Self> {
        if applicant.principal.trim().is_empty()
            || !valid_id(applicant.enrollment_generation)
            || applicant.root.join(LEAF).symlink_metadata().is_ok()
        {
            return Err(AttemptError::Authority);
        }
        let mut bound =
            career_document_db::open(&applicant.root, LEAF, true, StoreKind::LetterAttempt)
                .map_err(|_| AttemptError::Unavailable)?
                .ok_or(AttemptError::Unavailable)?;
        let witness = bound
            .witness
            .witness()
            .map_err(|_| AttemptError::Unavailable)?;
        let identity = LedgerIdentity {
            root: applicant.root.clone(),
            principal: applicant.principal.clone(),
            enrollment: applicant.enrollment_generation,
            witness,
            store: Uuid::new_v4(),
        };
        let tx = bound
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let count: i64 =
            tx.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
        let app: i64 = tx.pragma_query_value(None, "application_id", |row| row.get(0))?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if (count, app, version) != (0, 0, 0) {
            return Err(AttemptError::Unavailable);
        }
        tx.execute(OWNER_SCHEMA, [])?;
        tx.execute(ATTEMPT_SCHEMA, [])?;
        tx.pragma_update(None, "application_id", APPLICATION)?;
        tx.pragma_update(None, "user_version", 1)?;
        tx.execute(
            "INSERT INTO letter_owner(id,binding) VALUES(1,?)",
            [encode(&identity)?],
        )?;
        recognize(&tx)?;
        career_document_db::check_binding(&bound.witness, &identity.root, LEAF)
            .map_err(|_| AttemptError::Unavailable)?;
        tx.commit().map_err(|_| AttemptError::Disputed)?;
        bound.recheck().map_err(|_| AttemptError::Disputed)?;
        Ok(Self { identity })
    }

    fn from_identity(identity: LedgerIdentity) -> Self {
        Self { identity }
    }

    fn check_owner(&self, applicant: &ApplicantBinding) -> Result<()> {
        if applicant.root != self.identity.root
            || applicant.principal != self.identity.principal
            || applicant.enrollment_generation != self.identity.enrollment
        {
            return Err(AttemptError::Authority);
        }
        Ok(())
    }

    fn check_witness(&self, witness: &StoreFile) -> Result<()> {
        if witness.witness().map_err(|_| AttemptError::Unavailable)? != self.identity.witness {
            return Err(AttemptError::Unavailable);
        }
        Ok(())
    }

    fn verify(&self, db: &Connection) -> Result<()> {
        recognize(db)?;
        let recorded: Vec<u8> = db.query_row(
            "SELECT binding FROM letter_owner WHERE id=1 AND length(binding)<=?",
            [sql_limit(INTENT_BYTES)?],
            |row| row.get(0),
        )?;
        if !valid_id(self.identity.store) || recorded != encode(&self.identity)? {
            return Err(AttemptError::Unavailable);
        }
        Ok(())
    }

    fn read<T>(&self, action: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let _guard = career_document_db::letter_attempt_read_guard()
            .map_err(|_| AttemptError::Unavailable)?;
        let root = &self.identity.root;
        let witness = StoreFile::bind(root, LEAF, true).map_err(|_| AttemptError::Unavailable)?;
        self.check_witness(&witness)?;
        let mut db = career_document_db::open_bound_initialized_read(&witness, root, LEAF)
            .map_err(|_| AttemptError::Unavailable)?;
        let tx = db.transaction()?;
        self.verify(&tx)?;
        let result = action(&tx)?;
        career_document_db::check_read_snapshot(&witness, root, LEAF)
            .map_err(|_| AttemptError::Unavailable)?;
        tx.commit()?;
        career_document_db::check_read_snapshot(&witness, root, LEAF)
            .map_err(|_| AttemptError::Unavailable)?;
        self.check_witness(&witness)?;
        Ok(result)
    }

    fn write<T>(
        &self,
        action: impl FnOnce(&Connection) -> Result<T>,
        before_commit: impl FnOnce() -> Result<()>,
    ) -> Result<T> {
        let root = &self.identity.root;
        let mut bound =
            career_document_db::open_existing_writer(root, LEAF, StoreKind::LetterAttempt)
                .map_err(|_| AttemptError::Unavailable)?
                .ok_or(AttemptError::Unavailable)?;
        self.check_witness(&bound.witness)?;
        bound.db.execute_batch("PRAGMA trusted_schema=OFF")?;
        let tx = bound
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        self.verify(&tx)?;
        let value = action(&tx)?;
        self.check_witness(&bound.witness)?;
        career_document_db::check_binding(&bound.witness, root, LEAF)
            .map_err(|_| AttemptError::Unavailable)?;
        before_commit()?;
        tx.commit().map_err(|_| AttemptError::Disputed)?;
        bound.recheck().map_err(|_| AttemptError::Disputed)?;
        self.check_witness(&bound.witness)
            .map_err(|_| AttemptError::Disputed)?;
        Ok(value)
    }

    fn check(
        &self,
        applicant: &ApplicantBinding,
        operation: Uuid,
    ) -> Result<Option<AttemptStatus>> {
        self.check_owner(applicant)?;
        self.read(|db| self.row(db, operation).map(|row| row.map(|row| row.status)))
    }

    fn row(&self, db: &Connection, operation: Uuid) -> Result<Option<Row>> {
        if !valid_id(operation) {
            return Err(AttemptError::Conflict);
        }
        let raw = db.query_row("SELECT confirmation,executor,CASE WHEN length(intent)<=?2 THEN intent END,intent_digest,claim,state,CASE WHEN length(response)<=?3 THEN response END,response_digest FROM letter_attempts WHERE operation=?1",
            params![operation.to_string(),sql_limit(INTENT_BYTES)?,sql_limit(RESPONSE_BYTES)?], |row| Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,Vec<u8>>(2)?,row.get::<_,Vec<u8>>(3)?,row.get::<_,Option<String>>(4)?,row.get::<_,String>(5)?,row.get::<_,Option<Vec<u8>>>(6)?,row.get::<_,Option<Vec<u8>>>(7)?))).optional()?;
        let Some((
            confirmation,
            executor,
            intent,
            intent_digest,
            claim,
            state,
            response,
            response_digest,
        )) = raw
        else {
            return Ok(None);
        };
        let confirmation = parse_id(&confirmation)?;
        let executor = parse_id(&executor)?;
        let claim = claim.as_deref().map(parse_id).transpose()?;
        let intent_value: Value =
            serde_json::from_slice(&intent).map_err(|_| AttemptError::Unavailable)?;
        let digest = record_digest(&self.identity, operation, confirmation, executor, &intent);
        if intent_digest != digest
            || intent_value["confirmation"] != json!(confirmation)
            || intent_value["applicant"]["principal"] != json!(self.identity.principal)
            || intent_value["applicant"]["enrollment"] != json!(self.identity.enrollment)
            || intent_value["applicant"]["root"] != json!(self.identity.root)
            || encode(&intent_value)? != intent
        {
            return Err(AttemptError::Unavailable);
        }
        let status = match (state.as_str(), claim, response, response_digest) {
            ("admitted", None, None, None) => AttemptStatus::Unclaimed,
            ("claimed", Some(_), None, None) => AttemptStatus::Unconfirmed,
            ("unused", _, None, None) => AttemptStatus::Unused,
            ("received", Some(_), Some(bytes), Some(saved)) if saved == hash(&bytes) => {
                AttemptStatus::Received {
                    digest: hash(&bytes),
                    bytes,
                }
            }
            _ => return Err(AttemptError::Unavailable),
        };
        Ok(Some(Row {
            operation,
            confirmation,
            executor,
            intent,
            digest,
            claim,
            status,
        }))
    }

    fn existing(
        &self,
        db: &Connection,
        operation: Uuid,
        approval: &Approval,
    ) -> Result<Option<AttemptStatus>> {
        if let Some(row) = self.row(db, operation)? {
            if row.confirmation != approval.original.approval || row.intent != approval.intent {
                return Err(AttemptError::Conflict);
            }
            return Ok(Some(row.status));
        }
        let used: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM letter_attempts WHERE confirmation=?)",
            [approval.original.approval.to_string()],
            |row| row.get(0),
        )?;
        if used {
            return Err(AttemptError::Conflict);
        }
        Ok(None)
    }

    fn admit(&self, operation: Uuid, approval: &Approval) -> Result<Admission> {
        if !valid_id(operation) {
            return Err(AttemptError::Conflict);
        }
        let guard = approval
            .owner
            .state
            .lock()
            .map_err(|_| AttemptError::Authority)?;
        self.check_owner(&guard.current.revisions.expected_applicant)?;
        if let Some(status) = self.read(|db| self.existing(db, operation, approval))? {
            return Ok(Admission::Existing(status));
        }
        approval.check(&guard)?;
        let executor = Uuid::new_v4();
        let confirmation = approval.original.approval;
        let digest = record_digest(
            &self.identity,
            operation,
            confirmation,
            executor,
            &approval.intent,
        );
        self.write(|db| {
            if let Some(status) = self.existing(db, operation, approval)? { return Ok(Admission::Existing(status)); }
            db.execute("INSERT INTO letter_attempts(operation,confirmation,executor,intent,intent_digest,state) VALUES(?1,?2,?3,?4,?5,'admitted')",
                params![operation.to_string(),confirmation.to_string(),executor.to_string(),&approval.intent,digest.as_slice()])?;
            Ok(Admission::First(Box::new(Executor { ledger:self.clone(), operation, confirmation, executor, digest, approval:approval.clone(), life:Mutex::new(ExecutorLife::Live) })))
        }, || approval.check(&guard))
    }

    /// The supervisor must establish positive writer retirement separately from
    /// history and supply independently verified original applicant authority.
    fn close_retired(
        &self,
        applicant: &ApplicantBinding,
        retired: RetiredExecutor,
    ) -> Result<AttemptStatus> {
        self.check_owner(applicant)?;
        self.close_unclaimed(&retired.target)
    }

    fn close_unclaimed(&self, target: &RetirementTarget) -> Result<AttemptStatus> {
        if target.store != self.identity.store || target.witness != self.identity.witness {
            return Err(AttemptError::Conflict);
        }
        self.write(|db| {
            let row = self.row(db, target.operation)?.ok_or(AttemptError::Conflict)?;
            if row.confirmation != target.confirmation || row.executor != target.executor
                || row.digest != target.digest || row.claim.is_some()
                || row.status != AttemptStatus::Unclaimed
            {
                return Err(AttemptError::Conflict);
            }
            let changed = db.execute(
                "UPDATE letter_attempts SET state='unused' WHERE operation=?1 AND confirmation=?2 AND executor=?3 AND intent_digest=?4 AND state='admitted' AND claim IS NULL",
                params![target.operation.to_string(), target.confirmation.to_string(), target.executor.to_string(), target.digest.as_slice()],
            )?;
            if changed != 1 {
                return Err(AttemptError::Conflict);
            }
            Ok(AttemptStatus::Unused)
        }, || Ok(()))
    }

    fn record_result(
        &self,
        binding: &ClaimBinding,
        outcome: &LetterHandoffOutcome,
    ) -> Result<AttemptStatus> {
        if binding.store != self.identity.store || binding.witness != self.identity.witness {
            return Err(AttemptError::Conflict);
        }
        if matches!(outcome, LetterHandoffOutcome::Uncertain) {
            return self.read(|db| {
                binding.check(self.row(db, binding.operation)?)?;
                Ok(AttemptStatus::Unconfirmed)
            });
        }
        self.write(|db| {
            binding.check(self.row(db,binding.operation)?)?;
            let (state, response, digest, status) = match outcome {
                LetterHandoffOutcome::Refused(_) => ("unused",None,None,AttemptStatus::Unused),
                LetterHandoffOutcome::Received(bytes) if bytes.len() <= RESPONSE_BYTES => {
                    let digest = hash(bytes);
                    ("received",Some(bytes.as_slice()),Some(digest),AttemptStatus::Received { bytes: bytes.clone(), digest })
                }
                _ => return Err(AttemptError::Conflict),
            };
            let changed = db.execute("UPDATE letter_attempts SET state=?1,response=?2,response_digest=?3 WHERE operation=?4 AND confirmation=?5 AND executor=?6 AND intent_digest=?7 AND claim=?8 AND state='claimed'", params![state,response,digest.as_ref().map(|d| d.as_slice()),binding.operation.to_string(),binding.confirmation.to_string(),binding.executor.to_string(),binding.digest.as_slice(),binding.claim.to_string()])?;
            if changed != 1 { return Err(AttemptError::Conflict); }
            Ok(status)
        }, || Ok(()))
    }
}

fn record_digest(
    identity: &LedgerIdentity,
    operation: Uuid,
    confirmation: Uuid,
    executor: Uuid,
    intent: &[u8],
) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(identity.store.as_bytes());
    let ((root_device, root_file), (leaf_device, leaf_file)) = identity.witness;
    for value in [root_device, root_file, leaf_device, leaf_file] {
        digest.update(value.to_be_bytes());
    }
    digest.update(operation.as_bytes());
    digest.update(confirmation.as_bytes());
    digest.update(executor.as_bytes());
    digest.update(intent);
    digest.finalize().into()
}

struct Row {
    operation: Uuid,
    confirmation: Uuid,
    executor: Uuid,
    intent: Vec<u8>,
    digest: [u8; 32],
    claim: Option<Uuid>,
    status: AttemptStatus,
}

/// Private live evidence derived from the exact session. Cloning the evidence
/// lets callers compete at admission; it carries no sender or dispatch permit.
#[derive(Clone)]
struct Approval {
    owner: Arc<LetterHandoffOwner>,
    original: LetterOwnerSnapshot,
    continuity: Uuid,
    intent: Vec<u8>,
}

impl Approval {
    fn check(&self, guard: &OwnerState) -> Result<()> {
        if guard.retired
            || guard.first_handoffs != 0
            || guard.continuity != self.continuity
            || guard.current != self.original
            || !self.original.valid_at(Instant::now())
            || !valid_id(self.original.approval)
        {
            return Err(AttemptError::Authority);
        }
        Ok(())
    }
}

fn span_value(span: &crate::campaign_materials::local_letter_disclosure::ByteSpan) -> Value {
    json!([span.start, span.end])
}

impl ReviewedLetterSession {
    fn approval(&self) -> Result<Approval> {
        let original = &self.original;
        let worker = &original.worker;
        let revisions = &original.revisions;
        let applicant = &revisions.expected_applicant;
        let vacancy = &applicant.vacancy;
        let scope = match vacancy.scope {
            Scope::Campaign(id) => json!({"campaign":id}),
            Scope::Panta { goal, context } => json!({"panta": {"goal":goal,"context":context}}),
        };
        let body = self.input.body();
        let payload: Value = serde_json::from_slice(body).map_err(|_| AttemptError::Unavailable)?;
        let selected = payload["messages"][1]["content"]
            .as_str()
            .ok_or(AttemptError::Unavailable)?;
        let system = payload["messages"][0]["content"]
            .as_str()
            .ok_or(AttemptError::Unavailable)?;
        let mut schema = payload["response_format"].clone();
        schema.sort_all_objects();
        let (started, finished, tokens) = self.input.measurement();
        let inspected = worker.inspection.inspected_at;
        let relative = |time: Instant| {
            time.checked_duration_since(inspected)
                .map(|duration| duration.as_nanos())
                .ok_or(AttemptError::Authority)
        };
        let mut intent = json!({
            "purpose":"cover letter", "confirmation": original.approval, "continuity": self.continuity,
            "applicant": {"principal":applicant.principal,"display_name":applicant.display_name,"root":applicant.root,"enrollment":applicant.enrollment_generation,"selection_generation":applicant.selection_generation},
            "vacancy": {"scope":scope,"assessment":vacancy.assessment,"selection":vacancy.selection,"publication":vacancy.publication},
            "facts": revisions.facts.iter().map(|fact| json!({"id":fact.id,"revision":fact.revision})).collect::<Vec<_>>(),
            "literal": revisions.literal.as_ref().map(|literal| json!({"version":literal.version,"digest":literal.digest,"span":span_value(&literal.span)})),
            "posting_span": revisions.posting_span.as_ref().map(span_value), "language": revisions.language,
            "selected_data_sha256":hash(selected.as_bytes()),"body_sha256":hash(body),"template_sha256":hash(system.as_bytes()),"schema_sha256":hash(&encode(&schema)?),
            "inspection": {"id":worker.inspection.id,"expected":revisions.expected_inspection,"client":worker.inspection.client,"address":worker.inspection.address,"model":worker.inspection.model,"receiving_program":"llama.cpp"},
            "worker": {"listener":worker.listener,"process_start":worker.process_start,"executable":worker.executable_sha256,"weights":worker.loaded_weights_sha256,"template":worker.template_sha256,"tokenizer":worker.tokenizer_sha256,"settings":worker.settings_sha256,"context":worker.context_tokens.get(),"output":worker.output_tokens,"fingerprint":worker.count_source().worker_and_configuration_sha256,"valid_for_ns":relative(worker.expires_at)?},
            "measurement":{"started_ns":relative(started)?,"finished_ns":relative(finished)?,"input_tokens":tokens,"body_sha256":original.request_sha256},"approval_valid_for_ns":relative(original.expires_at)?
        });
        intent.sort_all_objects();
        let intent = encode(&intent)?;
        if intent.len() > INTENT_BYTES || hash(body) != original.request_sha256 {
            return Err(AttemptError::Authority);
        }
        let approval = Approval {
            owner: self.owner.clone(),
            original: original.clone(),
            continuity: self.continuity,
            intent,
        };
        let guard = approval
            .owner
            .state
            .lock()
            .map_err(|_| AttemptError::Authority)?;
        approval.check(&guard)?;
        drop(guard);
        Ok(approval)
    }
}

enum Admission {
    First(Box<Executor>),
    Existing(AttemptStatus),
}
enum ExecutorLife {
    Live,
    Retired,
    ClaimSpent,
}

struct Executor {
    ledger: Ledger,
    operation: Uuid,
    confirmation: Uuid,
    executor: Uuid,
    digest: [u8; 32],
    approval: Approval,
    life: Mutex<ExecutorLife>,
}

impl Executor {
    fn operation(&self) -> Uuid {
        self.operation
    }

    fn check_unclaimed(&self, row: Option<Row>) -> Result<()> {
        let row = row.ok_or(AttemptError::Conflict)?;
        if row.operation != self.operation
            || row.confirmation != self.confirmation
            || row.executor != self.executor
            || row.digest != self.digest
            || row.intent != self.approval.intent
            || row.claim.is_some()
            || row.status != AttemptStatus::Unclaimed
        {
            return Err(AttemptError::Conflict);
        }
        Ok(())
    }

    fn retirement_target(&self) -> RetirementTarget {
        RetirementTarget {
            operation: self.operation,
            confirmation: self.confirmation,
            executor: self.executor,
            digest: self.digest,
            store: self.ledger.identity.store,
            witness: self.ledger.identity.witness,
            writer_pid: std::process::id(),
        }
    }

    fn retire(&self) -> Result<AttemptStatus> {
        let mut life = self.life.lock().map_err(|_| AttemptError::Authority)?;
        if !matches!(*life, ExecutorLife::Live) {
            return Err(AttemptError::Conflict);
        }
        *life = ExecutorLife::Retired;
        self.ledger.close_unclaimed(&self.retirement_target())
    }

    fn claim(&self, session: ReviewedLetterSession) -> Result<Dispatch> {
        self.claim_observed(session, || true)
    }

    fn claim_observed(
        &self,
        session: ReviewedLetterSession,
        committed: impl FnOnce() -> bool,
    ) -> Result<Dispatch> {
        let mut life = self.life.lock().map_err(|_| AttemptError::Authority)?;
        if !matches!(*life, ExecutorLife::Live) {
            return Err(AttemptError::Conflict);
        }
        let approval = session.approval()?;
        if !Arc::ptr_eq(&approval.owner, &self.approval.owner)
            || approval.original != self.approval.original
            || approval.continuity != self.approval.continuity
            || approval.intent != self.approval.intent
        {
            return Err(AttemptError::Conflict);
        }
        let guard = approval
            .owner
            .state
            .lock()
            .map_err(|_| AttemptError::Authority)?;
        approval.check(&guard)?;
        self.ledger
            .check_owner(&guard.current.revisions.expected_applicant)?;
        *life = ExecutorLife::ClaimSpent;
        let claim = Uuid::new_v4();
        self.ledger.write(|db| {
            self.check_unclaimed(self.ledger.row(db,self.operation)?)?;
            if db.execute("UPDATE letter_attempts SET claim=?1,state='claimed' WHERE operation=?2 AND executor=?3 AND intent_digest=?4 AND state='admitted' AND claim IS NULL", params![claim.to_string(),self.operation.to_string(),self.executor.to_string(),self.digest.as_slice()])? != 1 { return Err(AttemptError::Conflict); }
            Ok(())
        }, || approval.check(&guard))?;
        drop(guard);
        if !committed() {
            return Err(AttemptError::Disputed);
        }
        let witness = {
            let _guard = career_document_db::letter_attempt_read_guard()
                .map_err(|_| AttemptError::Disputed)?;
            let witness = StoreFile::bind(&self.ledger.identity.root, LEAF, true)
                .map_err(|_| AttemptError::Disputed)?;
            self.ledger
                .check_witness(&witness)
                .map_err(|_| AttemptError::Disputed)?;
            DispatchWitness(Some(witness))
        };
        let binding = ClaimBinding {
            operation: self.operation,
            confirmation: self.confirmation,
            executor: self.executor,
            digest: self.digest,
            claim,
            store: self.ledger.identity.store,
            witness: self.ledger.identity.witness,
        };
        self.ledger
            .read(|db| binding.check(self.ledger.row(db, self.operation)?))
            .map_err(|_| AttemptError::Disputed)?;
        Ok(Dispatch {
            ledger: self.ledger.clone(),
            binding,
            witness,
            session,
        })
    }
}

/// Correlation sent by the still-live original executor to its private
/// supervisor. This data alone conveys no retirement or dispatch authority.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RetirementTarget {
    operation: Uuid,
    confirmation: Uuid,
    executor: Uuid,
    digest: [u8; 32],
    store: Uuid,
    witness: Witness,
    writer_pid: u32,
}

/// The controlled supervisor has joined the original process it started. No
/// history read or unresolved receiver observation can construct this proof.
struct RetiredExecutor {
    target: RetirementTarget,
}

impl RetiredExecutor {
    fn after_child_exit(writer: &mut Child, target: RetirementTarget) -> Result<Self> {
        if writer.id() != target.writer_pid
            || writer
                .try_wait()
                .map_err(|_| AttemptError::Authority)?
                .is_none()
        {
            return Err(AttemptError::Authority);
        }
        Ok(Self { target })
    }
}

#[derive(Clone)]
struct ClaimBinding {
    operation: Uuid,
    confirmation: Uuid,
    executor: Uuid,
    digest: [u8; 32],
    claim: Uuid,
    store: Uuid,
    witness: Witness,
}

impl ClaimBinding {
    fn check(&self, row: Option<Row>) -> Result<()> {
        let row = row.ok_or(AttemptError::Conflict)?;
        if row.operation != self.operation
            || row.confirmation != self.confirmation
            || row.executor != self.executor
            || row.digest != self.digest
            || row.claim != Some(self.claim)
            || row.status != AttemptStatus::Unconfirmed
        {
            return Err(AttemptError::Conflict);
        }
        Ok(())
    }
}

/// Close the retained file descriptor on the same local serialization boundary
/// as SQLite. On process-scoped VFS locks an unrelated descriptor close during
/// a write could otherwise disturb the writer's reservation.
struct DispatchWitness(Option<StoreFile>);

impl Drop for DispatchWitness {
    fn drop(&mut self) {
        let _guard = career_document_db::letter_attempt_read_guard();
        drop(self.0.take());
    }
}

/// Non-clonable permit reachable only from the successful original executor.
struct Dispatch {
    ledger: Ledger,
    binding: ClaimBinding,
    witness: DispatchWitness,
    session: ReviewedLetterSession,
}

impl Dispatch {
    async fn run(
        self,
        before_guard: impl Future<Output = ()>,
        after_enqueue: impl FnOnce(),
    ) -> DispatchResult {
        let Self {
            ledger,
            binding,
            witness,
            session,
        } = self;
        let root = &ledger.identity.root;
        let outcome = if ledger
            .read(|db| binding.check(ledger.row(db, binding.operation)?))
            .is_err()
        {
            LetterHandoffOutcome::Refused(LetterRefusal::Unavailable)
        } else {
            session
                .complete_bound(
                    Instant::now() + COMPLETION_TIMEOUT,
                    before_guard,
                    || {
                        let guard = career_document_db::try_letter_attempt_read_guard().ok()?;
                        let held = witness.0.as_ref()?;
                        career_document_db::check_read_snapshot(held, root, LEAF).ok()?;
                        ledger.check_witness(held).ok()?;
                        Some(guard)
                    },
                    after_enqueue,
                )
                .await
        };
        DispatchResult {
            ledger,
            binding,
            outcome,
        }
    }
}

struct DispatchResult {
    ledger: Ledger,
    binding: ClaimBinding,
    outcome: LetterHandoffOutcome,
}

impl DispatchResult {
    fn settle(self) -> Result<AttemptStatus> {
        self.ledger.record_result(&self.binding, &self.outcome)
    }
}

#[cfg(test)]
#[path = "reviewed_letter_attempt_tests.rs"]
mod tests;
