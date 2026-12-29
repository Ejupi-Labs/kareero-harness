//! A person-operated assessment with one volatile review per current native child.
use super::super::super::public_opening_request::Personal;
use super::super::{
    entry::{AssessmentAccess, PinnedAssessmentSource},
    positive_age,
};
use super::*;
use crate::{
    profile_facts::ProfileFact,
    saved_goal_entries::{
        ApplicantPurpose, Entries, FeatureReadFailure, HeldSavedGoal, SavedGoalFeature,
    },
};
use std::{
    cell::Cell,
    collections::{BTreeSet, HashMap},
    fs::File,
    os::unix::fs::MetadataExt,
    sync::{Arc, Mutex, OnceLock},
};
use tauri::{Manager, WebviewWindow, ipc::Response};

const REVIEW_KIND: &str = "personal-verified-opening-review";
const HISTORY_KIND: &str = "personal-verified-opening-history";

#[derive(Clone, Copy, Eq, PartialEq, Serialize)]
struct Owner {
    window: Uuid,
    child: Uuid,
    parent: Uuid,
    applicant: Uuid,
    enrollment: Uuid,
    selection: Uuid,
    goal: Uuid,
    profile: (u64, u64),
}

impl Owner {
    fn current(held: &HeldSavedGoal<'_>) -> Result<Self> {
        held.check_current().map_err(|_| Error::ReviewUnavailable)?;
        let profile = held
            .original_profile
            .metadata()
            .map_err(|_| Error::ReviewUnavailable)?;
        Ok(Self {
            window: held.window_instance,
            child: held.child_generation,
            parent: held.parent_generation,
            applicant: held.applicant.applicant_id,
            enrollment: held.applicant.enrollment_generation,
            selection: held.applicant.selection_generation,
            goal: Uuid::parse_str(&held.goal.id).map_err(|_| Error::ReviewUnavailable)?,
            profile: (profile.dev(), profile.ino()),
        })
    }

    fn scope(self) -> personal_store::Scope {
        personal_store::Scope {
            applicant: self.applicant,
            enrollment: self.enrollment,
            goal: self.goal,
        }
    }
}

struct OfferedFacts {
    reference: String,
    facts: Vec<ProfileFact>,
    original: personal_facts::OriginalFacts,
}

struct LiveReview {
    original: AssessInput,
    criteria: MatchingPlan,
    facts: Vec<ProfileFact>,
    original_facts: Option<personal_facts::OriginalFacts>,
    source: PinnedAssessmentSource,
}

struct LiveVisit {
    owner: Owner,
    ticket: Option<Uuid>,
    offered: Option<OfferedFacts>,
    review: Option<LiveReview>,
    publishing: Option<AssessInput>,
}

impl LiveVisit {
    fn new(owner: Owner) -> Self {
        Self {
            owner,
            ticket: None,
            offered: None,
            review: None,
            publishing: None,
        }
    }

    fn begin(&mut self, fresh_facts: bool) -> Uuid {
        let ticket = Uuid::new_v4();
        self.ticket = Some(ticket);
        self.review = None;
        self.publishing = None;
        if fresh_facts {
            self.offered = None;
        }
        ticket
    }

    fn require_ticket(&self, ticket: Uuid) -> Result<()> {
        if self.ticket != Some(ticket) {
            return Err(Error::StaleRevision);
        }
        Ok(())
    }

    fn matching_review(&self, original: &AssessInput) -> Result<bool> {
        match &self.review {
            Some(review) => Ok(wire(&review.original)? == wire(original)?),
            None => Ok(false),
        }
    }
}

// One bounded live review per current child. Only the native navigation owner
// admits a visit. No ledger lock surrounds any file read or navigation call.
fn visits() -> &'static Mutex<HashMap<Uuid, LiveVisit>> {
    static VISITS: OnceLock<Mutex<HashMap<Uuid, LiveVisit>>> = OnceLock::new();
    VISITS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn retire_child(child: Uuid) {
    // Entry retirement conveys no read privilege. A poisoned ledger never
    // issues another review, but its volatile material can still be destroyed.
    let mut visits = visits()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    visits.retain(|_, visit| visit.owner.child != child);
}

fn activate(owner: Owner) -> Result<()> {
    let mut visits = visits().lock().map_err(|_| Error::ReviewUnavailable)?;
    let visit = visits
        .entry(owner.window)
        .or_insert_with(|| LiveVisit::new(owner));
    if visit.owner != owner {
        *visit = LiveVisit::new(owner);
    }
    Ok(())
}

fn visit<T>(owner: Owner, action: impl FnOnce(&mut LiveVisit) -> Result<T>) -> Result<T> {
    let mut visits = visits().lock().map_err(|_| Error::ReviewUnavailable)?;
    let current = visits
        .get_mut(&owner.window)
        .filter(|visit| visit.owner == owner)
        .ok_or(Error::StaleRevision)?;
    action(current)
}

fn valid_reference(reference: &str) -> Result<()> {
    if !valid_key(reference) {
        return Err(Error::InvalidRequest);
    }
    Ok(())
}

fn valid_original(owner: Owner, original: &AssessInput) -> Result<()> {
    validate(owner.goal, &original.review)?;
    valid_reference(&original.review_digest)
}

fn normalized_plan(
    plan: &MatchingPlan,
    confirmations: &[CompletenessConfirmation],
) -> Result<MatchingPlan> {
    if !plan.validate() || plan.semantic.is_some() || confirmations.len() > MAX_CONFIRMATIONS {
        return Err(Error::InvalidRequest);
    }
    let mut seen = BTreeSet::new();
    for confirmation in confirmations {
        let criterion = plan
            .criteria
            .iter()
            .find(|criterion| criterion.key == confirmation.criterion);
        let mut selected = BTreeSet::new();
        if !seen.insert(&confirmation.criterion)
            || !criterion.is_some_and(|criterion| {
                criterion.mode == Mode::Required
                    && matches!(
                        &criterion.rule,
                        Rule::Employer {
                            values: ValueKind::Number { .. },
                            ..
                        }
                    )
            })
            || confirmation.selected_facts.len() > MAX_CONFIRMED_FACTS
            || confirmation.selected_facts.iter().any(|reference| {
                !plan.selected_facts.contains(reference) || !selected.insert(&reference.id)
            })
        {
            return Err(Error::InvalidRequest);
        }
    }
    Ok(comparison_plan(plan, confirmations))
}

fn selected_facts(plan: &MatchingPlan, offered: &[ProfileFact]) -> Result<Vec<ProfileFact>> {
    plan.selected_facts
        .iter()
        .map(|reference| {
            offered
                .iter()
                .find(|fact| fact.id == reference.id && fact.revision == reference.revision)
                .cloned()
                .ok_or(Error::StaleEvidence)
        })
        .collect()
}

fn with_selected<T>(
    held: &HeldSavedGoal<'_>,
    criteria: &MatchingPlan,
    expected: &[ProfileFact],
    original: Option<&personal_facts::OriginalFacts>,
    action: impl FnOnce(&dyn Fn() -> Result<()>) -> Result<T>,
) -> Result<T> {
    if criteria.selected_facts.is_empty() {
        if !expected.is_empty() || original.is_some() {
            return Err(Error::StaleEvidence);
        }
        return action(&|| Ok(()));
    }
    let original = original
        .filter(|original| original.current())
        .ok_or(Error::StaleEvidence)?;
    personal_facts::with_current(held, |facts, check, _| {
        let verify = || {
            if !original.current() {
                return Err(Error::StaleEvidence);
            }
            check()
        };
        verify()?;
        if selected_facts(criteria, facts)?.as_slice() != expected {
            return Err(Error::StaleEvidence);
        }
        let outcome = action(&verify);
        verify()?;
        outcome
    })
}

enum Prepared {
    Facts {
        owner: Owner,
        ticket: Uuid,
        source: Box<PinnedAssessmentSource>,
        offered: OfferedFacts,
    },
    Review {
        owner: Owner,
        ticket: Uuid,
        review: Box<LiveReview>,
    },
    Retired {
        owner: Owner,
    },
    Assess {
        owner: Owner,
        original: AssessInput,
    },
    Check {
        owner: Owner,
        original: AssessInput,
    },
    History {
        owner: Owner,
        continuation: Option<HistoryCursor>,
    },
}

impl Prepared {
    fn ticket(&self) -> Option<(Owner, Uuid, bool)> {
        match self {
            Self::Facts { owner, ticket, .. } => Some((*owner, *ticket, true)),
            Self::Review { owner, ticket, .. } => Some((*owner, *ticket, false)),
            _ => None,
        }
    }

    fn owner(&self) -> Owner {
        match self {
            Self::Facts { owner, .. }
            | Self::Review { owner, .. }
            | Self::Retired { owner }
            | Self::Assess { owner, .. }
            | Self::Check { owner, .. }
            | Self::History { owner, .. } => *owner,
        }
    }
}

fn prepare(held: &HeldSavedGoal<'_>, request: Personal) -> Result<Prepared> {
    let owner = Owner::current(held)?;
    activate(owner)?;
    match request {
        Personal::Facts { reference } => {
            valid_reference(&reference)?;
            let ticket = visit(owner, |visit| Ok(visit.begin(true)))?;
            let source = PinnedAssessmentSource::pin(held, reference, campaign::now())?;
            let offered = personal_facts::with_current(held, |facts, check, original| {
                check()?;
                if wire(&facts)?.len() > MAX_RECEIPT_BYTES as usize {
                    return Err(Error::ReviewUnavailable);
                }
                Ok(OfferedFacts {
                    reference: source.reference().to_owned(),
                    facts: facts.to_vec(),
                    original: original.clone(),
                })
            })?;
            Ok(Prepared::Facts {
                owner,
                ticket,
                source: Box::new(source),
                offered,
            })
        }
        Personal::Review {
            reference,
            criteria,
            completeness,
        } => {
            valid_reference(&reference)?;
            let ticket = visit(owner, |visit| Ok(visit.begin(false)))?;
            let criteria = normalized_plan(&criteria, &completeness)?;
            let (facts, original_facts) = visit(owner, |visit| {
                visit.require_ticket(ticket)?;
                if criteria.selected_facts.is_empty() {
                    return Ok((Vec::new(), None));
                }
                let offered = visit
                    .offered
                    .as_ref()
                    .filter(|offered| offered.reference == reference && offered.original.current())
                    .ok_or(Error::StaleEvidence)?;
                Ok((
                    selected_facts(&criteria, &offered.facts)?,
                    Some(offered.original.clone()),
                ))
            })?;
            let source = PinnedAssessmentSource::pin(held, reference.clone(), campaign::now())?;
            let review = ReviewInput {
                version: 1,
                operation_id: Uuid::new_v4(),
                context_id: Uuid::new_v4(),
                context_revision: 1,
                reference,
                completeness,
            };
            validate(owner.goal, &review)?;
            let review_digest = proof_key(&(
                REVIEW_KIND,
                owner,
                held.goal,
                source.workspace,
                &source.observation,
                &criteria,
                &facts,
                &review,
            ))?;
            Ok(Prepared::Review {
                owner,
                ticket,
                review: Box::new(LiveReview {
                    original: AssessInput {
                        review,
                        review_digest,
                    },
                    criteria,
                    facts,
                    original_facts,
                    source,
                }),
            })
        }
        Personal::Retire { original } => {
            valid_original(owner, &original)?;
            visit(owner, |visit| {
                let in_flight = match &visit.publishing {
                    Some(pending) => wire(pending)? == wire(&original)?,
                    None => false,
                };
                if in_flight || visit.matching_review(&original)? {
                    visit.review = None;
                    visit.publishing = None;
                    visit.ticket = None;
                }
                Ok(())
            })?;
            Ok(Prepared::Retired { owner })
        }
        Personal::Assess { original } => {
            valid_original(owner, &original)?;
            Ok(Prepared::Assess { owner, original })
        }
        Personal::Check { original } => {
            valid_original(owner, &original)?;
            Ok(Prepared::Check { owner, original })
        }
        Personal::History { continuation } => Ok(Prepared::History {
            owner,
            continuation,
        }),
    }
}

#[derive(Serialize)]
struct PreparedReview {
    receipt: ReviewReceipt,
    facts: Vec<ProfileFact>,
}

fn release(held: &HeldSavedGoal<'_>, prepared: Prepared, attempted: &Cell<bool>) -> Result<String> {
    let owner = prepared.owner();
    if Owner::current(held)? != owner {
        return Err(Error::StaleRevision);
    }
    visit(owner, |_| Ok(()))?;
    match prepared {
        Prepared::Facts {
            ticket,
            source,
            offered,
            ..
        } => source
            .with_current(
                AssessmentAccess::Visit(held),
                campaign::now(),
                |check_source| {
                    personal_facts::with_current(held, |facts, check_facts, _| {
                        if facts != offered.facts.as_slice() || !offered.original.current() {
                            return Err(Error::StaleEvidence);
                        }
                        let response = wire(&offered.facts)?;
                        check_source().map_err(|_| Error::ReviewUnavailable)?;
                        check_facts()?;
                        held.check_current().map_err(|_| Error::ReviewUnavailable)?;
                        visit(owner, |visit| {
                            visit.require_ticket(ticket)?;
                            if !source.current() || !offered.original.current() {
                                return Err(Error::StaleEvidence);
                            }
                            visit.offered = Some(offered);
                            Ok(())
                        })?;
                        Ok(response)
                    })
                },
            )
            .map_err(|_| Error::ReviewUnavailable)?,
        Prepared::Review { ticket, review, .. } => {
            let response = wire(&PreparedReview {
                receipt: ReviewReceipt {
                    review: review.original.review.clone(),
                    review_digest: review.original.review_digest.clone(),
                    criteria: review.criteria.clone(),
                    observation: review.source.observation.clone(),
                },
                facts: review.facts.clone(),
            })?;
            review
                .source
                .with_current(
                    AssessmentAccess::Visit(held),
                    campaign::now(),
                    |check_source| {
                        with_selected(
                            held,
                            &review.criteria,
                            &review.facts,
                            review.original_facts.as_ref(),
                            |check_facts| {
                                check_source().map_err(|_| Error::ReviewUnavailable)?;
                                check_facts()?;
                                held.check_current().map_err(|_| Error::ReviewUnavailable)?;
                                if !positive_age(
                                    campaign::now(),
                                    review.source.observation.observed_at,
                                ) {
                                    return Err(Error::StaleEvidence);
                                }
                                Ok(())
                            },
                        )
                    },
                )
                .map_err(|_| Error::ReviewUnavailable)??;
            visit(owner, |visit| {
                visit.require_ticket(ticket)?;
                if !review.source.current()
                    || review
                        .original_facts
                        .as_ref()
                        .is_some_and(|original| !original.current())
                {
                    return Err(Error::StaleEvidence);
                }
                visit.review = Some(*review);
                Ok(())
            })?;
            Ok(response)
        }
        Prepared::Retired { .. } => Ok("null".into()),
        Prepared::Assess { original, .. } => wire(&assess(held, owner, original, attempted)?)
            .map_err(|error| {
                if attempted.get() {
                    Error::WriteOutcomeUnknown
                } else {
                    error
                }
            }),
        Prepared::Check { original, .. } => wire(&check(held, owner, &original)?),
        Prepared::History { continuation, .. } => {
            wire(&history(held, owner, continuation.as_ref())?)
        }
    }
}

fn current_root(root: &File) -> Result<personal_store::RootNumbers> {
    let metadata = root.metadata().map_err(|_| Error::StoreUnavailable)?;
    Ok(personal_store::root_numbers(&metadata))
}

fn workspace_digest(owner: Owner, (device, inode): personal_store::RootNumbers) -> Result<String> {
    digest(&(
        DECISION,
        "personal-writing-root",
        owner.applicant,
        owner.enrollment,
        device,
        inode,
    ))
}

fn evaluate(
    goal: Uuid,
    original: &AssessInput,
    criteria: &MatchingPlan,
    observation: &OfficialObservation,
    facts: &[ProfileFact],
) -> Result<Decision<LocalAssessmentBinding>> {
    let id = original.review.operation_id;
    matching::evaluate(
        id,
        LocalAssessmentBinding {
            goal_id: goal,
            context_id: original.review.context_id,
            context_revision: original.review.context_revision,
            operation_id: id,
            verification_id: observation.verification_id,
        },
        criteria,
        Some(observation),
        facts,
        &[],
    )
    .map_err(|_| Error::ReviewUnavailable)
}

/// `recorded` names the writing folder as the receipt's own file recorded it.
/// The caller has matched it with the held folder.
fn validate_receipt(
    receipt: &Receipt,
    owner: Owner,
    recorded: personal_store::RootNumbers,
) -> Result<()> {
    let row = &receipt.decision;
    let personal = row.personal.as_ref().ok_or(Error::StoreUnavailable)?;
    let criteria = &row.assessment.plan;
    valid_original(owner, &row.request).map_err(|_| Error::StoreUnavailable)?;
    if row.kind != DECISION
        || row.workspace_digest != workspace_digest(owner, recorded)?
        || row.goal_id != owner.goal
        || row.actor != Actor::Person
        || digest(row)? != receipt.digest
        || !row.observation.validate()
        || !positive_age(personal.assessed_at, row.observation.observed_at)
        || normalized_plan(criteria, &row.request.review.completeness)? != *criteria
        || selected_facts(criteria, &personal.facts)? != personal.facts
        || evaluate(
            owner.goal,
            &row.request,
            criteria,
            &row.observation,
            &personal.facts,
        )? != row.assessment
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(())
}

fn check(
    held: &HeldSavedGoal<'_>,
    owner: Owner,
    original: &AssessInput,
) -> Result<Option<Receipt>> {
    let root = held
        .assessment_root()
        .map_err(|_| Error::ReviewUnavailable)?;
    personal_store::check(
        root,
        owner.scope(),
        original,
        || held.check_current().map_err(|_| Error::ReviewUnavailable),
        |receipt, recorded| validate_receipt(receipt, owner, recorded),
    )
}

fn assess(
    held: &HeldSavedGoal<'_>,
    owner: Owner,
    original: AssessInput,
    attempted: &Cell<bool>,
) -> Result<Receipt> {
    // An exact historical replay requires current read authority, never a new review.
    if let Some(receipt) = check(held, owner, &original)? {
        return Ok(receipt);
    }
    let published = Cell::new(false);
    #[cfg(feature = "protected-employer-discovery")]
    let outcome = held
        .with_assessment_publication(|grant| {
            Ok(publish_review(
                held, owner, original, attempted, &published, grant,
            ))
        })
        .unwrap_or(Err(Error::ReviewUnavailable));
    #[cfg(not(feature = "protected-employer-discovery"))]
    let outcome = publish_review(held, owner, original, attempted, &published);
    if published.get() && outcome.is_err() {
        return Err(Error::WriteOutcomeUnknown);
    }
    outcome
}

fn publish_review(
    held: &HeldSavedGoal<'_>,
    owner: Owner,
    original: AssessInput,
    attempted: &Cell<bool>,
    published: &Cell<bool>,
    #[cfg(feature = "protected-employer-discovery")]
    grant: &crate::saved_goal_entries::HeldAssessmentPublication<'_>,
) -> Result<Receipt> {
    let root = held
        .assessment_root()
        .map_err(|_| Error::ReviewUnavailable)?;
    let workspace = workspace_digest(owner, current_root(root)?)?;
    #[cfg(feature = "protected-employer-discovery")]
    let access = {
        // Another process may have won between the passive check and this
        // lock. Its exact original takes precedence over all fresh evidence.
        if let Some(receipt) = personal_store::check_held(
            root,
            grant,
            owner.scope(),
            &original,
            || held.check_current().map_err(|_| Error::ReviewUnavailable),
            |receipt, recorded| validate_receipt(receipt, owner, recorded),
        )? {
            return Ok(receipt);
        }
        AssessmentAccess::Publication(held, grant)
    };
    #[cfg(not(feature = "protected-employer-discovery"))]
    let access = AssessmentAccess::Visit(held);
    let (ticket, review) = visit(owner, |visit| {
        if !visit.matching_review(&original)? {
            return Err(Error::StaleRevision);
        }
        let ticket = visit.ticket.ok_or(Error::StaleRevision)?;
        let review = visit.review.take().ok_or(Error::StaleRevision)?;
        visit.publishing = Some(original.clone());
        Ok((ticket, review))
    })?;
    let result = review
        .source
        .with_current(access, campaign::now(), |check_source| {
            with_selected(
                held,
                &review.criteria,
                &review.facts,
                review.original_facts.as_ref(),
                |check_facts| {
                    let at = campaign::now();
                    let observation = &review.source.observation;
                    let current = || {
                        held.check_current().map_err(|_| Error::ReviewUnavailable)?;
                        check_facts()?;
                        visit(owner, |visit| visit.require_ticket(ticket))?;
                        if !positive_age(campaign::now(), observation.observed_at) {
                            return Err(Error::StaleEvidence);
                        }
                        check_source().map_err(|_| Error::ReviewUnavailable)
                    };
                    current()?;
                    if !positive_age(at, observation.observed_at) {
                        return Err(Error::StaleEvidence);
                    }
                    let assessment = Assessment {
                        kind: DECISION.into(),
                        workspace_digest: workspace.clone(),
                        goal_id: owner.goal,
                        actor: Actor::Person,
                        request: original.clone(),
                        observation: observation.clone(),
                        assessment: evaluate(
                            owner.goal,
                            &original,
                            &review.criteria,
                            observation,
                            &review.facts,
                        )?,
                        personal: Some(PersonalMaterial {
                            assessed_at: at,
                            facts: review.facts.clone(),
                        }),
                    };
                    let receipt = Receipt {
                        digest: digest(&assessment)?,
                        decision: assessment,
                    };
                    if wire(&receipt)?.len() > MAX_RECEIPT_BYTES as usize {
                        return Err(Error::ReviewUnavailable);
                    }
                    attempted.set(true);
                    #[cfg(feature = "protected-employer-discovery")]
                    let result = personal_store::publish_held(
                        root,
                        grant,
                        owner.scope(),
                        receipt,
                        at,
                        current,
                        |receipt, recorded| validate_receipt(receipt, owner, recorded),
                    );
                    #[cfg(not(feature = "protected-employer-discovery"))]
                    let result = personal_store::publish(
                        root,
                        owner.scope(),
                        receipt,
                        at,
                        current,
                        |receipt, recorded| validate_receipt(receipt, owner, recorded),
                    );
                    if result.is_ok()
                        || result
                            .as_ref()
                            .is_err_and(|error| *error == Error::WriteOutcomeUnknown)
                    {
                        published.set(true);
                    }
                    result
                },
            )
        });
    // Never discard a later review that superseded this in-flight ticket.
    visit(owner, |visit| {
        if visit.ticket == Some(ticket) {
            visit.publishing = None;
            visit.ticket = None;
        }
        Ok(())
    })?;
    result.unwrap_or(Err(Error::ReviewUnavailable))
}

fn history(
    held: &HeldSavedGoal<'_>,
    owner: Owner,
    cursor: Option<&HistoryCursor>,
) -> Result<HistoryPage> {
    let root = held
        .assessment_root()
        .map_err(|_| Error::ReviewUnavailable)?;
    let workspace = workspace_digest(owner, current_root(root)?)?;
    let seal = |after| proof_key(&(HISTORY_KIND, &workspace, owner, after));
    let after = match cursor {
        Some(cursor) if valid_key(&cursor.seal) && cursor.seal == seal(cursor.after)? => {
            Some(cursor.after)
        }
        Some(_) => return Err(Error::ReviewUnavailable),
        None => None,
    };
    let page = personal_store::history(
        root,
        owner.scope(),
        after,
        || held.check_current().map_err(|_| Error::ReviewUnavailable),
        |receipt, recorded| validate_receipt(receipt, owner, recorded),
    )?;
    let rows = page
        .rows
        .into_iter()
        .map(|receipt| {
            let row = receipt.decision;
            let source = row.observation;
            HistoryRow {
                goal_id: owner.goal,
                title: source.title.clone(),
                posting: source.identity.posting_id.clone(),
                observed_at: source.observed_at,
                request: row.request,
                source: HistorySource {
                    title: source.title.clone(),
                    citation: source.into(),
                },
            }
        })
        .collect();
    let next = page
        .next
        .map(|after| seal(after).map(|seal| HistoryCursor { after, seal }))
        .transpose()?;
    Ok(HistoryPage { rows, next })
}

fn failure(error: FeatureReadFailure) -> Error {
    match error {
        FeatureReadFailure::StaleParent => Error::StaleParent,
        FeatureReadFailure::DomainUnavailable => Error::ReviewUnavailable,
    }
}

pub(crate) async fn dispatch(
    window: WebviewWindow,
    child: Uuid,
    request: Personal,
) -> Result<Response> {
    let feature = SavedGoalFeature::VerifiedOpenings;
    let purpose = match &request {
        Personal::Facts { .. } => ApplicantPurpose::OpeningFacts,
        Personal::Review { .. } => ApplicantPurpose::OpeningReview,
        #[cfg(feature = "protected-employer-discovery")]
        Personal::Retire { .. } => ApplicantPurpose::OpeningRetire,
        #[cfg(not(feature = "protected-employer-discovery"))]
        Personal::Retire { .. } => ApplicantPurpose::OpeningReview,
        Personal::Assess { .. } => ApplicantPurpose::OpeningCommit,
        Personal::Check { .. } | Personal::History { .. } => ApplicantPurpose::OpeningHistory,
    };
    let state = window
        .try_state::<Arc<Entries>>()
        .ok_or(Error::StaleParent)?;
    let entries = Arc::clone(state.inner());
    let writes = matches!(&request, Personal::Assess { .. });
    tauri::async_runtime::spawn_blocking(move || {
        let ticket = Cell::new(None);
        let attempted = Cell::new(false);
        let outcome = (|| {
            let pending = entries
                .compute_feature(&window, child, feature, purpose, |held| {
                    let prepared = prepare(held, request);
                    ticket.set(prepared.as_ref().ok().and_then(Prepared::ticket));
                    Ok(prepared)
                })
                .map_err(failure)?;
            entries
                .release_feature(&window, feature, purpose, pending, |held, prepared| {
                    Ok(prepared.and_then(|prepared| release(held, prepared, &attempted)))
                })
                .map_err(|error| {
                    if attempted.get() {
                        Error::WriteOutcomeUnknown
                    } else {
                        failure(error)
                    }
                })?
        })();
        if outcome.is_err() {
            // A failed outer release must never leave usable authority, and may
            // not tear down a later review that has already superseded this one.
            if let Some((owner, ticket, facts)) = ticket.get() {
                let _ = visit(owner, |visit| {
                    if visit.ticket == Some(ticket) {
                        visit.ticket = None;
                        visit.review = None;
                        if facts {
                            visit.offered = None;
                        }
                    }
                    Ok(())
                });
            }
        }
        outcome.map(Response::new)
    })
    .await
    .map_err(|_| {
        if writes {
            Error::WriteOutcomeUnknown
        } else {
            Error::ReviewUnavailable
        }
    })?
}

#[cfg(test)]
mod tests {
    use super::*;
    use matching::{
        ClausePattern, Coverage, Criterion, EmployerClause, FactRef, Force, UnknownEvidence,
    };

    fn plan() -> MatchingPlan {
        let clause = ClausePattern::Capture {
            prefix: "Required experience: ".into(),
            suffix: ".".into(),
        };
        MatchingPlan {
            criteria: vec![Criterion {
                key: "experience".into(),
                label: "Experience".into(),
                mode: Mode::Required,
                rule: Rule::Employer {
                    clauses: vec![EmployerClause {
                        force: Force::Required,
                        phrase: clause.clone(),
                    }],
                    fact_phrases: vec![clause],
                    fact_exhaustive: true,
                    values: ValueKind::Number {
                        unit: "years".into(),
                        range_separator: None,
                    },
                },
            }],
            selected_facts: (0..2)
                .map(|_| FactRef {
                    id: Uuid::new_v4().to_string(),
                    revision: Uuid::new_v4().to_string(),
                })
                .collect(),
            unknown_evidence: UnknownEvidence::Ask,
            coverage: Coverage {
                headings: vec![],
                obligation_markers: vec!["Required".into()],
                context_sentences: vec![],
                no_requirements_sentences: vec![],
            },
            semantic: None,
        }
    }

    fn exhaustive(plan: &MatchingPlan) -> bool {
        matches!(
            &plan.criteria[0].rule,
            Rule::Employer {
                fact_exhaustive: true,
                ..
            }
        )
    }

    #[test]
    fn only_a_complete_exact_person_confirmation_can_enable_numeric_exhaustiveness() {
        let plan = plan();
        let mut confirmation = CompletenessConfirmation {
            criterion: "experience".into(),
            selected_facts: plan.selected_facts[..1].to_vec(),
        };
        assert!(!exhaustive(&normalized_plan(&plan, &[]).unwrap()));
        assert!(!exhaustive(
            &normalized_plan(&plan, &[confirmation.clone()]).unwrap()
        ));
        confirmation.selected_facts = plan.selected_facts.clone();
        assert!(exhaustive(
            &normalized_plan(&plan, &[confirmation.clone()]).unwrap()
        ));
        assert_eq!(
            normalized_plan(&plan, &[confirmation.clone(), confirmation.clone()]),
            Err(Error::InvalidRequest)
        );
        confirmation.criterion = "another_criterion".into();
        assert_eq!(
            normalized_plan(&plan, &[confirmation.clone()]),
            Err(Error::InvalidRequest)
        );
        confirmation.criterion = "experience".into();
        confirmation.selected_facts[0].revision = Uuid::new_v4().to_string();
        assert_eq!(
            normalized_plan(&plan, &[confirmation]),
            Err(Error::InvalidRequest)
        );
    }

    #[test]
    fn a_superseded_ticket_cannot_restore_an_earlier_review() {
        let owner = Owner {
            window: Uuid::new_v4(),
            child: Uuid::new_v4(),
            parent: Uuid::new_v4(),
            applicant: Uuid::new_v4(),
            enrollment: Uuid::new_v4(),
            selection: Uuid::new_v4(),
            goal: Uuid::new_v4(),
            profile: (1, 2),
        };
        activate(owner).unwrap();
        let first = visit(owner, |visit| Ok(visit.begin(false))).unwrap();
        let successor = visit(owner, |visit| Ok(visit.begin(false))).unwrap();
        assert_eq!(
            visit(owner, |visit| visit.require_ticket(first)),
            Err(Error::StaleRevision)
        );
        assert_eq!(
            visit(owner, |visit| visit.require_ticket(successor)),
            Ok(())
        );
        let next = Owner {
            child: Uuid::new_v4(),
            ..owner
        };
        activate(next).unwrap();
        retire_child(owner.child);
        assert!(visit(next, |_| Ok(())).is_ok());
        assert_eq!(visit(owner, |_| Ok(())), Err(Error::StaleRevision));
        retire_child(next.child);
        assert_eq!(visit(next, |_| Ok(())), Err(Error::StaleRevision));
    }
}

#[cfg(test)]
#[path = "personal_opening_assessment_test_support.rs"]
mod integration_support;
#[cfg(test)]
pub(crate) use integration_support::{ComputedPersonalOpening, personal_opening_fixture};
