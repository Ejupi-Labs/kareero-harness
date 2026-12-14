//! Test data for current applicant, saved-goal and employer evidence controls.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FixtureApplicant {
    pub(crate) id: &'static str,
    pub(crate) display_name: &'static str,
    pub(crate) account: &'static str,
    pub(crate) profile: &'static str,
    pub(crate) enrollment_generation: &'static str,
    pub(crate) selection_generation: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FixtureGoal {
    pub(crate) applicant: FixtureApplicant,
    pub(crate) id: &'static str,
    pub(crate) title: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct OrganizationEvidence {
    pub(crate) issuer: &'static str,
    pub(crate) record_id: &'static str,
    pub(crate) organization: &'static str,
    pub(crate) verification: &'static str,
    pub(crate) source_url: &'static str,
    pub(crate) observed_at: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct VerifiedFixtureEmployer {
    pub(crate) id: &'static str,
    pub(crate) display_name: &'static str,
    pub(crate) official_origin: &'static str,
    pub(crate) organization: OrganizationEvidence,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ScopedEmployerInterest {
    pub(crate) goal: FixtureGoal,
    pub(crate) employer: VerifiedFixtureEmployer,
    pub(crate) observation: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum InsufficientEmployerEvidence {
    SharedDomain {
        display_name: &'static str,
        source_url: &'static str,
    },
    PostingTenant {
        display_name: &'static str,
        authority: &'static str,
        tenant: &'static str,
        posting_id: &'static str,
    },
}

const SHARED_TEST_ACCOUNT: &str = "synthetic-local-account";
const SHARED_TEST_ORIGIN: &str = "https://alder-works.example";
const TEST_REGISTRY: &str = "https://organization-registry.example";

pub(crate) const PRIMARY_APPLICANT: FixtureApplicant = FixtureApplicant {
    id: "c5092c8a-0a0c-4565-86aa-aaa53990e601",
    display_name: "Synthetic applicant",
    account: SHARED_TEST_ACCOUNT,
    profile: "primary-applicant",
    enrollment_generation: "25301e18-2e12-4cad-814d-98ff14574d01",
    selection_generation: "5448d940-693c-4c0a-a7db-ec4e1f645701",
};

pub(crate) const OTHER_APPLICANT: FixtureApplicant = FixtureApplicant {
    id: "c5092c8a-0a0c-4565-86aa-aaa53990e602",
    display_name: "Synthetic applicant",
    account: SHARED_TEST_ACCOUNT,
    profile: "other-applicant",
    enrollment_generation: "25301e18-2e12-4cad-814d-98ff14574d02",
    selection_generation: "5448d940-693c-4c0a-a7db-ec4e1f645702",
};

pub(crate) const OPERATIONS_GOAL: FixtureGoal = FixtureGoal {
    applicant: PRIMARY_APPLICANT,
    id: "a7a74ac1-f042-4ddb-8872-dfdc2fe65a01",
    title: "Operations",
};

pub(crate) const DESIGN_GOAL: FixtureGoal = FixtureGoal {
    applicant: PRIMARY_APPLICANT,
    id: "a7a74ac1-f042-4ddb-8872-dfdc2fe65a02",
    title: "Design",
};

pub(crate) const OTHER_OPERATIONS_GOAL: FixtureGoal = FixtureGoal {
    applicant: OTHER_APPLICANT,
    id: OPERATIONS_GOAL.id,
    title: OPERATIONS_GOAL.title,
};

pub(crate) const RAIL_EMPLOYER: VerifiedFixtureEmployer = VerifiedFixtureEmployer {
    id: "60177b3f-d5fa-47e1-a650-6ccc1e64ab01",
    display_name: "Alder Works",
    official_origin: SHARED_TEST_ORIGIN,
    organization: OrganizationEvidence {
        issuer: TEST_REGISTRY,
        record_id: "fixture-organization-rail",
        organization: "Alder Rail Cooperative",
        verification: "rail-original-organization-verification",
        source_url: "https://alder-works.example/rail/organization",
        observed_at: "2026-10-05T09:00:00Z",
    },
};

pub(crate) const CARE_EMPLOYER: VerifiedFixtureEmployer = VerifiedFixtureEmployer {
    id: "60177b3f-d5fa-47e1-a650-6ccc1e64ab02",
    display_name: "Alder Works",
    official_origin: SHARED_TEST_ORIGIN,
    organization: OrganizationEvidence {
        issuer: TEST_REGISTRY,
        record_id: "fixture-organization-care",
        organization: "Alder Care Association",
        verification: "care-original-organization-verification",
        source_url: "https://alder-works.example/care/organization",
        observed_at: "2026-10-05T09:10:00Z",
    },
};

pub(crate) const SCOPED_EMPLOYER_INTERESTS: [ScopedEmployerInterest; 5] = [
    ScopedEmployerInterest {
        goal: OPERATIONS_GOAL,
        employer: RAIL_EMPLOYER,
        observation: "primary-operations-rail-observation",
    },
    ScopedEmployerInterest {
        goal: OPERATIONS_GOAL,
        employer: CARE_EMPLOYER,
        observation: "primary-operations-care-observation",
    },
    ScopedEmployerInterest {
        goal: DESIGN_GOAL,
        employer: RAIL_EMPLOYER,
        observation: "primary-design-rail-observation",
    },
    ScopedEmployerInterest {
        goal: DESIGN_GOAL,
        employer: CARE_EMPLOYER,
        observation: "primary-design-care-observation",
    },
    ScopedEmployerInterest {
        goal: OTHER_OPERATIONS_GOAL,
        employer: RAIL_EMPLOYER,
        observation: "other-applicant-operations-rail-observation",
    },
];

pub(crate) const INSUFFICIENT_EMPLOYER_EVIDENCE: [InsufficientEmployerEvidence; 2] = [
    InsufficientEmployerEvidence::SharedDomain {
        display_name: "Alder Works",
        source_url: "https://alder-works.example/careers",
    },
    InsufficientEmployerEvidence::PostingTenant {
        display_name: "Alder Works",
        authority: "greenhouse",
        tenant: "alder-works",
        posting_id: "fixture-vacancy-without-organization",
    },
];

#[test]
fn same_display_and_domain_have_independent_official_organization_proof() {
    let rail = RAIL_EMPLOYER;
    let care = CARE_EMPLOYER;
    assert_eq!(rail.display_name, care.display_name);
    assert_eq!(rail.official_origin, care.official_origin);
    assert_eq!(rail.organization.issuer, care.organization.issuer);
    assert_ne!(rail.id, care.id);
    assert_ne!(rail.organization.record_id, care.organization.record_id);
    assert_ne!(
        rail.organization.organization,
        care.organization.organization
    );
    assert_ne!(
        rail.organization.verification,
        care.organization.verification
    );
    assert_ne!(rail.organization.source_url, care.organization.source_url);
    assert_ne!(rail.organization.observed_at, care.organization.observed_at);

    for employer in [rail, care] {
        assert!(employer.official_origin.ends_with(".example"));
        assert!(employer.organization.issuer.ends_with(".example"));
        assert!(
            employer
                .organization
                .source_url
                .strip_prefix(employer.official_origin)
                .is_some_and(|path| path.starts_with('/'))
        );
    }
}

#[test]
fn one_applicant_has_two_goals_and_the_other_owns_a_separate_same_goal_interest() {
    assert_eq!(PRIMARY_APPLICANT.account, OTHER_APPLICANT.account);
    assert_eq!(PRIMARY_APPLICANT.display_name, OTHER_APPLICANT.display_name);
    assert_ne!(PRIMARY_APPLICANT.id, OTHER_APPLICANT.id);
    assert_ne!(PRIMARY_APPLICANT.profile, OTHER_APPLICANT.profile);
    assert_ne!(
        PRIMARY_APPLICANT.enrollment_generation,
        OTHER_APPLICANT.enrollment_generation
    );
    assert_ne!(
        PRIMARY_APPLICANT.selection_generation,
        OTHER_APPLICANT.selection_generation
    );
    assert_ne!(OPERATIONS_GOAL.id, DESIGN_GOAL.id);
    assert_eq!(OPERATIONS_GOAL.id, OTHER_OPERATIONS_GOAL.id);
    assert_eq!(OPERATIONS_GOAL.title, OTHER_OPERATIONS_GOAL.title);

    let for_goal = |goal| {
        SCOPED_EMPLOYER_INTERESTS
            .iter()
            .filter(move |interest| interest.goal == goal)
            .map(|interest| interest.employer.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        for_goal(OPERATIONS_GOAL),
        [RAIL_EMPLOYER.id, CARE_EMPLOYER.id]
    );
    assert_eq!(for_goal(DESIGN_GOAL), [RAIL_EMPLOYER.id, CARE_EMPLOYER.id]);
    assert_eq!(for_goal(OTHER_OPERATIONS_GOAL), [RAIL_EMPLOYER.id]);
    let references: std::collections::BTreeSet<_> = SCOPED_EMPLOYER_INTERESTS
        .iter()
        .map(|interest| interest.observation)
        .collect();
    assert_eq!(references.len(), SCOPED_EMPLOYER_INTERESTS.len());
}

#[test]
fn same_origin_and_posting_tenant_are_independent_insufficient_evidence_controls() {
    let [same_host, same_tenant] = INSUFFICIENT_EMPLOYER_EVIDENCE;
    let InsufficientEmployerEvidence::SharedDomain {
        display_name,
        source_url,
    } = same_host
    else {
        panic!("expected the shared-domain control");
    };
    assert_eq!(display_name, RAIL_EMPLOYER.display_name);
    assert_eq!(display_name, CARE_EMPLOYER.display_name);
    assert_eq!(source_url, "https://alder-works.example/careers");
    assert_ne!(source_url, RAIL_EMPLOYER.organization.source_url);
    assert_ne!(source_url, CARE_EMPLOYER.organization.source_url);

    let InsufficientEmployerEvidence::PostingTenant {
        display_name,
        authority,
        tenant,
        posting_id,
    } = same_tenant
    else {
        panic!("expected the posting-tenant control");
    };
    assert_eq!(display_name, RAIL_EMPLOYER.display_name);
    assert_eq!(authority, "greenhouse");
    assert_eq!(tenant, "alder-works");
    for employer in [RAIL_EMPLOYER, CARE_EMPLOYER] {
        assert_ne!(posting_id, employer.organization.record_id);
    }
}
