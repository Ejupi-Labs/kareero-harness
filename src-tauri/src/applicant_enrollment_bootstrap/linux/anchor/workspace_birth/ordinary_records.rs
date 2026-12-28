//! Closed version-two value protocol for publishing an ordinary workspace.
//! File operations and live creator authority remain outside this module.
use super::records::{Originals, ZERO_DIGEST, canonical, decode, digest, frame, frame_payload};
use super::*;
use crate::campaign_materials::draft_order::original_export::verify_materials_origin;
use serde_json::Value;

const PURPOSE: &str = "saved-cv-inspection-workspace-publication";
pub(super) const MAX_LOG: usize = 6 * (8192 + 10);

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Origin {
    version: u32,
    purpose: String,
    account_uid: u32,
    operation_id: Uuid,
    config_parent: ObjectWitness,
    control_directory: ObjectWitness,
    data_parent: ObjectWitness,
    workspace_path: String,
    chain_file: ObjectWitness,
    terminal_file: ObjectWitness,
    birth_digest: String,
    preparation_name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Inspection {
    pub child: ObjectWitness,
    pub provision: ObjectWitness,
    pub ledger: ObjectWitness,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Setup {
    pub operation_id: Uuid,
    pub generation: Uuid,
    pub binding_digest: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Lifecycle {
    Prepared,
    Published,
    SetupReserved(Setup),
    SetupSettled(Setup, Inspection),
    Retired(Setup, Option<Inspection>, Uuid),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Endpoint {
    chain_length: usize,
    chain_digest: String,
    terminal_length: usize,
    terminal_digest: String,
}

pub(super) struct VerifiedPublication {
    pub binding: MaterialsWorkspace,
    pub lifecycle: Lifecycle,
    pub endpoint: Endpoint,
}

/// The supplied bytes and all independently held Materials identities must
/// agree with the prepared workspace. A bare settlement digest is insufficient.
pub(super) struct MaterialsEvidence<'a> {
    pub control: &'a ObjectWitness,
    pub reserved_file: &'a ObjectWitness,
    pub settled_file: &'a ObjectWitness,
    pub store: &'a ObjectWitness,
    pub reserved: &'a [u8],
    pub settled: &'a [u8],
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct PhaseFields<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    materials_origin_digest: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    setup_operation_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    generation: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    binding_digest: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inspection: Option<Option<&'a Inspection>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retirement_operation_id: Option<Uuid>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Chain<'a> {
    version: u32,
    purpose: &'static str,
    ordinal: u32,
    previous_digest: String,
    account_uid: u32,
    operation_id: Uuid,
    config_parent: &'a ObjectWitness,
    control_directory: &'a ObjectWitness,
    data_parent: &'a ObjectWitness,
    workspace_path: &'a str,
    phase: &'a str,
    workspace: Option<&'a ObjectWitness>,
    preparation_name: &'a str,
    #[serde(flatten)]
    fields: &'a PhaseFields<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Terminal<'a> {
    version: u32,
    purpose: &'static str,
    ordinal: u32,
    previous_digest: String,
    operation_id: Uuid,
    birth_digest: &'a str,
    chain_length: usize,
    chain_digest: String,
    phase: &'a str,
    workspace: Option<&'a ObjectWitness>,
    origin_file: Option<&'a ObjectWitness>,
    preparation_name: &'a str,
    #[serde(flatten)]
    fields: &'a PhaseFields<'a>,
}

#[derive(Clone)]
pub(super) struct Publication {
    pub origin: Vec<u8>,
    pub chain: Vec<u8>,
    pub terminal: Vec<u8>,
    original: Origin,
    ordinal: u32,
    chain_head: String,
    terminal_head: String,
    binding: Option<MaterialsWorkspace>,
    lifecycle: Option<Lifecycle>,
    materials_digest: Option<String>,
    materials_objects: Option<[ObjectWitness; 4]>,
}

fn valid_id(id: Uuid) -> bool {
    id.get_version_num() == 4 && id.get_variant() == uuid::Variant::RFC4122
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn distinct_witnesses(witnesses: &[&ObjectWitness]) -> bool {
    witnesses.iter().enumerate().all(|(index, witness)| {
        (1..=128).contains(&witness.handle.len())
            && witnesses[..index]
                .iter()
                .all(|other| other.device != witness.device || other.inode != witness.inode)
    })
}

fn valid_path(path: &str) -> bool {
    path.len() <= 4096
        && !path.contains('\0')
        && path.starts_with('/')
        && path[1..]
            .split('/')
            .all(|part| !matches!(part, "" | "." | ".."))
        && path.rsplit('/').next() == Some("com.ejupilabs.kareero")
}

impl Publication {
    pub fn preparation_name(&self) -> &str {
        &self.original.preparation_name
    }

    pub fn recorded_preparation_name(bytes: &[u8]) -> Result<String, Unconfirmed> {
        let origin: Origin = decode(bytes)?;
        if !valid_id(origin.operation_id)
            || origin.version != 2
            || origin.purpose != PURPOSE
            || origin.preparation_name != format!(".kareero-cv-{}.pending", origin.operation_id)
        {
            return Err(Unconfirmed);
        }
        Ok(origin.preparation_name)
    }

    pub fn reserve(originals: &Originals<'_>, operation_id: Uuid) -> Result<Self, Unconfirmed> {
        #[cfg(test)]
        RESERVATIONS.with(|count| {
            if let Some(value) = count.get() {
                count.set(Some(value + 1));
            }
        });
        if !valid_id(operation_id)
            || originals.account_uid == 0
            || !valid_path(originals.path)
            || !distinct_witnesses(&[
                originals.config,
                originals.control,
                originals.data,
                originals.chain,
                originals.terminal,
            ])
        {
            return Err(Unconfirmed);
        }
        let original = Origin {
            version: 2,
            purpose: PURPOSE.into(),
            account_uid: originals.account_uid,
            operation_id,
            config_parent: originals.config.clone(),
            control_directory: originals.control.clone(),
            data_parent: originals.data.clone(),
            workspace_path: originals.path.into(),
            chain_file: originals.chain.clone(),
            terminal_file: originals.terminal.clone(),
            birth_digest: String::new(),
            preparation_name: format!(".kareero-cv-{operation_id}.pending"),
        };
        let mut publication = Self {
            origin: Vec::new(),
            chain: Vec::new(),
            terminal: Vec::new(),
            original,
            ordinal: 0,
            chain_head: ZERO_DIGEST.into(),
            terminal_head: ZERO_DIGEST.into(),
            binding: None,
            lifecycle: None,
            materials_digest: None,
            materials_objects: None,
        };
        publication.append("birth_reserved", None, None, &PhaseFields::default())?;
        publication.origin = canonical(&publication.original)?;
        Ok(publication)
    }

    fn append(
        &mut self,
        phase: &str,
        workspace: Option<&ObjectWitness>,
        origin_file: Option<&ObjectWitness>,
        fields: &PhaseFields<'_>,
    ) -> Result<(), Unconfirmed> {
        if self.ordinal >= 6 {
            return Err(Unconfirmed);
        }
        let original = &self.original;
        let chain_frame = frame(&Chain {
            version: 2,
            purpose: PURPOSE,
            ordinal: self.ordinal,
            previous_digest: self.chain_head.clone(),
            account_uid: original.account_uid,
            operation_id: original.operation_id,
            config_parent: &original.config_parent,
            control_directory: &original.control_directory,
            data_parent: &original.data_parent,
            workspace_path: &original.workspace_path,
            phase,
            workspace,
            preparation_name: &original.preparation_name,
            fields,
        })?;
        let chain = [self.chain.as_slice(), &chain_frame].concat();
        let birth = if self.ordinal == 0 {
            digest(&chain_frame)
        } else {
            original.birth_digest.clone()
        };
        let terminal_frame = frame(&Terminal {
            version: 2,
            purpose: PURPOSE,
            ordinal: self.ordinal,
            previous_digest: self.terminal_head.clone(),
            operation_id: original.operation_id,
            birth_digest: &birth,
            chain_length: chain.len(),
            chain_digest: digest(&chain),
            phase,
            workspace,
            origin_file,
            preparation_name: &original.preparation_name,
            fields,
        })?;
        if chain.len() > MAX_LOG || self.terminal.len() + terminal_frame.len() > MAX_LOG {
            return Err(Unconfirmed);
        }
        self.original.birth_digest = birth;
        self.chain = chain;
        self.terminal.extend(&terminal_frame);
        self.chain_head = digest(&chain_frame);
        self.terminal_head = digest(&terminal_frame);
        self.ordinal += 1;
        Ok(())
    }

    pub fn prepare(
        &mut self,
        originals: &Originals<'_>,
        workspace: &ObjectWitness,
        origin: &ObjectWitness,
    ) -> Result<(), Unconfirmed> {
        if self.ordinal != 1
            || self.origin != Self::reserve(originals, self.original.operation_id)?.origin
        {
            return Err(Unconfirmed);
        }
        self.append_prepared(originals, workspace, origin)
    }

    fn append_prepared(
        &mut self,
        originals: &Originals<'_>,
        workspace: &ObjectWitness,
        origin: &ObjectWitness,
    ) -> Result<(), Unconfirmed> {
        if self.ordinal != 1
            || !distinct_witnesses(&[
                originals.config,
                originals.control,
                originals.data,
                originals.chain,
                originals.terminal,
                workspace,
                origin,
            ])
        {
            return Err(Unconfirmed);
        }
        self.append(
            "workspace_prepared",
            Some(workspace),
            Some(origin),
            &PhaseFields::default(),
        )?;
        self.binding = Some(MaterialsWorkspace {
            account_uid: originals.account_uid,
            operation_id: self.original.operation_id,
            scope: self.original.operation_id,
            config_parent: originals.config.clone(),
            data_parent: originals.data.clone(),
            control: originals.control.clone(),
            chain: originals.chain.clone(),
            terminal: originals.terminal.clone(),
            workspace: workspace.clone(),
            origin: origin.clone(),
            birth_digest: self.original.birth_digest.clone(),
            chain_digest: digest(&self.chain),
            terminal_digest: digest(&self.terminal),
        });
        self.lifecycle = Some(Lifecycle::Prepared);
        Ok(())
    }

    pub fn publish(&mut self, evidence: &MaterialsEvidence<'_>) -> Result<(), Unconfirmed> {
        if self.lifecycle != Some(Lifecycle::Prepared) {
            return Err(Unconfirmed);
        }
        let binding = self.binding.as_ref().ok_or(Unconfirmed)?;
        if !distinct_witnesses(&[
            &binding.config_parent,
            &binding.data_parent,
            &binding.control,
            &binding.chain,
            &binding.terminal,
            &binding.origin,
            &binding.workspace,
            evidence.control,
            evidence.reserved_file,
            evidence.settled_file,
            evidence.store,
        ]) {
            return Err(Unconfirmed);
        }
        let materials_digest = verify_materials_origin(
            binding,
            evidence.control,
            evidence.reserved_file,
            evidence.settled_file,
            evidence.store,
            evidence.reserved,
            evidence.settled,
        )?;
        self.append_bound(
            "workspace_published",
            &PhaseFields {
                materials_origin_digest: Some(&materials_digest),
                ..Default::default()
            },
        )?;
        self.materials_digest = Some(materials_digest);
        self.materials_objects = Some([
            evidence.control.clone(),
            evidence.reserved_file.clone(),
            evidence.settled_file.clone(),
            evidence.store.clone(),
        ]);
        self.lifecycle = Some(Lifecycle::Published);
        Ok(())
    }

    fn append_bound(&mut self, phase: &str, fields: &PhaseFields<'_>) -> Result<(), Unconfirmed> {
        let binding = self.binding.as_ref().ok_or(Unconfirmed)?;
        let workspace = binding.workspace.clone();
        let origin = binding.origin.clone();
        self.append(phase, Some(&workspace), Some(&origin), fields)
    }

    fn append_setup(
        &mut self,
        phase: &str,
        setup: &Setup,
        inspection: Option<&Inspection>,
        retirement: Option<Uuid>,
    ) -> Result<(), Unconfirmed> {
        let material = self.materials_digest.clone().ok_or(Unconfirmed)?;
        self.append_bound(
            phase,
            &PhaseFields {
                materials_origin_digest: Some(&material),
                setup_operation_id: Some(setup.operation_id),
                generation: Some(setup.generation),
                binding_digest: Some(&setup.binding_digest),
                inspection: Some(inspection),
                retirement_operation_id: retirement,
            },
        )
    }

    pub fn reserve_setup(&mut self, setup: Setup) -> Result<(), Unconfirmed> {
        if self.lifecycle != Some(Lifecycle::Published)
            || !valid_id(setup.operation_id)
            || !valid_id(setup.generation)
            || setup.operation_id == setup.generation
            || [setup.operation_id, setup.generation].contains(&self.original.operation_id)
            || !valid_digest(&setup.binding_digest)
        {
            return Err(Unconfirmed);
        }
        self.append_setup("setup_reserved", &setup, None, None)?;
        self.lifecycle = Some(Lifecycle::SetupReserved(setup));
        Ok(())
    }

    pub fn settle_setup(&mut self, inspection: Inspection) -> Result<(), Unconfirmed> {
        let Some(Lifecycle::SetupReserved(setup)) = self.lifecycle.clone() else {
            return Err(Unconfirmed);
        };
        let binding = self.binding.as_ref().ok_or(Unconfirmed)?;
        let materials = self.materials_objects.as_ref().ok_or(Unconfirmed)?;
        if !distinct_witnesses(&[
            &binding.config_parent,
            &binding.data_parent,
            &binding.control,
            &binding.chain,
            &binding.terminal,
            &binding.origin,
            &binding.workspace,
            &materials[0],
            &materials[1],
            &materials[2],
            &materials[3],
            &inspection.child,
            &inspection.provision,
            &inspection.ledger,
        ]) {
            return Err(Unconfirmed);
        }
        self.append_setup("setup_settled", &setup, Some(&inspection), None)?;
        self.lifecycle = Some(Lifecycle::SetupSettled(setup, inspection));
        Ok(())
    }

    pub fn retire(&mut self, operation: Uuid) -> Result<(), Unconfirmed> {
        let (setup, inspection) = match self.lifecycle.clone() {
            Some(Lifecycle::SetupReserved(setup)) => (setup, None),
            Some(Lifecycle::SetupSettled(setup, inspection)) => (setup, Some(inspection)),
            _ => return Err(Unconfirmed),
        };
        if !valid_id(operation)
            || [
                self.original.operation_id,
                setup.operation_id,
                setup.generation,
            ]
            .contains(&operation)
        {
            return Err(Unconfirmed);
        }
        self.append_setup("retired", &setup, inspection.as_ref(), Some(operation))?;
        self.lifecycle = Some(Lifecycle::Retired(setup, inspection, operation));
        Ok(())
    }

    fn prepared(
        originals: &Originals<'_>,
        origin_bytes: &[u8],
        workspace: &ObjectWitness,
        origin_file: &ObjectWitness,
    ) -> Result<Self, Unconfirmed> {
        let origin: Origin = decode(origin_bytes)?;
        let mut expected = Self::reserve(originals, origin.operation_id)?;
        if expected.origin != origin_bytes {
            return Err(Unconfirmed);
        }
        // This fresh reservation already matches the supplied origin bytes.
        expected.append_prepared(originals, workspace, origin_file)?;
        Ok(expected)
    }

    pub fn verify_prepared(
        originals: &Originals<'_>,
        origin: &[u8],
        chain: &[u8],
        terminal: &[u8],
        workspace: &ObjectWitness,
        origin_file: &ObjectWitness,
    ) -> Result<MaterialsWorkspace, Unconfirmed> {
        let expected = Self::prepared(originals, origin, workspace, origin_file)?;
        if expected.chain != chain || expected.terminal != terminal {
            return Err(Unconfirmed);
        }
        expected.binding.ok_or(Unconfirmed)
    }

    pub fn verify(
        originals: &Originals<'_>,
        origin: &[u8],
        chain: &[u8],
        terminal: &[u8],
        workspace: &ObjectWitness,
        origin_file: &ObjectWitness,
        evidence: &MaterialsEvidence<'_>,
    ) -> Result<VerifiedPublication, Unconfirmed> {
        Self::reconstruct(
            originals,
            origin,
            chain,
            terminal,
            workspace,
            origin_file,
            evidence,
        )?
        .verified()
    }

    pub(super) fn reconstruct(
        originals: &Originals<'_>,
        origin: &[u8],
        chain: &[u8],
        terminal: &[u8],
        workspace: &ObjectWitness,
        origin_file: &ObjectWitness,
        evidence: &MaterialsEvidence<'_>,
    ) -> Result<Self, Unconfirmed> {
        if chain.len() > MAX_LOG || terminal.len() > MAX_LOG {
            return Err(Unconfirmed);
        }
        let mut expected = Self::prepared(originals, origin, workspace, origin_file)?;
        expected.publish(evidence)?;
        let mut remaining = chain
            .strip_prefix(expected.chain.as_slice())
            .ok_or(Unconfirmed)?;
        while !remaining.is_empty() {
            let (payload, rest) = frame_payload(remaining)?;
            // Candidate phase fields select a typed transition. The complete
            // canonical reconstructed bytes below reject every extra, missing,
            // reordered, duplicate or differently encoded member in both logs.
            let value: Value = serde_json::from_slice(payload).map_err(|_| Unconfirmed)?;
            match value.get("phase").and_then(Value::as_str) {
                Some("setup_reserved") => expected.reserve_setup(Setup {
                    operation_id: field(&value, "setupOperationId")?,
                    generation: field(&value, "generation")?,
                    binding_digest: field(&value, "bindingDigest")?,
                })?,
                Some("setup_settled") => expected.settle_setup(field(&value, "inspection")?)?,
                Some("retired") => expected.retire(field(&value, "retirementOperationId")?)?,
                _ => return Err(Unconfirmed),
            }
            remaining = rest;
        }
        if expected.chain != chain || expected.terminal != terminal {
            return Err(Unconfirmed);
        }
        Ok(expected)
    }

    pub(super) fn verified(&self) -> Result<VerifiedPublication, Unconfirmed> {
        Ok(VerifiedPublication {
            binding: self.binding.clone().ok_or(Unconfirmed)?,
            lifecycle: self.lifecycle.clone().ok_or(Unconfirmed)?,
            endpoint: Endpoint {
                chain_length: self.chain.len(),
                chain_digest: digest(&self.chain),
                terminal_length: self.terminal.len(),
                terminal_digest: digest(&self.terminal),
            },
        })
    }
}

fn field<T: serde::de::DeserializeOwned>(value: &Value, key: &str) -> Result<T, Unconfirmed> {
    let value = value.get(key).ok_or(Unconfirmed)?;
    serde_json::from_value(value.clone()).map_err(|_| Unconfirmed)
}

#[cfg(test)]
thread_local! {
    static RESERVATIONS: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(super) fn count_reservations<T>(visit: impl FnOnce() -> T) -> (T, usize) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            RESERVATIONS.with(|count| count.set(None));
        }
    }

    RESERVATIONS.with(|count| assert!(count.get().is_none()));
    let _reset = Reset;
    RESERVATIONS.with(|count| count.set(Some(0)));
    let result = visit();
    (result, RESERVATIONS.with(|count| count.get().unwrap()))
}
