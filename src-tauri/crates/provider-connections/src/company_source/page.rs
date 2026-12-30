use super::{
    CompanyIdentityProof, CompanyJob, CompanyObservation, Digest, ReadError, Sha256, Url, channel,
    checked_url, dns_name, safe_reference,
};
use crate::{greenhouse::canonical_job, official_employer::canonical_page};
use html5ever::{
    tendril::StrTendril,
    tokenizer::{
        BufferQueue, CharacterTokens, EndTag, StartTag, Tag, TagToken, Token, TokenSink,
        TokenSinkResult, Tokenizer, TokenizerOpts, states::RawKind,
    },
};
use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::{cell::RefCell, fmt};

const MAX_SCRIPTS: usize = 16;
const MAX_TAG_DEPTH: usize = 96;
const MAX_CAPTURES: usize = 512;
const MAX_LINKS: usize = 12;
const MAX_EXCERPT: usize = 16_384;

#[derive(Default)]
struct Capture {
    text: String,
    links: Vec<PassageLink>,
    nested: bool,
    overflow: bool,
}

enum CaptureKind {
    Heading(u8),
    Link { href: String, brand: bool },
    Passage,
}

struct Element {
    tag: String,
    hidden: bool,
    capture: Option<(CaptureKind, Capture)>,
    headings: Option<Vec<(u8, String)>>,
}

struct IdentityText {
    text: String,
    href: Option<String>,
}

pub(super) struct PassageLink {
    pub(super) href: String,
    pub(super) text: String,
}

pub(super) struct Passage {
    pub(super) text: String,
    pub(super) links: Vec<PassageLink>,
    headings: Vec<String>,
    in_main: bool,
}

#[derive(Default)]
struct State {
    elements: Vec<Element>,
    scripts: Vec<String>,
    identity: Vec<IdentityText>,
    passages: Vec<Passage>,
    publishers: Vec<String>,
    dates: Vec<String>,
    base: Option<String>,
    raw: Option<(String, Option<String>)>,
    visible_mains: usize,
    overflow: bool,
}

#[derive(Default)]
struct Sink(RefCell<State>);

fn attribute<'a>(tag: &'a Tag, name: &str) -> Option<&'a str> {
    tag.attrs
        .iter()
        .find(|attribute| attribute.name.local.as_ref() == name)
        .map(|attribute| attribute.value.as_ref())
}

fn hidden(tag: &Tag) -> bool {
    attribute(tag, "hidden").is_some()
        || attribute(tag, "inert").is_some()
        || attribute(tag, "aria-hidden")
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("true"))
        || attribute(tag, "class").is_some_and(|values| {
            values
                .split_ascii_whitespace()
                .any(|value| matches!(value, "hidden" | "d-none" | "visually-hidden" | "sr-only"))
        })
        || attribute(tag, "style").is_some_and(|value| {
            let style: String = value
                .chars()
                .filter(|c| !c.is_ascii_whitespace())
                .map(|c| c.to_ascii_lowercase())
                .collect();
            style.split(';').any(|rule| {
                let rule = rule.strip_suffix("!important").unwrap_or(rule);
                matches!(
                    rule,
                    "display:none"
                        | "visibility:hidden"
                        | "visibility:collapse"
                        | "content-visibility:hidden"
                        | "opacity:0"
                        | "opacity:0.0"
                )
            })
        })
}

fn void(tag: &str) -> bool {
    matches!(
        tag,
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
    )
}

fn block(tag: &str) -> bool {
    matches!(
        tag,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "dd"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "li"
            | "main"
            | "menu"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "table"
            | "ul"
    )
}

fn quoted_markup(tag: &str) -> bool {
    matches!(tag, "blockquote" | "q" | "cite" | "del" | "s" | "strike")
}

fn unsafe_text(c: char) -> bool {
    (c.is_control() && !c.is_ascii_whitespace())
        || matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

pub(super) fn clean_text(value: &str, max: usize) -> Option<String> {
    if value.chars().any(unsafe_text) {
        return None;
    }
    let text = value.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty() && text.len() <= max).then_some(text)
}

impl State {
    fn has(&self, tag: &str) -> bool {
        self.elements.iter().any(|element| element.tag == tag)
    }

    fn finish(&mut self, index: usize) {
        let in_main = self.has("main");
        while self.elements.len() > index {
            let element = self.elements.pop().expect("index within HTML stack");
            let Some((kind, capture)) = element.capture else {
                continue;
            };
            if capture.overflow || capture.nested {
                if capture.overflow && matches!(kind, CaptureKind::Heading(_)) {
                    self.overflow = true;
                }
                continue;
            }
            let Some(text) = clean_text(&capture.text, MAX_EXCERPT) else {
                if matches!(kind, CaptureKind::Heading(_)) && !capture.text.trim().is_empty() {
                    self.overflow = true;
                }
                continue;
            };
            if self.passages.len() + self.identity.len() >= MAX_CAPTURES {
                self.overflow = true;
                return;
            }
            match kind {
                CaptureKind::Heading(level) => {
                    if let Some(headings) = self
                        .elements
                        .iter_mut()
                        .rev()
                        .find_map(|element| element.headings.as_mut())
                    {
                        headings.retain(|(rank, _)| *rank < level);
                        headings.push((level, text.clone()));
                    }
                    if level <= 2 {
                        self.identity.push(IdentityText { text, href: None });
                    }
                }
                CaptureKind::Link { href, brand } => {
                    self.capture_link(&href, &text);
                    if brand {
                        self.identity.push(IdentityText {
                            text,
                            href: Some(href),
                        });
                    }
                }
                CaptureKind::Passage => {
                    let headings = self
                        .elements
                        .iter()
                        .filter_map(|element| element.headings.as_ref())
                        .flatten()
                        .map(|(_, title)| title.clone())
                        .collect();
                    self.passages.push(Passage {
                        text,
                        links: capture.links,
                        headings,
                        in_main,
                    });
                }
            }
        }
    }

    fn closed(&mut self, tag: &str) {
        if let Some(index) = self.elements.iter().rposition(|element| element.tag == tag) {
            self.finish(index);
        }
    }

    fn capture_text(&mut self, text: &str) {
        if self.elements.last().is_none_or(|element| element.hidden) {
            return;
        }
        for element in &mut self.elements {
            if let Some((_, capture)) = element.capture.as_mut() {
                if text.len() > MAX_EXCERPT.saturating_sub(capture.text.len()) {
                    capture.overflow = true;
                } else {
                    capture.text.push_str(text);
                }
            }
        }
    }

    fn capture_link(&mut self, href: &str, text: &str) {
        for element in &mut self.elements {
            if let Some((CaptureKind::Passage, capture)) = element.capture.as_mut() {
                if capture.links.len() >= MAX_LINKS || href.len() > super::MAX_URL_BYTES {
                    capture.overflow = true;
                } else {
                    capture.links.push(PassageLink {
                        href: href.to_owned(),
                        text: text.to_owned(),
                    });
                }
            }
        }
    }

    fn start(&mut self, tag: &Tag) -> TokenSinkResult<()> {
        let name = tag.name.as_ref();
        if block(name) {
            self.closed("p");
        }
        if name == "a" {
            self.closed("a");
        }
        if name == "li" {
            // An omitted </li> ends a preceding sibling, not an outer list item's scope.
            if let Some(index) = self
                .elements
                .iter()
                .rposition(|element| matches!(element.tag.as_str(), "li" | "ul" | "ol" | "menu"))
                .filter(|&index| self.elements[index].tag == "li")
            {
                self.finish(index);
            }
        }
        let hidden = self.elements.last().is_some_and(|element| element.hidden)
            || hidden(tag)
            || matches!(name, "template" | "svg" | "math" | "object")
            || matches!(name, "details" | "dialog") && attribute(tag, "open").is_none();
        let kind = match name {
            "script" => Some(RawKind::ScriptData),
            "title" | "textarea" => Some(RawKind::Rcdata),
            "style" | "xmp" | "iframe" | "noembed" | "noframes" | "noscript" => {
                Some(RawKind::Rawtext)
            }
            _ => None,
        };
        if let Some(kind) = kind {
            let json = name == "script"
                && !hidden
                && !tag.self_closing
                && attribute(tag, "src").is_none()
                && attribute(tag, "type")
                    .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/ld+json"));
            self.raw = Some((name.to_owned(), json.then(String::new)));
            return TokenSinkResult::RawData(kind);
        }
        if name == "plaintext" {
            self.overflow = true;
            return TokenSinkResult::Plaintext;
        }
        if self.overflow {
            return TokenSinkResult::Continue;
        }
        if name == "base"
            && !hidden
            && let Some(href) = attribute(tag, "href")
        {
            if self.base.is_some() || !safe_reference(href) {
                self.overflow = true;
            } else {
                self.base = Some(href.to_owned());
            }
        }
        if name == "meta"
            && !hidden
            && self.has("head")
            && let Some(content) = attribute(tag, "content").filter(|content| content.len() <= 256)
        {
            if attribute(tag, "name").is_some_and(|name| name.eq_ignore_ascii_case("publisher")) {
                if self.publishers.len() == 4 {
                    self.overflow = true;
                } else {
                    self.publishers.push(content.to_owned());
                }
            }
            if attribute(tag, "property")
                .is_some_and(|name| name.eq_ignore_ascii_case("article:published_time"))
            {
                if self.dates.len() == 4 {
                    self.overflow = true;
                } else {
                    self.dates.push(content.to_owned());
                }
            }
        }
        let visible = !hidden && self.has("body");
        let primary_content = visible
            && !quoted_markup(name)
            && !self.elements.iter().any(|element| {
                quoted_markup(&element.tag)
                    || matches!(element.tag.as_str(), "aside" | "footer" | "nav" | "form")
            });
        if visible && name == "main" {
            self.visible_mains += 1;
        }
        if visible && (block(name) || quoted_markup(name)) {
            for element in &mut self.elements {
                if let Some((kind, capture)) = element.capture.as_mut()
                    && (matches!(kind, CaptureKind::Passage) || quoted_markup(name))
                {
                    capture.nested = true;
                }
            }
        }
        if primary_content
            && name == "time"
            && attribute(tag, "itemprop") == Some("datePublished")
            && let Some(date) = attribute(tag, "datetime")
        {
            if self.dates.len() >= 4 || date.len() > 128 {
                self.overflow = true;
            } else {
                self.dates.push(date.to_owned());
            }
        }
        let capture = match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if primary_content => {
                Some(CaptureKind::Heading(name.as_bytes()[1] - b'0'))
            }
            "a" if primary_content => {
                let brand = self.has("header");
                let in_passage = self.elements.iter().any(|element| {
                    element
                        .capture
                        .as_ref()
                        .is_some_and(|(kind, _)| matches!(kind, CaptureKind::Passage))
                });
                attribute(tag, "href")
                    .filter(|_| brand || in_passage)
                    .map(|href| CaptureKind::Link {
                        href: href.to_owned(),
                        brand,
                    })
            }
            "p" | "li" | "dd" if primary_content => Some(CaptureKind::Passage),
            _ => None,
        };
        if visible && name == "br" {
            self.capture_text(" ");
        }
        if !void(name) {
            if self.elements.len() == MAX_TAG_DEPTH {
                self.overflow = true;
            } else {
                // In HTML a self-closing slash on an ordinary element does not close it.
                self.elements.push(Element {
                    tag: name.to_owned(),
                    hidden,
                    capture: capture.map(|kind| (kind, Capture::default())),
                    headings: (matches!(name, "body" | "main" | "section" | "article") && !hidden)
                        .then(Vec::new),
                });
            }
        }
        TokenSinkResult::Continue
    }
}

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        let mut state = self.0.borrow_mut();
        match token {
            TagToken(tag) if tag.kind == StartTag => return state.start(&tag),
            TagToken(tag) if tag.kind == EndTag => {
                if state
                    .raw
                    .as_ref()
                    .is_some_and(|(name, _)| tag.name.as_ref() == name)
                {
                    if let Some((_, Some(json))) = state.raw.take() {
                        if state.scripts.len() == MAX_SCRIPTS {
                            state.overflow = true;
                        } else {
                            state.scripts.push(json);
                        }
                    }
                } else if state.raw.is_none() {
                    state.closed(tag.name.as_ref());
                }
            }
            CharacterTokens(text) => {
                if let Some((_, json)) = state.raw.as_mut() {
                    if let Some(json) = json {
                        json.push_str(&text);
                    }
                } else {
                    state.capture_text(&text);
                }
            }
            Token::NullCharacterToken => state.overflow = true,
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

fn read_html(html: &str) -> Result<State, ReadError> {
    let queue = BufferQueue::default();
    queue.push_back(StrTendril::from(html));
    let tokenizer = Tokenizer::new(Sink::default(), TokenizerOpts::default());
    let _ = tokenizer.feed(&queue);
    tokenizer.end();
    let mut state = tokenizer.sink.0.into_inner();
    if state.overflow || state.raw.is_some() {
        return Err(ReadError::UnsupportedContent);
    }
    state.finish(0);
    if state.overflow {
        return Err(ReadError::UnsupportedContent);
    }
    Ok(state)
}

// JSON-LD terms must have a single value at each object key. A default JSON
// object deserializer can otherwise silently replace the first assertion.
struct StrictJson(Value);

pub(super) fn unique_json(bytes: &[u8]) -> Option<Value> {
    serde_json::from_slice::<StrictJson>(bytes)
        .ok()
        .map(|json| json.0)
}

impl<'de> Deserialize<'de> for StrictJson {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(StrictVisitor)
    }
}

struct StrictVisitor;

impl<'de> Visitor<'de> for StrictVisitor {
    type Value = StrictJson;

    fn expecting(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str("JSON without duplicate object keys")
    }

    fn visit_bool<E: Error>(self, value: bool) -> Result<Self::Value, E> {
        Ok(StrictJson(Value::from(value)))
    }

    fn visit_i64<E: Error>(self, value: i64) -> Result<Self::Value, E> {
        Ok(StrictJson(Value::from(value)))
    }

    fn visit_u64<E: Error>(self, value: u64) -> Result<Self::Value, E> {
        Ok(StrictJson(Value::from(value)))
    }

    fn visit_f64<E: Error>(self, value: f64) -> Result<Self::Value, E> {
        Ok(StrictJson(Value::from(value)))
    }

    fn visit_str<E: Error>(self, value: &str) -> Result<Self::Value, E> {
        Ok(StrictJson(Value::from(value)))
    }

    fn visit_unit<E: Error>(self) -> Result<Self::Value, E> {
        Ok(StrictJson(Value::Null))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut source: A) -> Result<Self::Value, A::Error> {
        let mut values = Vec::new();
        while let Some(StrictJson(value)) = source.next_element()? {
            values.push(value);
        }
        Ok(StrictJson(Value::Array(values)))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut source: A) -> Result<Self::Value, A::Error> {
        let mut values = Map::new();
        while let Some((key, StrictJson(value))) = source.next_entry::<String, StrictJson>()? {
            if values.insert(key, value).is_some() {
                return Err(Error::custom("duplicate object key"));
            }
        }
        Ok(StrictJson(Value::Object(values)))
    }
}

fn schema_context(value: &Value) -> bool {
    fn schema(value: &Value) -> bool {
        matches!(
            value.as_str(),
            Some(
                "https://schema.org"
                    | "http://schema.org"
                    | "https://schema.org/"
                    | "http://schema.org/"
            )
        )
    }
    schema(value)
        || value
            .as_array()
            .is_some_and(|items| !items.is_empty() && items.iter().all(schema))
}

fn schema_type(value: &Value, types: &[&str]) -> bool {
    let known = |value: &Value| {
        value.as_str().is_some_and(|value| {
            let name = value
                .strip_prefix("https://schema.org/")
                .or_else(|| value.strip_prefix("http://schema.org/"))
                .unwrap_or(value);
            types.contains(&name)
        })
    };
    value.get("@type").is_some_and(|kind| {
        known(kind)
            || kind
                .as_array()
                .is_some_and(|values| values.iter().any(known))
    })
}

fn collect_nodes<'a>(
    value: &'a Value,
    inherited: bool,
    depth: usize,
    nodes: &mut Vec<&'a Value>,
) -> Result<(), ReadError> {
    if nodes.len() >= 128 || depth > 8 {
        return Err(ReadError::UnsupportedContent);
    }
    if let Some(items) = value.as_array() {
        for item in items {
            collect_nodes(item, inherited, depth + 1, nodes)?;
        }
    } else if value.is_object() {
        let context = value.get("@context").map_or(inherited, schema_context);
        if context {
            nodes.push(value);
        }
        if let Some(graph) = value.get("@graph") {
            collect_nodes(graph, context, depth + 1, nodes)?;
        }
    }
    Ok(())
}

fn same_site(value: &str, page: &Url) -> Option<Url> {
    if !safe_reference(value) {
        return None;
    }
    let parsed = checked_url(page.join(value).ok()?.as_str())?;
    (parsed.origin() == page.origin()).then_some(parsed)
}

fn exact_field(value: &str, max: usize) -> Option<String> {
    let clean = clean_text(value, max)?;
    (clean == value && !value.contains(['<', '>'])).then_some(clean)
}

fn within_authority(page: &Url, official: &Url) -> bool {
    let authority = official.path().trim_end_matches('/');
    page.path() == authority
        || page
            .path()
            .strip_prefix(authority)
            .is_some_and(|part| part.starts_with('/'))
}

fn optional_identity(value: &Value, key: &str, max: usize) -> Result<Option<String>, ReadError> {
    value
        .get(key)
        .map(|value| {
            value
                .as_str()
                .and_then(|value| exact_field(value, max))
                .ok_or(ReadError::Unattributable)
        })
        .transpose()
}

fn organization_identifier(value: &Value) -> Result<Option<String>, ReadError> {
    let Some(value) = value.get("identifier") else {
        return Ok(None);
    };
    if let Some(identifier) = value.as_str() {
        return exact_field(identifier, 256)
            .map(Some)
            .ok_or(ReadError::Unattributable);
    }
    if !schema_type(value, &["PropertyValue"]) {
        return Err(ReadError::Unattributable);
    }
    let source = optional_identity(value, "propertyID", 80)?.ok_or(ReadError::Unattributable)?;
    let identifier = optional_identity(value, "value", 256)?.ok_or(ReadError::Unattributable)?;
    exact_field(&format!("{source}: {identifier}"), 256)
        .map(Some)
        .ok_or(ReadError::Unattributable)
}

#[derive(Eq, PartialEq)]
struct Organization {
    name: String,
    official: Url,
    id: Option<Url>,
    identifier: Option<String>,
    jurisdiction: Option<String>,
    legal_name: Option<String>,
    departments: Vec<String>,
}

fn departments(organization: &Value) -> Result<Vec<String>, ReadError> {
    let Some(value) = organization.get("department") else {
        return Ok(Vec::new());
    };
    let entries = value
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(value));
    if entries.len() > 16 {
        return Err(ReadError::Unattributable);
    }
    entries
        .iter()
        .map(|entry| {
            if !schema_type(entry, &["Organization"]) {
                return Err(ReadError::Unattributable);
            }
            optional_identity(entry, "name", 256)?.ok_or(ReadError::Unattributable)
        })
        .collect()
}

fn organization(value: &Value, page: &Url) -> Result<Organization, ReadError> {
    let name = optional_identity(value, "name", 256)?.ok_or(ReadError::Unattributable)?;
    // The Organization's website supplies the specific authority. Its own URL
    // must be absolute, and contain the selected page at a path boundary.
    let mut official = value
        .get("url")
        .and_then(Value::as_str)
        .and_then(checked_url)
        .ok_or(ReadError::Unattributable)?;
    if official.origin() != page.origin()
        || official.query().is_some()
        || official.fragment().is_some()
        || !within_authority(page, &official)
        || official.as_str().len() > 1024
    {
        return Err(ReadError::Unattributable);
    }
    let path = official.path().trim_end_matches('/').to_owned();
    if !path.is_empty() {
        // Preserve the URL library's original escaped path without encoding it a second time.
        official = checked_url(&format!(
            "{}{path}",
            official.origin().ascii_serialization()
        ))
        .ok_or(ReadError::Unattributable)?;
    }
    let id = value
        .get("@id")
        .map(|id| {
            id.as_str()
                .and_then(|id| same_site(id, page))
                .filter(|id| within_authority(id, &official))
                .ok_or(ReadError::Unattributable)
        })
        .transpose()?;
    Ok(Organization {
        name,
        official,
        id,
        identifier: organization_identifier(value)?,
        jurisdiction: optional_identity(value, "jurisdiction", 128)?,
        legal_name: optional_identity(value, "legalName", 256)?,
        departments: departments(value)?,
    })
}

fn publisher_matches(value: &Value, company: &Organization, page: &Url) -> bool {
    let reference = |value: &Value| {
        value
            .as_str()
            .and_then(|value| same_site(value, page))
            .as_ref()
            == company.id.as_ref()
            && company.id.is_some()
    };
    if value.is_string() {
        return reference(value);
    }
    let id = value.get("@id");
    let name = value.get("name");
    let website = value.get("url");
    let identifier_agrees = value.get("identifier").is_none()
        || organization_identifier(value)
            .ok()
            .flatten()
            .is_some_and(|id| company.identifier.as_ref() == Some(&id));
    let jurisdiction_agrees = value.get("jurisdiction").is_none()
        || optional_identity(value, "jurisdiction", 128)
            .ok()
            .flatten()
            .is_some_and(|jurisdiction| company.jurisdiction.as_ref() == Some(&jurisdiction));
    let legal_name_agrees = value.get("legalName").is_none()
        || optional_identity(value, "legalName", 256)
            .ok()
            .flatten()
            .is_some_and(|name| company.legal_name.as_deref().unwrap_or(&company.name) == name);

    (id.is_some() || name.is_some() && website.is_some())
        && identifier_agrees
        && jurisdiction_agrees
        && legal_name_agrees
        && id.is_none_or(reference)
        && name.is_none_or(|name| name.as_str() == Some(company.name.as_str()))
        && website.is_none_or(|url| {
            url.as_str().and_then(checked_url).is_some_and(|url| {
                url.origin() == company.official.origin()
                    && url.query().is_none()
                    && url.fragment().is_none()
                    && url.path().trim_end_matches('/')
                        == company.official.path().trim_end_matches('/')
            })
        })
}

fn page_node(value: &Value, final_url: &Url) -> Result<bool, ReadError> {
    if !schema_type(
        value,
        &[
            "WebPage",
            "AboutPage",
            "ContactPage",
            "CollectionPage",
            "ProfilePage",
        ],
    ) {
        return Ok(false);
    }
    let references: Vec<_> = ["url", "@id"]
        .iter()
        .filter_map(|key| value.get(key))
        .map(|value| {
            let name = value.as_str().filter(|name| safe_reference(name))?;
            let mut document = final_url.join(name).ok()?;
            // A JSON-LD page identifier can use a local fragment, but it never
            // becomes an outbound URL or a retained public navigation target.
            document.set_fragment(None);
            checked_url(document.as_str())
        })
        .collect();
    if references
        .iter()
        .any(|reference| reference.as_ref() == Some(final_url))
    {
        if references
            .iter()
            .all(|reference| reference.as_ref() == Some(final_url))
        {
            return Ok(true);
        }
        return Err(ReadError::Unattributable);
    }
    if (value.get("publisher").is_some() || value.get("datePublished").is_some())
        && (references.is_empty() || references.iter().any(Option::is_none))
    {
        return Err(ReadError::Unattributable);
    }
    Ok(false)
}

fn publisher_date(value: &str) -> Option<String> {
    let date = exact_field(value, 128)?;
    (date.len() == 10 && chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").is_ok()
        || chrono::DateTime::parse_from_rfc3339(&date).is_ok())
    .then_some(date)
}

fn passage_scope<'a>(
    passage: &Passage,
    company: &'a Organization,
    brand: bool,
) -> Option<Option<&'a str>> {
    let mut matched = false;
    let mut recruiting = false;
    let mut department = None;
    for heading in &passage.headings {
        if heading == &company.name {
            matched = true;
        } else if let Some(name) = company.departments.iter().find(|name| *name == heading) {
            if department.is_some_and(|previous| previous != name.as_str()) {
                return None;
            }
            department = Some(name.as_str());
        } else if channel::recruiting_heading(heading) {
            recruiting = true;
        } else {
            return None;
        }
    }
    (matched || brand && recruiting).then_some(department)
}

fn exact_type(node: &Value, kind: &str) -> bool {
    node.get("@type")
        .and_then(Value::as_str)
        .is_some_and(|value| {
            value == kind || value.strip_prefix("https://schema.org/") == Some(kind)
        })
}

fn id_reference(value: &Value) -> Option<&str> {
    let node = value.as_object()?;
    if node.len() != 1 {
        return None;
    }
    node.get("@id")?.as_str()
}

fn explicit_registration(node: &Value) -> Option<&str> {
    let identifier = node.get("identifier")?;
    let literal = if let Some(value) = identifier.as_str() {
        value
    } else {
        let fields = identifier.as_object()?;
        if fields.len() != 3 || !exact_type(identifier, "PropertyValue") {
            return None;
        }
        fields.get("propertyID")?.as_str()?;
        fields.get("value")?.as_str()?
    };
    (!literal.contains([':', '/', '\\', '@', '#', '?', '%'])
        && !dns_name(&literal.to_ascii_lowercase())
        && literal.parse::<std::net::IpAddr>().is_err())
    .then_some(literal)
}

fn exact_anchor(node: &str, authority: &str) -> bool {
    node.split_once('#').is_some_and(|(address, fragment)| {
        address == authority
            && !fragment.is_empty()
            && fragment.len() <= 128
            && fragment
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    })
}

fn redeclares_node(object: &Map<String, Value>, declaration: &Value, page: &Url) -> bool {
    if object.len() <= 1 {
        return false;
    }
    let declared_id = declaration.get("@id").and_then(Value::as_str);
    object.get("@id").and_then(Value::as_str).is_some_and(|id| {
        Some(id) == declared_id
            || page
                .join(id)
                .is_ok_and(|resolved| Some(resolved.as_str()) == declared_id)
    })
}

fn unambiguous_declarations(
    value: &Value,
    company_node: &Value,
    job_node: &Value,
    page: &Url,
) -> bool {
    if let Some(object) = value.as_object() {
        let is_company = std::ptr::eq(value, company_node);
        let is_job = std::ptr::eq(value, job_node);
        if (!is_company
            && (schema_type(value, &["Organization"])
                || redeclares_node(object, company_node, page)))
            || (!is_job
                && (schema_type(value, &["JobPosting"]) || redeclares_node(object, job_node, page)))
            || object.get("@context").is_some_and(|context| {
                !matches!(
                    context.as_str(),
                    Some("https://schema.org" | "https://schema.org/")
                )
            })
            || object.keys().any(|key| {
                key.contains([':', '/', '#'])
                    || key.starts_with('@')
                        && !matches!(key.as_str(), "@context" | "@graph" | "@type" | "@id")
            })
        {
            return false;
        }
        return object
            .values()
            .all(|child| unambiguous_declarations(child, company_node, job_node, page));
    }
    value.as_array().is_none_or(|items| {
        items
            .iter()
            .all(|child| unambiguous_declarations(child, company_node, job_node, page))
    })
}

fn opening_fields(
    scripts: &[Value],
    nodes: &[&Value],
    company_node: &Value,
    company: &Organization,
    page: &Url,
) -> Option<(String, String)> {
    let authority = company_node.get("url")?.as_str()?;
    let company_id = company_node.get("@id")?.as_str()?;
    let registration = explicit_registration(company_node)?;
    if !exact_type(company_node, "Organization")
        || !canonical_page(authority)
        || !exact_anchor(company_id, authority)
        || company.id.as_ref()?.as_str() != company_id
        || company.identifier.is_none()
        || registration.eq_ignore_ascii_case(&company.name)
        || company
            .legal_name
            .as_ref()
            .is_some_and(|name| registration.eq_ignore_ascii_case(name))
        || company_node.get("@graph").is_some()
        || nodes.iter().any(|node| {
            schema_type(
                node,
                &[
                    "AboutPage",
                    "ContactPage",
                    "ProfilePage",
                    "CollectionPage",
                    "SearchResultsPage",
                    "ItemList",
                ],
            )
        })
    {
        return None;
    }
    let job = nodes
        .iter()
        .copied()
        .find(|node| schema_type(node, &["JobPosting"]))?;
    if !exact_type(job, "JobPosting")
        || job.get("@graph").is_some()
        || id_reference(job.get("hiringOrganization")?)? != company_id
        || job.get("@id").is_some_and(|id| {
            id.as_str()
                .is_none_or(|id| id != page.as_str() && !exact_anchor(id, page.as_str()))
        })
        || !scripts
            .iter()
            .all(|value| unambiguous_declarations(value, company_node, job, page))
    {
        return None;
    }
    let target_page = job.get("mainEntityOfPage")?;
    if target_page.as_str().or_else(|| id_reference(target_page))? != page.as_str() {
        return None;
    }
    let title = exact_field(job.get("title")?.as_str()?, 256)?;
    let board = job.get("url")?.as_str()?;
    canonical_job(board).then(|| (board.to_owned(), title))
}

#[cfg(test)]
pub(super) fn parse_page(
    bytes: &[u8],
    source_url: &str,
    final_url: &Url,
    observed_at: i64,
) -> Result<CompanyObservation, ReadError> {
    parse_observed_page(bytes, source_url, final_url, observed_at, false)
        .map(|(observation, _)| observation)
}

pub(super) fn parse_observed_page(
    bytes: &[u8],
    source_url: &str,
    final_url: &Url,
    observed_at: i64,
    with_opening: bool,
) -> Result<(CompanyObservation, Option<CompanyJob>), ReadError> {
    let html = std::str::from_utf8(bytes).map_err(|_| ReadError::UnsupportedContent)?;
    let mut state = read_html(html)?;
    // Relative evidence is interpreted only against the acquired document.
    // A site-declared replacement base must never redirect that interpretation.
    if state
        .base
        .as_deref()
        .is_some_and(|base| same_site(base, final_url).as_ref() != Some(final_url))
    {
        return Err(ReadError::Unattributable);
    }

    let scripts: Vec<_> = state
        .scripts
        .iter()
        .map(|script| super::unique_json(script.as_bytes()).ok_or(ReadError::Unattributable))
        .collect::<Result<_, _>>()?;
    let mut nodes = Vec::new();
    for script in &scripts {
        collect_nodes(script, false, 0, &mut nodes)?;
    }
    let mut companies = nodes
        .iter()
        .copied()
        .filter(|node| schema_type(node, &["Organization"]));
    let company_node = companies.next().ok_or(ReadError::Unattributable)?;
    let company = organization(company_node, final_url)?;
    for other in companies {
        if organization(other, final_url)? != company {
            return Err(ReadError::Unattributable);
        }
    }

    let mut named = state
        .identity
        .iter()
        .filter(|visible| visible.text == company.name);
    let brand = |visible: &IdentityText| {
        visible
            .href
            .as_deref()
            .and_then(|href| same_site(href, final_url))
            .is_some_and(|url| {
                url.query().is_none()
                    && url.fragment().is_none()
                    && url.path().trim_end_matches('/')
                        == company.official.path().trim_end_matches('/')
            })
    };
    let at_home =
        final_url.path().trim_end_matches('/') == company.official.path().trim_end_matches('/');
    let root_authority = company.official.path() == "/";
    let visible = named
        .clone()
        .find(|visible| visible.href.is_none() || brand(visible))
        .ok_or(ReadError::Unattributable)?;
    let named_path = company
        .id
        .as_ref()
        .filter(|id| id.path() != "/" && id.query().is_none() && within_authority(final_url, id));
    // A generic shared homepage does not bind a nested tenant. Corroborate it
    // with an exact visible brand link or an organization-specific named path.
    if root_authority && !at_home && named_path.is_none() && !named.clone().any(brand) {
        return Err(ReadError::Unattributable);
    }
    for publisher in state.publishers {
        if exact_field(&publisher, 256).as_deref() != Some(company.name.as_str()) {
            return Err(ReadError::Unattributable);
        }
    }
    for &node in &nodes {
        if !page_node(node, final_url)? {
            continue;
        }
        if node
            .get("publisher")
            .is_some_and(|value| !publisher_matches(value, &company, final_url))
        {
            return Err(ReadError::Unattributable);
        }
        if let Some(date) = node.get("datePublished") {
            state
                .dates
                .push(date.as_str().ok_or(ReadError::Unattributable)?.to_owned());
        }
    }
    let mut date = None;
    for supplied in state.dates {
        let supplied = publisher_date(&supplied).ok_or(ReadError::Unattributable)?;
        if date.as_ref().is_some_and(|previous| previous != &supplied) {
            return Err(ReadError::Unattributable);
        }
        date = Some(supplied);
    }
    let brand_owned = named.any(brand);
    let mut passages = state
        .passages
        .iter()
        .filter(|passage| state.visible_mains == 0 || passage.in_main)
        .filter_map(|passage| {
            passage_scope(passage, &company, brand_owned).map(|scope| (passage, scope))
        })
        .peekable();
    // Generic contacts and other official text remain evidence even when
    // they establish no unsolicited application channel.
    let first_excerpt = passages.peek().map(|(passage, _)| passage.text.as_str());
    let fallback = first_excerpt.unwrap_or(&visible.text).to_owned();
    let evidence = if state.visible_mains <= 1 {
        channel::from_passages(passages, final_url)
    } else {
        None
    };
    let excerpt = evidence
        .as_ref()
        .map(|channel| channel.excerpt.clone())
        .unwrap_or(fallback);
    let corroboration = format!(
        "Structured Organization website {} with visible company identity {}",
        company.official, visible.text
    );
    let opening = if with_opening
        && !at_home
        && source_url == final_url.as_str()
        && canonical_page(source_url)
    {
        opening_fields(&scripts, &nodes, company_node, &company, final_url)
    } else {
        None
    };
    let identifier = company.identifier.or_else(|| {
        company
            .id
            .as_ref()
            .and_then(|id| exact_field(id.as_str(), 256))
    });
    let qualifier = if !root_authority {
        Some(exact_field(company.official.path(), 256).ok_or(ReadError::Unattributable)?)
    } else if let Some(path) = named_path {
        Some(exact_field(path.path(), 256).ok_or(ReadError::Unattributable)?)
    } else {
        identifier.clone()
    };
    let proof = CompanyIdentityProof {
        version: 1,
        name: company.name.clone(),
        official_domain: company
            .official
            .host_str()
            .ok_or(ReadError::Unattributable)?
            .to_owned(),
        qualifier,
        publisher: company.name.clone(),
        source_authority: company.official.to_string(),
        jurisdiction: company.jurisdiction,
        organization_identifier: identifier,
        corroboration: exact_field(&corroboration, 4096).ok_or(ReadError::Unattributable)?,
    };
    let observation = CompanyObservation {
        source_url: source_url.to_owned(),
        final_url: final_url.to_string(),
        publisher: company.name,
        observed_at,
        publisher_date: date,
        excerpt,
        source_body_digest: Sha256::digest(bytes).into(),
        source_proof: proof,
        channel: evidence,
    };
    let opening = opening.map(|(board_url, title)| CompanyJob {
        observation: observation.clone(),
        board_url,
        title,
    });
    Ok((observation, opening))
}
