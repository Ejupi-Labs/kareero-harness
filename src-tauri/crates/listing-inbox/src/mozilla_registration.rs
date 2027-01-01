use crate::host::{FIREFOX_PRINCIPAL, HOST_NAME, PAIRING_FILENAME};
use ordinary_store::only_owner_writes::{Lookup, only_owner_writes, system_lists};
use rustix::fs::OFlags;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// Device, inode and SHA-256 as written at installation. A restart can renumber
/// the disk, so only the path, owner, mode and bytes identify the file.
type Identity = (u64, u64, String);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Installation {
    version: u8,
    id: String,
    browser: String,
    origin: String,
    #[serde(rename = "manifestPath")]
    manifest_path: PathBuf,
    files: Files,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Files {
    executable: Identity,
    manifest: Identity,
    pairing: Identity,
}

fn deny() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

fn owned_file(
    path: &Path,
    uid: u32,
    mode: u32,
    limit: u64,
    lookup: Lookup,
) -> io::Result<(File, Metadata)> {
    let parent = path.parent().ok_or_else(deny)?;
    for ancestor in parent.ancestors() {
        let metadata = fs::symlink_metadata(ancestor)?;
        let owner = metadata.uid();
        let writable = !only_owner_writes(ancestor, &metadata, uid, lookup);
        let sticky_root = owner == 0 && metadata.mode() & 0o1000 != 0;
        if !metadata.is_dir()
            || (owner != 0 && owner != uid)
            || (writable && !sticky_root)
            || (ancestor == parent && (owner != uid || writable))
        {
            return Err(deny());
        }
    }
    if fs::canonicalize(path)?.as_os_str() != path.as_os_str() {
        return Err(deny());
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != uid || meta.mode() & 0o7777 != mode || meta.len() > limit {
        return Err(deny());
    }
    Ok((file, meta))
}

// The caller receives the same bytes that contribute to the verified digest.
fn checked_file(
    path: &Path,
    uid: u32,
    mode: u32,
    limit: u64,
    identity: &Identity,
    mut output: impl Write,
    lookup: Lookup,
) -> io::Result<()> {
    let (file, meta) = owned_file(path, uid, mode, limit, lookup)?;
    let mut digest = Sha256::new();
    let mut input = file.take(limit + 1);
    let mut buffer = [0; 8192];
    let mut size = 0;
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        let bytes = &buffer[..count];
        digest.update(bytes);
        output.write_all(bytes)?;
        size += count as u64;
    }
    if size != meta.len() || format!("{:x}", digest.finalize()) != identity.2 {
        return Err(deny());
    }
    Ok(())
}

pub(crate) fn verify(argument: &OsStr, directory: &Path, uid: u32) -> io::Result<String> {
    check_registration(
        argument,
        directory,
        uid,
        &dirs::home_dir().ok_or_else(deny)?,
        &std::env::current_exe()?,
        system_lists,
    )
}

fn check_registration(
    argument: &OsStr,
    directory: &Path,
    uid: u32,
    home: &Path,
    executable: &Path,
    lookup: Lookup,
) -> io::Result<String> {
    let manifest = home
        .join(".mozilla/native-messaging-hosts")
        .join(format!("{HOST_NAME}.json"));
    let binary = directory.join("native-messaging/kareero-listing-host");
    if argument != manifest.as_os_str() || executable.as_os_str() != binary.as_os_str() {
        return Err(deny());
    }
    let (record, _) = owned_file(
        &directory.join("listing-host-install.json"),
        uid,
        0o600,
        8192,
        lookup,
    )?;
    let record: Installation = serde_json::from_reader(record.take(8193)).map_err(|_| deny())?;
    let transaction = uuid::Uuid::parse_str(&record.id).map_err(|_| deny())?;
    if transaction.to_string() != record.id
        || record.version != 1
        || record.browser != "firefox"
        || record.origin != FIREFOX_PRINCIPAL
        || record.manifest_path.as_os_str() != manifest.as_os_str()
    {
        return Err(deny());
    }
    checked_file(
        &binary,
        uid,
        0o700,
        128 * 1024 * 1024,
        &record.files.executable,
        io::sink(),
        lookup,
    )?;
    let mut pairing = Vec::new();
    checked_file(
        &directory.join(PAIRING_FILENAME),
        uid,
        0o600,
        100,
        &record.files.pairing,
        &mut pairing,
        lookup,
    )?;
    let principal = std::str::from_utf8(&pairing).map_err(|_| deny())?;
    let principal = principal.strip_suffix('\n').unwrap_or(principal);
    if principal != record.origin {
        return Err(deny());
    }
    let mut contents = Vec::new();
    checked_file(
        &manifest,
        uid,
        0o600,
        8192,
        &record.files.manifest,
        &mut contents,
        lookup,
    )?;
    let descriptor: serde_json::Value = serde_json::from_slice(&contents).map_err(|_| deny())?;
    if descriptor
        != serde_json::json!({
            "name": HOST_NAME, "description": "Review a browser listing in Kareero", "path": binary,
            "type": "stdio", "allowed_extensions": ["listing-inbox@kareero.org"],
        })
    {
        return Err(deny());
    }
    Ok(principal.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ordinary_store::only_owner_writes::AccountLists;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn fixture_file(path: &Path, bytes: &[u8], mode: u32) -> Identity {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        let meta = fs::metadata(path).unwrap();
        (
            meta.dev(),
            meta.ino(),
            format!("{:x}", Sha256::digest(bytes)),
        )
    }

    struct Registration {
        home: tempfile::TempDir,
        app: PathBuf,
        manifest: PathBuf,
        exe: PathBuf,
        record: serde_json::Value,
    }

    fn registration() -> Registration {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let app = home.join("data/com.ejupilabs.kareero");
        let manifest = home
            .join(".mozilla/native-messaging-hosts")
            .join(format!("{HOST_NAME}.json"));
        let exe = app.join("native-messaging/kareero-listing-host");
        let pair = app.join(PAIRING_FILENAME);
        let descriptor = serde_json::to_vec(&serde_json::json!({
            "name": HOST_NAME, "description": "Review a browser listing in Kareero", "path": exe,
            "type":"stdio", "allowed_extensions": ["listing-inbox@kareero.org"],
        }))
        .unwrap();
        let record = serde_json::json!({
            "version":1,"id":uuid::Uuid::new_v4().to_string(),"browser":"firefox","origin":FIREFOX_PRINCIPAL,"manifestPath":manifest,
            "files": {
                "pairing": fixture_file(&pair,FIREFOX_PRINCIPAL.as_bytes(),0o600),
                "executable": fixture_file(&exe,b"inert test data",0o700),
                "manifest": fixture_file(&manifest,&descriptor,0o600),
            }
        });
        fixture_file(
            &app.join("listing-host-install.json"),
            &serde_json::to_vec(&record).unwrap(),
            0o600,
        );
        Registration {
            home: temp,
            app,
            manifest,
            exe,
            record,
        }
    }

    #[test]
    fn only_the_recorded_mozilla_manifest_and_executable_admit_the_registered_addon() {
        let Registration {
            home,
            app,
            manifest,
            exe,
            record,
        } = registration();
        let home = home.path();
        let uid = rustix::process::getuid().as_raw();
        let check = |arg: &Path, caller: &Path| {
            check_registration(arg.as_os_str(), &app, uid, home, caller, system_lists)
        };
        assert!(check(&manifest, &exe).is_ok());
        assert!(check(&home.join("foreign.json"), &exe).is_err());
        assert!(check(&manifest, &home.join("other-host")).is_err());
        let record_path = app.join("listing-host-install.json");
        let mut missing = record.clone();
        missing.as_object_mut().unwrap().remove("id");
        let mut invalid = record.clone();
        invalid["id"] = "unknown transaction".into();
        let mut extra = record.clone();
        extra["extra"] = true.into();
        let mut extra_file = record.clone();
        extra_file["files"]["alternate"] = serde_json::json!([1, 2, "foreign"]);
        for invalid_record in [missing, invalid, extra, extra_file] {
            fs::write(&record_path, serde_json::to_vec(&invalid_record).unwrap()).unwrap();
            assert!(check(&manifest, &exe).is_err());
        }
        fs::write(&record_path, serde_json::to_vec(&record).unwrap()).unwrap();
        for ancestor in [home.join(".mozilla"), app.join("native-messaging")] {
            let original = fs::metadata(&ancestor).unwrap().permissions();
            fs::set_permissions(&ancestor, fs::Permissions::from_mode(0o777)).unwrap();
            assert!(check(&manifest, &exe).is_err());
            fs::set_permissions(&ancestor, original).unwrap();
        }
        let descriptor = fs::read(&manifest).unwrap();
        fs::write(&manifest, b"{}").unwrap();
        assert!(check(&manifest, &exe).is_err());
        fs::write(&manifest, &descriptor).unwrap();
        assert!(check(&manifest, &exe).is_ok());
        let moved = home.join("moved-manifest");
        fs::rename(&manifest, &moved).unwrap();
        symlink(&moved, &manifest).unwrap();
        assert!(check(&manifest, &exe).is_err());
    }

    #[test]
    fn renumbered_installed_files_are_admitted_and_changed_ones_are_not() {
        let Registration {
            home,
            app,
            manifest,
            exe,
            mut record,
        } = registration();
        for kind in ["executable", "manifest", "pairing"] {
            let device = record["files"][kind][0].as_u64().unwrap();
            record["files"][kind][0] = (device + 1).into();
        }
        fs::write(
            app.join("listing-host-install.json"),
            serde_json::to_vec(&record).unwrap(),
        )
        .unwrap();
        let check = || {
            check_registration(
                manifest.as_os_str(),
                &app,
                rustix::process::getuid().as_raw(),
                home.path(),
                &exe,
                system_lists,
            )
        };
        assert_eq!(check().unwrap(), FIREFOX_PRINCIPAL);
        let pairing = app.join(PAIRING_FILENAME);
        for (path, mode) in [(&exe, 0o700), (&manifest, 0o600), (&pairing, 0o600)] {
            let installed = fs::read(path).unwrap();
            fs::write(path, [installed.as_slice(), b" "].concat()).unwrap();
            assert!(check().is_err(), "changed bytes");
            fs::write(path, &installed).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o640)).unwrap();
            assert!(check().is_err(), "changed mode");
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
            let moved = home.path().join("moved");
            fs::rename(path, &moved).unwrap();
            symlink(&moved, path).unwrap();
            assert!(check().is_err(), "linked file");
            fs::remove_file(path).unwrap();
            fs::rename(&moved, path).unwrap();
            assert!(check().is_ok());
        }
    }

    // Invented lists about whoever runs the test.
    fn own_group(uid: u32, _: u32) -> AccountLists {
        let gid = rustix::process::getegid().as_raw();
        AccountLists {
            name_services: Some("passwd: files\ngroup: files\n".into()),
            accounts: Some(format!("mira:x:{uid}:{gid}::/srv/mira:/bin/sh\n")),
            groups: Some(format!("mira:x:{gid}:\n")),
            directory_service_running: false,
            alternate_accounts: None,
            alternate_groups: None,
            user_records: Some(vec![]),
            account_name: Some("mira".into()),
            group: Some(("mira".into(), vec![])),
        }
    }

    fn another_member(uid: u32, gid: u32) -> AccountLists {
        AccountLists {
            group: Some(("mira".into(), vec!["noor".into()])),
            ..own_group(uid, gid)
        }
    }

    #[test]
    fn folders_which_only_a_private_group_may_write_admit_the_registered_addon() {
        let Registration {
            home,
            app,
            manifest,
            exe,
            ..
        } = registration();
        for folder in [
            home.path().to_owned(),
            home.path().join(".mozilla"),
            manifest.parent().unwrap().to_owned(),
            app.clone(),
        ] {
            fs::set_permissions(folder, fs::Permissions::from_mode(0o775)).unwrap();
        }
        let check = |lookup| {
            check_registration(
                manifest.as_os_str(),
                &app,
                rustix::process::getuid().as_raw(),
                home.path(),
                &exe,
                lookup,
            )
        };
        assert_eq!(check(own_group).unwrap(), FIREFOX_PRINCIPAL);
        assert!(check(another_member).is_err());
    }

    #[test]
    fn admission_uses_the_verified_pairing_bytes_when_the_path_changes() {
        let Registration {
            home,
            app,
            manifest,
            exe,
            mut record,
        } = registration();
        let verify = || {
            check_registration(
                manifest.as_os_str(),
                &app,
                rustix::process::getuid().as_raw(),
                home.path(),
                &exe,
                system_lists,
            )
        };
        let approved = verify().unwrap();
        let pairing = app.join(PAIRING_FILENAME);
        fs::rename(&pairing, app.join("original-pairing")).unwrap();
        let different = fixture_file(
            &pairing,
            b"chrome-extension://abcdefghijklmnopabcdefghijklmnop/\n",
            0o600,
        );
        assert!(verify().is_err());
        // Even a receipt naming the new inode and digest cannot authorize a different principal.
        record["files"]["pairing"] = serde_json::to_value(different).unwrap();
        fs::write(
            app.join("listing-host-install.json"),
            serde_json::to_vec(&record).unwrap(),
        )
        .unwrap();
        assert!(verify().is_err());

        let request = serde_json::to_vec(&serde_json::json!({
            "version":1,"kind":"STATUS","operationId":uuid::Uuid::new_v4().to_string(),
            "exchangeId":uuid::Uuid::new_v4().to_string(),"payloadSha256":"a".repeat(64)
        }))
        .unwrap();
        let frame = [&(request.len() as u32).to_ne_bytes()[..], &request].concat();
        let mut reply = Vec::new();
        crate::host::serve_one(
            FIREFOX_PRINCIPAL,
            &approved,
            &crate::Inbox::new(&app),
            &frame[..],
            &mut reply,
        )
        .unwrap();
        let reply: serde_json::Value = serde_json::from_slice(&reply[4..]).unwrap();
        assert_eq!(reply["kind"], "STATUS_RESULT");
    }
}
