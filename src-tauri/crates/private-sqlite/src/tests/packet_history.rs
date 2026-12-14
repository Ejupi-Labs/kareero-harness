//! Exercise close ownership on an existing, independently copied Campaign
//! packet. The supplied operation comes from the original mail fixture.
use super::*;
use uuid::Uuid;

const LEAF: &str = "campaign-document-packets.sqlite3";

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
    let fixture = PathBuf::from(std::env::var_os("KAREERO_SYNTHETIC_CAMPAIGN_HISTORY").unwrap());
    let profile = fixture.join("profiles/matched");
    let operation =
        Uuid::parse_str(&std::env::var("KAREERO_ORIGINAL_CAMPAIGN_OPERATION").unwrap()).unwrap();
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
#[ignore = "requires the original synthetic packet"]
fn a_staged_packet_read_needs_the_closing_owner() {
    check_release(Some(Boundary::BeforeClose))
}
#[test]
#[ignore = "requires the original synthetic packet"]
fn a_staged_packet_read_needs_the_owner_after_close() {
    check_release(Some(Boundary::AfterClose))
}
#[test]
#[ignore = "requires the original synthetic packet"]
fn the_original_packet_stays_attributable_across_close() {
    check_release(None)
}
