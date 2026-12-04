use super::*;
use std::collections::BTreeMap;

const SUPPORT_VERSION: u8 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in super::super) struct SourceRule {
    key: String,
    reading: Reading,
    phrase: ClausePattern,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    value_aliases: BTreeMap<String, String>,
}

impl SourceRule {
    pub(super) fn validate(&self, plan: &MatchingPlan, allowed: &[String]) -> bool {
        let Some(criterion) = plan
            .criteria
            .iter()
            .find(|criterion| criterion.key == self.key)
        else {
            return false;
        };
        let Some(values) = values(criterion) else {
            return false;
        };
        allowed.contains(&self.key)
            && matches!(criterion.rule, Rule::Offer { .. }) == (self.reading == Reading::Offer)
            && self.phrase.valid(self.reading != Reading::Waived)
            && (self.reading != Reading::Waived || self.value_aliases.is_empty())
            && self.value_aliases.len() <= 8
            && self.value_aliases.iter().all(|(alias, value)| {
                clean(alias, 200) && values.parse(alias).is_none() && values.parse(value).is_some()
            })
    }

    fn recognize(&self, quote: &str, values: &ValueKind) -> Option<Clause> {
        let raw = self.phrase.capture(quote)?;
        let value = if self.reading == Reading::Waived {
            None
        } else {
            let raw = raw?;
            let normalized = self.value_aliases.get(raw).map_or(raw, String::as_str);
            Some(values.parse(normalized)?)
        };
        Some(Clause {
            reading: self.reading,
            value,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Support {
    Corroborated,
    Uncorroborated,
    Unresolved,
    Conflict,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Qualification {
    version: u8,
    pub(super) coverage_complete: bool,
    entries: BTreeMap<String, Support>,
}

impl Qualification {
    pub(super) fn support(&self, key: &str) -> Support {
        self.entries
            .get(key)
            .copied()
            .unwrap_or(Support::Uncorroborated)
    }
}

#[derive(PartialEq, Eq)]
struct Clause {
    reading: Reading,
    value: Option<Value>,
}

struct Recognized<'a> {
    key: &'a str,
    span: TextSpan,
    clause: Clause,
    native: bool,
}

fn values(criterion: &Criterion) -> Option<&ValueKind> {
    match &criterion.rule {
        Rule::Employer { values, .. } | Rule::Offer { values, .. } => Some(values),
        Rule::Metadata { .. } => None,
    }
}

fn native_clauses(criterion: &Criterion, quote: &str) -> Vec<Clause> {
    match &criterion.rule {
        Rule::Metadata { .. } => Vec::new(),
        Rule::Offer {
            phrases, values, ..
        } => phrases
            .iter()
            .filter_map(|phrase| {
                Some(Clause {
                    reading: Reading::Offer,
                    value: Some(values.parse(phrase.capture(quote)??)?),
                })
            })
            .collect(),
        Rule::Employer {
            clauses, values, ..
        } => clauses
            .iter()
            .filter_map(|clause| {
                let (reading, value) = match requirement(clause, values, quote)? {
                    Requirement::Waived => (Reading::Waived, None),
                    Requirement::Value(Force::Required, value) => (Reading::Required, Some(value)),
                    Requirement::Value(Force::Preferred, value) => {
                        (Reading::Preferred, Some(value))
                    }
                    _ => return None,
                };
                Some(Clause { reading, value })
            })
            .collect(),
    }
}

impl ReviewInput<'_> {
    fn recognized(&self) -> Vec<Recognized<'_>> {
        let mut recognized = Vec::new();
        for passage in &self.passages {
            if self.source.heading_spans.contains(&passage.span) {
                continue;
            }
            for criterion in &self.plan.criteria {
                let Some(values) = values(criterion) else {
                    continue;
                };
                let key = criterion.key.as_str();
                let native = native_clauses(criterion, passage.quote)
                    .into_iter()
                    .map(|clause| Recognized {
                        key,
                        span: passage.span,
                        clause,
                        native: true,
                    });
                recognized.extend(native);
                let supplemental = self
                    .policy
                    .source_rules
                    .iter()
                    .filter(|rule| rule.key == key)
                    .filter_map(|rule| rule.recognize(passage.quote, values))
                    .map(|clause| Recognized {
                        key,
                        span: passage.span,
                        clause,
                        native: false,
                    });
                recognized.extend(supplemental);
            }
        }
        recognized
    }

    pub(super) fn qualify(&self, proposal: &AttributedProposal) -> Qualification {
        let recognized = self.recognized();
        let entries = proposal
            .entries
            .iter()
            .map(|entry| (entry.key.clone(), self.entry_support(entry, &recognized)))
            .collect::<BTreeMap<_, _>>();
        let corroborated = proposal
            .entries
            .iter()
            .filter(|entry| entries.get(&entry.key) == Some(&Support::Corroborated))
            .collect::<Vec<_>>();
        let material_is_corroborated = proposal.entries.iter().all(|entry| {
            let material = match entry.reading {
                Reading::Required | Reading::Waived => true,
                Reading::Offer => self.plan.criteria.iter().any(|criterion| {
                    criterion.key == entry.key && criterion.mode == Mode::Required
                }),
                Reading::Preferred => false,
            };
            !material || entries.get(&entry.key) == Some(&Support::Corroborated)
        });
        let used = |span| {
            corroborated.iter().any(|entry| {
                entry.citations.iter().any(|citation| {
            matches!(citation, Citation::SourceText { span: cited, .. } if *cited == span)
        })
            })
        };
        let acknowledges_supplemental_requirement = |claim: &Recognized<'_>| {
            recognized.iter().any(|native| {
                native.native
                    && native.key == claim.key
                    && native.span == claim.span
                    && native.clause == claim.clause
            }) || corroborated.iter().any(|entry| {
                entry.key == claim.key && entry.reading == claim.clause.reading
                    && entry.citations.iter().any(|citation| {
                        matches!(citation, Citation::SourceText { span, .. } if *span == claim.span)
                    })
            })
        };
        let supported_coverage = (self.native_coverage_complete
            || corroborated
                .iter()
                .any(|entry| matches!(entry.reading, Reading::Required | Reading::Waived)))
            && self.native_uncovered.iter().copied().all(used)
            && recognized
                .iter()
                .filter(|claim| {
                    !claim.native
                        && matches!(claim.clause.reading, Reading::Required | Reading::Waived)
                })
                .all(acknowledges_supplemental_requirement);
        Qualification {
            version: SUPPORT_VERSION,
            coverage_complete: proposal.coverage_complete
                && proposal.unresolved.is_empty()
                && entries.len() == proposal.entries.len()
                && material_is_corroborated
                && supported_coverage,
            entries,
        }
    }

    fn entry_support(&self, entry: &Interpretation, recognized: &[Recognized<'_>]) -> Support {
        let Some(criterion) = self.plan.criteria.iter().find(|criterion| {
            criterion.key == entry.key && self.policy.criteria.contains(&criterion.key)
        }) else {
            return Support::Uncorroborated;
        };
        let Some(values) = values(criterion) else {
            return Support::Uncorroborated;
        };
        let mut same_condition = recognized.iter().filter(|claim| claim.key == criterion.key);
        let Some(first) = same_condition.next() else {
            return Support::Uncorroborated;
        };
        if same_condition.any(|claim| claim.clause != first.clause) {
            return Support::Conflict;
        }
        if entry.outcome == Outcome::Unknown {
            return Support::Unresolved;
        }
        let mut source_count = 0;
        let mut profile = Vec::new();
        for citation in &entry.citations {
            match citation {
                Citation::SourceText {
                    verification_id,
                    text_sha256,
                    span,
                    quote,
                } if *verification_id == self.source.verification_id
                    && *text_sha256 == self.source.text_sha256
                    && self.source.quote(*span) == Some(quote.as_str())
                    && recognized
                        .iter()
                        .any(|claim| claim.span == *span && claim.key == criterion.key)
                    && recognized
                        .iter()
                        .all(|claim| claim.span != *span || claim.key == criterion.key) =>
                {
                    source_count += 1;
                }
                Citation::Profile { fact, quote }
                    if self.facts.iter().any(|current| {
                        current.id == fact.id
                            && current.revision == fact.revision
                            && current.contribution.lines().any(|line| line == quote)
                    }) =>
                {
                    profile.push((fact, quote.as_str()))
                }
                _ => return Support::Uncorroborated,
            }
        }
        if source_count == 0 {
            return Support::Uncorroborated;
        }
        let proposed = entry.value.as_deref().and_then(|value| values.parse(value));
        if first.clause.reading != entry.reading
            || (proposed.is_some() && first.clause.value != proposed)
        {
            return Support::Conflict;
        }
        if first.clause.value != proposed
            || (entry.reading == Reading::Waived && entry.value.is_some())
        {
            return Support::Uncorroborated;
        }
        match (&criterion.rule, first.clause.value.as_ref(), entry.reading) {
            (Rule::Offer { accepted, .. }, Some(value), Reading::Offer) if profile.is_empty() => {
                comparison_support(match_value(values, accepted, Some(value)), entry.outcome)
            }
            (Rule::Employer { .. }, None, Reading::Waived)
                if profile.is_empty() && entry.outcome == Outcome::Match =>
            {
                Support::Corroborated
            }
            (
                Rule::Employer {
                    fact_phrases,
                    fact_exhaustive,
                    ..
                },
                Some(value),
                _,
            ) => {
                if profile.is_empty()
                    || profile.iter().any(|(_, quote)| {
                        !fact_phrases.iter().any(|phrase| {
                            phrase
                                .capture(quote)
                                .flatten()
                                .is_some_and(|raw| values.parse(raw).is_some())
                        })
                    })
                {
                    return Support::Uncorroborated;
                }
                let (all, _) = compare_facts(
                    value,
                    values,
                    fact_phrases,
                    *fact_exhaustive,
                    &self.facts,
                    |_, _| true,
                );
                let (cited, _) = compare_facts(
                    value,
                    values,
                    fact_phrases,
                    *fact_exhaustive,
                    &self.facts,
                    |fact, line| {
                        profile.iter().any(|(reference, quote)| {
                            fact.id == reference.id
                                && fact.revision == reference.revision
                                && line == *quote
                        })
                    },
                );
                if all == Reason::ConflictingEvidence
                    || matches!(
                        (all, cited),
                        (Reason::Match, Reason::Gap) | (Reason::Gap, Reason::Match)
                    )
                {
                    Support::Conflict
                } else if all == cited {
                    comparison_support(cited, entry.outcome)
                } else {
                    Support::Uncorroborated
                }
            }
            _ => Support::Uncorroborated,
        }
    }
}

fn comparison_support(reason: Reason, outcome: Outcome) -> Support {
    match (reason, outcome) {
        (Reason::Match, Outcome::Match) | (Reason::Gap, Outcome::Gap) => Support::Corroborated,
        (Reason::Match, Outcome::Gap) | (Reason::Gap, Outcome::Match) => Support::Conflict,
        _ => Support::Uncorroborated,
    }
}
