//! A first follow which stopped leaves a log and files which no follow may
//! use. The person's set up abandons that attempt and begins the next one, and
//! the person's finish completes a list whose first company was saved. Neither
//! opens an abandoned folder for writing, and every step reads what is on disk
//! first, so a second stop leaves the same action to continue.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::{
    anchor::report_store::stopped_first_save::{Failed, probe, readable},
    company_lifecycle::CompanyRow,
    company_shelf::{follow::confirm_recorded_first, namespace_name},
};
use std::os::unix::fs::FileExt;

const JOURNAL_HEADER_BYTES: usize = 28;
const JOURNAL_SIGNATURE: [u8; 8] = [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];
// The header names the size of the database before the transaction, in pages.
const ORIGINAL_SIZE: std::ops::Range<usize> = 16..20;

/// What the followed companies page may say about a list which cannot be read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StoppedFollow {
    /// `new_entry` is set when set up adds the entry which earlier versions
    /// cannot read.
    SetUpAgain {
        new_entry: bool,
    },
    FinishFirstFollow,
    FinishSave,
    Unusable,
}

/// What the log, the registry and the files show together.
enum Found {
    /// Never used or complete: there is nothing to offer.
    Nothing,
    SetUp(SetUp),
    FinishFirst {
        registry_ready: bool,
    },
    FinishSave,
    Unusable,
}

/// The writes which a set up still needs.
enum SetUp {
    /// The first attempt stopped during its migration, before its row or after.
    Migrate { write_row: bool },
    /// The new entry is there and its row still belongs to the abandoned one.
    CompleteRow,
    /// Abandon the attempt with a new entry, then give it the row.
    Abandon,
}

/// What the files alone leave open.
enum Files {
    Found(Found),
    /// The database may hold the first company: read it.
    FirstSave {
        registry_ready: bool,
    },
    /// A complete list which could not be read: see whether its pair can be.
    ReadyPair,
}

impl OriginalCompanyWriter<'_> {
    /// What the page may offer for a list which cannot be read. `None` when
    /// there is nothing to offer. An error means that it cannot be established
    /// now. Nothing is written.
    pub(crate) fn stopped_follow(self) -> Result<Option<StoppedFollow>, Unconfirmed> {
        let Self {
            registry,
            settlement,
            owner,
        } = self;
        let current = || true;
        let guard = WritingDirectory::hold(
            &registry,
            settlement.evidence(),
            owner.writing_child,
            &current,
        )?;
        Ok(match inspect(&registry, &guard, settlement)? {
            Found::Nothing => None,
            Found::SetUp(step) => Some(StoppedFollow::SetUpAgain {
                new_entry: matches!(step, SetUp::Abandon),
            }),
            Found::FinishFirst { .. } => Some(StoppedFollow::FinishFirstFollow),
            Found::FinishSave => Some(StoppedFollow::FinishSave),
            Found::Unusable => Some(StoppedFollow::Unusable),
        })
    }

    /// The person's set up. A list which needs nothing is left alone. It ends
    /// with an empty list which a new follow may use.
    pub(crate) fn set_up_followed_companies(
        self,
        current_goal: &dyn Fn() -> bool,
    ) -> Result<(), Unconfirmed> {
        let Self {
            mut registry,
            settlement,
            owner,
        } = self;
        if registry.writable.is_none() {
            return Err(Unconfirmed);
        }
        let guard = WritingDirectory::hold(
            &registry,
            settlement.evidence(),
            owner.writing_child,
            current_goal,
        )?;
        let step = match inspect(&registry, &guard, settlement)? {
            Found::Nothing => return Ok(()),
            Found::SetUp(step) => step,
            _ => return Err(Unconfirmed),
        };
        // Set up creates and removes nothing under the writing folder.
        let names = NamespaceContinuity::observe_all(&guard.root)?;
        let unchanged = || names.current();
        match step {
            SetUp::Migrate { write_row } => {
                if write_row {
                    guard.change_registry(&registry, RegistryTransition::Migrate, &unchanged)?;
                }
                let settled = registry.chain()?.settle_migration()?;
                registry
                    .append_company(settled, &|registry| guard.current(registry) && unchanged())?;
            }
            SetUp::CompleteRow => {
                guard.change_registry(&registry, RegistryTransition::Reset, &unchanged)?;
            }
            SetUp::Abandon => {
                let again = registry.chain()?.set_up_again()?;
                registry
                    .append_company(again, &|registry| guard.current(registry) && unchanged())?;
                guard.change_registry(&registry, RegistryTransition::Reset, &unchanged)?;
            }
        }
        matches!(
            guard.attestation(&registry, settlement)?,
            ShelfAttestation::NeverUsed { .. }
        )
        .then_some(())
        .ok_or(Unconfirmed)
    }

    /// The person's finish. A saved first company gets its ready list, without
    /// following it again. A later save which stopped is undone.
    pub(crate) fn finish_followed_companies(
        self,
        current_goal: &dyn Fn() -> bool,
    ) -> Result<(), Unconfirmed> {
        let Self {
            mut registry,
            settlement,
            owner,
        } = self;
        if registry.writable.is_none() {
            return Err(Unconfirmed);
        }
        let guard = WritingDirectory::hold(
            &registry,
            settlement.evidence(),
            owner.writing_child,
            current_goal,
        )?;
        match inspect(&registry, &guard, settlement)? {
            Found::Nothing => Ok(()),
            Found::FinishSave => {
                let ready = registry.chain()?.established_pair()?;
                end_stopped_list_save(&registry, &guard, &ready)
            }
            Found::FinishFirst { registry_ready } => {
                let ready = registry.chain()?.established_pair()?;
                let pair = CompanyWritePair::open(&guard, &ready, None)?;
                if !registry_ready {
                    guard.change_registry(&registry, RegistryTransition::Ready, &|| {
                        pair.current()
                    })?;
                }
                let publication = registry.chain()?.publish_ready()?;
                registry.append_company(publication, &|registry| {
                    guard.current(registry) && pair.current()
                })?;
                (guard.attestation(&registry, settlement)?
                    == ShelfAttestation::Ready(Box::new(ready.clone())))
                .then_some(())
                .ok_or(Unconfirmed)
            }
            Found::SetUp(_) | Found::Unusable => Err(Unconfirmed),
        }
    }
}

/// An error means that the facts could not be established now.
fn inspect(
    registry: &PreparedRegistryRead<'_>,
    guard: &WritingDirectory<'_>,
    settlement: &settlement::HeldSettlement,
) -> Result<Found, Unconfirmed> {
    let Some(chain) = registry.preparation.lifecycle.as_ref() else {
        return Ok(Found::Nothing);
    };
    let (original_control_digest, settlement_digest) = settlement.company_original_digests();
    let pair = registry.pair()?;
    if !chain.names_original(
        settlement.evidence(),
        original_control_digest,
        settlement_digest,
        pair.identity()?,
        registry.preparation.prefix_digest,
    ) {
        return Err(Unconfirmed);
    }
    let current = || guard.current(registry);
    let row = pair.read_company_rows(&WhileCurrent(&current), |rows, extended| {
        chain.registry_row(rows, extended)
    })?;
    // A folder which this log does not name was copied or moved here.
    let named = chain
        .namespaces()
        .into_iter()
        .map(namespace_name)
        .collect::<Result<Vec<_>, _>>()?;
    let named: Vec<&CStr> = named.iter().map(CString::as_c_str).collect();
    let files = if no_other_company_namespace(&guard.root, &named)? {
        match inspect_files(chain, row, &guard.root) {
            Ok(files) => files,
            Err(Failed::Finding) => Files::Found(Found::Unusable),
            Err(Failed::Passing) => return Err(Unconfirmed),
        }
    } else {
        Files::Found(Found::Unusable)
    };
    let found = match files {
        Files::Found(found) => found,
        Files::FirstSave { registry_ready } => {
            if read_list(registry, guard, chain, confirm_recorded_first)? {
                Found::FinishFirst { registry_ready }
            } else {
                Found::Unusable
            }
        }
        Files::ReadyPair => {
            if read_list(registry, guard, chain, qualify_company_store)? {
                Found::Nothing
            } else {
                Found::Unusable
            }
        }
    };
    current().then_some(found).ok_or(Unconfirmed)
}

/// Whether the original pair can be read and passes `check`.
fn read_list(
    registry: &PreparedRegistryRead<'_>,
    guard: &WritingDirectory<'_>,
    chain: &Lifecycle,
    check: fn(&PreparedRows<'_>, &ReadyShelf) -> Result<(), PrivateStoreUnavailable>,
) -> Result<bool, Unconfirmed> {
    let ready = chain.established_pair()?;
    let pair = CompanyWritePair::open(guard, &ready, None)?;
    let owner_current = || guard.current(registry);
    let custody = PairWriteCustody {
        pair: &pair,
        owner_current: &owner_current,
    };
    read_prepared_pair(pair.prepared(false)?, &custody, |rows| {
        Ok(check(rows, &ready).is_ok())
    })
    .map_err(|_| Unconfirmed)
}

/// The length of a private file in `parent`, or `None` when it is not there.
/// It must be the recorded original once the log names one.
fn private_file(
    parent: &File,
    name: &CStr,
    original: Option<&ObjectWitness>,
) -> Result<Option<(File, u64)>, Failed> {
    let Some(file) = probe(parent, name)? else {
        return Ok(None);
    };
    match original {
        Some(original) => {
            original.rejoin(&file, false)?;
        }
        None => {
            ObjectWitness::original(&file, false)?;
        }
    }
    let length = file.metadata()?.len();
    Ok(Some((file, length)))
}

fn inspect_files(chain: &Lifecycle, row: CompanyRow, root: &File) -> Result<Files, Failed> {
    let found = |found| Ok(Files::Found(found));
    let abandon = || {
        found(if chain.has_room_for_another_attempt() {
            Found::SetUp(SetUp::Abandon)
        } else {
            Found::Unusable
        })
    };
    let stage = chain.stage();
    let name = namespace_name(chain.namespaces().pop().ok_or(Failed::Finding)?)?;
    let directory = probe(root, &name)?;
    match stage {
        1 => {
            return match (directory, row) {
                (None, CompanyRow::Missing) => {
                    found(Found::SetUp(SetUp::Migrate { write_row: true }))
                }
                (None, CompanyRow::NeverUsed) => {
                    found(Found::SetUp(SetUp::Migrate { write_row: false }))
                }
                _ => found(Found::Unusable),
            };
        }
        2 => {
            return match (directory, row) {
                (None, CompanyRow::NeverUsed) => found(Found::Nothing),
                (None, CompanyRow::Abandoned) if chain.set_up_last() => {
                    found(Found::SetUp(SetUp::CompleteRow))
                }
                _ => found(Found::Unusable),
            };
        }
        _ => (),
    }
    let admitted = match stage {
        3 => matches!(row, CompanyRow::NeverUsed | CompanyRow::Provisioning),
        4 | 5 => row == CompanyRow::Provisioning,
        6 => matches!(row, CompanyRow::Provisioning | CompanyRow::Ready),
        _ => row == CompanyRow::Ready,
    };
    if !admitted {
        return found(Found::Unusable);
    }
    let [recorded_directory, recorded_main, recorded_journal] = chain.recorded_objects();
    let Some(directory) = directory else {
        // Only before the folder is recorded may it be missing.
        return if stage == 3 {
            abandon()
        } else {
            found(Found::Unusable)
        };
    };
    match recorded_directory {
        Some(original) => {
            original.rejoin(&directory, true)?;
        }
        None => {
            ObjectWitness::original(&directory, true)?;
        }
    }
    for entry in std::fs::read_dir(descriptor_path(&directory))? {
        let entry = entry?.file_name();
        let expected = [MAIN, COMPANY_JOURNAL]
            .iter()
            .any(|name| name.to_bytes() == entry.as_encoded_bytes());
        if !expected || stage == 3 {
            return found(Found::Unusable);
        }
    }
    if stage == 3 {
        return abandon();
    }
    let main = private_file(&directory, MAIN, recorded_main)?;
    let journal = private_file(&directory, COMPANY_JOURNAL, recorded_journal)?;
    if stage < 6 {
        let empty = [&main, &journal]
            .iter()
            .all(|file| file.as_ref().is_none_or(|(_, length)| *length == 0));
        return if empty && (stage == 4 || main.is_some()) {
            abandon()
        } else {
            found(Found::Unusable)
        };
    }
    let (Some((_, main_bytes)), Some((_, journal_bytes))) = (main, journal) else {
        return found(Found::Unusable);
    };
    let mut header = [0; JOURNAL_HEADER_BYTES];
    let read = usize::try_from(journal_bytes)
        .unwrap_or(usize::MAX)
        .min(JOURNAL_HEADER_BYTES);
    readable(&directory, COMPANY_JOURNAL)?.read_exact_at(&mut header[..read], 0)?;
    let active = header != [0; JOURNAL_HEADER_BYTES];
    // SQLite writes the signature when it syncs the journal; before that the
    // first bytes are zero. A commit clears the header.
    let signed = header.starts_with(&JOURNAL_SIGNATURE);
    let no_original_pages = header[ORIGINAL_SIZE] == [0; 4];
    let first_transaction = read == JOURNAL_HEADER_BYTES
        && (signed || header[..JOURNAL_SIGNATURE.len()] == [0; 8])
        && no_original_pages;
    let registry_ready = row == CompanyRow::Ready;
    Ok(if stage == 6 {
        match (active, main_bytes) {
            (false, 0) if !registry_ready => return abandon(),
            (true, _) if !registry_ready && first_transaction => return abandon(),
            (false, 1..) => Files::FirstSave { registry_ready },
            _ => Files::Found(Found::Unusable),
        }
    } else {
        match (active, main_bytes) {
            (_, 0) => Files::Found(Found::Unusable),
            (true, _) if read == JOURNAL_HEADER_BYTES && !no_original_pages => {
                Files::Found(Found::FinishSave)
            }
            (true, _) => Files::Found(Found::Unusable),
            (false, _) => Files::ReadyPair,
        }
    })
}
