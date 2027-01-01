use super::*;
use kareero_lib::campaign::application_channel;
use kareero_lib::campaign::browser::{
    Review as CampaignBrowserReview, Selection as CampaignBrowserSelection,
};
use kareero_lib::campaign::retained_browser::{self, Admission, Lease, Observation, automatic};
use kareero_lib::goal_store::GoalStore;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::ffi::{OsStr, OsString, c_void};
use std::fs::{self, File, OpenOptions};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId,
    PIPE_NOWAIT, PIPE_REJECT_REMOTE_CLIENTS, PIPE_WAIT, PeekNamedPipe, SetNamedPipeHandleState,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use winreg::RegKey;
use winreg::enums::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, KEY_WRITE,
    REG_CREATED_NEW_KEY,
};

const REGISTRY: &str =
    r"Software\Google\Chrome\NativeMessagingHosts\com.ejupilabs.kareero.browser_session";
const WINDOW: Duration = Duration::from_secs(60);
const PE_LIMIT: u64 = 150 * 1024 * 1024;

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Manifest {
    name: String,
    description: String,
    path: PathBuf,
    #[serde(rename = "type")]
    protocol: String,
    allowed_origins: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Receipt {
    version: u8,
    operation_id: Uuid,
    goal_id: String,
    origin: String,
    url: String,
    adapter: String,
    status: Outcome,
    listings: Vec<Listing>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ReaderReceipt {
    version: u8,
    operation_id: Uuid,
    goal_id: Uuid,
    attached_page: String,
    source: reader::Source,
    observation: Frame,
    #[serde(default, skip_serializing_if = "reader::is_false")]
    offer_rules: bool,
}

struct Installed {
    image: PathBuf,
    launcher: PathBuf,
    data: PathBuf,
}

fn regular(path: &Path) -> io::Result<fs::Metadata> {
    let entry = fs::symlink_metadata(path)?;
    if !entry.is_file() || entry.file_attributes() & 0x400 != 0 {
        return Err(invalid());
    }
    Ok(entry)
}

fn directory(path: &Path) -> io::Result<()> {
    let entry = fs::symlink_metadata(path)?;
    if !entry.is_dir() || entry.file_attributes() & 0x400 != 0 {
        return Err(invalid());
    }
    Ok(())
}

fn read_local(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    if regular(path)?.len() > limit {
        return Err(invalid());
    }
    let mut buffer = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut buffer)?;
    if buffer.len() as u64 > limit {
        return Err(invalid());
    }
    Ok(buffer)
}

fn same_path(left: &Path, right: &Path) -> io::Result<bool> {
    Ok(fs::canonicalize(left)? == fs::canonicalize(right)?)
}

fn sha(path: &Path, maximum: u64) -> io::Result<(u64, String)> {
    let size = regular(path)?.len();
    if size > maximum {
        return Err(invalid());
    }
    let mut digest = Sha256::new();
    let mut file = File::open(path)?;
    let count = io::copy(&mut (&mut file).take(maximum + 1), &mut digest)?;
    if count != size {
        return Err(invalid());
    }
    Ok((count, format!("{:x}", digest.finalize())))
}

impl Installed {
    fn open() -> io::Result<Self> {
        let image = std::env::current_exe()?;
        let release = image.parent().ok_or_else(invalid)?;
        let releases = release.parent().ok_or_else(invalid)?;
        let root = releases.parent().ok_or_else(invalid)?;
        let local = dirs::data_local_dir().ok_or_else(invalid)?;
        for path in [root, releases, release] {
            directory(path)?;
        }
        let launcher = root.join("kareero-cli.exe");
        if !fs::canonicalize(root)?.starts_with(fs::canonicalize(&local)?)
            || releases.file_name() != Some(OsStr::new("releases"))
            || image.file_name() != Some(OsStr::new("kareero-cli.exe"))
            || read_local(&root.join(".kareero-installation"), 128)?
                != b"Kareero Windows installation v1\n"
        {
            return Err(invalid());
        }
        let installation: Value =
            serde_json::from_slice(&read_local(&root.join("active.json"), 12000)?)?;
        let active = &installation["active"];
        let (size, payload_sha) = sha(&image, PE_LIMIT)?;
        if active["revision"]
            .as_str()
            .and_then(|revision| release.file_name().map(|name| name == revision))
            != Some(true)
            || active["platform"] != "windows-arm64"
            || active["cli"]["bytes"].as_u64() != Some(size)
            || active["cli"]["sha256"].as_str() != Some(&payload_sha)
            || installation["launcherSha256"].as_str() != Some(&sha(&launcher, 32 * 1024 * 1024)?.1)
        {
            return Err(invalid());
        }
        Ok(Self {
            image,
            launcher,
            data: local.join(env!("KAREERO_DESKTOP_IDENTIFIER")),
        })
    }

    fn manifest_path(&self) -> PathBuf {
        self.data.join("browser-session").join("native-host.json")
    }

    fn result_directory(&self) -> io::Result<PathBuf> {
        directory(&self.data)?;
        let pocket = self.manifest_path();
        let pocket = pocket.parent().ok_or_else(invalid)?;
        directory(pocket)?;
        Ok(pocket.join("observations"))
    }

    fn keep_receipt(&self, receipt: &Receipt) -> io::Result<()> {
        self.keep_observation(receipt.operation_id, "json", receipt)
    }

    fn keep_observation(
        &self,
        id: Uuid,
        extension: &str,
        receipt: &impl Serialize,
    ) -> io::Result<()> {
        let path = self.result_directory()?;
        ensure_directory(&path)?;
        let mut file = tempfile::NamedTempFile::new_in(&path)?;
        serde_json::to_writer(&mut file, receipt)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(path.join(format!("{id}.{extension}")))?;
        Ok(())
    }

    fn reader_receipt(&self, id: &str) -> io::Result<ReaderReceipt> {
        let operation = Uuid::parse_str(id).map_err(|_| invalid())?;
        if !reader::uuid4(operation) || operation.to_string() != id {
            return Err(invalid());
        }
        let path = self.result_directory()?;
        directory(&path)?;
        let saved: ReaderReceipt = serde_json::from_slice(&read_local(
            &path.join(format!("{operation}.reader.json")),
            2 * MAX_FRAME as u64,
        )?)?;
        if saved.operation_id != operation
            || saved.version != 2
            || !reader::uuid4(saved.goal_id)
            || !saved.source.valid()
            || !saved.source.initial(&saved.attached_page)
        {
            return Err(invalid());
        }
        reader::checked(
            &saved.observation,
            operation,
            saved.goal_id,
            &saved.source,
            &saved.attached_page,
            saved.offer_rules,
        )?;
        Ok(saved)
    }

    fn receipt(&self, id: &str) -> io::Result<Receipt> {
        let id = Uuid::parse_str(id)
            .map_err(|_| invalid())
            .and_then(|parsed| {
                (parsed.to_string() == id && parsed.get_version() == Some(uuid::Version::Random))
                    .then_some(parsed)
                    .ok_or_else(invalid)
            })?;
        let path = self.result_directory()?;
        directory(&path)?;
        let saved: Receipt = serde_json::from_slice(&read_local(
            &path.join(format!("{id}.json")),
            MAX_FRAME as u64 + 2048,
        )?)?;
        if saved.operation_id != id
            || saved.version != 1
            || saved.adapter != "visible-job-posting"
            || !on_origin(&saved.url, &saved.origin)
            || !matches!(saved.status, Outcome::Ok | Outcome::Partial)
        {
            return Err(invalid());
        }
        let Receipt {
            version,
            operation_id,
            goal_id,
            origin,
            url,
            adapter,
            status,
            listings,
        } = saved;
        let (status, listings) = checked_result(
            Frame::Result {
                version,
                sequence: 1,
                outcome: status,
                url: Some(url.clone()),
                listings,
            },
            1,
            &url,
            &origin,
            false,
        )?;
        Ok(Receipt {
            version,
            operation_id,
            goal_id,
            origin,
            url,
            adapter,
            status,
            listings,
        })
    }

    fn registration(&self) -> io::Result<Option<Manifest>> {
        let path = self.manifest_path();
        let mut current = false;
        for (hive, view) in [
            (HKEY_CURRENT_USER, KEY_WOW64_32KEY),
            (HKEY_CURRENT_USER, KEY_WOW64_64KEY),
            (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
            (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
        ] {
            let key = match RegKey::predef(hive).open_subkey_with_flags(REGISTRY, KEY_READ | view) {
                Ok(key) => key,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            let registered: OsString = key.get_value("")?;
            if hive != HKEY_CURRENT_USER || Path::new(&registered) != path {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            if view == KEY_WOW64_32KEY {
                current = true;
            } else if !current {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
        }
        if !current {
            return Ok(None);
        }
        directory(&self.data)?;
        directory(path.parent().ok_or_else(invalid)?)?;
        let manifest: Manifest = serde_json::from_slice(&read_local(&path, 8192)?)?;
        if manifest.name != HOST
            || manifest.description != "Kareero browser session"
            || manifest.protocol != "stdio"
            || manifest.path != self.launcher
            || manifest.allowed_origins.len() != 1
            || !extension_origin(&manifest.allowed_origins[0])
        {
            return Err(invalid());
        }
        Ok(Some(manifest))
    }

    fn lock_pairing(&self) -> io::Result<File> {
        ensure_directory(&self.data)?;
        let manifest = self.manifest_path();
        let pocket = manifest.parent().ok_or_else(invalid)?;
        ensure_directory(pocket)?;
        let path = pocket.join("registration.lock");
        if path.exists() {
            regular(&path)?;
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        lock.try_lock()?;
        Ok(lock)
    }

    fn pair(&self, id: &str) -> io::Result<()> {
        let origin = format!("chrome-extension://{id}/");
        if !extension_origin(&origin) {
            return Err(invalid());
        }
        if let Some(existing) = self.registration()? {
            return (registered_extension_id(&existing) == Some(id))
                .then_some(())
                .ok_or_else(|| io::ErrorKind::PermissionDenied.into());
        }
        let _lock = self.lock_pairing()?;
        if let Some(existing) = self.registration()? {
            return (existing.allowed_origins == [origin])
                .then_some(())
                .ok_or_else(|| io::ErrorKind::PermissionDenied.into());
        }
        let path = self.manifest_path();
        ensure_directory(&self.data)?;
        ensure_directory(path.parent().ok_or_else(invalid)?)?;
        let expected = Manifest {
            name: HOST.into(),
            description: "Kareero browser session".into(),
            path: self.launcher.clone(),
            protocol: "stdio".into(),
            allowed_origins: vec![origin],
        };
        let bytes = serde_json::to_vec(&expected)?;
        match read_local(&path, 8192) {
            Ok(existing) if existing == bytes => {}
            Ok(_) => return Err(io::ErrorKind::PermissionDenied.into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let mut manifest =
                    tempfile::NamedTempFile::new_in(path.parent().ok_or_else(invalid)?)?;
                manifest.write_all(&bytes)?;
                manifest.as_file().sync_all()?;
                manifest.persist_noclobber(&path)?;
            }
            Err(error) => return Err(error),
        }
        let (key, disposition) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey_with_flags(REGISTRY, KEY_READ | KEY_WRITE | KEY_WOW64_32KEY)?;
        if disposition != REG_CREATED_NEW_KEY {
            // Preserve a registration which arrived while preparing our owned file.
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        key.set_value("", &path.as_os_str())?;
        if self.registration()?.as_ref() != Some(&expected) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }

    fn unpair(&self, expected: Option<&str>) -> io::Result<()> {
        if self.registration()?.is_none() {
            return Ok(());
        }
        let _lock = self.lock_pairing()?;
        let Some(registration) = self.registration()? else {
            return Ok(());
        };
        if expected.is_some_and(|id| registered_extension_id(&registration) != Some(id)) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let current = RegKey::predef(HKEY_CURRENT_USER);
        let key = current.open_subkey_with_flags(REGISTRY, KEY_READ | KEY_WOW64_32KEY)?;
        let value: OsString = key.get_value("")?;
        let info = key.query_info()?;
        if info.sub_keys != 0 || info.values != 1 || Path::new(&value) != self.manifest_path() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        drop(key);
        current.delete_subkey_with_flags(REGISTRY, KEY_WOW64_32KEY)?;
        if self.registration()?.is_some() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        fs::remove_file(self.manifest_path())
    }
}

fn ensure_directory(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => directory(path),
        Err(error) => Err(error),
    }
}

fn extension_origin(value: &str) -> bool {
    value
        .strip_prefix("chrome-extension://")
        .and_then(|id| id.strip_suffix('/'))
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|c| (b'a'..=b'p').contains(&c)))
}

fn registered_extension_id(manifest: &Manifest) -> Option<&str> {
    manifest
        .allowed_origins
        .first()?
        .strip_prefix("chrome-extension://")?
        .strip_suffix('/')
}

fn native_arguments(arguments: &[OsString]) -> Option<&str> {
    let origin = arguments.first()?.to_str()?;
    if !extension_origin(origin) || arguments.len() != 2 {
        return None;
    }
    let parent = arguments[1].to_str()?.strip_prefix("--parent-window=")?;
    if parent.is_empty()
        || !parent.bytes().all(|byte| byte.is_ascii_digit())
        || parent.parse::<u64>().is_err()
    {
        return None;
    }
    Some(origin)
}

pub(crate) fn handle(arguments: &[OsString]) -> Option<std::process::ExitCode> {
    let native = arguments
        .first()
        .and_then(|arg| arg.to_str())
        .is_some_and(|arg| arg.starts_with("chrome-extension://"));
    if !native && arguments.first() != Some(&OsString::from("browser-session")) {
        return None;
    }
    let result = Installed::open().and_then(|installed| {
        if native {
            relay(&installed, native_arguments(arguments).ok_or_else(invalid)?)
        } else {
            command(&installed, &arguments[1..])
        }
    });
    if result.is_err() && !native {
        eprintln!("Kareero browser session unavailable or the request could not be verified.");
    }
    Some(if result.is_ok() {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    })
}

fn command(installed: &Installed, arguments: &[OsString]) -> io::Result<()> {
    match arguments {
        [verb, extension] if verb == "pair" => {
            installed.pair(extension.to_str().ok_or_else(invalid)?)?;
            println!("{}", json!({"status":"paired"}));
            Ok(())
        }
        [verb] if verb == "unpair" => {
            installed.unpair(None)?;
            println!("{}", json!({"status":"unpaired"}));
            Ok(())
        }
        [verb, id] if verb == "unpair" => {
            installed.unpair(Some(id.to_str().ok_or_else(invalid)?))?;
            println!("{}", json!({"status":"unpaired"}));
            Ok(())
        }
        [verb] if verb == "goals" => {
            let page = GoalStore::new(&installed.data)
                .list_saved_goals(None)
                .map_err(|_| invalid())?;
            println!("{}", serde_json::to_string(&page)?);
            Ok(())
        }
        [verb, after] if verb == "goals" => {
            let after = after.to_str().ok_or_else(invalid)?;
            let page = GoalStore::new(&installed.data)
                .list_saved_goals(Some(after))
                .map_err(|_| invalid())?;
            println!("{}", serde_json::to_string(&page)?);
            Ok(())
        }
        [verb] if verb == "status" => {
            let registration = installed.registration()?;
            let status = match registration.as_ref().and_then(registered_extension_id) {
                Some(id) => json!({"status":"paired","extensionId":id}),
                None => json!({"status":"unpaired"}),
            };
            println!("{status}");
            Ok(())
        }
        [verb] if verb == "read-retained" => drive_retained(installed),
        [verb] if verb == "read-approved" => drive_automatic(installed),
        [verb, id] if verb == "receipt" => {
            println!(
                "{}",
                serde_json::to_string(&installed.receipt(id.to_str().ok_or_else(invalid)?)?)?
            );
            Ok(())
        }
        [verb, goal, origin] if verb == "read" => drive(installed, goal, origin, None, None),
        [verb, goal] if verb == "read-configured" || verb == "probe-configured" => {
            drive_configured(installed, goal, verb == "probe-configured")
        }
        [verb, id] if verb == "reader-receipt" => {
            let saved = installed.reader_receipt(id.to_str().ok_or_else(invalid)?)?;
            println!("{}", serde_json::to_string(&saved)?);
            Ok(())
        }
        [verb, goal, origin, destination] if verb == "read" => drive(
            installed,
            goal,
            origin,
            Some(destination.to_str().ok_or_else(invalid)?),
            None,
        ),
        [
            verb,
            campaign,
            revision,
            observation,
            posting,
            vacancy,
            packet,
        ] if verb == "attach-campaign" => attach_campaign(
            installed,
            campaign,
            revision,
            observation,
            posting,
            vacancy,
            packet,
        ),
        [verb, goal, origin, url, attempt] if verb == "observe-portal-receipt" => {
            observe_portal_receipt(installed, goal, origin, url, attempt)
        }
        [verb] if verb == "review-application-channel" => {
            let result = application_channel::review(&installed.data, io::stdin().lock())
                .map_err(|_| invalid())?;
            write_channel_result(&result)
        }
        [verb] if verb == "application-channel-status" => {
            let result = application_channel::status(&installed.data, io::stdin().lock())
                .map_err(|_| invalid())?;
            write_channel_result(&result)
        }
        [verb] if verb == "inspect-application-form" => drive_application_form(installed),
        [verb] if verb == "deliver-reviewed-application" => drive_reviewed_application(installed),
        _ => Err(invalid()),
    }
}

fn drive_reviewed_application(installed: &Installed) -> io::Result<()> {
    use kareero_lib::reviewed_application::{self as delivery, Selection};
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let selection: Selection = read_packet(&mut input)?;
    let route = match delivery::hosted_route(&installed.data, &selection) {
        Ok(route) => route,
        Err(refusal) => return super::application_delivery::refuse(&mut output, refusal),
    };
    let page = delivery::lever_page(&route.page_url).map_err(|_| invalid())?;
    // No tab is asked for when its address could not be compared.
    if let Err(stop) = delivery::check_saved_address(&route.page_url) {
        return super::application_delivery::refuse(&mut output, stop);
    }
    let origin = page.origin().ascii_serialization();
    let registration = installed.registration()?.ok_or_else(invalid)?;
    let mut pipe = Pipe::server(&pipe_name(&installed.data, &origin)?)?;
    pipe.accept(&installed.image)?;
    let Frame::Hello {
        version: 1,
        origin: attached,
        url,
    } = read_frame(&mut pipe)?
    else {
        return Err(invalid());
    };
    if attached != origin || installed.registration()?.as_ref() != Some(&registration) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // Another page of the same site: say so before the session ends.
    if url != route.page_url {
        return super::application_delivery::refuse(&mut output, delivery::HostStop::OtherPage);
    }
    let session_id = Uuid::new_v4();
    let expiry = super::portal::utc_ms() + 85_000;
    pipe.restore_deadline(Instant::now() + Duration::from_secs(85));
    let mut hasher = Sha256::new();
    hasher.update(format!(
        "kareero-reviewed-application-tab-v1\0{session_id}\0{}",
        route.page_url
    ));
    let selection_digest = format!("{:x}", hasher.finalize());
    let mut client = super::portal::Client::begin_hosted(
        &mut pipe,
        &origin,
        session_id,
        expiry,
        selection_digest,
    )?;
    super::application_delivery::drive(
        &installed.data,
        selection,
        &route,
        session_id,
        expiry,
        &mut client,
        (&mut input, &mut output),
    )
}

fn attach_campaign(
    installed: &Installed,
    campaign: &OsStr,
    revision: &OsStr,
    observation: &OsStr,
    posting: &OsStr,
    vacancy: &OsStr,
    packet: &OsStr,
) -> io::Result<()> {
    let uuid =
        |value: &OsStr| Uuid::parse_str(value.to_str().ok_or_else(invalid)?).map_err(|_| invalid());
    let revision = revision
        .to_str()
        .ok_or_else(invalid)?
        .parse::<i64>()
        .map_err(|_| invalid())?;
    let selection = CampaignBrowserSelection {
        version: 1,
        campaign_id: uuid(campaign)?,
        expected_revision: revision,
        operation_id: uuid(observation)?,
        verification_id: uuid(posting)?,
        vacancy_id: vacancy.to_str().ok_or_else(invalid)?.to_owned(),
        packet_operation_id: uuid(packet)?,
    };
    let review = kareero_lib::campaign::browser::review(&installed.data, selection.clone())
        .map_err(|_| invalid())?;
    println!(
        "{}",
        json!({"status":"campaign_browser_review","review":review})
    );
    drive(
        installed,
        OsStr::new(&review.goal_id.to_string()),
        OsStr::new(&review.browser_origin),
        None,
        Some((&selection, &review)),
    )
}

fn observe_portal_receipt(
    installed: &Installed,
    goal: &OsStr,
    origin: &OsStr,
    url: &OsStr,
    attempt: &OsStr,
) -> io::Result<()> {
    let goal = goal.to_str().ok_or_else(invalid)?;
    let origin = origin.to_str().ok_or_else(invalid)?;
    let url = url.to_str().ok_or_else(invalid)?;
    let attempt = Uuid::parse_str(attempt.to_str().ok_or_else(invalid)?).map_err(|_| invalid())?;
    if !on_origin(url, origin)
        || attempt.get_version_num() != 4
        || installed.registration()?.is_none()
    {
        return Err(invalid());
    }
    let goal_entry = GoalStore::new(&installed.data)
        .get_existing_goal(goal)
        .map_err(|_| invalid())?;
    println!(
        "{}",
        json!({"status":"review","goalId":goal,"goalTitle":goal_entry.title,"readReceiptAt":url,"attemptId":attempt})
    );
    eprintln!("Type yes, then attach the status page to read the receipt.");
    let mut answer = String::new();
    std::io::BufRead::read_line(&mut io::stdin().lock(), &mut answer)?;
    if answer.trim() != "yes" {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut pipe = Pipe::server(&pipe_name(&installed.data, origin)?)?;
    println!("{}", json!({"status":"waiting_for_tab"}));
    io::stdout().flush()?;
    pipe.accept(&installed.image)?;
    let Frame::Hello {
        version: 1,
        origin: attached,
        url: current,
    } = read_frame(&mut pipe)?
    else {
        return Err(invalid());
    };
    if attached != origin || current != url {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut worker = super::portal::Client::begin(
        &mut pipe,
        origin,
        Uuid::new_v4(),
        1,
        super::portal::utc_ms() + 30_000,
        None,
    )?;
    let observed = worker.receipt(url, attempt, super::portal::utc_ms() + 15_000)?;
    println!(
        "{}",
        json!({"status":if observed.is_some() {"receipt_observed"} else {"unavailable"},
        "goalId":goal,"attemptId":attempt,"receiptId":observed})
    );
    Ok(())
}

fn drive(
    installed: &Installed,
    goal: &OsStr,
    origin: &OsStr,
    destination: Option<&str>,
    campaign: Option<(&CampaignBrowserSelection, &CampaignBrowserReview)>,
) -> io::Result<()> {
    let goal = goal.to_str().ok_or_else(invalid)?;
    let origin = origin.to_str().ok_or_else(invalid)?;
    let expected_page = campaign.map(|(_, review)| review.posting.source_url.as_str());
    let check_review = || -> io::Result<()> {
        if let Some((selection, expected)) = campaign {
            let current =
                kareero_lib::campaign::browser::review(&installed.data, selection.clone())
                    .map_err(|_| invalid())?;
            if current.review_digest != expected.review_digest {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
        }
        Ok(())
    };
    if !on_origin(&format!("{origin}/"), origin)
        || destination.is_some_and(|url| !on_origin(url, origin))
        || expected_page.is_some_and(|url| !on_origin(url, origin))
        || installed.registration()?.is_none()
    {
        return Err(invalid());
    }
    let saved_goal = GoalStore::new(&installed.data)
        .get_existing_goal(goal)
        .map_err(|_| invalid())?;
    println!(
        "{}",
        json!({"status":"review","goalId":goal,"goalTitle":saved_goal.title,"origin":origin,"page":expected_page,
            "navigateTo":destination,"readLimit":MAX_LISTINGS})
    );
    eprintln!("Type yes, then choose Attach this tab in the paired Companion.");
    let mut answer = String::new();
    std::io::BufRead::read_line(&mut io::stdin().lock(), &mut answer)?;
    if answer.trim() != "yes" {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    check_review()?;
    let address = pipe_name(&installed.data, origin)?;
    let mut pipe = Pipe::server(&address)?;
    println!("{}", json!({"status":"waiting_for_tab"}));
    io::stdout().flush()?;
    pipe.accept(&installed.image)?;
    let Frame::Hello {
        version: 1,
        origin: attached_origin,
        mut url,
    } = read_frame(&mut pipe)?
    else {
        return Err(invalid());
    };
    if attached_origin != origin
        || !on_origin(&url, origin)
        || expected_page.is_some_and(|page| page != url)
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    check_review()?;
    write_frame(&mut pipe, &Frame::Attached { version: 1 })?;
    let mut sequence = 1;
    if let Some(destination) = destination {
        if destination == url {
            return Err(invalid());
        }
        let result = dispatch(
            &mut pipe,
            sequence,
            Action::Navigate {
                url: destination.into(),
            },
        )?;
        let (outcome, _) = checked_result(result, sequence, destination, origin, true)?;
        if outcome != Outcome::Ok {
            println!(
                "{}",
                json!({ "status":outcome,"goalId":goal,"origin":origin })
            );
            return Ok(());
        }
        sequence += 1;
        url = destination.into();
    }
    let result = dispatch(
        &mut pipe,
        sequence,
        Action::Observe {
            limit: MAX_LISTINGS,
        },
    )?;
    let (outcome, listings) = checked_result(result, sequence, &url, origin, false)?;
    if !matches!(outcome, Outcome::Ok | Outcome::Partial) {
        println!(
            "{}",
            json!({"status":outcome,"goalId":goal,"origin":origin,"url":url})
        );
        return Ok(());
    }
    GoalStore::new(&installed.data)
        .get_existing_goal(goal)
        .map_err(|_| invalid())?;
    let receipt = Receipt {
        version: 1,
        operation_id: Uuid::new_v4(),
        goal_id: goal.into(),
        origin: origin.into(),
        url,
        adapter: "visible-job-posting".into(),
        status: outcome,
        listings,
    };
    check_review()?;
    installed.keep_receipt(&receipt)?;
    println!("{}", serde_json::to_string(&receipt)?);
    Ok(())
}

fn dispatch(pipe: &mut Pipe, sequence: u8, action: Action) -> io::Result<Frame> {
    write_frame(
        &mut *pipe,
        &Frame::Command {
            version: 1,
            sequence,
            action,
        },
    )?;
    read_frame(pipe)
}

fn drive_configured(installed: &Installed, goal: &OsStr, offer_rules: bool) -> io::Result<()> {
    use std::io::BufRead;

    let goal_raw = goal.to_str().ok_or_else(invalid)?;
    let goal = Uuid::parse_str(goal_raw).map_err(|_| invalid())?;
    if !reader::uuid4(goal) || goal.to_string() != goal_raw || installed.registration()?.is_none() {
        return Err(invalid());
    }
    let goal_store = GoalStore::new(&installed.data);
    let saved_goal = goal_store
        .get_existing_goal(goal_raw)
        .map_err(|_| invalid())?;
    let mut stdin = io::stdin().lock();
    let mut draft = String::new();
    (&mut stdin)
        .take(MAX_FRAME as u64 + 1)
        .read_line(&mut draft)?;
    if draft.len() > MAX_FRAME || !draft.ends_with('\n') {
        return Err(invalid());
    }
    let source: reader::Source = serde_json::from_str(&draft)?;
    if !source.valid() {
        return Err(invalid());
    }
    println!(
        "{}",
        json!({"status":"review","goalId":goal,"goalTitle":saved_goal.title,"source":source,"offerRules":offer_rules})
    );
    eprintln!("Type yes, then choose Attach this tab in the paired Companion.");
    let mut approval = String::new();
    (&mut stdin).take(16).read_line(&mut approval)?;
    if approval.trim() != "yes" {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    drop(stdin);
    let address = pipe_name(&installed.data, &source.origin)?;
    let mut pipe = Pipe::server(&address)?;
    println!("{}", json!({"status":"waiting_for_tab"}));
    io::stdout().flush()?;
    pipe.accept(&installed.image)?;
    let Frame::Hello {
        version: 1,
        origin,
        url,
    } = read_frame(&mut pipe)?
    else {
        return Err(invalid());
    };
    if origin != source.origin || !source.initial(&url) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let operation = Uuid::new_v4();
    let attached = Frame::ReaderAttached {
        version: 2,
        session_id: operation,
        goal_id: goal,
        source,
        offer_rules,
    };
    write_frame(&mut pipe, &attached)?;
    write_frame(&mut pipe, &reader::command(operation, goal))?;
    let observation = read_frame(&mut pipe)?;
    let Frame::ReaderAttached { source, .. } = attached else {
        return Err(invalid());
    };
    let outcome = reader::checked(&observation, operation, goal, &source, &url, offer_rules)?;
    goal_store
        .get_existing_goal(goal_raw)
        .map_err(|_| invalid())?;
    let receipt = ReaderReceipt {
        version: 2,
        operation_id: operation,
        goal_id: goal,
        attached_page: url,
        source,
        observation,
        offer_rules,
    };
    installed.keep_observation(operation, "reader.json", &receipt)?;
    println!("{}", serde_json::to_string(&receipt)?);
    if outcome == reader::ReadOutcome::NeedsNavigation {
        eprintln!("Open the individual listing in the browser, then attach that tab to read it.");
    }
    Ok(())
}

fn read_start_request<T: serde::de::DeserializeOwned>() -> io::Result<T> {
    let mut body = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_FRAME as u64 + 1)
        .read_to_end(&mut body)?;
    if body.len() > MAX_FRAME {
        return Err(invalid());
    }
    Ok(serde_json::from_slice(&body)?)
}

fn write_retained_receipt(receipt: &retained_browser::Receipt) -> io::Result<()> {
    let mut output = io::stdout().lock();
    serde_json::to_writer(&mut output, receipt)?;
    writeln!(output)?;
    output.flush()
}

fn drive_retained(installed: &Installed) -> io::Result<()> {
    let registration = installed.registration()?.ok_or_else(invalid)?;
    let input = read_start_request()?;
    let receipt = match retained_browser::admit(&installed.data, input).map_err(|_| invalid())? {
        Admission::Existing(receipt) => *receipt,
        Admission::Ready(lease) => {
            let observed = observe_retained(installed, &registration, &lease);
            let observation = match &observed {
                Ok((retained_reader::Outcome::NeedsNavigation, _)) => Observation::NeedsNavigation,
                Ok((retained_reader::Outcome::InsufficientEvidence, _)) => {
                    Observation::InsufficientEvidence
                }
                Ok((
                    retained_reader::Outcome::SelectedPage,
                    Frame::RetainedReaderResult {
                        url,
                        selection_digest,
                        title: Some(title),
                        excerpt,
                        ..
                    },
                )) => Observation::Selected {
                    display_url: url,
                    selection_digest,
                    title,
                    text: excerpt.as_deref(),
                },
                _ => Observation::Unavailable,
            };
            retained_browser::finish(&installed.data, *lease, observation).map_err(|_| invalid())?
        }
    };
    write_retained_receipt(&receipt)
}

fn observe_retained(
    installed: &Installed,
    registration: &Manifest,
    lease: &Lease,
) -> io::Result<(retained_reader::Outcome, Frame)> {
    let url = public_url(lease.display_url()).ok_or_else(invalid)?;
    let page_origin = url.origin().ascii_serialization();
    let address = pipe_name(&installed.data, &page_origin)?;
    let mut pipe = Pipe::server(&address)?;
    eprintln!("Waiting for the selected tab in the paired Companion.");
    pipe.accept(&installed.image)?;
    let Frame::Hello {
        version: 1,
        origin,
        url,
    } = read_frame(&mut pipe)?
    else {
        return Err(invalid());
    };
    if origin != page_origin || installed.registration()?.as_ref() != Some(registration) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let digest = lease.selection_digest();
    let binding = retained_reader::Binding {
        session: lease.session_id(),
        goal: lease.goal_id(),
        url: lease.display_url(),
        digest: &digest,
    };
    write_frame(&mut pipe, &binding.attachment(&url)?)?;
    write_frame(&mut pipe, &binding.command())?;
    let result = read_frame(&mut pipe)?;
    let outcome = binding.checked(&result)?;
    if installed.registration()?.as_ref() != Some(registration) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok((outcome, result))
}

fn drive_automatic(installed: &Installed) -> io::Result<()> {
    use automatic_reader::{Frame, Outcome};

    let registration = installed.registration()?.ok_or_else(invalid)?;
    let input = read_start_request()?;
    let receipt = match automatic::admit(&installed.data, input).map_err(|_| invalid())? {
        Admission::Existing(receipt) => *receipt,
        Admission::Ready(lease) => {
            let mut observed = observe_automatic(installed, &registration, &lease);
            let report = match &mut observed {
                Ok(None) => Observation::PermissionRequired,
                Ok(Some(Frame::AutomaticReaderResult {
                    outcome: Outcome::PublicationCandidate,
                    url: Some(url),
                    selection_digest,
                    evidence_digest: Some(evidence_digest),
                    evidence,
                    ..
                })) => Observation::Publication {
                    display_url: url,
                    selection_digest,
                    evidence_digest,
                    evidence: evidence.take().ok_or_else(invalid)?,
                },
                Ok(Some(Frame::AutomaticReaderResult {
                    outcome: Outcome::PermissionRequired,
                    ..
                })) => Observation::PermissionRequired,
                Ok(Some(Frame::AutomaticReaderResult {
                    outcome: Outcome::WrongDocument,
                    ..
                })) => Observation::WrongDocument,
                Ok(Some(Frame::AutomaticReaderResult {
                    outcome: Outcome::NeedsNavigation,
                    ..
                })) => Observation::NeedsNavigation,
                Ok(Some(Frame::AutomaticReaderResult {
                    outcome: Outcome::InsufficientEvidence,
                    ..
                })) => Observation::InsufficientEvidence,
                _ => Observation::Unavailable,
            };
            retained_browser::finish(&installed.data, *lease, report).map_err(|_| invalid())?
        }
    };
    write_retained_receipt(&receipt)
}

fn observe_automatic(
    installed: &Installed,
    registration: &Manifest,
    lease: &Lease,
) -> io::Result<Option<automatic_reader::Frame>> {
    let grant = lease.automatic_grant().ok_or_else(invalid)?;
    let display = public_url(lease.display_url()).ok_or_else(invalid)?;
    let page_origin = display.origin().ascii_serialization();
    let digest = lease.selection_digest();
    let binding = automatic_reader::Binding {
        read: lease.session_id(),
        goal: lease.goal_id(),
        revision: grant.revision,
        origin: &page_origin,
        selection: &digest,
        expires_at: grant.expires_at,
    };
    exchange_automatic(installed, registration, &binding, None, || {
        automatic::claim_navigation(&installed.data, lease)
            .map(str::to_owned)
            .map_err(|_| invalid())
    })
}

fn write_channel_result(result: &impl serde::Serialize) -> io::Result<()> {
    let mut output = io::stdout().lock();
    serde_json::to_writer(&mut output, result)?;
    writeln!(output)
}

fn drive_application_form(installed: &Installed) -> io::Result<()> {
    use application_channel::{Admission, Outcome};
    let registration = installed.registration()?.ok_or_else(invalid)?;
    let admission =
        application_channel::admit(&installed.data, io::stdin().lock()).map_err(|_| invalid())?;
    let lease = match admission {
        Admission::Existing(record) => return write_channel_result(&record),
        Admission::Ready(lease) => lease,
    };
    let origin = lease.origin();
    let selection = lease.selection_digest();
    let binding = automatic_reader::Binding {
        read: lease.request_id(),
        goal: lease.goal_id(),
        revision: 1,
        origin: &origin,
        selection: &selection,
        expires_at: lease.expires_at(),
    };
    let result = exchange_automatic(
        installed,
        &registration,
        &binding,
        Some(automatic_reader::Purpose::ApplicationForm),
        || {
            application_channel::claim_navigation(&installed.data, &lease)
                .map(str::to_owned)
                .map_err(|_| invalid())
        },
    );
    let (outcome, form) = match result {
        Ok(None) => (Outcome::PermissionRequired, None),
        Ok(Some(automatic_reader::Frame::FormResult { outcome, form, .. })) => (outcome, form),
        _ => (Outcome::Unavailable, None),
    };
    let record = application_channel::finish(&installed.data, *lease, outcome, form)
        .map_err(|_| invalid())?;
    write_channel_result(&record)
}

fn exchange_automatic(
    installed: &Installed,
    registration: &Manifest,
    binding: &automatic_reader::Binding<'_>,
    purpose: Option<automatic_reader::Purpose>,
    claim: impl FnOnce() -> io::Result<String>,
) -> io::Result<Option<automatic_reader::Frame>> {
    let offer = binding.offer(purpose)?;
    let address = session_pipe_name(&installed.data, b"\0approved-listing")?;
    let mut pipe = Pipe::server(&address)?;
    if purpose.is_some() {
        eprintln!("Waiting for Open approved page in the paired Companion.");
    } else {
        eprintln!("Waiting for the approved listing action in the paired Companion.");
    }
    pipe.accept(&installed.image)?;
    if !matches!(
        read_frame(&mut pipe)?,
        Frame::AutomaticReaderHello { version: 2 }
    ) || installed.registration()?.as_ref() != Some(registration)
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    write_packet(&mut pipe, &offer)?;
    if binding.readiness(&read_packet(&mut pipe)?)?
        == automatic_reader::Readiness::PermissionRequired
    {
        return Ok(None);
    }
    if installed.registration()?.as_ref() != Some(registration) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let url = claim()?;
    write_packet(&mut pipe, &binding.command(&url)?)?;
    let result = read_packet(&mut pipe)?;
    binding.check(&result, &binding.safe_address(&url)?, purpose)?;
    if installed.registration()?.as_ref() != Some(registration) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(Some(result))
}

fn relay(installed: &Installed, origin: &str) -> io::Result<()> {
    if installed
        .registration()?
        .ok_or_else(invalid)?
        .allowed_origins
        != [origin]
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut browser = io::stdin().lock();
    let mut output = io::stdout().lock();
    let hello = read_frame(&mut browser)?;
    if matches!(hello, Frame::AutomaticReaderHello { version: 2 }) {
        let address = session_pipe_name(&installed.data, b"\0approved-listing")?;
        let mut pipe = Pipe::client(&address, &installed.image)?;
        write_frame(&mut pipe, &hello)?;
        return automatic_reader::relay(&mut pipe, &mut browser, &mut output, || {
            if installed
                .registration()?
                .ok_or_else(invalid)?
                .allowed_origins
                == [origin]
            {
                Ok(())
            } else {
                Err(io::ErrorKind::PermissionDenied.into())
            }
        });
    }
    let Frame::Hello {
        version: 1,
        origin: page_origin,
        url,
    } = &hello
    else {
        return Err(invalid());
    };
    let ordinary_address = on_origin(url, page_origin);
    if !ordinary_address
        && !kareero_lib::reviewed_application::lever_page(url)
            .is_ok_and(|page| page.origin().ascii_serialization() == *page_origin)
    {
        return Err(invalid());
    }
    let address = pipe_name(&installed.data, page_origin)?;
    let mut pipe = Pipe::client(&address, &installed.image)?;
    write_frame(&mut pipe, &hello)?;
    let attached = read_frame(&mut pipe)?;
    if !ordinary_address
        && !matches!(
            &attached,
            Frame::PortalAttached {
                purpose: Some(super::PortalPurpose::HostedApplication),
                ..
            }
        )
    {
        return Err(invalid());
    }
    if matches!(attached, Frame::ReaderAttached { version: 2, .. }) {
        return reader::relay(&attached, url, &mut pipe, &mut browser, &mut output);
    }
    if matches!(attached, Frame::RetainedReaderAttached { version: 2, .. }) {
        return super::retained_reader::relay(
            &attached,
            url,
            &mut pipe,
            &mut browser,
            &mut output,
            || {
                if installed
                    .registration()?
                    .ok_or_else(invalid)?
                    .allowed_origins
                    == [origin]
                {
                    Ok(())
                } else {
                    Err(io::ErrorKind::PermissionDenied.into())
                }
            },
        );
    }
    if let Frame::PortalAttached {
        version: 1,
        purpose,
        expires_at,
        ..
    } = &attached
    {
        let binding = super::portal::Binding::from_frame(&attached)?;
        if *purpose == Some(super::PortalPurpose::HostedApplication) {
            let remaining = expires_at.saturating_sub(super::portal::utc_ms());
            if !(1..=90_000).contains(&remaining) {
                return Err(invalid());
            }
            pipe.restore_deadline(Instant::now() + Duration::from_millis(remaining as u64));
        }
        write_frame(&mut output, &attached)?;
        return super::portal::relay(binding, &mut pipe, &mut browser, &mut output, || {
            if installed
                .registration()?
                .ok_or_else(invalid)?
                .allowed_origins
                == [origin]
            {
                Ok(())
            } else {
                Err(io::ErrorKind::PermissionDenied.into())
            }
        });
    }
    if !matches!(attached, Frame::Attached { version: 1 }) {
        return Err(invalid());
    }
    write_frame(&mut output, &attached)?;
    for expected in 1..=2 {
        let command = match read_frame(&mut pipe) {
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            other => other?,
        };
        let Frame::Command {
            version: 1,
            sequence,
            ..
        } = &command
        else {
            return Err(invalid());
        };
        if *sequence != expected {
            return Err(invalid());
        }
        if installed
            .registration()?
            .ok_or_else(invalid)?
            .allowed_origins
            != [origin]
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        write_frame(&mut output, &command)?;
        let result = read_frame(&mut browser)?;
        if !matches!(&result, Frame::Result { version: 1, sequence, .. } if *sequence == expected) {
            return Err(invalid());
        }
        write_frame(&mut pipe, &result)?;
    }
    Ok(())
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

fn pipe_name(data: &Path, origin: &str) -> io::Result<String> {
    if !on_origin(&format!("{origin}/"), origin) {
        return Err(invalid());
    }
    session_pipe_name(data, origin.as_bytes())
}

fn session_pipe_name(data: &Path, scope_name: &[u8]) -> io::Result<String> {
    let root = fs::canonicalize(data)?;
    let mut scope = Sha256::new();
    scope.update(b"kareero-companion-attachment");
    for unit in root.as_os_str().encode_wide() {
        scope.update(unit.to_le_bytes());
    }
    scope.update([0, 0]);
    scope.update(scope_name);
    Ok(format!(
        r"\\.\pipe\KareeroBrowserSession-{:x}",
        scope.finalize()
    ))
}

// The access descriptor names the current process's user SID. No inherited
// network or other-user access is granted to the one-instance rendezvous.
fn private_descriptor() -> io::Result<*mut c_void> {
    unsafe {
        let mut handle = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut handle) == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = OwnedHandle::from_raw_handle(handle);
        let mut length = 0;
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            std::ptr::null_mut(),
            0,
            &mut length,
        );
        if length == 0 || length > 65536 {
            return Err(invalid());
        }
        let mut aligned = vec![0usize; (length as usize).div_ceil(std::mem::size_of::<usize>())];
        if GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            aligned.as_mut_ptr().cast(),
            length,
            &mut length,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut sid = std::ptr::null_mut();
        if ConvertSidToStringSidW((*aligned.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut sid) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut length = 0;
        while *sid.add(length) != 0 {
            length += 1;
        }
        let value = String::from_utf16_lossy(std::slice::from_raw_parts(sid, length));
        LocalFree(sid.cast());
        let access = wide(OsStr::new(&format!("D:P(A;;GA;;;{value})")));
        let mut descriptor = std::ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            access.as_ptr(),
            1,
            &mut descriptor,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(descriptor)
    }
}

pub(super) struct Pipe {
    file: File,
    expires: Instant,
}
impl Pipe {
    pub(super) fn limit_until(&mut self, deadline: Instant) -> Instant {
        let original = self.expires;
        self.expires = original.min(deadline);
        original
    }

    pub(super) fn restore_deadline(&mut self, deadline: Instant) {
        self.expires = deadline;
    }

    fn server(address: &str) -> io::Result<Self> {
        let address = wide(OsStr::new(address));
        let descriptor = private_descriptor()?;
        let security = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let handle = unsafe {
            let handle = CreateNamedPipeW(
                address.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                65536,
                65536,
                100,
                &security,
            );
            LocalFree(descriptor);
            handle
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            file: unsafe { File::from_raw_handle(handle) },
            expires: Instant::now() + WINDOW,
        })
    }

    fn client(address: &str, image: &Path) -> io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).open(address)?;
        let pipe = Self {
            file,
            expires: Instant::now() + WINDOW,
        };
        pipe.prove_peer(image, false)?;
        Ok(pipe)
    }

    fn check_deadline(&self) -> io::Result<()> {
        if Instant::now() >= self.expires {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(())
    }

    fn pending(&self) -> io::Result<()> {
        self.check_deadline()?;
        std::thread::sleep(Duration::from_millis(20));
        Ok(())
    }

    fn accept(&self, image: &Path) -> io::Result<()> {
        loop {
            self.check_deadline()?;
            let handle = self.file.as_raw_handle();
            if unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) } != 0 {
                break;
            }
            match io::Error::last_os_error()
                .raw_os_error()
                .map(|code| code as u32)
            {
                Some(ERROR_PIPE_CONNECTED) => break,
                Some(ERROR_PIPE_LISTENING) => self.pending()?,
                _ => return Err(io::Error::last_os_error()),
            }
        }
        self.prove_peer(image, true)?;
        self.check_deadline()?;
        let mode = PIPE_WAIT;
        if unsafe {
            SetNamedPipeHandleState(
                self.file.as_raw_handle(),
                &mode,
                std::ptr::null(),
                std::ptr::null(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn prove_peer(&self, image: &Path, server: bool) -> io::Result<()> {
        let mut pid = 0;
        let actual = unsafe {
            let handle = self.file.as_raw_handle();
            let joined = if server {
                GetNamedPipeClientProcessId(handle, &mut pid)
            } else {
                GetNamedPipeServerProcessId(handle, &mut pid)
            };
            if joined == 0 {
                return Err(io::Error::last_os_error());
            }
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut path = vec![0u16; 32768];
            let mut length = path.len() as u32;
            let read = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length);
            CloseHandle(process);
            if read == 0 {
                return Err(invalid());
            }
            PathBuf::from(OsString::from_wide(&path[..length as usize]))
        };
        if !same_path(&actual, image)? {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }
}

impl Read for Pipe {
    fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        loop {
            self.check_deadline()?;
            let mut available = 0;
            if unsafe {
                PeekNamedPipe(
                    self.file.as_raw_handle(),
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &mut available,
                    std::ptr::null_mut(),
                )
            } == 0
            {
                let error = io::Error::last_os_error();
                return if error.kind() == io::ErrorKind::BrokenPipe {
                    Ok(0)
                } else {
                    Err(error)
                };
            }
            if available > 0 {
                let count = data.len().min(available as usize);
                return self.file.read(&mut data[..count]);
            }
            self.pending()?;
        }
    }
}

impl Write for Pipe {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.check_deadline()?;
        self.file.write(data)
    }
    // A named pipe has no durable contents to flush. Blocking here would wait
    // for the remote peer to drain the pipe, outside our bounded reads.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_receipt_survives_reopen_in_its_own_goal_scope() {
        let area = tempfile::tempdir().unwrap();
        let data = area.path().join("store");
        fs::create_dir(&data).unwrap();
        fs::create_dir(data.join("browser-session")).unwrap();
        let installed = Installed {
            image: std::env::current_exe().unwrap(),
            launcher: area.path().join("kareero-cli.exe"),
            data,
        };
        let observed = Receipt {
            version: 1,
            operation_id: Uuid::new_v4(),
            goal_id: Uuid::new_v4().to_string(),
            origin: "https://jobs.example".into(),
            url: "https://jobs.example/detail".into(),
            adapter: "visible-job-posting".into(),
            status: Outcome::Ok,
            listings: vec![Listing {
                title: "Synthetic role".into(),
                url: "https://jobs.example/detail".into(),
                observed_at: "2026-01-10T00:00:00.000Z".into(),
            }],
        };
        installed.keep_receipt(&observed).unwrap();
        assert!(installed.keep_receipt(&observed).is_err());
        assert_eq!(
            serde_json::to_value(
                installed
                    .receipt(&observed.operation_id.to_string())
                    .unwrap()
            )
            .unwrap(),
            serde_json::to_value(&observed).unwrap()
        );
        assert!(installed.receipt("../other").is_err());
    }

    #[test]
    fn exact_windows_peer_and_private_named_pipe_exchange() {
        let scope = tempfile::tempdir().unwrap();
        let other_profile = tempfile::tempdir().unwrap();
        let address = pipe_name(scope.path(), "https://jobs.example").unwrap();
        let wrong_origin = pipe_name(scope.path(), "https://different.example").unwrap();
        let wrong_profile = pipe_name(other_profile.path(), "https://jobs.example").unwrap();
        let image = std::env::current_exe().unwrap();
        assert!(Pipe::client(&address, &image).is_err());
        let server = Pipe::server(&address).unwrap();
        assert!(Pipe::server(&address).is_err());
        assert!(Pipe::client(&wrong_origin, &image).is_err());
        assert!(Pipe::client(&wrong_profile, &image).is_err());
        let worker_address = address.clone();
        let worker_image = image.clone();
        let child = std::thread::spawn(move || {
            let mut client = Pipe::client(&worker_address, &worker_image).unwrap();
            write_frame(&mut client, &Frame::Attached { version: 1 }).unwrap();
            assert!(matches!(
                read_frame(&mut client).unwrap(),
                Frame::Attached { version: 1 }
            ));
        });
        let mut server = server;
        server.accept(&image).unwrap();
        assert!(Pipe::client(&address, &image).is_err());
        assert!(matches!(
            read_frame(&mut server).unwrap(),
            Frame::Attached { version: 1 }
        ));
        write_frame(&mut server, &Frame::Attached { version: 1 }).unwrap();
        child.join().unwrap();
        server.expires = Instant::now();
        assert_eq!(
            server.accept(&image).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        assert_eq!(
            write_frame(&mut server, &Frame::Attached { version: 1 })
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
    }
}
