//! Reviewed, read-only JSON-LD JobPosting observation. Source data is untrusted.

use crate::greenhouse::{ContactHint, approved_addresses, contact_hints};
use crate::source_text::{self, SourceField, SourceText};
use html5ever::{
    tendril::StrTendril,
    tokenizer::{
        BufferQueue, CharacterTokens, EndTag, StartTag, TagToken, Token, TokenSink,
        TokenSinkResult, Tokenizer, TokenizerOpts, states::RawKind,
    },
};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    future::Future,
    net::SocketAddr,
    time::{Duration, Instant},
};
use url::{Host, Url};

const MAX_PAGE: usize = 512 * 1024;
const MAX_DESCRIPTION: usize = 192 * 1024;
const MAX_SCRIPTS: usize = 16;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadRequest {
    /// The exact lead and host reviewed by the native campaign owner.
    pub source_url: String,
    pub approved_host: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostingObservation {
    pub source_url: String,
    /// Validated request URL after removing only the fragment.
    pub fetched_url: String,
    pub page_sha256: String,
    /// Original JSON-LD script, kept as inert evidence, never interpreted as HTML.
    pub json_ld: String,
    /// JSON Pointer to the selected posting in `json_ld`.
    pub posting_pointer: String,
    pub title: String,
    /// Provider-asserted only; it does not prove employer ownership.
    pub asserted_employer: Option<String>,
    /// Original posting text, possibly HTML; never render as active markup.
    pub description: String,
    pub normalized_text: SourceText,
    pub contact_hints: Vec<ContactHint>,
    /// Source assertions only; these do not authorize a submission.
    pub channel_candidates: Vec<ChannelCandidate>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    DirectApply,
    ApplyAction,
    InformationalContact,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChannelCandidate {
    pub kind: ChannelKind,
    pub value: String,
    /// JSON Pointer into the exact retained JSON-LD script.
    pub locator: String,
}

pub enum ReadOutcome {
    Observed(Box<PostingObservation>),
    NeedsReview,
    RequiresCompanion,
    Refused,
    Unavailable,
}

fn checked_url(request: &ReadRequest) -> Option<Url> {
    if request.source_url.len() > 2048 || request.approved_host.len() > 253 {
        return None;
    }
    let url = Url::parse(&request.source_url).ok()?;
    let Some(Host::Domain(host)) = url.host() else {
        return None;
    };
    if url.scheme() != "https"
        || host != request.approved_host
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some_and(|p| p != 443)
        || !host.contains('.')
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host.ends_with(".localhost")
    {
        return None;
    }
    Some(url)
}

#[derive(Default)]
struct ScriptState {
    active: bool,
    selected: bool,
    overflow: bool,
    template_depth: usize,
    current: String,
    scripts: Vec<String>,
    canonical: Vec<String>,
    ids: Vec<String>,
    in_body: bool,
    in_raw: bool,
    static_text: String,
    markup_postings: Vec<(Option<String>, bool)>,
    in_main: bool,
    main_count: usize,
    main_depth: usize,
    main_hidden: bool,
    in_title: bool,
    title_text: String,
    titles: Vec<String>,
}
#[derive(Default)]
struct ScriptSink(RefCell<ScriptState>);

impl TokenSink for ScriptSink {
    type Handle = ();
    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        let mut state = self.0.borrow_mut();
        match token {
            TagToken(tag) if tag.kind == StartTag && tag.name.as_ref() == "template" => {
                state.template_depth = state.template_depth.saturating_add(1);
            }
            TagToken(tag) if tag.kind == EndTag && tag.name.as_ref() == "template" => {
                state.template_depth = state.template_depth.saturating_sub(1);
            }
            TagToken(tag)
                if tag.kind == StartTag
                    && matches!(
                        tag.name.as_ref(),
                        "style" | "xmp" | "iframe" | "noembed" | "noframes" | "noscript"
                    ) =>
            {
                state.in_raw = true;
                return TokenSinkResult::RawData(RawKind::Rawtext);
            }
            TagToken(tag)
                if tag.kind == StartTag && matches!(tag.name.as_ref(), "title" | "textarea") =>
            {
                state.in_raw = true;
                return TokenSinkResult::RawData(RawKind::Rcdata);
            }
            TagToken(tag) if tag.kind == StartTag && tag.name.as_ref() == "plaintext" => {
                state.in_raw = true;
                return TokenSinkResult::Plaintext;
            }
            TagToken(tag) if tag.kind == StartTag && tag.name.as_ref() == "script" => {
                state.active = true;
                state.selected = state.template_depth == 0
                    && !tag.self_closing
                    && tag.attrs.iter().any(|attr| {
                        attr.name.local.as_ref() == "type"
                            && attr
                                .value
                                .trim()
                                .eq_ignore_ascii_case("application/ld+json")
                    });
                state.current.clear();
                return TokenSinkResult::RawData(RawKind::ScriptData);
            }
            CharacterTokens(text) if state.active && state.selected => {
                if state.current.len().saturating_add(text.len()) > MAX_PAGE {
                    state.overflow = true;
                } else {
                    state.current.push_str(&text);
                }
            }
            CharacterTokens(text)
                if state.in_body && !state.active && !state.in_raw && state.template_depth == 0 =>
            {
                if state.static_text.len().saturating_add(text.len()) > MAX_PAGE {
                    state.overflow = true;
                } else {
                    state.static_text.push_str(&text);
                }
                if state.in_title {
                    if state.title_text.len().saturating_add(text.len()) > 1024 {
                        state.overflow = true;
                    } else {
                        state.title_text.push_str(&text);
                    }
                }
            }
            TagToken(tag)
                if tag.kind == EndTag && tag.name.as_ref() == "script" && state.active =>
            {
                if state.selected {
                    if state.scripts.len() >= MAX_SCRIPTS {
                        state.overflow = true;
                    } else {
                        let text = std::mem::take(&mut state.current);
                        state.scripts.push(text);
                    }
                }
                state.active = false;
                state.selected = false;
            }
            TagToken(tag)
                if tag.kind == EndTag
                    && matches!(
                        tag.name.as_ref(),
                        "style"
                            | "xmp"
                            | "iframe"
                            | "noembed"
                            | "noframes"
                            | "noscript"
                            | "title"
                            | "textarea"
                    ) =>
            {
                state.in_raw = false;
            }
            TagToken(tag) if tag.kind == EndTag && tag.name.as_ref() == "body" => {
                state.in_body = false;
            }
            TagToken(tag) if tag.kind == EndTag && state.in_main => {
                if tag.name.as_ref() == "main" {
                    state.in_main = false;
                } else {
                    if tag.name.as_ref() == "h1" && state.in_title && state.main_depth == 1 {
                        let title = std::mem::take(&mut state.title_text);
                        state
                            .titles
                            .push(title.split_whitespace().collect::<Vec<_>>().join(" "));
                        state.in_title = false;
                    }
                    state.main_depth = state.main_depth.saturating_sub(1);
                }
            }
            TagToken(tag) if tag.kind == StartTag && state.template_depth == 0 && !state.active => {
                if tag.name.as_ref() == "body" {
                    state.in_body = true;
                }
                let hidden = tag.attrs.iter().any(|attr| {
                    let name = attr.name.local.as_ref();
                    name == "hidden"
                        || name == "aria-hidden" && attr.value.eq_ignore_ascii_case("true")
                        || name == "style" && {
                            let style: String = attr
                                .value
                                .chars()
                                .filter(|c| !c.is_ascii_whitespace())
                                .collect();
                            let style = style.to_ascii_lowercase();
                            style.contains("display:none") || style.contains("visibility:hidden")
                        }
                });
                if state.in_body && tag.name.as_ref() == "main" {
                    state.main_count = state.main_count.saturating_add(1);
                    state.in_main = true;
                    state.main_depth = 0;
                    state.main_hidden = hidden;
                } else if state.in_main {
                    if tag.name.as_ref() == "h1"
                        && state.main_depth == 0
                        && !hidden
                        && !state.main_hidden
                    {
                        state.in_title = true;
                        state.title_text.clear();
                    }
                    if !matches!(
                        tag.name.as_ref(),
                        "area"
                            | "base"
                            | "br"
                            | "col"
                            | "embed"
                            | "hr"
                            | "img"
                            | "input"
                            | "link"
                            | "meta"
                            | "param"
                            | "source"
                            | "track"
                            | "wbr"
                    ) {
                        state.main_depth = state.main_depth.saturating_add(1);
                    }
                }
                if state.in_body
                    && tag
                        .attrs
                        .iter()
                        .any(|attr| attr.name.local.as_ref() == "itemscope")
                    && tag.attrs.iter().any(|attr| {
                        attr.name.local.as_ref() == "itemtype"
                            && attr.value.split_ascii_whitespace().any(|v| {
                                matches!(
                                    v,
                                    "https://schema.org/JobPosting"
                                        | "http://schema.org/JobPosting"
                                )
                            })
                    })
                {
                    let id = tag
                        .attrs
                        .iter()
                        .find(|attr| attr.name.local.as_ref() == "itemid")
                        .map(|attr| attr.value.to_string());
                    if state.markup_postings.len() >= 16
                        || id.as_ref().is_some_and(|id| id.len() > 2048)
                    {
                        state.overflow = true;
                    } else {
                        state
                            .markup_postings
                            .push((id, matches!(tag.name.as_ref(), "main" | "article")));
                    }
                }
                if let Some(id) = tag
                    .attrs
                    .iter()
                    .find(|attr| state.in_body && attr.name.local.as_ref() == "id")
                {
                    if state.ids.len() >= 2048 || id.value.len() > 512 {
                        state.overflow = true;
                    } else {
                        state.ids.push(id.value.to_string());
                    }
                }
                if tag.name.as_ref() == "link"
                    && tag.attrs.iter().any(|attr| {
                        attr.name.local.as_ref() == "rel"
                            && attr
                                .value
                                .split_ascii_whitespace()
                                .any(|value| value.eq_ignore_ascii_case("canonical"))
                    })
                {
                    if let Some(href) = tag
                        .attrs
                        .iter()
                        .find(|attr| attr.name.local.as_ref() == "href")
                    {
                        if state.canonical.len() >= 2 || href.value.len() > 2048 {
                            state.overflow = true;
                        } else {
                            state.canonical.push(href.value.to_string());
                        }
                    } else {
                        state.overflow = true;
                    }
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

fn scripts(html: &str) -> Option<ScriptState> {
    let input = BufferQueue::default();
    input.push_back(StrTendril::from(html));
    let tokenizer = Tokenizer::new(ScriptSink::default(), TokenizerOpts::default());
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    let state = tokenizer.sink.0.into_inner();
    if state.overflow || state.active {
        None
    } else {
        Some(state)
    }
}

fn is_schema_context(value: &Value) -> bool {
    match value {
        Value::String(s) => matches!(
            s.as_str(),
            "https://schema.org"
                | "http://schema.org"
                | "https://schema.org/"
                | "http://schema.org/"
        ),
        Value::Array(values) => values.iter().any(is_schema_context),
        _ => false,
    }
}

fn is_posting(value: &Value) -> bool {
    fn label(v: &Value) -> bool {
        v.as_str().is_some_and(|s| {
            matches!(
                s,
                "JobPosting" | "https://schema.org/JobPosting" | "http://schema.org/JobPosting"
            )
        })
    }
    label(value)
        || value
            .as_array()
            .is_some_and(|items| items.iter().any(label))
}

fn is_other_document(value: &Value) -> bool {
    fn label(v: &Value) -> bool {
        v.as_str().is_some_and(|s| {
            let name = s
                .strip_prefix("https://schema.org/")
                .or_else(|| s.strip_prefix("http://schema.org/"))
                .unwrap_or(s);
            matches!(
                name,
                "Article" | "NewsArticle" | "BlogPosting" | "ItemList" | "CollectionPage"
            )
        })
    }
    label(value)
        || value
            .as_array()
            .is_some_and(|items| items.iter().any(label))
}

fn candidates<'a>(
    value: &'a Value,
    inherited_context: bool,
    depth: usize,
    visited: &mut usize,
    path: &str,
    out: &mut Vec<(String, &'a Value)>,
) -> bool {
    *visited += 1;
    if *visited > 2048 || depth > 16 {
        return false;
    }
    match value {
        Value::Array(items) => items.iter().enumerate().all(|(index, item)| {
            candidates(
                item,
                inherited_context,
                depth + 1,
                visited,
                &format!("{path}/{index}"),
                out,
            )
        }),
        Value::Object(object) => {
            let context = object
                .get("@context")
                .map(is_schema_context)
                .unwrap_or(inherited_context);
            if context && object.get("@type").is_some_and(is_other_document) {
                return false;
            }
            if context && object.get("@type").is_some_and(is_posting) {
                out.push((path.to_owned(), value));
            }
            object
                .iter()
                .filter(|(key, _)| *key != "@context")
                .all(|(key, value)| {
                    let escaped = key.replace('~', "~0").replace('/', "~1");
                    candidates(
                        value,
                        context,
                        depth + 1,
                        visited,
                        &format!("{path}/{escaped}"),
                        out,
                    )
                })
        }
        _ => true,
    }
}

fn posting_url(node: &Value) -> Result<Option<Url>, ()> {
    let parse = |value: &Value| -> Result<Url, ()> {
        let value = value.as_str().ok_or(())?;
        Url::parse(value).map_err(|_| ())
    };
    let url = node.get("url").map(parse).transpose()?;
    let main = node
        .get("mainEntityOfPage")
        .map(|value| {
            if value.is_object() {
                parse(value.get("@id").ok_or(())?)
            } else {
                parse(value)
            }
        })
        .transpose()?;
    if url.is_some() && main.is_some() && url != main {
        return Err(());
    }
    Ok(url.or(main))
}

fn main_entity_page(node: &Value) -> Option<Url> {
    let value = node.get("mainEntityOfPage")?;
    let value = if value.is_object() {
        value.get("@id")?
    } else {
        value
    };
    Url::parse(value.as_str()?).ok()
}

fn bounded_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty()
        && value.len() <= max
        && !value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
}

fn channel_candidates(posting: &Value, path: &str, source: &Url) -> Vec<ChannelCandidate> {
    let mut result = Vec::new();
    if posting["directApply"].as_bool() == Some(true) {
        result.push(ChannelCandidate {
            kind: ChannelKind::DirectApply,
            value: source.to_string(),
            locator: format!("{path}/directApply"),
        });
    }
    if let Some(email) = posting["applicationContact"]["email"].as_str() {
        let literal = format!("mailto:{email}");
        let hints = contact_hints(&literal);
        if hints.len() == 1 && hints[0].end == literal.len() {
            result.push(ChannelCandidate {
                kind: ChannelKind::InformationalContact,
                value: email.to_owned(),
                locator: format!("{path}/applicationContact/email"),
            });
        }
    }
    let action = &posting["potentialAction"];
    if action["@type"].as_str().is_some_and(|s| {
        matches!(
            s,
            "ApplyAction" | "https://schema.org/ApplyAction" | "http://schema.org/ApplyAction"
        )
    }) {
        let (target, suffix) = if let Some(url) = action["target"].as_str() {
            (Some(url), "/potentialAction/target")
        } else {
            (
                action["target"]["urlTemplate"].as_str(),
                "/potentialAction/target/urlTemplate",
            )
        };
        if let Some(raw) = target.filter(|s| bounded_text(s, 2048) && !s.contains(['{', '}']))
            && let Ok(url) = Url::parse(raw)
            && url.scheme() == "https"
            && matches!(url.host(), Some(Host::Domain(_)))
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
        {
            result.push(ChannelCandidate {
                kind: ChannelKind::ApplyAction,
                value: raw.to_owned(),
                locator: format!("{path}{suffix}"),
            });
        }
    }
    result
}

fn decoded_fragment(value: &str) -> Option<String> {
    if value.len() > 1536 {
        return None;
    }
    let input = value.as_bytes();
    let mut bytes = Vec::with_capacity(input.len().min(512));
    let mut index = 0;
    while index < input.len() {
        if input[index] == b'%' {
            let digit = |b: u8| (b as char).to_digit(16).map(|v| v as u8);
            let byte = digit(*input.get(index + 1)?)? * 16 + digit(*input.get(index + 2)?)?;
            bytes.push(byte);
            index += 3;
        } else {
            bytes.push(input[index]);
            index += 1;
        }
        if bytes.len() > 512 {
            return None;
        }
    }
    let decoded = String::from_utf8(bytes).ok()?;
    if decoded.chars().any(char::is_control) {
        return None;
    }
    Some(decoded)
}

fn parse_page(bytes: &[u8], source: &Url) -> ReadOutcome {
    let Ok(html) = std::str::from_utf8(bytes) else {
        return ReadOutcome::NeedsReview;
    };
    let Some(page) = scripts(html) else {
        return ReadOutcome::NeedsReview;
    };
    let mut fetched = source.clone();
    fetched.set_fragment(None);
    let mut directive = None;
    if let Some(raw) = source.fragment().filter(|value| !value.is_empty()) {
        let Some(fragment) = decoded_fragment(raw) else {
            return ReadOutcome::RequiresCompanion;
        };
        if fragment.starts_with('/') || fragment.starts_with('!') {
            return ReadOutcome::RequiresCompanion;
        }
        let static_anchor = page.ids.iter().filter(|id| id.as_str() == fragment).count() == 1;
        if let Some(text) = fragment.strip_prefix(":~:text=") {
            if text.is_empty()
                || text.len() > 128
                || !text.chars().all(|c| c.is_alphanumeric() || c == ' ')
                || !page.static_text.contains(text)
            {
                return ReadOutcome::RequiresCompanion;
            }
            directive = Some(text.to_owned());
        } else if !static_anchor {
            return ReadOutcome::RequiresCompanion;
        }
    }
    let canonical = match page.canonical.as_slice() {
        [] => None,
        [value] => match fetched.join(value) {
            Ok(url)
                if url.scheme() == "https"
                    && url.origin() == fetched.origin()
                    && url.path() == fetched.path()
                    && url.fragment().is_none() =>
            {
                Some(url)
            }
            _ => return ReadOutcome::NeedsReview,
        },
        _ => return ReadOutcome::NeedsReview,
    };
    let mut matched: Option<(String, String, Value)> = None;
    let mut visited = 0;
    let mut total_postings = 0;
    for script in page.scripts {
        let Ok(value) = serde_json::from_str::<Value>(&script) else {
            return ReadOutcome::NeedsReview;
        };
        let mut nodes = Vec::new();
        if !candidates(&value, false, 0, &mut visited, "", &mut nodes) {
            return ReadOutcome::NeedsReview;
        }
        for (path, node) in nodes {
            total_postings += 1;
            if total_postings > 1 {
                return ReadOutcome::NeedsReview;
            }
            let Ok(identity) = posting_url(node) else {
                return ReadOutcome::NeedsReview;
            };
            let same =
                identity.is_some_and(|url| url == fetched || canonical.as_ref() == Some(&url));
            if same {
                if matched.is_some() {
                    return ReadOutcome::NeedsReview;
                }
                matched = Some((script.clone(), path, node.clone()));
            }
        }
    }
    let Some((json_ld, posting_pointer, posting)) = matched else {
        return ReadOutcome::RequiresCompanion;
    };
    let Some(title) = posting["title"].as_str().filter(|v| bounded_text(v, 1024)) else {
        return ReadOutcome::NeedsReview;
    };
    let document_identity = canonical.as_ref().unwrap_or(&fetched);
    let selected_id = posting
        .get("@id")
        .and_then(Value::as_str)
        .and_then(|value| document_identity.join(value).ok())
        .filter(|id| {
            id.origin() == document_identity.origin()
                && id.path() == document_identity.path()
                && id.query() == document_identity.query()
        });
    let mut primary_markup = false;
    for (id, primary) in &page.markup_postings {
        let Some(id) = id
            .as_ref()
            .and_then(|value| document_identity.join(value).ok())
        else {
            return ReadOutcome::NeedsReview;
        };
        if &id != document_identity && selected_id.as_ref() != Some(&id) {
            return ReadOutcome::NeedsReview;
        }
        primary_markup |= *primary;
    }
    let title_in_main = page.main_count == 1
        && !page.in_main
        && page.titles.len() == 1
        && page.titles[0] == title.split_whitespace().collect::<Vec<_>>().join(" ");
    if main_entity_page(&posting).as_ref() != Some(document_identity)
        && !(posting
            .get("url")
            .and_then(Value::as_str)
            .and_then(|value| Url::parse(value).ok())
            .as_ref()
            == Some(document_identity)
            && title_in_main)
        && !primary_markup
    {
        return ReadOutcome::RequiresCompanion;
    }
    let Some(description) = posting["description"]
        .as_str()
        .filter(|v| bounded_text(v, MAX_DESCRIPTION))
    else {
        return ReadOutcome::NeedsReview;
    };
    let Some(normalized_text) =
        source_text::normalize(description, SourceField::JobPostingDescription)
    else {
        return ReadOutcome::NeedsReview;
    };
    if directive
        .as_ref()
        .is_some_and(|text| !normalized_text.text.contains(text))
    {
        return ReadOutcome::RequiresCompanion;
    }
    let asserted_employer = posting["hiringOrganization"]["name"]
        .as_str()
        .filter(|v| bounded_text(v, 1024))
        .map(str::to_owned);
    let channel_candidates = channel_candidates(&posting, &posting_pointer, source);
    ReadOutcome::Observed(Box::new(PostingObservation {
        source_url: source.to_string(),
        fetched_url: fetched.to_string(),
        page_sha256: format!("{:x}", Sha256::digest(bytes)),
        json_ld,
        posting_pointer,
        title: title.to_owned(),
        asserted_employer,
        description: description.to_owned(),
        normalized_text,
        contact_hints: contact_hints(description),
        channel_candidates,
    }))
}

/// A separate authority must bind the exact URL; this is never a search or send.
pub async fn read(request: ReadRequest, deadline: Instant) -> ReadOutcome {
    let Some(url) = checked_url(&request) else {
        return ReadOutcome::Refused;
    };
    let now = Instant::now();
    let limit = deadline.min(now + Duration::from_secs(15));
    if limit <= now {
        return ReadOutcome::Refused;
    }
    match tokio::time::timeout_at(limit.into(), read_until(url, limit)).await {
        Ok(ReadOutcome::Observed(mut value)) if Instant::now() < limit => {
            value.source_url = request.source_url;
            ReadOutcome::Observed(value)
        }
        Ok(outcome) if Instant::now() < limit => outcome,
        Err(_) => ReadOutcome::Unavailable,
        Ok(_) => ReadOutcome::Unavailable,
    }
}

async fn read_until(url: Url, deadline: Instant) -> ReadOutcome {
    if Instant::now() >= deadline {
        return ReadOutcome::Unavailable;
    }
    let Some(host) = url.host_str() else {
        return ReadOutcome::Refused;
    };
    let Ok(resolved) = tokio::net::lookup_host((host, 443)).await else {
        return ReadOutcome::Unavailable;
    };
    if Instant::now() >= deadline {
        return ReadOutcome::Unavailable;
    }
    let Some(addresses) = approved_addresses(resolved) else {
        return ReadOutcome::Refused;
    };
    let Ok(client) = source_client(host, &addresses) else {
        return ReadOutcome::Unavailable;
    };
    if Instant::now() >= deadline {
        return ReadOutcome::Unavailable;
    }
    fetch_with(client, url, |client, request| async move {
        client.execute(request).await
    })
    .await
}

pub(crate) fn source_client(
    host: &str,
    addresses: &[SocketAddr],
) -> Result<Client, reqwest::Error> {
    Client::builder()
        .tls_backend_native()
        .http1_only()
        .no_proxy()
        .referer(false)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .pool_max_idle_per_host(0)
        .resolve_to_addrs(host, addresses)
        .build()
}

async fn fetch_with<F, Fut>(client: Client, url: Url, send: F) -> ReadOutcome
where
    F: FnOnce(Client, reqwest::Request) -> Fut,
    Fut: Future<Output = std::result::Result<reqwest::Response, reqwest::Error>>,
{
    let mut fetched = url.clone();
    fetched.set_fragment(None);
    let Ok(request) = client.get(fetched).build() else {
        return ReadOutcome::Unavailable;
    };
    let Ok(mut response) = send(client, request).await else {
        return ReadOutcome::Unavailable;
    };
    if matches!(response.status().as_u16(), 401 | 403) {
        return ReadOutcome::RequiresCompanion;
    }
    if !response.status().is_success() {
        return ReadOutcome::Unavailable;
    }
    let is_html = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("text/html"));
    if !is_html
        || response
            .content_length()
            .is_some_and(|v| v > MAX_PAGE as u64)
    {
        return ReadOutcome::NeedsReview;
    }
    let mut bytes = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) if chunk.len() <= MAX_PAGE.saturating_sub(bytes.len()) => {
                bytes.extend_from_slice(&chunk)
            }
            Ok(Some(_)) => return ReadOutcome::NeedsReview,
            Ok(None) => break,
            Err(_) => return ReadOutcome::Unavailable,
        }
    }
    parse_page(&bytes, &url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    fn source() -> Url {
        Url::parse("https://jobs.example.org/opening/123").unwrap()
    }
    fn posting(url: &str, title: &str, description: &str) -> Value {
        json!({"@context":"https://schema.org", "@type":"JobPosting", "url":url, "mainEntityOfPage":url,
            "title":title,"description":description,"hiringOrganization":{"name":"Synthetic organization"}})
    }
    fn html(value: &Value) -> String {
        format!("<html><head><script type=\"application/ld+json\">{value}</script></head></html>")
    }

    #[test]
    fn opposing_profiles_share_same_source_path_and_keep_original_evidence() {
        let url = source();
        for (title, description) in [
            ("Synthetic bakery", "Part-time; mailto:apply@example.org"),
            ("Synthetic operations", "Different constraints and location"),
        ] {
            let page = html(&posting(url.as_str(), title, description));
            let ReadOutcome::Observed(result) = parse_page(page.as_bytes(), &url) else {
                panic!("expected observation")
            };
            assert_eq!(result.title, title);
            assert_eq!(result.description, description);
            assert_eq!(result.normalized_text.text, description);
            assert_eq!(
                result.normalized_text.version,
                crate::source_text::NormalizationVersion::HtmlTextV1
            );
            assert_eq!(
                result.asserted_employer.as_deref(),
                Some("Synthetic organization")
            );
            assert_eq!(result.page_sha256.len(), 64);
        }
    }

    #[test]
    fn two_publisher_layouts_keep_channel_assertions_at_exact_script_pointers() {
        let url = source();
        let mut first = posting(url.as_str(), "Synthetic bakery", "Part-time role");
        first["directApply"] = json!(true);
        first["applicationContact"] = json!({"@type":"ContactPoint","email":"contact@example.org"});
        let second = json!({"@context":"https://schema.org", "@graph":[
            {"@type":"Organization","name":"Synthetic operations"},
            {"@type":"JobPosting","mainEntityOfPage":{"@id":url.as_str()},
             "title":"Synthetic operations","description":"Different role",
             "hiringOrganization":{"name":"Synthetic operations organization"},
             "potentialAction":{"@type":"ApplyAction","target":{"@type":"EntryPoint",
                 "urlTemplate":"https://apply.example.net/role/123"}}}
        ]});
        for (page, expected_pointer, expected_count, expected_employer) in [
            (first, "", 2, "Synthetic organization"),
            (second, "/@graph/1", 1, "Synthetic operations organization"),
        ] {
            let ReadOutcome::Observed(observed) = parse_page(html(&page).as_bytes(), &url) else {
                panic!("expected a single posting")
            };
            assert_eq!(observed.posting_pointer, expected_pointer);
            assert_eq!(observed.channel_candidates.len(), expected_count);
            assert_eq!(
                observed.asserted_employer.as_deref(),
                Some(expected_employer)
            );
            let retained: Value = serde_json::from_str(&observed.json_ld).unwrap();
            for candidate in &observed.channel_candidates {
                assert!(retained.pointer(&candidate.locator).is_some());
            }
        }
    }

    #[test]
    fn channel_assertions_do_not_accept_unsafe_or_unrelated_targets() {
        let url = source();
        for target in [
            "http://apply.example.org/",
            "javascript:alert(1)",
            "https://user@apply.example.org/",
            "https://apply.example.org/{id}",
        ] {
            let mut item = posting(url.as_str(), "Synthetic", "Text");
            item["directApply"] = json!(false);
            item["applicationContact"] = json!({"email":"one@example.org?bcc=other@example.org"});
            item["potentialAction"] = json!({"@type":"ApplyAction","target":target});
            let ReadOutcome::Observed(observed) = parse_page(html(&item).as_bytes(), &url) else {
                panic!("expected observation")
            };
            assert!(observed.channel_candidates.is_empty());
        }
        let mut item = posting(url.as_str(), "Synthetic", "Text");
        item["potentialAction"] =
            json!({"@type":"ViewAction","target":"https://apply.example.org/"});
        let ReadOutcome::Observed(observed) = parse_page(html(&item).as_bytes(), &url) else {
            panic!("expected observation")
        };
        assert!(observed.channel_candidates.is_empty());
    }

    #[test]
    fn identity_ambiguity_and_inert_fake_scripts_never_create_observations() {
        let url = source();
        let other = html(&posting(
            "https://other.example.org/opening/123",
            "Other",
            "Text",
        ));
        assert!(matches!(
            parse_page(other.as_bytes(), &url),
            ReadOutcome::RequiresCompanion
        ));
        let one = html(&posting(url.as_str(), "One", "Text"));
        let doubled = format!("{one}{one}");
        assert!(matches!(
            parse_page(doubled.as_bytes(), &url),
            ReadOutcome::NeedsReview
        ));
        let fake = posting(url.as_str(), "Fake", "Text");
        for prefix in ["template", "style", "textarea", "noscript"] {
            let page = format!(
                "<{prefix}><script type=\"application/ld+json\">{fake}</script></{prefix}>"
            );
            assert!(!matches!(
                parse_page(page.as_bytes(), &url),
                ReadOutcome::Observed(_)
            ));
        }
        let no_context =
            json!({"@type":"JobPosting","url":url.as_str(),"title":"Fake","description":"Text"});
        assert!(matches!(
            parse_page(html(&no_context).as_bytes(), &url),
            ReadOutcome::RequiresCompanion
        ));
        let mut conflicting = posting(url.as_str(), "Conflicting", "Text");
        conflicting["mainEntityOfPage"] = json!("https://other.example.org/opening/123");
        assert!(matches!(
            parse_page(html(&conflicting).as_bytes(), &url),
            ReadOutcome::NeedsReview
        ));
    }

    #[test]
    fn scope_and_address_must_be_exact_and_public() {
        let valid = ReadRequest {
            source_url: source().to_string(),
            approved_host: "jobs.example.org".into(),
        };
        assert!(checked_url(&valid).is_some());
        let wrong = ReadRequest {
            source_url: valid.source_url.clone(),
            approved_host: "example.org".into(),
        };
        assert!(checked_url(&wrong).is_none());
        for bad in [
            "http://jobs.example.org/a",
            "https://user@jobs.example.org/a",
            "https://127.0.0.1/a",
        ] {
            let request = ReadRequest {
                source_url: bad.into(),
                approved_host: "jobs.example.org".into(),
            };
            assert!(checked_url(&request).is_none());
        }
        let public: std::net::SocketAddr = "1.1.1.1:443".parse().unwrap();
        let private: std::net::SocketAddr = "127.0.0.1:443".parse().unwrap();
        assert!(approved_addresses([public, private].into_iter()).is_none());
    }

    #[test]
    fn static_anchor_requires_one_independently_identified_posting() {
        let cited =
            Url::parse("https://jobs.example.org/opening/123?ref=synthetic%2Bfixture#role-42")
                .unwrap();
        let canonical = "https://jobs.example.org/opening/123";
        let single = posting(canonical, "Synthetic", "Details Original source text");
        let page = format!(
            "<html><head><link rel=\"canonical\" href=\"{canonical}\"><script type=\"application/ld+json\">{single}</script></head><body><section id=\"role-42\">Details</section></body></html>"
        );
        let ReadOutcome::Observed(observed) = parse_page(page.as_bytes(), &cited) else {
            panic!("expected independently identified document")
        };
        assert_eq!(observed.source_url, cited.as_str());
        assert_eq!(
            observed.fetched_url,
            "https://jobs.example.org/opening/123?ref=synthetic%2Bfixture"
        );
        let text_cited = Url::parse(
            "https://jobs.example.org/opening/123?ref=synthetic%2Bfixture#:~:text=Details",
        )
        .unwrap();
        assert!(matches!(
            parse_page(page.as_bytes(), &text_cited),
            ReadOutcome::Observed(_)
        ));

        let collection = json!({"@context":"https://schema.org", "@graph":[single,
            posting("https://jobs.example.org/opening/456", "Other", "Different")]});
        let page = format!(
            "<link rel=\"canonical\" href=\"{canonical}\"><body><div id=\"role-42\"></div><script type=\"application/ld+json\">{collection}</script></body>"
        );
        assert!(matches!(
            parse_page(page.as_bytes(), &cited),
            ReadOutcome::NeedsReview
        ));

        let spa =
            Url::parse("https://jobs.example.org/opening/123?ref=synthetic%2Bfixture#/role/42")
                .unwrap();
        assert!(matches!(
            parse_page(page.as_bytes(), &spa),
            ReadOutcome::RequiresCompanion
        ));
        let script_page = format!(
            "<link rel=\"canonical\" href=\"{canonical}\"><body><div id=\"role-42\"></div><script src=\"app.js\"></script>{}</body>",
            html(&posting(canonical, "Synthetic", "Text"))
        );
        assert!(matches!(
            parse_page(script_page.as_bytes(), &cited),
            ReadOutcome::Observed(_)
        ));
        let hidden = format!(
            "<link rel=\"canonical\" href=\"{canonical}\"><body><div hidden id=\"role-42\">Details</div>{}</body>",
            html(&posting(canonical, "Synthetic", "Text"))
        );
        assert!(matches!(
            parse_page(hidden.as_bytes(), &cited),
            ReadOutcome::Observed(_)
        ));
        let article = json!({"@context":"https://schema.org", "@graph":[{"@type":"Article","headline":"Article"}, posting(canonical,"Synthetic","Text")]});
        let article_page = format!(
            "<link rel=\"canonical\" href=\"{canonical}\"><body><div id=\"role-42\">Details</div><script type=\"application/ld+json\">{article}</script></body>"
        );
        assert!(matches!(
            parse_page(article_page.as_bytes(), &cited),
            ReadOutcome::NeedsReview
        ));
    }

    #[test]
    fn static_unicode_fragments_allow_unrelated_scripts_and_styles() {
        let canonical = "https://jobs.example.org/opening/123";
        let item = posting(canonical, "Synthetic", "Résumé du poste");
        let page = format!(
            "<html><head><link rel=\"canonical\" href=\"{canonical}\"><link rel=\"stylesheet\" href=\"app.css\"><style>.menu{{display:none}}</style><script src=\"analytics.js\"></script><script type=\"application/ld+json\">{item}</script></head><body><div hidden>Menu</div><section id=\"café et rôle\">Résumé du poste</section></body></html>"
        );
        for fragment in [
            "caf%C3%A9%20et%20r%C3%B4le",
            ":~:text=R%C3%A9sum%C3%A9%20du%20poste",
        ] {
            let url = Url::parse(&format!("{canonical}#{fragment}")).unwrap();
            assert!(matches!(
                parse_page(page.as_bytes(), &url),
                ReadOutcome::Observed(_)
            ));
        }
        for fragment in [
            "missing",
            "caf%C3%A9%2",
            "%FF",
            "%2Frole%2F42",
            ":~:text=Missing",
        ] {
            let url = Url::parse(&format!("{canonical}#{fragment}")).unwrap();
            assert!(matches!(
                parse_page(page.as_bytes(), &url),
                ReadOutcome::RequiresCompanion
            ));
        }
    }

    #[test]
    fn canonical_posting_title_in_main_is_an_independent_document_binding() {
        let canonical = "https://jobs.example.org/opening/123";
        let mut item = posting(canonical, "Synthetic operations", "Text");
        item.as_object_mut().unwrap().remove("mainEntityOfPage");
        let page = format!(
            "<html><head><link rel=\"canonical\" href=\"{canonical}\"><script type=\"application/ld+json\">{item}</script></head><body><main><h1>Synthetic operations</h1><section id=\"details\">Details</section></main></body></html>"
        );
        let cited = Url::parse(&format!("{canonical}#details")).unwrap();
        assert!(matches!(
            parse_page(page.as_bytes(), &cited),
            ReadOutcome::Observed(_)
        ));
        let hidden = page.replace("<h1>", "<h1 hidden>");
        assert!(matches!(
            parse_page(hidden.as_bytes(), &cited),
            ReadOutcome::RequiresCompanion
        ));
        let unrelated = page.replace("Synthetic operations</h1>", "Article about a role</h1>");
        assert!(matches!(
            parse_page(unrelated.as_bytes(), &cited),
            ReadOutcome::RequiresCompanion
        ));
    }

    #[test]
    fn unrelated_microdata_never_binds_or_overrides_the_selected_posting() {
        let canonical = "https://jobs.example.org/opening/123";
        let cited = Url::parse(canonical).unwrap();
        let mut item = posting(canonical, "Synthetic operations", "Text");
        item.as_object_mut().unwrap().remove("mainEntityOfPage");
        let document = |markup: &str, value: &Value| {
            format!(
                "<html><head><link rel=\"canonical\" href=\"{canonical}\"><script type=\"application/ld+json\">{value}</script></head><body>{markup}</body></html>"
            )
        };
        let unrelated = "<article hidden itemscope itemtype=\"https://schema.org/JobPosting\" itemid=\"https://jobs.example.org/opening/456\"></article>";
        assert!(matches!(
            parse_page(document(unrelated, &item).as_bytes(), &cited),
            ReadOutcome::NeedsReview
        ));
        let with_main_entity = posting(canonical, "Synthetic operations", "Text");
        assert!(matches!(
            parse_page(document(unrelated, &with_main_entity).as_bytes(), &cited),
            ReadOutcome::NeedsReview
        ));
        let mut foreign_id = with_main_entity.clone();
        foreign_id["@id"] = json!("https://jobs.example.org/opening/456");
        assert!(matches!(
            parse_page(document(unrelated, &foreign_id).as_bytes(), &cited),
            ReadOutcome::NeedsReview
        ));
        let primary = format!(
            "<main itemscope itemtype=\"https://schema.org/JobPosting\" itemid=\"{canonical}\"></main>"
        );
        assert!(matches!(
            parse_page(document(&primary, &item).as_bytes(), &cited),
            ReadOutcome::Observed(_)
        ));
        let absent_id = "<main itemscope itemtype=\"https://schema.org/JobPosting\"></main>";
        assert!(matches!(
            parse_page(document(absent_id, &with_main_entity).as_bytes(), &cited),
            ReadOutcome::NeedsReview
        ));
    }

    #[tokio::test]
    async fn fragment_is_not_sent_and_the_reviewed_query_is_unchanged() {
        let cited =
            Url::parse("https://jobs.example.org/opening/123?ref=synthetic%2Bfixture#role-42")
                .unwrap();
        let canonical = "https://jobs.example.org/opening/123";
        let item = posting(canonical, "Synthetic", "Original source text");
        let page = format!(
            "<link rel=\"canonical\" href=\"{canonical}\"><body><div id=\"role-42\"></div><script type=\"application/ld+json\">{item}</script></body>"
        );
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut input = [0; 4096];
            let read = stream.read(&mut input).unwrap();
            assert!(
                String::from_utf8_lossy(&input[..read])
                    .starts_with("GET /opening/123?ref=synthetic%2Bfixture ")
            );
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", page.len(), page).unwrap();
        });
        let observed = fetch_with(
            Client::new(),
            cited.clone(),
            move |client, mut request| async move {
                assert_eq!(
                    request.url().as_str(),
                    "https://jobs.example.org/opening/123?ref=synthetic%2Bfixture"
                );
                *request.url_mut() =
                    format!("http://{address}/opening/123?ref=synthetic%2Bfixture")
                        .parse()
                        .unwrap();
                client.execute(request).await
            },
        )
        .await;
        server.join().unwrap();
        let ReadOutcome::Observed(result) = observed else {
            panic!("expected observation")
        };
        assert_eq!(result.source_url, cited.as_str());
        assert_eq!(
            result.fetched_url,
            "https://jobs.example.org/opening/123?ref=synthetic%2Bfixture"
        );
    }

    #[tokio::test]
    async fn actual_get_uses_the_reviewed_url_and_synthetic_page() {
        let url = source();
        let page = html(&posting(url.as_str(), "Synthetic", "Original source text"));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut input = [0; 4096];
            let read = stream.read(&mut input).unwrap();
            assert!(String::from_utf8_lossy(&input[..read]).starts_with("GET /opening/123 "));
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", page.len(), page).unwrap();
        });
        let outcome = fetch_with(Client::new(), url, move |client, mut request| async move {
            assert_eq!(request.url().host_str(), Some("jobs.example.org"));
            *request.url_mut() = format!("http://{address}/opening/123").parse().unwrap();
            client.execute(request).await
        })
        .await;
        server.join().unwrap();
        assert!(matches!(outcome, ReadOutcome::Observed(_)));
    }

    #[tokio::test]
    async fn production_client_does_not_follow_redirects() {
        use std::{
            sync::{
                Arc,
                atomic::{AtomicBool, Ordering},
            },
            time::Duration,
        };
        let url = source();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let followed = Arc::new(AtomicBool::new(false));
        let marker = followed.clone();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut input = [0; 4096];
            let _ = stream.read(&mut input).unwrap();
            write!(stream, "HTTP/1.1 302 Found\r\nLocation: http://{address}/other\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            listener.set_nonblocking(true).unwrap();
            let end = Instant::now() + Duration::from_millis(300);
            while Instant::now() < end {
                match listener.accept() {
                    Ok((mut redirected, _)) => {
                        marker.store(true, Ordering::SeqCst);
                        let _ =
                            redirected.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
                        break;
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(error) => panic!("listener failed: {error}"),
                }
            }
        });
        let client = source_client("jobs.example.org", &["1.1.1.1:443".parse().unwrap()]).unwrap();
        let outcome = fetch_with(client, url, move |client, mut request| async move {
            *request.url_mut() = format!("http://{address}/opening/123").parse().unwrap();
            client.execute(request).await
        })
        .await;
        server.join().unwrap();
        assert!(matches!(outcome, ReadOutcome::Unavailable));
        assert!(!followed.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn expired_read_refuses_before_dns() {
        let request = ReadRequest {
            source_url: source().to_string(),
            approved_host: "jobs.example.org".into(),
        };
        assert!(matches!(
            read(request, Instant::now()).await,
            ReadOutcome::Refused
        ));
    }
}
