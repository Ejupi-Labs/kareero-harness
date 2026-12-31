//! Lend the retained packet only when the original Campaign mail reader
//! requests it. No current delivery eligibility or presentation is granted.
use super::{APP, FILE, Operation, SCHEMA, decode_packet};
use crate::{
    assessment_store::PostingChoice,
    campaign::prior_application_history::OwnedPosting,
    career_document_db::try_packet_read,
    goal_agent::{
        AgentError,
        campaign_history::{
            OriginalCampaignMail, OriginalCampaignMailScope, OriginalCampaignReplies,
            ReadOriginalCampaignPacket, with_original_campaign_mail,
            with_original_campaign_replies,
        },
    },
    saved_goal_entries::{HeldSavedGoal, Unavailable},
    vacancy_store::original_history::with_saved_choice,
};
use private_sqlite::{CampaignPacketRead, PrivateStoreUnavailable, read_original_campaign_packet};
use std::{
    fs::OpenOptions,
    os::{
        fd::{AsFd, AsRawFd},
        unix::fs::OpenOptionsExt,
    },
    path::Path,
};

fn unavailable() -> AgentError {
    AgentError {
        code: "store_unavailable",
        revision: None,
        letter_version: None,
        application_id: None,
    }
}

/// Lend only the Campaign mail result. This cannot speak for other channels
/// or supply the enrollment and report owners of an ordinary History page.
pub(crate) fn with_saved_campaign_mail(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    publish: impl FnOnce(
        OriginalCampaignMail,
        &dyn Fn() -> Result<(), Unavailable>,
    ) -> Result<(), Unavailable>,
) -> Result<(), Unavailable> {
    with_saved_choice(held, posting, |choice, current| {
        let scope = OriginalCampaignMailScope {
            assessment_id: posting.assessment_id,
            binding: &posting.binding,
            version: &posting.version,
            selection: &choice.selection,
        };
        with_original_campaign_mail(
            held.profile,
            scope,
            || current().is_ok(),
            |operation, read| lend_packet(held, posting, choice, operation, read, current),
            |attempt, verify| {
                publish(attempt, &|| verify().map_err(|_| Unavailable)).map_err(|_| unavailable())
            },
        )
        .map_err(|_| Unavailable)
    })
}

/// Lend recorded responses only through the already held posting and its
/// selected vacancy. The original email, packet and reply ledger must agree.
pub(crate) fn with_saved_campaign_replies(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    publish: impl FnOnce(
        OriginalCampaignReplies,
        &dyn Fn() -> Result<(), Unavailable>,
    ) -> Result<(), Unavailable>,
) -> Result<(), Unavailable> {
    with_saved_choice(held, posting, |choice, current| {
        let scope = OriginalCampaignMailScope {
            assessment_id: posting.assessment_id,
            binding: &posting.binding,
            version: &posting.version,
            selection: &choice.selection,
        };
        with_original_campaign_replies(
            held.profile,
            scope,
            || current().is_ok(),
            |operation, read| lend_packet(held, posting, choice, operation, read, current),
            |replies, verify| {
                publish(replies, &|| verify().map_err(|_| Unavailable)).map_err(|_| unavailable())
            },
        )
        .map_err(|_| Unavailable)
    })
}

/// The caller retains the original child and supplies its independently
/// selected vacancy, posting index and evidence revision. A packet never
/// establishes that selection. Invoke only from with_original_campaign_mail.
#[cfg(test)]
pub(crate) fn with_original_campaign_packet(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    choice: &PostingChoice,
    operation: &Operation,
    read: ReadOriginalCampaignPacket<'_>,
) -> Result<(), AgentError> {
    lend_packet(held, posting, choice, operation, read, &|| {
        held.check_current()
    })
}

fn lend_packet(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    choice: &PostingChoice,
    operation: &Operation,
    read: ReadOriginalCampaignPacket<'_>,
    current: &dyn Fn() -> Result<(), Unavailable>,
) -> Result<(), AgentError> {
    let goal = posting.binding.goal_id;
    if !operation.valid()
        || held.goal.id != goal.to_string()
        || choice.selection.goal_id != held.goal.id
        || choice.source.goal_id != held.goal.id
        || choice.source.vacancy_id != choice.selection.vacancy_id
        || choice.source.posting_index != choice.selection.posting_index
    {
        return Err(unavailable());
    }
    current().map_err(|_| unavailable())?;
    let _guard = try_packet_read().map_err(|_| unavailable())?;
    // O_PATH keeps the reference alive without opening a second readable
    // file description whose close could undo the pager's POSIX lock.
    let main = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
        .open(
            Path::new("/proc/self/fd")
                .join(held.original_profile.as_raw_fd().to_string())
                .join(FILE),
        )
        .map_err(|_| unavailable())?;
    let source = CampaignPacketRead {
        profile: held.profile,
        directory: held.original_profile.as_fd(),
        main: main.as_fd(),
        operation: operation.packet_version_id,
        application_id: APP,
        schema: SCHEMA,
    };
    read_original_campaign_packet(
        source,
        |_| current().is_ok(),
        |row, live| {
            let packet = decode_packet(
                operation,
                &row.goal,
                &row.review_digest,
                "saved",
                Some(&row.record),
            )
            .map_err(|_| PrivateStoreUnavailable)?;
            if !packet.belongs_to(goal, posting.binding.campaign_id, posting.assessment_id)
                || packet.selection() != &choice.selection
                || packet.source() != &choice.source
            {
                return Err(PrivateStoreUnavailable);
            }
            live()?;
            read(&packet, &|| live().map_err(|_| unavailable()))
                .map_err(|_| PrivateStoreUnavailable)
        },
    )
    .map_err(|_| unavailable())
}

#[cfg(feature = "protected-employer-discovery")]
mod earlier;
#[cfg(feature = "protected-employer-discovery")]
pub(crate) use earlier::find_earlier_campaign_mail;
