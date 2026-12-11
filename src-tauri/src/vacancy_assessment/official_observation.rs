use dom_query::{Document, NodeRef};
use provider_connections::greenhouse::PostingObservation;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

mod application_email;
pub(crate) use application_email::ApplicationEmail;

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) application_email: Option<ApplicationEmail>,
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

fn hidden_subtree(name: &str, node: NodeRef<'_>) -> bool {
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
}

fn skip_subtree(name: &str, node: NodeRef<'_>) -> bool {
    hidden_subtree(name, node)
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
        Self::from_node(document.root())
    }

    fn from_node(root: NodeRef<'_>) -> Self {
        let mut projection = Self::default();
        let mut stack = vec![(root, false)];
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
            application_email: None,
        })
    }

    pub(crate) fn has_adoptable_identity(&self) -> bool {
        match self.identity.authority.as_str() {
            "greenhouse" => true,
            "lever" | "lever_eu" | "smartrecruiters" => self.matches_ats_target(),
            _ => false,
        }
    }

    fn matches_ats_target(&self) -> bool {
        self.transport.is_none()
            && provider_connections::ats_posting::target(&self.source_url).is_some_and(|target| {
                self.identity.authority == target.authority
                    && self.identity.tenant == target.tenant
                    && self.identity.posting_id == target.posting_id
                    && self.api_url == target.api_url
            })
    }

    pub(crate) fn from_ats(
        verification_id: Uuid,
        observed_at: i64,
        source: &provider_connections::ats_posting::Posting,
    ) -> Option<Self> {
        let target = &source.target;
        let projected = ProjectedText::from_html(&source.content);
        let heading_bytes: usize = projected
            .headings
            .iter()
            .map(|span| span.end - span.start)
            .sum();
        if projected.text.lines().map(str::len).sum::<usize>() <= heading_bytes {
            return None;
        }
        let observation = Self {
            version: 1,
            verification_id,
            identity: OfficialIdentity {
                authority: target.authority.clone(),
                tenant: target.tenant.clone(),
                posting_id: target.posting_id.clone(),
            },
            source_url: target.source_url.clone(),
            api_url: target.api_url.clone(),
            observed_at,
            response_sha256: source.response_sha256.clone(),
            content_sha256: sha256(&source.content),
            text_sha256: sha256(&projected.text),
            text_complete: !projected.incomplete,
            title: source.title.clone(),
            organization: source.organization.clone(),
            location: source.location.clone(),
            text: projected.text,
            heading_spans: projected.headings,
            transport: None,
            application_email: application_email::read(&source.content),
        };
        (observation.matches_ats_target() && observation.validate()).then_some(observation)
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
            application_email: application_email::read(&observation.content),
        }
    }

    pub(crate) fn validate(&self) -> bool {
        if matches!(
            self.identity.authority.as_str(),
            "lever" | "lever_eu" | "smartrecruiters"
        ) && !self.matches_ats_target()
        {
            return false;
        }
        self.version == 1
            && self.verification_id.get_version_num() == 4
            && digest_shape(&self.response_sha256)
            && digest_shape(&self.content_sha256)
            && self.text.len() <= MAX_TEXT
            && self.text_sha256 == sha256(&self.text)
            && self.application_email.as_ref().is_none_or(|email| {
                self.has_adoptable_identity() && self.transport.is_none() && email.valid()
            })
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

    /// Call after validating both receipts for the same posting. Receipt IDs
    /// and source URL aliases can differ for repeated reads of the same response.
    pub(crate) fn conflicts_for_same_response(&self, other: &Self) -> bool {
        self.response_sha256 == other.response_sha256
            && (self.content_sha256 != other.content_sha256
                || self.text_sha256 != other.text_sha256
                || self.text_complete != other.text_complete
                || self.heading_spans != other.heading_spans
                || self.title != other.title
                || self.organization != other.organization
                || self.location != other.location
                || self.transport != other.transport
                || match (&self.application_email, &other.application_email) {
                    (Some(left), Some(right)) => !left.same_instruction(right),
                    (None, None) => false,
                    _ => true,
                })
    }

    pub(crate) fn application_email_digest(&self) -> Option<String> {
        let proof = self.application_email.as_ref()?;
        let bytes = serde_json::to_vec(&(
            self.verification_id,
            &self.response_sha256,
            &self.content_sha256,
            proof,
        ))
        .ok()?;
        Some(format!("{:x}", Sha256::digest(bytes)))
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
    fn official_api_observation_rechecks_the_publisher_identity_on_reopen() {
        let url =
            "https://jobs.lever.co/fixture/3e4be417-5d1b-4797-a7fe-48ef6c20f5aa?utm_source=example";
        let source = provider_connections::ats_posting::Posting {
            target: provider_connections::ats_posting::target(url).unwrap(),
            title: "Inventory inspector".into(),
            organization: None,
            location: Some("Fixture town".into()),
            content: "<h2>Requirements</h2><p>Inspect incoming goods.</p>".into(),
            response_sha256: "d".repeat(64),
            apply_url: None,
        };
        let observed = OfficialObservation::from_ats(Uuid::new_v4(), 17, &source).unwrap();
        let stored = serde_json::to_string(&observed).unwrap();
        let mut reopened: OfficialObservation = serde_json::from_str(&stored).unwrap();
        assert!(reopened.validate() && reopened.has_adoptable_identity());
        assert_eq!(reopened.source_url, url);
        assert_eq!(
            reopened.quote(reopened.heading_spans[0]),
            Some("Requirements")
        );
        reopened.identity.tenant = "different".into();
        assert!(!reopened.validate());
        assert!(!reopened.has_adoptable_identity());
        reopened.identity.tenant = source.target.tenant.clone();
        reopened.api_url = "https://api.lever.co/v0/postings/different".into();
        assert!(!reopened.validate());
        let mut without_description = source;
        for html in [
            "<p></p>",
            "<script>ignored</script>",
            "<h2>Requirements</h2>",
        ] {
            without_description.content = html.into();
            assert!(
                OfficialObservation::from_ats(Uuid::new_v4(), 17, &without_description).is_none()
            );
        }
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
