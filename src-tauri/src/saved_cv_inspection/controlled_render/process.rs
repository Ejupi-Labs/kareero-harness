use super::{
    Failure, Limits, Observation, Work,
    pdf::{Pdf, WORKER_PDF},
};
use crate::contract::{Cleanup, EndReason, sha256};
use sha2::{Digest, Sha256};
use std::{
    ffi::{CString, OsStr},
    fs::{File, OpenOptions},
    io::{self, Read},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{
            fs::{FileExt, MetadataExt, OpenOptionsExt},
            process::CommandExt,
        },
    },
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const TOOLS: [(&str, &str); 13] = [
    (
        "/usr/bin/bwrap",
        "7b8d7459169a4af3b2f6de70225ac4287ea6e73955d360f5d2e645d7bc2daaef",
    ),
    (
        "/inspection-writer/program/soffice",
        "8ad8bfa549cb8280c73db2679cb12e5445804cceb4bd43d1d8ea5a32378c892a",
    ),
    (
        "/inspection-writer/program/soffice.libreoffice",
        "3d585422d7cdddf9bcc954e7064da24c7e44d43508a5abaeb11de9d918d24f13",
    ),
    (
        "/inspection-writer/program/oosplash",
        "b790d42fccdf18dee2dd91b6fd9297dd25ce8de4fcadd1aa3d793c29a734eb0d",
    ),
    (
        "/inspection-writer/program/soffice.bin",
        "e8bf4cf446e2449103dfac0283c60297f88bfb320e98fd88422f00b924ede5a7",
    ),
    (
        "/inspection-writer/program/libswlo.so",
        "ec8201b2534e72af1f45d76681a35e5361ad8cef173c2b6425afa4e664cfedb4",
    ),
    (
        "/inspection-writer/program/libpdffilterlo.so",
        "ad5d0051487f5c5e8a00eb3bb2fcb2af5c9e2760c2e47c2e69095742499309c7",
    ),
    (
        "/usr/bin/pdfinfo",
        "3da94a71c2b2ef79c824ad5158e3a2267519d9264cd499fad51a92c361663752",
    ),
    (
        "/usr/bin/pdftotext",
        "ea08acc735b8fa35d2f17d53301b0551e6e98360bf98d9c95d246cae8b6e23f9",
    ),
    (
        "/usr/bin/pdftoppm",
        "7e5ccf208728aed92475408ce10a81fa6aaf25583f8e0f84b57c45e026bfc8e8",
    ),
    (
        "/usr/bin/pdffonts",
        "f9e9bee6ee542adff4db7ad9b69649a56d05b8a153d9465c407ebe22d24305d9",
    ),
    (
        "/usr/bin/pdftohtml",
        "4454f62e5579c5a76c336418e6fcb5edf67dbbe13bc077076a5befdc48dc1055",
    ),
    (
        "/usr/lib64/libpoppler.so.163.0.0",
        "fb4fb168f87d1d4bed995f1e11a68872dd99a8978d39073eb1788ba2bf33dcd0",
    ),
];

pub(super) const FONTS: [(&str, &str, &str); 2] = [
    (
        "/inspection-fonts/LiberationSerif-Regular.ttf",
        "LiberationSerif",
        "058ea80864aef09a23f45cbec2bb5400bc3dfbdea01c3f10538a21fcb497fb74",
    ),
    (
        "/inspection-fonts/LiberationSerif-Bold.ttf",
        "LiberationSerif-Bold",
        "d754ba427cfe0bca54ae052384baa8f842da5bd6550ad4da024ac441e7a7d5ce",
    ),
];
pub(super) const FONT_CONFIG: &str = r#"<?xml version="1.0"?>
<fontconfig>
<dir>/work/fonts</dir><cachedir>/work/home/cache</cachedir>
<alias><family>Times New Roman</family><prefer><family>Liberation Serif</family></prefer></alias>
</fontconfig>
"#;

pub(super) const WRITER_VERSION: &str = "26.8.0.0.alpha0 2c87e51eeaa2b413ff4ae097b2705eea1995d8e5";
pub(super) const POPPLER_VERSION: &str = "26.08.0";

#[derive(Clone, Copy)]
pub(super) enum Tool {
    Writer,
    Info,
    Raw,
    Positions,
    Raster,
    Fonts,
    Runs,
}

impl Tool {
    fn launch(self) -> (&'static str, &'static [&'static str], &'static str) {
        use Tool::*;
        match self {
            Writer => (
                TOOLS[1].0,
                &[
                    "-env:UserInstallation=file:///work/profile",
                    "--headless",
                    "--nologo",
                    "--nodefault",
                    "--norestore",
                    "--infilter=Office Open XML Text",
                    "--convert-to",
                    "pdf:writer_pdf_Export",
                    "--outdir",
                    "/work/render",
                    "/work/saved.docx",
                ],
                "writer",
            ),
            Info => (TOOLS[7].0, &[], "info"),
            Raw => (TOOLS[8].0, &["-raw", "-enc", "UTF-8"], "raw"),
            Positions => (
                TOOLS[8].0,
                &["-bbox-layout", "-cropbox", "-enc", "UTF-8"],
                "positions",
            ),
            Raster => (TOOLS[9].0, &["-cropbox", "-r", "144", "-png"], "raster"),
            Fonts => (TOOLS[10].0, &[], "fonts"),
            Runs => (
                TOOLS[11].0,
                &[
                    "-xml",
                    "-fontfullname",
                    "-hidden",
                    "-noroundcoord",
                    "-enc",
                    "UTF-8",
                ],
                "runs",
            ),
        }
    }
}

pub(super) fn configuration() -> io::Result<String> {
    for (path, expected) in TOOLS
        .into_iter()
        .chain(FONTS.map(|(path, _, digest)| (path, digest)))
    {
        if digest(Path::new(path), 64 * 1024 * 1024)? != expected {
            return Err(io::Error::other("controlled component identity changed"));
        }
    }
    let record = (
        TOOLS,
        FONTS,
        FONT_CONFIG,
        WRITER_VERSION,
        POPPLER_VERSION,
        144,
        60,
        60,
    );
    Ok(crate::contract::sha256(
        &serde_json::to_vec(&record).map_err(io::Error::other)?,
    ))
}

pub(super) fn renderer_digest() -> &'static str {
    TOOLS[4].1
}
pub(super) fn decoder_digest() -> String {
    crate::contract::sha256(&serde_json::to_vec(&TOOLS[7..12]).expect("fixed decoder identities"))
}
pub(super) fn decoder_library_digest() -> &'static str {
    TOOLS[12].1
}

pub(super) fn digest(path: &Path, limit: u64) -> io::Result<String> {
    let mut file = open_bounded(path, limit)?;
    let mut hash = Sha256::new();
    if io::copy(&mut (&mut file).take(limit + 1), &mut hash)? > limit {
        return Err(io::Error::other("artifact exceeds bound"));
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub(super) fn open_bounded(path: &Path, limit: u64) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 || metadata.len() > limit {
        return Err(io::Error::other(
            "expected bounded unlinked-from-peers regular artifact",
        ));
    }
    Ok(file)
}

pub(super) fn read_bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open_bounded(path, limit)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("artifact exceeds bound"));
    }
    Ok(bytes)
}

const FONT_LIMIT: u64 = 4 * 1024 * 1024;

struct StagedMember {
    path: std::path::PathBuf,
    identity: (u64, u64),
    digest: String,
}

pub(super) struct StagedFonts(Vec<StagedMember>);

impl StagedFonts {
    pub(super) fn stage(work: &Work, config_identity: (u64, u64)) -> io::Result<Self> {
        let mut members = Vec::with_capacity(3);
        for (donor, _, digest) in FONTS {
            let donor = Path::new(donor);
            let name = donor
                .file_name()
                .and_then(OsStr::to_str)
                .expect("fixed font name");
            let bytes = read_bounded(donor, FONT_LIMIT)?;
            if sha256(&bytes) != digest {
                return Err(io::Error::other("font donor changed"));
            }
            let leaf = format!("fonts/{name}");
            work.write(&leaf, &bytes)?;
            let path = work.path.join(leaf);
            members.push(StagedMember {
                identity: super::file_identity(&path)?,
                path,
                digest: digest.to_owned(),
            });
        }
        members.push(StagedMember {
            path: work.path.join("fonts.conf"),
            identity: config_identity,
            digest: sha256(FONT_CONFIG.as_bytes()),
        });
        Ok(Self(members))
    }

    pub(super) fn arm(self) -> io::Result<FontOpens> {
        let source = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if source < 0 {
            return Err(io::Error::last_os_error());
        }
        let fd = unsafe { OwnedFd::from_raw_fd(source) };
        let mut held = Vec::with_capacity(3);
        // Verify all members as a set before counting any opens. Keep these
        // read-only handles rather than reopening watched names.
        for member in &self.0 {
            let mut file = open_bounded(&member.path, FONT_LIMIT)?;
            let info = file.metadata()?;
            let mut hash = Sha256::new();
            if (info.dev(), info.ino()) != member.identity
                || io::copy(&mut (&mut file).take(FONT_LIMIT + 1), &mut hash)? > FONT_LIMIT
                || format!("{:x}", hash.finalize()) != member.digest
            {
                return Err(io::Error::other("staged font member changed"));
            }
            held.push(file);
        }
        let mut ids = [-1; 3];
        for (i, file) in held.iter().enumerate() {
            let path = CString::new(format!("/proc/self/fd/{}", file.as_raw_fd()))
                .map_err(io::Error::other)?;
            let opens = if i < 2 { libc::IN_OPEN } else { 0 };
            ids[i] = unsafe {
                libc::inotify_add_watch(
                    fd.as_raw_fd(),
                    path.as_ptr(),
                    opens
                        | libc::IN_MODIFY
                        | libc::IN_CLOSE_WRITE
                        | libc::IN_ATTRIB
                        | libc::IN_DELETE_SELF
                        | libc::IN_MOVE_SELF,
                )
            };
            if ids[i] < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        let watched = FontOpens {
            fd,
            ids,
            members: self.0,
            held,
        };
        watched.current()?;
        for (member, file) in watched.members.iter().zip(&watched.held) {
            let mut hash = Sha256::new();
            let mut offset = 0;
            let mut bytes = [0; 8192];
            loop {
                let read = file.read_at(&mut bytes, offset)?;
                if read == 0 {
                    break;
                }
                offset += read as u64;
                if offset > FONT_LIMIT {
                    return Err(io::Error::other("staged font member exceeds bound"));
                }
                hash.update(&bytes[..read]);
            }
            if format!("{:x}", hash.finalize()) != member.digest {
                return Err(io::Error::other("staged font member changed while arming"));
            }
        }
        Ok(watched)
    }
}

pub(super) struct FontOpens {
    fd: OwnedFd,
    ids: [libc::c_int; 3],
    members: Vec<StagedMember>,
    held: Vec<File>,
}

impl FontOpens {
    pub(super) fn current(&self) -> io::Result<()> {
        for member in &self.members {
            if super::file_identity(&member.path)? != member.identity {
                return Err(io::Error::other("staged font name changed"));
            }
        }
        Ok(())
    }

    pub(super) fn observed(&self) -> io::Result<[bool; 2]> {
        let mut read = [0u8; 4096];
        let mut result = [false; 2];
        loop {
            let len =
                unsafe { libc::read(self.fd.as_raw_fd(), read.as_mut_ptr().cast(), read.len()) };
            if len < 0 {
                let err = io::Error::last_os_error();
                return if err.kind() == io::ErrorKind::WouldBlock {
                    Ok(result)
                } else {
                    Err(err)
                };
            }
            if len == 0 {
                return Err(io::Error::other("font observation ended"));
            }
            let mut offset = 0;
            while offset < len as usize {
                let size = std::mem::size_of::<libc::inotify_event>();
                if offset + size > len as usize {
                    return Err(io::Error::other("partial font observation"));
                }
                let event = unsafe {
                    std::ptr::read_unaligned(read[offset..].as_ptr().cast::<libc::inotify_event>())
                };
                if event.mask
                    & (libc::IN_Q_OVERFLOW
                        | libc::IN_IGNORED
                        | libc::IN_DELETE_SELF
                        | libc::IN_MOVE_SELF
                        | libc::IN_MODIFY
                        | libc::IN_CLOSE_WRITE
                        | libc::IN_ATTRIB)
                    != 0
                {
                    return Err(io::Error::other("font observation lost"));
                }
                if let Some(i) = self.ids[..2].iter().position(|id| *id == event.wd) {
                    result[i] |= event.mask & libc::IN_OPEN != 0;
                }
                offset += size + event.len as usize;
            }
        }
    }
}

pub(super) fn run(
    work: &Work,
    tool: Tool,
    native_args: &[&OsStr],
    label: &str,
    deadline: Instant,
    interrupted: &AtomicBool,
    pdf: Option<&Pdf>,
) -> Result<Vec<u8>, Failure> {
    if let Some(pdf) = pdf {
        pdf.check()?;
    }
    if Instant::now() >= deadline {
        return Err(Failure::exited(EndReason::TimedOut));
    }
    if interrupted.load(Ordering::Acquire) {
        return Err(Failure::exited(EndReason::Interrupted));
    }
    let (binary, options, tool_label) = tool.launch();
    let stdout = work.file(&format!("decode/{label}.stdout"))?;
    let stderr = work.file(&format!("decode/{label}.stderr"))?;
    let mut child = Command::new(TOOLS[0].0);
    child
        .env_clear()
        .args([
            "--die-with-parent",
            "--unshare-user",
            "--unshare-net",
            "--unshare-pid",
            "--unshare-ipc",
            "--new-session",
            "--ro-bind",
            "/usr",
            "/usr",
            "--symlink",
            "usr/bin",
            "/bin",
            "--symlink",
            "usr/lib",
            "/lib",
            "--symlink",
            "usr/lib64",
            "/lib64",
            "--proc",
            "/proc",
            "--dev",
            "/dev",
            "--size",
            "33554432",
            "--tmpfs",
            "/tmp",
            "--ro-bind",
            "/inspection-writer",
            "/inspection-writer",
            "--bind",
        ])
        .arg(&work.path)
        .args(["/work", "--ro-bind"])
        .arg(work.path.join("saved.docx"))
        .args(["/work/saved.docx", "--ro-bind"])
        .arg(work.path.join("fonts"))
        .arg("/work/fonts");
    let descriptor = pdf.map(Pdf::descriptor);
    if let Some(fd) = descriptor {
        child.args(["--ro-bind", &format!("/proc/self/fd/{fd}"), WORKER_PDF]);
    }
    child
        .args([
            "--chdir",
            "/work",
            "--setenv",
            "PATH",
            "/usr/bin:/bin",
            "--setenv",
            "HOME",
            "/work/home",
            "--setenv",
            "XDG_CONFIG_HOME",
            "/work/home/config",
            "--setenv",
            "XDG_CACHE_HOME",
            "/work/home/cache",
            "--setenv",
            "TMPDIR",
            "/tmp",
            "--setenv",
            "LC_ALL",
            "C.UTF-8",
            "--setenv",
            "FONTCONFIG_FILE",
            "/work/fonts.conf",
            "--setenv",
            "SAL_USE_VCLPLUGIN",
            "svp",
            "--setenv",
            "LD_DEBUG",
            "libs,files",
            "--",
            binary,
        ])
        .args(options)
        .args(native_args)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr)
        .process_group(0);
    // Keep the worker's inherited descriptors and per-file writes bounded before exec.
    unsafe {
        child.pre_exec(move || {
            libc::umask(0o077);
            let bound = libc::rlimit {
                rlim_cur: Limits::PDF,
                rlim_max: Limits::PDF,
            };
            if libc::setrlimit(libc::RLIMIT_FSIZE, &bound) != 0
                || libc::syscall(
                    libc::SYS_close_range,
                    3u32,
                    u32::MAX,
                    libc::CLOSE_RANGE_CLOEXEC,
                ) != 0
            {
                return Err(io::Error::last_os_error());
            }
            if let Some(fd) = descriptor
                && libc::fcntl(fd, libc::F_SETFD, 0) != 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let launched = Instant::now();
    let mut child = child
        .spawn()
        .map_err(|_| Failure::exited(EndReason::RenderFailed))?;
    let mut worker_observed = false;
    let actual = if matches!(tool, Tool::Writer) {
        TOOLS[4].0
    } else {
        binary
    };
    let reason = loop {
        if let Some(pdf) = pdf
            && let Err(failure) = pdf.alive()
        {
            break failure.reason;
        }
        if interrupted.load(Ordering::Acquire) {
            break EndReason::Interrupted;
        }
        if Instant::now() >= deadline {
            break EndReason::TimedOut;
        }
        if work.observer.is_some()
            && !worker_observed
            && let Some(pid) = active_descendant(child.id(), actual)
        {
            worker_observed = true;
            work.observe(Observation::WorkerRunning {
                label,
                pid,
                deadline,
            });
            continue;
        }
        if !work.output_within_bound() {
            break EndReason::EvidenceUnavailable;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return Err(Failure::exited(EndReason::RenderFailed));
                }
                let stderr_leaf = format!("decode/{label}.stderr");
                let stderr = work.read(&stderr_leaf, Limits::DIAGNOSTIC)?;
                let loader = std::str::from_utf8(&stderr).map_err(|_| Failure::evidence())?;
                let writer = matches!(tool, Tool::Writer);
                let libraries: &[&str] = if writer {
                    &[TOOLS[5].0, TOOLS[6].0]
                } else {
                    &[TOOLS[12].0]
                };
                if !loader_mentions(loader, "initialize program: ", actual)
                    || !libraries
                        .iter()
                        .all(|library| loader_mentions(loader, "calling init: ", library))
                {
                    for line in loader.lines().filter(|line| {
                        [
                            "soffice.bin",
                            "libswlo",
                            "libpdffilter",
                            "libpoppler",
                            binary,
                        ]
                        .iter()
                        .any(|name| line.contains(name))
                            && (line.contains("calling init:")
                                || line.contains("initialize program:"))
                    }) {
                        eprintln!("{line}");
                    }
                    eprintln!("unconfirmed runtime identity for {tool_label}");
                    return Err(Failure::evidence());
                }
                work.write(
                    &format!("decode/{label}.settled"),
                    &serde_json::to_vec(&(
                        tool_label,
                        launched.elapsed().as_millis(),
                        status.code(),
                        "private net, pid and IPC namespaces",
                    ))
                    .map_err(|_| Failure::evidence())?,
                )?;
                if let Some(pdf) = pdf {
                    pdf.check()?;
                }
                if Instant::now() >= deadline {
                    return Err(Failure::exited(EndReason::TimedOut));
                }
                let stdout_leaf = format!("decode/{label}.stdout");
                let stdout = work.read(&stdout_leaf, Limits::DIAGNOSTIC)?;
                work.capture(&stderr_leaf, &sha256(&stderr));
                work.capture(&stdout_leaf, &sha256(&stdout));
                super::check_active(deadline, interrupted)?;
                return Ok(stdout);
            }
            Ok(None) if work.observer.is_some() && !worker_observed => {
                thread::sleep(Duration::from_millis(2));
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(_) => break EndReason::RenderFailed,
        }
    };
    // Bubblewrap owns a private PID namespace. Reaping its supervisor is the exit witness.
    // Unknown termination stays fenced and does not permit a retry.
    let detected = Instant::now();
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    let cleanup_deadline = Instant::now() + work.cleanup_wait;
    let cleanup = loop {
        if Instant::now() >= cleanup_deadline {
            break Cleanup::Unknown;
        }
        if matches!(child.try_wait(), Ok(Some(_))) {
            break Cleanup::Contained;
        }
        thread::sleep(Duration::from_millis(10));
    };
    work.observe(Observation::WorkerSettlement {
        label,
        launched,
        detected,
        settled: Instant::now(),
        cleanup,
    });
    Err(Failure { reason, cleanup })
}

fn active_descendant(supervisor: u32, expected: &str) -> Option<u32> {
    let binary = std::fs::metadata(expected).ok()?;
    let identity = (binary.dev(), binary.ino());
    let mut queue = vec![supervisor];
    for _ in 0..96 {
        let pid = queue.pop()?;
        if std::fs::metadata(format!("/proc/{pid}/exe"))
            .is_ok_and(|binary| (binary.dev(), binary.ino()) == identity)
        {
            return Some(pid);
        }
        // A launcher may create its rendering child on a non-leader thread.
        if let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) {
            for task in tasks.flatten().take(96) {
                if let Ok(children) = std::fs::read_to_string(task.path().join("children")) {
                    queue.extend(
                        children
                            .split_whitespace()
                            .take(96)
                            .filter_map(|id| id.parse::<u32>().ok()),
                    );
                }
            }
        }
    }
    None
}

fn loader_mentions(log: &str, action: &str, expected: &str) -> bool {
    let Ok(expected) = std::fs::canonicalize(expected) else {
        return false;
    };
    log.lines().any(|line| {
        let Some((pid, entry)) = line.trim().split_once(':') else {
            return false;
        };
        let Some(path) = entry.trim_start().strip_prefix(action) else {
            return false;
        };
        pid.parse::<u32>().is_ok()
            && path.starts_with('/')
            && std::fs::canonicalize(path.trim()).is_ok_and(|observed| observed == expected)
    })
}
