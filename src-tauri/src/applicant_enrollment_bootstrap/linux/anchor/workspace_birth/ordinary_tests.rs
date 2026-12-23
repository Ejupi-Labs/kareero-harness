//! This actor is independently invoked in a disposable, native Linux account.
//! The test harness cannot select the workspace or supply its evidence.
use super::{
    Unconfirmed,
    ordinary::{self, MoveSequence},
};
use std::io::{self, BufRead, Read, Write};

#[test]
#[ignore = "Requires the independently admitted disposable Linux account"]
fn ordinary_publication_actor() {
    let mode = std::env::var("KAREERO_ORDINARY_CV_PUBLICATION_TEST").unwrap_or_default();
    let pause = std::env::var("KAREERO_ORDINARY_CV_PUBLICATION_PAUSE").ok();
    let result = if ordinary::ready_gate(&mode).is_err()
        || pause.as_ref().is_some_and(|point| {
            point != "all"
                && point != ordinary::NATIVE_PREPARED
                && !ordinary::MILESTONES.contains(&point.as_str())
        }) {
        Err(Unconfirmed)
    } else {
        let ready = (|| {
            let mut output = io::stdout().lock();
            writeln!(output, "ORDINARY_CV_PUBLICATION_READY")?;
            output.flush()?;
            drop(output);
            let mut reply = String::new();
            io::stdin().lock().take(18).read_line(&mut reply)?;
            if reply != "continue\n" {
                return Err(Unconfirmed);
            }
            Ok(())
        })();
        ready.and_then(|_| {
            ordinary::exercise(&mode, &|point| {
                if pause.as_deref() == Some(point) || pause.as_deref() == Some("all") {
                    {
                        let mut output = io::stdout().lock();
                        writeln!(output, "ORDINARY_CV_PUBLICATION_PAUSED {point}")?;
                        output.flush()?;
                    }
                    let mut reply = String::new();
                    io::stdin().lock().take(18).read_line(&mut reply)?;
                    if reply != "continue\n" {
                        return Err(Unconfirmed);
                    }
                }
                Ok(())
            })
        })
    };
    println!(
        "{}",
        if result.is_ok() {
            "ORDINARY_CV_PUBLICATION_CONFIRMED"
        } else {
            "ORDINARY_CV_PUBLICATION_HELD"
        }
    );
}

const SIBLING: &[u8] = b".kareero-cv-aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee.pending";
const FINAL: &[u8] = b"com.ejupilabs.kareero";
const DIRECTORY: u32 = libc::IN_ISDIR;

fn created() -> MoveSequence {
    let mut observation = MoveSequence::new(4, SIBLING);
    observation.begin_create().unwrap();
    observation
        .event(4, libc::IN_CREATE | DIRECTORY, 0, SIBLING)
        .unwrap();
    observation.bind_directory(5).unwrap();
    observation.begin_materials().unwrap();
    observation
        .event(
            5,
            libc::IN_CREATE,
            0,
            b"campaign-reviewed-materials.sqlite3",
        )
        .unwrap();
    observation
        .event(
            5,
            libc::IN_CREATE,
            0,
            b"campaign-reviewed-materials.sqlite3-journal",
        )
        .unwrap();
    observation
        .event(
            5,
            libc::IN_DELETE,
            0,
            b"campaign-reviewed-materials.sqlite3-journal",
        )
        .unwrap();
    observation.finish_materials().unwrap();
    observation
}

#[test]
fn ordinary_move_requires_both_matching_parent_events_and_the_original_self_event() {
    let mut observation = created();
    observation
        .event(4, libc::IN_CREATE | DIRECTORY, 0, b"unrelated")
        .unwrap();
    observation.begin_move().unwrap();
    observation
        .event(4, libc::IN_MOVED_FROM | DIRECTORY, 29, SIBLING)
        .unwrap();
    observation
        .event(4, libc::IN_MOVED_TO | DIRECTORY, 29, FINAL)
        .unwrap();
    observation.event(5, libc::IN_MOVE_SELF, 0, b"").unwrap();
    observation.finish_move().unwrap();
    observation
        .event(5, libc::IN_CREATE, 0, b"goals.sqlite3")
        .unwrap();
    assert!(
        observation
            .event(4, libc::IN_MOVED_FROM | DIRECTORY, 30, FINAL)
            .is_err()
    );

    for (watch, mask, cookie, name) in [
        (6, libc::IN_MOVED_FROM | DIRECTORY, 29, SIBLING),
        (4, libc::IN_MOVED_FROM | DIRECTORY, 0, SIBLING),
        (4, libc::IN_CREATE | DIRECTORY, 0, FINAL),
        (4, libc::IN_DELETE | DIRECTORY, 0, SIBLING),
    ] {
        let mut sequence = created();
        sequence.begin_move().unwrap();
        assert!(sequence.event(watch, mask, cookie, name).is_err());
    }
    let mut mismatch = created();
    mismatch.begin_move().unwrap();
    mismatch
        .event(4, libc::IN_MOVED_FROM | DIRECTORY, 29, SIBLING)
        .unwrap();
    assert!(
        mismatch
            .event(4, libc::IN_MOVED_TO | DIRECTORY, 30, FINAL)
            .is_err()
    );
    let mut missing = created();
    missing.begin_move().unwrap();
    missing.event(5, libc::IN_MOVE_SELF, 0, b"").unwrap();
    assert!(missing.finish_move().is_err());
}

#[test]
fn a_prior_or_restored_competing_name_never_becomes_a_qualified_workspace() {
    let mut before = MoveSequence::new(4, SIBLING);
    assert!(
        before
            .event(4, libc::IN_CREATE | DIRECTORY, 0, FINAL)
            .is_err()
    );
    assert!(
        before
            .event(4, libc::IN_DELETE | DIRECTORY, 0, FINAL)
            .is_err()
    );
    assert!(before.begin_create().is_err());
    let mut sibling = created();
    assert!(
        sibling
            .event(4, libc::IN_MOVED_FROM | DIRECTORY, 19, SIBLING)
            .is_err()
    );
    assert!(
        sibling
            .event(4, libc::IN_MOVED_TO | DIRECTORY, 19, SIBLING)
            .is_err()
    );
    assert!(sibling.begin_move().is_err());
    let mut lost = created();
    assert!(lost.event(5, libc::IN_IGNORED, 0, b"").is_err());
    assert!(lost.begin_move().is_err());
    let mut unexpected = created();
    assert!(
        unexpected
            .event(5, libc::IN_CREATE, 0, b"unexpected")
            .is_err()
    );
    assert!(
        unexpected
            .event(5, libc::IN_DELETE, 0, b"unexpected")
            .is_err()
    );
    assert!(unexpected.begin_move().is_err());
}
