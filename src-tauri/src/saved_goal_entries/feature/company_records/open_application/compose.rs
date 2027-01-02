//! Only versions from the held profile can appear in the explicit CV choice.
use super::*;

struct Choices {
    original: Witness,
    documents: Vec<Document>,
}

impl Choices {
    fn for_profile(profile: &Path, identity: (u64, u64)) -> Result<Self, &'static str> {
        let store = DocumentStore::new(profile);
        let original = store
            .identity()
            .map_err(|_| "unavailable")?
            .ok_or("no_documents")?;
        if original.0 != identity {
            return Err("unavailable");
        }
        let mut documents = Vec::new();
        let mut boundary = None;
        // The metadata cursor also traverses narratives and generated files.
        // An incomplete list cannot silently pick one version on the person's behalf.
        for _ in 0..10 {
            let page = store
                .list_documents(boundary.as_deref())
                .map_err(|_| "unavailable")?;
            for row in page.documents {
                let item = row.document;
                if !matches!(row.origin, ListedDocumentOrigin::Provided)
                    || item.interpretation != "document"
                    || !matches!(item.format.as_str(), "pdf" | "docx")
                {
                    continue;
                }
                let document = Document {
                    file_version_id: Uuid::parse_str(&item.file_version_id)
                        .map_err(|_| "unavailable")?,
                    filename: item.filename,
                    format: item.format,
                    content_digest: item.content_digest,
                };
                if !document.valid()
                    || documents
                        .iter()
                        .any(|d: &Document| d.file_version_id == document.file_version_id)
                {
                    return Err("unavailable");
                }
                documents.push(document);
                if documents.len() > 100 {
                    return Err("limit");
                }
            }
            boundary = page.next_before;
            if boundary.is_none() {
                break;
            }
        }
        if boundary.is_some() {
            return Err("limit");
        }
        if store.identity().map_err(|_| "unavailable")? != Some(original) {
            return Err("document_changed");
        }
        if documents.is_empty() {
            return Err("no_documents");
        }
        Ok(Self {
            original,
            documents,
        })
    }
}

impl Visit<'_> {
    /// The visit together with the review which the person sees.
    fn reviewing<'b>(&'b self, review: &'b SavedEmployerReview) -> impl VisitCheck + 'b {
        let shown = move || {
            self.detail.witness.current()
                && review
                    .require_live(self.company, self.caller, self.entry.entry, self.entry.goal)
                    .is_ok()
        };
        VisitParts {
            full: move || self.live.current() && shown(),
            between_routes: move || self.live.current_between_routes() && shown(),
        }
    }

    fn current_review(&self, review: &SavedEmployerReview) -> bool {
        self.reviewing(review).current()
    }

    pub(super) fn prepare(
        &self,
        review: Option<Arc<SavedEmployerReview>>,
    ) -> Result<Value, Unavailable> {
        let mut state = self.detail.draft.0.try_lock().map_err(|_| Unavailable)?;
        if matches!(*state, Stage::Submitted(_)) {
            return Ok(status("stale"));
        }
        *state = Stage::Idle;
        let expected = &self.detail.expected;
        if !self.detail.witness.current() {
            return Ok(status("stale"));
        }
        if matches!(
            expected.status(),
            follow::CompanyCheckStatus::Unavailable | follow::CompanyCheckStatus::WrongPublisher
        ) {
            return Ok(status("unverified"));
        }
        if expected.current().channel.is_none() {
            return Ok(status("no_channel"));
        }
        let Some(review) = review else {
            return Ok(status("unverified"));
        };
        if !self.current_review(&review) {
            return Ok(status("stale"));
        }
        let coverage = decisions::with_draft_coverage(
            self.owner,
            self.entry,
            &self.reviewing(&review),
            review.evidence(),
            |coverage, _| Ok(coverage),
        );
        let Ok(coverage) = coverage else {
            return Ok(status("policy_unavailable"));
        };
        if !coverage.clear_for_draft() {
            return Ok(status("excluded"));
        }
        let Answer::Head(head) = self.read(Read::Head {
            saved: expected.saved(),
            expected,
        })?
        else {
            return Err(Unavailable);
        };
        let identity = self.owner.profile_identity().ok_or(Unavailable)?;
        let choices = match Choices::for_profile(&self.caller.profile, identity) {
            Ok(choices) => choices,
            Err(reason) => return Ok(status(reason)),
        };
        if !self.current_review(&review) || self.owner.profile_identity() != Some(identity) {
            return Ok(status("stale"));
        }
        let request = Uuid::new_v4();
        let response =
            json!({"status":"ready","requestId":request,"head":head,"documents":choices.documents});
        *state = Stage::Offered(Box::new(Offer {
            request,
            head,
            review: Some(review),
            coverage,
            original: choices.original,
            documents: choices.documents,
        }));
        Ok(response)
    }

    pub(super) fn save(&self, intent: Intent, attempt: &Attempt) -> Result<Value, Unavailable> {
        let mut state = self.detail.draft.0.try_lock().map_err(|_| Unavailable)?;
        let Stage::Offered(review) = &*state else {
            return Ok(status("unconfirmed"));
        };
        if review.request != intent.request_id {
            return Ok(status("stale"));
        }
        let Some(document) = review
            .documents
            .iter()
            .find(|doc| doc.file_version_id == intent.file_version_id)
        else {
            return Ok(status("document_changed"));
        };
        let request = Request {
            request: review.request,
            expected_head: review.head,
            document: document.clone(),
            introduction: intent.introduction,
        };
        // One attempt per displayed review. Even an uncertain return can
        // now only be checked or abandoned by opening another saved detail.
        let Stage::Offered(offer) =
            std::mem::replace(&mut *state, Stage::Submitted(Box::new(request.clone())))
        else {
            return Err(Unavailable);
        };
        drop(state);
        attempt.submitted.set(true);
        let Some(review) = offer.review else {
            return Ok(status("stale"));
        };
        if !self.current_review(&review) {
            return Ok(status("stale"));
        }
        if self.owner.profile_identity() != Some(offer.original.0) {
            return Err(Unavailable);
        }
        let attempted = Cell::new(false);
        let effect = decisions::with_draft_coverage(
            self.owner,
            self.entry,
            self.live,
            review.evidence(),
            |coverage, policy_current| {
                if !coverage.clear_for_draft() {
                    return Ok(status("excluded"));
                }
                if coverage != offer.coverage || !self.current_review(&review) {
                    return Ok(status("stale"));
                }
                let cv = &request.document;
                let result = DocumentStore::new(&self.caller.profile).with_open_application_cv(
                    offer.original,
                    &cv.file_version_id.to_string(),
                    &cv.filename,
                    &cv.format,
                    &cv.content_digest,
                    |document_current| {
                        let held = VisitParts {
                            full: || {
                                self.live.current()
                                    && policy_current.current()
                                    && document_current()
                            },
                            between_routes: || {
                                self.live.current_between_routes()
                                    && policy_current.current_between_routes()
                                    && document_current()
                            },
                        };
                        let reviewed = self.reviewing(&review);
                        if !held.current() || !reviewed.current() {
                            return Err(Unconfirmed);
                        }
                        attempted.set(true);
                        DraftWrite {
                            root: self.root,
                            expected: &self.detail.expected,
                            employer: review.evidence(),
                            request: &request,
                            saved_at: OffsetDateTime::now_utc().unix_timestamp(),
                        }
                        .append(
                            self.owner,
                            &held,
                            &reviewed,
                            &attempt.may_have_changed,
                        )
                    },
                );
                match result {
                    Ok(Ok(Append::Saved(draft))) => Ok(saved(draft.revision, draft.saved_at)),
                    Ok(Ok(Append::Stale)) => Ok(status("stale")),
                    Ok(Ok(Append::Limit)) => Ok(status("limit")),
                    Err(_) if !attempted.get() => Ok(status("document_changed")),
                    _ => Ok(status("unconfirmed")),
                }
            },
        );
        Ok(effect.unwrap_or_else(|_| {
            status(if attempted.get() {
                "unconfirmed"
            } else {
                "policy_unavailable"
            })
        }))
    }
}
