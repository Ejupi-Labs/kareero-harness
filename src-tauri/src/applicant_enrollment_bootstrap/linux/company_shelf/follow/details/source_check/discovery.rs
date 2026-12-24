//! Bounded current destination evidence from the original company shelf.
use super::{super::projection, *};
use sha2::{Digest, Sha256};

pub(crate) struct DiscoveryCompany {
    company: Uuid,
    current_page: String,
    current_board: Option<String>,
    publisher: String,
    verified: Option<VerifiedEmployerEvidence>,
    binding: [u8; 32],
}

impl DiscoveryCompany {
    pub(crate) fn company(&self) -> Uuid {
        self.company
    }

    pub(crate) fn binding(&self) -> &[u8; 32] {
        &self.binding
    }

    pub(crate) fn competes(&self, company_page: &str, board_url: &str) -> bool {
        self.current_page == company_page || self.current_board.as_deref() == Some(board_url)
    }

    pub(crate) fn confirmed_employer(
        &self,
        company_page: &str,
        board_url: &str,
        title: &str,
        publisher: &str,
        now: i64,
    ) -> Option<&VerifiedEmployerEvidence> {
        self.verified.as_ref().filter(|evidence| {
            self.publisher == publisher
                && evidence.name == publisher
                && evidence.opening() == Some((company_page, board_url, title))
                && now
                    .checked_sub(evidence.observed_at)
                    .is_some_and(|age| (0..86_400).contains(&age))
        })
    }
}

pub(crate) fn read_discovery_companies(
    rows: &PreparedRows<'_>,
    ready: &ReadyShelf,
    goal: Uuid,
) -> Result<Vec<DiscoveryCompany>> {
    let associations = projection::read_scope(rows, ready, goal)?;
    associations
        .into_iter()
        .map(|linked| {
            let (winner, _) =
                super::super::verify_winner(rows, ready, goal, linked.company, linked.id)?;
            let current = read_observation(rows, ready, goal, &linked, linked.current)?;
            let observation = current.observation();
            let status = CompanyCheckStatus::from_record(&linked.status)?;
            let verified = if observation.opening().is_some()
                && exclusion_status(status, current.id() == winner.receipt.observation)
            {
                projection::qualifying_exclusion_cue(
                    rows,
                    linked.company,
                    observation,
                    &linked.label,
                )?
                .map(|cue| VerifiedEmployerEvidence::from_current(&current, &linked.label, cue))
            } else {
                None
            };
            let mut binding = Sha256::new()
                .chain_update(b"current employer discovery association v1\0")
                .chain_update(linked.company.as_bytes())
                .chain_update(linked.id.as_bytes())
                .chain_update(winner.receipt.observation.as_bytes())
                .chain_update(current.evidence)
                .chain_update(linked.status.as_bytes());
            if let Some(evidence) = &verified {
                binding.update([1]);
                binding.update(evidence.cue.as_bytes());
            } else {
                binding.update([0]);
            }
            Ok(DiscoveryCompany {
                company: linked.company,
                current_page: observation.final_url.clone(),
                current_board: observation
                    .opening()
                    .map(|opening| opening.board_url().to_owned()),
                publisher: observation.publisher.clone(),
                verified,
                binding: binding.finalize().into(),
            })
        })
        .collect()
}
