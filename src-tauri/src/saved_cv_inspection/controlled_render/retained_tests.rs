use super::Work;
use super::retained::{Evidence, Sealed};
use std::{fs, path::Path};

fn isolated() -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt;
    tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap()
}

fn attempt(root: &Path) -> Work<'static> {
    let work = Work::create(root, "d19043aa-f860-4f66-95ff-8d15b3c074c2").unwrap();
    work.write(
        "render/saved.pdf",
        b"%PDF-1.7\nSynthetic retention\n%%EOF\n",
    )
    .unwrap();
    work.write("decode/text-1.txt", b"Original page text")
        .unwrap();
    work.write("artifacts.json", b"{}").unwrap();
    work.write("saved.docx", b"Disposable staged input")
        .unwrap();
    work
}

#[test]
fn retained_evidence_moves_original_objects_and_reopens_without_staging() {
    let staging = isolated();
    let destination = isolated();
    let parent = Evidence::open_directory(destination.path()).unwrap();
    let work = attempt(staging.path());
    let objects = Sealed::capture(&work).unwrap();
    let retained = objects
        .retain(&work, &parent, crate::contract::sha256(b"inventory test"))
        .unwrap();
    assert_eq!(
        retained.members(&parent).unwrap().get("render/saved.pdf"),
        objects.members().get("render/saved.pdf"),
    );
    let pages = destination.path().join("pages");
    assert_eq!(
        fs::read(pages.join("decode/text-1.txt")).unwrap(),
        b"Original page text"
    );
    assert!(!pages.join("saved.docx").exists());
    assert!(!pages.join("profile").exists());
    assert!(work.path.join("saved.docx").is_file());
    assert!(!work.path.join("render").exists());
    let encoded = serde_json::to_vec(&retained).unwrap();
    let reopened: Evidence = serde_json::from_slice(&encoded).unwrap();
    assert!(reopened.members(&parent).is_ok());
    assert!(
        objects
            .retain(&work, &parent, crate::contract::sha256(b"inventory test"))
            .is_err()
    );
}

#[test]
fn retention_and_reopening_refuse_equal_bytes_with_a_different_identity() {
    for replace_before_move in [true, false] {
        let staging = isolated();
        let destination = isolated();
        let parent = Evidence::open_directory(destination.path()).unwrap();
        let work = attempt(staging.path());
        let sealed = Sealed::capture(&work).unwrap();
        let retained = if replace_before_move {
            None
        } else {
            Some(
                sealed
                    .retain(&work, &parent, crate::contract::sha256(b"inventory test"))
                    .unwrap(),
            )
        };
        let path = if replace_before_move {
            work.path.join("decode/text-1.txt")
        } else {
            destination.path().join("pages/decode/text-1.txt")
        };
        let bytes = fs::read(&path).unwrap();
        fs::rename(&path, staging.path().join("replaced")).unwrap();
        work.write(
            if replace_before_move {
                "decode/text-1.txt"
            } else {
                "replacement"
            },
            &bytes,
        )
        .unwrap();
        if let Some(retained) = retained {
            fs::rename(work.path.join("replacement"), path).unwrap();
            assert!(retained.members(&parent).is_err());
        } else {
            assert!(
                sealed
                    .retain(&work, &parent, crate::contract::sha256(b"inventory test"))
                    .is_err()
            );
            assert!(!destination.path().join("pages").exists());
        }
    }
}

#[test]
fn retained_inventory_rejects_an_extra_alias_or_crossed_parent() {
    let staging = isolated();
    let destination = isolated();
    let other = isolated();
    let parent = Evidence::open_directory(destination.path()).unwrap();
    let work = attempt(staging.path());
    let retained = Sealed::capture(&work)
        .unwrap()
        .retain(&work, &parent, crate::contract::sha256(b"inventory test"))
        .unwrap();
    let pages = destination.path().join("pages");
    assert!(
        retained
            .members(&Evidence::open_directory(other.path()).unwrap())
            .is_err()
    );
    fs::hard_link(pages.join("render/saved.pdf"), staging.path().join("alias")).unwrap();
    assert!(retained.members(&parent).is_err());
    fs::remove_file(staging.path().join("alias")).unwrap();
    fs::write(pages.join("decode/unexpected"), b"Unexpected").unwrap();
    assert!(retained.members(&parent).is_err());
}

#[test]
fn passive_page_read_revalidates_the_complete_original_set() {
    use super::{Manifest, file_identity, identity, page_manifest_digest};
    use crate::contract::{
        AdmissionIntent, AdmissionRequest, EffectiveFont, EvidenceKey, FontRole, OutputFormat,
        PageEvidence, PageKey, PageSet, RenderIdentity, sha256,
    };
    use crate::contract::{
        AdmissionLockWitness, AdmissionReservation, TextEvidence, coverage_commitment,
    };
    use uuid::Uuid;

    let attempt = "d19043aa-f860-4f66-95ff-8d15b3c074c2";
    let staging = isolated();
    let destination = isolated();
    let parent = Evidence::open_directory(destination.path()).unwrap();
    let work = Work::create(staging.path(), attempt).unwrap();
    let binding = crate::fault_controls::binding();
    let pdf = b"%PDF-1.7\nSynthetic retention\n%%EOF\n";
    let image = b"Synthetic decoder image bytes";
    let text = "Original page text";
    work.write("render/saved.pdf", pdf).unwrap();
    work.write("decode/text-1.txt", text.as_bytes()).unwrap();
    work.write("decode/page-1.png", image).unwrap();
    for label in [
        "writer",
        "page-count",
        "boxes",
        "raw-text",
        "positions",
        "embedded-fonts",
        "run-fonts",
        "raster",
    ] {
        for suffix in ["stdout", "stderr", "settled"] {
            work.write(&format!("decode/{label}.{suffix}"), b"synthetic")
                .unwrap();
        }
    }
    for leaf in ["frames.json", "font-use.json", "ordered-comparison"] {
        work.write(&format!("decode/{leaf}"), b"synthetic").unwrap();
    }
    let page = PageEvidence {
        key: PageKey {
            ordinal: 1,
            image_digest: sha256(image),
            text_digest: sha256(text.as_bytes()),
        },
        width: 900,
        height: 1200,
    };
    let evidence = vec![page];
    work.write(
        "decode/page-evidence.json",
        &serde_json::to_vec(&evidence).unwrap(),
    )
    .unwrap();
    let configuration = sha256(b"synthetic configuration");
    let comparison = sha256(b"synthetic comparison");
    let manifest = Manifest {
        request: AdmissionRequest {
            operation_id: "original-request".into(),
            binding: binding.clone(),
            intent: AdmissionIntent::Start {},
        },
        attempt: attempt.into(),
        configuration: configuration.clone(),
        pdf: sha256(pdf),
        pdf_identity: file_identity(&work.path.join("render/saved.pdf")).unwrap(),
        text: sha256(&serde_json::to_vec(&[text]).unwrap()),
        text_leaves: vec![sha256(text.as_bytes())],
        comparison: comparison.clone(),
        pages: evidence.clone(),
        files: work.captured.borrow().clone(),
    }
    .seal(&work)
    .unwrap();
    let component = |name: &str| identity(name, "1.0", &sha256(name.as_bytes()));
    let mut pages = PageSet {
        key: EvidenceKey {
            attempt_id: attempt.into(),
            output_digest: sha256(pdf),
            page_set_digest: String::new(),
            comparison_digest: comparison,
            coverage_digest: sha256(b"synthetic coverage"),
        },
        render: RenderIdentity {
            artifact_manifest_digest: Some(manifest),
            configuration_digest: configuration,
            output_format: OutputFormat::Pdf,
            renderer: component("Synthetic writer"),
            decoder: component("Synthetic decoder"),
            decoder_library: component("Synthetic library"),
            effective_fonts: vec![
                EffectiveFont {
                    face: component("Synthetic regular"),
                    face_index: 0,
                    role: FontRole::Regular,
                },
                EffectiveFont {
                    face: component("Synthetic bold"),
                    face_index: 0,
                    role: FontRole::Bold,
                },
            ],
        },
        pages: evidence,
        text_matches: true,
        coverage_complete: true,
    };
    pages.key.page_set_digest = page_manifest_digest(&pages);
    let sealed = Sealed::capture(&work).unwrap();
    let commitment = coverage_commitment(&binding, &pages);
    let encoded = serde_json::to_vec(&sealed.retain(&work, &parent, commitment).unwrap()).unwrap();
    drop(sealed);
    drop(work);
    staging.close().unwrap();
    let cold: Evidence = serde_json::from_slice(&encoded).unwrap();
    assert!(cold.validate(&parent, &binding, &pages).is_ok());
    let reservation = AdmissionReservation {
        request: AdmissionRequest {
            operation_id: "original-request".into(),
            binding: binding.clone(),
            intent: AdmissionIntent::Start {},
        },
        requested_configuration: pages.render.configuration_digest.clone(),
        attempt_id: attempt.into(),
        first_snapshot: true,
        store_witness: Uuid::new_v4(),
        passage_commitment: None,
        lock: AdmissionLockWitness {
            file: ((1, 2), (1, 3)),
            nonce: Uuid::new_v4(),
        },
    };
    let confirmed = TextEvidence {
        attempt_id: attempt.into(),
        input_digest: binding.content_digest.clone(),
        output_digest: pages.key.output_digest.clone(),
        ordered_text_digest: sha256(&serde_json::to_vec(&[text]).unwrap()),
        artifact_manifest_digest: pages.render.artifact_manifest_digest.clone(),
        comparison_digest: pages.key.comparison_digest.clone(),
        matches: true,
    };
    assert!(
        cold.validate_result(&parent, &reservation, &confirmed, &pages)
            .is_ok()
    );
    let mut crossed = reservation.clone();
    crossed.request.operation_id = "another-request".into();
    assert!(
        cold.validate_result(&parent, &crossed, &confirmed, &pages)
            .is_err()
    );
    let mut crossed_configuration = reservation.clone();
    crossed_configuration.requested_configuration = sha256(b"another installed profile");
    assert!(
        cold.validate_result(&parent, &crossed_configuration, &confirmed, &pages)
            .is_err()
    );
    let mut substituted = confirmed.clone();
    substituted.ordered_text_digest = sha256(b"different order");
    assert!(
        cold.validate_result(&parent, &reservation, &substituted, &pages)
            .is_err()
    );
    let mut other_coverage = pages.clone();
    other_coverage.key.coverage_digest = sha256(b"coverage from another comparison");
    assert!(other_coverage.valid());
    assert_eq!(
        page_manifest_digest(&other_coverage),
        pages.key.page_set_digest
    );
    assert!(
        cold.validate_result(&parent, &reservation, &confirmed, &other_coverage)
            .is_err()
    );
    assert!(cold.page(&parent, &binding, &other_coverage, 1).is_none());
    assert_eq!(
        cold.page(&parent, &binding, &pages, 1),
        Some((image.to_vec(), text.into()))
    );
    assert!(cold.page(&parent, &binding, &pages, 2).is_none());
    let mut changed_binding = binding.clone();
    changed_binding.content_digest = sha256(b"other saved bytes");
    assert!(cold.page(&parent, &changed_binding, &pages, 1).is_none());
    let other_leaf = destination.path().join("pages/decode/frames.json");
    fs::rename(&other_leaf, destination.path().join("original-frames")).unwrap();
    fs::copy(destination.path().join("original-frames"), other_leaf).unwrap();
    assert!(cold.validate(&parent, &binding, &pages).is_err());
    assert!(cold.page(&parent, &binding, &pages, 1).is_none());
}
