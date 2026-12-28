//! Check the user manager's actual unified hierarchy before copying any inputs.
//! Never change limits or signal a process through a discovered group.
use super::Status;
use std::{
    fs::{self, File},
    io::{self, Read},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::PathBuf,
};

const ROOT: &str = "/sys/fs/cgroup";
const UNIT: &str = "kareero-letter-model-test.scope";
const CEILING: u64 = 5 << 30;
const REQUIRED: u64 = CEILING + (2 << 30);
type Result<T> = std::result::Result<T, Status>;

fn ensure(condition: bool) -> Result<()> {
    condition.then_some(()).ok_or(Status::Isolation)
}

fn enough(bytes: u64) -> Result<()> {
    (bytes >= REQUIRED).then_some(()).ok_or(Status::Memory)
}

fn number(text: &str) -> Result<u64> {
    ensure(text.bytes().all(|b| b.is_ascii_digit()))?;
    text.parse().map_err(|_| Status::Isolation)
}

fn field<'a>(text: &'a str, key: &str) -> Result<&'a str> {
    let mut values = text.lines().filter_map(|line| {
        let (name, value) = line.split_once(' ')?;
        (name == key).then_some(value.trim())
    });
    let value = values.next().ok_or(Status::Isolation)?;
    ensure(values.next().is_none())?;
    Ok(value)
}

fn memory(text: &str) -> Result<()> {
    let kb = field(text, "MemAvailable:")?
        .strip_suffix(" kB")
        .ok_or(Status::Isolation)?;
    enough(
        number(kb.trim())?
            .checked_mul(1024)
            .ok_or(Status::Isolation)?,
    )
}

fn headroom(current: u64, limit: &str) -> Result<()> {
    if limit == "max" {
        return Ok(());
    }
    enough(number(limit)?.saturating_sub(current))
}

fn read(path: impl AsRef<std::path::Path>) -> Result<String> {
    const LIMIT: u64 = 256 * 1024;
    let mut text = String::new();
    File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .and_then(|file| file.take(LIMIT + 1).read_to_string(&mut text))
        .map_err(|_| Status::Isolation)?;
    ensure(text.len() as u64 <= LIMIT)?;
    Ok(text)
}

fn descriptor(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

fn control(dir: &File, name: &str) -> Result<String> {
    Ok(read(descriptor(dir).join(name))?.trim_end().to_owned())
}

fn directory(path: PathBuf) -> io::Result<File> {
    File::options()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)
}

fn ancestors(uid: u32) -> [String; 4] {
    [
        "user.slice".into(),
        format!("user-{uid}.slice"),
        format!("user@{uid}.service"),
        "app.slice".into(),
    ]
}

fn unit_path(uid: u32) -> String {
    format!("/{}/{UNIT}", ancestors(uid).join("/"))
}

fn user() -> u32 {
    // SAFETY: getuid takes no arguments and returns the caller's real UID.
    unsafe { libc::getuid() }
}

// Only the intended user scope's ancestors constrain this allocation. The
// desktop itself can live in an unrelated, more tightly bounded leaf.
fn parent(check_memory: bool, before_start: bool) -> Result<File> {
    let uid = user();
    ensure(uid != 0)?;
    if check_memory {
        memory(&read("/proc/meminfo")?)?;
    }
    let mounts = read("/proc/self/mountinfo")?;
    let mut groups = mounts
        .lines()
        .filter(|line| line.split_ascii_whitespace().nth(4) == Some(ROOT));
    let mount = groups.next().ok_or(Status::Isolation)?;
    ensure(
        groups.next().is_none()
            && mount.split_ascii_whitespace().nth(3) == Some("/")
            && mount.contains(" - cgroup2 "),
    )?;
    let mut dir = directory(ROOT.into()).map_err(|_| Status::Isolation)?;
    let device = dir.metadata().map_err(|_| Status::Isolation)?.dev();
    for component in ancestors(uid) {
        dir = match directory(descriptor(&dir).join(&component)) {
            Ok(next) => next,
            // The first user application can cause systemd to create this slice.
            Err(e)
                if before_start
                    && component == "app.slice"
                    && e.kind() == io::ErrorKind::NotFound =>
            {
                break;
            }
            Err(_) => return Err(Status::Isolation),
        };
        ensure(dir.metadata().map_err(|_| Status::Isolation)?.dev() == device)?;
        if check_memory {
            let current = number(&control(&dir, "memory.current")?)?;
            for limit in ["memory.max", "memory.high"] {
                headroom(current, &control(&dir, limit)?)?;
            }
        }
    }
    Ok(dir)
}

// A collision never gives us control of another instance's group. Identify
// an incumbent only while the same held directory proves it is occupied.
pub(super) fn occupied() -> bool {
    let path = PathBuf::from(format!("{ROOT}{}", unit_path(user())));
    let Ok(group) = directory(path.clone()) else {
        return false;
    };
    let current = || fs::read_link(descriptor(&group)).is_ok_and(|name| name == path);
    current()
        && control(&group, "cgroup.events").is_ok_and(|state| field(&state, "populated") == Ok("1"))
        && current()
}

pub(super) fn available() -> Result<()> {
    if occupied() {
        return Err(Status::Busy);
    }
    parent(true, true).map(drop)
}

fn membership(text: &str, uid: u32) -> Result<()> {
    let mut unified = false;
    let mut classifier = false;
    for line in text.lines() {
        let mut fields = line.splitn(3, ':');
        match (fields.next(), fields.next(), fields.next()) {
            (Some("0"), Some(""), Some(path)) if !unified && path == unit_path(uid) => {
                unified = true
            }
            (Some(id), Some("net_cls"), Some(path))
                if !classifier && number(id)? > 0 && path.starts_with('/') =>
            {
                classifier = true;
            }
            _ => return Err(Status::Isolation),
        }
    }
    ensure(unified)
}

fn verify(pid: u32, mut get: impl FnMut(&str) -> Result<String>) -> Result<()> {
    ensure(
        pid > 0
            && get("cgroup.type")? == "domain"
            && get("cgroup.procs")? == pid.to_string()
            && field(&get("cgroup.stat")?, "nr_descendants")? == "0"
            && field(&get("cgroup.events")?, "populated")? == "1",
    )?;
    ensure(
        number(&get("memory.max")?)? == CEILING
            && number(&get("memory.current")?)? <= CEILING
            && get("memory.swap.max")? == "0"
            && get("memory.swap.current")? == "0"
            && get("pids.max")? == "64"
            && (1..=64).contains(&number(&get("pids.current")?)?),
    )?;
    let cpu = get("cpu.max")?;
    let (quota, period) = cpu.split_once(' ').ok_or(Status::Isolation)?;
    let period = number(period)?;
    ensure((1000..=1_000_000).contains(&period) && number(quota)? == period * 6)
}

pub(super) struct Scope {
    parent: File,
    dir: File,
}

impl Scope {
    fn bind(pid: u32, check_memory: bool) -> Result<Self> {
        let parent = parent(check_memory, false)?;
        let dir = directory(descriptor(&parent).join(UNIT)).map_err(|_| Status::Isolation)?;
        let path = format!("/proc/{pid}/cgroup");
        membership(&read(&path)?, user())?;
        verify(pid, |name| control(&dir, name))?;
        // Older cgroup v2 kernels have no burst facility.
        if descriptor(&dir)
            .join("cpu.max.burst")
            .try_exists()
            .map_err(|_| Status::Isolation)?
        {
            ensure(control(&dir, "cpu.max.burst")? == "0")?;
        }
        membership(&read(&path)?, user())?;
        let scope = Self { parent, dir };
        ensure(scope.current())?;
        Ok(scope)
    }

    pub(super) fn observe(pid: u32) -> Result<Self> {
        Self::bind(pid, false)
    }

    fn current(&self) -> bool {
        let Ok(held) = self.dir.metadata() else {
            return false;
        };
        let Ok(parent) = self.parent.metadata() else {
            return false;
        };
        let name = descriptor(&self.parent).join(UNIT);
        held.dev() == parent.dev()
            && fs::symlink_metadata(name).is_ok_and(|info| {
                info.is_dir() && info.dev() == held.dev() && info.ino() == held.ino()
            })
            && fs::read_link(descriptor(&self.dir))
                .is_ok_and(|p| p == std::path::Path::new(&format!("{ROOT}{}", unit_path(user()))))
    }

    pub(super) fn retired(&self) -> bool {
        // A missing proc entry, an unreadable events file or a different
        // directory under the same name is not evidence of retirement.
        if self.current()
            && control(&self.dir, "cgroup.events")
                .is_ok_and(|events| field(&events, "populated") == Ok("0"))
            && self.current()
        {
            return true;
        }
        let deleted = PathBuf::from(format!("{ROOT}{} (deleted)", unit_path(user())));
        fs::read_link(descriptor(&self.dir)).is_ok_and(|p| p == deleted)
            && fs::read_link(descriptor(&self.parent))
                .is_ok_and(|p| Some(p.as_path()) == deleted.parent())
            && fs::symlink_metadata(descriptor(&self.parent).join(UNIT))
                .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
    }
}

pub(super) fn enter() -> Result<()> {
    Scope::bind(std::process::id(), true).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserve_is_required_globally_and_at_every_bounded_ancestor() {
        assert_eq!(
            memory("MemFree: 1 kB\nMemAvailable:     7340032 kB\n"),
            Ok(())
        );
        assert_eq!(memory("MemAvailable: 7340031 kB"), Err(Status::Memory));
        for text in [
            "MemFree: 8000000 kB",
            "MemAvailable: 8000000 MB",
            "MemAvailable: 18446744073709551615 kB",
            "MemAvailable: 8000000 kB\nMemAvailable: 1 kB",
        ] {
            assert_eq!(memory(text), Err(Status::Isolation));
        }
        let limit = (REQUIRED + 100).to_string();
        assert_eq!(headroom(100, &limit), Ok(()));
        assert_eq!(headroom(101, &limit), Err(Status::Memory));
        assert_eq!(headroom(101, "10"), Err(Status::Memory));
        assert_eq!(headroom(101, "max"), Ok(()));
        assert_eq!(headroom(101, "-1"), Err(Status::Isolation));
    }

    #[test]
    fn require_one_unified_membership_of_the_exact_user_scope() {
        let own = "0::/user.slice/user-42.slice/user@42.service/app.slice/kareero-letter-model-test.scope";
        assert_eq!(membership(own, 42), Ok(()));
        assert_eq!(membership(&format!("1:net_cls:/\n{own}\n"), 42), Ok(()));
        assert_eq!(membership(own, 43), Err(Status::Isolation));
        for wrong in [
            "1:net_cls:/".into(),
            format!("{own}\n{own}"),
            format!("{own}/child"),
            own.replace("app.slice", "other.slice"),
            own.replace("0::", "1:cpu:"),
            own.replace("app.slice", "other.slice/../app.slice"),
        ] {
            assert_eq!(membership(&wrong, 42), Err(Status::Isolation));
        }
    }

    #[test]
    fn require_effective_limits_and_a_single_initial_owner() {
        let controls = [
            ("cgroup.type", "domain"),
            ("cgroup.procs", "92"),
            ("cgroup.stat", "nr_descendants 0\nnr_dying_descendants 0"),
            ("cgroup.events", "populated 1\nfrozen 0"),
            ("memory.max", "5368709120"),
            ("memory.current", "65536"),
            ("memory.swap.max", "0"),
            ("memory.swap.current", "0"),
            ("pids.max", "64"),
            ("pids.current", "2"),
            ("cpu.max", "600000 100000"),
        ];
        let check = |key: &str, replacement: &str| {
            verify(92, |name| {
                if name == key {
                    return Ok(replacement.to_owned());
                }
                controls
                    .iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| v.to_string())
                    .ok_or(Status::Isolation)
            })
        };
        assert_eq!(check("", ""), Ok(()));
        assert_eq!(check("cpu.max", "60000 10000"), Ok(()));
        for (key, wrong) in [
            ("cgroup.procs", "93"),
            ("cgroup.procs", "92\n93"),
            ("cgroup.events", "populated 0"),
            ("cgroup.stat", "nr_descendants 1"),
            ("memory.max", "max"),
            ("memory.max", "5368709121"),
            ("memory.current", "5368709121"),
            ("memory.swap.max", "1"),
            ("memory.swap.current", "1"),
            ("pids.max", "65"),
            ("pids.current", "65"),
            ("cpu.max", "max 100000"),
            ("cpu.max", "600001 100000"),
            ("cpu.max", "0 0"),
            ("cpu.max", "1 18446744073709551615"),
        ] {
            assert_eq!(check(key, wrong), Err(Status::Isolation));
        }
        assert_eq!(
            verify(92, |_| Err(Status::Isolation)),
            Err(Status::Isolation)
        );
    }

    #[test]
    fn missing_or_crossed_events_are_not_evidence_of_an_empty_scope() {
        for events in ["", "populated 1", "frozen 0", "populated 0\npopulated 1"] {
            assert_ne!(field(events, "populated"), Ok("0"));
        }
        assert_eq!(field("populated 0\nfrozen 0", "populated"), Ok("0"));
    }
}
