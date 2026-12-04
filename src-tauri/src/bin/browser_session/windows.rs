use super::*;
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
        _ => Err(invalid()),
    }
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
        Admission::Existing(receipt) => receipt,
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
        Admission::Existing(receipt) => receipt,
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
    let offer = binding.offer()?;
    let address = session_pipe_name(&installed.data, b"\0approved-listing")?;
    let mut pipe = Pipe::server(&address)?;
    eprintln!("Waiting for Open approved listing in the paired Companion.");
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
    let url = automatic::claim_navigation(&installed.data, lease).map_err(|_| invalid())?;
    write_packet(&mut pipe, &binding.command(url)?)?;
    let result = read_packet(&mut pipe)?;
    binding.check(&result, lease.display_url())?;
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
    if !on_origin(url, page_origin) {
        return Err(invalid());
    }
    let address = pipe_name(&installed.data, page_origin)?;
    let mut pipe = Pipe::client(&address, &installed.image)?;
    write_frame(&mut pipe, &hello)?;
    let attached = read_frame(&mut pipe)?;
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
    Err(invalid())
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
