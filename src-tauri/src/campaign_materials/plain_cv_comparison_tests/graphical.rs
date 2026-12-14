//! Compose a separate editable document from a real, retained Plain review.
//! Only the initial Plain fixture writes to the synthetic material stores.
use super::{STARTER_FACTS, long_contributions, prepare_plain_cv};
use crate::{
    campaign_materials::{Kind, Provenance, Reviews},
    packet_export::graphical_cv::{ColumnWidths, Layout, compose},
};
use std::{env, fs, io::Read, path::PathBuf};

#[test]
fn short_cv_preserves_identity_order_and_all_column_choices() {
    compare("short", STARTER_FACTS.map(str::to_owned).to_vec(), 7);
}

#[test]
fn longer_left_contribution_tests_both_occupied_widths() {
    let mut facts = STARTER_FACTS.map(str::to_owned);
    facts[0].push_str("\nBefore opening I counted the flour and entered the numbers on the stock sheet for the next shift.");
    compare("width", facts.to_vec(), 8);
}

#[test]
fn full_length_source_remains_one_editable_sequence() {
    compare("long", long_contributions(32), 59);
}

#[test]
fn calibrated_continuation_keeps_one_final_handover_revision() {
    compare("continuation", long_contributions(24), 51);
}

fn compare(case: &str, contributions: Vec<String>, count: usize) {
    let temp = tempfile::tempdir().unwrap();
    let output = env::var_os("KAREERO_GRAPHICAL_CV_COMPARISON_OUTPUT").map_or_else(
        || temp.path().join(case),
        |path| PathBuf::from(path).join(case),
    );
    let review =
        tauri::async_runtime::block_on(prepare_plain_cv(&output, case, contributions, count));
    let draft = &review.draft;
    let plain = fs::read(output.join("CV variant.docx")).unwrap();
    assert_eq!(super::super::docx(draft).unwrap(), plain);

    let facts = &draft.request.facts;
    let mut headings = vec![&facts[0], &facts[1]];
    if facts.len() > 2 {
        let last = facts.last().unwrap();
        headings.push(last);
        let section = &draft.paragraphs[count - 20..];
        assert_eq!(section[0].text, "Final handover");
        assert_eq!(section[3].text, "I logged crate 03.");
        assert_eq!(section[4].text, "I logged crate 04.");
        for line in section {
            assert!(matches!(&line.provenance, Provenance::Fact {id, revision}
                if id == &last.id && revision == &last.revision));
        }
    }

    // Only the explicit, exact two-line narrative choice supplies these roles.
    let identity = draft.request.narrative.as_ref().unwrap();
    let mut layout = Layout {
        name_and_contact: Some(identity),
        headings: &headings,
        widths: ColumnWidths::Equal,
        start_next: Some(&facts[1]),
    };
    let mut output_bytes = Vec::new();
    for (name, widths, left, right) in [
        ("equal", ColumnWidths::Equal, 4333, 4333),
        ("wider-left", ColumnWidths::WiderLeft, 5070, 3596),
        ("wider-right", ColumnWidths::WiderRight, 3596, 5070),
    ] {
        layout.widths = widths;
        let photo_off = compose(draft, &layout).unwrap();
        assert!(photo_off.identity_applied);
        let bytes = photo_off.bytes;
        assert_ne!(bytes, plain);
        assert_eq!(compose(draft, &layout).unwrap().bytes, bytes);
        assert!(!output_bytes.contains(&bytes));
        let xml = document_xml(&bytes);
        assert_eq!(xml.matches("<w:p>").count(), count);
        assert_eq!(xml.matches("<w:br w:type=\"column\"/>").count(), 1);
        assert!(xml.contains(&format!(
            r#"<w:col w:w="{left}" w:space="360"/><w:col w:w="{right}" w:space="0"/>"#
        )));
        fs::write(output.join(format!("{name}.docx")), &bytes).unwrap();
        output_bytes.push(bytes);
    }

    layout.widths = ColumnWidths::Equal;
    layout.start_next = None;
    let flowing = compose(draft, &layout).unwrap();
    assert!(!document_xml(&flowing.bytes).contains("<w:br"));
    fs::write(output.join("continue.docx"), flowing.bytes).unwrap();

    layout.start_next = Some(&facts[1]);
    layout.name_and_contact = None;
    let unclassified = compose(draft, &layout).unwrap();
    assert!(!unclassified.identity_applied);
    assert!(!document_xml(&unclassified.bytes).contains("Title"));
    fs::write(output.join("unclassified.docx"), &unclassified.bytes).unwrap();
    let mut other_version = identity.clone();
    other_version.file_version_id = uuid::Uuid::new_v4().to_string();
    let mut other_digest = identity.clone();
    other_digest.content_digest = "0".repeat(64);
    let mut wrong_name = identity.clone();
    wrong_name.excerpt = format!("{}\n{}", draft.paragraphs[0].text, draft.paragraphs[2].text);
    for other in [other_version, other_digest, wrong_name] {
        let held = compose(
            draft,
            &Layout {
                name_and_contact: Some(&other),
                ..layout
            },
        )
        .unwrap();
        assert!(!held.identity_applied);
        assert_eq!(held.bytes, unclassified.bytes);
    }

    layout.name_and_contact = Some(identity);
    assert_eq!(compose(draft, &layout).unwrap().bytes, output_bytes[0]);
    let mut foreign = facts[1].clone();
    foreign.revision = uuid::Uuid::new_v4().to_string();
    for start in [&facts[0], &foreign] {
        assert!(
            compose(
                draft,
                &Layout {
                    start_next: Some(start),
                    ..layout
                }
            )
            .is_err()
        );
    }
    assert!(
        compose(
            draft,
            &Layout {
                headings: &[&facts[0], &facts[0]],
                ..layout
            }
        )
        .is_err()
    );
    let mut wrong = draft.clone();
    wrong.request.kind = Kind::Letter;
    assert!(compose(&wrong, &layout).is_err());
    let mut changed = draft.clone();
    changed.paragraphs.swap(3, 4);
    assert!(compose(&changed, &layout).is_err());
    let mut crossed = draft.clone();
    crossed.paragraphs[3].provenance = draft.paragraphs[count - 1].provenance.clone();
    assert!(compose(&crossed, &layout).is_err());
    assert_eq!(
        Reviews::default()
            .check(&output.join("profile"), &review.operation)
            .unwrap(),
        review.document,
    );
    assert_eq!(fs::read(output.join("CV variant.docx")).unwrap(), plain);
}

fn document_xml(bytes: &[u8]) -> String {
    let mut package = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    assert_eq!(package.len(), 5);
    let mut text = String::new();
    package
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}
