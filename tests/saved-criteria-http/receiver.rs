// The listener is live for an entire child visit, including the local-only paths.
// A single approval arms it immediately before ordinary confirmation. The
// receiver independently reads the real budget before writing its only reply.
mod counted_http {
    use super::{Caller, Uuid, fixture_page, ledger_path};
    use rusqlite::{Connection, OpenFlags};
    use sha2::{Digest, Sha256};
    use std::{
        collections::BTreeSet,
        io::ErrorKind,
        net::{SocketAddr, TcpListener},
        path::{Path, PathBuf},
        sync::mpsc,
        thread,
        time::Duration,
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
        sync::mpsc as async_mpsc,
    };

    const TARGET: &str = "/api/v1/jobs?q=boulanger+p%C3%A2tissier&limit=5&region=VD&engagement=internship";
    const ORIGINAL: &str = "https://withpanta.com/api/v1/jobs?q=boulanger+p%C3%A2tissier&limit=5&region=VD&engagement=internship";
    const USER_AGENT: &str = concat!(
        "Kareero/",
        env!("CARGO_PKG_VERSION"),
        " (+https://github.com/Ejupi-Labs/kareero-harness)"
    );
    pub(super) const REQUEST_ID: &str = "saved-criteria-fixture";
    const MAX_HEADERS: usize = 4096;
    const IO_LIMIT: Duration = Duration::from_secs(8);

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) enum Failure {
        MissingRequest,
        UnexpectedRequest,
        WrongRequest,
        InvalidLedger,
        Io,
        TimedOut,
        Control,
    }

    #[derive(Clone, PartialEq, Eq)]
    pub(super) struct Debit {
        brief: String,
        started: i64,
    }

    fn read_debit(path: &Path, consent: &str, state: &str) -> Result<Debit, Failure> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|_| Failure::InvalidLedger)?;
        let (actual_consent, brief, operation, started, actual_state, retry_at, count): (
            String,
            String,
            Vec<u8>,
            i64,
            String,
            i64,
            i64,
        ) = db
            .query_row(
                "SELECT consent,brief,operation,started,state,retry_at,\n                 (SELECT count(*) FROM attempts) FROM attempts",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )
            .map_err(|_| Failure::InvalidLedger)?;
        if count != 1
            || actual_consent != consent
            || operation != Sha256::digest(ORIGINAL.as_bytes()).to_vec()
            || Uuid::parse_str(&brief).is_err()
            || started <= 0
            || actual_state != state
            || retry_at != 0
        {
            return Err(Failure::InvalidLedger);
        }
        Ok(Debit { brief, started })
    }

    pub(super) fn settled_debit(caller: &Caller, consent: &str) -> Result<Debit, Failure> {
        read_debit(&ledger_path(caller), consent, "finished")
    }

    struct Approval {
        ledger: PathBuf,
        consent: String,
    }

    enum Control {
        Check {
            expected: usize,
            approval: Option<Approval>,
            answer: mpsc::Sender<Option<Debit>>,
        },
        Finish {
            expected: usize,
        },
    }

    pub(super) struct Receiver {
        commands: async_mpsc::UnboundedSender<Control>,
        worker: thread::JoinHandle<Result<usize, Failure>>,
    }

    impl Receiver {
        pub(super) fn bind() -> Self {
            let listener = panta_source::PantaAccess::bind_saved_criteria_http_receiver().unwrap();
            Self::start(listener)
        }

        fn start(listener: TcpListener) -> Self {
            listener.set_nonblocking(true).unwrap();
            let (commands, incoming) = async_mpsc::unbounded_channel();
            let worker = thread::spawn(move || {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|_| Failure::Io)?
                    .block_on(run(listener, incoming))
            });
            Self { commands, worker }
        }

        fn check(
            &self,
            expected: usize,
            approval: Option<Approval>,
        ) -> Result<Option<Debit>, Failure> {
            let (answer, received) = mpsc::channel();
            self.commands
                .send(Control::Check {
                    expected,
                    approval,
                    answer,
                })
                .map_err(|_| Failure::Control)?;
            received
                .recv_timeout(IO_LIMIT + IO_LIMIT)
                .map_err(|_| Failure::Control)
        }

        pub(super) fn checkpoint(&self, expected: usize) -> Option<Debit> {
            self.check(expected, None).expect("HTTP checkpoint failed")
        }

        pub(super) fn approve(&self, caller: &Caller, consent: &str) {
            let approval = Approval {
                ledger: ledger_path(caller),
                consent: consent.into(),
            };
            assert!(
                self.check(0, Some(approval))
                    .expect("HTTP approval failed")
                    .is_none()
            );
        }

        pub(super) fn finish(self, expected: usize) -> Result<usize, Failure> {
            // A worker that already rejected a request returns that disposition.
            let _ = self.commands.send(Control::Finish { expected });
            self.worker.join().map_err(|_| Failure::Control)?
        }
    }

    fn check_count(actual: usize, expected: usize) -> Result<(), Failure> {
        if actual < expected {
            return Err(Failure::MissingRequest);
        }
        if actual > expected {
            return Err(Failure::UnexpectedRequest);
        }
        Ok(())
    }

    async fn run(
        listener: TcpListener,
        mut incoming: async_mpsc::UnboundedReceiver<Control>,
    ) -> Result<usize, Failure> {
        let address = listener.local_addr().map_err(|_| Failure::Io)?;
        let async_listener = tokio::net::TcpListener::from_std(
            listener.try_clone().map_err(|_| Failure::Io)?,
        )
        .map_err(|_| Failure::Io)?;
        let mut approval = None;
        let mut debit = None;
        let mut completed = 0;
        loop {
            tokio::select! {
                biased;
                arrival = async_listener.accept() => {
                    let (mut socket, _) = arrival.map_err(|_| Failure::Io)?;
                    read_request(&mut socket, address).await?;
                    let allowed: Approval = approval.take().ok_or(Failure::UnexpectedRequest)?;
                    debit = Some(read_debit(&allowed.ledger, &allowed.consent, "in_flight")?);
                    reply_once(&mut socket).await?;
                    completed += 1;
                }
                command = incoming.recv() => {
                    // A direct nonblocking accept also checks the OS backlog at
                    // each barrier, independently of async readiness delivery.
                    match listener.accept() {
                        Err(error) if error.kind() == ErrorKind::WouldBlock => (),
                        Ok(_) => return Err(Failure::UnexpectedRequest),
                        Err(_) => return Err(Failure::Io),
                    }
                    match command.ok_or(Failure::Control)? {
                        Control::Check { expected, approval: next, answer } => {
                            check_count(completed, expected)?;
                            if let Some(next) = next {
                                if completed != 0 || approval.replace(next).is_some() {
                                    return Err(Failure::UnexpectedRequest);
                                }
                            }
                            answer.send(debit.clone()).map_err(|_| Failure::Control)?;
                        }
                        Control::Finish { expected } => {
                            check_count(completed, expected)?;
                            if approval.is_some() {
                                return Err(Failure::MissingRequest);
                            }
                            return Ok(completed);
                        }
                    }
                }
            }
        }
    }

    async fn read_request(socket: &mut TcpStream, address: SocketAddr) -> Result<(), Failure> {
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
                    return validate_request(&headers[..end], address);
                }
            }
        })
        .await
        .map_err(|_| Failure::TimedOut)?
    }

    fn validate_request(bytes: &[u8], address: SocketAddr) -> Result<(), Failure> {
        let mut lines = std::str::from_utf8(bytes)
            .map_err(|_| Failure::WrongRequest)?
            .split("\r\n");
        if lines.next() != Some(format!("GET {TARGET} HTTP/1.1").as_str()) {
            return Err(Failure::WrongRequest);
        }
        // Only ordinary HTTP metadata for this request may cross the boundary.
        let mut names = BTreeSet::new();
        for line in lines {
            let (name, value) = line.split_once(':').ok_or(Failure::WrongRequest)?;
            let name = name.to_ascii_lowercase();
            if !names.insert(name.clone()) {
                return Err(Failure::WrongRequest);
            }
            let value = value.trim();
            let allowed = match name.as_str() {
                "host" => value == address.to_string(),
                "accept" => value == "application/json",
                "user-agent" => value == USER_AGENT,
                "content-length" => value == "0",
                "connection" => matches!(value, "close" | "keep-alive"),
                _ => false,
            };
            if !allowed {
                return Err(Failure::WrongRequest);
            }
        }
        if !["host", "accept", "user-agent"]
            .iter()
            .all(|name| names.contains(*name))
        {
            return Err(Failure::WrongRequest);
        }
        Ok(())
    }

    async fn reply_once(socket: &mut TcpStream) -> Result<(), Failure> {
        let body = serde_json::to_vec(&fixture_page()).map_err(|_| Failure::Io)?;
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-Request-ID: {REQUEST_ID}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len(),
        );
        tokio::time::timeout(IO_LIMIT, async {
            socket.write_all(header.as_bytes()).await.map_err(|_| Failure::Io)?;
            socket.write_all(&body).await.map_err(|_| Failure::Io)?;
            socket.shutdown().await.map_err(|_| Failure::Io)?;
            // The one exchange is complete when the peer has closed as well.
            // An additional byte on this connection cannot evade the count.
            let mut extra = [0u8; 1];
            if socket.read(&mut extra).await.map_err(|_| Failure::Io)? != 0 {
                return Err(Failure::UnexpectedRequest);
            }
            Ok(())
        })
        .await
        .map_err(|_| Failure::TimedOut)?
    }

    // Exercise the same physical receiver independently from the application
    // service. The miniature ledger below has only its required synthetic row.
    fn receiver_test() -> (tempfile::TempDir, Receiver, SocketAddr) {
        let root = tempfile::tempdir().unwrap();
        let ledger = root.path().join("receiver-synthetic.sqlite3");
        let db = Connection::open(&ledger).unwrap();
        db.execute_batch(
            "CREATE TABLE attempts (consent TEXT, brief TEXT, operation BLOB,
             started INTEGER, state TEXT, retry_at INTEGER);",
        )
        .unwrap();
        let consent = Uuid::new_v4().to_string();
        db.execute(
            "INSERT INTO attempts VALUES (?1,?2,?3,1,'in_flight',0)",
            rusqlite::params![
                consent,
                Uuid::new_v4().to_string(),
                Sha256::digest(ORIGINAL.as_bytes()).to_vec(),
            ],
        )
        .unwrap();
        drop(db);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let receiver = Receiver::start(listener);
        assert!(
            receiver
                .check(0, Some(Approval { ledger, consent }))
                .unwrap()
                .is_none()
        );
        (root, receiver, address)
    }

    fn raw_request(address: SocketAddr, method: &str, target: &str) -> Vec<u8> {
        use std::{
            io::{Read, Write},
            net::{Shutdown, TcpStream},
        };
        let mut socket = TcpStream::connect_timeout(&address, IO_LIMIT).unwrap();
        socket.set_read_timeout(Some(IO_LIMIT)).unwrap();
        socket.set_write_timeout(Some(IO_LIMIT)).unwrap();
        write!(
            socket,
            "{method} {target} HTTP/1.1\r\nHost: {address}\r\nAccept: application/json\r\nUser-Agent: {USER_AGENT}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let _ = socket.shutdown(Shutdown::Write);
        let mut reply = Vec::new();
        match socket.read_to_end(&mut reply) {
            Ok(_) => (),
            Err(error) if error.kind() == ErrorKind::ConnectionReset => (),
            Err(_) => panic!("receiver self-test read failed"),
        }
        reply
    }

    #[test]
    fn rejects_missing_request() {
        let (_root, receiver, _) = receiver_test();
        assert_eq!(receiver.finish(1), Err(Failure::MissingRequest));
        println!("saved criteria HTTP receiver rejected missing request");
    }

    #[test]
    fn rejects_extra_request() {
        let (_root, receiver, address) = receiver_test();
        let first = raw_request(address, "GET", TARGET);
        assert!(first.starts_with(b"HTTP/1.1 200 OK\r\n"));
        assert!(receiver.checkpoint(1).is_some());
        assert!(raw_request(address, "GET", TARGET).is_empty());
        assert_eq!(receiver.finish(1), Err(Failure::UnexpectedRequest));
        println!("saved criteria HTTP receiver rejected extra request");
    }

    #[test]
    fn rejects_wrong_method_or_target() {
        for (method, target) in [("POST", TARGET), ("GET", "/api/v1/jobs?q=wrong")] {
            let (_root, receiver, address) = receiver_test();
            assert!(raw_request(address, method, target).is_empty());
            assert_eq!(receiver.finish(1), Err(Failure::WrongRequest));
        }
        println!("saved criteria HTTP receiver rejected wrong method and target");
    }
}
