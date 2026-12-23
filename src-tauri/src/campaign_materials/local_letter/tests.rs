use super::*;

const ITALIAN: &[Language] = &[Language::Italian];
const SWISS_FRENCH: &[Language] = &[Language::SwissFrench];
const BOTH: &[Language] = &[Language::Italian, Language::SwissFrench];

fn identity(index: usize) -> String {
    format!("53e4bd76-7ed4-4a31-9d0a-{index:012x}")
}

fn fact(index: usize, kind: &str, contribution: &str) -> ProfileFact {
    ProfileFact {
        id: identity(index),
        kind: kind.into(),
        contribution: contribution.into(),
        source: format!("Source note {index}"),
        revision: identity(index + 400),
        confirmed_at: "2026-04-15T10:00:00Z".into(),
    }
}

fn choices(facts: &[ProfileFact]) -> Vec<FactChoice> {
    facts
        .iter()
        .map(|fact| FactChoice {
            id: fact.id.clone(),
            revision: fact.revision.clone(),
            wording: fact.contribution.clone(),
        })
        .collect()
}

fn narrative() -> NarrativeChoice {
    NarrativeChoice {
        file_version_id: identity(900),
        content_digest: "d7".repeat(32),
        excerpt: "Prototype note:\n\nKeep this exact passage — including the second line.\nUse short sentences.".into(),
    }
}

fn confirmed<'a>(instruction: &'a str, languages: &'a [Language]) -> Direction<'a> {
    Direction::Confirmed { instruction, languages }
}

fn two_body_passages(letter: &LocalLetter) -> (&str, &str) {
    let [Passage::Generated { slot: Slot::Application, text: application }, Passage::Generated { slot: Slot::Evidence, text: evidence }, ..] = letter.passages.as_slice() else {
        panic!("expected two attributable local body passages");
    };
    assert_eq!(letter.passages.iter().filter(|passage| matches!(passage, Passage::Generated { .. })).count(), 2);
    (application, evidence)
}

// A rough local regression guard over unrelated synthetic inputs. Independent
// acceptance owns its own paired source inputs, segmentation and meaning tests.
fn median_sentence_words(text: &str) -> usize {
    let mut lengths: Vec<_> = text
        .split(['.', '!', '?'])
        .map(|sentence| sentence.split_whitespace().count())
        .filter(|length| *length > 0)
        .collect();
    lengths.sort_unstable();
    lengths[lengths.len() / 2]
}

#[test]
fn both_locales_write_two_relevant_shorter_body_passages_without_rewriting_any_source() {
    let facts = [
        fact(1, "employment", "I tested a shared pump in March.\n\nTwo readings were flagged."),
        fact(2, "project", "J’ai préparé une carte, avec une supervision partielle."),
    ];
    let selected = choices(&facts);
    let excerpt = narrative();
    for (tag, language, role, employment, project) in [
        ("it", Language::Italian, "Tecnico di collaudo", "profession", "progett"),
        ("fr-CH", Language::SwissFrench, "Technicien de maintenance", "profession", "projet"),
    ] {
        let regular = compose(tag, role, &selected, &facts, Some(&excerpt), Direction::VerifiedEmpty).unwrap();
        let concise = compose(tag, role, &selected, &facts, Some(&excerpt), confirmed("Use short sentences.", BOTH)).unwrap();
        assert_eq!(regular.version, WriterVersion::V1);
        assert_eq!(concise.version, regular.version);
        assert_eq!(concise.language, language);
        assert_eq!(concise.role, role);
        assert_eq!(regular.style, Style::Regular);
        assert_eq!(concise.style, Style::ShortSentences);
        assert_eq!(concise.applicability, Applicability::Applied);
        let (regular_application, regular_evidence) = two_body_passages(&regular);
        let (concise_application, concise_evidence) = two_body_passages(&concise);
        for application in [regular_application, concise_application] {
            assert_eq!(application.matches(role).count(), 1);
            assert!(!application.contains("Use short sentences"));
        }
        for evidence in [regular_evidence, concise_evidence] {
            assert!(evidence.contains(employment));
            assert!(evidence.contains(project));
            assert!(!evidence.contains("Use short sentences"));
        }
        for (longer, shorter) in [(regular_application, concise_application), (regular_evidence, concise_evidence)] {
            assert_ne!(longer, shorter);
            assert!(median_sentence_words(shorter) * 4 <= median_sentence_words(longer) * 3);
        }
        let retained = [
            Passage::Narrative { file_version_id: excerpt.file_version_id.clone(), content_digest: excerpt.content_digest.clone(), text: excerpt.excerpt.clone() },
            Passage::Fact { id: facts[0].id.clone(), revision: facts[0].revision.clone(), fact_kind: FactKind::Employment, source: facts[0].source.clone(), text: facts[0].contribution.clone() },
            Passage::Fact { id: facts[1].id.clone(), revision: facts[1].revision.clone(), fact_kind: FactKind::Project, source: facts[1].source.clone(), text: facts[1].contribution.clone() },
        ];
        assert_eq!(regular.passages[2..], retained);
        assert_eq!(concise.passages[2..], retained);
        assert_eq!(compose(tag, role, &selected, &facts, Some(&excerpt), confirmed("Use short sentences.", BOTH)).unwrap(), concise);
        let encoded = serde_json::to_value(&concise).unwrap();
        assert_eq!(encoded["version"], "v1");
        assert_eq!(encoded["language"], tag);
        assert_eq!(encoded["passages"][0]["kind"], "generated");
        assert_eq!(encoded["passages"][0]["slot"], "application");
        assert_eq!(encoded["passages"][3]["factKind"], "employment");
        assert_eq!(serde_json::from_value::<LocalLetter>(encoded).unwrap(), concise);
    }
}

#[test]
fn the_exact_single_supported_instructions_apply_only_with_the_confirmed_language() {
    let facts = [fact(3, "project", "I arranged a small demonstration.")];
    let selected = choices(&facts);
    let role = "Workshop coordinator";
    for tag in ["it", "fr-CH"] {
        let regular = compose(tag, role, &selected, &facts, None, Direction::VerifiedEmpty).unwrap();
        let first = compose(tag, role, &selected, &facts, None, confirmed("Use short sentences.", BOTH)).unwrap();
        for exact in ["Use short sentences", "Usa frasi brevi.", "Usa frasi brevi", "Utilisez des phrases courtes.", "Utilisez des phrases courtes"] {
            assert_eq!(compose(tag, role, &selected, &facts, None, confirmed(exact, BOTH)).unwrap(), first);
        }
        for unsupported in ["use short sentences.", "Use short sentences. Mention a salary.", "Use short sentences.\nKeep the numbers.", "\"Use short sentences.\"", "Use short sentences. ", " Use short sentences."] {
            let letter = compose(tag, role, &selected, &facts, None, confirmed(unsupported, BOTH)).unwrap();
            assert_eq!(letter.applicability, Applicability::UnsupportedDirection);
            assert_eq!(letter.style, Style::Regular);
            assert_eq!(letter.passages, regular.passages);
        }
        let other = if tag == "it" { SWISS_FRENCH } else { ITALIAN };
        let excluded = compose(tag, role, &selected, &facts, None, confirmed("Use short sentences.", other)).unwrap();
        assert_eq!(excluded.applicability, Applicability::LanguageExcluded);
        assert_eq!(excluded.style, Style::Regular);
        assert_eq!(excluded.passages, regular.passages);
        let withdrawn = compose(tag, role, &selected, &facts, None, Direction::Withdrawn).unwrap();
        assert_eq!(withdrawn.applicability, Applicability::Withdrawn);
        assert_eq!(withdrawn.passages, regular.passages);
        assert_eq!(regular.applicability, Applicability::VerifiedEmpty);
    }
}

#[test]
fn the_job_and_evidence_context_change_the_composition_without_adding_claims() {
    let employment = [fact(4, "employment", "I catalogued materials.")];
    let project = [fact(5, "project", "I drew a replacement guide.")];
    for (tag, employed_marker, project_marker) in [("it", "profession", "progett"), ("fr-CH", "profession", "projet")] {
        for direction in [Direction::VerifiedEmpty, confirmed("Usa frasi brevi.", BOTH)] {
            let first = compose(tag, "Stock assistant", &choices(&employment), &employment, None, direction).unwrap();
            let second = compose(tag, "Records assistant", &choices(&employment), &employment, None, direction).unwrap();
            let different_evidence = compose(tag, "Stock assistant", &choices(&project), &project, None, direction).unwrap();
            let (opening, evidence) = two_body_passages(&first);
            let (other_opening, same_evidence) = two_body_passages(&second);
            let (_, project_evidence) = two_body_passages(&different_evidence);
            assert!(opening.contains("Stock assistant"));
            assert!(other_opening.contains("Records assistant"));
            assert!(!other_opening.contains("Stock assistant"));
            assert_eq!(evidence, same_evidence);
            assert!(evidence.contains(employed_marker));
            assert!(!evidence.contains(project_marker));
            assert!(project_evidence.contains(project_marker));
            assert!(!project_evidence.contains(employed_marker));
            assert_eq!(first.passages.len(), 3);
            assert_eq!(different_evidence.passages.len(), 3);
        }
    }
}

#[test]
fn missing_malformed_or_crossed_evidence_and_unverified_directions_are_held() {
    let facts = [fact(6, "project", "I arranged a display."), fact(7, "employment", "I counted the items.")];
    let selected = choices(&facts);
    let literal = narrative();
    let run = |choices: &[FactChoice], records: &[ProfileFact], literal: Option<&NarrativeChoice>| compose("it", "Storekeeper", choices, records, literal, Direction::VerifiedEmpty);
    assert!(run(&[], &[], Some(&literal)).is_err());
    assert!(run(&selected, &facts[..1], None).is_err());
    let mut mismatch = selected.clone();
    mismatch[0].revision = identity(1800);
    assert!(run(&mismatch, &facts, None).is_err());
    mismatch = selected.clone();
    mismatch[0].wording.push_str(" without help");
    assert!(run(&mismatch, &facts, None).is_err());
    mismatch = selected.clone();
    mismatch.reverse();
    assert!(run(&mismatch, &facts, None).is_err());
    let duplicate = [facts[0].clone(), facts[0].clone()];
    assert!(run(&choices(&duplicate), &duplicate, None).is_err());
    let mut malformed = facts.clone();
    malformed[0].kind = "qualification".into();
    assert!(run(&choices(&malformed), &malformed, None).is_err());
    malformed = facts.clone();
    malformed[0].id = "same-display-label".into();
    assert!(run(&choices(&malformed), &malformed, None).is_err());
    malformed = facts.clone();
    malformed[0].source.clear();
    assert!(run(&choices(&malformed), &malformed, None).is_err());
    let mut bad_literal = literal.clone();
    bad_literal.content_digest = "z".repeat(64);
    assert!(run(&selected, &facts, Some(&bad_literal)).is_err());
    bad_literal = literal.clone();
    bad_literal.file_version_id = "another file".into();
    assert!(run(&selected, &facts, Some(&bad_literal)).is_err());
    for tag in ["en", "fr", "it-IT", "FR-CH", " it", ""] {
        assert!(compose(tag, "Storekeeper", &selected, &facts, None, Direction::VerifiedEmpty).is_err());
    }
    for direction in [Direction::Unconfirmed, confirmed("Use short sentences.", &[]), confirmed("Use short sentences.", &[Language::Italian, Language::Italian]), confirmed("Use short sentences.", &[Language::SwissFrench, Language::Italian]), confirmed("", BOTH), confirmed("Invalid\0instruction", BOTH)] {
        assert!(compose("it", "Storekeeper", &selected, &facts, None, direction).is_err());
    }
}

#[test]
fn exact_document_limits_hold_unbounded_or_ambiguous_source_data() {
    let facts = [fact(8, "project", "I cleaned the workbench.")];
    let selected = choices(&facts);
    for role in ["".to_owned(), "\0Storekeeper".to_owned(), "x".repeat(2001)] {
        assert!(compose("it", &role, &selected, &facts, None, Direction::VerifiedEmpty).is_err());
    }
    let mut literal = narrative();
    literal.excerpt = "x".repeat(2401);
    assert!(compose("it", "Storekeeper", &selected, &facts, Some(&literal), Direction::VerifiedEmpty).is_err());
    let oversized_fact = [fact(9, "project", &"x".repeat(2001))];
    assert!(compose("it", "Storekeeper", &choices(&oversized_fact), &oversized_fact, None, Direction::VerifiedEmpty).is_err());
    let too_many: Vec<_> = (10..43).map(|id| fact(id, "project", "I checked one item.")).collect();
    assert!(compose("fr-CH", "Storekeeper", &choices(&too_many), &too_many, None, Direction::VerifiedEmpty).is_err());
    let too_many_bytes: Vec<_> = (10..42).map(|id| fact(id, "project", &"📚".repeat(2000))).collect();
    assert!(compose("fr-CH", "Storekeeper", &choices(&too_many_bytes), &too_many_bytes, None, Direction::VerifiedEmpty).is_err());
    let exactly = [fact(9, "project", &"é".repeat(2000))];
    literal.excerpt = "λ".repeat(2400);
    let role = "役".repeat(2000);
    let value = compose("it", &role, &choices(&exactly), &exactly, Some(&literal), Direction::VerifiedEmpty).unwrap();
    assert_eq!(value.role, role);
    assert!(matches!(&value.passages[2], Passage::Narrative { text, .. } if text == &literal.excerpt));
    assert!(matches!(&value.passages[3], Passage::Fact { text, .. } if text == &exactly[0].contribution));
}
