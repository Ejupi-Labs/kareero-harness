// Added to the original counted-HTTP fixture only in the detached comparison.
mod follow_up {
    use super::{check_count, raw_request, validate_request, Failure, IO_LIMIT, MAX_HEADERS, ORIGINAL, TARGET, USER_AGENT};
    use super::super::{
        Caller, Entries, FIRST, Move, SECOND, Uuid, Unavailable, VacancyService,
        confirm_ordinary, count, ledger_digest, ledger_path, open, prepare_from_copy,
        provider_entries_absent, read, save,
    };
    use crate::vacancies::{KeepInput, KeepPendingInput, ListInput, PrepareInput, ReadOutcome, ReviewInput, VacancyReview};
    use rusqlite::{Connection, OpenFlags, params};
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use std::{
        fs, io::ErrorKind, net::{SocketAddr, TcpListener}, os::unix::fs::PermissionsExt,
        path::{Path, PathBuf}, process::{Command, Output}, sync::{Arc, Mutex, mpsc}, thread, time::Duration,
    };
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpStream, sync::mpsc as async_mpsc};

    const NEXT_TARGET: &str = "/api/v1/jobs?q=boulanger+p%C3%A2tissier&limit=5&region=VD&engagement=internship&offset=7";
    const NEXT_ORIGINAL: &str = "https://withpanta.com/api/v1/jobs?q=boulanger+p%C3%A2tissier&limit=5&region=VD&engagement=internship&offset=7";
    const DETAIL_TARGET: &str = "/api/v1/jobs/A";
    const DETAIL_ORIGINAL: &str = "https://withpanta.com/api/v1/jobs/A";
    const STAGE: &str = "KAREERO_OPEN_SEARCH_FIXTURE_STAGE";
    const OWNER: &str = "KAREERO_OPEN_SEARCH_FIXTURE_OWNER";
    const PREFIX: &str = "open-search-visit-";

    fn known_stage(value: &str) -> Option<&'static str> {
        match value {
            "receiver" => Some("receiver"),
            "parent" => Some("parent"),
            "two_pages" => Some("two_pages"),
            "detail_first" => Some("detail_first"),
            "retry_second" => Some("retry_second"),
            "first_only" => Some("first_only"),
            "cold_after_first" => Some("cold_after_first"),
            _ => None,
        }
    }

    fn failure_kind(error: Failure) -> &'static str {
        match error {
            Failure::MissingRequest => "missing-request",
            Failure::UnexpectedRequest => "unexpected-request",
            Failure::WrongRequest => "wrong-request",
            Failure::InvalidLedger => "invalid-ledger",
            Failure::Io => "io",
            Failure::TimedOut => "timed-out",
            Failure::Control => "control",
        }
    }

    fn known_diagnostic(value: &str, line: u32) -> Option<&'static str> {
        match (value, line) {
            ("journey", 1..=9999) => Some("journey"),
            ("other", 1..=9999) => Some("other"),
            ("child-exit", 0) => Some("child-exit"),
            ("missing-request", 0) => Some("missing-request"),
            ("unexpected-request", 0) => Some("unexpected-request"),
            ("wrong-request", 0) => Some("wrong-request"),
            ("invalid-ledger", 0) => Some("invalid-ledger"),
            ("io", 0) => Some("io"),
            ("timed-out", 0) => Some("timed-out"),
            ("control", 0) => Some("control"),
            _ => None,
        }
    }

    fn diagnostic(stage: &'static str, kind: &'static str, line: u32) {
        if known_stage(stage).is_some() && known_diagnostic(kind, line).is_some() {
            eprintln!("open search failure {stage} {kind} {line}");
        }
    }

    // Only the static stage, allowlisted origin/enum and bounded line are ever
    // exposed; neither the panic payload nor the source path is reproduced.
    fn install_diagnostics(stage: &'static str) {
        std::panic::set_hook(Box::new(move |info| {
            if let Some(location) = info.location() {
                let origin = if location.file().ends_with("reopen_search.rs") {
                    "journey"
                } else {
                    "other"
                };
                diagnostic(stage, origin, location.line());
            }
        }));
    }

    fn forward_diagnostics(stage: &'static str, output: &Output) {
        let mut forwarded = Vec::new();
        for stream in [&output.stdout, &output.stderr] {
            for line in String::from_utf8_lossy(stream).lines() {
                let mut parts = line.split(' ');
                let (Some("open"), Some("search"), Some("failure"), Some(found), Some(kind), Some(line), None) =
                    (parts.next(), parts.next(), parts.next(), parts.next(), parts.next(), parts.next(), parts.next())
                else {
                    continue;
                };
                let Ok(number) = line.parse::<u32>() else { continue };
                let Some(kind) = known_diagnostic(kind, number) else { continue };
                if found != stage || forwarded.contains(&(kind, number)) {
                    continue;
                }
                diagnostic(stage, kind, number);
                forwarded.push((kind, number));
                if forwarded.len() == 3 {
                    return;
                }
            }
        }
        diagnostic(stage, "child-exit", 0);
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Reply { First, Next, Detail, Retryable }

    #[derive(Clone, Copy)]
    struct Exchange { target: &'static str, original: &'static str, reply: Reply }
    const FIRST_PAGE: Exchange = Exchange { target: TARGET, original: ORIGINAL, reply: Reply::First };
    const NEXT_PAGE: Exchange = Exchange { target: NEXT_TARGET, original: NEXT_ORIGINAL, reply: Reply::Next };
    const DETAIL: Exchange = Exchange { target: DETAIL_TARGET, original: DETAIL_ORIGINAL, reply: Reply::Detail };
    const FAILED_NEXT: Exchange = Exchange { target: NEXT_TARGET, original: NEXT_ORIGINAL, reply: Reply::Retryable };
    const TWO_PAGES: &[Exchange] = &[FIRST_PAGE, NEXT_PAGE];
    const DETAIL_FIRST: &[Exchange] = &[FIRST_PAGE, DETAIL];
    const RETRY_SECOND: &[Exchange] = &[FIRST_PAGE, FAILED_NEXT, NEXT_PAGE];
    const FIRST_ONLY: &[Exchange] = &[FIRST_PAGE];
    const COLD: &[Exchange] = &[];

    fn request_id(index: usize) -> String {
        format!("open-search-fixture-{}", index + 1)
    }

    fn listing(id: &str, title: &str, location: &str) -> Value {
        json!({"id":id,"title":title,"company":"Synthetic bakery",
            "location_class":location,"employment_type":"Internship","source_enabled":true,
            "source_id":"example-board","matched_posting_id":id,"source_url":"https://careers.example.org/opening",
            "matched_location":{"canton":"VD","basis":"observation","source_id":"example-board",
                "source_job_id":id,"source_url":"https://careers.example.org/opening"}})
    }

    fn response_body(reply: Reply) -> Value {
        let (offset, next, date, rows) = match reply {
            Reply::First => (0, 7, "2026-10-10T10:00:00Z", vec![
                listing("A", "Original bakery intern", "physical_ch"),
                listing("excluded", "Excluded bakery intern", "remote_ch_eligible"),
                listing("unresolved", "Unresolved bakery intern", "ambiguous"),
            ]),
            Reply::Next => (7, 14, "2026-10-10T11:00:00Z", vec![
                listing("A", "Later duplicate must not replace the first row", "physical_ch"),
                listing("B", "Second bakery intern", "physical_ch"),
            ]),
            Reply::Detail => return json!({
                "job":{"id":"A","title":"Detailed bakery intern","location_class":"physical_ch","active":true},
                "postings":[{"id":"A","source_id":"example-board","source_url":"https://careers.example.org/opening",
                    "availability":"open","active":true}],"countries":[]
            }),
            Reply::Retryable => unreachable!("rate-limit fixture has headers only"),
        };
        json!({"count":null,"page_count":rows.len(),"limit":5,"offset":offset,"has_more":true,
            "next_offset":next,"snapshot_at":date,"query":"boulanger pâtissier",
            "interpreted_terms":["boulanger","pâtissier"],"query_truncated":false,"jobs":rows})
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Debit {
        consent: String,
        brief: String,
        operation: Vec<u8>,
        started: i64,
        state: String,
        retry_at: i64,
    }

    fn debits(path: &Path) -> Result<Vec<Debit>, Failure> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|_| Failure::InvalidLedger)?;
        let mut statement = db.prepare(
            "SELECT consent,brief,operation,started,state,retry_at FROM attempts ORDER BY rowid",
        ).map_err(|_| Failure::InvalidLedger)?;
        let rows = statement.query_map([], |row| Ok(Debit {
            consent: row.get(0)?, brief: row.get(1)?, operation: row.get(2)?,
            started: row.get(3)?, state: row.get(4)?, retry_at: row.get(5)?,
        })).map_err(|_| Failure::InvalidLedger)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|_| Failure::InvalidLedger)
    }

    fn stable(prior: &Debit, now: &Debit, reply: Reply) -> bool {
        prior.consent == now.consent && prior.brief == now.brief
            && prior.operation == now.operation && prior.started == now.started
            && if reply == Reply::Retryable {
                now.state == "retryable" && now.retry_at > now.started
            } else {
                now.state == "finished" && now.retry_at == 0
            }
    }

    fn settled(caller: &Caller, arrivals: &[Debit], plan: &[Exchange]) -> Vec<Debit> {
        let rows = debits(&ledger_path(caller)).unwrap();
        assert_eq!(rows.len(), arrivals.len());
        assert_eq!(count(caller) as usize, arrivals.len());
        for ((prior, row), exchange) in arrivals.iter().zip(&rows).zip(plan) {
            assert!(stable(prior, row, exchange.reply));
        }
        rows
    }

    struct Approval { ledger: PathBuf, consent: String }
    enum Control {
        Check { expected: usize, approval: Option<Approval>, answer: mpsc::Sender<Vec<Debit>> },
        Finish { expected: usize },
    }
    struct Receiver {
        commands: async_mpsc::UnboundedSender<Control>,
        worker: thread::JoinHandle<Result<usize, Failure>>,
        plan: &'static [Exchange],
        stage: &'static str,
        failure: Arc<Mutex<Option<Failure>>>,
    }

    impl Receiver {
        fn bind(plan: &'static [Exchange], stage: &'static str) -> Self {
            Self::start(panta_source::PantaAccess::bind_saved_criteria_http_receiver().unwrap(), plan, stage)
        }

        fn start(listener: TcpListener, plan: &'static [Exchange], stage: &'static str) -> Self {
            listener.set_nonblocking(true).unwrap();
            let (commands, incoming) = async_mpsc::unbounded_channel();
            let failure = Arc::new(Mutex::new(None));
            let observed = Arc::clone(&failure);
            let worker = thread::spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread().enable_all().build()
                    .map_err(|_| Failure::Io).and_then(|runtime| runtime.block_on(run(listener, incoming, plan)));
                if let Err(error) = &result {
                    if let Ok(mut slot) = observed.lock() {
                        *slot = Some(*error);
                    }
                }
                result
            });
            Self { commands, worker, plan, stage, failure }
        }

        fn check(&self, expected: usize, approval: Option<Approval>) -> Result<Vec<Debit>, Failure> {
            let (answer, received) = mpsc::channel();
            self.commands.send(Control::Check { expected, approval, answer })
                .map_err(|_| self.worker_failure(Failure::Control))?;
            received.recv_timeout(IO_LIMIT + IO_LIMIT)
                .map_err(|error| self.worker_failure(if error == mpsc::RecvTimeoutError::Timeout {
                    Failure::TimedOut
                } else {
                    Failure::Control
                }))
        }

        fn worker_failure(&self, fallback: Failure) -> Failure {
            // The async command channel can close just before the worker
            // publishes its terminal reason. Bound the join observation.
            for _ in 0..10 {
                if let Some(error) = self.failure.lock().ok().and_then(|slot| *slot) {
                    return error;
                }
                if self.worker.is_finished() {
                    break;
                }
                thread::sleep(Duration::from_millis(1));
            }
            fallback
        }

        fn checkpoint(&self, expected: usize) -> Vec<Debit> {
            self.check(expected, None).unwrap_or_else(|error| {
                diagnostic(self.stage, failure_kind(error), 0);
                panic!("open-search receiver checkpoint failed");
            })
        }

        fn approve(&self, caller: &Caller, expected: usize, review: &crate::vacancies::VacancyReview) {
            self.check(expected, Some(Approval {
                ledger: ledger_path(caller), consent: review.review_id.clone(),
            })).unwrap_or_else(|error| {
                diagnostic(self.stage, failure_kind(error), 0);
                panic!("open-search receiver approval failed");
            });
        }

        fn finish(self, expected: usize) -> Result<usize, Failure> {
            let _ = self.commands.send(Control::Finish { expected });
            self.worker.join().map_err(|_| Failure::Control)?
        }
    }

    fn observe_debit(
        allowed: &Approval, arrivals: &[Debit], plan: &[Exchange],
    ) -> Result<Debit, Failure> {
        let rows = debits(&allowed.ledger)?;
        if rows.len() != arrivals.len() + 1 {
            return Err(Failure::InvalidLedger);
        }
        for ((prior, actual), exchange) in arrivals.iter().zip(&rows).zip(plan) {
            if !stable(prior, actual, exchange.reply) {
                return Err(Failure::InvalidLedger);
            }
        }
        let current = rows.last().ok_or(Failure::InvalidLedger)?;
        let exchange = plan.get(arrivals.len()).ok_or(Failure::UnexpectedRequest)?;
        if current.consent != allowed.consent || Uuid::parse_str(&current.consent).is_err()
            || Uuid::parse_str(&current.brief).is_err()
            || current.operation != Sha256::digest(exchange.original.as_bytes()).to_vec()
            || current.started <= 0 || current.state != "in_flight" || current.retry_at != 0
            || arrivals.iter().any(|prior| prior.brief != current.brief
                || prior.consent == current.consent || prior.started > current.started)
        {
            return Err(Failure::InvalidLedger);
        }
        Ok(current.clone())
    }

    async fn run(
        listener: TcpListener, mut incoming: async_mpsc::UnboundedReceiver<Control>,
        plan: &'static [Exchange],
    ) -> Result<usize, Failure> {
        let address = listener.local_addr().map_err(|_| Failure::Io)?;
        let async_listener = tokio::net::TcpListener::from_std(listener.try_clone().map_err(|_| Failure::Io)?)
            .map_err(|_| Failure::Io)?;
        let mut approval: Option<Approval> = None;
        let mut bound_ledger = None;
        let mut arrivals = Vec::new();
        loop {
            tokio::select! {
                biased;
                arrival = async_listener.accept() => {
                    let (mut socket, _) = arrival.map_err(|_| Failure::Io)?;
                    let Some(allowed) = approval.take() else {
                        // An unapproved arrival is always rejected. Read its
                        // bounded framing to avoid closing during a fragmented
                        // send, and never write a response.
                        let _ = read_headers(&mut socket).await;
                        return Err(Failure::UnexpectedRequest);
                    };
                    let exchange = plan.get(arrivals.len()).ok_or(Failure::UnexpectedRequest)?;
                    read_request(&mut socket, address, exchange.target).await?;
                    let observed = observe_debit(&allowed, &arrivals, plan)?;
                    reply(&mut socket, exchange.reply, arrivals.len()).await?;
                    arrivals.push(observed);
                }
                command = incoming.recv() => {
                    match listener.accept() {
                        Err(error) if error.kind() == ErrorKind::WouldBlock => (),
                        Ok(_) => return Err(Failure::UnexpectedRequest),
                        Err(_) => return Err(Failure::Io),
                    }
                    match command.ok_or(Failure::Control)? {
                        Control::Check { expected, approval: next, answer } => {
                            check_count(arrivals.len(), expected)?;
                            if let Some(next) = next {
                                if arrivals.len() >= plan.len() || approval.is_some() {
                                    return Err(Failure::UnexpectedRequest);
                                }
                                if bound_ledger.as_ref().is_some_and(|path| path != &next.ledger) {
                                    return Err(Failure::InvalidLedger);
                                }
                                bound_ledger = Some(next.ledger.clone());
                                approval = Some(next);
                            }
                            answer.send(arrivals.clone()).map_err(|_| Failure::Control)?;
                        }
                        Control::Finish { expected } => {
                            check_count(arrivals.len(), expected)?;
                            if approval.is_some() || expected != plan.len() {
                                return Err(Failure::MissingRequest);
                            }
                            return Ok(arrivals.len());
                        }
                    }
                }
            }
        }
    }

    async fn read_headers(socket: &mut TcpStream) -> Result<Vec<u8>, Failure> {
        tokio::time::timeout(IO_LIMIT, async {
            let mut headers = Vec::new();
            let mut buffer = [0; 512];
            loop {
                let size = socket.read(&mut buffer).await.map_err(|_| Failure::Io)?;
                if size == 0 || headers.len() + size > MAX_HEADERS {
                    return Err(Failure::WrongRequest);
                }
                headers.extend_from_slice(&buffer[..size]);
                if let Some(end) = headers.windows(4).position(|w| w == b"\r\n\r\n") {
                    if end + 4 != headers.len() {
                        return Err(Failure::WrongRequest);
                    }
                    headers.truncate(end);
                    return Ok(headers);
                }
            }
        }).await.map_err(|_| Failure::TimedOut)?
    }

    async fn read_request(socket: &mut TcpStream, address: SocketAddr, target: &str) -> Result<(), Failure> {
        let headers = read_headers(socket).await?;
        // Require the precise original method and target before using the
        // original single-request verifier for HTTP header policy.
        let line = format!("GET {target} HTTP/1.1\r\n");
        let remaining = headers.strip_prefix(line.as_bytes()).ok_or(Failure::WrongRequest)?;
        let mut canonical = format!("GET {TARGET} HTTP/1.1\r\n").into_bytes();
        canonical.extend_from_slice(remaining);
        validate_request(&canonical, address)
    }

    async fn reply(socket: &mut TcpStream, kind: Reply, index: usize) -> Result<(), Failure> {
        let (body, status, retry) = if kind == Reply::Retryable {
            // Native read_response intentionally drops unsuccessful bodies
            // after reading the headers. No body should remain unread here.
            (Vec::new(), "429 Too Many Requests", "Retry-After: 0\r\n")
        } else {
            (serde_json::to_vec(&response_body(kind)).map_err(|_| Failure::Io)?, "200 OK", "")
        };
        let request_id = request_id(index);
        let mut response = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nX-Request-ID: {request_id}\r\n{retry}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes();
        response.extend_from_slice(&body);
        tokio::time::timeout(IO_LIMIT, async {
            socket.write_all(&response).await.map_err(|_| Failure::Io)?;
            let shutdown = socket.shutdown().await;
            if let Err(error) = shutdown {
                if kind != Reply::Retryable || !matches!(error.kind(), ErrorKind::ConnectionReset | ErrorKind::NotConnected) {
                    return Err(Failure::Io);
                }
            }
            let mut extra = [0u8; 1];
            match socket.read(&mut extra).await {
                Ok(0) => Ok(()),
                Ok(_) => Err(Failure::UnexpectedRequest),
                // An empty 429 may retire the client immediately after its
                // complete headers, without a graceful TCP half-close. Any
                // actual extra byte still fails; the native receipt must
                // independently confirm this exact response and debit.
                Err(error) if kind == Reply::Retryable
                    && matches!(error.kind(), ErrorKind::ConnectionReset | ErrorKind::NotConnected) => Ok(()),
                Err(_) => Err(Failure::Io),
            }
        }).await.map_err(|_| Failure::TimedOut)?
    }

    fn raw_fixture(plan: &'static [Exchange]) -> (tempfile::TempDir, Receiver, SocketAddr, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let ledger = root.path().join("synthetic-debits.sqlite3");
        let db = Connection::open(&ledger).unwrap();
        db.execute_batch("CREATE TABLE attempts (consent TEXT, brief TEXT, operation BLOB, started INTEGER, state TEXT, retry_at INTEGER);").unwrap();
        let brief = Uuid::new_v4().to_string();
        let consent = Uuid::new_v4().to_string();
        db.execute("INSERT INTO attempts VALUES (?1,?2,?3,1,'in_flight',0)",
            params![consent, brief, Sha256::digest(ORIGINAL.as_bytes()).to_vec()]).unwrap();
        drop(db);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let receiver = Receiver::start(listener, plan, "receiver");
        receiver.check(0, Some(Approval { ledger: ledger.clone(), consent })).unwrap();
        assert!(raw_request(address, "GET", TARGET).starts_with(b"HTTP/1.1 200 OK\r\n"));
        assert_eq!(receiver.checkpoint(1).len(), 1);
        let db = Connection::open(&ledger).unwrap();
        db.execute("UPDATE attempts SET state='finished'", []).unwrap();
        let consent = Uuid::new_v4().to_string();
        db.execute("INSERT INTO attempts VALUES (?1,?2,?3,2,'in_flight',0)",
            params![consent, brief, Sha256::digest(NEXT_ORIGINAL.as_bytes()).to_vec()]).unwrap();
        drop(db);
        receiver.check(1, Some(Approval { ledger: ledger.clone(), consent })).unwrap();
        (root, receiver, address, ledger)
    }

    fn segmented_request(address: SocketAddr, target: &str) -> Vec<u8> {
        use std::{io::{Read, Write}, net::{Shutdown, TcpStream}};
        let mut socket = TcpStream::connect_timeout(&address, IO_LIMIT).unwrap();
        socket.set_read_timeout(Some(Duration::from_millis(250))).unwrap();
        socket.set_write_timeout(Some(IO_LIMIT)).unwrap();
        let request = format!(
            "GET {target} HTTP/1.1\r\nHost: {address}\r\nAccept: application/json\r\nUser-Agent: {USER_AGENT}\r\nConnection: close\r\n\r\n"
        );
        socket.write_all(&request.as_bytes()[..1]).unwrap();
        let mut probe = [0];
        let waited = socket.read(&mut probe).unwrap_err();
        assert!(matches!(waited.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut));
        socket.set_read_timeout(Some(IO_LIMIT)).unwrap();
        socket.write_all(&request.as_bytes()[1..]).unwrap();
        let _ = socket.shutdown(Shutdown::Write);
        let mut response = Vec::new();
        match socket.read_to_end(&mut response) {
            Ok(_) => (),
            Err(error) if error.kind() == ErrorKind::ConnectionReset => (),
            Err(_) => panic!("segmented receiver self-test read failed"),
        }
        response
    }

    #[test]
    fn rejects_unapproved_or_unbound_follow_up_requests() {
        install_diagnostics("receiver");
        let (_root, receiver, _, _) = raw_fixture(TWO_PAGES);
        assert_eq!(receiver.finish(2), Err(Failure::MissingRequest));

        let (_root, receiver, address, _) = raw_fixture(TWO_PAGES);
        assert!(raw_request(address, "GET", TARGET).is_empty());
        assert_eq!(receiver.finish(2), Err(Failure::WrongRequest));

        let (_root, receiver, address, _) = raw_fixture(TWO_PAGES);
        assert!(raw_request(address, "GET", NEXT_TARGET).starts_with(b"HTTP/1.1 200 OK\r\n"));
        assert_eq!(receiver.checkpoint(2).len(), 2);
        assert!(segmented_request(address, NEXT_TARGET).is_empty());
        assert_eq!(receiver.finish(2), Err(Failure::UnexpectedRequest));

        let (_root, receiver, address, ledger) = raw_fixture(TWO_PAGES);
        Connection::open(ledger).unwrap().execute(
            "UPDATE attempts SET operation=? WHERE started=1", params![vec![0u8; 32]],
        ).unwrap();
        assert!(raw_request(address, "GET", NEXT_TARGET).is_empty());
        assert_eq!(receiver.finish(2), Err(Failure::InvalidLedger));

        // The real native reader intentionally does not consume rate-limit
        // response bodies. This fixture must complete using headers alone.
        let (_root, receiver, address, _) = raw_fixture(RETRY_SECOND);
        let response = raw_request(address, "GET", NEXT_TARGET);
        let headers = std::str::from_utf8(&response).unwrap();
        let (headers, body) = headers.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 429 Too Many Requests\r\n"));
        assert!(headers.contains("\r\nRetry-After: 0\r\nContent-Length: 0\r\n"));
        assert!(body.is_empty());
        assert_eq!(receiver.checkpoint(2).len(), 2);
        assert_eq!(receiver.finish(3), Err(Failure::MissingRequest));
        println!("open search HTTP receiver rejected missing, extra, wrong-target and changed-first-debit requests");
    }

    fn approval(review: &VacancyReview) -> ReviewInput {
        ReviewInput { goal_id: review.goal_id.clone(), review_id: review.review_id.clone() }
    }

    fn next(service: &VacancyService, id: &str) -> Result<VacancyReview, crate::vacancies::VacancyError> {
        service.prepare(PrepareInput::NextPage { goal_id: FIRST.into(), from_read_id: id.into() })
    }

    fn detail(service: &VacancyService, id: &str, listing: &str) -> Result<VacancyReview, crate::vacancies::VacancyError> {
        service.prepare(PrepareInput::Detail {
            goal_id: FIRST.into(), from_read_id: id.into(), listing_id: listing.into(),
        })
    }

    fn retry(service: &VacancyService, id: &str) -> Result<VacancyReview, crate::vacancies::VacancyError> {
        service.prepare(PrepareInput::Retry { goal_id: FIRST.into(), from_read_id: id.into() })
    }

    fn fields(review: &VacancyReview, operation: &str, retrying: bool) {
        assert_eq!(review.goal_id, FIRST);
        assert_eq!(review.provider, "Panta");
        assert_eq!(review.operation, operation);
        assert_eq!(review.retry, retrying);
        let mut expected = vec![("q", "boulanger pâtissier"), ("limit", "5"), ("region", "VD"), ("engagement", "internship")];
        if operation == "next_page" {
            expected.push(("offset", "7"));
        } else if operation == "detail" {
            expected = vec![("id", "A")];
        }
        assert_eq!(review.fields.iter().map(|field| (field.name.as_str(), field.value.as_str())).collect::<Vec<_>>(), expected);
    }

    fn dismiss(service: &VacancyService, review: &VacancyReview) {
        assert!(service.dismiss(approval(review)).unwrap());
        assert!(!service.dismiss(approval(review)).unwrap());
        assert_eq!(confirm_ordinary(service, approval(review)).unwrap_err().code, "stale_review");
    }

    fn quiet_before_first(caller: &Caller, receiver: &Receiver) {
        assert!(receiver.checkpoint(0).is_empty());
        assert!(provider_entries_absent(&caller.profile).unwrap());
    }

    fn quiet(caller: &Caller, receiver: &Receiver, budget: &str, expected: usize) {
        assert_eq!(receiver.checkpoint(expected).len(), expected);
        assert_eq!(count(caller) as usize, expected);
        assert_eq!(ledger_digest(caller), budget);
    }

    fn confirm(
        caller: &Caller, service: &VacancyService, receiver: &Receiver,
        review: &VacancyReview, expected: usize,
    ) -> ReadOutcome {
        let before = receiver.checkpoint(expected);
        if expected == 0 {
            assert!(provider_entries_absent(&caller.profile).unwrap());
        } else {
            assert_eq!(count(caller) as usize, expected);
        }
        receiver.approve(caller, expected, review);
        let outcome = confirm_ordinary(service, approval(review)).unwrap();
        let after = receiver.checkpoint(expected + 1);
        assert_eq!(&after[..expected], &before);
        settled(caller, &after, receiver.plan);
        assert_eq!(outcome.goal_id, FIRST);
        assert_eq!(outcome.read_id, review.review_id);
        assert_eq!(outcome.provider_request_id.as_deref(), Some(request_id(expected).as_str()));
        let budget = ledger_digest(caller);
        assert_eq!(confirm_ordinary(service, approval(review)).unwrap_err().code, "stale_review");
        assert_eq!(receiver.checkpoint(expected + 1), after);
        assert_eq!(ledger_digest(caller), budget);
        outcome
    }

    fn first_page(outcome: &ReadOutcome) {
        assert_eq!(outcome.status, "partial");
        assert!(outcome.has_more && outcome.can_read_next && outcome.can_read_detail);
        assert!(!outcome.can_retry && !outcome.query_changed);
        assert_eq!(outcome.snapshot_at.as_deref(), Some("2026-10-10T10:00:00Z"));
        assert_eq!(outcome.interpreted_terms, ["boulanger", "pâtissier"]);
        assert_eq!(outcome.loaded, Some(3));
        assert_eq!(outcome.excluded, Some(1));
        assert_eq!(outcome.duplicates, Some(0));
        assert_eq!(outcome.unresolved, Some(1));
        assert_eq!(outcome.leads.len(), 1);
        assert_eq!(outcome.leads[0].listing_id, "A");
        assert_eq!(outcome.leads[0].title, "Original bakery intern");
        assert_eq!(outcome.unresolved_leads.len(), 1);
        assert_eq!(outcome.unresolved_leads[0].lead.listing_id, "unresolved");
        assert_eq!(outcome.unresolved_leads[0].reasons, ["workplace"]);
    }

    fn second_page(first: &ReadOutcome, outcome: &ReadOutcome) {
        assert_eq!(outcome.status, "partial");
        // Offset 14 was offered in the second response body, but the
        // ordinary decoder permits only one continuation per open search.
        assert!(outcome.has_more && !outcome.can_read_next && !outcome.can_read_detail);
        assert!(!outcome.can_retry && !outcome.query_changed);
        assert_eq!(outcome.snapshot_at.as_deref(), Some("2026-10-10T11:00:00Z"));
        assert_eq!(outcome.loaded, Some(2));
        assert_eq!(outcome.duplicates, Some(1));
        assert_eq!(outcome.excluded, Some(0));
        assert_eq!(outcome.unresolved, Some(0));
        assert_eq!(outcome.leads.len(), 1);
        assert_eq!(outcome.leads[0].listing_id, "B");
        assert_eq!(outcome.leads[0].title, "Second bakery intern");
        let timestamp = |value: &str| OffsetDateTime::parse(value, &Rfc3339).unwrap();
        assert!(timestamp(&outcome.received_at) > timestamp(&first.received_at));
    }

    fn keep(service: &VacancyService, read: &ReadOutcome, listing: &str) -> crate::vacancies::SavedVacancy {
        let saved = service.keep(KeepInput {
            goal_id: FIRST.into(), read_id: read.read_id.clone(), listing_id: listing.into(),
        }).unwrap();
        assert_eq!(saved.observed_at, read.received_at);
        saved
    }

    fn deny(
        caller: &Caller, service: &VacancyService, receiver: &Receiver,
        review: &VacancyReview, code: &str, expected: usize,
    ) {
        let budget = ledger_digest(caller);
        let before = receiver.checkpoint(expected);
        let failed = confirm_ordinary(service, approval(review)).unwrap();
        assert_eq!(failed.status, "failed");
        assert_eq!(failed.error_code, Some(code));
        assert!(failed.provider_request_id.is_none());
        assert!(failed.leads.is_empty());
        assert_eq!(confirm_ordinary(service, approval(review)).unwrap_err().code, "stale_review");
        assert_eq!(receiver.checkpoint(expected), before);
        assert_eq!(ledger_digest(caller), budget);
    }

    fn open_search_entry(entries: &Entries, caller: &Caller, agent: bool) -> Uuid {
        let direct = open(entries, caller, FIRST);
        if !agent {
            return direct;
        }
        let parent = entries.transition(caller, direct, Move::OpenAgent, |root, goal| {
            crate::goal_agent::original_person_session(root, &goal.to_string())
                .map(|_| ()).map_err(|_| Unavailable)
        }).unwrap();
        let child = entries.transition(
            caller, Uuid::parse_str(&parent).unwrap(), Move::OpenSearch, |_, _| Ok(()),
        ).unwrap();
        Uuid::parse_str(&child).unwrap()
    }

    fn fresh(caller: &Caller, receiver: &Receiver, stage: &str) -> Value {
        let evidence = save(caller);
        let entries = Entries::default();
        let other = open(&entries, caller, SECOND);
        assert_eq!(read(&entries, caller, other, SECOND), evidence["second"]);
        let entry = open_search_entry(&entries, caller, matches!(stage, "detail_first" | "retry_second"));
        let saved = read(&entries, caller, entry, FIRST);
        assert_eq!(saved, evidence["first"]);
        let mut working = saved["criteria"].clone();
        working["internshipOnly"] = json!(true);
        quiet_before_first(caller, receiver);
        let service = VacancyService::new(&caller.profile);
        let cancelled = prepare_from_copy(&service, FIRST, &working);
        fields(&cancelled, "search", false);
        quiet_before_first(caller, receiver);
        dismiss(&service, &cancelled);
        quiet_before_first(caller, receiver);
        let review = prepare_from_copy(&service, FIRST, &working);
        fields(&review, "search", false);
        assert_ne!(review.review_id, cancelled.review_id);
        quiet_before_first(caller, receiver);
        let first = confirm(caller, &service, receiver, &review, 0);
        first_page(&first);
        let first_budget = ledger_digest(caller);

        // A dismissed native follow-up may neither spend the remaining
        // operation nor retire a newer review. All of these paths are local.
        let abandoned = next(&service, &first.read_id).unwrap();
        fields(&abandoned, "next_page", false);
        quiet(caller, receiver, &first_budget, 1);
        dismiss(&service, &abandoned);
        quiet(caller, receiver, &first_budget, 1);
        let abandoned_detail = detail(&service, &first.read_id, "A").unwrap();
        fields(&abandoned_detail, "detail", false);
        quiet(caller, receiver, &first_budget, 1);
        dismiss(&service, &abandoned_detail);
        quiet(caller, receiver, &first_budget, 1);
        assert_eq!(detail(&service, &first.read_id, "unresolved").unwrap_err().code, "unavailable_selection");
        assert_eq!(retry(&service, &first.read_id).unwrap_err().code, "retry_not_eligible");
        assert_eq!(service.prepare(PrepareInput::NextPage {
            goal_id: SECOND.into(), from_read_id: first.read_id.clone(),
        }).unwrap_err().code, "stale_read");
        assert_eq!(service.prepare(PrepareInput::NextPage {
            goal_id: FIRST.into(), from_read_id: Uuid::new_v4().to_string(),
        }).unwrap_err().code, "stale_read");
        assert!(serde_json::from_value::<PrepareInput>(json!({
            "operation":"next_page","goalId":FIRST,"fromReadId":first.read_id,"offset":14
        })).is_err());
        assert_eq!(detail(&service, &first.read_id, "B").unwrap_err().code, "unavailable_selection");
        quiet(caller, receiver, &first_budget, 1);
        assert!(service.list(ListInput { goal_id: FIRST.into() }).unwrap().vacancies.is_empty());
        let kept_a = keep(&service, &first, "A");
        let pending = service.keep_pending_source(KeepPendingInput {
            goal_id: FIRST.into(), read_id: first.read_id.clone(), listing_id: "unresolved".into(),
            operation_id: Uuid::new_v4().to_string(),
        }).unwrap();
        assert_eq!(pending.observed_at, first.received_at);
        assert_eq!(pending.reasons, ["workplace"]);
        quiet(caller, receiver, &first_budget, 1);

        let prior = next(&service, &first.read_id).unwrap();
        fields(&prior, "next_page", false);
        quiet(caller, receiver, &first_budget, 1);
        let follow = if stage == "detail_first" {
            detail(&service, &first.read_id, "A").unwrap()
        } else {
            next(&service, &first.read_id).unwrap()
        };
        fields(&follow, if stage == "detail_first" { "detail" } else { "next_page" }, false);
        assert_ne!(prior.review_id, follow.review_id);
        quiet(caller, receiver, &first_budget, 1);
        assert!(!service.dismiss(approval(&prior)).unwrap());
        assert_eq!(confirm_ordinary(&service, approval(&prior)).unwrap_err().code, "stale_review");
        quiet(caller, receiver, &first_budget, 1);

        if stage == "first_only" {
            // Leave a current continuation review open; the next OS process must
            // not be able to confirm it or reconstruct the original grant.
            return json!({"criteria":saved,"other":evidence["second"],"entry":entry.to_string(),
                "read":first.read_id,"review":follow.review_id,"kept":kept_a,"pending":pending,
                "budget":first_budget});
        }

        let mut second = confirm(caller, &service, receiver, &follow, 1);
        if stage == "detail_first" {
            assert_eq!(second.status, "detail");
            assert_eq!(second.leads.len(), 1);
            assert_eq!(second.leads[0].listing_id, "A");
            assert_eq!(second.local_update, Some("updated"));
            assert!(!second.has_more && !second.can_read_next && !second.can_read_detail);
            let held = next(&service, &first.read_id).unwrap();
            fields(&held, "next_page", false);
            deny(caller, &service, receiver, &held, "budget_exhausted", 2);
            let saved_now = service.list(ListInput { goal_id: FIRST.into() }).unwrap().vacancies;
            assert_eq!(saved_now.len(), 1);
            assert_eq!(saved_now[0].vacancy_id, kept_a.vacancy_id);
            assert_eq!(saved_now[0].lead.title, "Detailed bakery intern");
        } else {
            if stage == "retry_second" {
                assert_eq!(second.status, "failed");
                assert_eq!(second.error_code, Some("rate_limited"));
                assert!(second.can_retry && second.retry_after_ms.is_some());
                assert!(second.leads.is_empty() && second.loaded.is_none());
                assert_eq!(service.list(ListInput { goal_id: FIRST.into() }).unwrap().vacancies, [kept_a.clone()]);
                let rows = settled(caller, &receiver.checkpoint(2), receiver.plan);
                let failed_budget = ledger_digest(caller);
                let cancelled_retry = retry(&service, &second.read_id).unwrap();
                fields(&cancelled_retry, "next_page", true);
                quiet(caller, receiver, &failed_budget, 2);
                dismiss(&service, &cancelled_retry);
                quiet(caller, receiver, &failed_budget, 2);
                let approved_retry = retry(&service, &second.read_id).unwrap();
                fields(&approved_retry, "next_page", true);
                quiet(caller, receiver, &failed_budget, 2);
                // The receiver supplied zero seconds. Still respect the exact
                // persisted hold, including the native outward rounding.
                for _ in 0..50 {
                    if OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000 >= i128::from(rows[1].retry_at) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(2));
                }
                assert!(OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000 >= i128::from(rows[1].retry_at));
                let repeated = second.read_id.clone();
                second = confirm(caller, &service, receiver, &approved_retry, 2);
                // An old retry review may be formed, but it may never produce
                // another debit or request for an already retried operation.
                let retry_again = retry(&service, &repeated).unwrap();
                deny(caller, &service, receiver, &retry_again, "retry_not_eligible", 3);
            }
            second_page(&first, &second);
            let expected = receiver.plan.len();
            assert_eq!(next(&service, &second.read_id).unwrap_err().code, "unavailable_selection");
            assert_eq!(service.keep(KeepInput {
                goal_id: FIRST.into(), read_id: second.read_id.clone(), listing_id: "A".into(),
            }).unwrap_err().code, "unavailable_selection");
            let kept_b = keep(&service, &second, "B");
            assert_eq!(keep(&service, &first, "A"), kept_a);
            let mut rows = service.list(ListInput { goal_id: FIRST.into() }).unwrap().vacancies;
            rows.sort_by(|left, right| left.lead.listing_id.cmp(&right.lead.listing_id));
            assert_eq!(rows, [kept_a.clone(), kept_b]);
            let third = detail(&service, &first.read_id, "A").unwrap();
            deny(caller, &service, receiver, &third, "budget_exhausted", expected);
            let repeated = next(&service, &first.read_id).unwrap();
            deny(caller, &service, receiver, &repeated, "already_attempted", expected);
        }
        assert_eq!(
            json!(service.list_pending_sources(ListInput { goal_id: FIRST.into() }).unwrap()),
            json!([pending])
        );
        assert_eq!(read(&entries, caller, entry, FIRST), saved);
        let other = open(&entries, caller, SECOND);
        assert_eq!(read(&entries, caller, other, SECOND), evidence["second"]);
        assert!(service.list(ListInput { goal_id: SECOND.into() }).unwrap().vacancies.is_empty());
        assert_eq!(receiver.checkpoint(receiver.plan.len()).len(), receiver.plan.len());
        Value::Null
    }

    fn cold(caller: &Caller, receiver: &Receiver, evidence: &Value) {
        assert!(receiver.checkpoint(0).is_empty());
        let entries = Entries::default();
        let entry = open_search_entry(&entries, caller, true);
        assert_ne!(json!(entry.to_string()), evidence["entry"]);
        assert_eq!(read(&entries, caller, entry, FIRST), evidence["criteria"]);
        let other = open(&entries, caller, SECOND);
        assert_eq!(read(&entries, caller, other, SECOND), evidence["other"]);
        let service = VacancyService::new(&caller.profile);
        let old_read = evidence["read"].as_str().unwrap();
        let old_review = || ReviewInput { goal_id: FIRST.into(), review_id: evidence["review"].as_str().unwrap().into() };
        assert_eq!(confirm_ordinary(&service, old_review()).unwrap_err().code, "stale_review");
        assert!(!service.dismiss(old_review()).unwrap());
        assert_eq!(next(&service, old_read).unwrap_err().code, "stale_read");
        assert_eq!(detail(&service, old_read, "A").unwrap_err().code, "stale_read");
        assert_eq!(retry(&service, old_read).unwrap_err().code, "stale_read");
        assert_eq!(service.keep(KeepInput {
            goal_id: FIRST.into(), read_id: old_read.into(), listing_id: "A".into(),
        }).unwrap_err().code, "stale_read");
        assert_eq!(json!(service.list(ListInput { goal_id: FIRST.into() }).unwrap().vacancies), json!([evidence["kept"]]));
        assert_eq!(json!(service.list_pending_sources(ListInput { goal_id: FIRST.into() }).unwrap()), json!([evidence["pending"]]));
        let mut working = evidence["criteria"]["criteria"].clone();
        working["internshipOnly"] = json!(true);
        let fresh_review = prepare_from_copy(&service, FIRST, &working);
        fields(&fresh_review, "search", false);
        assert_ne!(fresh_review.review_id, evidence["review"].as_str().unwrap());
        dismiss(&service, &fresh_review);
        assert_eq!(json!(ledger_digest(caller)), evidence["budget"]);
        assert_eq!(count(caller), 1);
        assert!(receiver.checkpoint(0).is_empty());
    }

    fn owned_profile() -> (tempfile::TempDir, String) {
        let root = tempfile::Builder::new().prefix(PREFIX)
            .permissions(fs::Permissions::from_mode(0o700)).tempdir().unwrap();
        let owner = Uuid::new_v4().to_string();
        fs::write(root.path().join("challenge"), &owner).unwrap();
        (root, owner)
    }

    fn visit(root: &Path, owner: &str, stage: &'static str, expected: usize) {
        let completed = root.join("completed");
        assert!(!completed.exists());
        let module = module_path!().split_once("::").unwrap().1;
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", &format!("{module}::visit_open_search_in_a_separate_process"),
                   "--nocapture", "--test-threads=1", "--color=never"])
            .env(STAGE, stage).env(OWNER, owner).current_dir(root).output().unwrap();
        if !output.status.success() || !String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed") {
            forward_diagnostics(stage, &output);
            panic!("open search HTTP child failed");
        }
        assert_eq!(fs::read_to_string(&completed).unwrap(), format!("{stage}:{expected}"));
        fs::remove_file(completed).unwrap();
        let unit = if expected == 1 { "request" } else { "requests" };
        println!("open search HTTP stage {stage}: {expected} {unit}");
    }

    #[test]
    fn next_page_requests_stay_under_the_open_brief() {
        install_diagnostics("parent");
        for (stage, expected) in [("two_pages", 2), ("detail_first", 2), ("retry_second", 3)] {
            let (root, owner) = owned_profile();
            visit(root.path(), &owner, stage, expected);
        }
        let (root, owner) = owned_profile();
        visit(root.path(), &owner, "first_only", 1);
        visit(root.path(), &owner, "cold_after_first", 0);
        println!("open search HTTP complete: 8 requests across four fresh profiles");
    }

    #[test]
    #[ignore = "started by the controlled open-search comparison"]
    fn visit_open_search_in_a_separate_process() {
        let (Ok(stage), Ok(owner)) = (std::env::var(STAGE), std::env::var(OWNER)) else { return };
        let stage = known_stage(&stage).expect("unknown controlled open-search stage");
        install_diagnostics(stage);
        let root = std::env::current_dir().unwrap();
        assert_eq!(root.parent(), Some(std::env::temp_dir().canonicalize().unwrap().as_path()));
        assert!(root.file_name().unwrap().to_string_lossy().starts_with(PREFIX));
        assert_eq!(root.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        Uuid::parse_str(&owner).unwrap();
        assert_eq!(fs::read_to_string(root.join("challenge")).unwrap(), owner);
        let caller = Caller { window: "main".into(), profile: root.join("profile") };
        let plan = match stage {
            "two_pages" => TWO_PAGES,
            "detail_first" => DETAIL_FIRST,
            "retry_second" => RETRY_SECOND,
            "first_only" => FIRST_ONLY,
            "cold_after_first" => COLD,
            _ => panic!("unknown controlled open-search stage"),
        };
        let receiver = Receiver::bind(plan, stage);
        let witness = root.join("original-read.json");
        if stage == "cold_after_first" {
            let evidence = serde_json::from_slice(&fs::read(&witness).unwrap()).unwrap();
            cold(&caller, &receiver, &evidence);
        } else {
            assert!(!caller.profile.exists() && !witness.exists());
            let evidence = fresh(&caller, &receiver, stage);
            if stage == "first_only" {
                fs::write(witness, serde_json::to_vec(&evidence).unwrap()).unwrap();
            }
        }
        let finished = receiver.finish(plan.len());
        if let Err(error) = &finished {
            diagnostic(stage, failure_kind(*error), 0);
        }
        assert_eq!(finished, Ok(plan.len()));
        fs::write(root.join("completed"), format!("{stage}:{}", plan.len())).unwrap();
    }
}
