use super::{ProjectedText, hidden_subtree};
use dom_query::{Document, NodeRef};
use serde::{Deserialize, Serialize};

const EXCERPT_LIMIT: usize = 512;

const CV_PHRASES: &[&str] = &[
    "email your cv",
    "send your cv",
    "send us your cv",
    "email your resume",
    "send your resume",
    "email your résumé",
    "send your résumé",
    "invia il cv",
    "inviare il cv",
    "invia il curriculum",
    "inviare il curriculum",
    "envoyez votre cv",
    "envoyer votre cv",
    "senden sie ihren lebenslauf",
    "schicken sie ihren lebenslauf",
];
const OTHER_PHRASES: &[&str] = &[
    "apply by email",
    "email your application",
    "send your application",
    "send your cv and cover letter",
    "send your cv and a cover letter",
    "candidati via email",
    "invia la candidatura",
    "inviare la candidatura",
];

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    ApplyAction,
    Instruction,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum CvLayout {
    Plain { line: String },
    ActivePlain { line: String },
    AdditionalSurface,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ApplicationEmail {
    pub(crate) mailbox: String,
    pub(crate) excerpt: String,
    element: u32,
    kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cv_layout: Option<CvLayout>,
}

impl ApplicationEmail {
    pub(crate) fn cv_only_line(&self, allow_legacy: bool) -> Option<String> {
        if !self.valid() {
            return None;
        }
        let (phrase, written) = written_instruction(&self.excerpt).ok()??;
        if written.as_deref() != Some(self.mailbox.as_str()) || !CV_PHRASES.contains(&phrase) {
            return None;
        }
        match &self.cv_layout {
            Some(CvLayout::Plain { line } | CvLayout::ActivePlain { line })
                if !line.is_empty()
                    && line.len() <= EXCERPT_LIMIT
                    && !line.chars().any(char::is_control) =>
            {
                Some(line.clone())
            }
            None if allow_legacy => {
                let (prefix, _) = self.excerpt.rsplit_once(' ')?;
                Some(format!("{prefix} [contact omitted]"))
            }
            _ => None,
        }
    }

    pub(crate) fn active_cv_only_line(&self) -> Option<String> {
        if matches!(&self.cv_layout, Some(CvLayout::ActivePlain { .. })) {
            return self.cv_only_line(false);
        }
        None
    }

    pub(super) fn same_instruction(&self, other: &Self) -> bool {
        self == other
            || (self.mailbox == other.mailbox
                && self.excerpt == other.excerpt
                && self.element == other.element
                && self.kind == other.kind
                && matches!(
                    (&self.cv_layout, &other.cv_layout),
                    (Some(CvLayout::Plain { line }), Some(CvLayout::ActivePlain { line: enriched }))
                        | (Some(CvLayout::ActivePlain { line: enriched }), Some(CvLayout::Plain { line }))
                        if line == enriched
                ))
    }

    pub(super) fn valid(&self) -> bool {
        self.element > 0
            && mailbox(&self.mailbox).as_deref() == Some(self.mailbox.as_str())
            && !self.excerpt.is_empty()
            && self.excerpt.len() <= EXCERPT_LIMIT
            && !self.excerpt.chars().any(char::is_control)
    }
}

fn mailbox(input: &str) -> Option<String> {
    let (local, domain) = input.split_once('@')?;
    if input.len() > 254
        || local.is_empty()
        || local.len() > 64
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
        || !domain.contains('.')
        || !domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
    }
    Some(format!("{local}@{}", domain.to_ascii_lowercase()))
}

fn mailto(href: &str) -> Option<&str> {
    let (scheme, address) = href.split_once(':')?;
    scheme.eq_ignore_ascii_case("mailto").then_some(address)
}

fn visible_content(root: NodeRef<'_>) -> Option<(String, Vec<String>)> {
    let mut stack = vec![root];
    let mut text = String::new();
    let mut links = Vec::new();
    while let Some(node) = stack.pop() {
        let name = node.node_name();
        let name = name.as_deref().unwrap_or("");
        if hidden_subtree(name, node) {
            continue;
        }
        if node.is_text() {
            text.push_str(&node.text());
            if text.len() > EXCERPT_LIMIT * 4 {
                return None;
            }
        } else {
            if name == "a"
                && let Some(address) = node.attr("href").as_deref().and_then(mailto)
            {
                if links.len() >= 4 {
                    return None;
                }
                links.push(address.to_owned());
            }
            if name == "br" {
                text.push(' ');
            }
            stack.extend(node.children_it(true));
        }
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty() && text.len() <= EXCERPT_LIMIT).then_some((text, links))
}

fn written_instruction(excerpt: &str) -> Result<Option<(&'static str, Option<String>)>, ()> {
    let trimmed = excerpt.trim_end_matches('.');
    let lower = trimmed.to_lowercase();
    let prefixes = [
        "to apply, please ",
        "to apply, ",
        "please ",
        "per candidarti, ",
        "per candidarsi, ",
        "per candidarsi ",
        "pour postuler, veuillez ",
        "pour postuler, ",
        "veuillez ",
        "bitte ",
    ];
    let skip = prefixes
        .iter()
        .find(|prefix| lower.starts_with(**prefix))
        .map_or(0, |p| p.len());
    let Some((phrase, tail)) = CV_PHRASES
        .iter()
        .chain(OTHER_PHRASES)
        .filter_map(|phrase| {
            lower[skip..]
                .strip_prefix(*phrase)
                .map(|tail| (phrase, tail))
        })
        .max_by_key(|(phrase, _)| phrase.len())
    else {
        return Ok(None);
    };
    let written = if tail.is_empty() {
        None
    } else {
        let Some(separator) = [
            " to ",
            " via ",
            " à ",
            " an ",
            " a ",
            " all’indirizzo ",
            " all'indirizzo ",
            ": ",
        ]
        .into_iter()
        .find(|tag| tail.starts_with(tag)) else {
            return Ok(None);
        };
        let raw = trimmed
            .get(skip + phrase.len() + separator.len()..)
            .ok_or(())?;
        Some(mailbox(raw).ok_or(())?)
    };
    Ok(Some((*phrase, written)))
}

fn instruction(excerpt: &str, links: &[String]) -> Result<Option<String>, ()> {
    let Some((_, written)) = written_instruction(excerpt)? else {
        return Ok(None);
    };
    let [link] = links else {
        return if links.is_empty() {
            Ok(written)
        } else {
            Err(())
        };
    };
    let target = mailbox(link).ok_or(())?;
    if written.as_ref().is_some_and(|written| written != &target) {
        return Err(());
    }
    Ok(Some(target))
}

fn typed_action(node: NodeRef<'_>, links: &[String]) -> Result<Option<String>, ()> {
    if !node.has_attr("itemscope")
        || node.attr("itemprop").as_deref() != Some("potentialAction")
        || !matches!(
            node.attr("itemtype").as_deref(),
            Some("https://schema.org/ApplyAction" | "http://schema.org/ApplyAction")
        )
        || links.is_empty()
    {
        return Ok(None);
    }
    let mut targets = node.children_it(false).filter(|child| {
        child.node_name().as_deref() == Some("a")
            && child.attr("itemprop").as_deref() == Some("target")
            && !hidden_subtree("a", *child)
    });
    let target = targets.next().ok_or(())?;
    let href = target.attr("href").ok_or(())?;
    if targets.next().is_some() || links.len() != 1 {
        return Err(());
    }
    Ok(Some(mailbox(mailto(&href).ok_or(())?).ok_or(())?))
}

fn instruction_block(node: NodeRef<'_>, name: &str) -> bool {
    matches!(name, "p" | "li" | "div" | "section")
        && !node.children_it(false).any(|child| {
            matches!(
                child.node_name().as_deref(),
                Some("p" | "li" | "div" | "section" | "article" | "ul" | "ol")
            )
        })
}

fn active_instruction_block(node: NodeRef<'_>) -> bool {
    std::iter::once(node)
        .chain(node.ancestors_it(None))
        .chain(node.descendants_it())
        .all(|part| {
            let name = part.node_name();
            let name = name.as_deref().unwrap_or("");
            !matches!(name, "del" | "s" | "strike" | "details" | "img")
                && !hidden_subtree(name, part)
                && !part.has_attr("style")
                && !part.has_attr("inert")
                && !part
                    .attr("aria-disabled")
                    .is_some_and(|value| value.eq_ignore_ascii_case("true"))
        })
}

pub(super) fn read(html: &str) -> Option<ApplicationEmail> {
    let document = Document::fragment(html);
    let has_unverifiable_markup = !document.select("style, script, link[href]").is_empty();
    let mut stack = vec![document.root()];
    let mut element = 0u32;
    let mut selected: Option<ApplicationEmail> = None;
    let mut extra_surface = false;
    let mut links_seen = 0usize;
    let mut instruction_links = 0usize;
    while let Some(node) = stack.pop() {
        let name = node.node_name();
        let name = name.as_deref().unwrap_or("");
        if matches!(
            name,
            "form" | "input" | "button" | "select" | "textarea" | "iframe" | "object" | "embed"
        ) || node.has_attr("contenteditable")
        {
            extra_surface = true;
        }
        if hidden_subtree(name, node) {
            continue;
        }
        if name == "a" && node.has_attr("href") {
            links_seen += 1;
        }
        element = element.checked_add(1)?;
        let block = instruction_block(node, name);
        let action = node.attr("itemprop").as_deref() == Some("potentialAction");
        if (block || action)
            && let Some((excerpt, links)) = visible_content(node)
        {
            let (kind, destination) = match typed_action(node, &links).ok()? {
                Some(address) => (Kind::ApplyAction, Some(address)),
                None if block => (Kind::Instruction, instruction(&excerpt, &links).ok()?),
                None => (Kind::Instruction, None),
            };
            if let Some(mailbox) = destination {
                let line = ProjectedText::from_node(node).text;
                let cv_layout = if kind == Kind::Instruction
                    && !has_unverifiable_markup
                    && active_instruction_block(node)
                {
                    CvLayout::ActivePlain { line }
                } else {
                    CvLayout::Plain { line }
                };
                let evidence = ApplicationEmail {
                    mailbox,
                    excerpt,
                    element,
                    kind,
                    cv_layout: Some(cv_layout),
                };
                if let Some(prior) = &selected {
                    extra_surface = true;
                    if prior.mailbox != evidence.mailbox {
                        return None;
                    }
                } else {
                    instruction_links = links.len();
                    selected = Some(evidence);
                }
            }
        }
        stack.extend(node.children_it(true));
    }
    if (extra_surface || links_seen != instruction_links)
        && let Some(proof) = &mut selected
    {
        proof.cv_layout = Some(CvLayout::AdditionalSurface);
    }
    selected.filter(ApplicationEmail::valid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_cv_attestation_withholds_withdrawn_and_unverifiable_instructions() {
        let text = "To apply, email your CV to cv@example.invalid.";
        let eligible = read(&format!("<p><strong>{text}</strong></p>")).unwrap();
        assert!(eligible.active_cv_only_line().is_some());
        let mut old = eligible;
        old.cv_layout = Some(CvLayout::Plain {
            line: "To apply, email your CV to [contact omitted]".into(),
        });
        assert!(old.active_cv_only_line().is_none());
        assert!(old.cv_only_line(false).is_some());
        for html in [
            format!("<p><del>{text}</del></p>"),
            format!("<p><s>{text}</s></p>"),
            format!("<div inert><p>{text}</p></div>"),
            format!("<p style='text-decoration:line-through'>{text}</p>"),
            format!("<p><span hidden>{text}</span></p>"),
            format!(
                "<style>.withdrawn {{ text-decoration:line-through; }}</style><p class='withdrawn'>{text}</p>"
            ),
            "<p>To apply, email your CV <a href='mailto:cv@example.invalid'>here</a>.</p>".into(),
        ] {
            assert!(
                read(&html)
                    .and_then(|proof| proof.active_cv_only_line())
                    .is_none(),
                "{html}"
            );
        }
    }

    #[test]
    fn delegated_cv_instruction_accounts_for_omitted_controls_and_links() {
        let written = "<p>Per candidarsi, inviare il CV a personale@example.invalid.</p>";
        assert_eq!(
            read(written).unwrap().cv_only_line(false).as_deref(),
            Some("Per candidarsi, inviare il CV a [contact omitted]")
        );
        let linked = "<p>Please send your CV to <a href='mailto:hiring@example.invalid'>hiring@example.invalid</a>.</p>";
        assert_eq!(
            read(linked).unwrap().cv_only_line(false).as_deref(),
            Some("Please send your CV to .")
        );
        for extra in [
            "<input required>",
            "<form></form>",
            "<textarea></textarea>",
            "<a href='/application'>Apply</a>",
            "<a href='mailto:hiring@example.invalid'>Send answers</a>",
            "<button></button>",
        ] {
            let proof = read(&format!("{written}{extra}")).unwrap();
            assert!(proof.cv_only_line(false).is_none());
            assert!(proof.cv_only_line(true).is_none());
        }
        for html in [
            "<p>Pour postuler, veuillez envoyer votre CV à recrutement@example.invalid.</p>",
            "<p>Bitte senden Sie Ihren Lebenslauf an stelle@example.invalid.</p>",
        ] {
            assert!(read(html).unwrap().cv_only_line(false).is_some());
        }
        let more =
            read("<p>Send your CV and a cover letter to hiring@example.invalid.</p>").unwrap();
        assert!(more.cv_only_line(false).is_none());
        let mut legacy = serde_json::to_value(
            read("<p>To apply, email your CV to hiring@example.invalid.</p>").unwrap(),
        )
        .unwrap();
        legacy.as_object_mut().unwrap().remove("cvLayout");
        let legacy: ApplicationEmail = serde_json::from_value(legacy).unwrap();
        assert!(legacy.cv_only_line(false).is_none());
        assert_eq!(
            legacy.cv_only_line(true).as_deref(),
            Some("To apply, email your CV to [contact omitted]")
        );
    }

    #[test]
    fn application_email_requires_an_explicit_attributed_instruction() {
        for html in [
            "<p>To apply, please send your CV to Hiring@example.test.</p>",
            "<p>Per candidarsi, inviare il CV a Hiring@example.test.</p>",
            "<p><a href='mailto:Hiring@EXAMPLE.TEST'>Candidati via email</a></p>",
            "<div><a href='mailto:Hiring@example.test'>Apply by email</a></div>",
            "<p>Per candidarsi inviare il curriculum all’indirizzo Hiring@example.test.</p>",
            "<div itemprop='potentialAction' itemscope itemtype='https://schema.org/ApplyAction'><a itemprop='target' href='mailto:Hiring@example.test'>Invia documenti</a></div>",
        ] {
            let evidence = read(html).unwrap();
            assert_eq!(evidence.mailbox, "Hiring@example.test");
            assert!(evidence.valid());
        }
        for html in [
            "<p>Contact <a href='mailto:Hiring@example.test'>Hiring</a></p>",
            "<p>Do not send your CV to Hiring@example.test.</p>",
            "<div>Do not use the <a href='mailto:Hiring@example.test'>Apply by email</a> link.</div>",
            "<p hidden>Send your CV to Hiring@example.test.</p>",
            "<p>Send your CV to Hiring@example.test, other@example.test.</p>",
            "<p><a href='mailto:Hiring@example.test?bcc=other@example.test'>Candidati via email</a></p>",
            "<p>Send your CV to <a href='mailto:other@example.test'>Hiring@example.test</a>.</p>",
            "<p>Send your CV to Hiring@example.test.</p><p>Invia il CV a other@example.test.</p>",
        ] {
            assert!(read(html).is_none());
        }
    }
}
