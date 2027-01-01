//! Invented accounts. Nothing here reads the lists of this computer except the
//! one test which only asks whether they can be read.
use super::*;
use std::{fs::Permissions, os::unix::fs::PermissionsExt};

const USER: u32 = 4001;
const GROUP: u32 = 4002;

fn lists() -> AccountLists {
    AccountLists {
        name_services: Some(
            "# comment\npasswd: files [NOTFOUND=return] systemd\ngroup: sss [SUCCESS=merge] files\n\
             hosts: dns\n"
                .into(),
        ),
        accounts: Some(format!(
            "root:x:0:0::/root:/bin/sh\nmira:x:{USER}:{GROUP}::/srv/mira:/bin/sh\n"
        )),
        groups: Some(format!("root:x:0:\nmira:x:{GROUP}:\nwheel:x:10:mira\n")),
        directory_service_running: false,
        account_name: Some("mira".into()),
        group: Some(("mira".into(), vec![])),
    }
}

#[test]
fn only_a_group_of_ones_own_with_no_other_member_is_theirs_alone() {
    let alone = |change: fn(&mut AccountLists)| {
        let mut found = lists();
        change(&mut found);
        group_is_theirs_alone(USER, GROUP, &found)
    };
    assert!(alone(|_| {}));
    assert!(alone(|found| {
        found.group = Some(("mira".into(), vec!["mira".into()]));
        found.groups = Some(format!("mira:x:{GROUP}:mira\n"));
    }));
    let refused: [fn(&mut AccountLists); 18] = [
        |found| found.accounts = None,
        |found| found.groups = None,
        |found| found.name_services = None,
        |found| found.account_name = None,
        |found| found.group = None,
        |found| found.group = Some(("users".into(), vec![])),
        |found| found.group = Some(("mira".into(), vec!["noor".into()])),
        |found| found.groups = Some(format!("mira:x:{GROUP}:noor\n")),
        |found| found.groups = Some(format!("mira:x:{GROUP}:\nteam:x:{GROUP}:\n")),
        |found| found.groups = Some("root:x:0:\n".into()),
        |found| found.groups = Some(format!("mira:x:{GROUP}:\n+\n")),
        |found| found.accounts = Some("root:x:0:0::/root:/bin/sh\n".into()),
        |found| {
            let list = found.accounts.as_mut().unwrap();
            list.push_str(&format!("noor:x:4003:{GROUP}::/srv/noor:/bin/sh\n"));
        },
        |found| {
            found
                .accounts
                .as_mut()
                .unwrap()
                .push_str("unreadable line\n")
        },
        |found| found.name_services = Some("passwd: files ldap\ngroup: files\n".into()),
        |found| found.name_services = Some("passwd: files\ngroup: files winbind\n".into()),
        |found| found.name_services = Some("passwd: files\n".into()),
        |found| found.directory_service_running = true,
    ];
    for (case, change) in refused.into_iter().enumerate() {
        assert!(!alone(change), "case {case}");
    }
    assert!(!group_is_theirs_alone(USER, GROUP + 1, &lists()));
}

fn list(entries: &[(u16, u16, u32)]) -> Vec<u8> {
    let mut bytes = 2_u32.to_le_bytes().to_vec();
    for (tag, permissions, number) in entries {
        bytes.extend(tag.to_le_bytes());
        bytes.extend(permissions.to_le_bytes());
        bytes.extend(number.to_le_bytes());
    }
    bytes
}

#[test]
fn an_access_list_may_give_write_permission_to_nobody_else() {
    let none = u32::MAX;
    let with = |named: (u16, u16, u32), mask| {
        let entries = [
            (0x01, 7, none),
            named,
            (0x04, 7, none),
            (0x10, mask, none),
            (0x20, 5, none),
        ];
        entries_add_nobody(&list(&entries), USER, GROUP)
    };
    assert!(with((0x02, 7, USER), 7));
    assert!(with((0x08, 7, GROUP), 7));
    assert!(with((0x02, 5, 4003), 7));
    assert!(with((0x02, 7, 4003), 5));
    assert!(!with((0x02, 7, 4003), 7));
    assert!(!with((0x08, 6, 4004), 7));
    assert!(!with((0x40, 0, 0), 7));
    assert!(!entries_add_nobody(&[], USER, GROUP));
    assert!(!entries_add_nobody(&[2, 0, 0, 0, 1], USER, GROUP));
}

fn invented_own_group(user: u32, _: u32) -> AccountLists {
    let group = unsafe { libc::getegid() };
    AccountLists {
        name_services: Some("passwd: files\ngroup: files\n".into()),
        accounts: Some(format!("mira:x:{user}:{group}::/srv/mira:/bin/sh\n")),
        groups: Some(format!("mira:x:{group}:\n")),
        directory_service_running: false,
        account_name: Some("mira".into()),
        group: Some(("mira".into(), vec![])),
    }
}

#[test]
fn a_folder_counts_its_permission_bits_and_its_access_list() {
    let folder = tempfile::tempdir().unwrap();
    let user = unsafe { libc::geteuid() };
    let writes = |mode| {
        fs::set_permissions(folder.path(), Permissions::from_mode(mode)).unwrap();
        let metadata = fs::metadata(folder.path()).unwrap();
        only_owner_writes(folder.path(), &metadata, user, invented_own_group)
    };
    assert!(writes(0o700));
    assert!(writes(0o755));
    assert!(writes(0o775));
    assert!(!writes(0o777));
    assert!(!writes(0o702));
    let shared = list(&[
        (0x01, 7, u32::MAX),
        (0x02, 7, user),
        (0x04, 5, u32::MAX),
        (0x10, 7, u32::MAX),
        (0x20, 5, u32::MAX),
    ]);
    let path = CString::new(folder.path().as_os_str().as_bytes()).unwrap();
    let set = unsafe {
        libc::setxattr(
            path.as_ptr(),
            c"system.posix_acl_access".as_ptr(),
            shared.as_ptr().cast(),
            shared.len(),
            0,
        )
    };
    assert_eq!(set, 0, "this file system keeps access control lists");
    let metadata = fs::metadata(folder.path()).unwrap();
    // The list names the account which runs the test, so the question is asked
    // for another one: only a number which exists can be written into a list.
    assert!(!only_owner_writes(
        folder.path(),
        &metadata,
        user.wrapping_add(1),
        invented_own_group
    ));
}

#[test]
fn the_lists_of_this_computer_can_be_read() {
    let (user, group) = unsafe { (libc::geteuid(), libc::getegid()) };
    let found = system_lists(user, group);
    assert!(found.accounts.is_some() && found.groups.is_some());
}
