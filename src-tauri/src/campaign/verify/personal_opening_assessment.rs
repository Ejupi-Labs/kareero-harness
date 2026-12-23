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
