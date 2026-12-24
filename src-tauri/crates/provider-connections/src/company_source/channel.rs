use super::{ApplicationChannel, Url, checked_url, dns_name, page::Passage, safe_reference};
use std::collections::BTreeSet;

const ENGLISH_SCOPE: &[&str] = &[
    "unsolicited applications",
    "unsolicited application",
    "speculative applications",
    "speculative application",
    "spontaneous applications",
    "spontaneous application",
];
const ITALIAN_SCOPE: &[&str] = &[
    "candidature spontanee",
    "candidatura spontanea",
    "autocandidature",
    "autocandidatura",
];
const FRENCH_SCOPE: &[&str] = &["candidatures spontanées", "candidature spontanée"];

const ENGLISH_BEFORE: &[&str] = &[
    "send your",
    "send us your",
    "send us an",
    "send an",
    "send a",
    "submit your",
    "submit a",
    "submit an",
    "email your",
    "email us your",
    "we accept",
    "we also accept",
    "we welcome",
    "we also welcome",
    "we accept your",
    "we welcome your",
    "accepting",
    "welcome your",
];
const ENGLISH_AFTER: &[&str] = &[
    "are welcome",
    "are accepted",
    "is welcome",
    "can be sent",
    "may be sent",
    "should be sent",
    "send your cv",
    "send us your cv",
    "email your cv",
];
const ITALIAN_BEFORE: &[&str] = &[
    "invia la tua",
    "invia una",
    "inviare una",
    "inviare la propria",
    "inviaci la tua",
    "inviaci una",
    "inviate la vostra",
    "manda la tua",
    "inoltra la tua",
    "trasmetti la tua",
    "accettiamo",
    "accettiamo le",
    "accettiamo anche",
    "accettiamo anche le",
    "presenta la tua",
    "presentare una",
    "inviare candidature per",
];
const ITALIAN_AFTER: &[&str] = &[
    "sono benvenute",
    "sono accettate",
    "invia il tuo cv",
    "inviaci il tuo cv",
    "inviare il curriculum",
    "mandaci il tuo curriculum",
];
const FRENCH_BEFORE: &[&str] = &[
    "envoyez votre",
    "envoyez nous votre",
    "envoyer votre",
    "envoyer une",
    "adressez votre",
    "adressez nous votre",
    "déposez votre",
    "déposer une",
    "transmettez votre",
    "soumettez votre",
    "nous acceptons les",
    "nous acceptons des",
    "nous accueillons les",
    "adressez une",
];
const FRENCH_AFTER: &[&str] = &[
    "sont les bienvenues",
    "sont acceptées",
    "est la bienvenue",
    "envoyez votre cv",
    "envoyez nous votre cv",
    "adressez votre cv",
];

const CONFLICT: &[&str] = &[
    "not",
    "no",
    "never",
    "cannot",
    "don t",
    "do not",
    "can t",
    "isn t",
    "aren t",
    "won t",
    "wouldn t",
    "shouldn t",
    "not possible",
    "questions about",
    "general inquiries",
    "general enquiries",
    "for enquiries",
    "unable",
    "unless",
    "if",
    "only",
    "except",
    "may",
    "might",
    "perhaps",
    "possibly",
    "consider whether",
    "will be ignored",
    "at this time unavailable",
    "this vacancy",
    "current vacancy",
    "for this opening",
    "this position",
    "this role",
    "this job",
    "current openings",
    "posted vacancies",
    "advertised vacancies",
    "job posting",
    "talent pool does not",
    "non",
    "nessuna",
    "nessuno",
    "mai",
    "se",
    "solo",
    "soltanto",
    "eventualmente",
    "esclusivamente",
    "questa posizione",
    "questo annuncio",
    "offerte pubblicate",
    "ne",
    "n",
    "pas",
    "aucune",
    "aucun",
    "jamais",
    "si",
    "uniquement",
    "seulement",
    "éventuellement",
    "ce poste",
    "cette offre",
    "offres publiées",
    "ne sont pas",
];

struct Word {
    start: usize,
    end: usize,
    folded: String,
}

fn words(text: &str) -> Vec<Word> {
    let mut result = Vec::new();
    let mut start = None;
    for (index, ch) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        if ch.is_alphanumeric() {
            start.get_or_insert(index);
        } else if let Some(start) = start.take() {
            result.push(Word {
                start,
                end: index,
                folded: text[start..index].to_lowercase(),
            });
        }
    }
    result
}

fn phrase(words: &[Word], literal: &str) -> Option<(usize, usize)> {
    let length = literal.split_ascii_whitespace().count();
    let start = words
        .windows(length)
        .position(|part| matches_words(part, literal))?;
    Some((start, start + length))
}

fn matches_words(words: &[Word], literal: &str) -> bool {
    words
        .iter()
        .map(|word| word.folded.as_str())
        .eq(literal.split_ascii_whitespace())
}

fn any_phrase(words: &[Word], literals: &[&str]) -> bool {
    literals
        .iter()
        .any(|literal| phrase(words, literal).is_some())
}

fn directs(words: &[Word], (start, end): (usize, usize), before: &[&str], after: &[&str]) -> bool {
    before.iter().any(|literal| {
        let length = literal.split_ascii_whitespace().count();
        start
            .checked_sub(length)
            .is_some_and(|earlier| matches_words(&words[earlier..start], literal))
    }) || after.iter().any(|literal| {
        let length = literal.split_ascii_whitespace().count();
        words
            .get(end..end + length)
            .is_some_and(|following| matches_words(following, literal))
    })
}

fn email(value: &str) -> Option<String> {
    let (local, domain) = value.split_once('@')?;
    let domain = domain.to_ascii_lowercase();
    if local.is_empty()
        || local.len() > 64
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte))
        || !dns_name(&domain)
        || value.len() > 254
    {
        return None;
    }
    Some(format!("mailto:{local}@{domain}"))
}

fn destination(value: &str, page: &Url) -> Option<String> {
    if !safe_reference(value) {
        return None;
    }
    if value
        .get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("mailto:"))
    {
        return email(value.get(7..)?);
    }
    let url = checked_url(page.join(value).ok()?.as_str())?;
    Some(url.to_string())
}

fn destinations(passage: &Passage, page: &Url) -> Option<BTreeSet<String>> {
    let mut result = BTreeSet::new();
    for link in &passage.links {
        result.insert(destination(link, page)?);
    }
    for value in passage.text.split_whitespace().map(|word| {
        word.trim_matches(|c| {
            matches!(
                c,
                '(' | ')'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | '<'
                    | '>'
                    | ','
                    | '.'
                    | ';'
                    | ':'
                    | '!'
                    | '?'
                    | '"'
                    | '\''
                    | '«'
                    | '»'
                    | '“'
                    | '”'
            )
        })
    }) {
        let lower = value.to_ascii_lowercase();
        if lower.starts_with("https://") || lower.starts_with("mailto:") {
            result.insert(destination(value, page)?);
        } else if ["http://", "ftp://", "tel:", "javascript:"]
            .iter()
            .any(|scheme| lower.starts_with(scheme))
        {
            return None;
        } else if value.contains('@') {
            result.insert(email(value)?);
        }
    }
    Some(result)
}

fn invitation_clause(text: &str) -> bool {
    // A separate sentence naming a general contact is not part of an
    // invitation's instructions, even in the same HTML paragraph.
    let mut characters = text.char_indices().peekable();
    while let Some((offset, c)) = characters.next() {
        if matches!(c, '.' | '!' | '?' | ';')
            && characters
                .peek()
                .is_some_and(|(_, next)| next.is_whitespace())
        {
            let rest = text[offset + c.len_utf8()..].trim_start();
            if !rest.is_empty() && !rest.starts_with([')', ']', '»', '”']) {
                return false;
            }
        }
    }
    true
}

pub(super) fn from_passages<'a>(
    passages: impl Iterator<Item = &'a Passage>,
    page: &Url,
) -> Option<ApplicationChannel> {
    let mut channel = None;
    for passage in passages {
        let tokens = words(&passage.text);
        let matching: Vec<_> = [
            (ENGLISH_SCOPE, ENGLISH_BEFORE, ENGLISH_AFTER),
            (ITALIAN_SCOPE, ITALIAN_BEFORE, ITALIAN_AFTER),
            (FRENCH_SCOPE, FRENCH_BEFORE, FRENCH_AFTER),
        ]
        .into_iter()
        .filter_map(|(scopes, before, after)| {
            scopes
                .iter()
                .find_map(|literal| phrase(&tokens, literal))
                .map(|span| (span, before, after))
        })
        .collect();
        if matching.is_empty() {
            continue;
        }
        let [(scope, before, after)] = matching.as_slice() else {
            return None;
        };
        if any_phrase(&tokens, CONFLICT) {
            return None;
        }
        let targets = destinations(passage, page)?;
        if targets.is_empty() {
            continue;
        }
        if targets.len() != 1
            || !directs(&tokens, *scope, before, after)
            || !invitation_clause(&passage.text)
        {
            return None;
        }
        let value = ApplicationChannel {
            destination: targets.into_iter().next()?,
            scope: passage.text[tokens[scope.0].start..tokens[scope.1 - 1].end].to_owned(),
            instructions: passage.text.clone(),
            excerpt: passage.text.clone(),
        };
        if channel.as_ref().is_some_and(|previous| previous != &value) {
            return None;
        }
        channel = Some(value);
    }
    channel
}
