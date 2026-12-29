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
        confirmed_at: "2026-04-15T10:00:00.000Z".into(),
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
    Direction::Confirmed {
        instruction,
        languages,
    }
}

fn body_passages(letter: &LocalLetter) -> (&str, &[Segment]) {
    let [application, evidence] = &letter.passages;
    assert_eq!(application.slot, Slot::Application);
    assert_eq!(evidence.slot, Slot::Evidence);
    let [Segment::Generated { text }] = application.segments.as_slice() else {
        panic!("expected one attributable application introduction");
    };
    assert!(matches!(
        evidence.segments.first(),
        Some(Segment::Generated { .. })
    ));
    (text, &evidence.segments)
}

fn generated_words(evidence: &[Segment]) -> Vec<&str> {
    evidence
        .iter()
        .filter_map(|segment| match segment {
            Segment::Generated { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn retained_sources(evidence: &[Segment]) -> Vec<&Segment> {
    evidence
        .iter()
        .filter(|segment| !matches!(segment, Segment::Generated { .. }))
        .collect()
}

fn all_words(letter: &LocalLetter) -> String {
    letter
        .passages
        .iter()
        .map(BodyPassage::rendered_text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn paired_source_introductions(evidence: &[Segment]) {
    assert!(evidence.len().is_multiple_of(2));
    for pair in evidence.chunks_exact(2) {
        assert!(matches!(&pair[0], Segment::Generated { .. }));
        assert!(matches!(
            &pair[1],
            Segment::Fact { .. } | Segment::Narrative { .. }
        ));
    }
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
        fact(
            1,
            "employment",
            "I tested a shared pump in March.\n\nTwo readings were flagged.",
        ),
        fact(
            2,
            "project",
            "J’ai préparé une carte, avec une supervision partielle.",
        ),
    ];
    let selected = choices(&facts);
    let excerpt = narrative();
    for (tag, language, role, employment, project) in [
        (
            "it",
            Language::Italian,
            "Tecnico di collaudo",
            "profession",
            "progett",
        ),
        (
            "fr-CH",
            Language::SwissFrench,
            "Technicien de maintenance",
            "profession",
            "projet",
        ),
    ] {
        let regular = compose(
            tag,
            role,
            &selected,
            &facts,
            Some(&excerpt),
            Direction::VerifiedEmpty,
        )
        .unwrap();
        let concise = compose(
            tag,
            role,
            &selected,
            &facts,
            Some(&excerpt),
            confirmed("Use short sentences.", BOTH),
        )
        .unwrap();
        assert_eq!(regular.version, WriterVersion::V1);
        assert_eq!(concise.version, regular.version);
        assert_eq!(concise.language, language);
        assert_eq!(concise.role, role);
        assert_eq!(regular.style, Style::Regular);
        assert_eq!(concise.style, Style::ShortSentences);
        assert_eq!(concise.applicability, Applicability::Applied);
        let (regular_application, regular_evidence) = body_passages(&regular);
        let (concise_application, concise_evidence) = body_passages(&concise);
        for application in [regular_application, concise_application] {
            assert_eq!(application.matches(role).count(), 1);
            assert!(!application.contains("Use short sentences"));
        }
        assert_ne!(regular_application, concise_application);
        assert!(
            median_sentence_words(concise_application) * 4
                <= median_sentence_words(regular_application) * 3
        );
        for (letter, evidence) in [(&regular, regular_evidence), (&concise, concise_evidence)] {
            paired_source_introductions(evidence);
            let generated = generated_words(evidence);
            assert!(generated[0].contains(role));
            assert!(generated[0].contains(employment));
            assert!(generated[1].contains(project));
            assert!(!generated.join(" ").contains("Use short sentences"));
            let full = all_words(letter);
            for source in [
                &facts[0].contribution,
                &facts[1].contribution,
                &excerpt.excerpt,
            ] {
                assert_eq!(full.matches(source.as_str()).count(), 1);
            }
        }
        let regular_generated = generated_words(regular_evidence);
        let concise_generated = generated_words(concise_evidence);
        for (longer, shorter) in regular_generated.iter().zip(&concise_generated).take(2) {
            assert_ne!(longer, shorter);
            assert!(median_sentence_words(shorter) * 4 <= median_sentence_words(longer) * 3);
        }
        let retained = [
            Segment::Fact {
                id: facts[0].id.clone(),
                revision: facts[0].revision.clone(),
                fact_kind: FactKind::Employment,
                source: facts[0].source.clone(),
                text: facts[0].contribution.clone(),
            },
            Segment::Fact {
                id: facts[1].id.clone(),
                revision: facts[1].revision.clone(),
                fact_kind: FactKind::Project,
                source: facts[1].source.clone(),
                text: facts[1].contribution.clone(),
            },
            Segment::Narrative {
                file_version_id: excerpt.file_version_id.clone(),
                content_digest: excerpt.content_digest.clone(),
                text: excerpt.excerpt.clone(),
            },
        ];
        assert_eq!(
            retained_sources(regular_evidence),
            retained.iter().collect::<Vec<_>>()
        );
        assert_eq!(
            retained_sources(concise_evidence),
            retained.iter().collect::<Vec<_>>()
        );
        assert_eq!(
            compose(
                tag,
                role,
                &selected,
                &facts,
                Some(&excerpt),
                confirmed("Use short sentences.", BOTH)
            )
            .unwrap(),
            concise
        );
        let encoded = serde_json::to_value(&concise).unwrap();
        assert_eq!(encoded["version"], "v1");
        assert_eq!(encoded["language"], tag);
        assert_eq!(encoded["passages"][0]["segments"][0]["kind"], "generated");
        assert_eq!(encoded["passages"][0]["slot"], "application");
        assert_eq!(
            encoded["passages"][1]["segments"][1]["factKind"],
            "employment"
        );
        assert_eq!(
            serde_json::from_value::<LocalLetter>(encoded).unwrap(),
            concise
        );
    }
}

#[test]
fn the_exact_single_supported_instructions_apply_only_with_the_confirmed_language() {
    let facts = [fact(3, "project", "I arranged a small demonstration.")];
    let selected = choices(&facts);
    let role = "Workshop coordinator";
    for tag in ["it", "fr-CH"] {
        let regular =
            compose(tag, role, &selected, &facts, None, Direction::VerifiedEmpty).unwrap();
        let first = compose(
            tag,
            role,
            &selected,
            &facts,
            None,
            confirmed("Use short sentences.", BOTH),
        )
        .unwrap();
        for exact in [
            "Use short sentences",
            "Usa frasi brevi.",
            "Usa frasi brevi",
            "Utilisez des phrases courtes.",
            "Utilisez des phrases courtes",
        ] {
            assert_eq!(
                compose(tag, role, &selected, &facts, None, confirmed(exact, BOTH)).unwrap(),
                first
            );
        }
        for unsupported in [
            "use short sentences.",
            "Use short sentences. Mention a salary.",
            "Use short sentences.\nKeep the numbers.",
            "\"Use short sentences.\"",
            "Use short sentences. ",
            " Use short sentences.",
        ] {
            let letter = compose(
                tag,
                role,
                &selected,
                &facts,
                None,
                confirmed(unsupported, BOTH),
            )
            .unwrap();
            assert_eq!(letter.applicability, Applicability::UnsupportedDirection);
            assert_eq!(letter.style, Style::Regular);
            assert_eq!(letter.passages, regular.passages);
        }
        let other = if tag == "it" { SWISS_FRENCH } else { ITALIAN };
        let excluded = compose(
            tag,
            role,
            &selected,
            &facts,
            None,
            confirmed("Use short sentences.", other),
        )
        .unwrap();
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
    for (tag, employed_marker, project_marker) in [
        ("it", "profession", "progett"),
        ("fr-CH", "profession", "projet"),
    ] {
        for direction in [
            Direction::VerifiedEmpty,
            confirmed("Usa frasi brevi.", BOTH),
        ] {
            let first = compose(
                tag,
                "Stock assistant",
                &choices(&employment),
                &employment,
                None,
                direction,
            )
            .unwrap();
            let second = compose(
                tag,
                "Records assistant",
                &choices(&employment),
                &employment,
                None,
                direction,
            )
            .unwrap();
            let different_evidence = compose(
                tag,
                "Stock assistant",
                &choices(&project),
                &project,
                None,
                direction,
            )
            .unwrap();
            let (opening, evidence) = body_passages(&first);
            let (other_opening, other_evidence) = body_passages(&second);
            let (_, project_evidence) = body_passages(&different_evidence);
            assert!(opening.contains("Stock assistant"));
            assert!(other_opening.contains("Records assistant"));
            assert!(!other_opening.contains("Stock assistant"));
            assert_ne!(evidence, other_evidence);
            assert!(generated_words(evidence)[0].contains("Stock assistant"));
            assert!(generated_words(other_evidence)[0].contains("Records assistant"));
            assert!(generated_words(evidence)[0].contains(employed_marker));
            assert!(!generated_words(evidence)[0].contains(project_marker));
            assert!(generated_words(project_evidence)[0].contains(project_marker));
            assert!(!generated_words(project_evidence)[0].contains(employed_marker));
            assert_eq!(retained_sources(evidence), retained_sources(other_evidence));
            paired_source_introductions(evidence);
            paired_source_introductions(project_evidence);
        }
    }
}

#[test]
fn missing_malformed_or_crossed_evidence_and_unverified_directions_are_held() {
    let facts = [
        fact(6, "project", "I arranged a display."),
        fact(7, "employment", "I counted the items."),
    ];
    let selected = choices(&facts);
    let literal = narrative();
    let run =
        |choices: &[FactChoice], records: &[ProfileFact], literal: Option<&NarrativeChoice>| {
            compose(
                "it",
                "Storekeeper",
                choices,
                records,
                literal,
                Direction::VerifiedEmpty,
            )
        };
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
        assert!(
            compose(
                tag,
                "Storekeeper",
                &selected,
                &facts,
                None,
                Direction::VerifiedEmpty
            )
            .is_err()
        );
    }
    for direction in [
        Direction::Unconfirmed,
        confirmed("Use short sentences.", &[]),
        confirmed(
            "Use short sentences.",
            &[Language::Italian, Language::Italian],
        ),
        confirmed(
            "Use short sentences.",
            &[Language::SwissFrench, Language::Italian],
        ),
        confirmed("", BOTH),
        confirmed("Invalid\0instruction", BOTH),
    ] {
        assert!(compose("it", "Storekeeper", &selected, &facts, None, direction).is_err());
    }
}

#[test]
fn exact_document_limits_hold_unbounded_or_ambiguous_source_data() {
    let facts = [fact(8, "project", "I cleaned the workbench.")];
    let selected = choices(&facts);
    for role in ["".to_owned(), "\0Storekeeper".to_owned(), "x".repeat(2001)] {
        assert!(
            compose(
                "it",
                &role,
                &selected,
                &facts,
                None,
                Direction::VerifiedEmpty
            )
            .is_err()
        );
    }
    let mut literal = narrative();
    literal.excerpt = "x".repeat(2401);
    assert!(
        compose(
            "it",
            "Storekeeper",
            &selected,
            &facts,
            Some(&literal),
            Direction::VerifiedEmpty
        )
        .is_err()
    );
    let oversized_fact = [fact(9, "project", &"x".repeat(2001))];
    assert!(
        compose(
            "it",
            "Storekeeper",
            &choices(&oversized_fact),
            &oversized_fact,
            None,
            Direction::VerifiedEmpty
        )
        .is_err()
    );
    let too_many: Vec<_> = (10..43)
        .map(|id| fact(id, "project", "I checked one item."))
        .collect();
    assert!(
        compose(
            "fr-CH",
            "Storekeeper",
            &choices(&too_many),
            &too_many,
            None,
            Direction::VerifiedEmpty
        )
        .is_err()
    );
    let bounded: Vec<_> = (10..41)
        .map(|id| fact(id, "project", "I checked one item."))
        .collect();
    assert!(
        compose(
            "it",
            "Storekeeper",
            &choices(&bounded),
            &bounded,
            None,
            Direction::VerifiedEmpty
        )
        .is_ok()
    );
    let beyond: Vec<_> = (10..42)
        .map(|id| fact(id, "project", "I checked one item."))
        .collect();
    assert!(
        compose(
            "it",
            "Storekeeper",
            &choices(&beyond),
            &beyond,
            None,
            Direction::VerifiedEmpty
        )
        .is_err()
    );
    let multiline = [fact(9, "project", &format!("Start{}End", "\n".repeat(60)))];
    let bounded_line = compose(
        "it",
        "Storekeeper",
        &choices(&multiline),
        &multiline,
        None,
        Direction::VerifiedEmpty,
    )
    .unwrap();
    assert!(all_words(&bounded_line).contains(multiline[0].contribution.as_str()));
    let excess = [fact(9, "project", &format!("Start{}End", "\n".repeat(61)))];
    assert!(
        compose(
            "it",
            "Storekeeper",
            &choices(&excess),
            &excess,
            None,
            Direction::VerifiedEmpty
        )
        .is_err()
    );
    let too_many_bytes: Vec<_> = (10..30)
        .map(|id| fact(id, "project", &"📚".repeat(2000)))
        .collect();
    assert!(
        compose(
            "fr-CH",
            "Storekeeper",
            &choices(&too_many_bytes),
            &too_many_bytes,
            None,
            Direction::VerifiedEmpty
        )
        .is_err()
    );
    let exactly = [fact(9, "project", &"é".repeat(2000))];
    literal.excerpt = "λ".repeat(2400);
    let role = "役".repeat(2000);
    let value = compose(
        "it",
        &role,
        &choices(&exactly),
        &exactly,
        Some(&literal),
        Direction::VerifiedEmpty,
    )
    .unwrap();
    assert_eq!(value.role, role);
    let (_, evidence) = body_passages(&value);
    let retained = retained_sources(evidence);
    assert!(matches!(retained[0], Segment::Fact { text, .. } if text == &exactly[0].contribution));
    assert!(matches!(retained[1], Segment::Narrative { text, .. } if text == &literal.excerpt));
}

#[test]
fn distinct_same_kind_contributions_are_individually_part_of_the_evidence_body() {
    let facts = [
        fact(
            70,
            "employment",
            "The handover report records four inspected shelves.",
        ),
        fact(
            71,
            "employment",
            "The shift register records work on packaging, under supervision.",
        ),
    ];
    let alternative = [
        fact(
            72,
            "employment",
            "The log records checks of incoming labels without independent approval.",
        ),
        facts[1].clone(),
    ];
    let literal = narrative();
    for tag in ["it", "fr-CH"] {
        let role = "Warehouse support";
        let mut styles = Vec::new();
        for direction in [
            Direction::VerifiedEmpty,
            confirmed("Use short sentences.", BOTH),
        ] {
            let letter = compose(
                tag,
                role,
                &choices(&facts),
                &facts,
                Some(&literal),
                direction,
            )
            .unwrap();
            let changed = compose(
                tag,
                role,
                &choices(&alternative),
                &alternative,
                Some(&literal),
                direction,
            )
            .unwrap();
            let (_, evidence) = body_passages(&letter);
            let (_, changed_evidence) = body_passages(&changed);
            paired_source_introductions(evidence);
            paired_source_introductions(changed_evidence);
            assert_ne!(evidence, changed_evidence);
            assert_ne!(evidence[1], changed_evidence[1]);
            assert_eq!(&evidence[2..], &changed_evidence[2..]);
            assert!(generated_words(evidence)[0].contains(role));
            for (record, source) in facts.iter().zip(retained_sources(evidence)) {
                assert!(
                    matches!(source, Segment::Fact { id, revision, text, .. } if id == &record.id && revision == &record.revision && text == &record.contribution)
                );
            }
            for generated in generated_words(evidence) {
                for authorship_claim in [
                    "ho descritto",
                    "mie parole",
                    "ma description",
                    "mes propres mots",
                    "j’ai décrit",
                    "conservando le parole",
                    "conservant les termes",
                ] {
                    assert!(!generated.contains(authorship_claim));
                }
            }
            for record in &facts {
                assert_eq!(
                    all_words(&letter)
                        .matches(record.contribution.as_str())
                        .count(),
                    1
                );
            }
            assert_eq!(
                all_words(&letter).matches(literal.excerpt.as_str()).count(),
                1
            );
            assert!(!all_words(&changed).contains(facts[0].contribution.as_str()));
            assert_eq!(
                all_words(&changed)
                    .matches(alternative[0].contribution.as_str())
                    .count(),
                1
            );
            styles.push(letter);
        }
        let (_, longer) = body_passages(&styles[0]);
        let (_, shorter) = body_passages(&styles[1]);
        assert_eq!(retained_sources(longer), retained_sources(shorter));
        for (regular, concise) in generated_words(longer)
            .iter()
            .zip(generated_words(shorter))
            .take(2)
        {
            assert_ne!(regular, &concise);
            assert!(median_sentence_words(concise) * 4 <= median_sentence_words(regular) * 3);
        }
    }
}

#[test]
fn second_writer_has_a_complete_letter_in_both_languages_and_preserves_every_source() {
    let records = [
        fact(82, "employment", "The log lists six indexed samples."),
        fact(
            83,
            "employment",
            "Étiquettes contrôlées avant le rangement.\n\nLot A & B.",
        ),
        fact(84, "project", "Ho preparato una tabella per le prove."),
    ];
    let selected = choices(&records);
    let literal = NarrativeChoice {
        file_version_id: identity(850),
        content_digest: "5c".repeat(32),
        excerpt: "Results <pending> & notes:\n\nRecheck after sorting.".into(),
    };
    for (tag, role, greeting, closing) in [
        (
            "it",
            "Tecnico di laboratorio",
            "Buongiorno,",
            "Cordiali saluti.",
        ),
        (
            "fr-CH",
            "Préparation des commandes",
            "Madame, Monsieur,",
            "Je vous adresse mes salutations distinguées.",
        ),
    ] {
        let write = |direction| {
            compose_version(
                WriterVersion::V2,
                tag,
                role,
                &selected,
                &records,
                Some(&literal),
                direction,
            )
            .unwrap()
        };
        let regular = write(Direction::VerifiedEmpty);
        let shorter = write(confirmed("Use short sentences.", BOTH));
        assert_eq!(regular.version, WriterVersion::V2);
        assert_eq!(regular.style, Style::Regular);
        assert_eq!(shorter.style, Style::ShortSentences);
        assert_eq!(shorter.applicability, Applicability::Applied);
        assert_eq!(serde_json::to_value(regular.version).unwrap(), "v2");
        assert_eq!(regular.role, role);
        for letter in [&regular, &shorter] {
            let [application, evidence] = &letter.passages;
            assert_eq!(application.slot, Slot::Application);
            assert_eq!(evidence.slot, Slot::Evidence);
            let [
                Segment::Generated {
                    text: actual_greeting,
                },
                Segment::Generated { text: statement },
            ] = application.segments.as_slice()
            else {
                panic!("expected a greeting followed by the application");
            };
            assert_eq!(actual_greeting, greeting);
            assert!(statement.contains(role));
            let (last, pairs) = evidence.segments.split_last().unwrap();
            assert!(matches!(last, Segment::Generated { text } if text == closing));
            paired_source_introductions(pairs);
            assert_eq!(pairs.len(), 8);
            for (record, pair) in records.iter().zip(pairs.chunks_exact(2)) {
                assert_eq!(
                    pair[1],
                    Segment::Fact {
                        id: record.id.clone(),
                        revision: record.revision.clone(),
                        fact_kind: FactKind::from_tag(&record.kind).unwrap(),
                        source: record.source.clone(),
                        text: record.contribution.clone(),
                    }
                );
                assert_eq!(
                    all_words(letter)
                        .matches(record.contribution.as_str())
                        .count(),
                    1
                );
            }
            assert_eq!(
                pairs[7],
                Segment::Narrative {
                    file_version_id: literal.file_version_id.clone(),
                    content_digest: literal.content_digest.clone(),
                    text: literal.excerpt.clone(),
                }
            );
            let words = all_words(letter);
            for exact in [role, greeting, closing, literal.excerpt.as_str()] {
                assert_eq!(words.matches(exact).count(), 1);
            }
            for introduction in generated_words(pairs) {
                for repeated_request in [
                    "valutare",
                    "valutazione",
                    "examiner",
                    "examen",
                    "je joins",
                    "allegato",
                ] {
                    assert!(!introduction.contains(repeated_request));
                }
            }
            assert_ne!(pairs[0].text(), pairs[2].text());
            assert_ne!(pairs[2].text(), pairs[4].text());
        }
        let regular_application = regular.passages[0].segments[1].text();
        let short_application = shorter.passages[0].segments[1].text();
        assert!(
            median_sentence_words(short_application) * 4
                <= median_sentence_words(regular_application) * 3
        );
        let regular_evidence = &regular.passages[1].segments;
        let shorter_evidence = &shorter.passages[1].segments;
        assert_eq!(
            retained_sources(regular_evidence),
            retained_sources(shorter_evidence)
        );
        for (long, short) in generated_words(regular_evidence)
            .iter()
            .zip(generated_words(shorter_evidence))
            .take(4)
        {
            assert_ne!(long, &short);
            assert!(median_sentence_words(short) * 4 <= median_sentence_words(long) * 3);
        }
        assert_eq!(write(Direction::Withdrawn).passages, regular.passages);
        assert_eq!(
            write(confirmed("Use short sentences, and add an award.", BOTH)).passages,
            regular.passages
        );
    }
}

#[test]
fn second_writer_counts_the_greeting_and_closing_with_retained_line_breaks() {
    for (count, allowed) in [(30, true), (31, false)] {
        let records: Vec<_> = (0..count)
            .map(|id| fact(id + 100, "project", "Checked a label."))
            .collect();
        assert_eq!(
            compose_version(
                WriterVersion::V2,
                "it",
                "Tecnico di inventario",
                &choices(&records),
                &records,
                None,
                Direction::VerifiedEmpty,
            )
            .is_ok(),
            allowed
        );
    }
    for (breaks, allowed) in [(58, true), (59, false)] {
        let record = [fact(
            150,
            "project",
            &format!("Start{}End", "\n".repeat(breaks)),
        )];
        assert_eq!(
            compose_version(
                WriterVersion::V2,
                "fr-CH",
                "Technicien de stock",
                &choices(&record),
                &record,
                None,
                Direction::VerifiedEmpty,
            )
            .is_ok(),
            allowed
        );
    }
}

#[test]
fn explicit_first_writer_keeps_its_original_application_and_evidence_words() {
    let records = [fact(90, "project", "Un journal de bord vérifié.")];
    let selected = choices(&records);
    let letter = compose_version(
        WriterVersion::V1,
        "fr-CH",
        "Assistant documentaire",
        &selected,
        &records,
        None,
        Direction::VerifiedEmpty,
    )
    .unwrap();
    let (application, evidence) = body_passages(&letter);
    assert_eq!(letter.version, WriterVersion::V1);
    assert_eq!(serde_json::to_value(letter.version).unwrap(), "v1");
    assert_eq!(
        application,
        "Je vous adresse ma candidature au poste « Assistant documentaire » afin de soumettre à votre appréciation mon parcours et les activités dont je rends compte dans cette lettre."
    );
    assert_eq!(evidence.len(), 2);
    assert_eq!(
        evidence[0].text(),
        "Pour l’examen de ma candidature au poste « Assistant documentaire », je vous soumets une contribution issue de mon travail de projet :"
    );
    assert_eq!(evidence[1].text(), records[0].contribution);
    assert_eq!(
        letter,
        compose(
            "fr-CH",
            "Assistant documentaire",
            &selected,
            &records,
            None,
            Direction::VerifiedEmpty
        )
        .unwrap()
    );
}
