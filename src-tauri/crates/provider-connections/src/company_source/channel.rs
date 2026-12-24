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
    "please send your",
    "please submit your",
    "please email your",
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
    "we are accepting",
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
    "per favore invia la tua",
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
    "veuillez envoyer votre",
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
    "stopped",
    "closed",
    "suspended",
    "sospese",
    "sospeso",
    "suspendues",
    "interrompu",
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
    "current vacancies",
    "open vacancies",
    "advertised positions",
    "currently advertised",
    "posizioni aperte",
    "offres en cours",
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

fn affirmative_surface(text: &str) -> bool {
    let mut previous = None;
    let mut next = text.chars().peekable();
    while let Some(c) = next.next() {
        let quoted = matches!(
            c,
            '"' | '“' | '”' | '„' | '«' | '»' | '‹' | '›' | '「' | '」' | '『' | '』' | '\u{0060}'
        ) || matches!(c, '\'' | '‘' | '’')
            && !(previous.is_some_and(char::is_alphanumeric)
                && next.peek().is_some_and(|c| c.is_alphanumeric()));
        if quoted || matches!(c, '?' | '¿' | '؟' | '？') {
            return false;
        }
        previous = Some(c);
    }
    true
}

fn directs(
    text: &str,
    words: &[Word],
    (start, end): (usize, usize),
    before: &[&str],
    after: &[&str],
) -> bool {
    if !affirmative_surface(text) || words.first().is_none_or(|first| first.start != 0) {
        return false;
    }
    // A matched invitation must be the clause's own assertion, not an
    // affirmation embedded in a question, quotation or historical preface.
    before
        .iter()
        .any(|literal| matches_words(&words[..start], literal))
        || (start == 0 || start == 1 && words[0].folded == "for")
            && after.iter().any(|literal| {
                let length = literal.split_ascii_whitespace().count();
                words
                    .get(end..end + length)
                    .is_some_and(|following| matches_words(following, literal))
            })
}

fn explicit_closure(text: &str) -> bool {
    let tokens = words(text);
    [
        "no we are closed",
        "we are closed",
        "applications are closed",
        "no applications are accepted",
        "we are not accepting applications",
        "non accettiamo candidature",
        "le candidature sono chiuse",
        "nous n acceptons pas de candidatures",
        "les candidatures sont closes",
    ]
    .iter()
    .any(|literal| matches_words(&tokens, literal))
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

pub(super) fn recruiting_heading(heading: &str) -> bool {
    let lowercase = heading.to_lowercase();
    matches!(
        lowercase.as_str(),
        "careers"
            | "jobs"
            | "join us"
            | "join our team"
            | "work with us"
            | "recruitment"
            | "unsolicited applications"
            | "speculative applications"
            | "spontaneous applications"
            | "lavora con noi"
            | "carriere"
            | "candidature spontanee"
            | "candidatura spontanea"
            | "carrières"
            | "recrutement"
            | "rejoignez nous"
            | "rejoignez-nous"
            | "candidatures spontanées"
            | "candidature spontanée"
    )
}

struct Witness<'a> {
    destination: String,
    visible: &'a str,
    linked: bool,
}

fn witnesses<'a>(passage: &'a Passage, page: &Url) -> Option<Vec<Witness<'a>>> {
    let mut result = Vec::new();
    for link in &passage.links {
        result.push(Witness {
            destination: destination(&link.href, page)?,
            visible: &link.text,
            linked: true,
        });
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
        let target = if lower.starts_with("https://") || lower.starts_with("mailto:") {
            destination(value, page)?
        } else if ["http://", "ftp://", "tel:", "javascript:"]
            .iter()
            .any(|scheme| lower.starts_with(scheme))
        {
            return None;
        } else if value.contains('@') {
            email(value)?
        } else {
            continue;
        };
        result.push(Witness {
            destination: target,
            visible: value,
            linked: false,
        });
    }
    Some(result)
}

fn clauses(text: &str) -> Vec<&str> {
    let mut sentences = Vec::new();
    let mut start = 0;
    let mut characters = text.char_indices().peekable();
    while let Some((offset, c)) = characters.next() {
        if matches!(c, '.' | '!' | '?' | ';')
            && characters
                .peek()
                .is_some_and(|(_, next)| next.is_whitespace())
        {
            let end = offset + c.len_utf8();
            sentences.push(text[start..end].trim());
            start = end;
        }
    }
    if !text[start..].trim().is_empty() {
        sentences.push(text[start..].trim());
    }
    sentences
}

fn qualified_scope(words: &[Word], department: Option<&str>) -> Option<(usize, usize)> {
    let qualifier = department?.split_whitespace().next()?.to_lowercase();
    ["unsolicited", "speculative"].into_iter().find_map(|kind| {
        ["applications", "application"]
            .into_iter()
            .find_map(|form| phrase(words, &format!("{kind} {qualifier} {form}")))
    })
}

fn application_witness(witness: &Witness<'_>) -> bool {
    let label = words(witness.visible);
    let generic = [
        "privacy",
        "policy",
        "confidentialité",
        "informativa",
        "contact",
        "feedback",
        "enquiries",
    ];
    if any_phrase(&label, &generic) {
        return false;
    }
    if witness.destination.starts_with("mailto:") {
        return true;
    }
    let Some(url) = checked_url(&witness.destination) else {
        return false;
    };
    let path = words(url.path());
    let applying = [
        "application",
        "applications",
        "apply",
        "candidature",
        "candidatures",
        "autocandidatura",
        "postuler",
    ];
    !any_phrase(&path, &generic) && (any_phrase(&label, &applying) || any_phrase(&path, &applying))
}

fn connector(value: &str) -> bool {
    let tokens = words(value);
    [
        "to",
        "at",
        "via",
        "through",
        "using",
        "at the",
        "to the",
        "via the",
        "through the",
        "a",
        "al",
        "alla",
        "tramite",
        "attraverso",
        "sul",
        "sulla",
        "all indirizzo",
        "à",
        "au",
        "sur",
        "via",
        "par",
        "à l adresse",
        "sur la page",
    ]
    .iter()
    .any(|literal| matches_words(&tokens, literal))
}

fn adjacent_instruction(prefix: &str) -> bool {
    let tokens = words(prefix);
    [
        "follow the directions at",
        "follow the directions at the",
        "follow the instructions at",
        "follow the instructions at the",
        "send your cv to",
        "email your cv to",
        "submit your application at",
        "segui le istruzioni su",
        "segui le istruzioni sulla pagina",
        "invia il tuo cv a",
        "inviaci il tuo cv a",
        "suivez les instructions sur",
        "suivez les instructions sur la page",
        "envoyez votre cv à",
        "adressez votre cv à",
    ]
    .iter()
    .any(|literal| matches_words(&tokens, literal))
}

fn binds(text: &str, scope_end: usize, next: Option<&str>, witness: &Witness<'_>) -> bool {
    if !application_witness(witness) {
        return false;
    }
    if let Some(after_scope) = text.get(scope_end..)
        && let Some((offset, _)) = after_scope.match_indices(witness.visible).next()
    {
        let before_target = after_scope[..offset].trim();
        if connector(before_target)
            || before_target.is_empty()
                && witness.linked
                && matches!(
                    witness.visible.to_lowercase().as_str(),
                    "con il tuo cv" | "avec votre cv" | "with your cv"
                )
        {
            return true;
        }
    }
    if let Some(next) = next
        && let Some((offset, _)) = next.match_indices(witness.visible).next()
    {
        // A separate sentence must itself direct the person to the exact
        // witness. An unrelated contact or policy link cannot complete it.
        return affirmative_surface(next) && adjacent_instruction(next[..offset].trim());
    }
    false
}

pub(super) fn from_passages<'a>(
    passages: impl Iterator<Item = (&'a Passage, Option<&'a str>)>,
    page: &Url,
) -> Option<ApplicationChannel> {
    let mut channel = None;
    for (passage, department) in passages {
        let text_clauses = clauses(&passage.text);
        if text_clauses.iter().any(|clause| explicit_closure(clause)) {
            return None;
        }
        let mut invitation = None;
        for (index, clause) in text_clauses.iter().enumerate() {
            let tokens = words(clause);
            let mut matching = [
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
            });
            let qualified = qualified_scope(&tokens, department)
                .map(|span| (span, ENGLISH_BEFORE, ENGLISH_AFTER));
            let ordinary = matching.next();
            if ordinary.is_some() && qualified.is_some() || matching.next().is_some() {
                return None;
            }
            if let Some((scope, before, after)) = ordinary.or(qualified) {
                if invitation.is_some() {
                    return None;
                }
                let span = tokens[scope.0].start..tokens[scope.1 - 1].end;
                let bound = directs(clause, &tokens, scope, before, after);
                invitation = Some((index, span, bound));
            }
        }
        let Some((index, span, affirmative)) = invitation else {
            continue;
        };
        if any_phrase(&words(&passage.text), CONFLICT) {
            return None;
        }
        let witnesses = witnesses(passage, page)?;
        let targets: BTreeSet<_> = witnesses
            .iter()
            .map(|witness| witness.destination.as_str())
            .collect();
        if targets.is_empty() {
            continue;
        }
        let clause = text_clauses[index];
        let adjacent = text_clauses.get(index + 1).copied();
        if targets.len() != 1
            || !affirmative
            || !witnesses.iter().any(|witness| {
                passage.text.match_indices(witness.visible).count() == 1
                    && binds(clause, span.end, adjacent, witness)
            })
        {
            return None;
        }
        let value = ApplicationChannel {
            destination: targets.into_iter().next()?.to_owned(),
            scope: department.unwrap_or(&clause[span]).to_owned(),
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
