#[cfg(test)]
use super::Observation;
use super::{
    Failure, Limits, Work,
    pdf::{Pdf, WORKER_PDF},
};
use crate::{
    contract::{Cleanup, ComponentIdentity, EndReason, sha256},
    saved_cv_inspection::installed_toolchain::{InstalledWorker, Roles},
};
use sha2::{Digest, Sha256};
use std::{
    ffi::{CString, OsStr},
    fs::File,
    io::{self, Read},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{
            fs::{FileExt, MetadataExt},
            process::CommandExt,
        },
    },
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

#[cfg(test)]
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

pub(super) const FONT_NAMES: [&str; 2] = ["LiberationSerif", "LiberationSerif-Bold"];

#[cfg(test)]
pub(super) const FONTS: [(&str, &str, &str); 2] = [
    (
        "/inspection-fonts/LiberationSerif-Regular.ttf",
        FONT_NAMES[0],
        "058ea80864aef09a23f45cbec2bb5400bc3dfbdea01c3f10538a21fcb497fb74",
    ),
    (
        "/inspection-fonts/LiberationSerif-Bold.ttf",
        FONT_NAMES[1],
        "d754ba427cfe0bca54ae052384baa8f842da5bd6550ad4da024ac441e7a7d5ce",
    ),
];
pub(super) const FONT_CONFIG: &str = r#"<?xml version="1.0"?>
<fontconfig>
<dir>/work/fonts</dir><cachedir>/work/home/cache</cachedir>
<alias><family>Times New Roman</family><prefer><family>Liberation Serif</family></prefer></alias>
</fontconfig>
"#;

#[cfg(test)]
pub(super) const WRITER_VERSION: &str = "26.8.0.0.alpha0 2c87e51eeaa2b413ff4ae097b2705eea1995d8e5";
#[cfg(test)]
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
    fn role(self) -> Roles {
        match self {
            Self::Writer => Roles::Launcher,
            Self::Info => Roles::PageInfo,
            Self::Raw | Self::Positions => Roles::PageText,
            Self::Raster => Roles::PageImage,
            Self::Fonts => Roles::PageFonts,
            Self::Runs => Roles::PageRuns,
        }
    }

    #[cfg(test)]
    fn controlled_binary(self) -> &'static str {
        TOOLS[match self {
            Self::Writer => 1,
            Self::Info => 7,
            Self::Raw | Self::Positions => 8,
            Self::Raster => 9,
            Self::Fonts => 10,
            Self::Runs => 11,
        }]
        .0
    }

    fn launch(self) -> (&'static [&'static str], &'static str) {
        use Tool::*;
        match self {
            Writer => (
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
            Info => (&[], "info"),
            Raw => (&["-raw", "-enc", "UTF-8"], "raw"),
            Positions => (&["-bbox-layout", "-cropbox", "-enc", "UTF-8"], "positions"),
            Raster => (&["-cropbox", "-r", "144", "-png"], "raster"),
            Fonts => (&[], "fonts"),
            Runs => (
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

#[cfg(test)]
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

#[cfg(test)]
pub(super) fn renderer_digest() -> &'static str {
    TOOLS[4].1
}
#[cfg(test)]
pub(super) fn decoder_digest() -> String {
    crate::contract::sha256(&serde_json::to_vec(&TOOLS[7..12]).expect("fixed decoder identities"))
}
#[cfg(test)]
pub(super) fn decoder_library_digest() -> &'static str {
    TOOLS[12].1
}

pub(super) use super::super::recorded_artifacts::{
    digest_file as digest, open_bounded, read_bounded,
};

type FontIdentity<'a> = (&'a str, &'a str, &'a str);

#[derive(Clone, Copy)]
pub(super) enum Runtime<'a> {
    #[cfg(test)]
    Controlled,
    Installed(InstalledWorker<'a>),
}

impl<'a> Runtime<'a> {
    pub(super) fn installed(self) -> Option<InstalledWorker<'a>> {
        match self {
            #[cfg(test)]
            Self::Controlled => None,
            Self::Installed(profile) => Some(profile),
        }
    }

    pub(super) fn configuration(self) -> Result<String, Failure> {
        match self {
            #[cfg(test)]
            Self::Controlled => configuration().map_err(|_| Failure::evidence()),
            Self::Installed(profile) => profile
                .configuration()
                .map(str::to_owned)
                .map_err(|_| Failure::custody()),
        }
    }

    pub(super) fn font(self, index: usize) -> FontIdentity<'static> {
        let name = FONT_NAMES[index];
        match self {
            #[cfg(test)]
            Self::Controlled => (name, "Liberation Serif 2.1.5", FONTS[index].2),
            Self::Installed(profile) => {
                let (font, _) = profile.member(FONT_ROLES[index]);
                (name, font.package, font.digest)
            }
        }
    }

    fn font_bytes(self, index: usize) -> io::Result<(&'static str, Vec<u8>)> {
        match self {
            #[cfg(test)]
            Self::Controlled => {
                let (path, _, _) = FONTS[index];
                Ok((path, read_bounded(Path::new(path), FONT_LIMIT)?))
            }
            Self::Installed(profile) => {
                let (font, handle) = profile.member(FONT_ROLES[index]);
                let count = usize::try_from(font.size)
                    .ok()
                    .filter(|&size| size as u64 <= FONT_LIMIT)
                    .ok_or_else(|| io::Error::other("installed font exceeds bound"))?;
                let mut bytes = vec![0; count];
                handle.read_exact_at(&mut bytes, 0)?;
                if handle.read_at(&mut [0], font.size)? != 0 {
                    return Err(io::Error::other("installed font length changed"));
                }
                Ok((font.path, bytes))
            }
        }
    }

    pub(super) fn render_tools(self) -> (ComponentIdentity, ComponentIdentity, ComponentIdentity) {
        use super::identity;
        match self {
            #[cfg(test)]
            Self::Controlled => (
                identity("LibreOffice Writer", WRITER_VERSION, renderer_digest()),
                identity("Poppler utilities", POPPLER_VERSION, &decoder_digest()),
                identity("libpoppler", POPPLER_VERSION, decoder_library_digest()),
            ),
            Self::Installed(profile) => {
                let (writer, _) = profile.member(Roles::Writer);
                let (decoder, _) = profile.member(Roles::PageInfo);
                let (library, _) = profile.member(Roles::DecoderLibrary);
                let tools = DECODERS.map(|role| {
                    let (member, _) = profile.member(role);
                    (member.path, member.digest)
                });
                let digest = sha256(&serde_json::to_vec(&tools).expect("fixed decoder identities"));
                (
                    identity("LibreOffice Writer", writer.package, writer.digest),
                    identity("Poppler utilities", decoder.package, &digest),
                    identity("libpoppler", library.package, library.digest),
                )
            }
        }
    }
}

const FONT_ROLES: [Roles; 2] = [Roles::RegularFont, Roles::BoldFont];
const DECODERS: [Roles; 5] = [
    Roles::PageInfo,
    Roles::PageText,
    Roles::PageImage,
    Roles::PageFonts,
    Roles::PageRuns,
];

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
        for index in 0..FONT_ROLES.len() {
            let (_, _, digest) = work.runtime.font(index);
            let (path, bytes) = work.runtime.font_bytes(index)?;
            let donor = Path::new(path);
            let name = donor
                .file_name()
                .and_then(OsStr::to_str)
                .expect("fixed font name");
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

    pub(super) fn hold_directory(&self) -> Result<File, Failure> {
        let path = self.members[0].path.parent().ok_or_else(Failure::custody)?;
        let directory = super::retained::Evidence::open_directory(path)?;
        self.verify_directory(&directory)?;
        Ok(directory)
    }

    pub(super) fn verify_directory(&self, directory: &File) -> io::Result<()> {
        self.current()?;
        let root = format!("/proc/self/fd/{}", directory.as_raw_fd());
        let names = std::fs::read_dir(&root)?
            .take(3)
            .collect::<io::Result<Vec<_>>>()?;
        if names.len() != 2 {
            return Err(io::Error::other("staged font inventory changed"));
        }
        for member in &self.members[..2] {
            let name = member
                .path
                .file_name()
                .ok_or_else(|| io::Error::other("staged font name missing"))?;
            if !names.iter().any(|entry| entry.file_name() == name)
                || super::file_identity(&Path::new(&root).join(name))? != member.identity
            {
                return Err(io::Error::other("staged font identity changed"));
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

const WRITER_LIBRARIES: [Roles; 3] = [Roles::WriterLibrary, Roles::WriterFilter, Roles::VclLibrary];
const WRITER_MEMBERS: [Roles; 7] = [
    Roles::Launcher,
    Roles::Splash,
    Roles::Writer,
    Roles::WriterLibrary,
    Roles::WriterFilter,
    Roles::VclLibrary,
    Roles::WriterVersion,
];

fn installed_path(profile: InstalledWorker<'_>, role: Roles) -> String {
    format!("/{}", profile.member(role).0.path)
}

fn installed_mounts(profile: InstalledWorker<'_>, tool: Tool) -> Vec<(i32, String)> {
    let decoder_members = [tool.role(), Roles::DecoderLibrary];
    let roles: &[Roles] = if matches!(tool, Tool::Writer) {
        &WRITER_MEMBERS
    } else {
        &decoder_members
    };
    roles
        .iter()
        .map(|&role| {
            let (member, file) = profile.member(role);
            (file.as_raw_fd(), format!("/{}", member.path))
        })
        .collect()
}

fn installed_loader(profile: InstalledWorker<'_>, tool: Tool, log: &str, actual: &str) -> bool {
    let writer = matches!(tool, Tool::Writer);
    let roles: &[Roles] = if writer {
        &WRITER_LIBRARIES
    } else {
        &[Roles::DecoderLibrary]
    };
    let libraries = roles
        .iter()
        .map(|&role| installed_path(profile, role))
        .collect::<Vec<_>>();
    let launchers = if writer {
        [Roles::Launcher, Roles::Splash]
            .map(|role| installed_path(profile, role))
            .to_vec()
    } else {
        Vec::new()
    };
    strict_loader(log, actual, &libraries, &launchers, |seen, expected| {
        // Fedora's decoder SONAME can resolve through the fixed usr-merge alias.
        // Match only the known spellings and the actual selected target.
        expected == installed_path(profile, Roles::DecoderLibrary)
            && matches!(
                seen,
                "/lib64/libpoppler.so.163"
                    | "/usr/lib64/libpoppler.so.163"
                    | "/lib64/libpoppler.so.163.0.0"
            )
            && std::fs::canonicalize(seen).is_ok_and(|path| path == Path::new(expected))
    })
}

fn strict_loader(
    log: &str,
    actual: &str,
    libraries: &[String],
    launchers: &[String],
    admitted_alias: impl Fn(&str, &str) -> bool,
) -> bool {
    fn leaf(path: &str) -> &str {
        path.rsplit('/').next().unwrap_or(path)
    }
    let same_role = |seen: &str, expected: &str| {
        let name = leaf(seen);
        let selected = leaf(expected);
        name == selected
            || selected.starts_with("libpoppler.so.") && name.starts_with("libpoppler.so")
            || selected.ends_with(".so")
                && name
                    .strip_prefix(selected)
                    .is_some_and(|tail| tail.starts_with('.'))
    };
    let mut program = None;
    let mut loaded = vec![None; libraries.len()];
    for line in log.lines() {
        let Some((pid, entry)) = line.trim().split_once(':') else {
            continue;
        };
        let entry = entry.trim_start();
        if let Some(path) = entry.strip_prefix("initialize program: ").map(str::trim) {
            if same_role(path, actual) {
                let Some(pid) = pid.parse::<u32>().ok().filter(|&value| value != 0) else {
                    return false;
                };
                if path != actual || program.replace(pid).is_some() {
                    return false;
                }
            } else if launchers
                .iter()
                .any(|launcher| same_role(path, launcher) && path != launcher.as_str())
                || matches!(
                    leaf(path),
                    "soffice.libreoffice"
                        | "soffice.bin"
                        | "pdfinfo"
                        | "pdftotext"
                        | "pdftoppm"
                        | "pdffonts"
                        | "pdftohtml"
                )
            {
                return false;
            }
        } else if let Some(path) = entry.strip_prefix("calling init: ").map(str::trim) {
            for (index, library) in libraries.iter().enumerate() {
                if same_role(path, library) {
                    let Some(pid) = pid.parse::<u32>().ok().filter(|&value| value != 0) else {
                        return false;
                    };
                    if (path != library.as_str() && !admitted_alias(path, library))
                        || loaded[index].replace(pid).is_some()
                    {
                        return false;
                    }
                }
            }
        }
    }
    program.is_some() && loaded.into_iter().all(|pid| pid == program)
}

pub(super) struct InstalledInput<'a> {
    pub(super) source: &'a File,
    pub(super) directory: &'a File,
    pub(super) fonts: &'a FontOpens,
    pub(super) current: &'a dyn Fn() -> Result<(), Failure>,
}

pub(super) enum RunInput<'a> {
    Writer(Option<InstalledInput<'a>>),
    Decoder(&'a Pdf),
}

pub(super) fn run(
    work: &Work,
    tool: Tool,
    native_args: &[&OsStr],
    label: &str,
    deadline: Instant,
    interrupted: &AtomicBool,
    input: RunInput<'_>,
) -> Result<Vec<u8>, Failure> {
    let (pdf, original) = match input {
        RunInput::Writer(original) => (None, original),
        RunInput::Decoder(pdf) => (Some(pdf), None),
    };
    if let Some(pdf) = pdf {
        pdf.check()?;
    }
    if Instant::now() >= deadline {
        return Err(Failure::exited(EndReason::TimedOut));
    }
    if interrupted.load(Ordering::Acquire) {
        return Err(Failure::exited(EndReason::Interrupted));
    }
    #[cfg(test)]
    let controlled_binary = tool.controlled_binary();
    let (options, tool_label) = tool.launch();
    let writer = matches!(tool, Tool::Writer);
    let (binary, actual, mut child, mounts) = match work.runtime {
        #[cfg(test)]
        Runtime::Controlled => (
            controlled_binary.to_owned(),
            if writer {
                TOOLS[4].0
            } else {
                controlled_binary
            }
            .to_owned(),
            Command::new(TOOLS[0].0),
            Vec::new(),
        ),
        Runtime::Installed(profile) => {
            let (_, sandbox) = profile.member(Roles::Sandbox);
            let mut command = Command::new(format!("/proc/self/fd/{}", sandbox.as_raw_fd()));
            command.arg0(installed_path(profile, Roles::Sandbox));
            (
                installed_path(profile, tool.role()),
                installed_path(profile, if writer { Roles::Writer } else { tool.role() }),
                command,
                installed_mounts(profile, tool),
            )
        }
    };
    if writer && work.runtime.installed().is_some() != original.is_some() {
        return Err(Failure::custody());
    }
    let stdout = work.file(&format!("decode/{label}.stdout"))?;
    let stderr = work.file(&format!("decode/{label}.stderr"))?;
    child.env_clear().args([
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
    ]);
    match work.runtime {
        #[cfg(test)]
        Runtime::Controlled => {
            child.args(["--ro-bind", "/inspection-writer", "/inspection-writer"]);
        }
        Runtime::Installed(_) => {
            for (fd, destination) in &mounts {
                child
                    .arg("--ro-bind")
                    .arg(format!("/proc/self/fd/{fd}"))
                    .arg(destination);
            }
        }
    }
    let mut inherited: Vec<_> = mounts.iter().map(|(fd, _)| *fd).collect();
    // The writable mount must remain the freshly created worker directory.
    // Only its descriptor is inherited, never the staging or workspace parent.
    let work_root = match work.runtime {
        #[cfg(test)]
        Runtime::Controlled => work.path.clone(),
        Runtime::Installed(_) => {
            let fd = work.directory()?.as_raw_fd();
            inherited.push(fd);
            std::path::PathBuf::from(format!("/proc/self/fd/{fd}"))
        }
    };
    child.arg("--bind").arg(&work_root).arg("/work");
    if let Some(input) = &original {
        for (file, mount) in [
            (input.source, "/work/saved.docx"),
            (input.directory, "/work/fonts"),
            (&input.fonts.held[2], "/work/fonts.conf"),
        ] {
            let fd = file.as_raw_fd();
            inherited.push(fd);
            child.args(["--ro-bind", &format!("/proc/self/fd/{fd}"), mount]);
        }
    } else {
        child
            .arg("--ro-bind")
            .arg(work_root.join("saved.docx"))
            .args(["/work/saved.docx", "--ro-bind"])
            .arg(work_root.join("fonts"))
            .arg("/work/fonts");
    }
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
            binary.as_str(),
        ])
        .args(options)
        .args(native_args)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr)
        .process_group(0);
    // Keep the worker's inherited descriptors and per-file writes bounded before exec.
    inherited.extend(descriptor);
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
            for &fd in &inherited {
                if libc::fcntl(fd, libc::F_SETFD, 0) != 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    if let Some(profile) = work.runtime.installed() {
        if let Some(input) = &original {
            (input.current)()?;
            input.fonts.verify_directory(input.directory)?;
        } else {
            profile.configuration().map_err(|_| Failure::custody())?;
            if let Some(pdf) = pdf {
                pdf.check()?;
            }
        }
        work.directory()?;
        if !(work.owner)() {
            return Err(Failure::custody());
        }
        super::check_active(deadline, interrupted)?;
    }
    let launched = Instant::now();
    let mut child = child
        .spawn()
        .map_err(|_| Failure::exited(EndReason::RenderFailed))?;
    #[cfg(test)]
    let mut worker_observed = false;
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
        #[cfg(test)]
        if work.observer.is_some()
            && !worker_observed
            && let Some(pid) = active_descendant(child.id(), &actual)
        {
            worker_observed = true;
            work.observe(Observation::WorkerRunning {
                label,
                pid,
                deadline,
            });
            continue;
        }
        if !(work.owner)() || work.directory().is_err() {
            break EndReason::CustodyUnconfirmed;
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
                let proved = match work.runtime {
                    #[cfg(test)]
                    Runtime::Controlled => {
                        let libraries: &[&str] = if writer {
                            &[TOOLS[5].0, TOOLS[6].0]
                        } else {
                            &[TOOLS[12].0]
                        };
                        loader_mentions(loader, "initialize program: ", &actual)
                            && libraries
                                .iter()
                                .all(|library| loader_mentions(loader, "calling init: ", library))
                    }
                    Runtime::Installed(profile) => {
                        profile.configuration().map_err(|_| Failure::custody())?;
                        if let Some(input) = &original {
                            input.fonts.verify_directory(input.directory)?;
                        }
                        installed_loader(profile, tool, loader, &actual)
                    }
                };
                if !proved {
                    #[cfg(test)]
                    if matches!(work.runtime, Runtime::Controlled) {
                        for line in loader.lines().filter(|line| {
                            [
                                "soffice.bin",
                                "libswlo",
                                "libpdffilter",
                                "libpoppler",
                                binary.as_str(),
                            ]
                            .iter()
                            .any(|name| line.contains(name))
                                && (line.contains("calling init:")
                                    || line.contains("initialize program:"))
                        }) {
                            eprintln!("{line}");
                        }
                        eprintln!("unconfirmed runtime identity for {tool_label}");
                    }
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
            #[cfg(test)]
            Ok(None) if work.observer.is_some() && !worker_observed => {
                thread::sleep(Duration::from_millis(2));
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(_) => break EndReason::RenderFailed,
        }
    };
    // Bubblewrap owns a private PID namespace. Reaping its supervisor is the exit witness.
    // Unknown termination stays fenced and does not permit a retry.
    #[cfg(test)]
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
    #[cfg(test)]
    work.observe(Observation::WorkerSettlement {
        label,
        launched,
        detected,
        settled: Instant::now(),
        cleanup,
    });
    Err(Failure { reason, cleanup })
}

#[cfg(test)]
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

#[cfg(test)]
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

#[cfg(test)]
mod installed_runtime_tests {
    use super::*;

    #[test]
    fn installed_writer_requires_the_exact_executable_and_all_libraries_from_one_process() {
        let writer = "/usr/lib64/libreoffice/program/soffice.bin";
        let libraries = ["libswlo.so", "libpdffilterlo.so", "libvcllo.so"]
            .map(|name| format!("/usr/lib64/libreoffice/program/{name}"));
        let launchers =
            ["soffice", "oosplash"].map(|name| format!("/usr/lib64/libreoffice/program/{name}"));
        let log = format!(
            "10: initialize program: {}\n11: initialize program: {writer}\n11: calling init: {}\n11: calling init: {}\n11: calling init: {}\n",
            launchers[1], libraries[0], libraries[1], libraries[2],
        );
        let accepts = |log: &str| strict_loader(log, writer, &libraries, &launchers, |_, _| false);
        assert!(accepts(&log));
        for broken in [
            log.replace(&format!("11: calling init: {}\n", libraries[2]), ""),
            log.replace(&libraries[2], "/other/program/libvcllo.so"),
            log.replace(writer, "/inspection-writer/program/soffice.bin"),
            log.replace(&launchers[1], "/other/program/oosplash"),
            log.replace(
                &format!("11: calling init: {}", libraries[1]),
                &format!("17: calling init: {}", libraries[1]),
            ),
            format!("{log}12: initialize program: {writer}\n"),
            format!("{log}11: calling init: {}\n", libraries[2]),
            format!("{log}11: calling init: /other/program/libswlo.so.1\n"),
        ] {
            assert!(!accepts(&broken), "{broken}");
        }
    }

    #[test]
    fn installed_decoder_rejects_an_unqualified_library_alias_or_other_decoder() {
        let executable = "/usr/bin/pdfinfo";
        let selected = "/usr/lib64/libpoppler.so.163.0.0";
        let alias = "/lib64/libpoppler.so.163";
        let accept = |log: &str| {
            strict_loader(
                log,
                executable,
                &[selected.into()],
                &[],
                |path, expected| path == alias && expected == selected,
            )
        };
        let log = format!("8: calling init: {alias}\n8: initialize program: {executable}\n");
        assert!(accept(&log));
        assert!(!accept(&log.replace(alias, "/another/libpoppler.so.163")));
        assert!(!accept(&format!(
            "{log}9: initialize program: /usr/bin/pdftotext\n"
        )));
    }

    #[test]
    fn held_staged_fonts_reject_added_or_substituted_members_without_crediting_a_read() {
        let stage = tempfile::tempdir().unwrap();
        let work = Work::create(stage.path(), "d19043aa-f860-4f66-95ff-8d15b3c074c2").unwrap();
        let mut members = Vec::new();
        for leaf in ["fonts/regular.ttf", "fonts/bold.ttf", "fonts.conf"] {
            work.write(leaf, b"synthetic staged bytes").unwrap();
            let path = work.path.join(leaf);
            members.push(StagedMember {
                identity: super::super::file_identity(&path).unwrap(),
                digest: sha256(b"synthetic staged bytes"),
                path,
            });
        }
        let fonts = StagedFonts(members).arm().unwrap();
        let directory = fonts.hold_directory().unwrap();
        assert_eq!(fonts.observed().unwrap(), [false; 2]);
        work.write("fonts/extra.ttf", b"unapproved font").unwrap();
        assert!(fonts.verify_directory(&directory).is_err());
        std::fs::remove_file(work.path.join("fonts/extra.ttf")).unwrap();
        let regular = work.path.join("fonts/regular.ttf");
        std::fs::rename(&regular, work.path.join("original.ttf")).unwrap();
        work.write("fonts/regular.ttf", b"synthetic staged bytes")
            .unwrap();
        assert!(fonts.verify_directory(&directory).is_err());
    }
}
