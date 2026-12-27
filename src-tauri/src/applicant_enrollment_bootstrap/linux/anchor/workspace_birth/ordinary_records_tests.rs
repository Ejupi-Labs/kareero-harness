use super::ordinary_records::{
    Inspection, Lifecycle, MAX_LOG, MaterialsEvidence, Publication, Setup, count_reservations,
};
use super::records::{Originals, Publication as ControlledPublication};
use super::*;

fn witness(inode: u64) -> ObjectWitness {
    ObjectWitness {
        device: 1,
        inode,
        handle_type: 1,
        handle: vec![inode as u8],
    }
}

fn id(value: u8) -> Uuid {
    Uuid::parse_str(&format!("11111111-2222-4333-8444-{value:012x}")).unwrap()
}

fn frame(payload: &str) -> Vec<u8> {
    format!("{:08x}\n{payload}\n", payload.len()).into_bytes()
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn witnesses() -> [ObjectWitness; 13] {
    std::array::from_fn(|index| witness(index as u64 + 1))
}

fn originals(w: &[ObjectWitness; 13]) -> Originals<'_> {
    Originals {
        account_uid: 1000,
        config: &w[0],
        control: &w[1],
        data: &w[2],
        path: "/synthetic/data/com.ejupilabs.kareero",
        chain: &w[3],
        terminal: &w[4],
    }
}

#[test]
fn ordinary_reserved_frame_has_the_exact_versioned_canonical_encoding() {
    let w = witnesses();
    let originals = originals(&w);
    let publication = Publication::reserve(&originals, id(1)).unwrap();
    let zero = "0".repeat(64);
    let operation = id(1).to_string();
    let name = format!(".kareero-cv-{operation}.pending");
    let config = r#"{"device":1,"inode":1,"handle_type":1,"handle":[1]}"#;
    let control = r#"{"device":1,"inode":2,"handle_type":1,"handle":[2]}"#;
    let data = r#"{"device":1,"inode":3,"handle_type":1,"handle":[3]}"#;
    let chain = r#"{"device":1,"inode":4,"handle_type":1,"handle":[4]}"#;
    let terminal = r#"{"device":1,"inode":5,"handle_type":1,"handle":[5]}"#;
    let path = originals.path;
    let expected_chain = frame(&format!(
        r#"{{"version":2,"purpose":"saved-cv-inspection-workspace-publication","ordinal":0,"previousDigest":"{zero}","accountUid":1000,"operationId":"{operation}","configParent":{config},"controlDirectory":{control},"dataParent":{data},"workspacePath":"{path}","phase":"birth_reserved","workspace":null,"preparationName":"{name}"}}"#
    ));
    let birth = digest(&expected_chain);
    let expected_terminal = frame(&format!(
        r#"{{"version":2,"purpose":"saved-cv-inspection-workspace-publication","ordinal":0,"previousDigest":"{zero}","operationId":"{operation}","birthDigest":"{birth}","chainLength":{},"chainDigest":"{birth}","phase":"birth_reserved","workspace":null,"originFile":null,"preparationName":"{name}"}}"#,
        expected_chain.len()
    ));
    let expected_origin = format!(
        r#"{{"version":2,"purpose":"saved-cv-inspection-workspace-publication","accountUid":1000,"operationId":"{operation}","configParent":{config},"controlDirectory":{control},"dataParent":{data},"workspacePath":"{path}","chainFile":{chain},"terminalFile":{terminal},"birthDigest":"{birth}","preparationName":"{name}"}}"#
    );
    assert_eq!(publication.chain, expected_chain);
    assert_eq!(publication.terminal, expected_terminal);
    assert_eq!(publication.origin, expected_origin.as_bytes());
    assert!(
        Publication::verify_prepared(
            &originals,
            &publication.origin,
            &publication.chain,
            &publication.terminal,
            &w[5],
            &w[6]
        )
        .is_err()
    );
}

#[test]
fn prepared_binding_survives_every_ordinary_endpoint_but_complete_logs_do_not() {
    let w = witnesses();
    let originals = originals(&w);
    let mut publication = Publication::reserve(&originals, id(1)).unwrap();
    publication.prepare(&originals, &w[5], &w[6]).unwrap();
    let binding = Publication::verify_prepared(
        &originals,
        &publication.origin,
        &publication.chain,
        &publication.terminal,
        &w[5],
        &w[6],
    )
    .unwrap();
    let serialized = serde_json::to_value(&binding).unwrap();
    let (first_chain, _) = publication.chain.split_at(
        publication
            .chain
            .iter()
            .skip(9)
            .position(|b| *b == b'\n')
            .unwrap()
            + 10,
    );
    assert_eq!(serialized["birthDigest"], digest(first_chain));
    assert_eq!(serialized["chainDigest"], digest(&publication.chain));
    assert_eq!(serialized["terminalDigest"], digest(&publication.terminal));
    assert_eq!(serialized["scope"], id(1).to_string());
    let (reserved, settled) = materials_records(&binding, &w[7], &w[8], &w[9], &w[10], id(2));
    let evidence = MaterialsEvidence {
        control: &w[7],
        reserved_file: &w[8],
        settled_file: &w[9],
        store: &w[10],
        reserved: &reserved,
        settled: &settled,
    };
    let verify = |p: &Publication| {
        Publication::verify(
            &originals,
            &p.origin,
            &p.chain,
            &p.terminal,
            &w[5],
            &w[6],
            &evidence,
        )
    };
    assert!(verify(&publication).is_err());
    publication.publish(&evidence).unwrap();
    let published = publication.clone();
    let first = verify(&published).unwrap();
    assert_eq!(first.binding, binding);
    assert_eq!(first.lifecycle, Lifecycle::Published);
    let setup = Setup {
        operation_id: id(3),
        generation: id(4),
        binding_digest: "a".repeat(64),
    };
    publication.reserve_setup(setup.clone()).unwrap();
    let pending = publication.clone();
    let second = verify(&pending).unwrap();
    assert_eq!(second.binding, binding);
    assert_eq!(second.lifecycle, Lifecycle::SetupReserved(setup.clone()));
    assert_ne!(second.endpoint, first.endpoint);
    let mut retired_pending = pending.clone();
    retired_pending.retire(id(5)).unwrap();
    assert_eq!(verify(&retired_pending).unwrap().binding, binding);
    let inspection = Inspection {
        child: witness(20),
        provision: witness(21),
        ledger: witness(22),
    };
    publication.settle_setup(inspection.clone()).unwrap();
    let third = verify(&publication).unwrap();
    assert_eq!(third.binding, binding);
    assert_eq!(
        third.lifecycle,
        Lifecycle::SetupSettled(setup.clone(), inspection.clone())
    );
    assert_ne!(third.endpoint, second.endpoint);
    publication.retire(id(6)).unwrap();
    let retired = verify(&publication).unwrap();
    assert_eq!(retired.binding, binding);
    assert_eq!(
        retired.lifecycle,
        Lifecycle::Retired(setup, Some(inspection), id(6))
    );
    assert_ne!(retired.endpoint, third.endpoint);
    assert!(publication.retire(id(7)).is_err());
    assert!(
        Publication::verify(
            &originals,
            &published.origin,
            &pending.chain,
            &published.terminal,
            &w[5],
            &w[6],
            &evidence
        )
        .is_err()
    );
    assert!(
        Publication::verify(
            &originals,
            &published.origin,
            &published.chain,
            &pending.terminal,
            &w[5],
            &w[6],
            &evidence
        )
        .is_err()
    );
    assert!(
        Publication::verify(
            &originals,
            &publication.origin,
            &publication.chain,
            &publication.terminal,
            &w[5],
            &w[12],
            &evidence
        )
        .is_err()
    );
    let wrong = MaterialsEvidence {
        store: &w[12],
        ..evidence
    };
    let bad_origin = String::from_utf8(settled.clone())
        .unwrap()
        .replace(&id(2).to_string(), &id(7).to_string());
    let bad_evidence = MaterialsEvidence {
        settled: bad_origin.as_bytes(),
        ..evidence
    };
    assert!(
        Publication::verify(
            &originals,
            &published.origin,
            &published.chain,
            &published.terminal,
            &w[5],
            &w[6],
            &bad_evidence
        )
        .is_err()
    );
    let mut extra = publication.clone();
    extra.chain.extend(&published.chain);
    extra.terminal.extend(&published.terminal);
    assert!(verify(&extra).is_err());
    let mut wrong_terminal = pending.clone();
    let offset = wrong_terminal
        .terminal
        .iter()
        .rposition(|b| *b == b'a')
        .unwrap();
    wrong_terminal.terminal[offset] = b'b';
    assert!(verify(&wrong_terminal).is_err());
    let mut incorrect_setup = pending.clone();
    let offset = incorrect_setup
        .chain
        .windows(36)
        .rposition(|window| window == id(3).to_string().as_bytes())
        .unwrap();
    incorrect_setup.chain[offset] = b'2';
    assert!(verify(&incorrect_setup).is_err());
    let mut no_setup = published.clone();
    assert!(no_setup.retire(id(7)).is_err());
    assert!(
        no_setup
            .settle_setup(Inspection {
                child: witness(20),
                provision: witness(21),
                ledger: witness(22)
            })
            .is_err()
    );
    assert!(
        no_setup
            .reserve_setup(Setup {
                operation_id: id(3),
                generation: id(3),
                binding_digest: "a".repeat(64)
            })
            .is_err()
    );
    assert!(
        Publication::verify(
            &originals,
            &published.origin,
            &published.chain,
            &published.terminal,
            &w[5],
            &w[6],
            &wrong
        )
        .is_err()
    );
}

#[test]
fn controlled_and_ordinary_decoders_reject_each_others_originals() {
    let w = witnesses();
    let originals = originals(&w);
    let controlled = ControlledPublication::reserve(&originals, id(1)).unwrap();
    let controlled_origin = controlled.origin.bytes().unwrap();
    let (chain, terminal) = controlled.settlement(&w[5], &w[6]).unwrap();
    let c = [controlled.chain, chain].concat();
    let t = [controlled.terminal, terminal].concat();
    assert!(
        ControlledPublication::verify(&originals, &controlled_origin, &c, &t, &w[5], &w[6]).is_ok()
    );
    assert!(
        Publication::verify_prepared(&originals, &controlled_origin, &c, &t, &w[5], &w[6]).is_err()
    );
    let mut ordinary = Publication::reserve(&originals, id(1)).unwrap();
    ordinary.prepare(&originals, &w[5], &w[6]).unwrap();
    assert!(
        ControlledPublication::verify(
            &originals,
            &ordinary.origin,
            &ordinary.chain,
            &ordinary.terminal,
            &w[5],
            &w[6]
        )
        .is_err()
    );
    assert!(
        Publication::verify_prepared(
            &originals,
            &ordinary.origin,
            &ordinary.chain,
            &ordinary.terminal,
            &w[5],
            &w[6]
        )
        .is_ok()
    );
}

#[test]
fn ordinary_preparation_refuses_malformed_records_and_wrong_originals() {
    let w = witnesses();
    let originals = originals(&w);
    let mut publication = Publication::reserve(&originals, id(1)).unwrap();
    publication.prepare(&originals, &w[5], &w[6]).unwrap();
    let check = |o: &[u8], c: &[u8], t: &[u8]| {
        Publication::verify_prepared(&originals, o, c, t, &w[5], &w[6])
    };
    let origin = String::from_utf8(publication.origin.clone()).unwrap();
    for variant in [
        origin.replace("\"version\":2", "\"version\":2,\"version\":2"),
        origin.replace("\"version\":2", "\"version\": 2"),
        origin.replace("\"version\":2", "\"version\":2,\"extra\":true"),
        origin.replace("\"version\":2,", ""),
        origin.replace(&id(1).to_string(), &id(1).simple().to_string()),
        origin.replace(".pending", "/pending"),
        origin.replace("1000", "1001"),
    ] {
        assert!(
            check(
                variant.as_bytes(),
                &publication.chain,
                &publication.terminal
            )
            .is_err()
        );
    }
    let mut malformed = publication.chain.clone();
    malformed[8] = b'\r';
    assert!(check(&publication.origin, &malformed, &publication.terminal).is_err());
    assert!(
        check(
            &publication.origin,
            &vec![0; MAX_LOG + 1],
            &publication.terminal
        )
        .is_err()
    );
    assert!(check(&vec![0; 8193], &publication.chain, &publication.terminal).is_err());
    assert!(
        Publication::verify_prepared(
            &originals,
            &publication.origin,
            &publication.chain,
            &publication.terminal,
            &w[12],
            &w[6]
        )
        .is_err()
    );
    let oversized_witness = ObjectWitness {
        handle: vec![0; 129],
        ..witness(15)
    };
    assert!(
        Publication::verify_prepared(
            &originals,
            &publication.origin,
            &publication.chain,
            &publication.terminal,
            &oversized_witness,
            &w[6]
        )
        .is_err()
    );
    let wrong = Originals {
        path: "/synthetic/data/other",
        ..originals
    };
    assert!(Publication::reserve(&wrong, id(1)).is_err());
}

fn materials_records(
    binding: &MaterialsWorkspace,
    control: &ObjectWitness,
    reserved: &ObjectWitness,
    settled: &ObjectWitness,
    store: &ObjectWitness,
    operation: Uuid,
) -> (Vec<u8>, Vec<u8>) {
    let json = |w: &ObjectWitness| serde_json::to_string(w).unwrap();
    let binding = serde_json::to_string(binding).unwrap();
    let control = json(control);
    let reserved_file = json(reserved);
    let settled_file = json(settled);
    let store = json(store);
    let zero = "0".repeat(64);
    let reserved = format!(r#"{{"version":1,"purpose":"saved-cv-materials-original-export","workspace":{binding},"control":{control},"witness":{reserved_file},"predecessor":"{zero}","phase":{{"phase":"origin_reserved","operation":"{operation}"}}}}"#).into_bytes();
    let predecessor = digest(&reserved);
    let settled = format!(r#"{{"version":1,"purpose":"saved-cv-materials-original-export","workspace":{binding},"control":{control},"witness":{settled_file},"predecessor":"{predecessor}","phase":{{"phase":"origin_settled","operation":"{operation}","store":{store}}}}}"#).into_bytes();
    (reserved, settled)
}

/// The fixture builds the documented wire bytes directly, without invoking
/// either production record encoder or extracting fields from its output.
#[derive(Clone, Default)]
struct ExpectedLogs {
    chain: Vec<Vec<u8>>,
    terminal: Vec<Vec<u8>>,
}

impl ExpectedLogs {
    fn append(&mut self, phase: &str, members: &str) {
        let ordinal = self.chain.len();
        let previous = |frames: &[Vec<u8>]| {
            frames
                .last()
                .map(|bytes| digest(bytes))
                .unwrap_or_else(|| "0".repeat(64))
        };
        let chain_previous = previous(&self.chain);
        let terminal_previous = previous(&self.terminal);
        let operation = id(1);
        let preparation = format!(".kareero-cv-{operation}.pending");
        let config = r#"{"device":1,"inode":1,"handle_type":1,"handle":[1]}"#;
        let control = r#"{"device":1,"inode":2,"handle_type":1,"handle":[2]}"#;
        let data = r#"{"device":1,"inode":3,"handle_type":1,"handle":[3]}"#;
        let (workspace, origin_file) = if ordinal == 0 {
            ("null", "null")
        } else {
            (
                r#"{"device":1,"inode":6,"handle_type":1,"handle":[6]}"#,
                r#"{"device":1,"inode":7,"handle_type":1,"handle":[7]}"#,
            )
        };
        self.chain.push(frame(&format!(
            r#"{{"version":2,"purpose":"saved-cv-inspection-workspace-publication","ordinal":{ordinal},"previousDigest":"{chain_previous}","accountUid":1000,"operationId":"{operation}","configParent":{config},"controlDirectory":{control},"dataParent":{data},"workspacePath":"/synthetic/data/com.ejupilabs.kareero","phase":"{phase}","workspace":{workspace},"preparationName":"{preparation}"{members}}}"#
        )));
        let birth = digest(&self.chain[0]);
        let committed_chain = self.chain.concat();
        let length = committed_chain.len();
        let hash = digest(&committed_chain);
        self.terminal.push(frame(&format!(
            r#"{{"version":2,"purpose":"saved-cv-inspection-workspace-publication","ordinal":{ordinal},"previousDigest":"{terminal_previous}","operationId":"{operation}","birthDigest":"{birth}","chainLength":{length},"chainDigest":"{hash}","phase":"{phase}","workspace":{workspace},"originFile":{origin_file},"preparationName":"{preparation}"{members}}}"#
        )));
    }

    fn compare(&self, actual: &Publication) {
        assert_eq!(actual.chain, self.chain.concat());
        assert_eq!(actual.terminal, self.terminal.concat());
    }

    fn prepared_binding(&self, w: &[ObjectWitness; 13]) -> MaterialsWorkspace {
        assert_eq!(self.chain.len(), 2);
        MaterialsWorkspace {
            account_uid: 1000,
            operation_id: id(1),
            scope: id(1),
            config_parent: w[0].clone(),
            data_parent: w[2].clone(),
            control: w[1].clone(),
            chain: w[3].clone(),
            terminal: w[4].clone(),
            origin: w[6].clone(),
            workspace: w[5].clone(),
            birth_digest: digest(&self.chain[0]),
            chain_digest: digest(&self.chain.concat()),
            terminal_digest: digest(&self.terminal.concat()),
        }
    }
}

fn replace_frame_member(bytes: &[u8], original: &str, replacement: &str) -> Vec<u8> {
    let payload = std::str::from_utf8(&bytes[9..bytes.len() - 1]).unwrap();
    assert_eq!(payload.matches(original).count(), 1);
    frame(&payload.replace(original, replacement))
}

#[test]
fn ordinary_publication_matches_independent_prepared_and_later_frame_prefixes() {
    let w = witnesses();
    let originals = originals(&w);
    let mut expected = ExpectedLogs::default();
    expected.append("birth_reserved", "");
    expected.append("workspace_prepared", "");
    let binding = expected.prepared_binding(&w);
    let mut publication = Publication::reserve(&originals, id(1)).unwrap();
    publication.prepare(&originals, &w[5], &w[6]).unwrap();
    expected.compare(&publication);
    assert_eq!(
        Publication::verify_prepared(
            &originals,
            &publication.origin,
            &expected.chain.concat(),
            &expected.terminal.concat(),
            &w[5],
            &w[6]
        )
        .unwrap(),
        binding
    );
    let (reserved, settled) = materials_records(&binding, &w[7], &w[8], &w[9], &w[10], id(2));
    let evidence = MaterialsEvidence {
        control: &w[7],
        reserved_file: &w[8],
        settled_file: &w[9],
        store: &w[10],
        reserved: &reserved,
        settled: &settled,
    };
    let origin = publication.origin.clone();
    let verify = |logs: &ExpectedLogs, evidence: &MaterialsEvidence<'_>| {
        Publication::verify(
            &originals,
            &origin,
            &logs.chain.concat(),
            &logs.terminal.concat(),
            &w[5],
            &w[6],
            evidence,
        )
    };
    // Use the independent origin records to build both log commitments. A bad
    // Materials predecessor must fail even when both account logs commit to it.
    let bad_settled = String::from_utf8(settled.clone()).unwrap().replace(
        &format!(r#""predecessor":"{}""#, digest(&reserved)),
        &format!(r#""predecessor":"{}""#, "0".repeat(64)),
    );
    assert_ne!(bad_settled.as_bytes(), settled);
    let mut bad_materials_logs = expected.clone();
    bad_materials_logs.append(
        "workspace_published",
        &format!(
            r#","materialsOriginDigest":"{}""#,
            digest(bad_settled.as_bytes())
        ),
    );
    let bad_evidence = MaterialsEvidence {
        settled: bad_settled.as_bytes(),
        ..evidence
    };
    assert!(verify(&bad_materials_logs, &bad_evidence).is_err());
    let material_fields = format!(r#","materialsOriginDigest":"{}""#, digest(&settled));
    expected.append("workspace_published", &material_fields);
    publication.publish(&evidence).unwrap();
    expected.compare(&publication);
    let published_logs = expected.clone();
    assert_eq!(
        verify(&expected, &evidence).unwrap().lifecycle,
        Lifecycle::Published
    );
    for chain_side in [true, false] {
        let mut too_long = published_logs.clone();
        let record = if chain_side {
            &mut too_long.chain
        } else {
            &mut too_long.terminal
        };
        let length = record.concat().len();
        record.push(vec![0; MAX_LOG + 1 - length]);
        assert!(verify(&too_long, &evidence).is_err());
    }

    let setup = Setup {
        operation_id: id(3),
        generation: id(4),
        binding_digest: "a".repeat(64),
    };
    let setup_fields = format!(
        r#"{material_fields},"setupOperationId":"{}","generation":"{}","bindingDigest":"{}""#,
        id(3),
        id(4),
        "a".repeat(64)
    );
    let pending_fields = format!(r#"{setup_fields},"inspection":null"#);
    expected.append("setup_reserved", &pending_fields);
    publication.reserve_setup(setup.clone()).unwrap();
    expected.compare(&publication);
    let pending_logs = expected.clone();
    let pending_publication = publication.clone();
    assert_eq!(
        verify(&expected, &evidence).unwrap().lifecycle,
        Lifecycle::SetupReserved(setup.clone())
    );

    let mut retired_pending = pending_publication;
    let mut retired_pending_logs = pending_logs.clone();
    retired_pending_logs.append(
        "retired",
        &format!(r#"{pending_fields},"retirementOperationId":"{}""#, id(5)),
    );
    retired_pending.retire(id(5)).unwrap();
    retired_pending_logs.compare(&retired_pending);
    assert_eq!(
        verify(&retired_pending_logs, &evidence).unwrap().lifecycle,
        Lifecycle::Retired(setup.clone(), None, id(5))
    );

    let inspection = Inspection {
        child: witness(20),
        provision: witness(21),
        ledger: witness(22),
    };
    let inspection_json = r#"{"child":{"device":1,"inode":20,"handle_type":1,"handle":[20]},"provision":{"device":1,"inode":21,"handle_type":1,"handle":[21]},"ledger":{"device":1,"inode":22,"handle_type":1,"handle":[22]}}"#;
    let settled_fields = format!(r#"{setup_fields},"inspection":{inspection_json}"#);
    expected.append("setup_settled", &settled_fields);
    publication.settle_setup(inspection.clone()).unwrap();
    expected.compare(&publication);
    assert_eq!(
        verify(&expected, &evidence).unwrap().lifecycle,
        Lifecycle::SetupSettled(setup.clone(), inspection.clone())
    );
    expected.append(
        "retired",
        &format!(r#"{settled_fields},"retirementOperationId":"{}""#, id(6)),
    );
    publication.retire(id(6)).unwrap();
    expected.compare(&publication);
    assert_eq!(
        verify(&expected, &evidence).unwrap().lifecycle,
        Lifecycle::Retired(setup, Some(inspection), id(6))
    );

    // Terminal-only attacks retain valid framing and the entire original chain.
    let length = published_logs.chain.concat().len();
    let chain_hash = digest(&published_logs.chain.concat());
    let terminal_previous = digest(&published_logs.terminal[1]);
    for (old, new) in [
        (
            format!(r#""chainLength":{length}"#),
            format!(r#""chainLength":{}"#, length + 1),
        ),
        (
            format!(r#""chainDigest":"{chain_hash}""#),
            format!(r#""chainDigest":"{}""#, "0".repeat(64)),
        ),
        (
            format!(r#""previousDigest":"{terminal_previous}""#),
            format!(r#""previousDigest":"{}""#, "0".repeat(64)),
        ),
    ] {
        let mut corrupted = published_logs.clone();
        corrupted.terminal[2] = replace_frame_member(&corrupted.terminal[2], &old, &new);
        assert!(verify(&corrupted, &evidence).is_err());
    }
    // A chain predecessor can be wrong while its terminal's commitment to the
    // edited bytes is perfectly consistent. Likewise null is part of the
    // reserved setup's closed record, and cannot be omitted from either log.
    let mut bad_link = published_logs.clone();
    let previous = digest(&bad_link.chain[1]);
    bad_link.chain[2] = replace_frame_member(
        &bad_link.chain[2],
        &format!(r#""previousDigest":"{previous}""#),
        &format!(r#""previousDigest":"{}""#, "0".repeat(64)),
    );
    bad_link.terminal[2] = replace_frame_member(
        &bad_link.terminal[2],
        &format!(r#""chainDigest":"{chain_hash}""#),
        &format!(r#""chainDigest":"{}""#, digest(&bad_link.chain.concat())),
    );
    assert!(verify(&bad_link, &evidence).is_err());
    let mut missing_null_in_terminal = pending_logs.clone();
    missing_null_in_terminal.terminal[3] = replace_frame_member(
        &missing_null_in_terminal.terminal[3],
        r#","inspection":null"#,
        "",
    );
    assert!(verify(&missing_null_in_terminal, &evidence).is_err());
    let mut missing_null_in_both = published_logs.clone();
    missing_null_in_both.append("setup_reserved", &setup_fields);
    assert!(verify(&missing_null_in_both, &evidence).is_err());
}

fn legal_path(length: usize) -> String {
    let leaf = "/com.ejupilabs.kareero";
    let mut remaining = length - leaf.len();
    let mut path = String::new();
    while remaining > 0 {
        let component = if remaining == 242 {
            239
        } else {
            (remaining - 1).min(240)
        };
        assert!(component > 0);
        path.push('/');
        path.push_str(&"a".repeat(component));
        remaining -= component + 1;
    }
    path.push_str(leaf);
    path
}

#[test]
fn ordinary_publication_accepts_exact_path_handle_and_frame_limits() {
    let w = witnesses();
    let exact = legal_path(4096);
    let overflow = legal_path(4097);
    assert_eq!((exact.len(), overflow.len()), (4096, 4097));
    let exact_originals = Originals {
        path: &exact,
        ..originals(&w)
    };
    let overflow_originals = Originals {
        path: &overflow,
        ..originals(&w)
    };
    let mut publication = Publication::reserve(&exact_originals, id(1)).unwrap();
    publication.prepare(&exact_originals, &w[5], &w[6]).unwrap();
    assert!(
        Publication::verify_prepared(
            &exact_originals,
            &publication.origin,
            &publication.chain,
            &publication.terminal,
            &w[5],
            &w[6]
        )
        .is_ok()
    );
    assert!(Publication::reserve(&overflow_originals, id(1)).is_err());
    assert!(Publication::reserve(&exact_originals, Uuid::nil()).is_err());

    let maximum = ObjectWitness {
        handle: vec![255; 128],
        ..w[5].clone()
    };
    let over = ObjectWitness {
        handle: vec![255; 129],
        ..w[5].clone()
    };
    let no_handle = ObjectWitness {
        handle: vec![],
        ..w[5].clone()
    };
    let mut normal = Publication::reserve(&originals(&w), id(1)).unwrap();
    normal.prepare(&originals(&w), &maximum, &w[6]).unwrap();
    assert!(
        Publication::verify_prepared(
            &originals(&w),
            &normal.origin,
            &normal.chain,
            &normal.terminal,
            &maximum,
            &w[6]
        )
        .is_ok()
    );
    for witness in [over, no_handle] {
        let mut candidate = Publication::reserve(&originals(&w), id(1)).unwrap();
        assert!(candidate.prepare(&originals(&w), &witness, &w[6]).is_err());
    }

    // Independently size a real preparation frame. A quoted pathname byte
    // occupies two canonical JSON bytes. Holding the path at 4,096 native
    // bytes and the workspace witness at 128 bytes lets the prepare payload
    // reach the exact framing boundary without changing the path shape.
    let mut baseline = ExpectedLogs::default();
    baseline.append("birth_reserved", "");
    baseline.append("workspace_prepared", "");
    let baseline_payload =
        std::str::from_utf8(&baseline.chain[1][9..baseline.chain[1].len() - 1]).unwrap();
    let max_witness_json = serde_json::to_string(&maximum).unwrap();
    let sized = baseline_payload
        .replace(originals(&w).path, &exact)
        .replace(
            r#"{"device":1,"inode":6,"handle_type":1,"handle":[6]}"#,
            &max_witness_json,
        );
    let escaped_bytes = 8192 - sized.len();
    let exact_payload_path = exact.replacen('a', "\"", escaped_bytes);
    let overflow_payload_path = exact.replacen('a', "\"", escaped_bytes + 1);
    assert_eq!(exact_payload_path.len(), 4096);
    assert_eq!(overflow_payload_path.len(), 4096);
    let exact_payload_originals = Originals {
        path: &exact_payload_path,
        ..originals(&w)
    };
    let overflow_payload_originals = Originals {
        path: &overflow_payload_path,
        ..originals(&w)
    };
    let mut sized_publication = Publication::reserve(&exact_payload_originals, id(1)).unwrap();
    let reserved_length = sized_publication.chain.len();
    sized_publication
        .prepare(&exact_payload_originals, &maximum, &w[6])
        .unwrap();
    let prepared_frame = &sized_publication.chain[reserved_length..];
    assert_eq!(&prepared_frame[..9], b"00002000\n");
    assert_eq!(prepared_frame.len(), 8202);
    assert!(
        Publication::verify_prepared(
            &exact_payload_originals,
            &sized_publication.origin,
            &sized_publication.chain,
            &sized_publication.terminal,
            &maximum,
            &w[6]
        )
        .is_ok()
    );
    let mut overflowing_publication =
        Publication::reserve(&overflow_payload_originals, id(1)).unwrap();
    assert!(
        overflowing_publication
            .prepare(&overflow_payload_originals, &maximum, &w[6])
            .is_err()
    );

    // A JSON string has two quotes. These are exact canonical payload lengths,
    // independently framed to exercise the parser and the encoder at the limit.
    let maximum = "a".repeat(8190);
    let over = "a".repeat(8191);
    let expected = frame(&format!(r#""{maximum}""#));
    let oversized = frame(&format!(r#""{over}""#));
    assert_eq!(&expected[..9], b"00002000\n");
    assert_eq!(expected.len(), 8202);
    assert_eq!(super::records::frame(&maximum).unwrap(), expected);
    let (payload, trailing) = super::records::frame_payload(&expected).unwrap();
    assert_eq!(payload.len(), 8192);
    assert!(trailing.is_empty());
    assert_eq!(super::records::decode::<String>(payload).unwrap(), maximum);
    assert!(super::records::frame(&over).is_err());
    assert!(super::records::frame_payload(&oversized).is_err());
    assert_eq!(MAX_LOG, 49_212);
}

#[test]
fn a_cold_verified_publication_can_append_one_setup_without_changing_materials_identity() {
    let w = witnesses();
    let originals = originals(&w);
    let mut created = Publication::reserve(&originals, id(1)).unwrap();
    created.prepare(&originals, &w[5], &w[6]).unwrap();
    let binding = Publication::verify_prepared(
        &originals,
        &created.origin,
        &created.chain,
        &created.terminal,
        &w[5],
        &w[6],
    )
    .unwrap();
    let (reserved, settled) = materials_records(&binding, &w[7], &w[8], &w[9], &w[10], id(2));
    let evidence = MaterialsEvidence {
        control: &w[7],
        reserved_file: &w[8],
        settled_file: &w[9],
        store: &w[10],
        reserved: &reserved,
        settled: &settled,
    };
    created.publish(&evidence).unwrap();
    let mut cold = Publication::reconstruct(
        &originals,
        &created.origin,
        &created.chain,
        &created.terminal,
        &w[5],
        &w[6],
        &evidence,
    )
    .unwrap();
    let before = cold.verified().unwrap();
    let setup = Setup {
        operation_id: id(3),
        generation: id(4),
        binding_digest: "a".repeat(64),
    };
    cold.reserve_setup(setup.clone()).unwrap();
    let reserved = cold.verified().unwrap();
    assert_eq!(reserved.binding, before.binding);
    assert_ne!(reserved.endpoint, before.endpoint);
    assert!(cold.reserve_setup(setup).is_err());
    assert!(
        Publication::reconstruct(
            &originals,
            &cold.origin,
            &cold.chain,
            &created.terminal,
            &w[5],
            &w[6],
            &evidence
        )
        .is_err()
    );
}

#[test]
fn each_independent_prepared_read_calculates_its_origin_once() {
    let objects = witnesses();
    let owner = originals(&objects);
    let mut public = Publication::reserve(&owner, id(1)).unwrap();
    let (result, calls) = count_reservations(|| public.prepare(&owner, &objects[5], &objects[6]));
    result.unwrap();
    assert_eq!(calls, 1);
    let mut expected = ExpectedLogs::default();
    expected.append("birth_reserved", "");
    expected.append("workspace_prepared", "");
    expected.compare(&public);

    let read =
        |o: &Originals<'_>, origin: &[u8], chain: &[u8], terminal: &[u8], file: &ObjectWitness| {
            count_reservations(|| {
                Publication::verify_prepared(o, origin, chain, terminal, &objects[5], file)
            })
        };
    for _ in 0..2 {
        let (proof, calls) = read(
            &owner,
            &public.origin,
            &public.chain,
            &public.terminal,
            &objects[6],
        );
        assert_eq!(proof.unwrap(), expected.prepared_binding(&objects));
        assert_eq!(calls, 1);
    }

    let mut other_owner = originals(&objects);
    other_owner.account_uid += 1;
    let mut other_parent = originals(&objects);
    other_parent.data = &objects[7];
    let mut changed_origin = public.origin.clone();
    changed_origin.push(b' ');
    let reserved = Publication::reserve(&owner, id(1)).unwrap();
    for (o, origin, chain, terminal, file) in [
        (
            &owner,
            changed_origin.as_slice(),
            public.chain.as_slice(),
            public.terminal.as_slice(),
            &objects[6],
        ),
        (
            &other_owner,
            &public.origin,
            &public.chain,
            &public.terminal,
            &objects[6],
        ),
        (
            &other_parent,
            &public.origin,
            &public.chain,
            &public.terminal,
            &objects[6],
        ),
        (
            &owner,
            &public.origin,
            &public.chain,
            &public.terminal,
            &objects[5],
        ),
        (
            &owner,
            &public.origin,
            &reserved.chain,
            &reserved.terminal,
            &objects[6],
        ),
        (
            &owner,
            &public.origin,
            &reserved.chain,
            &public.terminal,
            &objects[6],
        ),
        (
            &owner,
            &public.origin,
            &public.chain,
            &reserved.terminal,
            &objects[6],
        ),
    ] {
        let (proof, calls) = read(o, origin, chain, terminal, file);
        assert!(proof.is_err());
        assert!(calls <= 1);
    }

    let (result, calls) = count_reservations(|| public.prepare(&owner, &objects[5], &objects[6]));
    assert!(result.is_err());
    assert_eq!(calls, 0);
    expected.compare(&public);
}
