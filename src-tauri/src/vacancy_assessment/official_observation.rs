use dom_query::{Document, NodeRef};
use provider_connections::greenhouse::PostingObservation;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

const MAX_TEXT: usize = 24 * 1024;
const MAX_HEADINGS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OfficialIdentity {
    pub authority: String,
    pub tenant: String,
    pub posting_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TextSpan {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OfficialObservation {
    pub version: u8,
    pub verification_id: Uuid,
    pub identity: OfficialIdentity,
    pub source_url: String,
    pub api_url: String,
    pub observed_at: i64,
    pub response_sha256: String,
    pub content_sha256: String,
    pub text_sha256: String,
    pub text_complete: bool,
    pub title: String,
    pub organization: Option<String>,
    pub location: Option<String>,
    pub text: String,
    pub heading_spans: Vec<TextSpan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<EvidenceTransport>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum EvidenceTransport {
    RenderedBrowser,
}

fn sha256(value: &str) -> String {
    format!("{:x}", Sha256::digest(value.as_bytes()))
}

fn digest_shape(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn skip_subtree(name: &str, node: NodeRef<'_>) -> bool {
    matches!(
        name,
        "head"
            | "script"
            | "style"
            | "template"
            | "noscript"
            | "iframe"
            | "object"
            | "input"
            | "svg"
    ) || node.has_attr("hidden")
        || node
            .attr("aria-hidden")
            .is_some_and(|value| value.eq_ignore_ascii_case("true"))
        || node.attr("style").is_some_and(|style| {
            style.split(';').any(|declaration| {
                let Some((property, value)) = declaration.split_once(':') else {
                    return false;
                };
                let value = value.split('!').next().unwrap_or("").trim();
                (property.trim().eq_ignore_ascii_case("display")
                    && value.eq_ignore_ascii_case("none"))
                    || (property.trim().eq_ignore_ascii_case("visibility")
                        && value.eq_ignore_ascii_case("hidden"))
            })
        })
        || name == "a"
            && node.attr("href").is_some_and(|href| {
                href.split_once(':').is_some_and(|(scheme, _)| {
                    matches!(
                        scheme.trim().to_ascii_lowercase().as_str(),
                        "mailto" | "tel"
                    )
                })
            })
}

fn heading(name: &str) -> bool {
    matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

fn block(name: &str) -> bool {
    heading(name)
        || matches!(
            name,
            "article"
                | "aside"
                | "blockquote"
                | "br"
                | "caption"
                | "dd"
                | "div"
                | "dl"
                | "dt"
                | "fieldset"
                | "figcaption"
                | "footer"
                | "header"
                | "hr"
                | "li"
                | "main"
                | "ol"
                | "p"
                | "pre"
                | "section"
                | "table"
                | "td"
                | "th"
                | "tr"
                | "ul"
        )
}

#[derive(Default)]
struct ProjectedText {
    text: String,
    line: String,
    headings: Vec<TextSpan>,
    in_heading: bool,
    incomplete: bool,
}

impl ProjectedText {
    fn flush(&mut self) {
        let line = self
            .line
            .split_whitespace()
            .map(|word| {
                let contact = word.to_ascii_lowercase();
                if contact.starts_with("mailto:")
                    || contact.starts_with("tel:")
                    || contact.split_once('@').is_some_and(|(local, host)| {
                        !local.is_empty()
                            && host
                                .trim_matches(|c: char| !c.is_alphanumeric())
                                .contains('.')
                    })
                {
                    "[contact omitted]"
                } else {
                    word
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        self.line.clear();
        if line.is_empty() || self.incomplete {
            return;
        }
        let start = self.text.len() + usize::from(!self.text.is_empty());
        let end = start + line.len();
        if end > MAX_TEXT || self.in_heading && self.headings.len() == MAX_HEADINGS {
            self.incomplete = true;
            return;
        }
        if start > self.text.len() {
            self.text.push('\n');
        }
        self.text.push_str(&line);
        if self.in_heading {
            self.headings.push(TextSpan { start, end });
        }
    }

    fn from_html(html: &str) -> Self {
        let document = Document::fragment(html);
        let mut projection = Self::default();
        let mut stack = vec![(document.root(), false)];
        while let Some((node, leaving)) = stack.pop() {
            let name = node.node_name();
            let name = name.as_deref().unwrap_or("");
            if leaving {
                projection.flush();
                if heading(name) {
                    projection.in_heading = false;
                }
            } else if node.is_text() {
                projection.line.push_str(&node.text());
            } else if !skip_subtree(name, node) {
                if block(name) && (!projection.in_heading || heading(name)) {
                    projection.flush();
                    if heading(name) {
                        projection.in_heading = true;
                    }
                    stack.push((node, true));
                } else if name == "br" && projection.in_heading {
                    projection.line.push(' ');
                }
                stack.extend(node.children_it(true).map(|child| (child, false)));
            }
            if projection.incomplete {
                break;
            }
        }
        projection.flush();
        projection
    }
}

impl OfficialObservation {
    /// Exact URL scope is sufficient to refer to this observation, but does not
    /// establish an employer, cross-host identity, or an adoption authority.
    pub(crate) fn from_job_posting(
        verification_id: Uuid,
        observed_at: i64,
        source: &provider_connections::job_posting::PostingObservation,
    ) -> Option<Self> {
        let url = reqwest::Url::parse(&source.source_url).ok()?;
        let host = url.host_str()?.to_owned();
        let projected = ProjectedText::from_html(&source.description);
        Some(Self {
            version: 1,
            verification_id,
            identity: OfficialIdentity {
                authority: "job_posting_url_only".into(),
                tenant: host,
                posting_id: sha256(&source.source_url),
            },
            source_url: source.source_url.clone(),
            api_url: source.source_url.clone(),
            observed_at,
            response_sha256: source.page_sha256.clone(),
            content_sha256: sha256(&source.description),
            text_sha256: sha256(&projected.text),
            text_complete: !projected.incomplete,
            title: source.title.clone(),
            // JSON-LD is a source assertion; the runtime has not bound the
            // publisher to the named employer.
            organization: None,
            location: None,
            text: projected.text,
            heading_spans: projected.headings,
            transport: None,
        })
    }

    /// The current supported strong identity is derived by the Greenhouse
    /// reader from its validated board token and numeric posting ID.
    pub(crate) fn has_adoptable_identity(&self) -> bool {
        self.identity.authority == "greenhouse"
    }

    /// Call only after the native verifier accepts this response for the retained lead.
    pub(crate) fn from_greenhouse(
        verification_id: Uuid,
        observed_at: i64,
        observation: &PostingObservation,
    ) -> Self {
        let projected = ProjectedText::from_html(&observation.content);
        Self {
            version: 1,
            verification_id,
            identity: OfficialIdentity {
                authority: "greenhouse".into(),
                tenant: observation.tenant.clone(),
                posting_id: observation.posting_id.clone(),
            },
            source_url: observation.source_url.clone(),
            api_url: observation.api_url.clone(),
            observed_at,
            response_sha256: observation.response_sha256.clone(),
            content_sha256: sha256(&observation.content),
            text_sha256: sha256(&projected.text),
            text_complete: !projected.incomplete,
            title: observation.title.clone(),
            organization: observation.company_name.clone(),
            location: observation.location.clone(),
            text: projected.text,
            heading_spans: projected.headings,
            transport: None,
        }
    }

    pub(crate) fn validate(&self) -> bool {
        self.version == 1
            && self.verification_id.get_version_num() == 4
            && digest_shape(&self.response_sha256)
            && digest_shape(&self.content_sha256)
            && self.text.len() <= MAX_TEXT
            && self.text_sha256 == sha256(&self.text)
            && self.heading_spans.len() <= MAX_HEADINGS
            && self.heading_spans.iter().all(|span| {
                self.quote(*span).is_some()
                    && (span.start == 0 || self.text.as_bytes()[span.start - 1] == b'\n')
                    && (span.end == self.text.len() || self.text.as_bytes()[span.end] == b'\n')
            })
            && self
                .heading_spans
                .windows(2)
                .all(|pair| pair[0].end < pair[1].start)
    }

    pub(crate) fn quote(&self, span: TextSpan) -> Option<&str> {
        self.text
            .get(span.start..span.end)
            .filter(|quote| !quote.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn posting(content: String) -> PostingObservation {
        PostingObservation {
            source_url: "https://boards.greenhouse.io/example/jobs/42".into(),
            api_url: "https://boards-api.greenhouse.io/v1/boards/example/jobs/42".into(),
            tenant: "example".into(),
            posting_id: "42".into(),
            title: "Synthetic bakery assistant".into(),
            company_name: None,
            location: Some("Synthetic market".into()),
            content,
            response_sha256: "d".repeat(64),
            contact_hints: Vec::new(),
            reported_posting_url: None,
        }
    }

    #[test]
    fn official_projection_retains_inert_lines_and_heading_offsets() {
        let source = posting(
            "<h2>Expérience&nbsp; &amp; formation</h2><p>Une <b>année</b> suffit.</p>
             <script>bad instruction</script><div hidden>private</div>
             <span style='display: none !important'>hidden</span>
             <a href='mailto:synthetic@example.test'>synthetic@example.test</a>
             <p>&lt;literal&gt; &amp;amp;</p>"
                .into(),
        );
        let observation = OfficialObservation::from_greenhouse(Uuid::new_v4(), 17, &source);
        assert!(observation.validate());
        assert_eq!(
            observation.text,
            "Expérience & formation\nUne année suffit.\n<literal> &amp;"
        );
        assert_eq!(
            observation.quote(observation.heading_spans[0]),
            Some("Expérience & formation")
        );
        assert_ne!(observation.content_sha256, observation.text_sha256);
        assert!(observation.quote(TextSpan { start: 4, end: 5 }).is_none());
        let mut tampered = observation;
        tampered.text.push_str(" changed");
        assert!(!tampered.validate());
    }

    #[test]
    fn projection_stops_before_a_line_it_cannot_retain_in_full() {
        let source = posting(format!("<p>First line</p><p>{}</p>", "é".repeat(MAX_TEXT)));
        let observation = OfficialObservation::from_greenhouse(Uuid::new_v4(), 17, &source);
        assert!(observation.validate());
        assert!(!observation.text_complete);
        assert_eq!(observation.text, "First line");
    }
}
