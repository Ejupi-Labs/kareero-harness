//! Exercise close ownership on a copy of a packet store which an earlier version
//! saved. See src-tauri/tests/fixtures/earlier-documents.
use super::*;
use uuid::Uuid;

const LEAF: &str = "campaign-document-packets.sqlite3";
const SAVED: &[u8] = include_bytes!(
    "../../../../tests/fixtures/earlier-documents/reviewed-letter-and-cv/campaign-document-packets.sqlite3"
);
const OPERATION: &str = "586eef32-4981-4fd6-a495-ebd228836d7c";

use PacketReadPhase as Boundary;

fn visit(
    profile: &Path,
    operation: Uuid,
    current: impl Fn(Boundary) -> bool,
    publish: impl FnOnce(
        &str,
        &dyn Fn() -> Result<(), PrivateStoreUnavailable>,
    ) -> Result<(), PrivateStoreUnavailable>,
) -> Result<(), PrivateStoreUnavailable> {
    let dir = metadata_handle(profile);
    let main = metadata_handle(&profile.join(LEAF));
    const SCHEMA: &str = "CREATE TABLE packet_selections(operation TEXT PRIMARY KEY NOT NULL,goal TEXT NOT NULL,review_digest TEXT NOT NULL,state TEXT NOT NULL CHECK(state IN ('reviewed','saved')),record TEXT NOT NULL) STRICT";
    let source = CampaignPacketRead {
        profile,
        directory: dir.as_fd(),
        main: main.as_fd(),
        operation,
        application_id: 0x4b434450,
        schema: SCHEMA,
    };
    read_original_campaign_packet(source, current, |packet, verify| {
        publish(&packet.record, verify)
    })
}

fn check_release(revoke: Option<Boundary>) {
    let temporary = tempdir().unwrap();
    let profile = temporary.path().to_owned();
    fs::set_permissions(&profile, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(profile.join(LEAF), SAVED).unwrap();
    fs::set_permissions(profile.join(LEAF), fs::Permissions::from_mode(0o600)).unwrap();
    let operation = Uuid::parse_str(OPERATION).unwrap();
    let before = fs::read(profile.join(LEAF)).unwrap();
    let staged = Cell::new(false);
    let closing = Cell::new(false);
    let closed = Cell::new(false);
    let completed = visit(
        &profile,
        operation,
        |phase| {
            match phase {
                Boundary::BeforeClose => {
                    assert!(staged.get());
                    closing.set(true);
                }
                Boundary::AfterClose => {
                    assert!(staged.get() && closing.get());
                    closed.set(true);
                }
                Boundary::Reading => (),
            }
            Some(phase) != revoke
        },
        |record, original| {
            original()?;
            assert!(!record.is_empty());
            staged.set(true);
            original()
        },
    );
    assert!(staged.get());
    assert_eq!(completed.is_ok(), revoke.is_none());
    assert!(closing.get());
    assert_eq!(closed.get(), revoke != Some(Boundary::BeforeClose));
    assert_eq!(fs::read(profile.join(LEAF)).unwrap(), before);
}

#[test]
fn a_staged_packet_read_needs_the_closing_owner() {
    check_release(Some(Boundary::BeforeClose))
}
#[test]
fn a_staged_packet_read_needs_the_owner_after_close() {
    check_release(Some(Boundary::AfterClose))
}
#[test]
fn the_original_packet_stays_attributable_across_close() {
    check_release(None)
}
