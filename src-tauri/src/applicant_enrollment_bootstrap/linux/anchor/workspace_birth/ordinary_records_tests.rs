use super::ordinary_records::{
    Inspection, Lifecycle, MAX_LOG, MaterialsEvidence, Publication, Setup,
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
    let too_long = format!("/{}//com.ejupilabs.kareero", "a".repeat(4096));
    assert!(
        Publication::reserve(
            &Originals {
                path: &too_long,
                ..originals
            },
            id(1)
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
    assert!(Publication::reserve(&wrong, Uuid::nil()).is_err());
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
