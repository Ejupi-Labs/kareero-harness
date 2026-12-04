use super::*;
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
        let path = self.result_directory()?;
        ensure_directory(&path)?;
        let mut file = tempfile::NamedTempFile::new_in(&path)?;
        serde_json::to_writer(&mut file, receipt)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(path.join(format!("{}.json", receipt.operation_id)))?;
        Ok(())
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
        let _lock = self.lock_pairing()?;
        if let Some(existing) = self.registration()? {
            return (existing.allowed_origins == [origin])
                .then_some(())
                .ok_or_else(|| io::ErrorKind::PermissionDenied.into());
        }
        let path = self.manifest_path();
        ensure_directory(&self.data)?;
        ensure_directory(path.parent().ok_or_else(invalid)?)?;
        let bytes = serde_json::to_vec(&Manifest {
            name: HOST.into(),
            description: "Kareero browser session".into(),
            path: self.launcher.clone(),
            protocol: "stdio".into(),
            allowed_origins: vec![origin],
        })?;
        let mut manifest = tempfile::NamedTempFile::new_in(path.parent().ok_or_else(invalid)?)?;
        manifest.write_all(&bytes)?;
        manifest.as_file().sync_all()?;
        manifest.persist_noclobber(&path)?;
        let (key, disposition) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey_with_flags(REGISTRY, KEY_READ | KEY_WRITE | KEY_WOW64_32KEY)?;
        if disposition != REG_CREATED_NEW_KEY {
            // Preserve a registration which arrived while preparing our owned file.
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        key.set_value("", &path.as_os_str())?;
        self.registration()?.ok_or_else(invalid)?;
        Ok(())
    }

    fn unpair(&self) -> io::Result<()> {
        let _lock = self.lock_pairing()?;
        if self.registration()?.is_none() {
            return Ok(());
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
            installed.unpair()?;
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
            println!(
                "{}",
                json!({"status":if installed.registration()?.is_some() {"paired"} else {"unpaired"}})
            );
            Ok(())
        }
        [verb, id] if verb == "receipt" => {
            println!(
                "{}",
                serde_json::to_string(&installed.receipt(id.to_str().ok_or_else(invalid)?)?)?
            );
            Ok(())
        }
        [verb, goal, origin] if verb == "read" => drive(installed, goal, origin, None),
        [verb, goal, origin, destination] if verb == "read" => drive(
            installed,
            goal,
            origin,
            Some(destination.to_str().ok_or_else(invalid)?),
        ),
        _ => Err(invalid()),
    }
}

fn drive(
    installed: &Installed,
    goal: &OsStr,
    origin: &OsStr,
    destination: Option<&str>,
) -> io::Result<()> {
    let goal = goal.to_str().ok_or_else(invalid)?;
    let origin = origin.to_str().ok_or_else(invalid)?;
    if !on_origin(&format!("{origin}/"), origin)
        || destination.is_some_and(|url| !on_origin(url, origin))
        || installed.registration()?.is_none()
    {
        return Err(invalid());
    }
    let saved_goal = GoalStore::new(&installed.data)
        .get_existing_goal(goal)
        .map_err(|_| invalid())?;
    println!(
        "{}",
        json!({"status":"review","goalId":goal,"goalTitle":saved_goal.title,"origin":origin,"navigateTo":destination,"readLimit":MAX_LISTINGS})
    );
    eprintln!("Type yes, then choose Attach this tab in the paired Companion.");
    let mut answer = String::new();
    std::io::BufRead::read_line(&mut io::stdin().lock(), &mut answer)?;
    if answer.trim() != "yes" {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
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
    if attached_origin != origin || !on_origin(&url, origin) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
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
    let attached @ Frame::Attached { version: 1 } = read_frame(&mut pipe)? else {
        return Err(invalid());
    };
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
    let root = fs::canonicalize(data)?;
    let mut scope = Sha256::new();
    scope.update(b"kareero-companion-attachment");
    for unit in root.as_os_str().encode_wide() {
        scope.update(unit.to_le_bytes());
    }
    scope.update([0, 0]);
    scope.update(origin.as_bytes());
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

struct Pipe {
    file: File,
    expires: Instant,
}
impl Pipe {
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
