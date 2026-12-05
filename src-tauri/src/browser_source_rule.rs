use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;

const POSTING_KEYS: &[&str] = &[
    "id",
    "job",
    "jobId",
    "posting",
    "postingId",
    "vacancy",
    "vacancyId",
    "position",
    "positionId",
];

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Detail,
    List,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadOutcome {
    Declared,
    SelectedPage,
    NeedsNavigation,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Source {
    pub source_id: Uuid,
    pub revision: u32,
    pub origin: String,
    pub path_prefix: String,
    pub query_rule: Option<QueryRule>,
    pub mode: Mode,
    pub rule: Option<Rule>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct QueryRule {
    pub path: String,
    pub key: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub root: String,
    pub title: String,
    pub text: Option<String>,
    pub link: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RuleItem {
    pub url: String,
    pub title: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RuleOption {
    pub rule: Rule,
    pub items: Vec<RuleItem>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub url: String,
    pub title: String,
    pub text: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub url: String,
    pub label: String,
}

pub fn uuid4(id: Uuid) -> bool {
    id.get_version_num() == 4 && id.get_variant() == uuid::Variant::RFC4122
}

fn path(raw: &str) -> bool {
    raw.len() <= 384
        && raw.starts_with('/')
        && !raw.contains("//")
        && raw.split('/').all(|part| {
            part != "."
                && part != ".."
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._~-".contains(&byte))
        })
}

fn selector(raw: &str, tags: &[&str]) -> bool {
    match raw.split_once(['.', '#']) {
        Some((tag, name)) => {
            tags.contains(&tag)
                && (1..=64).contains(&name.len())
                && name.as_bytes()[0].is_ascii_alphabetic()
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
        }
        None => tags.contains(&raw),
    }
}

impl Rule {
    pub fn valid_for(&self, mode: Mode) -> bool {
        selector(
            &self.root,
            &["main", "article", "section", "div", "ul", "ol", "li"],
        ) && selector(&self.title, &["h1", "h2", "h3", "p", "span", "div", "a"])
            && self
                .text
                .as_ref()
                .is_none_or(|text| selector(text, &["p", "span", "div", "section", "article"]))
            && match mode {
                Mode::Detail => self.link.is_none(),
                Mode::List => self
                    .link
                    .as_ref()
                    .is_some_and(|link| selector(link, &["a"])),
            }
    }

    fn offered_for(&self, mode: Mode) -> bool {
        self.valid_for(mode)
            && self.root.contains('.')
            && [
                Some(&self.root),
                Some(&self.title),
                self.text.as_ref(),
                self.link.as_ref(),
            ]
            .into_iter()
            .flatten()
            .all(|selector| {
                !selector.contains('#')
                    && selector.split_once('.').is_none_or(|(_, name)| {
                        (2..=24).contains(&name.len())
                            && name.as_bytes()[0].is_ascii_lowercase()
                            && name
                                .bytes()
                                .all(|byte| byte.is_ascii_lowercase() || byte == b'-')
                    })
            })
    }
}

impl Source {
    pub fn valid(&self) -> bool {
        uuid4(self.source_id)
            && self.revision > 0
            && Url::parse(&self.origin).is_ok_and(|url| {
                url.scheme() == "https" && url.origin().ascii_serialization() == self.origin
            })
            && path(&self.path_prefix)
            && self.path_prefix.ends_with('/')
            && self.query_rule.as_ref().is_none_or(|query| {
                path(&query.path)
                    && query.path.starts_with(&self.path_prefix)
                    && POSTING_KEYS.contains(&query.key.as_str())
            })
            && self
                .rule
                .as_ref()
                .is_none_or(|rule| rule.valid_for(self.mode))
    }

    pub fn address(&self, raw: &str) -> Option<Url> {
        let url = Url::parse(raw).ok()?;
        if raw.len() > 1024
            || url.as_str() != raw
            || url.scheme() != "https"
            || url.origin().ascii_serialization() != self.origin
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || !url.path().starts_with(&self.path_prefix)
        {
            return None;
        }
        if let Some(raw_query) = url.query() {
            let query = self.query_rule.as_ref()?;
            let (key, value) = raw_query.split_once('=')?;
            if url.path() != query.path
                || key != query.key
                || !(1..=15).contains(&value.len())
                || !value.bytes().all(|byte| byte.is_ascii_digit())
                || (value.len() > 1 && value.starts_with('0'))
            {
                return None;
            }
        }
        Some(url)
    }

    pub fn initial(&self, hello: &str) -> bool {
        self.address(hello).is_some_and(|url| url.query().is_none())
    }

    pub fn valid_rule_options(&self, observed_url: &str, options: &[RuleOption]) -> bool {
        if !self.valid()
            || self.address(observed_url).is_none()
            || options.len() > 4
            || serde_json::to_vec(options).map_or(true, |encoded| encoded.len() > 4800)
        {
            return false;
        }
        options.iter().enumerate().all(|(index, option)| {
            let size_ok = match self.mode {
                Mode::Detail => option.items.len() == 1,
                Mode::List => (2..=4).contains(&option.items.len()),
            };
            if !size_ok
                || !option.rule.offered_for(self.mode)
                || options[..index]
                    .iter()
                    .any(|other| other.rule == option.rule)
            {
                return false;
            }
            let mut seen = std::collections::BTreeSet::new();
            option.items.iter().all(|item| {
                self.address(&item.url).is_some()
                    && seen.insert(&item.url)
                    && reader_text(&item.title, 200)
                    && ((self.mode == Mode::Detail) == (item.url == observed_url))
            })
        })
    }

    /// Validates a model's choice against options from an authenticated observation.
    /// The caller still owns the receipt, goal, mandate and revision checks.
    pub fn witnessed_rule(
        &self,
        observed_url: &str,
        options: &[RuleOption],
        proposal: &Rule,
    ) -> Option<Rule> {
        if !self.valid_rule_options(observed_url, options) {
            return None;
        }
        options
            .iter()
            .find(|option| &option.rule == proposal)
            .map(|option| option.rule.clone())
    }
}

pub fn reader_text(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.encode_utf16().count() <= max
        && !value.chars().any(char::is_control)
}
