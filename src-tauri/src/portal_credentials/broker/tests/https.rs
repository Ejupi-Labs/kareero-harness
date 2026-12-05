use super::*;
use std::io::{BufRead, BufReader};
use std::net::{Ipv4Addr, SocketAddr};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

#[derive(Deserialize)]
struct TestAddress {
    port: u16,
    certificate: String,
}

struct HttpsReceiver {
    child: Child,
    origin: String,
    runtime: tokio::runtime::Runtime,
    client: reqwest::Client,
}

impl HttpsReceiver {
    fn open() -> Self {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/portal-credentials/owned-https.mjs");
        let mut child = Command::new("node")
            .arg(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("launch the owned HTTPS receiver");
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let address: TestAddress =
            serde_json::from_str(&line).expect("receiver returned a public certificate");
        let client = reqwest::Client::builder()
            .use_native_tls()
            .add_root_certificate(
                reqwest::Certificate::from_pem(address.certificate.as_bytes()).unwrap(),
            )
            .resolve(
                "careers.example.test",
                SocketAddr::from((Ipv4Addr::LOCALHOST, address.port)),
            )
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .http1_only()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        Self {
            child,
            client,
            origin: format!("https://careers.example.test:{}", address.port),
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap(),
        }
    }

    fn post(
        &self,
        route: &str,
        intent: &Intent,
        password: &[u8],
    ) -> std::result::Result<reqwest::StatusCode, reqwest::Error> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Request<'a> {
            attempt_ref: &'a str,
            account: &'a str,
            realm: &'a str,
            password: &'a str,
        }
        let input = Request {
            attempt_ref: &intent.attempt_ref,
            account: &intent.identity.account,
            realm: intent.identity.realm.key(),
            password: std::str::from_utf8(password).unwrap(),
        };
        self.runtime.block_on(async {
            let response = self
                .client
                .post(format!("{}{route}", self.origin))
                .header("origin", &self.origin)
                .json(&input)
                .send()
                .await?;
            Ok(response.status())
        })
    }

    fn read(&self, path: &str) -> Value {
        self.runtime.block_on(async {
            self.client
                .get(format!("{}{path}", self.origin))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json::<Value>()
                .await
                .unwrap()
        })
    }
}

impl Drop for HttpsReceiver {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct TestPort<'a> {
    receiver: &'a HttpsReceiver,
    profile: &'a Path,
    intent: &'a Intent,
    filled: Option<Zeroizing<Vec<u8>>>,
}

impl Browser for TestPort<'_> {
    fn preflight(&mut self, frame: &Preflight<'_>) -> Result<ReadyFrame> {
        let wire = serde_json::to_value(frame).unwrap();
        assert_eq!(wire["identity"]["origin"], self.receiver.origin);
        assert!(wire.get("password").is_none());
        Ok(serde_json::from_value(json!({
            "type": "credential_ready", "sessionId": wire["sessionId"],
            "seq": wire["seq"], "actionId": wire["actionId"], "readyRef": fresh(),
        }))
        .unwrap())
    }

    fn fill(&mut self, frame: CredentialFrame<'_>) -> Result<FillResult> {
        let persisted = Store::open(self.profile, false)?
            .unwrap()
            .attempt(&self.intent.attempt_ref)?
            .unwrap();
        assert_eq!(persisted.phase, Phase::FillClaimed);
        let receipt = json!({
            "type": "credential_result", "sessionId": frame.session().session_id,
            "seq": frame.seq(), "actionId": frame.action_id(), "outcome": "filled"
        });
        let mut wire = Zeroizing::new(Vec::new());
        frame
            .write_native(&mut *wire)
            .map_err(|_| Failure::Uncertain)?;
        let decoded: PasswordFrame<'_> =
            serde_json::from_slice(&wire[4..]).map_err(|_| Failure::Uncertain)?;
        self.filled = Some(Zeroizing::new(decoded.password.as_bytes().to_vec()));
        Ok(serde_json::from_value(receipt).unwrap())
    }

    fn activate_registration(&mut self, _: &Dispatch, attempt: &str) -> Result<Activation> {
        assert_eq!(attempt, self.intent.attempt_ref);
        assert_eq!(
            Store::open(self.profile, false)?
                .unwrap()
                .attempt(attempt)?
                .unwrap()
                .phase,
            Phase::ActivationClaimed
        );
        let password = self.filled.take().ok_or(Failure::Conflict)?;
        assert!(
            self.receiver
                .post("/register", self.intent, &password)
                .is_err()
        );
        Ok(Activation::Uncertain)
    }
}

#[test]
#[ignore = "uses the isolated Windows keychain and a trusted loopback TLS receiver with Node and pwsh"]
fn owned_https_lost_registration_ack_and_person_sign_in() {
    let owned = OwnedRun::new();
    let live = broker(&owned);
    let receiver = HttpsReceiver::open();
    let identity = Identity {
        origin: receiver.origin.clone(),
        ..identity()
    };
    let signup = intent(Purpose::Registration, identity.clone());
    let first_session = session();
    let staged = live
        .stage_registration(
            &grant(
                &signup,
                Operation::GenerateStageAndRetain,
                Access::Delegated,
            ),
            &signup,
            &first_session,
            Policy::uniform(Decision::Delegable),
            PasswordRule::DefaultStrong,
        )
        .unwrap();
    let credential = staged.credential;
    let profile = live.vault.profile.clone();
    let mut transport = TestPort {
        receiver: &receiver,
        profile: &profile,
        intent: &signup,
        filled: None,
    };
    let mut fill = dispatch(&signup, &first_session);
    fill.form.destination = format!("{}/register", receiver.origin);
    assert_eq!(
        live.fill(
            &grant(&signup, Operation::FillRegistration, Access::Delegated),
            &mut transport,
            &signup,
            &credential,
            &fill
        )
        .unwrap()
        .phase,
        Phase::Filled
    );
    let mut activate = Dispatch {
        seq: fill.seq + 2,
        action_id: fresh(),
        ..fill.clone()
    };
    activate.form.witness_ref = fresh();
    assert_eq!(
        live.activate_registration(
            &grant(&signup, Operation::ActivateRegistration, Access::Delegated),
            &mut transport,
            &signup,
            &credential,
            &activate
        )
        .unwrap()
        .phase,
        Phase::Uncertain
    );
    drop(live);
    let recovered = broker(&owned);
    assert_eq!(recovered.status(&signup).unwrap().phase, Phase::Uncertain);
    assert!(
        recovered
            .activate_registration(
                &grant(&signup, Operation::ActivateRegistration, Access::Delegated),
                &mut transport,
                &signup,
                &credential,
                &activate
            )
            .is_err()
    );
    let receipt = receiver.read("/registration-receipt");
    assert_eq!(receipt["attemptRef"], signup.attempt_ref);
    assert_eq!(receipt["account"], identity.account);
    assert_eq!(receipt["realm"], identity.realm.key());
    let evidence = RegistrationEvidence {
        attempt_ref: signup.attempt_ref.clone(),
        identity: identity.clone(),
        evidence_ref: receipt["evidenceRef"].as_str().unwrap().to_owned(),
    };
    assert_eq!(
        recovered
            .reconcile_registration(
                &grant(&signup, Operation::ReconcileRegistration, Access::Delegated),
                &signup,
                &fresh(),
                evidence,
            )
            .unwrap()
            .phase,
        Phase::Confirmed
    );

    let login = intent(Purpose::SignIn, identity);
    let mut login_form = dispatch(&login, &session());
    login_form.form.destination = format!("{}/sign-in", receiver.origin);
    let mut login_port = TestPort {
        receiver: &receiver,
        profile: &profile,
        intent: &login,
        filled: None,
    };
    assert_eq!(
        recovered
            .fill(
                &grant(&login, Operation::FillSignIn, Access::Person),
                &mut login_port,
                &login,
                &credential,
                &login_form
            )
            .unwrap()
            .phase,
        Phase::Filled
    );
    // Filling the bound login field did not submit the form. The person chooses the normal action.
    assert_eq!(
        receiver.read("/fixture-counts"),
        json!({ "registrations": 1, "signIns": 0 })
    );
    let password = login_port.filled.take().unwrap();
    assert!(
        receiver
            .post("/sign-in", &login, &password)
            .unwrap()
            .is_success()
    );
    assert_eq!(
        receiver.read("/fixture-counts"),
        json!({ "registrations": 1, "signIns": 1 })
    );
    let slot = owned.entry(&credential.credential_ref).slot.unwrap();
    assert!(
        recovered
            .vault
            .remove(
                &credential.credential_ref,
                credential.credential_revision,
                &fresh()
            )
            .unwrap()
            .is_none()
    );
    assert!(
        entry_secret(&recovered.vault.keychain, &slot)
            .unwrap()
            .is_none()
    );
}
