use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub(super) fn clean(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

fn affix(value: &str) -> bool {
    value.len() <= 200 && !value.chars().any(char::is_control)
}

fn separator(value: &str) -> bool {
    affix(value) && !value.trim().is_empty()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum ClausePattern {
    Capture { prefix: String, suffix: String },
    Exact { text: String, value: Option<String> },
}

impl ClausePattern {
    pub(super) fn valid(&self, has_value: bool) -> bool {
        match self {
            Self::Capture { prefix, suffix } => {
                has_value
                    && affix(prefix)
                    && affix(suffix)
                    && !(prefix.trim().is_empty() && suffix.trim().is_empty())
            }
            Self::Exact { text, value } => {
                clean(text, 400)
                    && value.as_ref().is_some_and(|s| clean(s, 200)) == has_value
                    && (has_value || value.is_none())
            }
        }
    }

    pub(super) fn capture<'a>(&'a self, line: &'a str) -> Option<Option<&'a str>> {
        match self {
            Self::Capture { prefix, suffix } => {
                Some(Some(line.strip_prefix(prefix)?.strip_suffix(suffix)?))
            }
            Self::Exact { text, value } if text == line => Some(value.as_deref()),
            Self::Exact { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum ValueKind {
    Choice {
        terms: Vec<String>,
        alternative_separator: Option<String>,
    },
    Number {
        unit: String,
        range_separator: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Value {
    Choice(BTreeSet<String>),
    Number { low: u32, high: u32 },
}

impl ValueKind {
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::Choice {
                terms,
                alternative_separator,
            } => {
                (1..=16).contains(&terms.len())
                    && terms.iter().all(|term| {
                        clean(term, 100)
                            && alternative_separator
                                .as_ref()
                                .is_none_or(|s| !term.contains(s))
                    })
                    && terms.iter().collect::<BTreeSet<_>>().len() == terms.len()
                    && alternative_separator.as_deref().is_none_or(separator)
            }
            Self::Number {
                unit,
                range_separator,
            } => clean(unit, 48) && range_separator.as_deref().is_none_or(separator),
        }
    }

    pub(super) fn parse(&self, text: &str) -> Option<Value> {
        if !clean(text, 200) {
            return None;
        }
        match self {
            Self::Choice {
                terms,
                alternative_separator,
            } => {
                let values = match alternative_separator {
                    Some(separator) => text.split(separator).collect::<Vec<_>>(),
                    None => vec![text],
                };
                let distinct = values
                    .iter()
                    .map(|value| (*value).to_owned())
                    .collect::<BTreeSet<_>>();
                (values.len() == distinct.len()
                    && distinct.iter().all(|value| terms.contains(value)))
                .then_some(Value::Choice(distinct))
            }
            Self::Number {
                unit,
                range_separator,
            } => {
                let amount = text.strip_suffix(unit)?.strip_suffix(' ')?;
                let (low, high) = range_separator
                    .as_ref()
                    .and_then(|separator| amount.split_once(separator))
                    .unwrap_or((amount, amount));
                let (low, high) = (number(low)?, number(high)?);
                (low <= high).then_some(Value::Number { low, high })
            }
        }
    }
}

fn number(value: &str) -> Option<u32> {
    if value.is_empty() || value.len() > 8 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

pub(crate) fn bounded_number(value: &str, unit: &str, ranges: &[&str], maximum: u32) -> bool {
    ranges.iter().any(|range| {
        let rule = ValueKind::Number {
            unit: unit.into(),
            range_separator: Some((*range).into()),
        };
        matches!(rule.parse(value), Some(Value::Number { low, high }) if low > 0 && high <= maximum)
    })
}

pub(super) fn intersects(wanted: &Value, offered: &Value) -> bool {
    match (wanted, offered) {
        (Value::Choice(wanted), Value::Choice(offered)) => !wanted.is_disjoint(offered),
        (
            Value::Number { low, high },
            Value::Number {
                low: other_low,
                high: other_high,
            },
        ) => low <= other_high && other_low <= high,
        _ => false,
    }
}

pub(super) fn meets_minimum(requirement: &Value, evidence: &Value) -> Option<bool> {
    match (requirement, evidence) {
        (
            Value::Number {
                low: required,
                high,
            },
            Value::Number { low, high: known },
        ) if required == high => {
            if low >= required {
                Some(true)
            } else if known < required {
                Some(false)
            } else {
                None
            }
        }
        _ => None,
    }
}
