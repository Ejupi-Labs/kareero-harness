//! Compiled controlled native actors. No app, real profile or production entry.
use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::fs::OpenOptionsExt,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::OnceLock,
};

#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Create {
        admission: Admission,
        stop: Option<Step>,
        pause: Option<Step>,
        fault: Option<Step>,
        expire: Option<Step>,
        repeat_same_lease: bool,
    },
    Verify {
        scope: Uuid,
        pause: bool,
    },
    Materials {
        scope: Uuid,
        writable: bool,
        pause: bool,
        create_sibling: bool,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
enum Reply {
    AdmissionReady {
        operation: Uuid,
    },
    Step {
        step: Step,
    },
    VerificationReady,
    MaterialsHeld,
    Result {
        verified: bool,
        witness: Option<ObjectWitness>,
    },
}

fn report(reply: Reply) {
    println!("WORKSPACE_BIRTH {}", serde_json::to_string(&reply).unwrap());
    io::stdout().flush().unwrap();
}

#[test]
#[ignore = "controlled subprocess only; admitted by the prospective workspace fixture owner"]
fn controlled_actor() {
    let mut input = io::stdin().lock();
    let mut line = String::new();
    (&mut input).take(16_385).read_line(&mut line).unwrap();
    assert!(line.len() <= 16_384 && line.ends_with('\n'));
    let request: Request = serde_json::from_str(&line).unwrap();
    let (observed, role) = match &request {
        Request::Create { admission, .. } => (admission.scope, "birth/create"),
        Request::Verify { scope, .. } => (*scope, "birth/verify"),
        Request::Materials {
            scope, writable, ..
        } => (
            *scope,
            if *writable {
                "birth/materials-write"
            } else {
                "birth/materials-read"
            },
        ),
    };
    observation::at_start(observed, role);
    let result = match request {
        Request::Create {
            admission,
            stop,
            pause,
            fault,
            expire,
            repeat_same_lease,
        } => {
            let mut lease =
                CreationLease::admit(admission).expect("authentic controlled admission");
            // The independently retaining fixture owner rechecks its continuous
            // originals after this actor has acquired its own native watches.
            let operation = lease.admission.operation_id;
            report(Reply::AdmissionReady { operation });
            let mut permit = String::new();
            input.read_line(&mut permit).unwrap();
            if permit.trim() != format!("admit {operation}") {
                lease.withdraw();
            }
            let result = create(&mut lease, |step, lease| {
                report(Reply::Step { step });
                if Some(step) == pause {
                    let mut resume = String::new();
                    input.read_line(&mut resume).unwrap();
                    assert_eq!(resume.trim(), "resume");
                }
                if Some(step) == stop {
                    lease.withdraw();
                }
                if Some(step) == expire {
                    lease.issued = Instant::now()
                        .checked_sub(Duration::from_secs(301))
                        .unwrap();
                }
                if Some(step) == fault {
                    return Err(Unconfirmed);
                }
                Ok(())
            });
            if repeat_same_lease {
                assert!(create(&mut lease, |_, _| Ok(())).is_err());
            }
            result.map(|fresh| fresh.binding.workspace)
        }
        Request::Verify { scope, pause } => verify_existing(scope, || {
            if pause {
                report(Reply::VerificationReady);
                let mut resume = String::new();
                input.read_line(&mut resume).unwrap();
                assert_eq!(resume.trim(), "resume");
            }
        }),
        Request::Materials {
            scope,
            writable,
            pause,
            create_sibling,
        } => with_materials(scope, writable, |owner| {
            assert_eq!(owner.writable(), writable);
            let expected = scope_root(&system_home()?, scope)
                .join("data")
                .join(WORKSPACE.to_str().unwrap());
            assert_eq!(owner.workspace(), expected.as_path());
            owner.recheck()?;
            if pause {
                report(Reply::MaterialsHeld);
                let mut resume = String::new();
                input.read_line(&mut resume).unwrap();
                assert_eq!(resume.trim(), "resume");
            }
            if create_sibling {
                assert!(writable);
                let mut creation =
                    MaterialsDirectoryCreation::observe(owner.configuration(), MATERIALS_CONTROL)?;
                let control = mkdir(owner.configuration(), MATERIALS_CONTROL)?;
                creation.confirm()?;
                owner.observe_materials_original(&control, false)?;
                control.sync_all()?;
                owner.configuration().sync_all()?;
                checked_close(control)?;
                creation.confirm()?;
            }
            owner.recheck()?;
            assert_eq!(
                ObjectWitness::original(owner.directory(), true)?,
                owner.binding().workspace
            );
            Ok(owner.binding().workspace.clone())
        }),
    };
    observation::at_end(observed, role);
    report(Reply::Result {
        verified: result.is_ok(),
        witness: result.ok(),
    });
}

// Read the actual issuing and spawned ELF identities independently of the
// admission fields. Both /proc handles must name the same original inode.
fn native_actor_evidence(pid: u32) -> (ImageIdentity, u32, u32, String) {
    let proc = PathBuf::from(format!("/proc/{pid}"));
    let metadata = std::fs::metadata(proc.join("exe")).unwrap();
    assert!(metadata.is_file());
    let status = std::fs::read_to_string(proc.join("status")).unwrap();
    let fields = |key: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(key))
            .unwrap()
            .split_whitespace()
            .map(|column| column.parse::<u32>().unwrap())
            .collect::<Vec<_>>()
    };
    // These private actors must keep the same real, effective, saved and
    // filesystem identities throughout admission, including the cold reader.
    let uids = fields("Uid:");
    let gids = fields("Gid:");
    assert_eq!(uids, [unsafe { libc::geteuid() }; 4]);
    assert_eq!(gids, [unsafe { libc::getegid() }; 4]);
    assert_ne!(uids[0], 0);
    let parents = fields("PPid:");
    let [parent] = parents.as_slice() else {
        panic!("one native parent required");
    };
    let parent = *parent;
    println!(
        "WORKSPACE_BIRTH_NATIVE_ACCOUNT {}",
        serde_json::json!({"pid": pid, "uids": uids, "gids": gids})
    );
    let stat = std::fs::read_to_string(proc.join("stat")).unwrap();
    let start = stat
        .rsplit_once(')')
        .unwrap()
        .1
        .split_whitespace()
        .nth(19)
        .unwrap()
        .to_owned();
    (
        ImageIdentity {
            device: metadata.dev(),
            inode: metadata.ino(),
        },
        uids[0],
        parent,
        start,
    )
}

fn issuer_image_digest() -> &'static str {
    static DIGEST: OnceLock<String> = OnceLock::new();
    DIGEST.get_or_init(|| {
        let mut file = File::open("/proc/self/exe").unwrap();
        let mut digest = Sha256::new();
        let mut block = [0; 64 * 1024];
        loop {
            let count = file.read(&mut block).unwrap();
            if count == 0 {
                break;
            }
            digest.update(&block[..count]);
        }
        format!("{:x}", digest.finalize())
    })
}

const CREATION_STEPS: &[Step] = &[
    Step::ParentsLocked,
    Step::ControlCreated,
    Step::ChainCreated,
    Step::TerminalCreated,
    Step::BeforeReservedChainWrite,
    Step::BeforeReservedChainSync,
    Step::ReservedChainSynced,
    Step::ReservedChain,
    Step::BeforeReservedTerminalWrite,
    Step::BeforeReservedTerminalSync,
    Step::ReservedTerminalSynced,
    Step::ReservedTerminal,
    Step::BeforeOriginWrite,
    Step::BeforeOriginSync,
    Step::OriginSynced,
    Step::OriginWritten,
    Step::Reserved,
    Step::BeforeWorkspaceMkdir,
    Step::WorkspaceCreated,
    Step::BeforeSettledChainWrite,
    Step::BeforeSettledChainSync,
    Step::ChainSettledSynced,
    Step::ChainSettled,
    Step::BeforeSettledTerminalWrite,
    Step::BeforeSettledTerminalSync,
    Step::TerminalSettledSynced,
    Step::TerminalSettled,
];

struct Actor {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    steps: Vec<Step>,
    expected_stop: Option<Step>,
    creating: bool,
}
impl Actor {
    fn start(request: impl FnOnce(u32) -> Request) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "applicant_enrollment_bootstrap::linux::anchor::workspace_birth::tests::controlled_actor",
                "--nocapture",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let request = request(child.id());
        let issuer = std::process::id();
        let (issuer_image, issuer_uid, _, issuer_start) = native_actor_evidence(issuer);
        let (actor_image, actor_uid, actor_parent, actor_start) = native_actor_evidence(child.id());
        assert_eq!(actor_parent, issuer);
        assert_ne!(child.id(), issuer);
        assert_eq!(actor_uid, issuer_uid);
        assert_eq!(issuer_uid, unsafe { libc::geteuid() });
        assert_eq!(actor_image, issuer_image);
        let (scope, operation) = match &request {
            Request::Create { admission, .. } => {
                assert_eq!(admission.issuer_pid, issuer);
                assert_eq!(admission.actor_pid, child.id());
                assert_eq!(admission.account_uid, issuer_uid);
                assert_eq!(admission.image, issuer_image);
                (admission.scope, Some(admission.operation_id))
            }
            Request::Verify { scope, .. } | Request::Materials { scope, .. } => (*scope, None),
        };
        println!(
            "WORKSPACE_BIRTH_NATIVE_ACTORS {}",
            serde_json::json!({
                "scope": scope, "operation": operation, "issuerPid": issuer,
                "actorPid": child.id(), "issuerStartTicks": issuer_start,
                "actorStartTicks": actor_start, "accountUid": issuer_uid,
                "image": issuer_image, "imageSha256": issuer_image_digest(),
                "actorImagePath": std::fs::read_link(format!("/proc/{}/exe", child.id())).unwrap(),
            })
        );
        let expected_stop = match &request {
            Request::Create {
                stop,
                fault,
                expire,
                ..
            } => (*stop).or(*fault).or(*expire),
            Request::Verify { .. } | Request::Materials { .. } => None,
        };
        let creating = matches!(&request, Request::Create { .. });
        let request = serde_json::to_string(&request).unwrap();
        println!("WORKSPACE_BIRTH_ADMISSION {}", request);
        writeln!(input, "{request}").unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
            steps: Vec::new(),
            expected_stop,
            creating,
        }
    }
    fn event(&mut self) -> Reply {
        loop {
            if self.output.buffer().is_empty() {
                let mut descriptor = libc::pollfd {
                    fd: self.output.get_ref().as_raw_fd(),
                    events: libc::POLLIN | libc::POLLHUP,
                    revents: 0,
                };
                assert!(
                    unsafe { libc::poll(&mut descriptor, 1, 10_000) } > 0,
                    "controlled actor response timed out"
                );
            }
            let mut line = String::new();
            assert_ne!(
                self.output.read_line(&mut line).unwrap(),
                0,
                "controlled actor closed without a result"
            );
            if let Some((_, record)) = line.trim().split_once("WORKSPACE_BIRTH ") {
                println!("WORKSPACE_BIRTH_ACTOR {} {}", self.child.id(), record);
                let reply: Reply = serde_json::from_str(record).unwrap();
                if let Reply::Step { step } = &reply {
                    assert_eq!(
                        CREATION_STEPS.get(self.steps.len()),
                        Some(step),
                        "unordered effect checkpoint"
                    );
                    self.steps.push(*step);
                }
                return reply;
            }
        }
    }
    fn paused(&mut self, step: Step) {
        loop {
            match self.event() {
                Reply::Step { step: actual } if actual == step => return,
                Reply::Step { .. } => {}
                other => panic!("expected actor paused: {other:?}"),
            }
        }
    }
    fn resume(&mut self) {
        writeln!(self.input, "resume").unwrap();
    }
    fn result(mut self) -> Option<ObjectWitness> {
        loop {
            match self.event() {
                Reply::Result { verified, witness } => {
                    assert_eq!(verified, witness.is_some());
                    if self.creating {
                        if let Some(stop) = self.expected_stop {
                            assert_eq!(self.steps.last(), Some(&stop));
                            assert!(!verified);
                        } else if verified {
                            assert_eq!(self.steps.as_slice(), CREATION_STEPS);
                        }
                    } else {
                        assert!(self.steps.is_empty());
                    }
                    println!(
                        "WORKSPACE_BIRTH_CHECKPOINTS {} {:?}",
                        self.child.id(),
                        self.steps
                    );
                    let deadline = Instant::now() + Duration::from_secs(5);
                    loop {
                        if let Some(status) = self.child.try_wait().unwrap() {
                            assert!(status.success());
                            println!(
                                "WORKSPACE_BIRTH_ACTOR_CLOSED {} {}",
                                self.child.id(),
                                status
                            );
                            break;
                        }
                        assert!(
                            Instant::now() < deadline,
                            "controlled actor did not close normally"
                        );
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    return witness;
                }
                Reply::Step { .. } => {}
                other => panic!("unexpected actor event {other:?}"),
            }
        }
    }
}

impl Drop for Actor {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// The test owner creates a disposable pair of unrelated private parents only.
/// No normal account or application directory is used. Retain every specimen.
struct Fixture {
    scope: Uuid,
    root: PathBuf,
    config: ObjectWitness,
    data: ObjectWitness,
    owner: Parents,
}
impl Fixture {
    fn new() -> Self {
        let scope = Uuid::new_v4();
        let home = system_home().expect("actual nonroot disposable account");
        let root = scope_root(&home, scope);
        let parents = prepare_scope(scope)
            .expect("authentic native original witnesses, no emulated fallback");
        let config = parents.config.original.clone();
        let data = parents.data.original.clone();
        println!("WORKSPACE_BIRTH_FIXTURE {}", root.display());
        let fixture = Self {
            scope,
            root,
            config,
            data,
            owner: parents,
        };
        println!("WORKSPACE_BIRTH_INITIAL {}", fixture.scope);
        let initial = fixture.snapshot();
        assert_eq!(
            initial.iter().map(|row| row.0.clone()).collect::<Vec<_>>(),
            [
                fixture.root.clone(),
                fixture.root.join("configuration"),
                fixture.root.join("data"),
            ]
        );
        assert!(
            initial
                .iter()
                .all(|row| row.3 & 0o7777 == 0o700 && row.4.is_empty())
        );
        fixture
    }
    fn admission(
        &self,
        pid: u32,
        operation_id: Uuid,
        confirmed: bool,
        excluded: bool,
    ) -> Admission {
        self.owner
            .current()
            .expect("fixture owner still holds the original parents");
        Admission {
            scope: self.scope,
            issuer_pid: std::process::id(),
            actor_pid: pid,
            account_uid: unsafe { libc::geteuid() },
            operation_id,
            config_parent: self.config.clone(),
            data_parent: self.data.clone(),
            image: ImageIdentity::current().unwrap(),
            confirmation: confirmed,
            writer_boundary: if excluded {
                WriterBoundary::ControlledCooperators
            } else {
                WriterBoundary::Unexcluded
            },
        }
    }
    fn creator(
        &self,
        confirmed: bool,
        excluded: bool,
        stop: Option<Step>,
        pause: Option<Step>,
        fault: Option<Step>,
    ) -> Actor {
        self.creator_for(Uuid::new_v4(), confirmed, excluded, stop, pause, fault)
    }
    fn creator_for(
        &self,
        operation: Uuid,
        confirmed: bool,
        excluded: bool,
        stop: Option<Step>,
        pause: Option<Step>,
        fault: Option<Step>,
    ) -> Actor {
        println!("WORKSPACE_BIRTH_BEFORE_HANDOFF {} {operation}", self.scope);
        // Keep the negative symlink leaf observable without following it.
        self.snapshot_with_links(self.workspace().is_symlink());
        let actor = Actor::start(|pid| Request::Create {
            admission: self.admission(pid, operation, confirmed, excluded),
            stop,
            pause,
            fault,
            expire: None,
            repeat_same_lease: false,
        });
        self.confirm_actor(actor, operation)
    }
    fn confirm_actor(&self, mut actor: Actor, operation: Uuid) -> Actor {
        match actor.event() {
            Reply::AdmissionReady { operation: actual } => assert_eq!(actual, operation),
            other => panic!("missing native admission readiness: {other:?}"),
        }
        if self.owner.current().is_ok() {
            writeln!(actor.input, "admit {operation}").unwrap();
        } else {
            writeln!(actor.input, "withdraw").unwrap();
        }
        actor
    }
    fn verify(&self) -> Option<ObjectWitness> {
        self.verify_with_inventory(false)
    }
    fn verify_with_inventory(&self, allow_links: bool) -> Option<ObjectWitness> {
        println!("WORKSPACE_BIRTH_COLD_BEFORE {}", self.scope);
        let before = self.snapshot_with_links(allow_links);
        let result = Actor::start(|_| Request::Verify {
            scope: self.scope,
            pause: false,
        })
        .result();
        println!(
            "WORKSPACE_BIRTH_COLD_AFTER {} {}",
            self.scope,
            result.is_some()
        );
        assert_eq!(
            self.snapshot_with_links(allow_links),
            before,
            "cold verifier changed physical inventory"
        );
        result
    }
    fn control(&self) -> PathBuf {
        self.root
            .join("configuration")
            .join(CONTROL.to_str().unwrap())
    }
    fn workspace(&self) -> PathBuf {
        self.root.join("data").join(WORKSPACE.to_str().unwrap())
    }
    fn assert_residue(&self, step: Step, operation: Uuid) {
        use Step::*;
        let (control, chain_count, terminal_count, origin, workspace) = match step {
            ParentsLocked => (false, None, None, None, false),
            ControlCreated => (true, None, None, None, false),
            ChainCreated => (true, Some(0), None, None, false),
            TerminalCreated | BeforeReservedChainWrite => (true, Some(0), Some(0), None, false),
            BeforeReservedChainSync
            | ReservedChainSynced
            | ReservedChain
            | BeforeReservedTerminalWrite => (true, Some(1), Some(0), None, false),
            BeforeReservedTerminalSync | ReservedTerminalSynced | ReservedTerminal => {
                (true, Some(1), Some(1), None, false)
            }
            BeforeOriginWrite => (true, Some(1), Some(1), Some((PENDING, false)), false),
            BeforeOriginSync | OriginSynced | OriginWritten => {
                (true, Some(1), Some(1), Some((PENDING, true)), false)
            }
            Reserved | BeforeWorkspaceMkdir => {
                (true, Some(1), Some(1), Some((ORIGIN, true)), false)
            }
            WorkspaceCreated | BeforeSettledChainWrite => {
                (true, Some(1), Some(1), Some((ORIGIN, true)), true)
            }
            BeforeSettledChainSync
            | ChainSettledSynced
            | ChainSettled
            | BeforeSettledTerminalWrite => (true, Some(2), Some(1), Some((ORIGIN, true)), true),
            BeforeSettledTerminalSync | TerminalSettledSynced | TerminalSettled => {
                (true, Some(2), Some(2), Some((ORIGIN, true)), true)
            }
        };
        self.owner.current().unwrap();
        let paths = self.snapshot();
        let mut expected = vec![
            self.root.clone(),
            self.root.join("configuration"),
            self.root.join("data"),
        ];
        if control {
            expected.push(self.control());
        }
        for (leaf, present) in [
            (CHAIN, chain_count.is_some()),
            (TERMINAL, terminal_count.is_some()),
        ] {
            if present {
                expected.push(self.control().join(leaf.to_str().unwrap()));
            }
        }
        if let Some((leaf, _)) = origin {
            expected.push(self.control().join(leaf.to_str().unwrap()));
        }
        if workspace {
            expected.push(self.workspace());
        }
        expected.sort();
        assert_eq!(
            paths.iter().map(|row| row.0.clone()).collect::<Vec<_>>(),
            expected,
            "unexpected object after {step:?}"
        );
        for (path, _, _, mode, _) in &paths {
            let directory = path == &self.root
                || path == &self.root.join("configuration")
                || path == &self.root.join("data")
                || path == &self.control()
                || path == &self.workspace();
            assert_eq!(mode & 0o7777, if directory { 0o700 } else { 0o600 });
        }
        let bytes =
            |leaf: &CStr| std::fs::read(self.control().join(leaf.to_str().unwrap())).unwrap();
        if chain_count == Some(0) {
            assert!(bytes(CHAIN).is_empty());
        }
        if terminal_count == Some(0) {
            assert!(bytes(TERMINAL).is_empty());
        }
        if let (Some(chain_count), Some(terminal_count)) = (chain_count, terminal_count) {
            let witness = |leaf: &CStr| {
                ObjectWitness::original(
                    &File::open(self.control().join(leaf.to_str().unwrap())).unwrap(),
                    false,
                )
                .unwrap()
            };
            let control_witness =
                ObjectWitness::original(&File::open(self.control()).unwrap(), true).unwrap();
            let chain_witness = witness(CHAIN);
            let terminal_witness = witness(TERMINAL);
            let workspace_path = self.workspace();
            let publication = Publication::reserve(
                &Originals {
                    account_uid: unsafe { libc::geteuid() },
                    config: &self.config,
                    control: &control_witness,
                    data: &self.data,
                    path: workspace_path.to_str().unwrap(),
                    chain: &chain_witness,
                    terminal: &terminal_witness,
                },
                operation,
            )
            .unwrap();
            let mut expected_chain = if chain_count > 0 {
                publication.chain.clone()
            } else {
                Vec::new()
            };
            let mut expected_terminal = if terminal_count > 0 {
                publication.terminal.clone()
            } else {
                Vec::new()
            };
            if let Some((leaf, complete)) = origin {
                let actual = bytes(leaf);
                assert_eq!(
                    actual,
                    if complete {
                        publication.origin.bytes().unwrap()
                    } else {
                        Vec::new()
                    }
                );
                if chain_count == 2 || terminal_count == 2 {
                    let workspace_witness =
                        ObjectWitness::original(&File::open(&workspace_path).unwrap(), true)
                            .unwrap();
                    let (chain, terminal) = publication
                        .settlement(&workspace_witness, &witness(leaf))
                        .unwrap();
                    if chain_count == 2 {
                        expected_chain.extend(chain);
                    }
                    if terminal_count == 2 {
                        expected_terminal.extend(terminal);
                    }
                }
            }
            for (leaf, count, expected_bytes) in [
                (CHAIN, chain_count, expected_chain),
                (TERMINAL, terminal_count, expected_terminal),
            ] {
                let actual = bytes(leaf);
                assert_eq!(actual, expected_bytes, "wrong frame bytes after {step:?}");
                // Independently decode the observable framed length and phase
                // sequence rather than relying only on the writer's serializer.
                let mut remainder = actual.as_slice();
                let mut frames = Vec::new();
                for ordinal in 0..count {
                    assert!(remainder.len() >= 10 && remainder[8] == b'\n');
                    assert!(
                        remainder[..8]
                            .iter()
                            .all(|b| b.is_ascii_digit() || matches!(*b, b'a'..=b'f'))
                    );
                    let length =
                        usize::from_str_radix(std::str::from_utf8(&remainder[..8]).unwrap(), 16)
                            .unwrap();
                    assert!(
                        (1..=8192).contains(&length) && remainder.get(9 + length) == Some(&b'\n')
                    );
                    let frame: serde_json::Value =
                        serde_json::from_slice(&remainder[9..9 + length]).unwrap();
                    let phase = if ordinal == 0 {
                        "birth_reserved"
                    } else {
                        "birth_settled"
                    };
                    assert_eq!(frame["phase"], phase);
                    assert_eq!(frame["ordinal"].as_u64(), Some(ordinal as u64));
                    assert_eq!(frame["operationId"], operation.to_string());
                    frames.push((ordinal, length, phase));
                    remainder = &remainder[10 + length..];
                }
                assert!(remainder.is_empty());
                println!(
                    "WORKSPACE_BIRTH_RESIDUE_FRAMES {} {:?} {} {} {:?}",
                    self.scope,
                    step,
                    leaf.to_str().unwrap(),
                    actual.len(),
                    frames
                );
            }
        }
    }
    fn snapshot(&self) -> Vec<(PathBuf, u64, u64, u32, Vec<u8>)> {
        self.snapshot_with_links(false)
    }
    fn snapshot_with_links(&self, allow_links: bool) -> Vec<(PathBuf, u64, u64, u32, Vec<u8>)> {
        fn scan(path: &Path, allow_links: bool, out: &mut Vec<(PathBuf, u64, u64, u32, Vec<u8>)>) {
            let meta = std::fs::symlink_metadata(path).unwrap();
            assert!(allow_links || !meta.file_type().is_symlink());
            let bytes = if meta.file_type().is_symlink() {
                std::fs::read_link(path)
                    .unwrap()
                    .as_os_str()
                    .as_bytes()
                    .to_vec()
            } else if meta.is_file() {
                std::fs::read(path).unwrap()
            } else {
                assert!(meta.is_dir());
                Vec::new()
            };
            out.push((path.to_owned(), meta.dev(), meta.ino(), meta.mode(), bytes));
            if meta.is_dir() {
                let mut children = std::fs::read_dir(path)
                    .unwrap()
                    .map(|x| x.unwrap().path())
                    .collect::<Vec<_>>();
                children.sort();
                for child in children {
                    scan(&child, allow_links, out);
                }
            }
        }
        let mut out = Vec::new();
        scan(&self.root, allow_links, &mut out);
        let identities = out
            .iter()
            .map(|(path, device, inode, mode, contents)| {
                (
                    path.strip_prefix(&self.root).unwrap(),
                    device,
                    inode,
                    mode,
                    contents.len(),
                    format!("{:x}", Sha256::digest(contents)),
                )
            })
            .collect::<Vec<_>>();
        println!(
            "WORKSPACE_BIRTH_INVENTORY {} {}",
            self.scope,
            serde_json::to_string(&identities).unwrap()
        );
        out
    }
}

#[test]
#[ignore = "requires independent controlled nonroot fixture admission and native handle filesystem"]
fn prospective_birth_and_cold_verification() {
    let fixture = Fixture::new();
    let operation = Uuid::new_v4();
    let born = fixture
        .creator_for(operation, true, true, None, None, None)
        .result()
        .expect("one prospective creation");
    fixture.assert_residue(Step::TerminalSettled, operation);
    let before = fixture.snapshot();
    assert_eq!(fixture.verify(), Some(born.clone()));
    assert_eq!(fixture.snapshot(), before, "cold read changed an original");
    assert_eq!(std::fs::read_dir(fixture.workspace()).unwrap().count(), 0);
    assert!(
        fixture
            .creator(true, true, None, None, None)
            .result()
            .is_none()
    );
    assert_eq!(fixture.snapshot(), before);
    // Cold verification attests original identity, not indefinite emptiness.
    let mut later = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(fixture.workspace().join("controlled-later-file"))
        .unwrap();
    later.write_all(b"synthetic later content").unwrap();
    later.sync_all().unwrap();
    drop(later);
    let later = fixture.snapshot();
    assert_eq!(fixture.verify(), Some(born));
    assert_eq!(fixture.snapshot(), later);
}

#[test]
#[ignore = "requires independent controlled nonroot fixture admission and native handle filesystem"]
fn refused_and_competing_creators_preserve_originals() {
    for (confirmation, exclusion) in [(false, true), (true, false)] {
        let fixture = Fixture::new();
        let before = fixture.snapshot();
        assert!(
            fixture
                .creator(confirmation, exclusion, None, None, None)
                .result()
                .is_none()
        );
        assert_eq!(fixture.snapshot(), before);
        assert!(fixture.verify().is_none());
    }
    for reverse in [false, true] {
        let fixture = Fixture::new();
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let (first_id, second_id) = if reverse { (b, a) } else { (a, b) };
        println!("WORKSPACE_BIRTH_ACTOR_ORDER {a} {b} reverse={reverse}");
        let mut first =
            fixture.creator_for(first_id, true, true, None, Some(Step::ParentsLocked), None);
        first.paused(Step::ParentsLocked);
        fixture.assert_residue(Step::ParentsLocked, first_id);
        let before = fixture.snapshot();
        assert!(
            fixture
                .creator_for(second_id, true, true, None, None, None)
                .result()
                .is_none()
        );
        assert_eq!(fixture.snapshot(), before);
        first.resume();
        let born = first.result().unwrap();
        fixture.assert_residue(Step::TerminalSettled, first_id);
        let after = fixture.snapshot();
        assert!(
            fixture
                .creator(true, true, None, None, None)
                .result()
                .is_none()
        );
        assert_eq!(fixture.verify(), Some(born));
        assert_eq!(fixture.snapshot(), after);
    }
}

#[test]
#[ignore = "requires independent controlled nonroot fixture admission and native handle filesystem"]
fn interrupted_birth_and_same_object_prefix_are_not_completed() {
    for stop in [
        Step::ParentsLocked,
        Step::ControlCreated,
        Step::ChainCreated,
        Step::TerminalCreated,
        Step::Reserved,
        Step::BeforeWorkspaceMkdir,
        Step::WorkspaceCreated,
        Step::ChainSettled,
        Step::TerminalSettled,
    ] {
        let fixture = Fixture::new();
        let operation = Uuid::new_v4();
        assert!(
            fixture
                .creator_for(operation, true, true, Some(stop), None, None)
                .result()
                .is_none()
        );
        fixture.assert_residue(stop, operation);
        let before = fixture.snapshot();
        assert_eq!(fixture.verify().is_some(), stop == Step::TerminalSettled);
        assert_eq!(fixture.snapshot(), before);
    }
    for leaf in [CHAIN, TERMINAL] {
        let fixture = Fixture::new();
        let operation = Uuid::new_v4();
        fixture
            .creator_for(operation, true, true, None, None, None)
            .result()
            .unwrap();
        fixture.assert_residue(Step::TerminalSettled, operation);
        let path = fixture.control().join(leaf.to_str().unwrap());
        let before = std::fs::read(&path).unwrap();
        let frame =
            9 + usize::from_str_radix(std::str::from_utf8(&before[..8]).unwrap(), 16).unwrap() + 1;
        let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        let witness = ObjectWitness::original(&file, false).unwrap();
        file.set_len(frame as u64).unwrap();
        file.sync_all().unwrap();
        assert_eq!(ObjectWitness::original(&file, false).unwrap(), witness);
        println!(
            "WORKSPACE_BIRTH_SETTLED_PREFIX {} {} {} {}",
            leaf.to_str().unwrap(),
            serde_json::to_string(&witness).unwrap(),
            serde_json::to_string(&before).unwrap(),
            serde_json::to_string(&before[..frame]).unwrap()
        );
        drop(file);
        let retained = fixture.snapshot();
        assert!(fixture.verify().is_none());
        assert_eq!(fixture.snapshot(), retained);
    }
}

#[test]
#[ignore = "requires independent controlled nonroot fixture admission and native handle filesystem"]
fn earlier_workspace_and_exclusive_race_refuse() {
    let fixture = Fixture::new();
    // Real existing GoalStore first creator, not an imitation or application launch.
    let store = crate::goal_store::GoalStore::new(fixture.workspace());
    drop(
        store
            .connection()
            .expect("ordinary native GoalStore creates goals store"),
    );
    let before = fixture.snapshot();
    assert!(
        fixture
            .creator(true, true, None, None, None)
            .result()
            .is_none()
    );
    assert!(fixture.verify().is_none());
    assert_eq!(fixture.snapshot(), before);
    assert!(!fixture.control().exists());

    let race = Fixture::new();
    let operation = Uuid::new_v4();
    let mut creator = race.creator_for(
        operation,
        true,
        true,
        None,
        Some(Step::BeforeWorkspaceMkdir),
        None,
    );
    creator.paused(Step::BeforeWorkspaceMkdir);
    race.assert_residue(Step::BeforeWorkspaceMkdir, operation);
    let data = File::open(race.root.join("data")).unwrap();
    let winner = mkdir(&data, WORKSPACE).unwrap();
    winner.sync_all().unwrap();
    data.sync_all().unwrap();
    let original = ObjectWitness::original(&winner, true).unwrap();
    let before = race.snapshot();
    creator.resume();
    assert!(creator.result().is_none());
    assert_eq!(
        ObjectWitness::original(&File::open(race.workspace()).unwrap(), true).unwrap(),
        original
    );
    assert!(race.verify().is_none());
    assert_eq!(race.snapshot(), before);
}

#[test]
#[ignore = "requires independent controlled nonroot fixture admission and native handle filesystem"]
fn original_publication_and_pending_path_substitution() {
    use std::os::unix::fs::OpenOptionsExt;
    let replaced = Fixture::new();
    let born = replaced
        .creator(true, true, None, None, None)
        .result()
        .unwrap();
    let path = replaced.control().join(ORIGIN.to_str().unwrap());
    let original = ObjectWitness::original(&File::open(&path).unwrap(), false).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    std::fs::rename(&path, replaced.root.join("retained-original-origin")).unwrap();
    let mut foreign = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .unwrap();
    foreign.write_all(&bytes).unwrap();
    foreign.sync_all().unwrap();
    assert_ne!(ObjectWitness::original(&foreign, false).unwrap(), original);
    drop(foreign);
    let snapshot = replaced.snapshot();
    assert!(replaced.verify().is_none());
    assert_eq!(replaced.snapshot(), snapshot);
    std::fs::rename(&path, replaced.root.join("rejected-identical-origin-copy")).unwrap();
    std::fs::rename(replaced.root.join("retained-original-origin"), &path).unwrap();
    assert_eq!(
        ObjectWitness::original(&File::open(&path).unwrap(), false).unwrap(),
        original
    );
    let restored = replaced.snapshot();
    assert_eq!(replaced.verify(), Some(born));
    assert_eq!(replaced.snapshot(), restored);

    for name in [
        "configuration",
        "data",
        "control",
        "origin",
        "chain",
        "terminal",
        "workspace",
    ] {
        let fixture = Fixture::new();
        let born = fixture
            .creator(true, true, None, None, None)
            .result()
            .unwrap();
        let mut reader = Actor::start(|_| Request::Verify {
            scope: fixture.scope,
            pause: true,
        });
        assert!(matches!(reader.event(), Reply::VerificationReady));
        let selected = match name {
            "configuration" => fixture.root.join("configuration"),
            "data" => fixture.root.join("data"),
            "control" => fixture.control(),
            "origin" => fixture.control().join(ORIGIN.to_str().unwrap()),
            "chain" => fixture.control().join(CHAIN.to_str().unwrap()),
            "terminal" => fixture.control().join(TERMINAL.to_str().unwrap()),
            "workspace" => fixture.workspace(),
            _ => unreachable!(),
        };
        let moved = fixture.root.join("temporarily-moved-original");
        let before = fixture.snapshot();
        let directory = selected.is_dir();
        let original_file = File::open(&selected).unwrap();
        let original = ObjectWitness::original(&original_file, directory).unwrap();
        let old_bytes = if directory {
            Vec::new()
        } else {
            std::fs::read(&selected).unwrap()
        };
        std::fs::rename(&selected, &moved).unwrap();
        if directory {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new()
                .mode(0o700)
                .create(&selected)
                .unwrap();
        } else {
            let mut substitute = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&selected)
                .unwrap();
            substitute.write_all(&old_bytes).unwrap();
            substitute.sync_all().unwrap();
        }
        let foreign = ObjectWitness::original(&File::open(&selected).unwrap(), directory).unwrap();
        assert_ne!(original, foreign);
        println!(
            "WORKSPACE_BIRTH_SUBSTITUTION {name} {:?} {:?}",
            original, foreign
        );
        if directory {
            std::fs::remove_dir(&selected).unwrap();
        } else {
            std::fs::remove_file(&selected).unwrap();
        }
        std::fs::rename(&moved, &selected).unwrap();
        assert_eq!(
            ObjectWitness::original(&File::open(&selected).unwrap(), directory).unwrap(),
            original
        );
        checked_close(original_file).unwrap();
        reader.resume();
        assert!(
            reader.result().is_none(),
            "{name} observed path loss must be sticky"
        );
        assert_eq!(fixture.snapshot(), before);
        // A newly acquired read, never the retired pending one, may see the restored originals.
        assert_eq!(fixture.verify(), Some(born));
        assert_eq!(fixture.snapshot(), before);
    }
}

#[test]
#[ignore = "requires independent controlled nonroot fixture admission and native handle filesystem"]
fn controlled_sync_and_close_uncertainty_never_continue() {
    // Fault hooks simulate uncertainty after the named real sync or checked close,
    // rather than falsely reporting a kernel error or bypassing the syscall.
    for step in [
        Step::BeforeReservedChainWrite,
        Step::BeforeReservedChainSync,
        Step::ReservedChainSynced,
        Step::ReservedChain,
        Step::BeforeReservedTerminalWrite,
        Step::BeforeReservedTerminalSync,
        Step::ReservedTerminalSynced,
        Step::ReservedTerminal,
        Step::BeforeOriginWrite,
        Step::BeforeOriginSync,
        Step::OriginSynced,
        Step::OriginWritten,
        Step::BeforeSettledChainWrite,
        Step::BeforeSettledChainSync,
        Step::ChainSettledSynced,
        Step::ChainSettled,
        Step::BeforeSettledTerminalWrite,
        Step::TerminalSettledSynced,
        Step::TerminalSettled,
    ] {
        let fixture = Fixture::new();
        let operation = Uuid::new_v4();
        assert!(
            fixture
                .creator_for(operation, true, true, None, None, Some(step))
                .result()
                .is_none()
        );
        fixture.assert_residue(step, operation);
        let before = fixture.snapshot();
        assert_eq!(
            fixture.verify().is_some(),
            matches!(step, Step::TerminalSettledSynced | Step::TerminalSettled)
        );
        assert_eq!(fixture.snapshot(), before);
        assert!(
            fixture
                .creator(true, true, None, None, None)
                .result()
                .is_none()
        );
        assert_eq!(fixture.snapshot(), before);
    }
}

#[test]
#[ignore = "requires independent controlled nonroot fixture admission and native handle filesystem"]
fn expired_or_withdrawn_lease_cannot_be_reused() {
    let cancelled = Fixture::new();
    let before = cancelled.snapshot();
    let operation = Uuid::new_v4();
    let mut actor = Actor::start(|pid| Request::Create {
        admission: cancelled.admission(pid, operation, true, true),
        stop: None,
        pause: None,
        fault: None,
        expire: None,
        repeat_same_lease: true,
    });
    assert!(matches!(
        actor.event(),
        Reply::AdmissionReady { operation: actual } if actual == operation
    ));
    assert_eq!(cancelled.snapshot(), before);
    writeln!(actor.input, "withdraw").unwrap();
    assert!(actor.result().is_none());
    cancelled.assert_residue(Step::ParentsLocked, operation);
    assert_eq!(cancelled.snapshot(), before);
    assert!(cancelled.verify().is_none());
    for expiry in [true, false] {
        let fixture = Fixture::new();
        let before = fixture.snapshot();
        let operation = Uuid::new_v4();
        let actor = Actor::start(|pid| Request::Create {
            admission: fixture.admission(pid, operation, true, true),
            stop: if expiry {
                None
            } else {
                Some(Step::ParentsLocked)
            },
            pause: None,
            fault: None,
            expire: if expiry {
                Some(Step::ParentsLocked)
            } else {
                None
            },
            repeat_same_lease: true,
        });
        // Expiry is a controlled monotonic-clock offset, not a claimed five-minute wait.
        assert!(fixture.confirm_actor(actor, operation).result().is_none());
        assert_eq!(fixture.snapshot(), before);
        assert!(fixture.verify().is_none());
    }
}

#[test]
#[ignore = "requires independent controlled nonroot fixture admission and native handle filesystem"]
fn damaged_publications_and_reserved_prefix_stay_unconfirmed() {
    for leaf in [CHAIN, TERMINAL] {
        let fixture = Fixture::new();
        let operation = Uuid::new_v4();
        assert!(
            fixture
                .creator_for(operation, true, true, Some(Step::Reserved), None, None)
                .result()
                .is_none()
        );
        fixture.assert_residue(Step::Reserved, operation);
        let path = fixture.control().join(leaf.to_str().unwrap());
        let before = std::fs::read(&path).unwrap();
        let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        let witness = ObjectWitness::original(&file, false).unwrap();
        file.set_len(0).unwrap();
        file.sync_all().unwrap();
        assert_eq!(ObjectWitness::original(&file, false).unwrap(), witness);
        drop(file);
        println!(
            "WORKSPACE_BIRTH_PREFIX {} {} {}",
            leaf.to_str().unwrap(),
            serde_json::to_string(&witness).unwrap(),
            serde_json::to_string(&before).unwrap()
        );
        let after = fixture.snapshot();
        assert!(fixture.verify().is_none());
        assert_eq!(fixture.snapshot(), after);
    }
    for damage in [
        "version",
        "duplicate",
        "extra",
        "framing",
        "oversized",
        "missing",
        "terminal",
    ] {
        let fixture = Fixture::new();
        fixture
            .creator(true, true, None, None, None)
            .result()
            .unwrap();
        let leaf = match damage {
            "framing" | "oversized" => CHAIN,
            "terminal" => TERMINAL,
            _ => ORIGIN,
        };
        let path = fixture.control().join(leaf.to_str().unwrap());
        let original = std::fs::read(&path).unwrap();
        if damage == "missing" {
            std::fs::rename(&path, fixture.root.join("missing-original")).unwrap();
        } else {
            let mut altered = original.clone();
            match damage {
                "version" | "duplicate" | "extra" => {
                    let text = String::from_utf8(original.clone()).unwrap();
                    let replacement = match damage {
                        "version" => "\"version\":2",
                        "duplicate" => "\"version\":1,\"version\":1",
                        _ => "\"version\":1,\"extra\":true",
                    };
                    altered = text.replacen("\"version\":1", replacement, 1).into_bytes();
                }
                "framing" => altered[8] = b'\r',
                "oversized" => altered.resize(MAX_LOG + 1, 0),
                "terminal" => {
                    let marker = b"\"chainDigest\":\"";
                    let start = altered
                        .windows(marker.len())
                        .rposition(|part| part == marker)
                        .unwrap()
                        + marker.len();
                    altered[start] = if altered[start] == b'0' { b'1' } else { b'0' };
                }
                _ => unreachable!(),
            }
            let mut file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
            let witness = ObjectWitness::original(&file, false).unwrap();
            file.set_len(0).unwrap();
            file.write_all(&altered).unwrap();
            file.sync_all().unwrap();
            assert_eq!(ObjectWitness::original(&file, false).unwrap(), witness);
            drop(file);
        }
        let retained = fixture.snapshot();
        assert!(fixture.verify().is_none(), "{damage}");
        assert_eq!(fixture.snapshot(), retained);
    }
}

#[test]
#[ignore = "requires independent controlled nonroot fixture admission and native handle filesystem"]
fn unsafe_leaf_and_permissions_never_become_authority() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let fixture = Fixture::new();
    let destination = fixture.workspace();
    let target = fixture.root.join("configuration");
    symlink(&target, &destination).unwrap();
    assert!(
        fixture
            .creator(true, true, None, None, None)
            .result()
            .is_none()
    );
    assert!(fixture.verify_with_inventory(true).is_none());
    assert_eq!(std::fs::read_link(&destination).unwrap(), target);
    assert!(!fixture.control().exists());
    assert_eq!(std::fs::read_dir(target).unwrap().count(), 0);

    let fixture = Fixture::new();
    fixture
        .creator(true, true, None, None, None)
        .result()
        .unwrap();
    let origin = fixture.control().join(ORIGIN.to_str().unwrap());
    std::fs::set_permissions(&origin, std::fs::Permissions::from_mode(0o644)).unwrap();
    let retained = fixture.snapshot();
    assert!(fixture.verify().is_none());
    assert_eq!(fixture.snapshot(), retained);
}

#[test]
#[ignore = "requires independent controlled nonroot fixture admission and native handle filesystem"]
fn materials_callback_requires_complete_birth_and_unchanged_control_inventory() {
    for stop in [None, Some(Step::Reserved), Some(Step::ChainSettled)] {
        let fixture = Fixture::new();
        if let Some(step) = stop {
            assert!(
                fixture
                    .creator(true, true, Some(step), None, None)
                    .result()
                    .is_none()
            );
        }
        let before = fixture.snapshot();
        for writable in [false, true] {
            // If the callback is entered despite the missing settlement the
            // unexpected MaterialsHeld event makes the assertion below fail.
            assert!(
                Actor::start(|_| Request::Materials {
                    scope: fixture.scope,
                    writable,
                    pause: true,
                    create_sibling: false,
                })
                .result()
                .is_none()
            );
        }
        assert_eq!(fixture.snapshot(), before);
    }

    let fixture = Fixture::new();
    let born = fixture
        .creator(true, true, None, None, None)
        .result()
        .unwrap();
    assert_eq!(
        Actor::start(|_| Request::Materials {
            scope: fixture.scope,
            writable: true,
            pause: false,
            create_sibling: true,
        })
        .result(),
        Some(born.clone())
    );
    let configuration = File::open(fixture.root.join("configuration")).unwrap();
    exact_names(&configuration, &[CONTROL, c"saved-cv-materials"]).unwrap();
    let control = File::open(fixture.control()).unwrap();
    exact_names(&control, &[CHAIN, TERMINAL, ORIGIN]).unwrap();
    assert_eq!(fixture.verify(), Some(born.clone()));
    assert_eq!(
        Actor::start(|_| Request::Materials {
            scope: fixture.scope,
            writable: false,
            pause: false,
            create_sibling: false,
        })
        .result(),
        Some(born)
    );

    checked_close(mkdir(&control, c"saved-cv-materials").unwrap()).unwrap();
    let before = fixture.snapshot();
    assert!(fixture.verify().is_none());
    assert!(
        Actor::start(|_| Request::Materials {
            scope: fixture.scope,
            writable: true,
            pause: true,
            create_sibling: false,
        })
        .result()
        .is_none()
    );
    assert_eq!(fixture.snapshot(), before);
}

#[test]
#[ignore = "requires independent controlled nonroot fixture admission and native handle filesystem"]
fn materials_callback_holds_both_parents_and_refuses_observed_loss() {
    let fixture = Fixture::new();
    let born = fixture
        .creator(true, true, None, None, None)
        .result()
        .unwrap();
    let actor = |writable, pause| {
        Actor::start(|_| Request::Materials {
            scope: fixture.scope,
            writable,
            pause,
            create_sibling: false,
        })
    };
    let mut reader = actor(false, true);
    assert!(matches!(reader.event(), Reply::MaterialsHeld));
    assert!(lock_parent(&fixture.owner.config, true).is_err());
    assert!(lock_parent(&fixture.owner.data, true).is_err());
    assert_eq!(actor(false, false).result(), Some(born.clone()));
    assert!(actor(true, false).result().is_none());
    reader.resume();
    assert_eq!(reader.result(), Some(born.clone()));

    let mut writer = actor(true, true);
    assert!(matches!(writer.event(), Reply::MaterialsHeld));
    assert!(lock_parent(&fixture.owner.config, false).is_err());
    assert!(lock_parent(&fixture.owner.data, false).is_err());
    assert!(actor(false, false).result().is_none());
    assert!(actor(true, false).result().is_none());
    let before = fixture.snapshot();
    let moved = fixture.root.join("temporarily-moved-original");
    std::fs::rename(fixture.workspace(), &moved).unwrap();
    std::fs::rename(&moved, fixture.workspace()).unwrap();
    writer.resume();
    assert!(writer.result().is_none());
    assert_eq!(fixture.snapshot(), before);
    let mut reader = actor(false, true);
    assert!(matches!(reader.event(), Reply::MaterialsHeld));
    let unexpected = fixture.control().join("temporarily-unexpected-entry");
    let control = File::open(fixture.control()).unwrap();
    checked_close(mkdir(&control, c"temporarily-unexpected-entry").unwrap()).unwrap();
    std::fs::remove_dir(unexpected).unwrap();
    reader.resume();
    assert!(reader.result().is_none());
    assert_eq!(fixture.snapshot(), before);
    // The failed held operation never regains authority. An independent cold
    // invocation can still establish the restored and unchanged original.
    assert_eq!(actor(false, false).result(), Some(born));
}

#[test]
#[ignore = "controlled creator subprocess only"]
fn materials_creator_actor() {
    let scope =
        Uuid::parse_str(&std::env::var("KAREERO_MATERIALS_CREATOR_TEST_SCOPE").unwrap()).unwrap();
    let mode = std::env::var("KAREERO_MATERIALS_CREATOR_TEST_MODE").unwrap();
    let role = format!("fresh/{mode}");
    observation::at_start(scope, &role);
    let writable = mode != "reader";
    let fresh = create_for_materials(scope).unwrap();
    let verified = with_materials(scope, writable, |owner| {
        match mode.as_str() {
            "lost_database" | "lost_sidecar" | "unrelated_file" => {
                let name = match mode.as_str() {
                    "lost_database" => MATERIALS_DATABASE,
                    "lost_sidecar" => c"campaign-reviewed-materials.sqlite3-wal",
                    _ => c"unrelated-store.sqlite3",
                };
                checked_close(open_child(owner.directory(), name, NEW_FILE)?)?;
                if unsafe { libc::unlinkat(owner.directory().as_raw_fd(), name.as_ptr(), 0) } != 0 {
                    return Err(Unconfirmed);
                }
            }
            "lost_control" => {
                checked_close(mkdir(owner.configuration(), MATERIALS_CONTROL)?)?;
                if unsafe {
                    libc::unlinkat(
                        owner.configuration().as_raw_fd(),
                        MATERIALS_CONTROL.as_ptr(),
                        libc::AT_REMOVEDIR,
                    )
                } != 0
                {
                    return Err(Unconfirmed);
                }
            }
            "writer" | "reader" => {}
            _ => panic!("unknown controlled case"),
        }
        fresh.verify(owner)
    })
    .is_ok();
    assert_eq!(
        verified,
        matches!(mode.as_str(), "writer" | "unrelated_file")
    );
    // The consumed native fixture lease never yields a second capability.
    assert!(create_for_materials(scope).is_err());
    observation::at_end(scope, &role);
    println!("MATERIALS_CREATOR_TEST_COMPLETE");
}

#[test]
#[ignore = "requires independent controlled nonroot fixture admission and native handle filesystem"]
fn fresh_workspace_authority_is_issued_to_the_creator_and_requires_a_writer() {
    for mode in [
        "writer",
        "reader",
        "lost_database",
        "lost_sidecar",
        "lost_control",
        "unrelated_file",
    ] {
        let scope = Uuid::new_v4();
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args([
            "--ignored",
            "--exact",
            "applicant_enrollment_bootstrap::linux::anchor::workspace_birth::tests::materials_creator_actor",
            "--nocapture",
        ]).env("KAREERO_MATERIALS_CREATOR_TEST_SCOPE", scope.to_string())
            .env("KAREERO_MATERIALS_CREATOR_TEST_MODE", mode);
        let output = run_materials_creator(scope, &mut command).unwrap();
        assert!(output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("MATERIALS_CREATOR_TEST_COMPLETE")
        );
        assert!(
            Actor::start(|_| Request::Verify {
                scope,
                pause: false
            })
            .result()
            .is_some()
        );
    }
}
