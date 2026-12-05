use super::hidden_subtree;
use dom_query::{Document, NodeRef};
use serde::{Deserialize, Serialize};

const EXCERPT_LIMIT: usize = 512;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    ApplyAction,
    Instruction,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ApplicationEmail {
    pub(crate) mailbox: String,
    pub(crate) excerpt: String,
    element: u32,
    kind: Kind,
}

impl ApplicationEmail {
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
            if name == "a" {
                if let Some(address) = node.attr("href").as_deref().and_then(mailto) {
                    if links.len() >= 4 {
                        return None;
                    }
                    links.push(address.to_owned());
                }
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

fn instruction(excerpt: &str, links: &[String]) -> Result<Option<String>, ()> {
    let trimmed = excerpt.trim_end_matches('.');
    let lower = trimmed.to_lowercase();
    let phrases = [
        "apply by email",
        "email your application",
        "send your application",
        "email your cv",
        "send your cv",
        "send your cv and cover letter",
        "send your cv and a cover letter",
        "send us your cv",
        "email your resume",
        "send your resume",
        "email your résumé",
        "send your résumé",
        "candidati via email",
        "invia la candidatura",
        "inviare la candidatura",
        "invia il cv",
        "inviare il cv",
        "invia il curriculum",
        "inviare il curriculum",
    ];
    let prefixes = [
        "to apply, please ",
        "to apply, ",
        "please ",
        "per candidarti, ",
        "per candidarsi, ",
        "per candidarsi ",
    ];
    let skip = prefixes
        .iter()
        .find(|prefix| lower.starts_with(**prefix))
        .map_or(0, |p| p.len());
    let Some((phrase, tail)) = phrases
        .iter()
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

pub(super) fn read(html: &str) -> Option<ApplicationEmail> {
    let document = Document::fragment(html);
    let mut stack = vec![document.root()];
    let mut element = 0u32;
    let mut selected: Option<ApplicationEmail> = None;
    while let Some(node) = stack.pop() {
        let name = node.node_name();
        let name = name.as_deref().unwrap_or("");
        if hidden_subtree(name, node) {
            continue;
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
                let evidence = ApplicationEmail {
                    mailbox,
                    excerpt,
                    element,
                    kind,
                };
                if let Some(prior) = &selected {
                    if prior.mailbox != evidence.mailbox {
                        return None;
                    }
                } else {
                    selected = Some(evidence);
                }
            }
        }
        stack.extend(node.children_it(true));
    }
    selected.filter(ApplicationEmail::valid)
}

#[cfg(test)]
mod tests {
    use super::*;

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
