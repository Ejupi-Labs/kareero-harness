//! A local body is immutable across later person-authored slots and Word rendering.
use super::*;
use crate::{
    campaign_materials::{local_letter::{self, Direction}, local_letter_preparation::PublicDirection},
    profile_facts::ProfileFact,
};
use std::io::{Cursor, Read};

fn confirmed_fact(wording: &str, kind: &str) -> ProfileFact {
    ProfileFact {
        id: Uuid::new_v4().to_string(), revision: Uuid::new_v4().to_string(), kind: kind.into(),
        contribution: wording.into(), source: "Controlled evidence note".into(), confirmed_at: "2026-03-04T12:00:00.000Z".into(),
    }
}

fn content() -> Contents {
    let title = "Operations assistant & stock records";
    let facts = [
        confirmed_fact("Checked the first shelf.\n\nRecorded the second reading.", "employment"),
        confirmed_fact("The work log records <one> checked item.", "project"),
    ];
    let choices: Vec<_> = facts.iter().map(|fact| FactChoice { id: fact.id.clone(), revision: fact.revision.clone(), wording: fact.contribution.clone() }).collect();
    let narrative = NarrativeChoice { file_version_id: Uuid::new_v4().to_string(), content_digest: "a".repeat(64), excerpt: "The source note.\n\nA second literal line.".into() };
    let letter = local_letter::compose("it", title, &choices, &facts, Some(&narrative), Direction::VerifiedEmpty).unwrap();
    Contents {
        title: title.into(),
        revision: Revision {
            id: Uuid::new_v4(), original: Operation { operation_id: Uuid::new_v4(), review_digest: "b".repeat(64) },
            parent: None, ordinal: 1, author: "applicant".into(), saved_at: "2026-03-04T12:00:01Z".into(),
            before: Wording::default(), wording: Wording {
                opening: "Personal opening & greeting".into(), motivation: "My motivation\n\nNext motivation line".into(), closing: "Personal closing".into(),
            }, changed_slots: vec![Slot::Opening, Slot::Motivation, Slot::Closing],
        },
        narrative: Some(narrative), facts: choices,
        local_letter: Some(Box::new(Projection { letter, direction: PublicDirection::VerifiedEmpty })),
    }
}

fn word_lines(bytes: &[u8]) -> Vec<String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
    xml.split("<w:t xml:space=\"preserve\">").skip(1)
        .map(|part| part.split_once("</w:t>").unwrap().0.to_owned()).collect()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[test]
fn edited_local_word_keeps_the_exact_generated_and_attributed_body_once_in_sequence() {
    let original = content();
    let projection = original.local_letter.as_ref().unwrap();
    let body: Vec<_> = projection.letter.passages.iter().flat_map(|passage| &passage.segments)
        .flat_map(|segment| segment.text().split('\n')).map(escape).collect();
    let expected = |revision: &Revision| {
        let mut lines = vec![escape(&original.title)];
        for text in [&revision.wording.opening, &revision.wording.motivation] {
            if !text.is_empty() { lines.extend(text.split('\n').map(escape)); }
        }
        lines.extend(body.clone());
        if !revision.wording.closing.is_empty() { lines.extend(revision.wording.closing.split('\n').map(escape)); }
        lines
    };
    let first = original.document().unwrap();
    assert_eq!(word_lines(&first), expected(&original.revision));
    assert_eq!(original.document().unwrap(), first);
    let mut revised = original.clone();
    revised.revision.id = Uuid::new_v4();
    revised.revision.parent = Some(original.revision.id);
    revised.revision.ordinal = 2;
    revised.revision.before = original.revision.wording.clone();
    revised.revision.wording = Wording { opening: "Different opening".into(), motivation: String::new(), closing: "Different close".into() };
    let second = revised.document().unwrap();
    assert_ne!(first, second);
    assert_eq!(word_lines(&second), expected(&revised.revision));
    assert!(body.iter().filter(|line| line.is_empty()).count() >= 2);
    let payload = serde_json::to_value(&revised).unwrap();
    assert_eq!(payload["localLetter"], serde_json::to_value(projection).unwrap());
}

#[test]
fn legacy_source_only_file_projection_and_lines_stay_unchanged() {
    let mut legacy = content();
    legacy.local_letter = None;
    let mut expected = vec![escape(&legacy.title)];
    expected.extend(legacy.revision.wording.opening.split('\n').map(escape));
    expected.extend(legacy.revision.wording.motivation.split('\n').map(escape));
    expected.extend(legacy.narrative.as_ref().unwrap().excerpt.split('\n').map(escape));
    for fact in &legacy.facts { expected.extend(fact.wording.split('\n').map(escape)); }
    expected.extend(legacy.revision.wording.closing.split('\n').map(escape));
    let encoded = serde_json::to_value(&legacy).unwrap();
    assert!(encoded.get("localLetter").is_none());
    assert_eq!(word_lines(&legacy.document().unwrap()), expected);
}

#[test]
fn combined_local_body_and_human_slots_obey_the_word_paragraph_budget() {
    let mut local = content();
    let body_lines = local.local_letter.as_ref().unwrap().letter.passages.iter()
        .flat_map(|passage| &passage.segments).map(|segment| segment.text().split('\n').count()).sum::<usize>();
    local.revision.wording.motivation.clear();
    local.revision.wording.closing.clear();
    local.revision.wording.opening = format!("Opening{}End", "\n".repeat(62 - body_lines));
    assert_eq!(word_lines(&local.document().unwrap()).len(), 64);
    local.revision.wording.opening.insert(7, '\n');
    assert!(local.document().is_err());
}
