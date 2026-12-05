//! Deterministic, inert text derived from an untrusted source field.

use html5ever::{
    tendril::StrTendril,
    tokenizer::{
        BufferQueue, CharacterTokens, EndTag, StartTag, TagToken, Token, TokenSink,
        TokenSinkResult, Tokenizer, TokenizerOpts, states::RawKind,
    },
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cell::RefCell;

const MAX_SOURCE: usize = 192 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceField {
    GreenhouseContent,
    JobPostingDescription,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NormalizationVersion {
    HtmlTextV1,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OffsetUnit {
    Utf8Bytes,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceText {
    pub version: NormalizationVersion,
    pub field: SourceField,
    pub offset_unit: OffsetUnit,
    pub sha256: String,
    pub text: String,
}

impl SourceText {
    /// Validate a byte range against this exact artifact; callers must also
    /// bind the containing observation and its source/version.
    pub fn excerpt(&self, digest: &str, start: usize, end: usize) -> Option<&str> {
        if digest != self.sha256
            || format!("{:x}", Sha256::digest(self.text.as_bytes())) != self.sha256
            || start >= end
        {
            return None;
        }
        self.text.get(start..end)
    }
}

#[derive(Default)]
struct State {
    raw_skip: Option<String>,
    template_depth: usize,
    plain_skip: bool,
    overflow: bool,
    text: String,
}
#[derive(Default)]
struct Sink(RefCell<State>);

impl TokenSink for Sink {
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
                        "script"
                            | "style"
                            | "xmp"
                            | "iframe"
                            | "noembed"
                            | "noframes"
                            | "noscript"
                            | "textarea"
                            | "title"
                    ) =>
            {
                state.raw_skip = Some(tag.name.to_string());
                let kind = match tag.name.as_ref() {
                    "script" => RawKind::ScriptData,
                    "textarea" | "title" => RawKind::Rcdata,
                    _ => RawKind::Rawtext,
                };
                return TokenSinkResult::RawData(kind);
            }
            TagToken(tag) if tag.kind == StartTag && tag.name.as_ref() == "plaintext" => {
                state.plain_skip = true;
                return TokenSinkResult::Plaintext;
            }
            TagToken(tag)
                if tag.kind == EndTag && state.raw_skip.as_deref() == Some(tag.name.as_ref()) =>
            {
                state.raw_skip = None;
            }
            TagToken(tag)
                if state.raw_skip.is_none()
                    && state.template_depth == 0
                    && !state.plain_skip
                    && matches!(
                        tag.name.as_ref(),
                        "p" | "div"
                            | "li"
                            | "br"
                            | "tr"
                            | "td"
                            | "th"
                            | "h1"
                            | "h2"
                            | "h3"
                            | "h4"
                            | "h5"
                            | "h6"
                    ) =>
            {
                state.text.push(' ');
            }
            CharacterTokens(text)
                if state.raw_skip.is_none() && state.template_depth == 0 && !state.plain_skip =>
            {
                if state.text.len().saturating_add(text.len()) > MAX_SOURCE {
                    state.overflow = true;
                } else {
                    state.text.push_str(&text);
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

fn flatten(source: &str) -> Option<String> {
    let input = BufferQueue::default();
    input.push_back(StrTendril::from(source));
    let tokenizer = Tokenizer::new(Sink::default(), TokenizerOpts::default());
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    let state = tokenizer.sink.0.into_inner();
    if state.overflow || state.raw_skip.is_some() || state.template_depth != 0 {
        return None;
    }
    Some(state.text.split_whitespace().collect::<Vec<_>>().join(" "))
}

pub(crate) fn normalize(source: &str, field: SourceField) -> Option<SourceText> {
    if source.is_empty() || source.len() > MAX_SOURCE {
        return None;
    }
    let mut text = flatten(source)?;
    if matches!(field, SourceField::GreenhouseContent)
        && (source.trim_start().starts_with("&lt;") || source.trim_start().starts_with("&LT;"))
        && text.trim_start().starts_with('<')
    {
        text = flatten(&text)?;
    }
    if text.is_empty() || text.len() > MAX_SOURCE || text.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(SourceText {
        version: NormalizationVersion::HtmlTextV1,
        field,
        offset_unit: OffsetUnit::Utf8Bytes,
        sha256: format!("{:x}", Sha256::digest(text.as_bytes())),
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yields_deterministic_unicode_text_and_byte_addressable_evidence() {
        let field = "<p>Café &amp; Zürich</p><p>Part-time</p>";
        let one = normalize(field, SourceField::JobPostingDescription).unwrap();
        let two = normalize(field, SourceField::JobPostingDescription).unwrap();
        assert_eq!(one.text, "Café & Zürich Part-time");
        assert_eq!(one.sha256, two.sha256);
        assert_eq!(one.version, NormalizationVersion::HtmlTextV1);
        let start = one.text.find("Zürich").unwrap();
        assert_eq!(
            one.excerpt(&one.sha256, start, start + "Zürich".len()),
            Some("Zürich")
        );
        assert!(
            one.excerpt("bad-digest", start, start + "Zürich".len())
                .is_none()
        );
        assert!(
            one.excerpt(&one.sha256, start + 2, start + "Zürich".len())
                .is_none()
        );
        assert_eq!(one.offset_unit, OffsetUnit::Utf8Bytes);
        let mut wire = serde_json::to_value(&one).unwrap();
        let restored: SourceText = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(
            restored.excerpt(&restored.sha256, start, start + "Zürich".len()),
            Some("Zürich")
        );
        wire["text"] = serde_json::json!("tampered");
        let tampered: SourceText = serde_json::from_value(wire).unwrap();
        assert!(tampered.excerpt(&tampered.sha256, 0, 1).is_none());
    }

    #[test]
    fn discards_scripts_styles_templates_and_refuses_no_evidence() {
        let input = "<p>Visible</p><script>SECRET_SCRIPT</script><style>SECRET_STYLE</style><template>SECRET_TEMPLATE</template><p>Content</p>";
        let text = normalize(input, SourceField::GreenhouseContent).unwrap();
        assert_eq!(text.text, "Visible Content");
        assert!(
            normalize(
                "<script>only script</script>",
                SourceField::GreenhouseContent
            )
            .is_none()
        );
        assert!(normalize("<template>unfinished", SourceField::GreenhouseContent).is_none());
    }

    #[test]
    fn encoded_greenhouse_markup_is_flattened_once_more_without_executing_scripts() {
        let input = "&lt;p&gt;Café &amp;amp; Zürich&lt;/p&gt;&lt;script&gt;SECRET&lt;/script&gt;&lt;p&gt;Stage&lt;/p&gt;";
        let text = normalize(input, SourceField::GreenhouseContent).unwrap();
        assert_eq!(text.text, "Café & Zürich Stage");
        assert!(!text.text.contains("SECRET"));
    }
}
